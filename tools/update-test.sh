#!/usr/bin/env bash
#
# update-test.sh — install one published release on this machine, update
# it to another, and check that the skills still run.
#
#   tools/update-test.sh <from> <to> <path>
#
# <from> and <to> are release tags (v0.1.1, v0.2.0-staging.31). <path> is how
# the update is started, the two ways a server takes one:
#
#   direct     `virtues upgrade --version <to>`, what a person types. It uses
#              the old name, because <from> may be a release from before
#              the command was renamed `update`.
#   prepared   `virtues channel prerelease`, `virtues prepare`, then
#              `virtues activate`: what Settings and the nightly pass do. It
#              takes the newest release on the channel, so <to> has to be
#              the newest prerelease (or the newest stable, from stable)
#
# The steps, as root (through sudo unless it already is root):
#
#   1. install <from> with its own installer, from its GitHub release
#   2. the server answers /health
#   3. update by <path>, so <from>'s updater stages <to>
#   4. the server runs <to>, the skill programs' folder is there and holds
#      weather_sync, the server answers /health, `virtues doctor` passes,
#      and `virtues skill run weather-sync` finishes
#
# Step 4 is VIR-444: an updater from before the rename to skills staged
# <to> without `skills/` or `skills-bin/`, every skill program then failed,
# and the update still said it worked. Health and doctor passed on such a
# server, so the run of one skill program is the check that matters.
#
# Only <from>'s and <to>'s published assets are used: <from>'s updater
# downloads <to> from its GitHub release and can't be pointed elsewhere, so
# this tests releases, not a build. It CHANGES THE MACHINE it runs on, so it
# is for a CI runner or a throwaway machine. update-test.yml runs it.

set -euo pipefail

from=${1:?usage: update-test.sh <from> <to> <direct|prepared>}
to=${2:?usage: update-test.sh <from> <to> <direct|prepared>}
path=${3:?usage: update-test.sh <from> <to> <direct|prepared>}
case "$path" in direct|prepared) ;; *) echo "update-test: <path> is direct or prepared, not $path" >&2; exit 2 ;; esac
for tag in "$from" "$to"; do
  [[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || { echo "update-test: '$tag' is not a release tag" >&2; exit 2; }
done

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) arch=x86_64 ;;
  Linux-aarch64) arch=aarch64 ;;
  *) echo "update-test: Linux only; the stable releases have no other server" >&2; exit 1 ;;
esac

repo=virtues-os/virtues
share=/usr/local/share/virtues
bin=/usr/local/bin/virtues

fail() { echo "::error::$*"; echo "update-test: $*" >&2; exit 1; }
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi }

show_logs() {
  echo "── logs ──"
  as_root ls -la "$share" "$share/releases" "$share"/releases/* 2>/dev/null || true
  as_root ls -la /usr/local/libexec/virtues 2>/dev/null || true
  systemctl --no-pager list-units 'virtues*' || true
  as_root journalctl --no-pager -n 200 -u 'virtues*' || true
}
trap 'status=$?; [ "$status" = 0 ] || show_logs; exit "$status"' EXIT

healthy() {
  local _
  for _ in $(seq 1 90); do
    if curl -fsS http://127.0.0.1:8000/health; then echo; return 0; fi
    sleep 2
  done
  fail "no answer from http://127.0.0.1:8000/health after 3 minutes"
}

# The update restarts the embedding sidecar, which answers 503 until its
# model has loaded, and `virtues doctor` counts that as an issue. Wait for any
# other answer: some llama-server builds have no /health route and answer 404.
embed_loaded() {
  local _ code
  for _ in $(seq 1 90); do
    code=$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:18181/health || true)
    case "$code" in 000|503) sleep 2 ;; *) return 0 ;; esac
  done
  fail "the embedding sidecar on :18181 still had no model loaded after 3 minutes"
}

# The version `current` points at, from the BUILD.json the release carries.
running() { as_root jq -r '.version // empty' "$share/current/BUILD.json" 2>/dev/null || true; }

echo "── 1. install $from ──"
work=$(mktemp -d)
installer="$work/virtues-installer-$from-$arch-linux"
curl -fsSL -o "$installer" "https://github.com/$repo/releases/download/$from/virtues-installer-$from-$arch-linux"
want=$(curl -fsSL "https://github.com/$repo/releases/download/$from/virtues-installer-$from-$arch-linux.sha256" | awk '{print $1}')
got=$(sha256sum "$installer" | awk '{print $1}')
[ -n "$want" ] && [ "$want" = "$got" ] || fail "the $from installer's sha256 is $got, its release says ${want:-nothing}"
chmod +x "$installer"
as_root env VIRTUES_INFERENCE=bundled VIRTUES_VERSION="$from" "$installer" --version "$from" 2>&1 | tee "$work/install.log"

echo "── 2. $from answers ──"
healthy
[ "$(running)" = "$from" ] || fail "after installing $from, current is '$(running)'"
echo "✓ $from is running"

echo "── 3. update to $to ($path) ──"
if [ "$path" = direct ]; then
  as_root "$bin" upgrade --version "$to" 2>&1 | tee "$work/update.log"
else
  as_root "$bin" channel prerelease
  as_root "$bin" prepare 2>&1 | tee "$work/prepare.log"
  as_root "$bin" activate 2>&1 | tee "$work/update.log"
fi

echo "── 4. $to runs its skills ──"
[ "$(running)" = "$to" ] || fail "after the update, current is '$(running)', not $to"
echo "✓ current is $to"
for folder in skills skills-bin; do
  as_root test -d "$share/current/$folder" || fail "the $to release folder has no $folder/ (VIR-444)"
done
as_root test -x /usr/local/libexec/virtues/weather_sync \
  || fail "/usr/local/libexec/virtues/weather_sync is missing or can't run (VIR-444)"
echo "✓ skills/ and skills-bin/ are in place"
healthy
embed_loaded
as_root "$bin" doctor
# A server with no location yet ends the run at once ("no known location
# yet"), so this needs no network and proves only that the program started
# and finished, which is the point.
as_root "$bin" skill on weather-sync || true
as_root "$bin" skill run weather-sync || fail "weather-sync did not run on $to"
echo "✓ updated from $from to $to ($path), and a skill program runs"
