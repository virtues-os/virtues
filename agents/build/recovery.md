# Recovery & Operator Guide

> This is the builders' copy. The owner-facing runbook is
> [`docs/operate/recovery.md`](../../docs/operate/recovery.md), and anything an
> owner reads belongs there. This file carries the operator-only material and
> the pointers into source. When the two disagree, the manual wins, because it
> is written from source.

To triage a live server, start with one command. Its output is safe to paste:

```bash
virtues status --json
```

## Where things live

The manual's [recovery page](../../docs/operate/recovery.md) lists the main
paths under `/var/lib/virtues`. Three it leaves out:

| What | Path |
|---|---|
| Backup and restore staging (plaintext while one runs) | `/var/lib/virtues/staging` |
| Backup recipient (public half only) | `/var/lib/virtues/backup-recipient` |
| Release slots | `/var/lib/virtues/releases/<slot>/` |

**The env file is `<data_dir>/virtues.env`. `/etc/virtues/env` does not exist
on any server**, so a line added there does nothing. The installer writes the
file (`env_file_path` in `tools/virtues-installer/src/config.rs`) and points
the unit's `EnvironmentFile=` at it.

`box_env::path` (`virtues-core/src/box_env.rs`) is the one resolver for that
file. It reads the data dir from the install manifest, so an install that
moved `DATA_DIR` is found without a setting. Backup, restore, the CLI's env
load and the skill runtime all go through it. `VIRTUES_ENV_FILE` and
`VIRTUES_DATA_DIR` override it for tests only. `box_env::installed_path`
ignores both, because it answers whether this machine is an install.

## Reaching the box

The server serves plain HTTP on port 8000 with no TLS
([networking-relay-tee.md](../archive/networking-relay-tee.md) has the reason).
The transport is iroh. WireGuard is gone; `paired_wg` in
`api/box_status.rs` keeps its name only for API stability.

- **On the server itself:** the console socket `/run/virtues/console.sock`,
  for root, the service user and the `virtues-console` group
  (`virtues-core/src/console_socket.rs`). A TCP request to `localhost:8000`
  is treated like any unpaired device.
- **The iPhone and desktop apps** dial the server's iroh EndpointId: direct
  on the LAN, hole-punched across the internet, or through the relay. No
  inbound port is opened at home.
- **The desktop app binds `127.0.0.1:7117`** and splices connections to it
  over the iroh stream (`crates/virtues-reach-client/src/proxy.rs`). That is
  the origin the paired web UI is served from on a laptop.
- **A plain browser cannot pair.** It has no iroh key, so a browser pointed at
  `http://<server-ip>:8000` from another machine is refused.

Full model: [`docs/operate/reach.md`](../../docs/operate/reach.md).

## Locked out

There is no email recovery. The recovery path is a terminal on the server
(SSH, console, or an attached keyboard):

```bash
virtues pair          # prints a typed code and waits; --no-wait for scripts
virtues device ls     # who can reach this server
virtues device rm ID  # the next dial is refused at the handshake
virtues device add    # prints a pair code
```

`login` and `link` are aliases of `pair`. The code is typed because a browser
cannot pair and the desktop app has no camera.

When the Devices page refuses to revoke the last device, the anti-lockout
guard is working and nothing was deleted. Pair a second device first, then
revoke.

## Reset the BYO key

The key is the active `credentials` row with `kind = 'source'` and
`key = '__byo_ai_key__'` (`BYO_SOURCE_ID` in
`virtues-core/src/api/settings_byo.rs`). Every AI call reads the active row,
so a change applies on the next call. With no active row, AI calls go to the
Virtues subscription.

In the app: `Settings → Billing → Bring your own AI → Manage`. Remove clears
the key (`delete_handler`). Saving a new one revokes the old row and inserts
a new one (`save_handler`). Both carry the app's owner proof.

When no paired device can reach the UI, run Remove from a shell on the
server. The console socket needs no owner proof:

