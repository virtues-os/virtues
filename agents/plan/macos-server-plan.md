# The server on a Mac, and moving a server to another machine

Status: planned 2026-11-23. Slice 1 is partly built. Slice 4 is built: on
2026-11-28 an unsigned build installed, paired, installed again over the
top and uninstalled on a macOS 26 CI runner (`install-test.yml`). No signed
release has been built, the release workflow has not run since it gained
its macOS row, and nothing has run on a person's own Mac. `git log` says
what landed.

Two things in one plan, because the second depends on the first: the Virtues
server running on a Mac, installed by the same one-liner as on Linux, and a
guided move that carries a server from one machine to another (a laptop to a
Mac mini, a Mac to a Linux box, or Linux to Linux). The server is its own
program, outside the Virtues app. When someone picks "This Mac, for now" in
Setup, the app runs the same install on that Mac and then pairs with the
server it installed. Setup for a server you install yourself is
[onboarding-diy-plan.md](onboarding-diy-plan.md); the console socket this
plan relies on is [local-access-plan.md](local-access-plan.md).

## What the owner decided

On 2026-11-23:

- "macos server, same install. should be pretty easy once we clean up the
  installer and allow windows/linux/mac alike."
- The guided move from a laptop to a server is very much needed.
- One recommended dedicated machine: a mini computer, a Mac mini or a small
  PC. A laptop works to start on, and the move takes the server to the mini
  computer later.
- No Docker, OrbStack or virtual machine on a Mac. The server runs on macOS
  itself.
- When someone picks "This Mac, for now" in Setup, the app installs the
  server: "if user selects 'This computer, for now' it should install it."
  Mac first; the Mac app is where that person already is.

Windows is a later backend of the same split (see the last section).

## Who this is for

- **Narrative seeker.** A Mac they already own can be the server tonight,
  and a move to a mini computer later carries every day page, thread, note
  and the assistant's memory. Nothing is set up a second time.
- **Quantified self.** Every stream moves with its history. Devices keep
  collecting during the move and send what they kept once it ends, so a
  chart has no gap at the move.
- **Tech prosumer.** A Mac mini server from the same one-line install, and a
  move between machines that takes one code and no file copying.
- **Recovery.** The record of progress and setbacks arrives intact, and the
  move's screens show steps and a progress bar, never a count of what was
  moved.
- **Data sovereign.** The server runs on hardware they own, from the same
  script they can read first. The move goes machine to machine, encrypted to
  a key only the new machine has, and the manual says what the relay carries
  if it is used. No screen marks anything as on or off the server.

## What exists today

The server and installer assume Linux and systemd throughout. Counted in
committed Rust on 2026-11-23, before slice 1:

| Assumption | Mentions |
|---|---|
| `/var/lib/virtues` | 113 in 41 files |
| `systemctl` | 98 in 25 files |
| `systemd-run` | 43 in 7 files |
| `/etc/systemd/system` | 23 in 8 files |
| `journalctl` | 22 in 10 files |
| `/run/postgresql` | 10 in 6 files |
| `/proc/` | 43 in 19 files |

The ones that shape the design:

- **One state root, read from the manifest (slice 1).** `paths::data_dir`
  reads the state root from the install manifest. The folders under it (the
  lake, maps, code, authored applets, publications, backgrounds, the backup
  recipient) go through `paths::state_path`, which falls back to a folder in
  the checkout only in a debug build. `relay.rs` turns the default relay on
  when the env file exists at `box_env::installed_path`, and the CLI's switch
  to the service user asks the same question. The service user's name comes
  from `install_manifest::service_user`.
- **The manifest is the right home.** `install_manifest.rs` reads
  `<prefix>/share/virtues/install.json`, which only the installer writes
  (`write_install_manifest` in `tools/virtues-installer/src/install.rs`). It
  records the profile, the units, extra files, the state root and firewall
  rules. `cli/uninstall.rs` and `cli/upgrade.rs` read the unit list there.
