#!/bin/sh
#
# move-releases-to-data-disk.sh: give a server with a separate data disk the
# layout where updates fit and the service account can't touch its programs
# (VIR-457).
#
#   curl -fsSL https://raw.githubusercontent.com/virtues-os/virtues/wave/tools/move-releases-to-data-disk.sh -o /tmp/move-releases-to-data-disk.sh && sudo sh /tmp/move-releases-to-data-disk.sh
#
# The update's repair pass (`system_repairs.rs`, `data_disk_layout`) runs this
# same file, built into the binary.
#
# Who needs it: servers Virtues shipped as hardware boot from a small system
# disk (7.5 GB), a card or a partition of the NVMe drive, and mount a data
# disk or partition labeled virtues-data at /var/lib/virtues. Releases live
# in /usr/local/share/virtues on the system disk, and an update stops
# fitting there once it fills. "card" below means that system disk.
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
# Who runs the move: never the process that started this script. The move
# stops the Virtues services, and the app's Terminal is part of
# virtues.service, so a move run from there would be stopped with the service,
# between the stop and the start, and the server would stay down. Started
# anywhere but inside virtues-data-disk.service, this script copies itself to
# /usr/local/lib/virtues, writes that job, starts it and exits. The job runs
# this file again and does the move. That is also why it runs from a file and
# not from a pipe: a piped script has no file to copy.
#
# Steps the job takes: copy the releases to the data disk while everything
# runs, then stop the Virtues services and Postgres, move the data into
# state/ (a rename on the same disk), point fstab at /srv/virtues, add the
# two bind mounts as systemd units, and start everything again. Services are
# down for seconds.
#
# What happens when it is interrupted: a failed step, a signal, or an exit of
# any other kind after the services stop puts everything back and starts them
# again. A power cut or a SIGKILL can't be caught, so a second unit,
# virtues-data-disk-boot.service, is enabled until the server is in the old
# layout or the new one. It runs this file at boot, ordered before the
# services, and undoes or finishes the move before anything starts.
#
# It also turns off virtues-firstboot.service, which the old installer left
# running at every boot, before it stops anything. That script treats a data
# disk with no .claim-complete at its top as half set up: it copies a starter
# virtues.env onto it, and wipes it if it also needed a filesystem repair. So
# the marker never leaves the top of the disk either. state/ gets a copy.
#
# Servers that ran an earlier version of this script (releases in
# /var/lib/virtues/install, as a symlink or a bind mount) are converted.
#
# It changes nothing and says why when: the server has one disk, its data
# disk isn't the one Virtues set up, the layout is already done, the data
# disk is mounted noexec, or it lacks room. It waits for a running update to
# finish.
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
BOOT_UNIT=virtues-data-disk-boot.service
SCRIPT_PATH=/usr/local/lib/virtues/move-releases-to-data-disk.sh
FIRSTBOOT=virtues-firstboot.service
LOCKS="/run/virtues-update.lock /run/virtues-upgrade.lock"
# Made first in state/, so a move cut off after one rename is still known as
# this script's.
MARKER=.virtues-data-disk-move

main() {
    set -eu
    # Unit files, fstab and the new folders must not come out writable by
    # others, whatever umask this was started with.
    umask 022
    HELD=""
    STOPPED=""
    STEP=0
    # before: nothing is stopped. moving: services are stopped and the disk
    # is between layouts, so any exit puts everything back. done: the new
    # layout is up. settled: rollback has run.
    PHASE=before
    FROM=""
    FIRSTBOOT_WAS_ON=no

    [ "$(uname -s)" = Linux ] || finish "This is only for Linux servers."
    [ "$(id -u)" -eq 0 ] || stop "run it as root, with sudo in front."
    command -v systemctl >/dev/null || stop "this server has no systemd."

    trap on_exit EXIT
    trap 'exit 130' INT TERM HUP

    if layout_done; then
        rm -rf "$SHARE.old"
        finish "Already done: your data is in $STATE and the releases in $RELEASES."
    fi
    # A run cut off after fstab was rewritten has the disk at $DISK.
    interrupted=no
    if [ "$(fstab_lines "$DISK")" -eq 1 ]; then
        interrupted=yes
    else
        preflight
    fi

    in_job || hand_off

    if [ "$interrupted" = yes ]; then
        finish_interrupted
    fi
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
        # The update's state-ownership repair gives everything under $DATA to
        # the service account, these programs included. -h: a link's own
        # owner, never its target's.
        chown -hR root:root "$DATA/install"
    fi

    phase_b
}

# The checks that only read. They answer where the command was typed, before
# anything is handed to the job.
preflight() {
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
}