```bash
# A working remove answers {"ok":true}.
sudo curl -s --unix-socket /run/virtues/console.sock -X DELETE http://localhost/api/settings/byo-key
```

This runs the same handler, so it writes the same `byo_key_cleared` audit
row. If the server is not running, nothing is calling the provider; start it
first.

**Do not revoke the row by hand with `psql`.** An `UPDATE` that only sets
`status` leaves the old key sealed in the revoked row, and nothing removes it
later.

### Routes that need the owner proof

These need an `X-Virtues-Owner-Proof` header: revealing a password
(`GET /api/passwords/:id/secret`) or a key (`GET /api/keys/:name/value`),
enrolling a device (`POST /api/devices/enroll-peer`), minting a pair code
(`POST /api/pair/mint`, `POST /api/pair/mint-collector`), and changing or
clearing the AI key.

The app fetches a one-time nonce from `POST /api/owner-proof/nonce`, valid
for a minute, and signs it with the device's iroh key
(`virtues_reach_client::owner::sign_http_owner_proof`). The server checks the
signature against the key that device paired with
(`virtues-core/src/api/owner_proof.rs`). A request without a proof gets a 403
that says to use or update the Virtues app. The console socket is exempt, and
an agent device is always refused. Nonces live in memory, so a restart drops
them and the app's next try fetches a new one. The design and the gap it
accepts are in [plan/secrets-plan.md](../plan/secrets-plan.md), under "Who
can read what".

## Service won't start

```bash
sudo systemctl status virtues
sudo journalctl -u virtues -n 100 --no-pager
```

Everything logs to the journal; there is no Virtues log file on Linux.

- **"waiting for postgres to accept connections…"** is normal on first boot
  for 10 to 30 seconds. Past about 2 minutes, see the next section.
- **"VIRTUES_ENCRYPTION_KEY not set"**: `virtues.env` is missing or the key
  line is empty. A restore brings the key with it. With nothing to restore,
  run the installer again.
- **"Failed to bind 0.0.0.0:8000"**: `sudo ss -lntp '( sport = :8000 )'`.
- **OOM kill**: `dmesg | grep -i oom`, then `free -h`. The embedding sidecar
  wants about 1 GB resident, and two during a model change.

| Unit | What it is |
|---|---|
| `virtues` | the server, port 8000 |
| `virtues-embed` | embedding sidecar, `127.0.0.1:18181` |
| `virtues-embed-next` | only during a search model change, `127.0.0.1:18183` |
| `virtues-rerank` | older installs only; `virtues upgrade` retires it |

## Postgres won't start

```bash
sudo systemctl status postgresql
sudo journalctl -u postgresql -n 50 --no-pager
```

- **Disk full.** `df -h /var/lib/postgresql`. With almost no free space it
  will not accept writes or start cleanly.
- **Permission damage.** `/var/lib/postgresql/18/main/PG_VERSION` should be
  `postgres:postgres`. After a bad restore,
  `sudo chown -R postgres:postgres /var/lib/postgresql`.
- **WAL corruption** (usually hardware): `invalid checkpoint record` or
  `record with incorrect prev-link` in the journal. Restore from backup.
  `pg_resetwal` loses data; do not run it without knowing the cost.
- **Version mismatch.** Postgres refuses a data directory from another major
  version. Move data with `virtues backup` and `virtues restore`, never a raw
  data-dir copy.

## Search is broken

The usual causes are a sidecar that is down, or an index built by a different
model than the one now answering.

```bash
virtues doctor                # accelerator, CUDA linkage, which models are present
systemctl status virtues-embed
journalctl -u virtues-embed -n 50
virtues configure-inference   # re-probe after a model change; --reembed skips the prompt
virtues reindex               # rebuild vector and BM25 from source; source data untouched
```

`virtues doctor` reads no database, so it answers when other parts are
broken.

## Install failed mid-run

The installer is idempotent. Running it again continues where it stopped:

```bash
curl -sSL https://virtues.com/sh | sudo sh
```

Common causes are an unreachable package mirror, a `sudo` timeout (run
`sudo -v` first), or a distro too old for the PGDG `postgresql-18` packages
the installer adds.

