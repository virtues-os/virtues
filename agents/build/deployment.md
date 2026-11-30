# Deployment & Runtime Architecture

> How Virtues ships and runs. Companion to
> [`open-relay.md`](../record/open-relay.md) (how a paired device reaches the
> box) and [`entitlement.md`](entitlement.md) (the cloud wall).

---

## Overview

**Two shipping shapes — native Linux binary for the home box, Docker images on one server for the cloud — and nothing else.**

| Tier | What it is | How it ships | Privilege |
|---|---|---|---|
| **Home box** | `virtues` binary (+ the `virtues-embed` llama-server sidecar) | `curl -sSL https://virtues.com/sh \| sudo sh` → systemd units | Runs as the `virtues` user; see [Privilege](#privilege) |
| **Cloud sidecar** (Virtues-operated) | `atlas` + `virtues-api` services | Docker images on one dedicated server + Caddy | `docker run`, no orchestrator |
| **Clients** | Web UI (SvelteKit), iOS app, Mac collector | Static site / App Store / signed pkg | None |

There is no Compose, no Quadlet, no Kubernetes, no Nomad anywhere in the product. The cloud sidecar is the only thing that runs in containers, and it's there because cloud → containers is the right call for stateless services behind a TLS terminator.

---

## Home box: native install via `tools/bootstrap.sh` + `virtues-installer`

`curl -sSL https://virtues.com/sh | sudo sh` runs the bootstrap, which is `tools/bootstrap.sh`. The website (`virtues.com`, SvelteKit on Vercel) serves `/sh` as a **302 redirect to the latest stable GitHub Release asset** (`bootstrap.sh`, uploaded by release-server.yml), so the script and the binaries it fetches version together — gated on the same tag — and no server-side copy exists to drift. The canonical command uses `-sSL` because the endpoint is a redirect (`-L` follows it). The website route (`src/routes/sh/+server.ts`) is just:

```ts
// virtues.com/sh
redirect(302, 'https://github.com/virtues-os/virtues/releases/latest/download/bootstrap.sh');
```

`releases/latest` is whichever release GitHub flags Latest. `release-server.yml` claims that flag explicitly for a stable box tag, and the Mac, Windows and Linux-desktop workflows publish with `make_latest: false`, so the one-liner serves the newest stable box release and never a prerelease. Testers opt into prereleases with `virtues upgrade --pre` (or `virtues.com/sh-pre`).

Bootstrap downloads the platform-specific `virtues-installer` binary from the latest GitHub Release, sha-verifies it, and execs it. The installer is idempotent; its order is `tools/virtues-installer/src/flow.rs`:

1. **System packages.** `apt` (Debian/Ubuntu, adding the PGDG repo) or `dnf` (Fedora): tmux, libgomp, and Postgres 18 + pgvector on a box that keeps the distro's. With `--appliance`, on apt systems, turn on security-only automatic updates with no automatic reboot (`enable_security_updates`) and set the system locale to `C.UTF-8` (`ensure_utf8_locale`).
2. **Network.** With `--appliance`, set the hostname to `virtues` (skip with `VIRTUES_KEEP_HOSTNAME=1`), and when firewalld or ufw is running, open 8000/tcp, mDNS (5353/udp) and the iroh port 51820/udp (`open_firewall`). The server advertises itself; see [Networking](#networking-mdns-on-the-lan).
3. **User and database.** Create the `virtues` system user and the data dir (default `/var/lib/virtues`), then the Postgres role, database, `vector` extension and the NOLOGIN separation roles the migrations expect.
4. **Binary.** Resolve the release, verify the tarball against its `.sha256`, stage it into a release slot under `/usr/local/share/virtues/releases/` and flip the `current` link (`download.rs`; `virtues upgrade` and `rollback` work within that layout).
5. **Local inference.** The CPU llama-server sidecar (`virtues-embed`) in bundled mode, nothing for manual endpoints. Then libpdfium.
6. **Config.** Write the install manifest and the env file `<data dir>/virtues.env` (generating `VIRTUES_ENCRYPTION_KEY` only if it is absent), run migrations, and write `/etc/systemd/system/virtues.service` (`User=virtues`, `EnvironmentFile=-<data dir>/virtues.env`, `server --port 8000`).
7. **Start** with `systemctl enable` + `restart`, so a reinstall replaces a running old binary. Run the health check, then print the pairing code with `virtues pair --no-wait` as the `virtues` user, and one line saying to enter it in the app or scan its QR code. `virtues init` stays a command, and the install doesn't run it; `--no-init` is accepted and ignored.

No `make` commands and no `.env` editing. Subscription is opt-in and decoupled from install.

**`--appliance`.** The operating system's policy for a dedicated server runs only with this flag: automatic security updates, firewall rules (ufw or firewalld, and the application firewall on a Mac) and the system locale. Without it the installer prints one line of advice for each and changes nothing, and a re-run leaves whatever an earlier run set. The sudoers file is not on that list: the server's updates (`sudo -n systemd-run`, `service::request_root_verb`), the sandbox and the door depend on it, so every Linux install writes it.

### Why native and not containers

The earlier plan was Podman + Quadlet on the box (rationale was "rootless + self-healing units"). That was abandoned because:

- **Quadlet adds a layer we don't need.** systemd already gives us restart-on-failure, dependency ordering, and per-unit security hardening (`ProtectSystem=`, `PrivateTmp=`, `CapabilityBoundingSet=`). Wrapping that in Podman wrappers in Quadlet wrappers in systemd stacked leaky abstractions on top of each other.
- **Native Postgres is simpler.** Postgres-in-container needs volume mounts, init hooks, healthchecks; native Postgres is one apt package with a vendor-maintained systemd unit.
- **The box drives its own host.** Upgrades flip release slots, repairs change file ownership and units, and the web terminal is a shell on the machine. A container would have to be granted all of that back.

The container trade-off makes sense in the cloud (multi-tenant, immutable infra, deploy via image push). It doesn't make sense on a single-tenant box you own.

---

## Privilege

`virtues.service` runs as `User=virtues` with no capabilities, and so do the
inference sidecars. Reach is iroh over a relay: the box dials outbound, so no
component needs `NET_ADMIN` or `/dev/net/tun`.

That is not the same as unprivileged. The installer grants the `virtues` user
passwordless sudo (`/etc/sudoers.d/virtues`), because the account has no
password and the owner's admin shell is the auth-gated web terminal running as
that user; the unit sets `NoNewPrivileges=false` so that works. The boundary is
therefore authentication to the box, not the uid. Code the box did not ship
(imported applets) runs under `systemd-run` with `NoNewPrivileges=yes` so it
cannot take that route to root; see [architecture.md](architecture.md#dispatch).

`cli/upgrade.rs` disables and removes a leftover `virtues-wireguard.service`
from boxes upgrading off a build that had one; keep it until no such box
remains.

---

## Networking: mDNS on the LAN

The server advertises itself on every platform (`server::presence`):
`_http._tcp` on its port, named `Virtues on <host name>`,
with TXT `path=/` and `service=virtues`, under the name the machine already
answers for (`virtues.local` on a Linux box installed with `--appliance`). The
desktop app's browse keeps only answers with `service=virtues`; the phone
and Mac apps scan the subnet on port 8000 instead. It runs only on an
install, so a dev checkout stays quiet, and it withdraws the advertisement
when the server stops. On Linux the server runs its own responder (the
`mdns-sd` crate). On a Mac it registers the service with macOS's own
responder through the DNS-SD API, because a second responder announcing the
Mac's host name makes macOS rename the Mac.

Boxes installed before this have Avahi and
`/etc/avahi/services/virtues.service`. The installer leaves both, and the
server does not advertise while that file exists, so a browser never sees
two answers for one server. `virtues uninstall` removes the file. The
server binds a single explicit port (`:8000` HTTP, no TLS surface).

SSDP is gone with the pinhole wizard: there is no port to forward, so there is
no router to detect.

---

## Cloud sidecar: `atlas` + `virtues-api` on one server

The cloud half is the *metered* edge — Stripe billing (atlas) and the AI/web/bank passthrough (virtues-api), plus the map files boxes download. Single tenant from a box's perspective; multi-tenant from the cloud's perspective. Shipped as:

- **Two Docker images** (`services/virtues-atlas/Dockerfile`, `services/virtues-api/Dockerfile`), built **on the server** from a pushed commit — no registry sits in the path.
- **One dedicated server** runs both as `docker run --network host` units behind **Caddy**, which terminates TLS for `atlas.virtues.com` + `api.virtues.com` and reverse-proxies to the containers. Env lives in root-only files, `/etc/virtues/{atlas,api}.env`.
- **Postgres on the same server**, over the local socket. Continuous WAL archiving plus scheduled full and differential backups go to object storage off the server, encrypted; a restore was tested before any production data landed.
- **Maps**: once a month the operator's intranet creates a temporary server that cuts the Protomaps build and uploads it to a private object storage bucket, writing `latest.json` last (`deploy/maps/run.sh`), then deletes the server. virtues-api reads the bucket with a key that can only read it (the five `VIRTUES_MAPS_S3_*` variables in `api.env`) and streams each file to the box, outside request tracing. The dedicated server's own cut timer is disabled; its last copy stays in `/srv/maps` and is served only if the bucket variables are removed ([plan](../plan/cloud-vps-move-plan.md)).
- **Access**: SSH by key only; the firewall opens 22, 80 and 443.

Why one server and not a managed platform: cost, unmetered bandwidth for the map files, and a workload small enough that one machine with backups off it is the simplest fit. The relay runs on its own server so a deploy or a map download never touches remote access.

### Monitoring

Both servers run `virtues-health` every ten minutes and email the operator (through Resend) when something changes and once a day while it stays wrong. It checks RAID (a degraded or missing array, mirrors that disagree after a scrub, `mdmonitor` not running), SMART health and wear, disk space, failed systemd units, both containers, the public `/health` endpoints, backup age and WAL archiving, certificate expiry, and map storage (the API's key can read `latest.json`, and the build it names is no more than 45 days old). The map routes log nothing, so that check is the only place a storage failure shows. Each server also checks the other's public endpoints, because a dead server cannot report itself. A failed backup emails immediately (`OnFailure=`), as does an `mdadm` failure event (a failed or missing disk, a degraded array); the monthly scrub's progress events are dropped unless it finds a mismatch. The monthly map cut no longer runs on either server: it runs on a temporary server and reports each step, a failure included, to the operator's intranet (`deploy/maps/README.md`). Docker logs are capped (`local` driver, 5 × 20 MB).

---

## Installer env divergence

Dev and CI both provision Postgres more generously than a box does, so an
install-path bug can pass both and still stop a real box from booting:

| where | the `virtues` role | separation roles (`virtues_face_reader`, `virtues_applet_writer`) |
|---|---|---|
| dev (`Makefile`) | `LOGIN CREATEDB CREATEROLE` | pre-created |
| CI (`ci.yml`) | the service's superuser | pre-created by a setup step |
| a box (`install.rs`) | `createuser --no-createrole` | pre-created as `postgres` by `provision_separation_roles()`, `WITH ADMIN OPTION` |

A migration that needs a cluster privilege the box's role lacks passes locally
and in CI and then aborts at pool connect on a box, which exits the server. So
green CI is not evidence the installer works, and when an install-path failure
shows up in CI, fix the installer, not the workflow. A new cluster role goes
into `provision_separation_roles()` in the same change as its migration.

---

## Release pipeline

**Home-box releases:**
- GitHub Actions workflow `release-server.yml` builds the `virtues` binary on tag push (`v*`).
- Matrix: `x86_64-unknown-linux-gnu` + `aarch64-unknown-linux-gnu`, each built natively on its own Ubuntu 22.04 runner.
- Each tarball + sha256 uploads to the GitHub Release as a draft. A publish job flips draft → live after both arches are built.
- `tools/bootstrap.sh` discovers the latest release via the GitHub API at install time — no separate "manifest" or update server.
- `make release-staging` cuts a prerelease: it tags the tip of `origin/staging` as the next `vX.Y.Z-staging.N` and pushes the tag. The prefix is the next stable, N counts up across prefixes, and it refuses a commit ci.yml has not passed (`tools/release-staging.sh`; `DRY_RUN=1` previews).
- `prune-prereleases.yml` runs weekly and deletes the releases (never the tags) of server prereleases a stable has overtaken, keeping the newest five (`tools/prune-prereleases.py`). Being scheduled, it runs from `main`'s copy.

**Which tags a box reads.** One release list carries every product: the box (`vX.Y.Z`, `vX.Y.Z-staging.N`, `edge`), the apps (`mac-*`, `win-*`, `linux-desktop-*`) and the model bucket (`models-1`, published as a prerelease). The upgrader (`is_box_tag` in `cli/upgrade.rs`) and `bootstrap.sh`'s `resolve_tag` take the newest release among the newest 30 whose tag is a box tag. Releases cut before 2026-10-19 carry an upgrader that only skips `mac-` tags, so a box running one takes the newest prerelease of any other product as its `--pre` target and then fails to download it. While such boxes exist, cut a box prerelease after publishing any other prerelease (a new models bucket, `win-edge`, `linux-desktop-edge`), so the box's is newest again.

**Cloud releases:**

```sh
make deploy-virtues-api REF=<sha|tag|branch>
make deploy-atlas REF=<sha|tag|branch>
make deploy-rollback SVC=virtues-api        # back to the image before the last deploy
```

`tools/deploy-service.sh` builds the image on the server from exactly that
commit (it must be pushed; a branch name means `origin/<branch>`), starts it on
a spare port against the live config, and swaps it in only if it answers
(`/ready` for virtues-api, `/health` for atlas). The replaced image is kept as
`<service>:previous`, and a container that does not come up is rolled back
automatically. One deploy per service runs at a time.

**The smoke test runs against the live database, and both services migrate on
startup.** A failed smoke test leaves the running service untouched, but a
migration the new image applied stays applied. Migrations are append-only, so
the old image keeps working on the newer schema — keep it that way. A rename
leaves a view under the old name for the image it replaces (virtues-api's
0011 does). virtues-api starts with sqlx's `ignore_missing`, so a rollback
image boots past migrations it does not know; an image built before that
setting cannot, and refuses to start once a newer migration has run.

**Env changes need a recreate.** `docker restart` re-runs the existing
container, so it neither picks up a new image nor re-reads the env file. After
editing `/etc/virtues/*.env`, redeploy the running ref (or `rm -f` + `run` with
the same flags the script uses).

**Check what a deploy changed.** After a model change in particular:

```sh
docker logs virtues-api 2>&1 | grep -i "model catalog"    # want: catalog loaded count=NNN
docker logs virtues-api 2>&1 | grep -ciE "ERROR|panic"    # want: 0
curl -s https://api.virtues.com/health                    # want: 200
```

A zero error count is the check that matters most on a model change: virtues-api
logs `SLOT DEFAULTS are NOT in the gateway catalog` at error level when a slot id
no longer exists upstream, which is the one failure that 404s every user we route
to it.

---

## Removed deployment files

- `docker-compose.yml` (deleted — orphaned by native install)
- `deploy/quadlet/` (deleted — orphaned by native install)
- `deploy/wireguard.Dockerfile`, `crates/virtues-wg`, and any privileged
  networking daemon — reach is iroh over the relay
- Nomad job files (gone — replaced by `docker run` on the cloud server)

The cloud `services/{atlas,virtues-api}/Dockerfile` are the only Dockerfiles that still matter.
