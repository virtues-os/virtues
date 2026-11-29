#!/usr/bin/env bash
# $ORIGIN in this file is a literal for the dynamic linker, never a shell variable.
# shellcheck disable=SC2016
#
# build-postgres.sh — build the Postgres 18 + pgvector tree the server release
# ships, on Linux (x86_64, aarch64) and macOS (Apple silicon).
#
# The release assets are virtues-postgres-18-<arch>-linux.tar.gz and
# virtues-postgres-18-aarch64-darwin.tar.gz. Each holds bin/, lib/ and share/,
# and the installer unpacks it at /usr/local/share/virtues/postgres/18
# (tools/virtues-installer/src/platform/postgres.rs). The tree works from any
# folder:
#
#   - Postgres finds share/ and lib/ relative to its own binary, as long as
#     they share one prefix with bin/, which they do here.
#   - Every binary that links one of the tree's own libraries finds it
#     relative to itself: @loader_path on macOS, an $ORIGIN RUNPATH on Linux
#     (`relocate_*` below). No absolute build path is left.
#   - Outside the tree it links only the C library, zlib and, on macOS, the
#     system frameworks (`assert_relocatable_*`). lz4 is linked statically.
#
# Usage:
#   tools/build-postgres.sh build <tree>         build into <tree> (must not exist)
#   tools/build-postgres.sh pack  <tree> <tarball>
#   tools/build-postgres.sh check <tarball>      unpack somewhere else and run it
#
# On macOS the release workflow runs build, signs every Mach-O in the tree with
# the Developer ID, then runs pack. `build` signs ad hoc, which is enough to
# run the tree on the machine that built it. On Linux the tree runs on the
# glibc it was built against and newer, so release-server.yml builds it on the
# same Ubuntu 22.04 image as the server binary. Sources are pinned by version
# and sha256 below; a mismatch stops the build.
#
# Build needs: a C compiler, make, bison, flex, perl, curl, bzip2, zlib
# headers, `file`, and on Linux patchelf and readelf.
#
# Environment:
#   VIRTUES_PG_WORK            build folder for sources and objects
#                              (default: a new mktemp -d, removed afterwards)
#   MACOSX_DEPLOYMENT_TARGET   lowest macOS the tree runs on (default 14.0, below
#                              the installer's floor)

set -euo pipefail

PG_VERSION=18.7
PG_SHA256=441dfae4280cae3e0425e5f876f80559fb0731c140f1aae22b3e5a54d0411bfd
PG_URL="https://ftp.postgresql.org/pub/source/v${PG_VERSION}/postgresql-${PG_VERSION}.tar.bz2"

PGVECTOR_VERSION=0.8.7
PGVECTOR_SHA256=cac0b10c360f05b2d521200105ba3697e773d4cd3731f5a915a7e37ebe0bea85
PGVECTOR_URL="https://github.com/pgvector/pgvector/archive/refs/tags/v${PGVECTOR_VERSION}.tar.gz"

# lz4 for wal_compression=lz4, which the installer sets. It is linked in
# statically, so the tree ships no lz4 library of its own.
# Bump when this script changes how the tree is built without a pin above
# changing (a configure flag, a relocation rule). Together with the pins it
# is the build's identity: the tree records it (`share/virtues-postgres-build`),
# the installer leaves a Postgres with the same identity in place, and
# tools/build-release.sh puts it in the cache key.
PG_BUILD_REV=1

LZ4_VERSION=1.10.0
LZ4_SHA256=537512904744b35e232912055ccf8ec66d768639ff3abe5788d90d792ec5f48b
LZ4_URL="https://github.com/lz4/lz4/releases/download/v${LZ4_VERSION}/lz4-${LZ4_VERSION}.tar.gz"

# The folder the tree is configured for. Postgres records it, but finds its
# files relative to the binary at run time, so it only shows up in pg_config's
# output. It contains "postgres", so Postgres puts its files straight into
# lib/ and share/ instead of lib/postgresql/ and share/postgresql/.
PREFIX=/usr/local/share/virtues/postgres/18

OS=$(uname -s)
case "$OS" in
  Darwin) DLSUFFIX=.dylib; export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}" ;;
  Linux) DLSUFFIX=.so ;;
  *) echo "build-postgres: $OS is not supported" >&2; exit 1 ;;
esac

die() { echo "build-postgres: $*" >&2; exit 1; }

ncpu() { nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4; }

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | awk '{print $1}'
}

fetch() { # url sha256 dest
  local url=$1 want=$2 dest=$3 got
  curl -fsSL --retry 3 -o "$dest" "$url"
  got=$(sha256 "$dest")
  [ "$got" = "$want" ] || die "sha256 mismatch for $url: got $got, want $want"
}

