#!/bin/sh
#
# move-releases-to-data-disk.sh: give a server with a separate data disk the
# layout where updates fit and the service account can't touch its programs
# (VIR-457).
#
#   curl -fsSL https://raw.githubusercontent.com/virtues-os/virtues/wave/tools/move-releases-to-data-disk.sh | sudo sh
#
# The update's repair pass (`system_repairs.rs`, `data_disk_layout`) runs this
# same file, built into the binary, as virtues-data-disk.service with --wait.
#
# Who needs it: servers Virtues shipped as hardware boot from a small card
# (7.5 GB) and mount a data disk labeled virtues-data at /var/lib/virtues.
# Releases live in /usr/local/share/virtues on the card, and an update stops
# fitting there once the card fills.
#
# The layout it makes:
#
#   /srv/virtues            the data disk, owned by root
#   /srv/virtues/state      your data, owned by virtues, bind-mounted at /var/lib/virtues
#   /srv/virtues/releases   the releases, owned by root, bind-mounted at /usr/local/share/virtues
#
# Every path a program uses stays the same, so nothing in Virtues changes.
# The releases sit beside your data, not inside it: the virtues account owns
# /var/lib/virtues and could swap anything in there, and the sandbox hides
# /var/lib/virtues from the server browser and the link door, which both run
# programs from the release folder.
#
# Steps: copy the releases to the data disk while everything runs, then stop
# the Virtues services and Postgres, move the data into state/ (a rename on
# the same disk), point fstab at /srv/virtues, add the two bind mounts as
# systemd units, and start everything again. Services are down for seconds.
# If a step fails, everything is put back.
#
# It also turns off virtues-firstboot.service, which the old installer left
# running at every boot. That script mounts the disk's top level at
# /var/lib/virtues when it finds nothing mounted there, and can wipe a disk
# it doesn't recognize. Its marker is also kept at the top of the disk.
#
# Servers that ran an earlier version of this script (releases in
# /var/lib/virtues/install, as a symlink or a bind mount) are converted.
#
# It changes nothing and says why when: the server has one disk, its data
# disk isn't the one Virtues set up, the layout is already done, an update
# is running (with --wait it waits instead), the data disk is mounted
# noexec, or it lacks room. An interrupted run is picked up by running it
# again.
#
# Everything is inside main(), called on the last line, so a download cut
# short runs nothing.

DATA=/var/lib/virtues
DISK=/srv/virtues
STATE=$DISK/state
RELEASES=$DISK/releases
SHARE=/usr/local/share/virtues
FSTAB=/etc/fstab
FSTAB_BACKUP=/etc/fstab.before-virtues-data-disk
LABEL_SPEC=LABEL=virtues-data
STATE_UNIT=var-lib-virtues.mount
SHARE_UNIT=usr-local-share-virtues.mount
UNITS_DIR=/etc/systemd/system
SELF_UNIT=virtues-data-disk.service
LOCKS="/run/virtues-update.lock /run/virtues-upgrade.lock"

