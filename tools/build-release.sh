#!/usr/bin/env bash
#
# build-release.sh — build the server release assets `vX.Y.Z` for the machine
# it runs on: Linux on x86_64 or aarch64, or macOS on Apple silicon.
#
# It makes the three assets the installer fetches, each with a `.sha256`
# sidecar in the format `<hex>  <name>`:
#
#   virtues-<tag>-<arch>-<os>.tar.gz        the server: virtues, llama-server,
#                                           web/, skills/, skills-bin/,
#                                           BUILD.json, LICENSE and
#                                           LICENSE-MIT, plus libpdfium.dylib on
#                                           macOS (a Linux box downloads pdfium
#                                           when it installs)
#   virtues-installer-<tag>-<arch>-<os>     the installer, a bare binary
#   virtues-postgres-18-<arch>-<os>.tar.gz  Postgres 18 + pgvector, bin/ lib/
#                                           share/, from tools/build-postgres.sh
#
# `<os>` is `linux` or `darwin`, and `<arch>` is `x86_64` or `aarch64`.
# release-server.yml runs this for each release, install-test.yml installs
# what it builds on a runner, and warm-release-caches.yml builds llama-server
# with it, so the three can't drift apart. It also runs on your own machine.
#
# Usage, from the repo root:
#   tools/build-release.sh pins                 print the pins and this machine's target
#   tools/build-release.sh llama <dir>          build llama-server into <dir>
#   tools/build-release.sh stage <tag> <out>    build everything into <out>/stage
#   tools/build-release.sh sign <out>           macOS: Developer ID sign + notarize <out>/stage
#   tools/build-release.sh pack <tag> <out>     archive <out>/stage into <out>/dist
#   tools/build-release.sh verify <dist>        unpack the assets in <dist> somewhere
#                                               else and start what they hold
#
# `stage` needs Rust (this machine's target and wasm32-unknown-unknown), pnpm,
# cmake, jq and what tools/build-postgres.sh lists. It reads:
#   LLAMA_BIN_DIR   a folder that already holds llama-server (from `llama`);
#                   unset, it builds one
#   PG_TREE         a Postgres tree already built by tools/build-postgres.sh;
#                   unset, it builds one
#   GIT_COMMIT, GIT_DESCRIBE   the web app's build identity (default: HEAD, <tag>)
#
# `sign` runs no build and starts nothing from the staged tree. A release
# signs in a job of its own that only downloads that tree, so the Apple
# secrets never share a job with the code a build runs (build scripts,
# package install scripts, cmake) or with the programs it made. `verify`
# starts those programs afterwards, in a job with no secrets. `sign` reads:
#   APPLE_SIGNING_IDENTITY       "Developer ID Application: … (TEAMID)"
#   APPLE_ID, APPLE_PASSWORD, APPLE_TEAM_ID   notarytool credentials
#   APPLE_CERTIFICATE, APPLE_CERTIFICATE_PASSWORD
#                                optional: a base64 .p12, imported into a
#                                keychain made for this run and deleted when
#                                `sign` ends
# Every Mach-O gets the hardened runtime and a secure timestamp. notarytool
# accepts the zip of the whole stage; bare binaries and tarballs can't be
# stapled, so Gatekeeper checks the ticket online when it first sees them.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# llama.cpp tag the inference sidecar is built from, and the commit that tag
# names. Bump both DELIBERATELY: upstream moves fast and has changed
# embedding and pooling defaults before. After a bump, run `virtues
# warm-models` and a fixture search on a staging box before publishing; the
# `--version` run below only proves the binary starts. The Makefile's dev
# sidecar reads the tag from this line. b11507 is the first we run with
# EmbeddingGemma 2 (architecture added upstream in llama.cpp#30054).
LLAMA_CPP_TAG=b11507
LLAMA_CPP_SHA=c811cb8f0ac91b8ac72a32f970bdd45037f20da7