# Every compiled file under the tree's bin/ and lib/.
binaries() { # tree
  local magic
  case "$OS" in Darwin) magic='^Mach-O' ;; Linux) magic='^ELF' ;; esac
  find "$1/bin" "$1/lib" -type f | while read -r f; do
    if file -b "$f" | grep -q "$magic"; then echo "$f"; fi
  done
}

# macOS: point every reference to the tree's own dylibs at @loader_path, give
# each dylib an @rpath id, drop absolute rpaths, and sign ad hoc again,
# because install_name_tool invalidates the signature and arm64 refuses to
# run an unsigned binary.
relocate_darwin() { # tree
  local tree=$1 f dir rel dep base rp
  while read -r f; do
    dir=$(dirname "$f")
    case "$dir" in
      "$tree/bin") rel="@loader_path/../lib" ;;
      "$tree/lib") rel="@loader_path" ;;
      *) die "unexpected Mach-O outside bin/ and lib/: $f" ;;
    esac
    # Extension modules (vector.dylib and the contrib ones) are bundles, which
    # have no id. Only the shared libraries (libpq and friends) get one.
    if file -b "$f" | grep -q 'shared library'; then
      install_name_tool -id "@rpath/$(basename "$f")" "$f" 2>/dev/null
    fi
    # The first line of otool -L is the file name; a dylib's own id follows
    # it and is already @rpath by now, so the case below leaves it alone.
    otool -L "$f" | tail -n +2 | awk '{print $1}' | while read -r dep; do
      case "$dep" in
        "$PREFIX"/lib/*|"$tree"/lib/*)
          base=$(basename "$dep")
          [ -e "$tree/lib/$base" ] || die "$f links $dep, which is not in the tree"
          install_name_tool -change "$dep" "$rel/$base" "$f" 2>/dev/null
          ;;
      esac
    done
    otool -l "$f" | awk '/cmd LC_RPATH/{getline; getline; print $2}' | while read -r rp; do
      case "$rp" in
        /*) install_name_tool -delete_rpath "$rp" "$f" 2>/dev/null ;;
      esac
    done
    codesign --force --sign - "$f" >/dev/null 2>&1
  done < <(binaries "$tree")
}

# Linux: the library names an ELF file needs (DT_NEEDED) and its run paths.
elf_needed() { readelf -d "$1" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'; }
elf_runpath() { readelf -d "$1" | sed -n 's/.*(\(RPATH\|RUNPATH\)).*\[\(.*\)\]/\2/p'; }

# Linux: a binary that needs one of the tree's libraries gets the RUNPATH
# $ORIGIN/../lib (bin/) or $ORIGIN (lib/); every other one has its run path
# removed. Configure runs with --disable-rpath, so nothing absolute is there
# to begin with, and this makes sure of it.
relocate_linux() { # tree
  local tree=$1 f dir rel lib uses
  while read -r f; do
    dir=$(dirname "$f")
    case "$dir" in
      "$tree/bin") rel='$ORIGIN/../lib' ;;
      "$tree/lib") rel='$ORIGIN' ;;
      *) die "unexpected ELF file outside bin/ and lib/: $f" ;;
    esac
    uses=0
    while read -r lib; do
      if [ -e "$tree/lib/$lib" ]; then uses=1; fi
    done < <(elf_needed "$f")
    if [ "$uses" = 1 ]; then
      patchelf --set-rpath "$rel" "$f"
    else
      patchelf --remove-rpath "$f"
    fi
  done < <(binaries "$tree")
}

# Libraries a Linux tree may need from the system: glibc's own, and zlib,
# which every distribution this release supports installs in its base system.
LINUX_SYSTEM_LIBS='^(libc|libm|libdl|librt|libpthread|libz)\.so\.[0-9]+$|^ld-linux[-a-z0-9_]*\.so\.[0-9]+$'

# Fails if a binary in the tree links outside it (other than the libraries
# above), or keeps a run path that names the build prefix or the build folder.
assert_relocatable() { # tree work
  local tree=$1 work=$2 f bad=0 dep rp
  while read -r f; do
    if [ "$OS" = Darwin ]; then
      while read -r dep; do
        case "$dep" in
          @loader_path/*|@rpath/*|/usr/lib/*|/System/Library/*) ;;
          *) echo "  $f -> $dep" >&2; bad=1 ;;
        esac
      done < <(otool -L "$f" | tail -n +2 | awk '{print $1}')
      if otool -l "$f" | grep -A2 'cmd LC_RPATH' | grep -q -e "$PREFIX" -e "$work"; then
        echo "  $f keeps an rpath into the build" >&2; bad=1
      fi
    else
      while read -r dep; do
        [ -e "$tree/lib/$dep" ] && continue
        grep -qE "$LINUX_SYSTEM_LIBS" <<<"$dep" && continue
        echo "  $f -> $dep" >&2; bad=1
      done < <(elf_needed "$f")
      while read -r rp; do
        case "$rp" in
          '$ORIGIN'|'$ORIGIN/../lib') ;;
          *) echo "  $f keeps the run path $rp" >&2; bad=1 ;;
        esac
      done < <(elf_runpath "$f" | tr ':' '\n' | sed '/^$/d')
    fi
  done < <(binaries "$tree")
  [ "$bad" = 0 ] || die "the tree still links outside itself (above)"
}

cmd_build() {
  local tree=${1:?usage: build <tree>}
  if [ "$OS" = Darwin ] && [ "$(uname -m)" != arm64 ]; then
    die "on macOS, build runs on Apple silicon"
  fi
  [ ! -e "$tree" ] || die "$tree already exists"
  if [ "$OS" = Linux ]; then
    command -v patchelf >/dev/null || die "patchelf is needed on Linux"
    command -v readelf >/dev/null || die "readelf (binutils) is needed on Linux"
  fi
  local work cleanup=0
  if [ -n "${VIRTUES_PG_WORK:-}" ]; then
    work=$VIRTUES_PG_WORK; mkdir -p "$work"
  else
    work=$(mktemp -d); cleanup=1
  fi
  # shellcheck disable=SC2064
  [ "$cleanup" = 1 ] && trap "rm -rf '$work'" EXIT
  local dest="$work/destdir" installed
  installed="$dest$PREFIX"

  echo "→ fetching Postgres $PG_VERSION, pgvector $PGVECTOR_VERSION and lz4 $LZ4_VERSION"
  fetch "$PG_URL" "$PG_SHA256" "$work/postgresql.tar.bz2"
  fetch "$PGVECTOR_URL" "$PGVECTOR_SHA256" "$work/pgvector.tar.gz"
  fetch "$LZ4_URL" "$LZ4_SHA256" "$work/lz4.tar.gz"
  rm -rf "$work/postgresql-$PG_VERSION" "$work/pgvector-$PGVECTOR_VERSION" "$work/lz4-$LZ4_VERSION" \
    "$work/lz4-static" "$dest"
  tar -xjf "$work/postgresql.tar.bz2" -C "$work"
  tar -xzf "$work/pgvector.tar.gz" -C "$work"
  tar -xzf "$work/lz4.tar.gz" -C "$work"

  echo "→ building lz4 $LZ4_VERSION (static)"
  # Only liblz4.a goes in the folder configure is pointed at, so the linker
  # can't pick up a shared lz4 from there; one from the system would fail
  # assert_relocatable.
  local lz4="$work/lz4-static"
  mkdir -p "$lz4"
  make -s -C "$work/lz4-$LZ4_VERSION/lib" -j "$(ncpu)" liblz4.a CFLAGS="-O2 -fPIC" >"$work/lz4.log" 2>&1 \
    || { tail -40 "$work/lz4.log" >&2; exit 1; }
  # Postgres includes lz4.h, and lz4frame.h for compressed base backups.
  cp "$work/lz4-$LZ4_VERSION/lib/liblz4.a" "$work/lz4-$LZ4_VERSION"/lib/lz4*.h "$lz4/"

  echo "→ building Postgres $PG_VERSION for $OS $(uname -m)"
  # No ICU: the cluster uses the builtin C.UTF-8 provider, so ICU would only
  # add a library to ship. No OpenSSL: Postgres listens only on its Unix
  # socket. No readline: the installer and the server call psql with scripts,
  # never at a prompt. zlib stays, because pg_dump's custom format compresses
  # with it and a backup from a box must restore here. lz4 is for WAL
  # compression. Setting LZ4_CFLAGS and LZ4_LIBS skips pkg-config.
  (
    cd "$work/postgresql-$PG_VERSION"
    ./configure --prefix="$PREFIX" --without-icu --without-readline \
      --with-zlib --with-lz4 LZ4_CFLAGS="-I$lz4" LZ4_LIBS="-L$lz4 -llz4" \
      --disable-rpath >"$work/configure.log" 2>&1 \
      || { tail -40 "$work/configure.log" >&2; exit 1; }
    make -s -j "$(ncpu)" world-bin >"$work/make.log" 2>&1 \
      || { tail -60 "$work/make.log" >&2; exit 1; }
    make -s install-world-bin DESTDIR="$dest" >>"$work/make.log" 2>&1 \
      || { tail -60 "$work/make.log" >&2; exit 1; }
  )

  echo "→ building pgvector $PGVECTOR_VERSION"
  # OPTFLAGS="" keeps -march=native out, so the build runs on every CPU of
  # the architecture and not only on chips like the one that built it.
  (
    cd "$work/pgvector-$PGVECTOR_VERSION"
    make -s -j "$(ncpu)" PG_CONFIG="$installed/bin/pg_config" OPTFLAGS="" >"$work/pgvector.log" 2>&1 \
      || { tail -40 "$work/pgvector.log" >&2; exit 1; }
    make -s install PG_CONFIG="$installed/bin/pg_config" OPTFLAGS="" >>"$work/pgvector.log" 2>&1 \
      || { tail -40 "$work/pgvector.log" >&2; exit 1; }
  )
  [ -f "$installed/lib/vector$DLSUFFIX" ] || die "pgvector did not install vector$DLSUFFIX into lib/"
  [ -f "$installed/share/extension/vector.control" ] || die "pgvector did not install its control file"

  echo "→ trimming to bin/ lib/ share/"
  mkdir -p "$tree"
  cp -R "$installed/bin" "$installed/lib" "$installed/share" "$tree/"
  # Build-time files: static libraries, pkg-config files and PGXS.
  find "$tree/lib" -name '*.a' -delete
  rm -rf "$tree/lib/pkgconfig" "$tree/lib/pgxs"

  # What decided this build. Each release builds the tree again, so two
  # archives of the same build differ byte for byte, and the installer
  # compares this file to tell that nothing changed.
  printf 'postgres=%s\npgvector=%s\nlz4=%s\nbuild=%s\n' \
    "$PG_VERSION" "$PGVECTOR_VERSION" "$LZ4_VERSION" "$PG_BUILD_REV" > "$tree/share/virtues-postgres-build"

  echo "→ making the tree relocatable"
  if [ "$OS" = Darwin ]; then relocate_darwin "$tree"; else relocate_linux "$tree"; fi
  assert_relocatable "$tree" "$work"
  "$tree/bin/postgres" --version
  echo "✓ tree at $tree"
}

cmd_pack() {
  local tree=${1:?usage: pack <tree> <tarball>} out=${2:?usage: pack <tree> <tarball>}
  for d in bin lib share; do [ -d "$tree/$d" ] || die "$tree has no $d/"; done
  mkdir -p "$(dirname "$out")"
  # No builder's uid on the files, and on macOS no AppleDouble files or
  # extended attributes in the archive.
  if [ "$OS" = Darwin ]; then
    COPYFILE_DISABLE=1 tar --no-mac-metadata --uid 0 --gid 0 --uname root --gname wheel \
      -czf "$out" -C "$tree" bin lib share
  else
    tar --owner=0 --group=0 --numeric-owner -czf "$out" -C "$tree" bin lib share
  fi
  echo "✓ $out ($(du -h "$out" | awk '{print $1}'))"
}

cmd_check() {
  local tarball=${1:?usage: check <tarball>}
  [ "$(id -u)" != 0 ] || die "check runs Postgres, which refuses to run as root"
  local root sock
  root=$(mktemp -d)
  # The socket path has a 104-byte limit, so it gets its own short folder.
  sock=$(mktemp -d)
  # shellcheck disable=SC2064
  trap "'$root/pg/bin/pg_ctl' -D '$root/data' -m immediate stop >/dev/null 2>&1 || true; rm -rf '$root' '$sock'" EXIT
  mkdir -p "$root/pg"
  tar -xzf "$tarball" -C "$root/pg"
  local bin="$root/pg/bin"
  echo "→ unpacked at $root/pg"
  "$bin/postgres" --version
  "$bin/initdb" -D "$root/data" -U postgres --auth=trust -E UTF8 \
    --locale-provider=builtin --builtin-locale=C.UTF-8 >"$root/initdb.log" 2>&1 \
    || { cat "$root/initdb.log" >&2; die "initdb failed"; }
  "$bin/pg_ctl" -D "$root/data" -l "$root/pg.log" -w \
    -o "-c listen_addresses='' -k $sock" start >/dev/null \
    || { cat "$root/pg.log" >&2; die "pg_ctl start failed"; }
  "$bin/psql" -h "$sock" -U postgres -d postgres -v ON_ERROR_STOP=1 -At <<'SQL'
CREATE EXTENSION vector;
SELECT 'vector ' || extversion FROM pg_extension WHERE extname = 'vector';
SELECT 'distance ' || ('[1,2,3]'::vector <-> '[1,2,5]'::vector);
SELECT 'locale ' || datlocprovider::text || ' ' || coalesce(datlocale, datcollate) FROM pg_database WHERE datname = 'postgres';
SET wal_compression = lz4;
SELECT 'wal_compression ' || current_setting('wal_compression');
SQL
  "$bin/pg_ctl" -D "$root/data" -w stop >/dev/null
  echo "✓ Postgres runs from $root/pg, loads pgvector and compresses WAL with lz4"
}

case "${1:-}" in
  build) shift; cmd_build "$@" ;;
  pack) shift; cmd_pack "$@" ;;
  check) shift; cmd_check "$@" ;;
  *) sed -n '4,42p' "$0" >&2; exit 2 ;;
esac