main() {
    set -eu
    # Unit files, fstab and the new folders must not come out writable by
    # others, whatever umask this was started with.
    umask 022
    WAIT=no
    [ "${1:-}" = --wait ] && WAIT=yes
    HELD=""
    STOPPED=""
    STEP=0

    [ "$(uname -s)" = Linux ] || finish "This is only for Linux servers."
    [ "$(id -u)" -eq 0 ] || stop "run it as root, with sudo in front."
    command -v systemctl >/dev/null || stop "this server has no systemd."

    if layout_done; then
        rm -rf "$SHARE.old"
        finish "Already done: your data is in $STATE and the releases in $RELEASES."
    fi
    if [ "$(fstab_lines "$DISK")" -eq 1 ]; then
        finish_interrupted
    fi
    fstab_line_count=$(fstab_lines "$DATA")
    if ! mountpoint -q "$DATA"; then
        finish "This server keeps everything on one disk, so there is nothing to move."
    fi
    [ "$fstab_line_count" -eq 1 ] ||
        finish "The disk at $DATA isn't the one Virtues set up ($LABEL_SPEC in $FSTAB), so it's left alone."
    [ "$(findmnt -no FSROOT --target "$DATA")" = / ] ||
        stop "$DATA is mounted from a folder of its disk, not the whole disk."
    case ",$(findmnt -no OPTIONS --target "$DATA")," in
        *,noexec,*) stop "$DATA is mounted noexec, so programs can't run from it." ;;
    esac
    # The bind a killed run left (without a reboot in between).
    if mountpoint -q "$DISK" && [ "$(stat -c %d:%i "$DISK")" = "$(stat -c %d:%i "$DATA")" ]; then
        umount --lazy "$DISK"
    fi
    if [ -e "$DISK" ] && ! { [ -d "$DISK" ] && [ -z "$(ls -A "$DISK")" ]; }; then
        stop "$DISK already exists and isn't empty."
    fi
    for name in state releases; do
        if [ -e "$DATA/$name" ] && ! is_ours "$name"; then
            stop "$DATA/$name already exists, and this script didn't make it."
        fi
    done

    take_locks
    trap release_locks EXIT
    trap 'exit 130' INT TERM HUP

    if [ -d "$DATA/state" ]; then
        undo_interrupted
    fi

    # Where the releases are now. "card": a folder on the system disk.
    # "link" and "bind": an earlier version of this script put them in
    # $DATA/install, as a symlink or a bind mount.
    if [ -L "$SHARE" ]; then
        [ "$(readlink "$SHARE")" = "$DATA/install" ] && [ -d "$DATA/install/releases" ] ||
            stop "$SHARE links to $(readlink "$SHARE"), which this script didn't make."
        FROM="link"
    elif mountpoint -q "$SHARE"; then
        [ "$(stat -c %d:%i "$SHARE")" = "$(stat -c %d:%i "$DATA/install" 2>/dev/null)" ] ||
            stop "$SHARE is mounted from somewhere this script didn't set up."
        FROM="bind"
    elif [ ! -e "$SHARE" ] && [ -d "$SHARE.old/releases" ]; then
        mv "$SHARE.old" "$SHARE"
        FROM="card"
    else
        [ -d "$SHARE/releases" ] && [ -L "$SHARE/current" ] ||
            stop "$SHARE isn't laid out the way this script expects."
        FROM="card"
    fi

    if [ "$FROM" = card ]; then
        copy_releases
    else
        rm -rf "$DATA/releases.partial" "$DATA/releases"
    fi

    phase_b
}

