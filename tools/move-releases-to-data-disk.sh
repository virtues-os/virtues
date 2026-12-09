#!/bin/sh
#
# move-releases-to-data-disk.sh: move Virtues' releases off a small system
# disk and onto the data disk, so updates fit again (VIR-457).
#
#   curl -fsSL https://raw.githubusercontent.com/virtues-os/virtues/wave/tools/move-releases-to-data-disk.sh | sudo sh
#
# Who needs it: servers Virtues shipped as hardware boot from a small card
# (7.5 GB) and keep your data on a separate disk mounted at /var/lib/virtues.
# Releases live in /usr/local/share/virtues on the card. An update downloads
# and unpacks there too, beside the current and previous release, and stops
# fitting once the card fills.
#
# What it does: copies /usr/local/share/virtues to /var/lib/virtues/install
# (root-owned), checks the copy, and replaces the old folder with a link to
# the new one. Every path the system uses (/usr/local/bin/virtues, the
# `current` link, the units) goes through /usr/local/share/virtues, so it
# keeps working unchanged. The updater you already run then downloads,
# unpacks and stages onto the data disk. Postgres on these servers already
# lives on the data disk the same way (/var/lib/postgresql is a link into
# /var/lib/virtues).
#
# Nothing restarts. The running server keeps its open files, and the card
# space they use comes back the next time the server restarts (an update
# does that).
#
# It changes nothing and says why when: the server has one disk, the move
# was already done, an update is running, the data disk is mounted noexec,
# or the data disk lacks room. Safe to run twice.
#
# SRC and DATA can be overridden for testing only.

set -eu

SRC="${SRC:-/usr/local/share/virtues}"
DATA="${DATA:-/var/lib/virtues}"
DEST="$DATA/install"

say() { printf '%s\n' "$*"; }
stop() { printf 'Nothing changed: %s\n' "$*" >&2; exit "${2:-1}"; }
done_ok() { printf '%s\n' "$*"; exit 0; }

[ "$(uname -s)" = Linux ] || done_ok "This is only for Linux servers. A Mac has one disk and needs nothing."
[ "$(id -u)" -eq 0 ] || stop "run it as root, with sudo in front."

if [ -L "$SRC" ]; then
    done_ok "Already done: $SRC links to $(readlink "$SRC")."
fi
[ -d "$SRC/releases" ] || stop "$SRC/releases is missing, so this server isn't installed the way this script expects."
[ -d "$DATA" ] || stop "$DATA is missing."

# Only a server whose data disk is its own filesystem gains anything.
if ! mountpoint -q "$DATA"; then
    done_ok "This server keeps everything on one disk, so there is nothing to move."
fi
if [ "$(stat -c %d "$SRC")" = "$(stat -c %d "$DATA")" ]; then
    done_ok "$SRC is already on the data disk, so there is nothing to move."
fi

# Releases run from here. A noexec mount would leave the server unable to start.
opts="$(findmnt -no OPTIONS --target "$DATA" 2>/dev/null || true)"
case ",$opts," in
    *,noexec,*) stop "$DATA is mounted noexec, so programs can't run from it." ;;
esac

# An update holds one of these locks and writes into $SRC while it runs.
for lock in /run/virtues-update.lock /run/virtues-upgrade.lock; do
    if [ -e "$lock" ]; then
        stop "an update is running. Wait for it to finish, then run this again."
    fi
done
for unit in virtues-update virtues-rollback; do
    if systemctl is-active --quiet "$unit" 2>/dev/null; then
        stop "an update is running ($unit). Wait for it to finish, then run this again."
    fi
done

# Leftovers from a run that was interrupted.
rm -rf "$DEST.partial"
if [ -e "$DEST" ]; then
    stop "$DEST already exists. Move it out of the way, then run this again."
fi

# A killed update leaves its scratch folder behind. It is never used again.
rm -rf "$SRC/staging/"update-* 2>/dev/null || true

need_kb=$(du -skx "$SRC" | cut -f1)
need_kb=$((need_kb + need_kb / 10 + 102400))
free_kb=$(df -Pk "$DATA" | awk 'NR==2 {print $4}')
if [ "$free_kb" -lt "$need_kb" ]; then
    stop "the data disk has $((free_kb / 1024)) MB free and this needs $((need_kb / 1024)) MB."
fi

card_before=$(df -Pk "$SRC" | awk 'NR==2 {print $4}')
say "Copying $SRC to $DEST ($(du -shx "$SRC" | cut -f1))…"

mkdir "$DEST.partial"
chown root:root "$DEST.partial"
chmod 755 "$DEST.partial"
# -a keeps modes, owners, links and modification times. The updater picks the
# rollback release by modification time, so those have to survive the copy.
cp -a "$SRC/." "$DEST.partial/"

say "Checking the copy…"
if ! diff -r --no-dereference "$SRC" "$DEST.partial" >/dev/null 2>&1; then
    rm -rf "$DEST.partial"
    stop "the copy didn't match the original, so it was deleted."
fi
mv "$DEST.partial" "$DEST"

# Re-check right before the switch: an automatic update could have started
# during the copy.
for lock in /run/virtues-update.lock /run/virtues-upgrade.lock; do
    if [ -e "$lock" ]; then
        rm -rf "$DEST"
        stop "an update started during the copy. Wait for it to finish, then run this again."
    fi
done

# The switch. The folder is renamed aside and the link takes its place, so
# the path is missing for only the moment between the two renames.
old="$SRC.moved-$$"
ln -s "$DEST" "$SRC.link-$$"
mv "$SRC" "$old"
mv -T "$SRC.link-$$" "$SRC"

if ! "$SRC/current/virtues" --version >/dev/null 2>&1; then
    # Put the original back and drop the copy.
    rm -f "$SRC"
    mv "$old" "$SRC"
    rm -rf "$DEST"
    stop "the server's program didn't run from the data disk, so the original folder is back in place."
fi

rm -rf "$old"
card_after=$(df -Pk "$(dirname "$SRC")" | awk 'NR==2 {print $4}')

say ""
say "Done. Releases now live on the data disk, at $DEST."
say "System disk free: $((card_before / 1024)) MB before, $((card_after / 1024)) MB now."
say "More comes back the next time the server restarts, because the running server still has the old files open."
say "Updates now download onto the data disk. Run 'sudo virtues update' or use Install in Settings."
