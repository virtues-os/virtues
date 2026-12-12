# Deployment & Runtime Architecture

> How Virtues ships and runs. Companion to
> [`open-relay.md`](../record/open-relay.md) (how a paired device reaches the
> box) and [`entitlement.md`](entitlement.md) (the cloud wall).

## Overview

| Tier | What it is | How it ships | Privilege |
|---|---|---|---|
| **Home box** | `virtues` binary and the `virtues-embed` llama-server sidecar | `curl -sSL https://virtues.com/sh \| sudo sh`, then systemd units | Runs as the `virtues` user; see [Privilege](#privilege) |
| **Cloud sidecar** (Virtues-operated) | `atlas` and `virtues-api` | Docker images on one dedicated server behind Caddy | `docker run`, no orchestrator |
| **Clients** | Web UI (SvelteKit), iOS app, Mac collector | Static site / App Store / signed pkg | None |

The box is native and the cloud runs in containers. No Compose, Quadlet,
Kubernetes or Nomad is used anywhere, and the two cloud Dockerfiles
(`services/virtues-atlas/Dockerfile`, `services/virtues-api/Dockerfile`) are
the only ones. Do not containerize the box: systemd already restarts and
hardens units, native Postgres is one package, and the box drives its own
host (updates flip release slots, repairs change ownership and units, the
web terminal is a shell on the machine), which a container would have to be
granted back.

`release-server.yml` also signs and notarizes an `aarch64-darwin` build of
the server; the Mac server is in
[macos-server-plan.md](../plan/macos-server-plan.md).

## Home box: native install via `tools/bootstrap.sh` + `virtues-installer`

`virtues.com/sh` is a 302 redirect to the `bootstrap.sh` asset of the latest
stable GitHub Release, so the script and the binaries it fetches are gated
on the same tag and no server-side copy can drift. The command uses `-L`
because the endpoint is a redirect. `release-server.yml` claims GitHub's
Latest flag for a stable box tag, and the Mac, Windows and Linux-desktop
workflows publish with `make_latest: false`, so the one-liner never serves a
prerelease or another product. Testers use `virtues update --pre` or
`virtues.com/sh-pre`.

Bootstrap downloads the platform's `virtues-installer` from the release,
verifies its sha, and execs it. The installer is idempotent. Its order is in
`tools/virtues-installer/src/flow.rs`:

1. Inference mode is resolved, and a manual endpoint validated, before
   anything changes the system.
2. System packages (`apt` with the PGDG repo, or `dnf`): Postgres 18,
   pgvector, tmux, libgomp.
3. The `virtues` system user, the data dir (default `/var/lib/virtues`), and
   the Postgres role, database, `vector` extension and NOLOGIN separation
   roles the migrations expect.
4. The release: the tarball is verified against its `.sha256`, staged in a
   slot under `/usr/local/share/virtues/releases/`, and the `current` link
   flipped. `virtues update` and `rollback` work within that layout.
5. The `virtues-embed` sidecar in bundled mode, then libpdfium.
6. The env file `<data dir>/virtues.env` (`VIRTUES_ENCRYPTION_KEY` is
   generated only if absent), migrations, and `virtues.service`.
7. `systemctl enable` and `restart`, so a reinstall replaces a running old
   binary, then the health check and the pairing code. The install does not
   run `virtues init`; `--no-init` is accepted and ignored.

The install needs no `make` command and no `.env` editing. Subscription is
opt-in and separate from install.

**Servers with the old installer's data disk.** The appliance installer that
was removed in `a0142c761` booted servers from a small card and mounted a
data disk labeled `virtues-data` at `/var/lib/virtues`. The
`data-disk-layout` repair (`virtues-core/src/cli/system_repairs.rs`) moves
those servers to a different layout. The disk is mounted at `/srv/virtues`
and owned by root, with `state/` bind-mounted at `/var/lib/virtues` and
`releases/` bind-mounted at `/usr/local/share/virtues`. Every path above
stays the same. `tools/move-releases-to-data-disk.sh` does the move and
explains why the layout looks like this.

**`--appliance`.** The operating system's policy for a dedicated server runs
only with this flag: security-only automatic updates with no automatic
reboot, firewall rules (ufw or firewalld opening 8000/tcp and 5353/udp; the
application firewall on a Mac), the `C.UTF-8`
locale, and the hostname `virtues` (skip with `VIRTUES_KEEP_HOSTNAME=1`).
Without the flag the installer prints one line of advice for each and
changes nothing, and a re-run leaves whatever an earlier run set. The
sudoers file is not on that list: every Linux install writes it, because
the server's updates (`sudo -n systemd-run`, `service::request_root_verb`),
the sandbox and the door depend on it.

**Firewall.** Pairing doesn't need an open port. A device with the server id
pairs through the relay and then connects directly through a closed firewall
(`agents/plan/relay-pairing-plan.md`), so no install opens the iroh port,
51820/udp. The two ports `--appliance` opens are for what starts on the
network: 8000/tcp for the app's search and a typed code, and 5353/udp for
`.local` names. Without the flag, the install's line for a running firewall
says to paste a pairing line or scan the QR code, and gives the command to
open those two.

## Privilege

`virtues.service` runs as `User=virtues` with no capabilities, and so do the
inference sidecars. Reach is iroh over a relay: the box dials outbound, so
no component needs `NET_ADMIN` or `/dev/net/tun`.

The `virtues` user is still privileged. The installer grants it passwordless
sudo (`/etc/sudoers.d/virtues`), because the account has no password and the
owner's admin shell is the auth-gated web terminal running as that user; the
unit sets `NoNewPrivileges=false` so that works. The boundary is therefore
authentication to the box, and the uid is no boundary. Code the box did not
ship (imported skills) runs under `systemd-run` with `NoNewPrivileges=yes`,
so it cannot take that route to root; see
[architecture.md](architecture.md#dispatch).

`cli/update.rs` disables and removes a leftover `virtues-wireguard.service`
on boxes updating from a build that had one. Keep it until no such box
remains.

## Networking: mDNS on the LAN

The server advertises itself on every platform (`server::presence`):
`_http._tcp` on its port, named `Virtues on <host name>`, with TXT `path=/`
and `service=virtues`, under the name the machine already answers for
(`virtues.local` on a Linux box installed with `--appliance`).

- The desktop app's browse keeps only answers with `service=virtues`. The
  phone and Mac apps scan the subnet on port 8000 instead.
- It runs only on an install, so a dev checkout stays quiet, and it
  withdraws the advertisement when the server stops.
- On Linux the server runs its own responder (the `mdns-sd` crate). On a Mac
  it registers with macOS's own responder through the DNS-SD API, because a
  second responder announcing the Mac's host name makes macOS rename the
  Mac.
- An older box has Avahi and `/etc/avahi/services/virtues.service`. The
  installer leaves both, and the server does not advertise while that file
  exists, so a browser never sees two answers for one server.
  `virtues uninstall` removes the file.
- The server binds one explicit port (`:8000` HTTP, no TLS surface). There
  is no port to forward and no router detection.

## Cloud sidecar: `atlas` + `virtues-api` on one server

The cloud half is the metered edge: Stripe billing (atlas), the AI, web and
bank passthrough (virtues-api), and the map files boxes download.

- **Two Docker images**, built on the server from a pushed commit. No
  registry sits in the path.
- **One dedicated server** runs both as `docker run --network host`
  containers behind **Caddy**, which terminates TLS for `atlas.virtues.com`
  and `api.virtues.com`. Env is in root-only files,
  `/etc/virtues/{atlas,api}.env`.
- **Postgres on the same server**, over the local socket. Continuous WAL
  archiving plus scheduled full and differential backups go to object
  storage off the server, encrypted. A restore was tested before production
  data landed.
- **Maps**: once a month the operator's intranet creates a temporary server
  that cuts the Protomaps build and uploads it to a private bucket, writing
  `latest.json` last (`deploy/maps/run.sh`), then deletes the server.
  virtues-api reads the bucket with a read-only key (the five
  `VIRTUES_MAPS_S3_*` variables in `api.env`) and streams each file to the
  box, outside request tracing. The dedicated server's own cut timer is
  disabled; its last copy in `/srv/maps` is served only if the bucket
  variables are removed ([plan](../plan/cloud-vps-move-plan.md)).
- **Access**: SSH by key only; the firewall opens 22, 80 and 443.
- **The relay runs on its own server**, so a deploy or a map download never
  touches remote access.

One server was chosen over a managed platform for cost, unmetered bandwidth
for the map files, and a workload small enough that one machine with
backups off it is the simplest fit.

### Monitoring

The monitoring scripts are on the servers and are not in this repo. Both
servers run `virtues-health` every ten minutes and email the operator when
something changes, and once a day while it stays wrong. It covers disks and
RAID, failed units, both containers, the public `/health` endpoints, backup
age and WAL archiving, certificate expiry, and map storage.

- The map routes log nothing, so the map storage check is the only place a
  storage failure shows.
- Each server checks the other's public endpoints, because a dead server
  cannot report itself.
- A failed backup and a failed disk email immediately.
- Docker logs are capped (`local` driver, 5 × 20 MB).

## Installer env divergence

Dev and CI both provision Postgres more generously than a box does, so an
install-path bug can pass both and still stop a real box from booting:

| where | the `virtues` role | separation roles (`virtues_view_reader`, `virtues_skill_writer`) |
|---|---|---|
| dev (`Makefile`) | `LOGIN CREATEDB CREATEROLE` | pre-created |
| CI (`ci.yml`) | the service's superuser | pre-created by a setup step |
| a box (`install.rs`) | `createuser --no-createrole` | pre-created as `postgres` by `provision_separation_roles()`, `WITH ADMIN OPTION` |

A migration that needs a cluster privilege the box's role lacks passes
locally and in CI, then aborts at pool connect on a box, which exits the
server. So green CI is not evidence the installer works. When an
install-path failure shows up in CI, fix the installer and leave the
workflow alone. A new cluster role goes into `provision_separation_roles()`
in the same change as its migration.

## Release pipeline

**Home-box releases:**

- `release-server.yml` builds on a `v*` tag push: `x86_64-unknown-linux-gnu`
  and `aarch64-unknown-linux-gnu`, each natively on its own Ubuntu 22.04
  runner, plus the signed `aarch64-darwin` build.
- Each tarball and its sha256 upload to a draft GitHub Release. A publish
  job makes the draft live after every build is in.
- `tools/bootstrap.sh` finds the release through the GitHub API at install
  time. There is no separate manifest or update server.
- `make release-staging` cuts a prerelease: it tags the tip of
  `origin/staging` as the next `vX.Y.Z-staging.N` and pushes the tag. The
  prefix is the next stable, N counts up across prefixes, and it refuses a
  commit `ci.yml` has not passed (`tools/release-staging.sh`; `DRY_RUN=1`
  previews).
- `prune-prereleases.yml` runs weekly and deletes the releases (never the
  tags) of server prereleases a stable has overtaken, keeping the newest
  five (`tools/prune-prereleases.py`). Being scheduled, it runs from
  `main`'s copy.

**Which tags a box reads.** One release list carries every product: the box
(`vX.Y.Z`, `vX.Y.Z-staging.N`, `edge`), the apps (`mac-*`, `win-*`,
`linux-desktop-*`) and the model bucket (`models-1`, published as a
prerelease). The updater (`is_box_tag` in `cli/update.rs`) and
`bootstrap.sh`'s `resolve_tag` take the newest box tag among the newest 30
releases. Releases cut before 2026-10-19 carry an updater that skips only
`mac-` tags, so a box running one takes the newest prerelease of any other
product as its `--pre` target and then fails to download it. While such
boxes exist, cut a box prerelease after publishing any other prerelease (a
new models bucket, `win-edge`, `linux-desktop-edge`), so the box's is newest
again.

**Cloud releases:**

```sh
make deploy-virtues-api REF=<sha|tag|branch>
make deploy-atlas REF=<sha|tag|branch>
make deploy-rollback SVC=virtues-api        # back to the image before the last deploy
```

`tools/deploy-service.sh` builds the image on the server from exactly that
commit (it must be pushed; a branch name means `origin/<branch>`), starts it
on a spare port against the live config, and swaps it in only if it answers
(`/ready` for virtues-api, `/health` for atlas). The replaced image is kept
as `<service>:previous`, and a container that does not come up is rolled
back automatically. One deploy per service runs at a time.

- **Migrations stay append-only.** The smoke test runs against the live
  database and both services migrate on startup, so a failed smoke test
  leaves the running service untouched but its migration applied. The old
  image must keep working on the newer schema. A rename leaves a view under
  the old name for the image it replaces (virtues-api's 0011 does).
  virtues-api starts with sqlx's `ignore_missing`, so a rollback image boots
  past migrations it does not know.
- **Env changes need a recreate.** `docker restart` re-runs the existing
  container, so it neither picks up a new image nor re-reads the env file.
  After editing `/etc/virtues/*.env`, redeploy the running ref.
- **Check what a deploy changed**, after a model change in particular:

```sh
docker logs virtues-api 2>&1 | grep -i "model catalog"    # want: model catalog loaded count=NNN
docker logs virtues-api 2>&1 | grep -ciE "ERROR|panic"    # want: 0
curl -s https://api.virtues.com/health                    # want: 200
```

A zero error count matters most on a model change. virtues-api logs
`SLOT DEFAULTS are NOT in the gateway catalog` at error level when a slot id
no longer exists upstream, and every request routed to that slot then fails
with a 404.