# Whether this process is the job, started now or at boot. Read from the
# cgroup and not from an argument, so nothing typed at a shell inside
# virtues.service can run the move there.
in_job() { grep -qE "/(${SELF_UNIT%.service}|${BOOT_UNIT%.service})\.service\$" /proc/self/cgroup 2>/dev/null; }

job_running() {
    for unit in "$SELF_UNIT" "$BOOT_UNIT"; do
        case "$(systemctl show -p ActiveState --value "$unit" 2>/dev/null || true)" in
            activating | active | reloading) return 0 ;;
        esac
    done
    return 1
}

# Install this file and the two units, start the job, and stop here.
hand_off() {
    since=$(date '+%Y-%m-%d %H:%M:%S')
    if job_running; then
        say "The move is already running as $SELF_UNIT."
        follow "$since"
        exit 0
    fi
    [ -f "$0" ] && grep -q '^# move-releases-to-data-disk.sh:' "$0" 2>/dev/null ||
        stop "this has to run from a file, not a pipe. Download it with 'curl -o <file>', then run 'sudo sh <file>'."
    mkdir -p "${SCRIPT_PATH%/*}"
    if ! [ "$0" -ef "$SCRIPT_PATH" ]; then
        # A new file renamed into place: a job still reading the old one
        # keeps the old one.
        cp "$0" "$SCRIPT_PATH.new"
        chmod 755 "$SCRIPT_PATH.new"
        mv -f "$SCRIPT_PATH.new" "$SCRIPT_PATH"
    fi
    write_job || stop "could not write $UNITS_DIR/$SELF_UNIT."
    write_boot_unit || stop "could not write $UNITS_DIR/$BOOT_UNIT."
    systemctl daemon-reload
    systemctl reset-failed "$SELF_UNIT" 2>/dev/null || true
    # Enabled before the job starts, and turned off by the job itself once
    # the server is in one layout or the other (settle_job).
    systemctl enable "$BOOT_UNIT" >/dev/null 2>&1 || stop "could not enable $BOOT_UNIT."
    # On the disk before anything moves, or a power cut can lose it.
    sync
    if ! systemctl start --no-block "$SELF_UNIT"; then
        systemctl disable "$BOOT_UNIT" >/dev/null 2>&1 || true
        stop "could not start $SELF_UNIT."
    fi
    say "Started the move as $SELF_UNIT, outside virtues.service."
    say "The Virtues services stop for a few seconds. If you are in the app's Terminal, it drops and reconnects."
    say "To read what it did: journalctl -u $SELF_UNIT"
    follow "$since"
    exit 0
}

# Print the job's output at a terminal until the job ends. The job doesn't
# depend on this: when the services stop, a Terminal inside virtues.service
# ends, and this with it.
follow() {
    [ -t 1 ] || return 0
    journalctl -u "$SELF_UNIT" -f -o cat --since "$1" 2>/dev/null &
    follower=$!
    sleep 2
    while job_running; do
        sleep 2
    done
    sleep 1
    kill "$follower" 2>/dev/null || true
}

# The job that does the move now. It has no order against the services: it
# waits for a running update, and that update starts virtues.service, which
# would wait for a job ordered before it. Neither would ever finish.
write_job() {
    cat > "$UNITS_DIR/$SELF_UNIT" <<EOF
# Written by tools/move-releases-to-data-disk.sh (VIR-457).
[Unit]
Description=Virtues: move the data disk to the layout where updates fit (VIR-457)

[Service]
Type=oneshot
ExecStart=/bin/sh $SCRIPT_PATH
# It waits up to an hour for a running update to finish, and copying the
# releases off the card can take minutes.
TimeoutStartSec=2h
EOF
}

# The same file, run at boot while a move is unfinished. Ordered before every
# Virtues and Postgres unit this server has, so none of them starts on a
# half-moved disk. Only a boot starts it, so the order never holds a running
# server up. A unit this one starts would wait for it to end, which is why
# every start in this script is --no-block. It runs after virtues-firstboot,
# which has no order of its own and checks the disk's top for .claim-complete:
# the move turns it off, but a power cut during the copy comes before that.
write_boot_unit() {
    before=$(systemctl list-units --type=service,timer --all --no-legend --plain 'virtues*' 'postgresql*' 2>/dev/null |
        awk '{print $1}' | grep -vE "^(virtues-update|virtues-rollback|virtues-auto-update|virtues-firstboot|virtues-data-disk)" | tr '\n' ' ' || true)
    cat > "$UNITS_DIR/$BOOT_UNIT" <<EOF
# Written by tools/move-releases-to-data-disk.sh (VIR-457).
[Unit]
Description=Virtues: undo or finish an interrupted data disk move (VIR-457)
After=local-fs.target virtues-firstboot.service
Before=$before

[Service]
Type=oneshot
ExecStart=/bin/sh $SCRIPT_PATH
TimeoutStartSec=30min

[Install]
WantedBy=multi-user.target
EOF
}