- **Root comes from sudo.** The installer gives the `virtues` user
  passwordless sudo (`/etc/sudoers.d/virtues`, `create_user`), and the server
  uses it for updates (`sudo -n systemd-run … virtues prepare` in
  `api/updates.rs`), for the sandbox, and for the owner's admin shell (the web
  terminal and the admin applet's `sudo_shell`).
  [build/deployment.md](../build/deployment.md) ("Privilege") says why.
- **The sandbox is systemd.** `sandbox::Unit` builds a transient unit's
  properties and runs it with `sudo -n systemd-run`; `api/code.rs` and
  `applet_runner/sandboxed.rs` use it, and `door.rs` runs its own
  `systemd-run`. Off Linux, a release build of `api/code.rs` refuses to run
  model code at all, which is the right behavior until the sandbox has a Mac
  backend.
- **Postgres is the distro's.** apt's `postgresql-18` and
  `postgresql-18-pgvector` (`install_deps_apt`), peer auth on
  `/run/postgresql`, roles made as `postgres` (`provision_db`). The two
  restricted logins connect over TCP to `127.0.0.1` from the server
  (`database/restricted.rs`) and over the socket from a sandboxed run
  (`socket_url`).
- **The install is Linux only from the first line.** `tools/bootstrap.sh`
  stops on anything but `Linux`, and downloads
  `virtues-installer-<tag>-<arch>-linux`. The release workflow builds
  `x86_64` and `aarch64` Linux only.
- **Moving by hand already works.** [build/recovery.md](../build/recovery.md)
  ("Migrating to new hardware") is backup on the old box, install and restore
  on the new one. The restore brings the old box's iroh identity with it,
  because the secret is in the `credentials` table (`relay.rs`,
  `BOX_IROH_SECRET`), so paired devices follow. Two problems stop that from
  being the guided move as is: restore writes the archive's env file over the
  new machine's (`apply` in `cli/restore.rs`), and that file carries absolute
  paths (`STORAGE_PATH`, `STATIC_DIR`, `VIRTUES_MODELS_DIR`,
  `VIRTUES_PDFIUM_PATH`, `VIRTUES_APPLETS_DIR`, `VIRTUES_APPLET_STATE_DIR`,
  `VIRTUES_APPLETS_BIN_DIR`, `INSTALL_PREFIX`) that are wrong on a machine
  laid out differently. And `backup::reach` uses `/proc/self/fd` on Linux and
  falls back to the folder's name elsewhere, which drops the protection
  restore relies on once a Mac has a service user.

## The server on a Mac

### Same install, separate from the app

`curl -sSL https://virtues.com/sh | sudo sh` on a Mac downloads the darwin
installer from the same `vX.Y.Z` release the Linux boxes use, and it installs
signed darwin builds of the same programs. The Virtues app is a different
program with its own release (`mac-vX.Y.Z`, `release-mac.yml`). From Setup's
"This Mac, for now" it runs that same install, with one macOS password
prompt, and waits for it to finish. Otherwise it never starts or stops the
server, and removing the app leaves the server running.

### Layout

| | Linux | Mac |
|---|---|---|
| Binaries and shipped files | `/usr/local/bin`, `/usr/local/share/virtues` | the same |
| Install manifest | `/usr/local/share/virtues/install.json` | the same |
| State root | `/var/lib/virtues` | `/usr/local/var/virtues` |
| Env file | `<state root>/virtues.env` | the same |
| Service user | `virtues` | `_virtues`, a hidden role account with no login shell |
| Services | systemd units | LaunchDaemons in `/Library/LaunchDaemons` |
| Postgres | the distro's 18, cluster in `/var/lib/postgresql` | ours, 18 with pgvector, cluster in `<state root>/postgresql` |
| Sockets | `/run/postgresql`, `/run/virtues/console.sock` | `<state root>/run` |
| Logs | journald | files in `<state root>/logs` |
| Sandbox | `systemd-run` | Seatbelt (`sandbox-exec`) |
| Root for updates | `sudo -n systemd-run` | the `com.virtues.updater` LaunchDaemon |