# macOS only: pdfium from the same source and build number the Linux boxes
# get (bblanchon/pdfium-binaries, PDFIUM_VERSION in
# tools/virtues-installer/src/config.rs).
PDFIUM_VERSION=7961
PDFIUM_SHA256=1193a771e0bd934530afa3df73a0d44551d8f4078442e290054e6dd38ded960f

die() { echo "build-release: $*" >&2; exit 1; }

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) OS=linux; ARCH=x86_64; TARGET=x86_64-unknown-linux-gnu ;;
  Linux-aarch64) OS=linux; ARCH=aarch64; TARGET=aarch64-unknown-linux-gnu ;;
  Darwin-arm64)
    OS=darwin; ARCH=aarch64; TARGET=aarch64-apple-darwin
    export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"
    ;;
  *) die "no server release is built for $(uname -s) on $(uname -m)" ;;
esac
POSTGRES_ASSET="virtues-postgres-18-${ARCH}-${OS}.tar.gz"

ncpu() { nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4; }
is_macho() { file -b "$1" | grep -q '^Mach-O'; }

sha256() { # file -> "<hex>  <name>", as sha256sum prints it
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi
}

check_tag() {
  [[ "$1" =~ ^(edge|v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?)$ ]] \
    || die "'$1' is not a box release tag (want vX.Y.Z, vX.Y.Z-staging.N or edge)"
}

# Edge and staging tags build the faster `staging` cargo profile (no LTO,
# opt-level 2), stable tags `release`. The profile's name is also its output
# folder under target/<triple>/.
profile_for() {
  case "$1" in edge|*staging*) echo staging ;; *) echo release ;; esac
}

channel_for() {
  case "$1" in *staging*) echo staging ;; edge*) echo edge ;; v*-*) echo dev ;; v*) echo stable ;; *) echo dev ;; esac
}

machos() { # dir
  find "$1" -type f | while read -r f; do
    if is_macho "$f"; then echo "$f"; fi
  done
}

pg_pin() { sed -n "s/^$1=//p" "$REPO_ROOT/tools/build-postgres.sh" | head -1; }

# The pins and this machine's target, as `key=value` lines a workflow appends
# to $GITHUB_OUTPUT. The two `*_key` values name everything that decides the
# cached build, so a cache keyed on them never serves an old one. When a
# build's flags change without a pin changing, bump the llama key's `-vN`
# suffix here, or PG_BUILD_REV in tools/build-postgres.sh.
cmd_pins() {
  local flavor=cpu
  [ "$OS" = darwin ] && flavor=metal
  echo "os=$OS"
  echo "arch=$ARCH"
  echo "target=$TARGET"
  # The Swatinem shared key. A release run saves its cache under its own
  # tag, where no later tag can read it. A tag can read the default branch's
  # caches, and an install-test run there saves under these same names.
  if [ "$OS" = darwin ]; then echo "rust_cache=release-aarch64-darwin"; else echo "rust_cache=release-$ARCH"; fi
  echo "llama_tag=$LLAMA_CPP_TAG"
  echo "llama_key=llama-server-${LLAMA_CPP_TAG}-${ARCH}-${flavor}-v2"
  echo "postgres_key=postgres-$(pg_pin PG_VERSION)-pgvector-$(pg_pin PGVECTOR_VERSION)-lz4-$(pg_pin LZ4_VERSION)-${ARCH}-${OS}-build$(pg_pin PG_BUILD_REV)"
}

