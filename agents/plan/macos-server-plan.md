# The server on a Mac, and moving a server to another machine

Status: planned 2026-11-23. Slices 1 to 6 are built and merged to staging
(2026-11-29); what each still lacks on a Mac is listed under it. Slice 7, the
guided move, is not built. An unsigned build installed, paired, installed
again over the top and uninstalled on a macOS 26 CI runner on 2026-11-28
(`install-test.yml`). This plan has no record of a signed release installing
on a person's own Mac.

The server is its own program, outside the Virtues app, installed by the same
one-liner on Linux and on a Mac. Setup's "This Mac, for now" runs that install
and pairs with the server it made. The guided move carries a server from one
machine to another. Setup as built is
[build/onboarding.md](../build/onboarding.md); the console socket is
[local-access-plan.md](local-access-plan.md).

## What the owner decided

On 2026-11-23:

- "macos server, same install. should be pretty easy once we clean up the
  installer and allow windows/linux/mac alike."
- The guided move from a laptop to a server is needed.
- One recommended dedicated machine: a mini computer, a Mac mini or a small
  PC. A laptop works to start on, and the move takes the server to the mini
  computer later.
- No Docker, OrbStack or virtual machine on a Mac. The server runs on macOS
  itself.
- "if user selects 'This computer, for now' it should install it." Mac first.
- Keep-awake: `caffeinate -s` from the server, on power only, with no change
  to the Mac's settings.
- Time Machine keeps the state root. The models, upgrade staging, logs and
  run folder are left out.

## What a builder needs to know about a Mac server

The design is in the code's own headers: `tools/virtues-installer/src/platform/macos.rs`
(layout and install steps), `virtues-core/src/service.rs` (launchd and root
verbs) and `virtues-core/src/sandbox/seatbelt.rs` (the sandbox). The points
below are the ones that shape later work.

- **Accounts.** The server runs as `_virtues` and the bundled Postgres as
  `_virtuespg`. Neither has sudo, so the web terminal manages Virtues' own
  files and database and nothing else on the Mac.
  This is narrower than Linux because a Mac server is often the person's own
  computer.
- **Root work goes through the updater.** `com.virtues.updater` runs as root
  when a file appears in the request folder, and accepts four verbs:
  `prepare`, `auto-update`, `activate`, `upgrade`. The move needs a fifth,
  `restore`.
- **Postgres is ours on both systems.** New Linux installs use the bundled
  Postgres 18 too, and a Linux server with the distro's keeps it until
  `virtues postgres move-to-bundled`. The cluster uses the builtin `C.UTF-8`
  locale, so text sorts the same after a move in either direction.
- **The sandbox has no throwaway uid and no cgroups.** A run is `_virtues`
  under a Seatbelt profile, and a watchdog in the server enforces memory and
  time. A process that calls `setsid` leaves the watchdog; its CPU limit and
  the profile still apply.
- **FileVault.** With it on, a Mac that restarts after a power cut starts the
  server only once someone logs in. Doctor says so and never suggests turning
  FileVault off.
- **Collecting from that Mac stays the app's job.** Full Disk Access belongs
  to the login, and `_virtues` never reads a login's `~/Library`.

## Who this is for

The primaries get a server tonight on a Mac they own, and a later move that
carries every day page, project, note and stream with its history. The tech
prosumer gets a Mac mini server from the one-line install. For someone in
recovery, the move's screens show steps and a progress bar and never a count
of what was moved. For the data sovereign, the move goes machine to machine,
encrypted to a key only the new machine has, and no screen marks anything as
on or off the server.

## Slices

### 1. One state root and service user

Built. `paths::data_dir` and `paths::state_path` read the state root from
`install.json`; `box_env::installed_path` answers "is this an install"; the
manifest records `platform` and `service_user` (`install_manifest.rs`), and
the installer writes both (`write_install_manifest`).

### 2. Sandbox backends

Built: `sandbox::Unit` has a systemd and a Seatbelt backend
(`sandbox/seatbelt.rs`), and `door.rs` runs through it. Left:

- A run with an egress socket is refused under Seatbelt. The bridge listens
  on a fixed loopback port inside a unit's own network, and a Mac has one
  loopback for every run, so it needs a port per run (`Unit::sandbox`).