# Services down: move the data, re-point the disk, mount, start again.
phase_b() {
    say "Stopping the Virtues services and Postgres…"
    # Timers too: one could start a job, a backup say, while the data moves.
    STOPPED=$(systemctl list-units --type=service,timer --state=active --no-legend --plain 'virtues*' 'postgresql*' |
        awk '{print $1}' | grep -vE "^(virtues-update|virtues-rollback|$SELF_UNIT)" || true)
    if [ -n "$STOPPED" ]; then
        # shellcheck disable=SC2086
        systemctl stop $STOPPED
    fi

    root_owner=$(stat -c %u:%g "$DATA")
    root_mode=$(stat -c %a "$DATA")
    [ -f "$FSTAB_BACKUP" ] || cp -p "$FSTAB" "$FSTAB_BACKUP"

    say "Moving your data into $STATE…"
    mkdir -p /srv
    [ -d "$DISK" ] || mkdir -m 755 "$DISK"
    STEP=1
    step mount --bind "$DATA" "$DISK"
    STEP=2
    step mkdir "$STATE"
    step chown "$root_owner" "$STATE"
    step chmod "$root_mode" "$STATE"
    for entry in "$DISK"/* "$DISK"/.[!.]* "$DISK"/..?*; do
        [ -e "$entry" ] || [ -L "$entry" ] || continue
        case "${entry##*/}" in
            lost+found | state | releases | install | releases.partial) continue ;;
        esac
        step mv "$entry" "$STATE/"
    done
    # The old first-boot script decides a disk is claimed by this marker at
    # the top of whatever it mounts.
    if [ -e "$STATE/.claim-complete" ]; then
        step cp -p "$STATE/.claim-complete" "$DISK/.claim-complete"
    fi
    STEP=3
    if [ "$FROM" != card ]; then
        step mv "$DISK/install" "$RELEASES"
    fi
    step chown root:root "$RELEASES" "$DISK"
    step chmod 755 "$RELEASES" "$DISK"

    say "Pointing $FSTAB at $DISK and adding the bind mounts…"
    STEP=4
    tmp="$FSTAB.virtues-tmp"
    awk -v s="$LABEL_SPEC" -v t="$DATA" -v n="$DISK" '
        $1 == s && $2 == t { $2 = n } { print }' "$FSTAB" > "$tmp" || fail "writing $tmp"
    [ "$(awk -v s="$LABEL_SPEC" -v n="$DISK" '$1 == s && $2 == n' "$tmp" | wc -l)" -eq 1 ] || fail "the new $FSTAB line didn't come out right"
    step mv "$tmp" "$FSTAB"
    [ -f "$UNITS_DIR/$SHARE_UNIT" ] && step cp -p "$UNITS_DIR/$SHARE_UNIT" "$UNITS_DIR/$SHARE_UNIT.before-virtues-data-disk"
    write_unit "$STATE_UNIT" "Your Virtues data, on the data disk" "$STATE" "$DATA"
    write_unit "$SHARE_UNIT" "Virtues releases, on the data disk" "$RELEASES" "$SHARE"
    step systemctl daemon-reload

    STEP=5
    step umount --lazy "$DATA"
    case "$FROM" in
        card) step mv "$SHARE" "$SHARE.old"; step mkdir -m 755 "$SHARE" ;;
        link) step rm "$SHARE"; step mkdir -m 755 "$SHARE" ;;
        bind) step umount --lazy "$SHARE" ;;
    esac
    step systemctl daemon-reload
    step systemctl start "$STATE_UNIT" "$SHARE_UNIT"
    layout_done || fail "the bind mounts didn't come up as expected"
    "$SHARE/current/virtues" --version >/dev/null 2>&1 || fail "the server's program didn't run from $RELEASES"

    STEP=6
    systemctl enable "$STATE_UNIT" "$SHARE_UNIT" >/dev/null 2>&1 || fail "enabling the mount units"
    if systemctl is-enabled --quiet virtues-firstboot.service 2>/dev/null; then
        systemctl disable virtues-firstboot.service >/dev/null 2>&1 || true
        say "Turned off virtues-firstboot.service, which the old installer left running at every boot."
    fi
    rm -f "$UNITS_DIR/$SHARE_UNIT.before-virtues-data-disk"
    start_stopped
    rm -rf "$SHARE.old"

    say ""
    say "Done. Your data is in $STATE and the releases in $RELEASES, both on the data disk."
    say "The paths Virtues uses haven't changed. $FSTAB was saved as $FSTAB_BACKUP."
    say "System disk free: $(free_mb /usr/local) MB. Data disk free: $(free_mb "$DISK") MB."
    say "Updates now download onto the data disk. Run 'sudo virtues update' or use Install in Settings."
}