# Runs on every exit. Nothing between the stop and the start may leave the
# services down, whatever ends this process short of SIGKILL or a power cut;
# those two are picked up at the next boot.
on_exit() {
    code=$?
    trap - EXIT
    trap '' INT TERM HUP
    set +e
    case "$PHASE" in
        moving)
            printf 'Stopped partway through the move, so everything is being put back.\n' >&2
            rollback
            ;;
        done) start_stopped ;;
    esac
    release_locks
    if in_job; then
        settle_job
    fi
    exit "$code"
}

# Turn the boot unit off once the server is in one layout or the other.
# Anything in between leaves it enabled, and the next boot runs it. The
# first sync puts that layout (fstab above all) on the disk before the unit
# that would repair it is turned off: a power cut can lose writes the disk
# hasn't received, and with them the layout this just checked.
settle_job() {
    sync
    if layout_done || old_layout_intact; then
        systemctl disable "$BOOT_UNIT" >/dev/null 2>&1
        sync
    fi
}

old_layout_intact() {
    [ "$(fstab_lines "$DATA")" -eq 1 ] && mountpoint -q "$DATA" &&
        [ "$(findmnt -no FSROOT --mountpoint "$DATA" 2>/dev/null | tail -1)" = / ] &&
        ! { [ -d "$DATA/state" ] && is_ours state; }
}

