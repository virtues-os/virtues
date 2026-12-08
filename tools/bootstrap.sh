#!/bin/sh
# Virtues bootstrap — the tiny POSIX shell script that `virtues.com/sh`
# serves.
#
# What this script does:
#   1. Verifies Linux on amd64/arm64 or macOS on Apple silicon, and that
#      we're root. An Intel Mac is told why it can't run the server, before
#      anything is downloaded.
#   2. Resolves the latest virtues-installer release tag from GitHub
#   3. Downloads `virtues-installer-<tag>-<arch>-<os>` + its `.sha256`
#      (`<os>` is `linux` or `darwin`)
#   4. Verifies the SHA256 (defense-in-depth alongside HTTPS)
#   5. chmods + execs the installer with the flags after `sh -s --`, so
#      `curl -sSL https://virtues.com/sh | sudo sh -s -- --appliance`
#      reaches the installer as `--appliance`
#
# Everything past this script — TUI, progress, install logic — lives in
# the installer binary. Keeping bootstrap minimal + POSIX means: works
# under dash (Debian/Ubuntu's default /bin/sh when invoked via `| sh`),
# easy to audit via `curl virtues.com/sh | less`, fast to download,
# almost nothing to go wrong before we have a real UI to show.

# `pipefail` is bash-only; dash doesn't have it. Stick with -eu and
# guard pipelines explicitly (the only one is the latest-tag resolve
# which we re-check for empty output afterward).
set -eu

GITHUB_OWNER="${VIRTUES_GITHUB_OWNER:-virtues-os}"
GITHUB_REPO="${VIRTUES_GITHUB_REPO:-virtues}"
VIRTUES_VERSION="${VIRTUES_VERSION:-latest}"

# Brand mark. Bootstrap runs BEFORE the installer looks at the locale,
# but ssh forwards the client's LANG/LC_* (SendEnv on stock clients, AcceptEnv
# on Debian/Ubuntu sshd) — so the locale env here is evidence about the very
# terminal that will render this output. UTF-8 locale → show the real mark;
# otherwise (serial console, LANG=C, ancient setups) degrade to its ASCII
# spelling rather than print mojibake. Errors stay pure ASCII always.
case "${LC_ALL:-${LC_CTYPE:-${LANG:-}}}" in
    *[Uu][Tt][Ff]-8*|*[Uu][Tt][Ff]8*) MARK="∴" ;;
    *) MARK=":." ;;
esac

die() { printf "  x  %s\n" "$*" >&2; exit 1; }

# The OS comes first, so an Intel Mac hears that it can't run the server
# before being asked for sudo.
OS=$(uname -s); ARCH=$(uname -m)
case "$OS" in
    Linux) PLATFORM=linux ;;
    Darwin)
        # A shell under Rosetta reports x86_64 on Apple silicon, so ask sysctl.
        if [ "$ARCH" = arm64 ] || [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
            ARCH=arm64
        else
            die "The Virtues server needs a Mac with Apple silicon (M1 or later), and this Mac has an Intel chip, so nothing was downloaded.
       To run a server on it, install on a Linux machine: https://virtues.com/docs/setup/requirements"
        fi
        PLATFORM=darwin ;;
    *) die "Virtues installs on Linux and on Macs with Apple silicon. Detected: $OS" ;;
esac

[ "$(id -u)" -eq 0 ] || die "must be run as root. Try: curl -sSL https://virtues.com/sh | sudo sh"

case "$ARCH" in
    x86_64|amd64) ARCH=x86_64 ;;
    aarch64|arm64) ARCH=aarch64 ;;
    *) die "unsupported arch: $ARCH (need x86_64 or aarch64)" ;;
esac

command -v curl >/dev/null 2>&1 || die "curl is required but not installed"

# Resolve "latest" — the newest stable box tag — from virtues.com's release
# index, or from the GitHub Releases API when the index can't be read.
#
# The index (virtues.com/releases.json) is the website's cached copy of this
# repo's release list, kept in GitHub's field names and order. GitHub allows 60
# unauthenticated API requests an hour per address, and a network that runs
# installs, upgrades and update checks used them up; the index has no such
# limit. It lists releases only: the files below still download from GitHub
# and are checked against their `.sha256` files there. It is used only when it
# says `"schema":1` and names this repo, and only for virtues-os/virtues.
#
# This used to hit `/releases/latest`, which is wrong here for a reason that
# stayed hidden for months: ONE repo publishes both products. The Linux box ships
# as `vX.Y.Z` / `edge`, and the macOS app as `mac-vX.Y.Z` / `mac-latest`.
# `/releases/latest` returns the newest non-prerelease of ANY of them, so which
# product a Linux box installed depended on which had been released more
# recently. The Linux tags simply happened to be newer, so it worked.
#
# On 2026-08-17 the stable Linux releases were deleted to reset the version line,
# and `/releases/latest` immediately began answering `mac-latest` — meaning
# `curl virtues.com/sh | sudo sh` would fetch
# `.../download/mac-latest/virtues-installer-mac-latest-<arch>-linux` and 404.
# So this takes only a box tag (`vX.Y.Z`), the same rule as the Rust upgrader's
# `is_box_tag`: the list also carries `mac-*`, `win-*`, `linux-desktop-*` and
# `models-1`, and a filter that names what to skip misses the next product.
#
# It also takes only a release that carries an installer for THIS machine. A
# release ships without its macOS assets when the macOS build fails, and a
# Mac sent to that release would get a 404 until the next tag.
#
# Parsed with grep/awk rather than jq: this runs on a bare Ubuntu box before
# anything of ours is installed, and requiring a JSON parser to bootstrap is how
# an installer fails on the one machine that matters. GitHub emits `tag_name`,
# `draft` and `prerelease` in that order per release, and then the release's
# assets, so awk remembers the three and prints the tag at the first installer
# asset named for this machine. Both answers list releases newest-first (the
# index sorts by `published_at`), so the first match wins. Asset objects carry none of those three keys, and no other
# `name` in the answer starts with `virtues-installer-`.
release_list() {
    local index="https://virtues.com/releases.json"
    local api="https://api.github.com/repos/${GITHUB_OWNER}/${GITHUB_REPO}/releases?per_page=30"
    local body
    if [ "${GITHUB_OWNER}/${GITHUB_REPO}" = "virtues-os/virtues" ] \
        && body=$(curl -sSLf --max-time 20 "$index" 2>/dev/null) \
        && printf '%s' "$body" | grep -qE '"schema":[[:space:]]*1[[:space:]]*[,}]' \
        && printf '%s' "$body" | grep -qE '"repo":[[:space:]]*"virtues-os/virtues"'; then
        printf '%s\n' "$body"
        return 0
    fi
    curl -sSLf -H "Accept: application/vnd.github+json" "$api" 2>/dev/null
}

