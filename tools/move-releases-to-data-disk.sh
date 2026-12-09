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
# What it does: copies /usr/local/share/virtues to /var/lib/virtues/install,
# checks the copy, and bind-mounts it back at /usr/local/share/virtues with a
# systemd mount unit. Every program sees the same paths as before, so the
# updater you already run downloads, unpacks and stages onto the data disk.
#
# Why a bind mount and not a symlink: the sandbox that runs the server
# browser and the link door hides /var/lib/virtues (`sandbox/mod.rs`), and
# both run programs from the release folder by the server's own resolved
# path. Through a symlink that path would be under /var/lib/virtues and
# invisible to them. Through a bind mount it stays /usr/local/share/virtues.
# An earlier version of this script made a symlink; a server that ran it is
# converted.
#
# The mount unit is ordered before local-fs.target and requires the data
# disk, so services start after it. If the data disk is missing at boot, the
# mount fails with it and boot carries on, as it already does for the disk.
#
# The Virtues services restart once at the end, so they run from the data
# disk and the card space is freed. That takes about as long as an update's
# restart.
#
# It changes nothing and says why when: the server has one disk, the move
# was already done, an update is running, the data disk is mounted noexec,
# or the data disk lacks room. An interrupted run is picked up by running it
# again.
#
# Everything is inside main(), called on the last line, so a download cut
# short runs nothing.

main() {
    set -eu

    SRC=/usr/local/share/virtues
    DATA=/var/lib/virtues
    DEST="$DATA/install"
    OLD="$SRC.old"
    UNIT=usr-local-share-virtues.mount
    UNIT_FILE="/etc/systemd/system/$UNIT"
    LOCKS="/run/virtues-update.lock /run/virtues-upgrade.lock"
    HELD=""

    [ "$(uname -s)" = Linux ] || finish "This is only for Linux servers. A Mac has one disk and needs nothing."
    [ "$(id -u)" -eq 0 ] || stop "run it as root, with sudo in front."
    command -v systemctl >/dev/null || stop "this server has no systemd."

    if mounted_from_dest; then
        rm -rf "$OLD"
        finish "Already done: $SRC is on the data disk."
    fi

    [ -d "$DATA" ] || stop "$DATA is missing."
    if ! mountpoint -q "$DATA"; then
        finish "This server keeps everything on one disk, so there is nothing to move."
    fi
    case ",$(findmnt -no OPTIONS --target "$DATA" 2>/dev/null)," in
        *,noexec,*) stop "$DATA is mounted noexec, so programs can't run from it." ;;
    esac

    take_locks
    trap release_locks EXIT
    trap 'exit 130' INT TERM HUP

    # A run interrupted between setting the folder aside and mounting.
    if [ ! -e "$SRC" ] && [ -d "$OLD/releases" ]; then
        mv "$OLD" "$SRC"
    fi

    if [ -L "$SRC" ]; then
        # The symlink an earlier version of this script made.
        [ "$(readlink "$SRC")" = "$DEST" ] && [ -d "$DEST/releases" ] ||
            stop "$SRC is a link to $(readlink "$SRC"), which this script didn't make."
        say "Converting the link from an earlier version of this script into a bind mount…"
        rm "$SRC"
        mkdir -m 755 "$SRC"
    else
        [ -d "$SRC/releases" ] && [ -L "$SRC/current" ] ||
            stop "$SRC isn't laid out the way this script expects."
        if [ "$(stat -c %d "$SRC")" = "$(stat -c %d "$DATA")" ]; then
            finish "$SRC is already on the data disk, so there is nothing to move."
        fi
        copy_to_dest
        say "Moving the original aside…"
        mv "$SRC" "$OLD"
        mkdir -m 755 "$SRC"
    fi

    write_unit
    if ! systemctl start "$UNIT" || ! mounted_from_dest || ! "$SRC/current/virtues" --version >/dev/null 2>&1; then
        systemctl stop "$UNIT" 2>/dev/null || true
        systemctl disable "$UNIT" 2>/dev/null || true
        rm -f "$UNIT_FILE"
        systemctl daemon-reload
        if [ -d "$OLD" ]; then
            rmdir "$SRC" && mv "$OLD" "$SRC"
            rm -rf "$DEST"
        else
            rmdir "$SRC" && ln -s "$DEST" "$SRC"
        fi
        stop "mounting the copy didn't work, so the server is back the way it was."
    fi
    systemctl enable "$UNIT" >/dev/null 2>&1

    # Running programs still have the old files open. Restarting moves them
    # onto the data disk, and the old copy's space comes back once it's deleted.
    services=$(systemctl list-units --type=service --state=active --no-legend --plain 'virtues*' |
        awk '{print $1}' | grep -vE '^virtues-(update|rollback)' || true)
    if [ -n "$services" ]; then
        say "Restarting $(echo "$services" | tr '\n' ' ')…"
        # shellcheck disable=SC2086
        systemctl restart $services || say "A service didn't restart cleanly. Check it with: systemctl status 'virtues*'"
    fi
    rm -rf "$OLD"

    say ""
    say "Done. Releases now live on the data disk, at $DEST, mounted at $SRC."
    say "System disk free: $(free_mb "$(dirname "$SRC")") MB. Data disk free: $(free_mb "$DATA") MB."
    say "Updates now download onto the data disk. Run 'sudo virtues update' or use Install in Settings."
}

