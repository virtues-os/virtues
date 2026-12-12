#!/bin/sh
#
# data-disk-move-test.sh: run tools/move-releases-to-data-disk.sh against a
# server built like the hardware ones, and interrupt it at each step
# (VIR-457).
#
#   tools/data-disk-move-test.sh            every case
#   tools/data-disk-move-test.sh <case>...  only those (names below)
#
# It runs on a Mac or a Linux machine with Lima (`limactl`), in a VM of its
# own, never on a real server. A VM and not a container, because the cases
# need udev to mount the data disk by its label, a second disk, and a power
# cut. The VM is Ubuntu 24.04 with a 2 GB second disk, and is kept between
# runs: `limactl delete -f virtues-data-disk-test` and
# `limactl disk delete virtues-data-disk-test` remove it.
#
# Every case starts from the old installer's layout, rebuilt from nothing:
# the second disk formatted and labeled virtues-data, mounted at
# /var/lib/virtues from fstab, with Postgres 18's data, an env file, a lake
# folder and .claim-complete on it; two releases in /usr/local/share/virtues
# on the system disk; a stand-in virtues.service and virtues-embed.service
# running as the virtues account, which has passwordless sudo as the
# installer gives it; and virtues-firstboot.service enabled.
#
# The move is always started from a process inside virtues.service, the way
# the app's Terminal starts it. That is the case that left a server down for
# 16 hours on 2026-12-09.
#
# To stop the move at a step, the cases put wrappers for mv, mkdir, umount
# and sync first on the job's PATH (a drop-in, so the script is unchanged).
# A wrapper whose command matches /run/vdd/pause blocks until the case acts,
# and one matching /run/vdd/fail exits 1.

VM=${VDD_VM:-virtues-data-disk-test}
DISK_NAME=$VM
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/.." && pwd)

# The steps the cases stop at, in the order the move reaches them.
#   before-mkdir   services stopped, nothing moved yet
#   mid-data       some of the data renamed into state/, some not
#   after-fstab    fstab rewritten, mount units not yet written
#   after-umount   the old mount gone, the new ones not yet up
STOP_POINTS="before-mkdir mid-data after-fstab after-umount"
# The pattern a wrapped command has to start with, and how many matches to
# let through first. The job's first sync comes before the services stop.
pattern_for() {
    case "$1" in
        before-mkdir) echo "mkdir -m 755 /srv/virtues" ;;
        mid-data) echo "mv /srv/virtues/lake" ;;
        after-fstab) echo "sync" ;;
        after-umount) echo "umount --lazy /var/lib/virtues" ;;
    esac
}
skip_for() { [ "$1" = after-fstab ] && echo 1 || echo 0; }

# term-*: SIGTERM to the job at the step. power-*: the power goes at the
# step, before the move's last writes reach the disk, so the boot finds an
# older state. flushed-power-*: the power goes a few seconds later, after
# they have, so the boot finds the move half done.
ALL_CASES="from-terminal one-disk"
for p in $STOP_POINTS; do ALL_CASES="$ALL_CASES term-$p"; done
for p in $STOP_POINTS; do ALL_CASES="$ALL_CASES power-$p"; done
for p in $STOP_POINTS; do ALL_CASES="$ALL_CASES flushed-power-$p"; done
ALL_CASES="$ALL_CASES step-fails"

# ── Host ─────────────────────────────────────────────────────────────────────

say() { printf '%s\n' "$*"; }
die() { printf 'FAILED: %s\n' "$*" >&2; exit 1; }

guest() { limactl shell --workdir / "$VM" sudo sh /repo/tools/data-disk-move-test.sh guest "$@"; }