- `skill_runner::sandboxed` still calls `Unit::command`, which is systemd
  only, so imported skill code refuses to run on a Mac (dated TODO in
  `sandbox/mod.rs`).

### 3. Service manager backends

Built: `service.rs` covers start, stop, restart, enable, disable, status and
logs over systemd and launchd, and `request_root_verb` runs a root verb on
either. Left: `cli/model_set.rs` writes systemd units only, so a search-model
change does nothing on a Mac (dated TODO there).

### 4. Installer platform split and darwin artifacts

Built: the installer runs one flow through a `Platform` trait
(`tools/virtues-installer/src/platform/`). `tools/build-release.sh` and
`tools/build-postgres.sh` build the assets, `release-server.yml` has a macOS
row signed in a separate job, and `install-test.yml` installs the build on
Ubuntu, Arch and macOS runners. `tools/bootstrap.sh` accepts a Mac with Apple
silicon and tells an Intel Mac why it cannot install. Whether the macOS row
has produced a signed, notarized release is not recorded here.

### 5. Mac mode runtime

Built: the bundled Postgres on a socket (`database/cluster.rs`), the
restricted logins on that socket (`restricted::socket_dir`), root detection by
`geteuid` (`service::running_as_root`), presence and keep-awake
(`server/presence.rs`), doctor's "This Mac" ledger with FileVault
(`print_this_mac`), and the Time Machine exclusions
(`exclude_from_time_machine`). Left:

- `backup::reach` on a Mac follows the folder's name, which code running as
  the service user could swap. It must reach folders through the descriptor
  restore opened before a Mac can receive a move (dated TODO in
  `cli/backup.rs`).
- A Mac release ships no Python, so `python3` in the code tool answers that
  the server has no Python yet (`api/code_env.rs`, `bundled_python_root`).
- macOS ships no tmux. The terminal falls back to a login shell without it.
- Doctor's checks for sleep on power, starting after a power cut, and
  something else answering on port 8000 are not found in the code.
- Done when a spare Mac goes through install, pairing an iPhone, a day of
  collecting, an upgrade, a rollback and an uninstall.

### 6. The Mac app installs and finds a server on the same Mac

Built: `apps/web/src-tauri/src/server_install.rs` runs the install line as
root through macOS's administrator prompt with `--from-app <login>`, which
means no prompts and one closing `VIRTUES_PAIR {json}` line. The card in
`setup/steps/StepServer.svelte` offers a released server or an early build,
lists the installer's sections as they start, and pairs at
`http://127.0.0.1:8000`. The app sends a channel name and never an address.
Until a stable release carries the macOS server, the released install script
refuses a Mac and the page says to choose Early. Left:

- Finding a server already installed on this Mac. The design: when
  `/usr/local/share/virtues/install.json` and the console socket both exist,
  fill the address and ask for a one-time code over the socket, which already
  treats a login in the console group as the owner. Not found in the code.
- A copy retired by a move is never offered (with slice 7).

### 7. The guided move

Not built; the design is the next section. `MovePage.svelte` (Settings, Move
your server) describes it with a disabled button and becomes its entry. When
it ships, `build/recovery.md` ("Migrating to new hardware") describes the
guided move and keeps the manual one as the way to restore from a backup.

Done when a spare Linux machine moves to another, a spare Mac laptop to a
spare Mac mini, and a spare Mac to a spare Linux machine, with an iPhone
collecting the whole time: no batch is lost, the phone reaches the new
machine without pairing again, and undo brings the old copy back. Linux to
Linux is the first case to build.

## The guided move

Moving by hand already works: back up on the old machine, install and restore
on the new one. The restore brings the old server's iroh identity, because the
secret is in the `credentials` table, so paired devices follow. Two faults
stop that from being the guided move. Restore writes the archive's env file
over the new machine's (`apply` in `cli/restore.rs`), and that file carries
absolute paths (`STORAGE_PATH`, `STATIC_DIR`, `VIRTUES_MODELS_DIR`,
`VIRTUES_PDFIUM_PATH`, `VIRTUES_SKILLS_DIR`, `VIRTUES_SKILL_STATE_DIR`,
`VIRTUES_SKILLS_BIN_DIR`, `INSTALL_PREFIX`) that are wrong on a machine laid
out differently. The second is `backup::reach` on a Mac (slice 5).