**There is no install beacon.** Atlas has a receiver
(`/diag/install` in `services/virtues-atlas/src/routes/diag.rs`), and nothing
in the installer posts to it or reads `VIRTUES_DIAG`. A failed install is
invisible to us unless someone reports it.

Passing CI does not show that the installer works: dev and CI each mask a
different class of installer bug (see
[installer env divergence](deployment.md#installer-env-divergence)).

## Backups

The commands and the owner's steps are in
[`docs/operate/backup-and-restore.md`](../../docs/operate/backup-and-restore.md).
The rules a builder must keep:

- **Only `--init-key` and `--rotate-key` mint a key.** A first backup and a
  scheduled run never do, because a key minted where nobody is reading
  produces archives nobody can open. `virtues backup` with no recipient fails.
- **New keys are post-quantum** (`age::pq`, ML-KEM-768 with X25519,
  `AGE-SECRET-KEY-PQ-1…`). X25519 keys from earlier releases are still read
  and written to (`backup::Recipient`); `--rotate-key` moves a server off one
  and keeps the old public half as `backup-recipient.retired-<time>`. Restore
  takes a key file with several keys, one per line (`restore::Keys`), because
  a drive restore after a rotation reads archives under both.
- **The server keeps only the public half** of the age keypair
  (`backup-recipient`), so it cannot decrypt its own backups. The secret half
  is shown once and cannot be recovered from the server.
- **The archive is as sensitive as the server.** It is `tar → gzip → age` at
  `/var/lib/virtues/backups/virtues-<utc-iso>.tar.gz.age`, and carries the
  Postgres dump, the lake, the skill state, the env file with the encryption
  key, and a `manifest.json` with a sha256 of every member. It opens with the
  standard [age](https://age-encryption.org) CLI anywhere: version 1.3 or
  newer for a post-quantum key.
- **The key is shown on the alternate screen** (`show_recovery_key` in
  `cli/backup.rs`), which leaves on Enter, on Ctrl-C or after ten minutes.
  The app's Terminal is one tmux session that every paired device attaches
  to, and tmux keeps the alternate screen out of its history. Piped output
  gets the plain banner. The key is the last line on the screen so a short
  pane scrolls it last.
- **The screen tells the reader to hold Shift while dragging to select.** The
  app's Terminal turns on tmux's mouse mode (`api/terminal.rs`), so a plain
  drag copies the key into a tmux paste buffer on the server, where it stays
  until tmux stops.

`virtues backup --allow-missing-key` is for dev only; its result cannot be
decrypted. A backup nobody has opened has not been shown to restore, and
`virtues backup --verify ARCHIVE --key-file KEY` is the cheap check.

## Restoring

Stop the service, run `sudo virtues restore --key-file KEY ARCHIVE`, start
the service. `--from-volume PATH` restores a backup drive's newest full archive and then
every increment in order. It takes the mount point, because the volume
registry lives in the database being restored.

**Checks before anything is touched** (`cli/restore.rs`):

- The service is stopped (`--force` overrides).
- The archive's schema version is not newer than this binary. This cannot be
  bypassed; upgrade first.
- Every sha256 matches the manifest. This cannot be bypassed.
- The database answers.
- The disk has room to unpack the archives and load the database. The check
  counts the current lake as used, since it stays on disk until every archive
  is unpacked and checked.

**What restore replaces:** the lake, the skill state, the env file (written
to `box_env::path`) and the database, which is dropped and reloaded. The env
file is skipped in one case: the archive's has no `VIRTUES_ENCRYPTION_KEY`
and the server's has one (`apply`).

**After the load** restore runs the system repairs
(`cli/system_repairs.rs`). The `db-logins` repair sets the passwords of
`virtues_view_reader` and `virtues_skill_writer`, which are HMACs of the key
(`database/restricted.rs`). Roles belong to the cluster, so `pg_restore`
never touches them; without the repair every chat SQL call, skill face and
sandboxed skill write fails until the next upgrade. Then `check_restored_key`
tries the key against the restored `credentials` and fails the command if it
opens none. The repairs run before that check, so the logins follow whatever
key the env file has. The fix it prints: put back the right `virtues.env`,
run `sudo virtues migrate` (which runs the repairs again), then start the
service.

**The stage and the targets are treated as hostile paths**, because the
service user owns their parent folders and could swap a folder or plant a
link while root works:

- The stage under `<data_dir>/staging` is root's and 0700 for the whole
  restore. Restore opens it when it makes it, checks the opened folder is
  root's, private and empty, and from then on reaches it through that
  descriptor (`/proc/self/fd/N`, `Stage::within`), never by name.
- `pg_restore` runs as the service user and reads the dump on stdin from a
  file root opened, so it needs no path into the stage.
- Restore unpacks only an archive's regular files, and every move and read
  refuses a link (`O_NOFOLLOW`, `symlink_metadata`).
- The env file is written beside its target and renamed over it, so a link at
  `virtues.env` is replaced and never written through.
- The lake and skill folders are removed, made again as root's and 0700,
  opened, filled through the descriptor, then set to 0755 for the hand-back
  (`Target`). The hand-back's `chown -R` goes by name, so a folder swapped at
  the last moment stays root's until `sudo virtues migrate` hands it over.

**An interrupted restore leaves the stage behind**, with the plaintext dump
and the backup's env file in it. The next restore sweeps it as root. A backup
runs as the service user and cannot remove it, so it warns and names the
folder. The `state-ownership` repair, which every upgrade and
`sudo virtues migrate` runs, hands everything under the data dir to the
service user, and a backup after that removes the stage. `virtues reset`
leaves the staging folder alone because it can contain root's files
(`box_files.rs`).

## Migrating to new hardware

```bash
# old server
virtues backup --volume all      # or: virtues backup --output /tmp/migration.tar.gz.age
```

```bash
# new server, fresh distro
curl -sSL https://virtues.com/sh | sudo sh
sudo systemctl stop virtues
sudo virtues restore --key-file /path/to/recovery-key /tmp/migration.tar.gz.age
sudo systemctl start virtues
virtues pair
```

The restore brings back the old server's key and resets the database logins
to match (see [Restoring](#restoring)), so `sudo virtues migrate` is needed
only when the key check fails.

A restore also brings the old server's identity, because the database stores
the iroh secret. Paired devices keep working against the new machine. Then
revoke the devices you no longer use from the new server
(`virtues device rm`).

## Upgrades and rollback

An upgrade stages a whole release into `releases/<slot>/`, preflights it (the
staged binary must pass `migrate --check` and a version smoke test), then
activates by flipping the `current` symlink, so the binary, web and actions
move together. A failure before the flip leaves the server untouched. A
failure after it flips back.

`virtues upgrade --pre` takes the newest prerelease once and does not persist;
`virtues channel prerelease` does. `virtues prepare` stages and preflights,
and `virtues activate` installs what it staged. `virtues upgrade --only
web,actions` refreshes the payload in the current release with no binary
swap, migration or restart.

**Rollback is `sudo virtues rollback`.** There is no
`/usr/local/bin/virtues.bak`, and moving binaries by hand can delete the live
one.

**Schema is never rolled back.** Migrations only go forward and the previous
release tolerates a newer schema. If it cannot read the migrated schema,
restore from backup.

Full model: [update-paradigm.md](../record/update-paradigm.md),
[`docs/operate/upgrading.md`](../../docs/operate/upgrading.md).

## 402 on chat

The codes come from virtues-api (`services/virtues-api/src/bearer_auth.rs`,
`routes/ai.rs`) and Atlas (`services/virtues-atlas/src/routes/credits.rs`).
The server words them in `payment_required_message`
(`virtues-core/src/virtues_api/client.rs`).

| Code | Meaning | Fix |
|---|---|---|
| `wallet_empty` | The balance is spent, or the account has no wallet because it never subscribed. The server tells the two apart from its last-known entitlement. | Top up in `Settings → Billing`, or subscribe. |
| `wallet_expired` | The wallet is past its expiry: the subscription lapsed. | Stripe portal from `Settings → Billing`. |
| `topup_disabled`, `auto_topup_disabled` | Auto top-up is off, by the owner or by a breaker. | Fix the card in the portal, then turn it back on. |
| `card_declined`, `authentication_required` | The card needs updating, or the payment needs 3-D Secure. | Stripe portal. |
| `monthly_cap_reached` | The owner's monthly cap on top-ups. | Wait, or raise it in Settings. |
| `subscription_inactive` | Stripe says cancelled or past due. | Stripe portal. |
| `background_paused` | The wallet is empty and the call was background work, which never charges the card. | Top up. |

On a `wallet_empty` 402 the server tries one auto top-up through Atlas and
retries the call. Two breakers in `client.rs` turn auto top-up off: failed
charges in 24 hours reaching `AUTO_TOPUP_FAILURE_THRESHOLD`, and successful
ones in a rolling 24 hours passing `AUTO_TOPUP_MAX_PER_WINDOW`, which stops a
runaway loop from charging the card repeatedly.

A 401 `unknown_key` means virtues-api does not know the server's key. Link
the server again with the hidden `virtues subscribe`.

A BYO provider key bypasses the wallet: chat goes from the server to the
provider directly.

## Source-connect and networks

The OAuth return hop goes back to the server, so the browser's location
matters. `services/virtues-api/src/routes/oauth.rs` classifies the
`return_url`:

- **Loopback** (`localhost`, `127.0.0.1`) gets a direct 302. That covers a
  browser on the server and the desktop app's `127.0.0.1:7117` origin, so
  connecting a source through the desktop app works away from home.
- **A private IP or a `.local` name** gets an interstitial with "Continue on
  my home network". Away from home the click fails with a clear message.

A browser aimed at the server's LAN address needs the person to be home. The
apps do not.

## Diagnostics

The server sends one beacon, the crash beacon (`cli/report_crash.rs`).

- **When:** `POST <atlas>/diag/crash` from systemd's `ExecStopPost=` hook,
  only when `SERVICE_RESULT` is `signal`, `core-dump`, `watchdog`, `abort`,
  `oom-kill` or a non-zero `exit-code`. A clean `systemctl stop` sends
  nothing.
- **Payload:** `{box_id, version, service_result, exit_code, exit_status,
  journal_tail_filtered, ts}`.
- **The journal tail is filtered** (`tail_journal`, `keep_line`). It keeps
  the last 50 lines that are either not one of our JSON log records (panics,
  backtraces, loader and OOM messages) or our own ERROR records, except
  those from a skill subprocess. INFO, WARN and DEBUG records are dropped,
  because they describe what the person did. When the filter keeps nothing,
  nothing is sent; never fall back to the unfiltered tail. There is no byte
  cap.
- **`box_id` does not read `/etc/machine-id`.** `cli/diag.rs` returns
  `VIRTUES_BOX_ID` when set, and nothing sets it, so every server sends
  `h:<sha256(hostname)[..16]>`.

To disable it, add this line to `/var/lib/virtues/virtues.env` and run
`sudo systemctl restart virtues`. `diag::enabled()` reads the process env, so
a line in any other file has no effect:

```
VIRTUES_DIAG=off
```

`false`, `0`, `no` and `disabled` also work, in any case. The default is on.
`virtues status --json` reports the state as `diag_enabled`.

## When this doesn't cover it

`virtues status --json` (`cli/commands/status_json.rs`) emits
`{schema_version, virtues_version, diag_enabled, box_id, auth, pair, billing,
actions, network, recent_events}`: device and pair-token counts, auto top-up
and BYO state, skill health, and recent auth events. It must never include a
secret, user content or a paired device's IP, so that it stays safe to paste.

If the daemon won't start far enough to run it:

```bash
sudo journalctl -u virtues -n 100 --no-pager
virtues doctor
```