vm_up() {
    command -v limactl >/dev/null || die "this needs Lima (limactl). Install it with: brew install lima"
    if ! limactl list -q 2>/dev/null | grep -qx "$VM"; then
        say "Creating the VM $VM (Ubuntu 24.04, about 3 minutes the first time)…"
        limactl disk list 2>/dev/null | awk 'NR>1 {print $1}' | grep -qx "$DISK_NAME" ||
            limactl disk create "$DISK_NAME" --size 2GiB >/dev/null
        cfg=$(mktemp)
        cat > "$cfg" <<EOF
vmType: vz
cpus: 2
memory: 4GiB
disk: 20GiB
images:
  - location: "https://cloud-images.ubuntu.com/releases/24.04/release/ubuntu-24.04-server-cloudimg-arm64.img"
    arch: "aarch64"
  - location: "https://cloud-images.ubuntu.com/releases/24.04/release/ubuntu-24.04-server-cloudimg-amd64.img"
    arch: "x86_64"
mounts:
  - location: "$REPO"
    mountPoint: /repo
    writable: false
containerd:
  system: false
  user: false
additionalDisks:
  - name: $DISK_NAME
    format: false
EOF
        limactl start --tty=false --name="$VM" "$cfg" >/dev/null 2>&1 || die "limactl start $VM"
        rm -f "$cfg"
        say "Installing Postgres 18 and the stand-in services…"
        guest provision || die "provisioning the VM"
    elif [ "$(limactl list -f '{{.Status}}' "$VM")" != Running ]; then
        say "Starting the VM $VM…"
        limactl start --tty=false "$VM" >/dev/null 2>&1 || die "limactl start $VM"
    fi
}

# A power cut: the VM is stopped without shutting anything down, and started
# again. Its page cache is lost, as it would be.
power_cut() {
    say "  cutting the power…"
    limactl stop -f "$VM" >/dev/null 2>&1
    say "  booting again…"
    limactl start --tty=false "$VM" >/dev/null 2>&1 || die "the VM didn't start after the power cut"
}

run_case() {
    c=$1
    say "── $c"
    guest reset || return 1
    case "$c" in
        from-terminal)
            guest start-from-terminal && guest wait-job && guest expect new &&
                guest expect-firstboot-untouched || return 1
            say "  restarting the VM…"
            limactl stop "$VM" >/dev/null 2>&1
            limactl start --tty=false "$VM" >/dev/null 2>&1 || return 1
            guest wait-boot && guest expect new && guest run-again
            ;;
        one-disk)
            guest make-one-disk && guest start-from-terminal && guest wait-job && guest expect one-disk
            ;;
        term-*)
            p=${c#term-}
            guest arm pause "$(pattern_for "$p")" "$(skip_for "$p")" && guest start-from-terminal &&
                guest wait-paused && guest signal-job TERM && guest wait-job && guest expect old &&
                guest expect-firstboot-untouched
            ;;
        power-* | flushed-power-*)
            p=${c#*power-}
            case "$c" in flushed-*) guest arm flush yes ;; esac
            guest arm pause "$(pattern_for "$p")" "$(skip_for "$p")" && guest start-from-terminal &&
                guest wait-paused || return 1
            power_cut
            guest wait-boot && guest expect new
            ;;
        step-fails)
            guest arm fail "umount --lazy /var/lib/virtues" && guest start-from-terminal && guest wait-job &&
                guest expect old && guest expect-firstboot-untouched
            ;;
        *) say "  no such case: $c"; return 1 ;;
    esac
}

host_main() {
    cases=${*:-$ALL_CASES}
    vm_up
    passed=0
    failed=""
    for c in $cases; do
        if run_case "$c"; then
            say "  ok"
            passed=$((passed + 1))
        else
            say "  FAILED"
            failed="$failed $c"
            guest dump || true
        fi
    done
    say ""
    if [ -n "$failed" ]; then
        say "$passed passed. Failed:$failed"
        exit 1
    fi
    say "All $passed passed."
}

# ── Guest (inside the VM, as root) ───────────────────────────────────────────

DATA=/var/lib/virtues
SHARE=/usr/local/share/virtues
FSTAB_LINE="LABEL=virtues-data /var/lib/virtues ext4 defaults,nofail,x-systemd.device-timeout=300s 0 2"
T=/opt/vdd
PG=18

g_disk() {
    # The second disk: the one with no partitions and no mount.
    for d in /dev/vdb /dev/sdb /dev/vdc; do
        [ -b "$d" ] && ! lsblk -no MOUNTPOINT "$d" | grep -q . && { echo "$d"; return; }
    done
    echo "no second disk" >&2
    return 1
}