# Undo phase B from whatever step it reached, then start what was stopped.
rollback() {
    set +e
    say "Putting everything back…"
    if [ "$STEP" -ge 4 ]; then
        systemctl stop "$SHARE_UNIT" "$STATE_UNIT" 2>/dev/null
        mountpoint -q "$SHARE" && umount --lazy "$SHARE"
        mountpoint -q "$DATA" && umount --lazy "$DATA"
        systemctl disable "$STATE_UNIT" "$SHARE_UNIT" >/dev/null 2>&1
        rm -f "$UNITS_DIR/$STATE_UNIT" "$UNITS_DIR/$SHARE_UNIT" "$FSTAB.virtues-tmp"
        if [ -f "$UNITS_DIR/$SHARE_UNIT.before-virtues-data-disk" ]; then
            mv "$UNITS_DIR/$SHARE_UNIT.before-virtues-data-disk" "$UNITS_DIR/$SHARE_UNIT"
            systemctl enable "$SHARE_UNIT" >/dev/null 2>&1
        fi
        cp -p "$FSTAB_BACKUP" "$FSTAB"
        systemctl daemon-reload
    fi
    if [ "$STEP" -ge 3 ]; then
        chown "$root_owner" "$DISK"
        chmod "$root_mode" "$DISK"
        [ "$FROM" != card ] && [ -d "$RELEASES" ] && mv "$RELEASES" "$DISK/install"
    fi
    if [ "$STEP" -ge 2 ] && [ -d "$STATE" ]; then
        rm -f "$DISK/.claim-complete"
        for entry in "$STATE"/* "$STATE"/.[!.]* "$STATE"/..?*; do
            [ -e "$entry" ] || [ -L "$entry" ] || continue
            mv "$entry" "$DISK/"
        done
        rmdir "$STATE"
    fi
    [ "$FROM" = card ] && rm -rf "$RELEASES"
    if [ "$STEP" -ge 1 ]; then
        mountpoint -q "$DATA" || mount --bind "$DISK" "$DATA"
        umount --lazy "$DISK"
        rmdir "$DISK" 2>/dev/null
    fi
    case "$FROM" in
        card)
            if [ -d "$SHARE.old" ]; then rmdir "$SHARE" 2>/dev/null; mv "$SHARE.old" "$SHARE"; fi ;;
        link)
            [ -L "$SHARE" ] || { rmdir "$SHARE" 2>/dev/null; ln -s "$DATA/install" "$SHARE"; } ;;
        bind)
            mountpoint -q "$SHARE" || systemctl start "$SHARE_UNIT" ;;
    esac
    start_stopped
}

start_stopped() {
    if [ -n "$STOPPED" ]; then
        say "Starting $(echo "$STOPPED" | tr '\n' ' ')…"
        # shellcheck disable=SC2086
        systemctl start $STOPPED || say "A service didn't start cleanly. Check it with: systemctl status 'virtues*' 'postgresql*'"
        STOPPED=""
    fi
}

fstab_lines() { awk -v s="$LABEL_SPEC" -v t="$1" '$1 == s && $2 == t' "$FSTAB" | wc -l; }

# A run cut off after fstab was rewritten (a power cut, say): the disk now
# mounts at $DISK, so bring the bind mounts up and finish.
finish_interrupted() {
    say "Finishing a move that was interrupted…"
    systemctl daemon-reload
    if [ -f "$UNITS_DIR/$STATE_UNIT" ] && [ -f "$UNITS_DIR/$SHARE_UNIT" ]; then
        mountpoint -q "$SHARE" && [ "$(findmnt -no FSROOT --mountpoint "$SHARE" | tail -1)" != /releases ] && umount --lazy "$SHARE"
        mountpoint -q "$DATA" && [ "$(findmnt -no FSROOT --mountpoint "$DATA" | tail -1)" != /state ] && umount --lazy "$DATA"
        systemctl start "$STATE_UNIT" "$SHARE_UNIT" 2>/dev/null || true
    fi
    if layout_done && "$SHARE/current/virtues" --version >/dev/null 2>&1; then
        systemctl enable "$STATE_UNIT" "$SHARE_UNIT" >/dev/null 2>&1 || true
        systemctl disable virtues-firstboot.service >/dev/null 2>&1 || true
        rm -rf "$SHARE.old"
        # What is enabled, not a wildcard: that would also start this job
        # itself (and wait on it forever) and the first-boot unit just turned off.
        units=$(systemctl list-unit-files --state=enabled --no-legend --plain 'virtues*' 'postgresql*' |
            awk '{print $1}' | grep -vE "^(virtues-update|virtues-rollback|virtues-firstboot|$SELF_UNIT)|@\." || true)
        if [ -n "$units" ]; then
            # shellcheck disable=SC2086
            systemctl start --no-block $units || true
        fi
        finish "Done: your data is in $STATE and the releases in $RELEASES."
    fi
    stop "$FSTAB mounts the disk at $DISK, but the bind mounts didn't come up. $FSTAB_BACKUP is the version from before."
}

# A run cut off while moving the data into state/, before fstab changed: move
# it back and start over.
undo_interrupted() {
    is_ours state || stop "$DATA/state already exists, and this script didn't make it."
    say "Undoing a move that was interrupted…"
    for entry in "$DATA/state"/* "$DATA/state"/.[!.]* "$DATA/state"/..?*; do
        [ -e "$entry" ] || [ -L "$entry" ] || continue
        if [ -e "$DATA/${entry##*/}" ] && [ "${entry##*/}" != .claim-complete ]; then
            stop "$DATA/state/${entry##*/} and $DATA/${entry##*/} both exist."
        fi
        mv -f "$entry" "$DATA/"
    done
    owner=$(stat -c %u:%g "$DATA/state")
    mode=$(stat -c %a "$DATA/state")
    rmdir "$DATA/state"
    chown "$owner" "$DATA"
    chmod "$mode" "$DATA"
    # An earlier version's releases folder, renamed before the cut.
    if [ -d "$DATA/releases" ] && [ ! -e "$DATA/install" ] &&
        { [ -L "$SHARE" ] || mountpoint -q "$SHARE"; }; then
        mv "$DATA/releases" "$DATA/install"
    fi
}