The prefix is the same on both, so the manifest is found the same way
(`install_manifest::manifest_path`). Every path under the state root comes
from one resolver that reads the manifest (slice 1). Code does not test which
system it is on to pick a path.

### Services

- `com.virtues.postgres` runs our Postgres as `_virtues`.
- `com.virtues.server` runs `virtues server` as `_virtues`, after Postgres
  answers on its socket. launchd has no `EnvironmentFile=`, so the server
  loads the env file itself at start (`box_env::path_for_startup`), from the
  state root the manifest names.
- `com.virtues.embed` runs `llama-server` as `_virtues`, built with Metal.
- `com.virtues.updater` runs as root and does nothing until a request
  appears in `<state root>/requests` (launchd's `QueueDirectories`).
  `_virtues` owns the state root, so it can replace that folder with a link
  to any other. The updater changes into the folder, refuses unless the
  folder it is in is the real one, removes requests by name inside it, and
  runs each verb from `/` (`updater_script` in
  `tools/virtues-installer/src/platform/launchd.rs`). It accepts a fixed list
  of verbs: the four `api/updates.rs` starts as root on Linux (`prepare`,
  `auto-update`, `activate`, `upgrade`), and `restore` while the machine is
  in receive mode (see the move). It ignores anything else, and it writes
  each result to a file the server reads.

The labels do not collide with the Mac app's collector, which is the
LaunchAgent `com.virtues.collector` in the login's own session. The manifest's
`units` list holds the labels on a Mac, so `cli/uninstall.rs` and
`cli/upgrade.rs` keep reading one list.

### Privilege

`_virtues` gets no sudo on a Mac. The web terminal and the admin applet's
shell run as `_virtues`, so they can manage Virtues' own files and database
and nothing else on the machine. Work that needs root goes through the
updater's verbs. This is narrower than Linux on purpose: a Mac server is
often the person's own computer, with their own files beside it, and the
person already has an admin login for anything else.

The console socket (`console_socket.rs`) works unchanged:
`UnixStream::peer_cred` reads the caller's uid on macOS too. The installer
puts the login that ran it in the console group, as `system_repairs.rs` does
on Linux, and the LaunchDaemon makes the socket folder that a tmpfiles rule
makes on Linux.

### Postgres

We build Postgres 18 and pgvector for Apple silicon in CI, sign and notarize
them, and ship them in the release. Homebrew and Postgres.app are left alone:
the server does not depend on what the person installed for themselves.

- The cluster is made with `--locale-provider=builtin --builtin-locale=C.UTF-8`,
  so text sorts the way it does on a Linux box set to `C.UTF-8`
  (`ensure_utf8_locale`), and a move in either direction sorts the same.
- `listen_addresses = ''`. Postgres listens only on its socket in
  `<state root>/run`, so it never competes for port 5432 with a Postgres the
  person already runs.
- Peer auth maps the OS user `_virtues` to the database role `virtues`, which
  stays a non-superuser, as on Linux. The installer and the updater make roles
  and the `vector` extension as the cluster's superuser.
- The server's restricted logins move onto `restricted::socket_url` on both
  systems, so Postgres needs no TCP listener anywhere. `restricted::SOCKET_DIR`
  comes from the resolver.
- `DATABASE_URL` names the socket folder.

### Sandbox

`sandbox::Unit` keeps one description of a run (time limit, memory, binds,
egress socket, Postgres access) and gains a second backend. On a Mac it runs
the command under `sandbox-exec` with a profile written from the same fields:
no network except the run's egress socket and, when granted, the Postgres
socket; no reads of the state root, the cluster, the env file or the lake
except the bound folders; no signals or process information for other
processes; CPU time and file size limits from `setrlimit`; the time limit
enforced by the server killing the run's process group.

Two systemd properties have no Seatbelt equivalent. A run cannot get a
throwaway uid without root, so it runs as `_virtues` and the profile is the
boundary. There is no cgroup memory cap. The spike below decides how memory
is limited before model code runs on a Mac.

### Network

- **Relay on by default.** `resolve_relay_url` decides the default from the
  install manifest: the relay is on when the env file exists where the
  manifest says the installer put it (`box_env::installed_path`, slice 1).
  Every install homes on `DEFAULT_RELAY_URL` whatever its state root, and a
  dev checkout, which has no install, stays without one.
- **Finding the server on the network.** The installer does not rename the
  Mac (`configure_hostname` renames a Linux machine to `virtues`). The server
  advertises `_http._tcp` on port 8000 itself on every platform
  (`server::presence`, built), under the Mac's Bonjour name, so neither
  Avahi nor a LaunchDaemon carries it.
- **Ports.** TCP 8000 and UDP 51820, as on Linux (`open_firewall`). The Mac's
  application firewall is per program, so the installer allows the signed
  server binary where Linux opens ports. Both only with `--appliance`
  (built); without it the installer prints the command.

### A Mac that stays on

`virtues doctor` gets a ledger for the machine itself on a Mac. Each issue
names its fix, as the other ledgers do (`cli/doctor.rs`):

- **FileVault.** With FileVault on, the server starts after a restart only
  once someone logs in on the Mac. Doctor says so and how to restart without
  that wait for a planned restart (built, `print_this_mac`).
- **Sleep.** Whether the Mac sleeps on power, and whether it starts by itself
  after a power cut.
- **Ports.** Whether something else answers on 8000 (a developer's own server
  is the usual case), and whether the application firewall blocks the server.

Doctor reads these settings and never changes them. The server itself holds
`caffeinate -s -w <its pid>` while it runs (`presence::keep_awake_on_power`,
built), which keeps the Mac awake on power only and changes no setting.

Time Machine keeps the state root, cluster included: it copies from an APFS
snapshot, so the cluster in a backup is crash-consistent and Postgres
recovers it at start. The installer leaves out only what is downloaded or
rebuilt, with `tmutil addexclusion` (built, `exclude_from_time_machine`).

## The guided move

### Steps

1. **Receive mode on the new machine.** The person installs with the
   one-liner, as for any server. The end of the install offers
   `sudo virtues move receive` beside the usual pairing code. That command
   refuses on a server that already has paired devices or data, since the
   move replaces both. It writes a root-owned marker that the machine is
   receiving, makes a one-time key for the archive, and prints an address and
   a code the way `virtues pair` does.
2. **Pair as a move.** In the app, connected to the old server, the person
   opens Settings, chooses to move the server, and enters the address and code
   (or runs `virtues move send <address> <code>` on the old machine). The old
   server pairs with the new one as a device of a new kind, `move`, with a key
   made for this move. The `kind` list in `api/pair.rs` gains `move`, and a
   `move` device reaches only the move routes, as `console_socket::agent_may`
   limits the agent user. Pairing needs both machines on one network, like any
   first pairing.
3. **Check before anything changes.** Both machines compare releases. The new
   machine must run the same release or a newer one, because restore refuses
   a schema newer than its binary; if it is older, the move stops and says to
   upgrade it. The new machine checks its disk has room for the archive and
   the database.
4. **Freeze.** The old server stops its scheduler and answers every write,
   ingest included, with 503 and `Retry-After`. Devices already keep a batch
   until it is acknowledged: the phone's upload treats anything but a durable
   success as retryable (`apps/web/plugins/reach/src/upload.rs`), and the Mac
   collector keeps anything not answered with 200
   (`apps/mac-source/Sources/Core/Uploader.swift`). Every collector is checked
   against a 503 before this slice ships. Reads keep working until the
   handoff.
5. **Stream the archive.** The old server writes the same archives
   `virtues backup` writes (`cli/backup.rs`), encrypted with age to the
   receiving machine's one-time key, and streams them over iroh to the move
   route, one archive at a time with its sha256, so an interrupted transfer
   resumes at the archive it was on. Neither Virtues nor the relay has the
   key, which keeps the rule that Virtues never holds a backup key.
6. **Restore, keeping the new machine's paths.** The new server asks for a
   restore (the updater's `restore` verb on a Mac, `sudo -n systemd-run` on
   Linux), and the restore refuses unless the receive marker exists.
   Restore takes the archive's identity keys, `VIRTUES_ENCRYPTION_KEY` among
   them, and keeps the new machine's path keys and its inference keys. If the
   two machines use different search models, the new one runs the model
   change path `cli/model_set.rs` already has, rather than serving vectors
   made by another model.
7. **Verify.** The gates restore already has (digests, schema, room), the key
   check `check_restored_key` already makes, the system repairs, and a
   comparison of the restored database with a summary the old server sent
   with the archive. The comparison runs in code; the person sees that the
   move was checked.
8. **Hand over the identity.** The old server stops its iroh endpoint, then
   the new one starts with the restored iroh secret. Devices dial the server
   by its `EndpointId`, so they reach the new machine without pairing again,
   and the batches they kept during the freeze land there. The relay config,
   the account link and Setup's state arrive in the database, so the new
   machine opens where the old one was, without Setup.
9. **Retire the old copy, with undo.** The old machine's services are stopped
   and turned off so they do not start at boot, its Bonjour registration
   goes, and its state root stays as it was. `virtues move undo` on the old
   machine brings that copy back. It first checks that the identity is not
   online elsewhere, since two servers with one identity would fight over
   their relay home. Anything the new machine took in after the move does not
   come back with undo, and the command says so. To keep both, move again in
   the other direction.

### What the person sees

No counts of records, photos or days anywhere in the move, and no marks of
where data is. Example copy, to be checked against the copy rules when built:

- "Move your server to another machine."
- "Install Virtues on the new machine, then enter the code it shows. Your
  devices follow on their own."
- "Copying your server to the new machine. Your devices keep new data and send
  it when the move ends."
- "Your server now runs on the new machine. This Mac keeps a stopped copy
  until you remove it."
- "The move stopped before anything changed. Your server still runs on this
  Mac."

### Any direction

Nothing in the move depends on which system either side runs. A laptop to a
Mac mini, a Mac to a Linux machine, Linux to a Mac and Linux to Linux are all
the same steps, because the archive format is the backup's, the database
travels as a logical dump, and each side reads its own paths from its own
manifest. Linux to Linux is the first case to build and test, since it needs
none of slices 1 to 6.

## Slices

### 1. One state root and service user

Built:

- One resolver for the state root, `paths::data_dir`, read from
  `install.json` with the `VIRTUES_DATA_DIR` override tests use, and
  `paths::state_path` for the folders under it, with the dev paths only in a
  debug build. The lake, maps, code, authored applets, publications,
  backgrounds, page conversion reports, the backup recipient, `box_env`,
  `relay.rs`, the auto-update and channel files, backups, upgrade staging,
  exports and the models folder fallback use them.
- One answer to "is this an install": the env file at
  `box_env::installed_path`.
- The manifest has `platform` and `service_user`, read as Linux and
  `virtues` when absent. Every `sudo -u`, `chown`, `id` and generated unit
  takes the user from `install_manifest::service_user`.

Left:

- `restricted::SOCKET_DIR` and `console_socket::DEFAULT_PATH` (a Mac has no
  `/run`), and the console group and the Postgres socket folder in the
  manifest.
- The `--help` text in `cli/types.rs`, which prints `/var/lib/virtues` paths.
- The installer writing `platform` and `service_user` into `install.json`.
  A Mac install without them would read as Linux.

Done when `git grep '/var/lib/virtues' -- '*.rs'` finds only the Linux
default inside the resolver, the deny lists in `door.rs` and
`sandbox/mod.rs` (kept beside the resolved paths for the systemd units),
the `virtues-agent` user's home (`cli/agent_key.rs`), and tests, and a Linux
box upgrades with no change in behavior. An install with `DATA_DIR` set
elsewhere, which several of these got wrong, works as a side effect.

### 2. Sandbox backends

- `sandbox::Unit` gets a systemd backend (today's code) and a Seatbelt
  backend, chosen from the manifest's platform. `door.rs` moves onto `Unit`.
- A test pins the Seatbelt profile the way `properties_pin_the_boundary`
  pins the unit's properties.
- Until this lands, release builds on a Mac keep refusing model code
  (`api/code.rs`), and the server starts without the door.

### 3. Service manager backends

- One module for start, stop, restart, enable, disable, status and logs, over
  `systemctl` and `journalctl` on Linux and `launchctl` and log files on a Mac.
  The installer's `systemctl()` helper and `cli/model_set.rs`'s copy move
  onto it.
- One way to run a root lifecycle verb from the server: a transient
  `systemd-run` unit on Linux (`api/updates.rs`, `cli/upgrade.rs`), a request
  to `com.virtues.updater` on a Mac.
- `report-crash` runs from `ExecStopPost` on Linux. launchd has no such hook,
  so on a Mac the server reports the previous run's crash at its next start.

### 4. Installer platform split and darwin artifacts

Built: `flow::run` is generic over a `Platform` trait
(`tools/virtues-installer/src/platform/`), with a Linux and a macOS backend.
`tools/build-release.sh` builds the assets for either system,
`release-server.yml` has a macOS row that a separate job signs, and
`install-test.yml` installs the build on Ubuntu, Arch and macOS runners
with `tools/install-test.sh`. The points below are what the slice set out
to do.

- `tools/bootstrap.sh` accepts Darwin on Apple silicon and downloads
  `virtues-installer-<tag>-aarch64-darwin`.
- The installer's steps that differ move behind a platform module: detection
  and preflight (`sw_vers` and `sysctl` instead of `/etc/os-release`,
  `/proc/meminfo` and `/run/systemd/system`), packages (none on a Mac), the
  service user and console group, service files, Bonjour without the rename,
  the firewall, security updates (left to macOS), the locale, and sudoers
  (none on a Mac). The rest of the flow (`flow.rs`) stays one flow.
- The box release gains a darwin leg that uploads into the same draft
  release before `publish` runs, as the two Linux legs do: `virtues`, the
  installer, the applet binaries, `llama-server` with Metal,
  `libpdfium.dylib`, and Postgres 18 with pgvector. They are signed with the
  Developer ID `release-mac.yml` uses and notarized, so the leg runs in the
  `release` environment where the Apple secrets are kept.
- `download.rs` and `virtues upgrade` pick the darwin tarball on a Mac.
- CI runs the whole install on a macOS runner, which has passwordless sudo.
  Nobody runs it on the owner's Mac.

### 5. Mac mode runtime

- Postgres as above, and the restricted logins on the socket for both systems.
- The console socket folder made by the LaunchDaemon.
- The terminal without sudo, and tmux, which macOS does not ship (spike).
- The Python environment for model code (`api/code_env.rs`), which needs a
  `python3` that a Mac without the Command Line Tools does not have (spike).
- `backup::reach` on a Mac reaches folders through the descriptor restore
  opened (`openat`-style calls), instead of the name, before a Mac can
  receive a move. The `boot_id` read in `cli/backup.rs` gets a Mac source.
- `upgrade::running_as_root` reads the effective uid from
  `/proc/self/status`, so on a Mac it answers false even as root, and every
  root-only verb that asks it would refuse. It reads the uid from the system
  call instead.
- The other `/proc` readers (memory in `preflight.rs` and elsewhere).
- Doctor's machine ledger, the Bonjour registration, and keep-awake as
  decision 2 settles it.
- Done when a spare Mac goes through install, pairing an iPhone, a day of
  collecting, an upgrade, a rollback and an uninstall.

### 6. The Mac app installs and finds a server on the same Mac

- "Install on this Mac" in `StepServer.svelte` runs the one-line install
  with administrator rights (one macOS password prompt) through
  `server_install.rs` in the app, passing `--from-app <login>` to the
  installer. That flag means no prompts, no `virtues init`, the login added
  to the console group, and one closing line `VIRTUES_PAIR {json}` from
  `virtues pair --no-wait --json`. The page lists the installer's sections
  as they start, then pairs with that code at `http://127.0.0.1:8000`. A
  failed install says what failed and how to try again. The page offers
  a released server or an early build; the app runs `virtues.com/sh` or
  `virtues.com/sh-pre` for the name it is given and takes no address.

- `StepServer.svelte` checks for `/usr/local/share/virtues/install.json`
  and the console socket. When both are there, it fills the address and asks
  the server for a one-time code over the console socket, which already
  treats a login in the console group as the owner. Otherwise it is the usual
  address and code.
- A copy retired by a move is never offered.
- The app's own listener (`:7117`, `apps/web/plugins/reach/src/lib.rs`) and
  the server's `:8000` do not collide.
- Collecting from that Mac stays the app's job. Full Disk Access belongs to
  the login, and `_virtues` never reads a login's `~/Library`.

### 7. The guided move

- `virtues move receive`, `send` and `undo` (`cli/`), the move routes, the
  `move` device kind (`api/pair.rs`), the age recipient for `virtues backup`,
  restore keeping the target's path and inference keys (`cli/restore.rs`),
  the write freeze with 503 and `Retry-After`, the scheduler pause, the
  updater's `restore` verb, and the Settings entry.
- `build/recovery.md`'s manual move then describes the guided one, with the
  manual one kept as the way to restore from a backup.
- Done when a spare Linux machine moves to another spare Linux machine, a
  spare Mac laptop to a spare Mac mini, and a spare Mac to a spare Linux
  machine, with an iPhone collecting the whole time: no batch is lost, the
  phone reaches the new machine without pairing again, and undo brings the
  old copy back.

## Spikes

- **Seatbelt on the macOS floor.** `sandbox-exec` is marked deprecated in its
  manual page, and browsers and coding agents on macOS still sandbox with
  Seatbelt profiles. Check that a profile denies everything the Linux test
  pins, filters Unix socket connects by path, and how a run's memory is
  capped without cgroups.
- **FileVault before the first login.** What starts on an Apple silicon Mac
  with FileVault on after a power cut, and what a planned restart can skip.
- **Postgres and pgvector for Apple silicon.** Build, relocate under the
  install prefix, sign and notarize; then a dump from a Linux box restores
  into it and back.
- **Python and tmux on a Mac.** Ship them, or find what the terminal and model
  code need without them.
- **Keep-awake.** Whether a LaunchDaemon's power assertion keeps a Mac awake
  on power with the lid closed, and what happens on battery.
- **The application firewall.** Whether a signed daemon prompts on its first
  incoming connection, and where that prompt would appear on a Mac with nobody
  at it.
- **Move throughput.** A large archive over iroh on a home network, direct
  and relayed.

## Open decisions

1. **Which Macs.** Apple silicon only, and the lowest macOS. My pick: Apple
   silicon only, from macOS 26.2, the Virtues app's floor
   (`minimumSystemVersion` in `tauri.conf.json`). Every Apple silicon Mac runs
   macOS 26, so this leaves out only Intel Macs, which would need a second
   build of every artifact.
2. **Keep-awake on power.** Decided 2026-11-23: `caffeinate -s` from the
   server, on power only, no change to the Mac's settings.
3. **Time Machine.** Decided 2026-11-23: keep the state root in Time
   Machine, and exclude the models, upgrade staging, logs and run folder.
4. **What stays after a move.** How long the stopped copy stays on the old
   machine. My pick: until the person removes it, with a remove button on the
   move's last screen that asks first. No reminders about it later.
5. **The relay during a move.** My pick: direct only. Both machines are on one
   network to pair anyway, and an archive of a whole life is the wrong load
   for a shared relay. The move stops with a sentence if the path is relayed.

## Windows later

Windows is a third backend of the same four seams: the state root from the
manifest, a sandbox backend, a service manager backend (Windows services),
and an installer platform module. The move needs nothing new for it. None of
it is planned until the Mac server has run on real machines.