g_provision() {
    set -e
    export DEBIAN_FRONTEND=noninteractive
    if ! command -v pg_ctlcluster >/dev/null || ! [ -d /usr/lib/postgresql/$PG ]; then
        apt-get update -qq
        apt-get install -y -qq postgresql-common diffutils >/dev/null
        yes | /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh >/dev/null 2>&1
        apt-get install -y -qq postgresql-$PG >/dev/null
    fi
    id virtues >/dev/null 2>&1 || useradd --system --home-dir $DATA --shell /bin/sh virtues
    echo "virtues ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/virtues
    chmod 440 /etc/sudoers.d/virtues

    # A pristine cluster to copy onto the data disk at every reset.
    mkdir -p $T/bin
    if ! [ -d $T/pg-pristine ]; then
        systemctl stop postgresql.service "postgresql@$PG-main.service"
        cp -a /var/lib/postgresql $T/pg-pristine.partial
        mv $T/pg-pristine.partial $T/pg-pristine
        rm -rf /var/lib/postgresql
    fi

    # The stand-in for the virtues binary. `serve` is virtues.service: every
    # second it runs the command a case left in /run/vdd/terminal, the way
    # the app's Terminal runs a shell inside the service.
    cat > $T/virtues <<'EOF'
#!/bin/sh
case "$1" in
    --version) echo "virtues 0.0.0-test" ;;
    serve)
        while :; do
            if [ -f /run/vdd/terminal ]; then
                cmd=$(cat /run/vdd/terminal)
                rm -f /run/vdd/terminal
                sh -c "$cmd" > /run/vdd/terminal.out 2>&1 &
            fi
            sleep 1
        done
        ;;
    idle) exec sleep infinity ;;
esac
EOF
    chmod 755 $T/virtues
    echo "d /run/vdd 0777 root root -" > /etc/tmpfiles.d/vdd.conf
    systemd-tmpfiles --create /etc/tmpfiles.d/vdd.conf

    cat > /etc/systemd/system/virtues.service <<'EOF'
[Unit]
Description=stand-in for virtues.service
After=postgresql.service
[Service]
User=virtues
ExecStart=/usr/local/bin/virtues serve
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF
    cat > /etc/systemd/system/virtues-embed.service <<'EOF'
[Unit]
Description=stand-in for virtues-embed.service
[Service]
User=virtues
ExecStart=/usr/local/bin/virtues idle
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF
    # Like the real unit, it stays active after it runs. Each run adds a line
    # to /var/log/vdd-firstboot-runs.
    cat > /etc/systemd/system/virtues-firstboot.service <<'EOF'
[Unit]
Description=stand-in for virtues-firstboot.service
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/bin/sh -c 'date >> /var/log/vdd-firstboot-runs'
[Install]
WantedBy=multi-user.target
EOF

    # The wrappers that stop the move at a step.
    for cmd in mv mkdir umount sync; do
        cat > $T/bin/$cmd <<EOF
#!/bin/sh
line="$cmd \$*"
for mode in pause fail; do
    f=/run/vdd/\$mode
    [ -f "\$f" ] || continue
    case "\$line" in
        "\$(cat "\$f")"*)
            # /run/vdd/skip: how many matches to let through first.
            n=\$(cat /run/vdd/skip 2>/dev/null || echo 0)
            if [ "\$n" -gt 0 ]; then
                echo \$((n - 1)) > /run/vdd/skip
                continue
            fi
            rm -f "\$f"
            if [ \$mode = fail ]; then echo "test: failing '\$line'" >&2; exit 1; fi
            # flush: everything so far reaches the disk before the power cut.
            [ -f /run/vdd/flush ] && /usr/bin/sync
            touch /run/vdd/paused
            exec sleep infinity
            ;;
    esac
done
exec /usr/bin/$cmd "\$@"
EOF
        chmod 755 $T/bin/$cmd
    done
    for unit in virtues-data-disk.service virtues-data-disk-boot.service; do
        mkdir -p /etc/systemd/system/$unit.d
        printf '[Service]\nEnvironment=PATH=%s/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n' $T \
            > /etc/systemd/system/$unit.d/test-wrappers.conf
    done
    systemctl daemon-reload
}