step() { "$@" || fail "$*"; }
fail() { printf 'Failed: %s\n' "$*" >&2; rollback; release_locks; printf 'Nothing changed: a step failed (%s), so everything was put back.\n' "$*" >&2; exit 1; }
say() { printf '%s\n' "$*"; }
stop() { printf 'Nothing changed: %s\n' "$*" >&2; exit 1; }
finish() { printf '%s\n' "$*"; exit 0; }
free_mb() { df -Pk "$1" | awk 'NR==2 {print int($4 / 1024)}'; }

layout_done() {
    [ "$(findmnt -no FSROOT --mountpoint "$DATA" 2>/dev/null | tail -1)" = /state ] &&
        [ "$(findmnt -no FSROOT --mountpoint "$SHARE" 2>/dev/null | tail -1)" = /releases ] &&
        [ -f "$UNITS_DIR/$STATE_UNIT" ]
}

# A leftover of this script's own interrupted run, never someone else's folder.
is_ours() {
    case "$1" in
        releases) [ -d "$DATA/releases/releases" ] && [ -L "$DATA/releases/current" ] ;;
        # This script's state folder holds the env file it moved there.
        state) [ -f "$DATA/state/virtues.env" ] || [ -d "$DATA/state/lake" ] ;;
        *) false ;;
    esac
}

write_unit() {
    cat > "$UNITS_DIR/$1" <<EOF || fail "writing $UNITS_DIR/$1"
# Written by tools/move-releases-to-data-disk.sh (VIR-457).
[Unit]
Description=$2
RequiresMountsFor=$DISK

[Mount]
What=$3
Where=$4
Type=none
Options=bind

[Install]
WantedBy=local-fs.target
EOF
}

# The updater's own locks (`update.rs` take_lock): a file holding a live PID
# makes every update and scheduled prepare wait, and one holding a dead PID
# is reclaimed. With --wait this waits for a running update to finish.
take_locks() {
    waited=0
    while update_running; do
        [ "$WAIT" = yes ] || stop "an update is running. Wait for it to finish, then run this again."
        [ "$waited" -lt 3600 ] || stop "an update has been running for an hour, so this gave up for now."
        sleep 5
        waited=$((waited + 5))
    done
    for lock in $LOCKS; do
        rm -f "$lock"
        if ! (set -C; echo "$$" > "$lock") 2>/dev/null; then
            release_locks
            stop "an update started just now. Run this again in a few minutes."
        fi
        HELD="$HELD $lock"
    done
}

update_running() {
    for unit in virtues-update virtues-rollback; do
        systemctl is-active --quiet "$unit" 2>/dev/null && return 0
    done
    for lock in $LOCKS; do
        pid=$(cat "$lock" 2>/dev/null || true)
        [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && return 0
    done
    return 1
}

release_locks() {
    for lock in $HELD; do
        if [ "$(cat "$lock" 2>/dev/null)" = "$$" ]; then
            rm -f "$lock"
        fi
    done
    HELD=""
}

# While everything still runs: copy the releases from the system disk into
# their final place at the top of the data disk.
copy_releases() {
    rm -rf "$DATA/releases.partial" "$DATA/releases"
    rm -rf "$SHARE/staging/"update-* 2>/dev/null || true
    need_kb=$(du -skx "$SHARE" | cut -f1)
    need_kb=$((need_kb + need_kb / 10 + 102400))
    free_kb=$(df -Pk "$DATA" | awk 'NR==2 {print $4}')
    if [ "$free_kb" -lt "$need_kb" ]; then
        stop "the data disk has $((free_kb / 1024)) MB free and this needs $((need_kb / 1024)) MB."
    fi
    command -v diff >/dev/null || stop "diff is missing, so the copy can't be checked. Install it with: sudo apt install diffutils"
    say "Copying the releases to the data disk ($(du -shx "$SHARE" | cut -f1))…"
    mkdir -m 700 "$DATA/releases.partial"
    # -a keeps modes, owners, links and modification times. The updater picks
    # the rollback release by modification time, so those have to survive.
    cp -a "$SHARE/." "$DATA/releases.partial/"
    say "Checking the copy…"
    if ! diff -r --no-dereference "$SHARE" "$DATA/releases.partial" >/dev/null; then
        rm -rf "$DATA/releases.partial"
        stop "the copy didn't match the original, so it was deleted."
    fi
    chown root:root "$DATA/releases.partial"
    chmod 700 "$DATA/releases.partial"
    mv "$DATA/releases.partial" "$DATA/releases"
}

main "$@"