# Services down: move the data, re-point the disk, mount, start again.
phase_b() {
    PHASE=moving
    if systemctl is-enabled --quiet "$FIRSTBOOT" 2>/dev/null; then
        systemctl disable "$FIRSTBOOT" >/dev/null 2>&1 || fail "turning off $FIRSTBOOT"
        FIRSTBOOT_WAS_ON=yes
    fi
    step sync

    say "Stopping the Virtues services and Postgres…"
    # Timers too: one could start a job, a backup say, while the data moves.
    # Not virtues-firstboot: its unit stays active after it runs at boot
    # (RemainAfterExit), so stopping it would mean starting it again at the
    # end, and its script would run against the moved disk.
    STOPPED=$(systemctl list-units --type=service,timer --state=active --no-legend --plain 'virtues*' 'postgresql*' |
        awk '{print $1}' | grep -vE "^(virtues-update|virtues-rollback|virtues-firstboot|virtues-data-disk)" || true)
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
    step touch "$STATE/$MARKER"
    step chown "$root_owner" "$STATE"
    step chmod "$root_mode" "$STATE"
    for entry in "$DISK"/* "$DISK"/.[!.]* "$DISK"/..?*; do
        [ -e "$entry" ] || [ -L "$entry" ] || continue
        case "${entry##*/}" in
            lost+found | state | releases | install | releases.partial | .claim-complete) continue ;;
        esac
        step mv "$entry" "$STATE/"
    done
    if [ -e "$DISK/.claim-complete" ]; then
        step cp -p "$DISK/.claim-complete" "$STATE/.claim-complete"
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
    # The new fstab is on the disk before the mount units exist. A unit file
    # named for $DATA replaces the mount fstab would make there, so with the
    # old fstab and that unit nothing would mount the disk at boot.
    step sync
    [ -f "$UNITS_DIR/$SHARE_UNIT" ] && step cp -p "$UNITS_DIR/$SHARE_UNIT" "$UNITS_DIR/$SHARE_UNIT.before-virtues-data-disk"
    write_unit "$STATE_UNIT" "Your Virtues data, on the data disk" "$STATE" "$DATA" || fail "writing $UNITS_DIR/$STATE_UNIT"
    write_unit "$SHARE_UNIT" "Virtues releases, on the data disk" "$RELEASES" "$SHARE" || fail "writing $UNITS_DIR/$SHARE_UNIT"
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
    PHASE=done
    rm -f "$UNITS_DIR/$SHARE_UNIT.before-virtues-data-disk" "$STATE/$MARKER"
    if [ "$FIRSTBOOT_WAS_ON" = yes ]; then
        say "Turned off $FIRSTBOOT, which the old installer left running at every boot."
    fi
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
    # Nothing interrupts this once it has begun.
    trap '' INT TERM HUP
    PHASE=settled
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
        rm -f "$STATE/$MARKER"
        for entry in "$STATE"/* "$STATE"/.[!.]* "$STATE"/..?*; do
            [ -e "$entry" ] || [ -L "$entry" ] || continue
            # .claim-complete lands on the copy that never left the top.
            mv -f "$entry" "$DISK/"
        done
        rmdir "$STATE"
    fi
    # The copy is at $RELEASES once the disk's top is bound at $DISK (step
    # 1), and at $DATA/releases before that.
    [ "$FROM" = card ] && rm -rf "$RELEASES" "$DATA/releases"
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
    # Only what this run turned off. A run resumed at boot no longer knows,
    # and leaves it off.
    if [ "$FIRSTBOOT_WAS_ON" = yes ]; then
        systemctl enable "$FIRSTBOOT" >/dev/null 2>&1
    fi
    start_stopped
}

# --no-block: at boot these units are ordered after this script's unit
# (write_boot_unit), so a start that waited would wait for the script to end.
start_stopped() {
    if [ -n "$STOPPED" ]; then
        say "Starting $(echo "$STOPPED" | tr '\n' ' ')…"
        # shellcheck disable=SC2086
        systemctl start --no-block $STOPPED || say "A service couldn't be started. Check it with: systemctl status 'virtues*' 'postgresql*'"
        STOPPED=""
    fi
}

fstab_lines() { awk -v s="$LABEL_SPEC" -v t="$1" '$1 == s && $2 == t' "$FSTAB" | wc -l; }

# A run cut off after fstab was rewritten (a power cut, say): the disk now
# mounts at $DISK, so bring the bind mounts up and finish. The cut can have
# come before the mount units were written or before the releases folder on
# the card was set aside, so both are done here when they are missing.
finish_interrupted() {
    say "Finishing a move that was interrupted…"
    [ -d "$STATE" ] && [ -d "$RELEASES" ] ||
        stop "$FSTAB mounts the disk at $DISK, but $STATE and $RELEASES aren't both there. $FSTAB_BACKUP is the version from before."
    [ -f "$UNITS_DIR/$STATE_UNIT" ] ||
        write_unit "$STATE_UNIT" "Your Virtues data, on the data disk" "$STATE" "$DATA" || stop "could not write $UNITS_DIR/$STATE_UNIT."
    [ -f "$UNITS_DIR/$SHARE_UNIT" ] ||
        write_unit "$SHARE_UNIT" "Virtues releases, on the data disk" "$RELEASES" "$SHARE" || stop "could not write $UNITS_DIR/$SHARE_UNIT."
    systemctl daemon-reload
    mountpoint -q "$SHARE" && [ "$(findmnt -no FSROOT --mountpoint "$SHARE" | tail -1)" != /releases ] && umount --lazy "$SHARE"
    mountpoint -q "$DATA" && [ "$(findmnt -no FSROOT --mountpoint "$DATA" | tail -1)" != /state ] && umount --lazy "$DATA"
    if ! mountpoint -q "$SHARE"; then
        if [ -L "$SHARE" ]; then
            rm "$SHARE"
        elif [ -d "$SHARE/releases" ]; then
            # Still the card's copy. Mounted over, it would keep its space
            # on the card for good.
            rm -rf "$SHARE.old"
            mv "$SHARE" "$SHARE.old"
        fi
        mkdir -p -m 755 "$SHARE"
    fi
    systemctl start "$STATE_UNIT" "$SHARE_UNIT" 2>/dev/null || true
    if layout_done && "$SHARE/current/virtues" --version >/dev/null 2>&1; then
        systemctl enable "$STATE_UNIT" "$SHARE_UNIT" >/dev/null 2>&1 || true
        systemctl disable "$FIRSTBOOT" >/dev/null 2>&1 || true
        rm -rf "$SHARE.old"
        rm -f "$STATE/$MARKER"
        # What is enabled, not a wildcard: that would also start this script's
        # own units and the first-boot unit just turned off.
        units=$(systemctl list-unit-files --state=enabled --no-legend --plain 'virtues*' 'postgresql*' |
            awk '{print $1}' | grep -vE "^(virtues-update|virtues-rollback|virtues-firstboot|virtues-data-disk)|@\." || true)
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
    rm -f "$DATA/state/$MARKER"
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
fail() { printf 'Failed: %s\n' "$*" >&2; rollback; printf 'Nothing changed: a step failed (%s), so everything was put back.\n' "$*" >&2; exit 1; }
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
        # The marker made first in it, or what a version without the marker
        # had moved there, or nothing at all (cut off before the marker).
        state)
            [ -e "$DATA/state/$MARKER" ] || [ -f "$DATA/state/virtues.env" ] || [ -d "$DATA/state/lake" ] ||
                [ -z "$(ls -A "$DATA/state" 2>/dev/null)" ]
            ;;
        *) false ;;
    esac
}

write_unit() {
    cat > "$UNITS_DIR/$1" <<EOF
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
# is reclaimed. This waits for a running update to finish, because the
# repair pass starts the job from inside one.
take_locks() {
    waited=0
    while update_running; do
        [ "$waited" -gt 0 ] || say "Waiting for the running update to finish…"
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
    chown -hR root:root "$DATA/releases.partial"
    chmod 700 "$DATA/releases.partial"
    mv "$DATA/releases.partial" "$DATA/releases"
}

main "$@"