say() { printf '%s\n' "$*"; }
stop() { printf 'Nothing changed: %s\n' "$*" >&2; exit 1; }
finish() { printf '%s\n' "$*"; exit 0; }
free_mb() { df -Pk "$1" | awk 'NR==2 {print int($4 / 1024)}'; }

mounted_from_dest() {
    mountpoint -q "$SRC" 2>/dev/null || return 1
    [ "$(stat -c %d:%i "$SRC")" = "$(stat -c %d:%i "$DEST" 2>/dev/null)" ]
}

# The updater's own locks (`update.rs` take_lock): a file holding a live PID
# makes every update and scheduled prepare wait, and one holding a dead PID
# is reclaimed. Holding them stops a prepare from writing into the folder
# while it is copied.
take_locks() {
    for unit in virtues-update virtues-rollback; do
        if systemctl is-active --quiet "$unit" 2>/dev/null; then
            stop "an update is running ($unit). Wait for it to finish, then run this again."
        fi
    done
    for lock in $LOCKS; do
        if [ -e "$lock" ]; then
            pid=$(cat "$lock" 2>/dev/null || true)
            if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
                stop "an update is running. Wait for it to finish, then run this again."
            fi
            rm -f "$lock"
        fi
        if ! (set -C; echo "$$" > "$lock") 2>/dev/null; then
            stop "an update started just now. Wait for it to finish, then run this again."
        fi
        HELD="$HELD $lock"
    done
}

release_locks() {
    for lock in $HELD; do
        if [ "$(cat "$lock" 2>/dev/null)" = "$$" ]; then
            rm -f "$lock"
        fi
    done
    HELD=""
}

copy_to_dest() {
    # Left by an interrupted run. Only this script makes either.
    rm -rf "$DEST.partial" "$DEST"
    # A killed update leaves its scratch folder behind. It is never used again.
    rm -rf "$SRC/staging/"update-* 2>/dev/null || true

    need_kb=$(du -skx "$SRC" | cut -f1)
    need_kb=$((need_kb + need_kb / 10 + 102400))
    free_kb=$(df -Pk "$DATA" | awk 'NR==2 {print $4}')
    if [ "$free_kb" -lt "$need_kb" ]; then
        stop "the data disk has $((free_kb / 1024)) MB free and this needs $((need_kb / 1024)) MB."
    fi
    command -v diff >/dev/null || stop "diff is missing, so the copy can't be checked. Install it with: sudo apt install diffutils"

    say "Copying $SRC to $DEST ($(du -shx "$SRC" | cut -f1))…"
    mkdir -m 755 "$DEST.partial"
    # -a keeps modes, owners, links and modification times. The updater picks
    # the rollback release by modification time, so those have to survive.
    cp -a "$SRC/." "$DEST.partial/"
    say "Checking the copy…"
    if ! diff -r --no-dereference "$SRC" "$DEST.partial" >/dev/null; then
        rm -rf "$DEST.partial"
        stop "the copy didn't match the original, so it was deleted."
    fi
    chown root:root "$DEST.partial"
    chmod 755 "$DEST.partial"
    mv "$DEST.partial" "$DEST"
}

write_unit() {
    cat > "$UNIT_FILE" <<EOF
# Written by tools/move-releases-to-data-disk.sh (VIR-457).
# Virtues' releases live on the data disk and are mounted here, so updates
# don't fill the small system disk.
[Unit]
Description=Virtues releases, kept on the data disk
RequiresMountsFor=$DATA

[Mount]
What=$DEST
Where=$SRC
Type=none
Options=bind

[Install]
WantedBy=local-fs.target
EOF
    systemctl daemon-reload
}

main "$@"