Nothing in the move depends on which system either side runs: the archive
format is the backup's, the database travels as a logical dump, and each side
reads its own paths from its own manifest.

### Steps

1. **Receive mode on the new machine.** After the usual install,
   `sudo virtues move receive` refuses on a server that already has paired
   devices or data, writes a root-owned marker, makes a one-time key for the
   archive, and prints an address and a code the way `virtues pair` does.
2. **Pair as a move.** In Settings on the old server (or
   `virtues move send <address> <code>`), the old server pairs with the new
   one as a `move` device with a key made for this move. A `move` device
   reaches only the move routes, as `console_socket::agent_may` limits the
   agent user. Both machines must be on one network, like any first pairing.
3. **Check before anything changes.** The new machine must run the same
   release or a newer one, because restore refuses a schema newer than its
   binary, and its disk must have room for the archive and the database.
4. **Freeze.** The old server stops its scheduler and answers every write,
   ingest included, with 503 and `Retry-After`. The phone's upload treats
   anything but a durable success as retryable
   (`apps/web/plugins/reach/src/upload.rs`), and the Mac collector keeps
   anything not answered with 200 (`apps/mac-source/Sources/Core/Uploader.swift`).
   Check every collector against a 503 before this ships.
5. **Stream the archive.** The old server writes the archives `virtues backup`
   writes, encrypted with age to the receiving machine's one-time key, and
   streams them over iroh one at a time with a sha256, so an interrupted
   transfer resumes at the archive it was on. Neither Virtues nor the relay
   has the key.
6. **Restore, keeping the new machine's paths.** Restore refuses unless the
   receive marker exists. It takes the archive's identity keys,
   `VIRTUES_ENCRYPTION_KEY` among them, and keeps the new machine's path and
   inference keys. If the two machines use different search models, the new
   one runs the model change path in `cli/model_set.rs`.
7. **Verify.** The gates restore already has, `check_restored_key`, the
   system repairs, and a comparison of the restored database with a summary
   the old server sent. The person sees that the move was checked.
8. **Hand over the identity.** The old server stops its iroh endpoint, then
   the new one starts with the restored secret. Devices dial the server by
   its `EndpointId`, so they reach the new machine without pairing again, and
   the batches they kept during the freeze land there.
9. **Retire the old copy, with undo.** The old machine's services are stopped
   and turned off, and its state root stays. `virtues move undo` brings that
   copy back after checking that the identity is not online elsewhere, since
   two servers with one identity would fight over their relay home. Anything
   the new machine took in after the move does not come back, and the command
   says so.

### What the person sees

No counts of records, photos or days anywhere in the move, and no marks of
where data is. Example copy, to be checked against the copy rules when built:

- "Copying your server to the new machine. Your devices keep new data and send
  it when the move ends."
- "The move stopped before anything changed. Your server still runs on this
  Mac."

## Spikes left

- Python and tmux on a Mac: ship them, or find what the terminal and model
  code need without them.
- Whether a signed daemon prompts the application firewall on its first
  incoming connection, on a Mac with nobody at it.
- Keep-awake with the lid closed, and what happens on battery.
- Move throughput: a large archive over iroh on a home network.

## Open decisions

1. **Which Macs.** Built as picked and not yet confirmed by the owner: Apple
   silicon only. Intel Macs would need a second build of every artifact. The
   lowest macOS is still open; the pick is the Virtues app's floor
   (`minimumSystemVersion` in `tauri.conf.json`).
2. **What stays after a move.** Pick: the stopped copy stays until the person
   removes it, with a remove button on the move's last screen that asks
   first. No reminders about it later.
3. **The relay during a move.** Pick: direct only. Both machines are on one
   network to pair anyway, and an archive of a whole life is the wrong load
   for a shared relay. The move stops with a sentence if the path is relayed.

## Windows later

Windows is a third backend of the same four seams. None of it is planned
until the Mac server has run on real machines.