resolve_tag() {
    release_list \
        | grep -oE '"tag_name":[[:space:]]*"[^"]*"|"(draft|prerelease)":[[:space:]]*(true|false)|"name":[[:space:]]*"virtues-installer-[^"]*"' \
        | awk -v machine="-${ARCH}-${PLATFORM}\"" '
            /^"tag_name"/ { tag = $0; sub(/^"tag_name":[[:space:]]*"/, "", tag); sub(/"$/, "", tag); draft = 1; pre = 1; next }
            /^"draft"/ { draft = ($0 ~ /true$/) ? 1 : 0; next }
            /^"prerelease"/ { pre = ($0 ~ /true$/) ? 1 : 0; next }
            /^"name"/ && tag ~ /^v[0-9]/ && draft == 0 && pre == 0 && index($0, "\"virtues-installer-" tag machine) { print tag; exit }'
}

if [ "$VIRTUES_VERSION" = "latest" ]; then
    VIRTUES_VERSION=$(resolve_tag) \
        || die "could not resolve latest release. Pass VIRTUES_VERSION=vX.Y.Z to pin."
    # Empty means the API answered but no stable release has a server for
    # this machine — a different situation from the API being unreachable,
    # and worth saying so. It is the state right after a version-line reset,
    # when only prereleases are published, and on a Mac until a stable
    # release carries the macOS assets.
    [ -n "$VIRTUES_VERSION" ] \
        || die "no stable release has a server for this machine yet (${ARCH} ${PLATFORM}).
       Install the prerelease channel:  curl -sSL https://virtues.com/sh-pre | sudo sh
       Or pin a tag:                    VIRTUES_VERSION=vX.Y.Z"
fi

# Hand the resolved tag down to the installer so it fetches the SAME release's
# tarball — not whatever its own `releases/latest` lookup would pick. This is
# what makes the pre channel work: the edge copy of this script defaults
# VIRTUES_VERSION to `edge` (stamped at release time, see release-server.yml), so
# `curl virtues.com/sh-pre | sh` installs edge binaries instead of stable. The
# installer reads VIRTUES_VERSION from the env (see download.rs resolve_version).
export VIRTUES_VERSION

BASE="https://github.com/${GITHUB_OWNER}/${GITHUB_REPO}/releases/download/${VIRTUES_VERSION}"
NAME="virtues-installer-${VIRTUES_VERSION}-${ARCH}-${PLATFORM}"
INSTALLER_URL="${BASE}/${NAME}"
SHA_URL="${INSTALLER_URL}.sha256"

# The folder is named by full path, so root makes it under /tmp and nowhere
# else. A bare `mktemp -d` follows TMPDIR, and when root was handed a login's
# environment that is the login's own temporary folder, where the login could
# swap the installer between the checksum below and the exec.
TMPDIR=$(mktemp -d /tmp/virtues-install.XXXXXX) || die "could not make a temporary folder under /tmp"
trap 'rm -rf "$TMPDIR"' EXIT
INSTALLER="$TMPDIR/virtues-installer"

printf "  %s  Fetching installer (%s)...\n" "$MARK" "$VIRTUES_VERSION"
curl -sSLfo "$INSTALLER" "$INSTALLER_URL" \
    || die "download failed: $INSTALLER_URL"

# SHA256 verification. The sidecar is uploaded alongside the binary by CI, so
# a missing one is a packaging bug, not an optional nicety — and this binary is
# about to be executed as root. Hard-fail rather than run it unverified: a
# soft-fail here means anything that can suppress just the sidecar request (a
# captive portal, a CDN edge 404, an attacker serving a swapped binary while
# dropping the .sha256) silently downgrades this to "we trust HTTPS alone".
curl -sSLfo "$INSTALLER.sha256" "$SHA_URL" 2>/dev/null \
    || die "could not fetch checksum: $SHA_URL - refusing to execute unverified"

expected=$(awk '{print $1}' "$INSTALLER.sha256")
[ -n "$expected" ] || die "malformed checksum sidecar for $NAME"

# Verify the hasher exists before trusting its output — an absent sha256sum
# would yield an empty `actual` and turn the comparison below into a no-op.
if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "$INSTALLER" | awk '{print $1}')
elif command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 "$INSTALLER" | awk '{print $1}')
else
    die "no sha256sum/shasum available to verify $NAME - refusing to execute"
fi

[ "$expected" = "$actual" ] \
    || die "SHA256 mismatch on $NAME - refusing to execute"

chmod +x "$INSTALLER"
# Run, not exec'd, so the trap above removes the installer when it ends.
"$INSTALLER" "$@"