# Tear down whatever layout the last case left and build the old one.
g_reset() {
    set -e
    disk=$(g_disk_any)
    systemctl stop virtues-data-disk.service virtues-data-disk-boot.service 2>/dev/null || true
    systemctl stop virtues.service virtues-embed.service postgresql.service "postgresql@$PG-main.service" 2>/dev/null || true
    systemctl disable -q virtues-data-disk-boot.service var-lib-virtues.mount usr-local-share-virtues.mount 2>/dev/null || true
    systemctl stop var-lib-virtues.mount usr-local-share-virtues.mount srv-virtues.mount 2>/dev/null || true
    rm -f /etc/systemd/system/virtues-data-disk.service /etc/systemd/system/virtues-data-disk-boot.service \
        /etc/systemd/system/var-lib-virtues.mount /etc/systemd/system/usr-local-share-virtues.mount \
        /etc/systemd/system/*.before-virtues-data-disk /etc/fstab.before-virtues-data-disk
    for m in $SHARE $DATA /srv/virtues; do
        while mountpoint -q $m; do umount -l $m; done
    done
    grep -v '^LABEL=virtues-data' /etc/fstab > /etc/fstab.tmp && mv /etc/fstab.tmp /etc/fstab
    echo "$FSTAB_LINE" >> /etc/fstab
    rm -rf /srv/virtues $SHARE $SHARE.old /usr/local/lib/virtues /run/vdd/*
    systemctl daemon-reload
    systemctl reset-failed 2>/dev/null || true

    wipefs -qa "$disk"
    mkfs.ext4 -q -F -L virtues-data "$disk"
    # udev misses the new label when the disk was mounted a moment ago.
    udevadm trigger --action=change --settle "$disk"
    mkdir -p $DATA
    systemctl daemon-reload
    systemctl start var-lib-virtues.mount
    mountpoint -q $DATA

    # The data, on the data disk.
    cp -a $T/pg-pristine $DATA/postgresql
    ln -sfn $DATA/postgresql /var/lib/postgresql
    printf 'DATABASE_URL=postgres://virtues@localhost/virtues\nVIRTUES_ENCRYPTION_KEY=test-only\n' > $DATA/virtues.env
    mkdir -p $DATA/lake/2026 $DATA/models
    head -c 4000000 /dev/urandom > $DATA/lake/2026/blob
    echo "invented test note" > $DATA/lake/2026/note.txt
    touch $DATA/.claim-complete
    chown -R virtues:virtues $DATA
    chown -R postgres:postgres $DATA/postgresql
    chown root:root $DATA/.claim-complete

    # Two releases on the system disk, the older one first.
    for r in r1 r2; do
        mkdir -p $SHARE/releases/$r/skills $SHARE/releases/$r/skills-bin $SHARE/releases/$r/web
        cp $T/virtues $SHARE/releases/$r/virtues
        head -c 3000000 /dev/urandom > $SHARE/releases/$r/skills-bin/tool
        echo "<html></html>" > $SHARE/releases/$r/web/index.html
        sleep 1
    done
    ln -sfn $SHARE/releases/r2 $SHARE/current
    ln -sfn ../share/virtues/current/virtues /usr/local/bin/virtues

    systemctl enable -q virtues.service virtues-embed.service virtues-firstboot.service
    # Active, as it is on a server after boot. Its runs are counted from here.
    systemctl restart virtues-firstboot.service
    : > /var/log/vdd-firstboot-runs
    systemctl start postgresql.service
    su postgres -c "psql -qc 'CREATE TABLE notes (id int); INSERT INTO notes SELECT generate_series(1, 1000);'" >/dev/null
    systemctl start virtues.service virtues-embed.service

    # What every case checks the data against afterwards.
    (cd $DATA && find . -path ./postgresql -prune -o -type f -print | sort | xargs sha256sum) > $T/expected-files
    echo 1000 > $T/expected-rows
    # A power cut in the case must not take this layout back with it.
    sync
}

g_disk_any() {
    # The labeled disk if there is one, otherwise the blank second disk.
    d=$(blkid -L virtues-data 2>/dev/null) && { echo "$d"; return; }
    g_disk
}

g_make_one_disk() {
    systemctl stop virtues.service virtues-embed.service postgresql.service "postgresql@$PG-main.service"
    systemctl stop var-lib-virtues.mount 2>/dev/null || umount -l $DATA
    grep -v '^LABEL=virtues-data' /etc/fstab > /etc/fstab.tmp && mv /etc/fstab.tmp /etc/fstab
    systemctl daemon-reload
}

g_arm() {
    echo "${3:-0}" > /run/vdd/skip
    echo "$2" > /run/vdd/"$1"
}

# Start the move the way the app's Terminal does: as the virtues account,
# with sudo, from a process inside virtues.service.
g_start_from_terminal() {
    systemctl is-active -q virtues.service || systemctl start virtues.service
    pid=$(systemctl show -p MainPID --value virtues.service)
    grep -q "/virtues.service\$" /proc/"$pid"/cgroup 2>/dev/null ||
        { echo "  the stand-in virtues.service isn't running"; return 1; }
    cp /repo/tools/move-releases-to-data-disk.sh /run/vdd/move.sh
    chmod 644 /run/vdd/move.sh
    rm -f /run/vdd/terminal.out
    date '+%Y-%m-%d %H:%M:%S' > /run/vdd/since
    # The command records its own cgroup and user first, so the case can show
    # it ran inside the service, as virtues.
    echo 'echo "ran in $(cut -d: -f3 /proc/self/cgroup) as $(id -un)"; sudo sh /run/vdd/move.sh' > /run/vdd/terminal
    i=0
    while [ -f /run/vdd/terminal ] && [ $i -lt 20 ]; do sleep 1; i=$((i + 1)); done
    sleep 2
    sed 's/^/  terminal: /' /run/vdd/terminal.out
    grep -q "^ran in /system.slice/virtues.service as virtues\$" /run/vdd/terminal.out
}

wait_for() {
    what=$1 limit=$2
    shift 2
    i=0
    until "$@"; do
        i=$((i + 2))
        [ $i -lt "$limit" ] || { echo "  gave up after ${limit}s waiting for $what"; return 1; }
        [ $((i % 20)) -eq 0 ] && echo "  still waiting for $what (${i}s)…"
        sleep 2
    done
}

job_done() {
    case "$(systemctl show -p ActiveState --value virtues-data-disk.service)" in
        activating | active | reloading | deactivating) return 1 ;;
    esac
    return 0
}
boot_done() {
    s=$(systemctl is-system-running 2>/dev/null)
    [ "$s" = running ] || [ "$s" = degraded ]
}

g_wait_job() {
    wait_for "the job to end" 300 job_done || return 1
    journalctl -q -u virtues-data-disk.service --since "$(cat /run/vdd/since)" -o cat --no-pager | sed 's/^/  job: /'
}
g_wait_paused() { wait_for "the move to reach the step" 300 test -f /run/vdd/paused; }
g_wait_boot() {
    wait_for "boot to finish" 300 boot_done || return 1
    journalctl -q -b -u virtues-data-disk-boot.service -o cat --no-pager | sed 's/^/  boot unit: /'
}
g_signal_job() { systemctl kill --signal="$1" virtues-data-disk.service; }

fails=0
check() {
    if eval "$2"; then
        echo "  ✓ $1"
    else
        echo "  ✗ $1"
        fails=$((fails + 1))
    fi
}
fsroot() { findmnt -no FSROOT --mountpoint "$1" 2>/dev/null | tail -1; }

g_expect() {
    want=$1
    # Give units started with --no-block a moment.
    wait_for "the services" 60 systemctl is-active -q virtues.service virtues-embed.service "postgresql@$PG-main.service" || true
    case "$want" in
        new)
            check "the data is mounted from state/" '[ "$(fsroot $DATA)" = /state ]'
            check "the releases are mounted from releases/" '[ "$(fsroot $SHARE)" = /releases ]'
            check "fstab mounts the disk at /srv/virtues" 'grep -q "^LABEL=virtues-data /srv/virtues " /etc/fstab'
            check "every release file is owned by root" '[ -z "$(find /srv/virtues/releases ! -user root)" ]'
            check ".claim-complete is at the top of the disk" '[ -e /srv/virtues/.claim-complete ]'
            check "the system disk no longer holds the releases" \
                'mkdir -p /mnt/sysdisk && mount --bind / /mnt/sysdisk && [ -z "$(ls -A /mnt/sysdisk$SHARE)" ] && [ ! -e /mnt/sysdisk$SHARE.old ]; r=$?; umount /mnt/sysdisk; [ $r -eq 0 ]'
            check "virtues-firstboot is turned off" '! systemctl is-enabled -q virtues-firstboot.service'
            check "the mount units are enabled" 'systemctl is-enabled -q var-lib-virtues.mount usr-local-share-virtues.mount'
            ;;
        old)
            check "the data disk is mounted whole at $DATA" '[ "$(fsroot $DATA)" = / ]'
            check "fstab is the original" 'grep -qx "$FSTAB_LINE" /etc/fstab && ! grep -q "/srv/virtues" /etc/fstab'
            check "nothing is mounted at /srv/virtues" '! mountpoint -q /srv/virtues'
            check "there is no state/ on the disk" '[ ! -e $DATA/state ]'
            check "the releases are on the system disk" '! mountpoint -q $SHARE && [ -L $SHARE/current ]'
            check "no mount units were left" '[ ! -e /etc/systemd/system/var-lib-virtues.mount ] && [ ! -e /etc/systemd/system/usr-local-share-virtues.mount ]'
            check "virtues-firstboot is on again" 'systemctl is-enabled -q virtues-firstboot.service'
            ;;
        one-disk)
            check "the job says there is nothing to move" 'grep -q "one disk" /run/vdd/terminal.out'
            check "no job was written" '[ ! -e /etc/systemd/system/virtues-data-disk.service ]'
            systemctl start postgresql.service virtues.service virtues-embed.service
            return $fails
            ;;
    esac
    check "the move doesn't run again at boot" '! systemctl is-enabled -q virtues-data-disk-boot.service'
    check "virtues, virtues-embed and Postgres are running" \
        'systemctl is-active -q virtues.service virtues-embed.service "postgresql@$PG-main.service"'
    check "the program runs from the release" '/usr/local/bin/virtues --version >/dev/null'
    check "every data file is there and unchanged" \
        '(cd $DATA && find . -path ./postgresql -prune -o -type f ! -name .virtues-data-disk-move -print | sort | xargs sha256sum) | cmp -s - $T/expected-files'
    check "Postgres still has every row" \
        '[ "$(su postgres -c "psql -tAc \"SELECT count(*) FROM notes\"" 2>/dev/null)" = "$(cat $T/expected-rows)" ]'
    check "no move marker was left" '[ ! -e $DATA/.virtues-data-disk-move ]'
    return $fails
}

# Without a reboot in the case, nothing may run virtues-firstboot.
g_expect_firstboot_untouched() {
    check "virtues-firstboot didn't run during the move" '[ ! -s /var/log/vdd-firstboot-runs ]'
    return $fails
}

g_run_again() {
    out=$(sh /repo/tools/move-releases-to-data-disk.sh 2>&1)
    echo "  second run: $out"
    case "$out" in Already\ done*) ;; *) return 1 ;; esac
}

g_dump() {
    echo "  ── state for the failed case"
    findmnt -no TARGET,SOURCE,FSROOT $DATA $SHARE /srv/virtues 2>/dev/null | sed 's/^/  mount: /'
    grep virtues-data /etc/fstab | sed 's/^/  fstab: /'
    systemctl --no-legend list-units --all 'virtues*' 'postgresql*' '*virtues*.mount' | sed 's/^/  unit: /'
    journalctl -q -b -u virtues-data-disk.service -u virtues-data-disk-boot.service -o cat --no-pager | tail -15 | sed 's/^/  log: /'
}

guest_main() {
    cmd=$1
    shift
    case "$cmd" in
        provision) g_provision ;;
        reset) g_reset ;;
        make-one-disk) g_make_one_disk ;;
        arm) g_arm "$@" ;;
        start-from-terminal) g_start_from_terminal ;;
        wait-job) g_wait_job ;;
        wait-paused) g_wait_paused ;;
        wait-boot) g_wait_boot ;;
        signal-job) g_signal_job "$@" ;;
        expect) g_expect "$@" ;;
        expect-firstboot-untouched) g_expect_firstboot_untouched ;;
        run-again) g_run_again ;;
        dump) g_dump ;;
        *) echo "unknown guest command: $cmd" >&2; exit 2 ;;
    esac
}

if [ "${1:-}" = guest ]; then
    shift
    guest_main "$@"
else
    host_main "$@"
fi
