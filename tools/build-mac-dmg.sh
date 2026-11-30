#!/usr/bin/env bash
# Build the Mac app's disk image with its window laid out: the background,
# the window size and the two icon positions from tauri.conf.json.
#
#   tools/build-mac-dmg.sh <Virtues.app> <out.dmg>
#
# `tauri build` lays the window out by asking Finder with AppleScript, and
# skips that when CI is set, so the image the release built opened as a plain
# icon view. dmgbuild writes the layout file itself and needs no Finder. The
# app is copied as it is, so its signature and notarization ticket stay
# valid; the image itself is notarized by the step that follows in
# release-mac.yml.

set -euo pipefail

app=${1:?usage: build-mac-dmg.sh <Virtues.app> <out.dmg>}
out=${2:?usage: build-mac-dmg.sh <Virtues.app> <out.dmg>}
root=$(cd "$(dirname "$0")/.." && pwd)
dmg_dir="$root/apps/web/src-tauri/dmg"

[ -d "$app" ] || { echo "build-mac-dmg: no app at $app" >&2; exit 1; }

venv=$(mktemp -d)
trap 'rm -rf "$venv"' EXIT
python3 -m venv "$venv"
"$venv/bin/pip" install --quiet --disable-pip-version-check --require-hashes --no-deps \
    -r "$dmg_dir/requirements.txt"

rm -f "$out"
"$venv/bin/dmgbuild" -s "$dmg_dir/settings.py" \
    -D app="$app" -D conf="$root/apps/web/src-tauri/tauri.conf.json" \
    "Virtues" "$out"

# The layout file is the point of this script: fail if the image lacks it.
mnt=$(mktemp -d)
hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$out" >/dev/null
ok=1
[ -f "$mnt/.DS_Store" ] && [ -f "$mnt/.background.png" ] && [ -L "$mnt/Applications" ] || ok=0
codesign --verify --deep --strict "$mnt/$(basename "$app")" || ok=0
hdiutil detach "$mnt" >/dev/null
rmdir "$mnt"
[ "$ok" = 1 ] || { echo "build-mac-dmg: $out is missing its layout or the app's signature broke" >&2; exit 1; }
echo "built $out with its window layout"