# llama-server, the engine behind the embedding sidecar, built into <dir>.
# One binary per target: static libs, so the tarball ships one file, and
# GGML_NATIVE=OFF, so it runs on every CPU of the architecture and not only
# on chips like the one that built it.
#
# No embedded web UI: the sidecar only serves embeddings, and the UI is a
# bundle llama.cpp downloads from a Hugging Face bucket during the build.
# When that bundle's file names stopped matching what a tag expected, the
# build failed. With both UI flags off nothing is fetched.
#
# No OpenSSL: the sidecar listens on loopback and fetches nothing, and cmake
# otherwise finds the build machine's OpenSSL and links it. That binary then
# starts only where that OpenSSL version is installed: a Linux build made on
# Ubuntu 22.04 needed libssl.so.3 and could not start on Arch, and a Mac
# build linked Homebrew's copy.
cmd_llama() {
  local dir=${1:?usage: llama <dir>}
  mkdir -p "$dir"
  dir=$(cd "$dir" && pwd)
  if [ -x "$dir/llama-server" ]; then
    echo "✓ llama-server already in $dir"
    return 0
  fi
  local work
  work=$(mktemp -d)
  echo "→ llama-server $LLAMA_CPP_TAG for $OS $ARCH"
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$LLAMA_CPP_TAG" \
    https://github.com/ggml-org/llama.cpp "$work/llama.cpp"
  # A tag can be moved. The commit can't.
  local got
  got=$(git -C "$work/llama.cpp" rev-parse HEAD)
  [ "$got" = "$LLAMA_CPP_SHA" ] \
    || die "llama.cpp tag $LLAMA_CPP_TAG is at $got, and the pin is $LLAMA_CPP_SHA; check the tag before moving the pin"

  local flags=(
    -DCMAKE_BUILD_TYPE=Release
    -DGGML_NATIVE=OFF
    -DBUILD_SHARED_LIBS=OFF
    -DLLAMA_CURL=OFF
    -DLLAMA_OPENSSL=OFF
    -DLLAMA_BUILD_TESTS=OFF
    -DLLAMA_BUILD_EXAMPLES=OFF
    -DLLAMA_BUILD_SERVER=ON
    -DLLAMA_BUILD_UI=OFF
    -DLLAMA_USE_PREBUILT_UI=OFF
  )
  if [ "$OS" = darwin ]; then
    # Metal on, with its shaders compiled into the binary, so the one file
    # runs without a default.metallib beside it. OpenMP is off because cmake
    # otherwise finds Homebrew's copy on the build machine and links it, and
    # a Mac without Homebrew can't start that binary.
    flags+=(
      -DGGML_METAL=ON
      -DGGML_METAL_EMBED_LIBRARY=ON
      -DGGML_OPENMP=OFF
      -DGGML_CCACHE=OFF
    )
  fi
  cmake -S "$work/llama.cpp" -B "$work/llama.cpp/build" "${flags[@]}" >"$work/cmake.log" 2>&1 \
    || { tail -40 "$work/cmake.log" >&2; die "llama.cpp did not configure"; }
  cmake --build "$work/llama.cpp/build" --target llama-server -j "$(ncpu)" >"$work/build.log" 2>&1 \
    || { tail -60 "$work/build.log" >&2; die "llama-server did not build"; }
  cp "$work/llama.cpp/build/bin/llama-server" "$dir/llama-server"
  if [ "$OS" = darwin ]; then
    # Only system libraries and frameworks, or the binary won't start elsewhere.
    if otool -L "$dir/llama-server" | tail -n +2 | awk '{print $1}' | grep -v -e '^/usr/lib/' -e '^/System/Library/'; then
      die "llama-server links a library outside macOS (above)"
    fi
    # Printed, not checked: a CI runner's virtual machine may have no Metal device.
    "$dir/llama-server" --list-devices 2>&1 | tail -5 || true
  else
    # Only the C and C++ runtimes and OpenMP, which the installer makes sure
    # of on every system it supports, or the binary won't start elsewhere.
    local needed
    needed=$(readelf -d "$dir/llama-server" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' \
      | grep -v -E '^(libc|libm|libdl|librt|libpthread|libgcc_s|libstdc\+\+|libgomp)\.so\.[0-9]+$|^ld-linux[-a-z0-9_]*\.so\.[0-9]+$' || true)
    if [ -n "$needed" ]; then
      echo "$needed" >&2
      rm -f "$dir/llama-server"
      die "llama-server links a library the installer doesn't provide (above)"
    fi
  fi
  "$dir/llama-server" --version
  rm -rf "$work"
  echo "✓ llama-server in $dir"
}

cmd_stage() {
  local tag=${1:?usage: stage <tag> <out>} out=${2:?usage: stage <tag> <out>}
  check_tag "$tag"
  cd "$REPO_ROOT"
  mkdir -p "$out"
  out=$(cd "$out" && pwd)
  [ ! -e "$out/stage" ] || die "$out/stage already exists"
  local profile stage server rel
  profile=$(profile_for "$tag")
  stage="$out/stage"
  server="$stage/server"
  rm -rf "$out/work"
  mkdir -p "$server" "$out/work"

  if [ "$OS" = darwin ]; then
    local config_pdfium
    config_pdfium=$(sed -n 's/.*PDFIUM_VERSION: &.static str = "\([0-9]*\)".*/\1/p' tools/virtues-installer/src/config.rs)
    [ "$config_pdfium" = "$PDFIUM_VERSION" ] \
      || die "PDFIUM_VERSION is $PDFIUM_VERSION here and '$config_pdfium' in config.rs; move them together"
  fi

  echo "→ cargo build --profile $profile --target $TARGET"
  # ONE INVOCATION, FOUR PACKAGES. cargo runs the whole build graph it is
  # given in parallel, but two invocations can't overlap: the first one's
  # link phase, where a build narrows to about one core, runs while the
  # second waits. Split across steps, this left the runner idle through
  # every tail (935 s of a 24-minute aarch64 build, 2026-08-13).
  #
  # The skill programs matter as much as the server. The skills that run as
  # programs (ios_*, day_summary_eod, google_*_sync, plaid_*, …) are separate
  # executables the server starts by name. They are not compiled into
  # `virtues`, so without them the server has manifest rows it can never run.
  # `--bins` builds every [[bin]] in skills/Cargo.toml.
  #
  # VIRTUES_BUILD_VERSION puts the tag into `virtues --version` (build.rs
  # reads it; a shallow checkout has no tags for `git describe`). sqlx checks
  # queries against the recorded schema under .sqlx/, so no database is needed.
  VIRTUES_BUILD_VERSION="$tag" SQLX_OFFLINE=true \
    cargo build --profile "$profile" --target "$TARGET" \
      -p virtues --bin virtues \
      -p virtues-installer --bin virtues-installer \
      -p virtues-skills --bins \
      -p virtues-door --bin virtues-door
  rel="${CARGO_TARGET_DIR:-$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)}/$TARGET/$profile"
  [ -x "$rel/virtues" ] || die "virtues not built at $rel/virtues"
  [ -x "$rel/virtues-installer" ] || die "virtues-installer not built at $rel/virtues-installer"

  local llama_dir=${LLAMA_BIN_DIR:-}
  if [ -z "$llama_dir" ]; then
    llama_dir="$out/work/llama-bin"
    cmd_llama "$llama_dir"
  fi
  [ -x "$llama_dir/llama-server" ] || die "no llama-server in $llama_dir"
  cp "$llama_dir/llama-server" "$server/llama-server"

  if [ "$OS" = darwin ]; then
    echo "→ libpdfium $PDFIUM_VERSION"
    local pdf="$out/work/pdfium"
    mkdir -p "$pdf"
    curl -fsSL --retry 3 -o "$pdf/pdfium.tgz" \
      "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${PDFIUM_VERSION}/pdfium-mac-arm64.tgz"
    [ "$(sha256 "$pdf/pdfium.tgz" | awk '{print $1}')" = "$PDFIUM_SHA256" ] \
      || die "pdfium-mac-arm64.tgz does not match its pinned sha256"
    tar -xzf "$pdf/pdfium.tgz" -C "$pdf" lib/libpdfium.dylib
    cp "$pdf/lib/libpdfium.dylib" "$server/libpdfium.dylib"
    # Signed ad hoc so an unsigned build can load it; `sign` replaces this.
    codesign --force --sign - "$server/libpdfium.dylib"
  fi

  echo "→ web app"
  # Node is needed only to build the SvelteKit app: the static adapter writes
  # plain HTML, JS and CSS, and nothing runs Node on a server. GIT_COMMIT and
  # GIT_DESCRIBE are the web app's build identity, so it reports the release
  # and not `dev`.
  (
    cd apps/web
    export GIT_COMMIT="${GIT_COMMIT:-${GITHUB_SHA:-$(git rev-parse HEAD)}}"
    export GIT_DESCRIBE="${GIT_DESCRIBE:-$tag}"
    pnpm install --frozen-lockfile
    pnpm build
  )
  [ -d apps/web/build ] || die "web build did not produce apps/web/build"

  echo "→ staging the server tree"
  # Layout inside the server tarball:
  #   virtues        the server, which the installer links into /usr/local/bin/
  #   llama-server   the embedding sidecar's engine
  #   web/           the SvelteKit static build → /usr/local/share/virtues/web/
  #   skills/        the repo's skills/: skill files, views and sources.toml →
  #                  the slot's skills/, which the server reads as
  #                  /usr/local/share/virtues/skills/ (VIRTUES_SKILLS_DIR).
  #                  Core reads them at run time; they are not in the binary.
  #   skills-bin/    the skill programs and virtues-door →
  #                  /usr/local/libexec/virtues/ (VIRTUES_SKILLS_BIN_DIR)
  #   BUILD.json     the build's identity
  #   LICENSE, LICENSE-MIT
  #                  the terms the server and the files around it are under,
  #                  so a copy of the tarball carries them
  cp "$rel/virtues" "$server/virtues"
  cp LICENSE LICENSE-MIT "$server/"
  cp -R apps/web/build "$server/web"
  cp -R skills "$server/skills"
  # Ship only what the server reads at run time: manifests, views, schemas
  # and sources.toml. The Rust sources in each skill's src/ are already
  # compiled into skills-bin, and the crate's Cargo.toml, shared src/, the
  # dev-only example and the authoring docs are opened by nothing on a server.
  #
  # skills/user/ is a person's own chat-authored skills: per-server state,
  # gitignored, never package data. It is absent on a clean CI checkout and
  # present on any machine that has authored one, so a local release build
  # would ship someone's private skills. It goes whether or not the checkout
  # looks clean.
  rm -rf "$server/skills/user"
  find "$server/skills" -name '*.rs' -delete
  find "$server/skills" -type d -empty -delete
  rm -rf "$server/skills/src" "$server/skills/examples" \
         "$server/skills/Cargo.toml" "$server/skills/AGENTS.md" \
         "$server/skills/AUTHORING.md"
  # No SKILL.md at all means the server has no skills. Catch it here rather
  # than on someone's first boot.
  [ "$(find "$server/skills" -name SKILL.md | wc -l)" -gt 0 ] || die "no skills staged"

  # Every skill program, listed by cargo metadata so it follows
  # skills/Cargo.toml's [[bin]] entries with no second list to keep.
  mkdir -p "$server/skills-bin"
  local bins b
  bins=$(cargo metadata --format-version 1 --no-deps \
    | jq -r '.packages[] | select(.name=="virtues-skills") | .targets[] | select(.kind[]=="bin") | .name')
  [ -n "$bins" ] || die "no skill programs found via cargo metadata"
  for b in $bins; do
    [ -x "$rel/$b" ] || die "skill program $b not built at $rel/$b"
    cp "$rel/$b" "$server/skills-bin/$b"
  done
  # The door (shared links) lives beside the skill programs, where core
  # resolves helper programs (skill_runner::resolve_program).
  [ -x "$rel/virtues-door" ] || die "virtues-door not built at $rel/virtues-door"
  cp "$rel/virtues-door" "$server/skills-bin/virtues-door"

  # BUILD.json is the tarball's build identity. `virtues update` reads it to
  # tell whether an update would change anything (prerelease builds all
  # report the bare crate version, so the commit is the only identity they
  # have) and to name the release slot (<tag>-<sha7>).
  printf '{"version":"%s","sha":"%s","channel":"%s","built_at":"%s"}\n' \
    "$tag" "${GITHUB_SHA:-$(git rev-parse HEAD)}" "$(channel_for "$tag")" \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" > "$server/BUILD.json"

  # The installer ships as a bare binary beside the tarball. bootstrap.sh
  # downloads it, checks its sha256 and runs it, before any tarball is
  # unpacked.
  cp "$rel/virtues-installer" "$stage/virtues-installer"

  echo "→ Postgres"
  if [ -n "${PG_TREE:-}" ]; then
    [ -x "$PG_TREE/bin/postgres" ] || die "PG_TREE=$PG_TREE has no bin/postgres"
    cp -R "$PG_TREE" "$stage/postgres"
  else
    VIRTUES_PG_WORK="$out/work/postgres" tools/build-postgres.sh build "$stage/postgres"
  fi

  "$server/virtues" --version
  echo "✓ staged in $stage"
}

cmd_sign() {
  local out=${1:?usage: sign <out>}
  [ "$OS" = darwin ] || die "sign is for the macOS release; a Linux release is not signed"
  local stage="$out/stage"
  [ -d "$stage" ] || die "$stage does not exist; run stage first"
  mkdir -p "$out/work"
  local v
  for v in APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
    [ -n "${!v:-}" ] || die "$v is not set; a release is never shipped unsigned"
  done

  # The keychain and the .p12 are gone when `sign` ends, however it ends, so
  # nothing that runs later in the job finds a usable signing key.
  local kc="" p12=""
  # shellcheck disable=SC2317
  cleanup_signing() {
    [ -z "$p12" ] || rm -f "$p12"
    if [ -n "$kc" ] && ! security delete-keychain "$kc" >/dev/null 2>&1; then
      echo "::warning::the signing keychain $kc could not be deleted"
    fi
  }
  trap cleanup_signing EXIT

  if [ -n "${APPLE_CERTIFICATE:-}" ]; then
    echo "→ importing the Developer ID certificate into a keychain for this run"
    local kcpass
    kc="${RUNNER_TEMP:-$out/work}/virtues-signing.keychain-db"
    p12="${RUNNER_TEMP:-$out/work}/virtues-signing.p12"
    kcpass=$(uuidgen)
    printf '%s' "$APPLE_CERTIFICATE" | base64 --decode > "$p12"
    security create-keychain -p "$kcpass" "$kc"
    security set-keychain-settings -lut 3600 "$kc"
    security unlock-keychain -p "$kcpass" "$kc"
    security import "$p12" -k "$kc" -P "${APPLE_CERTIFICATE_PASSWORD:-}" -T /usr/bin/codesign
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$kcpass" "$kc" >/dev/null
    # shellcheck disable=SC2046
    security list-keychains -d user -s "$kc" $(security list-keychains -d user | tr -d '"')
    rm -f "$p12"
    p12=""
  fi

  echo "→ signing every Mach-O (hardened runtime, secure timestamp)"
  local f n=0
  while read -r f; do
    codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$f"
    n=$((n + 1))
  done < <(machos "$stage")
  [ "$n" -gt 0 ] || die "found no Mach-O files under $stage"

  echo "→ verifying $n signatures"
  local info
  while read -r f; do
    codesign --verify --strict "$f" || die "$f does not verify"
    info=$(codesign -dvv "$f" 2>&1)
    grep -q 'Authority=Developer ID Application' <<<"$info" || die "$f is not Developer ID signed"
    grep -q 'flags=.*runtime' <<<"$info" || die "$f lacks the hardened runtime"
  done < <(machos "$stage")

  echo "→ notarizing"
  # `--timeout` bounds the wait, so a slow day at Apple fails this leg in
  # half an hour and the Linux release ships without it.
  local zip="$out/work/notarize.zip" result id status
  rm -f "$zip"
  ditto -c -k --keepParent "$stage" "$zip"
  result=$(xcrun notarytool submit "$zip" \
    --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" \
    --wait --timeout 30m --output-format json) || true
  echo "$result"
  id=$(jq -r '.id // empty' <<<"$result" 2>/dev/null || true)
  status=$(jq -r '.status // empty' <<<"$result" 2>/dev/null || true)
  [ -n "$id" ] || die "notarytool returned no submission id"
  if [ "$status" != "Accepted" ]; then
    xcrun notarytool log "$id" \
      --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" || true
    die "notarization ended as '$status'"
  fi
  rm -f "$zip"

  cleanup_signing
  kc=""
  trap - EXIT
  echo "✓ $n Mach-O files signed and notarized ($id)"
}

cmd_pack() {
  local tag=${1:?usage: pack <tag> <out>} out=${2:?usage: pack <tag> <out>}
  check_tag "$tag"
  out=$(cd "$out" && pwd)
  local stage="$out/stage" dist="$out/dist"
  [ -d "$stage/server" ] || die "$stage/server does not exist; run stage first"
  mkdir -p "$dist"
  local tar_name="virtues-${tag}-${ARCH}-${OS}.tar.gz"
  local installer_name="virtues-installer-${tag}-${ARCH}-${OS}"

  if [ "$OS" = darwin ]; then
    # No AppleDouble files or extended attributes in the archive.
    COPYFILE_DISABLE=1 tar --no-mac-metadata -czf "$dist/$tar_name" -C "$stage/server" \
      virtues llama-server libpdfium.dylib web skills skills-bin BUILD.json \
      LICENSE LICENSE-MIT
  else
    tar -czf "$dist/$tar_name" -C "$stage/server" \
      virtues llama-server web skills skills-bin BUILD.json LICENSE LICENSE-MIT
  fi
  cp "$stage/virtues-installer" "$dist/$installer_name"
  # Postgres is its own tarball, and its name carries the major instead of
  # the tag: it unpacks outside the release slots, so an update never swaps
  # the Postgres under a running cluster.
  "$REPO_ROOT/tools/build-postgres.sh" pack "$stage/postgres" "$dist/$POSTGRES_ASSET"

  local a
  for a in "$tar_name" "$installer_name" "$POSTGRES_ASSET"; do
    (cd "$dist" && sha256 "$a" > "$a.sha256")
  done
  ls -l "$dist"
  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    {
      echo "tarball=$dist/$tar_name"
      echo "installer=$dist/$installer_name"
      echo "postgres=$dist/$POSTGRES_ASSET"
    } >> "$GITHUB_OUTPUT"
  fi
}

# The packed assets in <dist>, unpacked somewhere other than where they were
# built, start: `virtues` and `llama-server` report their versions, and
# Postgres makes a cluster and loads pgvector. A signed macOS build can pass
# every signature check and still fail to launch under the hardened runtime,
# which only starting it shows. It reads no secret, and a release runs it in
# a job that has none.
cmd_verify() {
  local dist=${1:?usage: verify <dist>}
  dist=$(cd "$dist" && pwd)
  local tarball work
  tarball=$(find "$dist" -maxdepth 1 -name "virtues-*-${ARCH}-${OS}.tar.gz" ! -name 'virtues-postgres-*' | head -1)
  [ -n "$tarball" ] || die "no virtues-*-${ARCH}-${OS}.tar.gz in $dist"
  [ -f "$dist/$POSTGRES_ASSET" ] || die "no $POSTGRES_ASSET in $dist"
  work=$(mktemp -d)
  tar -xzf "$tarball" -C "$work"
  "$work/virtues" --version
  "$work/llama-server" --version
  [ -s "$work/LICENSE" ] && [ -s "$work/LICENSE-MIT" ] \
    || die "the tarball carries no LICENSE or LICENSE-MIT"
  rm -rf "$work"
  "$REPO_ROOT/tools/build-postgres.sh" check "$dist/$POSTGRES_ASSET"
  echo "✓ the assets in $dist start"
}

case "${1:-}" in
  pins) cmd_pins ;;
  llama) shift; cmd_llama "$@" ;;
  stage) shift; cmd_stage "$@" ;;
  sign) shift; cmd_sign "$@" ;;
  pack) shift; cmd_pack "$@" ;;
  verify) shift; cmd_verify "$@" ;;
  *) sed -n '2,53p' "$0" >&2; exit 2 ;;
esac
