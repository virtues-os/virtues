#!/usr/bin/env bash
#
# install-test.sh — install the server from release assets on this machine,
# the way a person's machine gets it, and take it back off.
#
#   tools/install-test.sh <dist>
#
# <dist> is a folder of the assets tools/build-release.sh packs for this
# machine's target. The steps, as root (through sudo unless it already is
# root):
#
#   1. install from <dist> with `--artifacts`, with no terminal to ask on
#   2. the server answers /health on 127.0.0.1:8000, and `virtues doctor` passes
#   3. the same install again over the top, which is the upgrade in place
#   4. `virtues uninstall --force` removes the services and the state root
#
# It CHANGES THE MACHINE it runs on (accounts, services, /usr/local), so it
# is for a CI runner or a throwaway machine, never a person's own.
# install-test.yml runs it on Ubuntu, Arch and macOS.

set -euo pipefail

dist=${1:?usage: install-test.sh <dist>}
dist=$(cd "$dist" && pwd)

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) os=linux; arch=x86_64 ;;
  Linux-aarch64) os=linux; arch=aarch64 ;;
  Darwin-arm64) os=darwin; arch=aarch64 ;;
  *) echo "install-test: no server release for $(uname -s) on $(uname -m)" >&2; exit 1 ;;
esac
if [ "$os" = darwin ]; then state_root=/usr/local/var/virtues; else state_root=/var/lib/virtues; fi

fail() { echo "::error::$*"; echo "install-test: $*" >&2; exit 1; }
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi }

installer=$(find "$dist" -maxdepth 1 -name "virtues-installer-*-${arch}-${os}" | head -1)
[ -n "$installer" ] || fail "no virtues-installer-*-${arch}-${os} in $dist"
chmod +x "$installer"
logs=$(mktemp -d)

# What a failed step leaves to read.
show_logs() {
  echo "── logs ──"
  if [ "$os" = darwin ]; then
    as_root ls -la /Library/LaunchDaemons | grep virtues || true
    for f in "$state_root"/logs/*; do
      as_root test -e "$f" || continue
      echo "== $f"; as_root tail -100 "$f"
    done
    as_root launchctl print system/com.virtues.server 2>&1 | head -40 || true
  else
    systemctl --no-pager list-units 'virtues*' || true
    as_root journalctl --no-pager -n 150 -u 'virtues*' || true
  fi
}
trap 'status=$?; [ "$status" = 0 ] || show_logs; exit "$status"' EXIT

install() { # log
  local log=$1
  # The Mac app starts an install with --from-app, which ends in one line the
  # app reads. A terminal install on Linux is told its inference mode, since
  # there is no terminal here to ask on.
  if [ "$os" = darwin ]; then
    as_root "$installer" --artifacts "$dist" --from-app "$(id -un)" 2>&1 | tee "$log"
  else
    as_root env VIRTUES_INFERENCE=bundled "$installer" --artifacts "$dist" 2>&1 | tee "$log"
  fi
}

healthy() {
  local _
  for _ in $(seq 1 90); do
    if curl -fsS http://127.0.0.1:8000/health; then echo; return 0; fi
    sleep 2
  done
  fail "no answer from http://127.0.0.1:8000/health after 3 minutes"
}

echo "── 1. install ──"
install "$logs/install-1.log"
if [ "$os" = darwin ]; then
  line=$(grep -E '^VIRTUES_PAIR \{' "$logs/install-1.log" | tail -1 || true)
  [ -n "$line" ] || fail "the installer printed no 'VIRTUES_PAIR {json}' line"
  json="${line#VIRTUES_PAIR }"
  echo "$json" | jq . >/dev/null || fail "VIRTUES_PAIR carries no JSON: $json"
  echo "$json" | jq -e '[.. | strings | select(test("^[0-9]{6}$"))] | length == 1' >/dev/null \
    || fail "VIRTUES_PAIR has no six-digit code: $json"
  echo "✓ pairing line"
else
  grep -q 'Install complete' "$logs/install-1.log" || fail "the installer did not say it finished"
fi

echo "── 2. the server answers, and doctor passes ──"
healthy
echo "✓ healthy"
as_root /usr/local/bin/virtues doctor

echo "── 3. install again over the top ──"
install "$logs/install-2.log"
healthy
echo "✓ healthy after the second install"
as_root /usr/local/bin/virtues doctor

echo "── 4. uninstall ──"
as_root /usr/local/bin/virtues uninstall --force
if [ "$os" = darwin ]; then
  left=$(ls /Library/LaunchDaemons/com.virtues.* 2>/dev/null || true)
  [ -z "$left" ] || fail "LaunchDaemons left after uninstall: $left"
  for label in com.virtues.postgres com.virtues.server com.virtues.embed com.virtues.updater; do
    if as_root launchctl print "system/$label" >/dev/null 2>&1; then
      fail "$label is still loaded after uninstall"
    fi
  done
else
  left=$(ls /etc/systemd/system/virtues* 2>/dev/null || true)
  [ -z "$left" ] || fail "systemd units left after uninstall: $left"
  if systemctl is-active --quiet virtues; then fail "the virtues service is still running after uninstall"; fi
fi
if as_root test -e "$state_root"; then
  as_root ls -la "$state_root"
  fail "$state_root is still there after uninstall"
fi
if curl -fsS -m 3 http://127.0.0.1:8000/health >/dev/null 2>&1; then
  fail "something still answers on 127.0.0.1:8000 after uninstall"
fi
echo "✓ removed"
