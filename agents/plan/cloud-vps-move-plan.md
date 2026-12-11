# Moving the cloud services off the dedicated server

**Written 2026-11-19, updated 2026-11-30. Slices 1 and 2 are done; no server
is ordered. The intranet moved onto the dedicated server on 2026-11-29, so it
has to move off again before the server is cancelled.**

atlas, virtues-api, their Postgres and the operator's intranet run on one
dedicated server ([record](../record/cloud-consolidation.md),
[how it runs](../build/deployment.md#cloud-sidecar-atlas--virtues-api-on-one-server)).
This plan moves the services to a small VPS and the intranet to a VPS of its
own, then cancels the dedicated server. Delete this plan then; what survives
is a dated entry in the record and the updated runbook.

## Sizes that set the plan

Read off the server on 2026-11-19: the two services use 33 MB of memory and
under 2% CPU, Postgres is 30 MB with a 6 MB full backup, and the map files
are 331 GB in two builds. The monthly map cut needs about 140 GB of scratch
and 51 minutes on 8 cores. The image build sets the VPS size:
`tools/deploy-service.sh` compiles the Rust services on the server, which
needs about 4 cores and 8 GB. The intranet's build needs about 2 cores and
4 GB.

## Decisions

1. **How a server gets a map file.** Decided 2026-11-19: through the API,
   which fetches the file from storage and passes it on. A short-lived link
   straight to storage was turned down because it shows the storage provider
   which address took which square.
2. **Who starts the map cut.** Decided 2026-11-19: the intranet, each month,
   on a temporary server.
3. **Where the intranet goes.** Decided 2026-11-30: a VPS of its own, which
   keeps its data and its deploy access apart from the billing services.
4. Open: whether the dedicated server is cancelled at the first renewal
   after the cutover or kept one more period for an easier rollback.
5. Open: the 18 GB folder of model test files in the server's home
   directory. Move it, archive it, or delete it.
6. Open: where the copy of the env files lives. In the backup bucket,
   encrypted with a passphrase only the owner has, or in the owner's
   password manager.

## What must not change

- **Map downloads stay unlogged and go through our API.** Which squares a
  Virtues server takes is location data
  (`services/virtues-api/src/routes/maps.rs`). A read that reaches storage
  carries the API server's address and the square's name, and nothing of the
  server that asked. Bucket access logging stays off. The limit: the storage
  provider also hosts the API server, so it could match the time of a
  connection to the time of a read.
- **No released server needs an update.** The routes, the index and the
  `Range` behavior stay as they are.
- **Backups stay off the server and in another region,** encrypted, with WAL
  archiving.

## The work, in order

### 0. Before anything moves

- Put an encrypted copy of `/etc/virtues/{api,atlas,alert}.env` off the
  server (decision 6). Without it, losing the server means re-issuing every
  provider key.
- Lower the DNS TTL of the one public name that is not yet at 60 seconds.
- Check that no provider dashboard allowlists the server's address.

### 1. virtues-api reads maps from the bucket

Done 2026-11-19. Rollback: remove the five `VIRTUES_MAPS_S3_*` variables from
`api.env` and redeploy, and the directory source takes over. One check is
left: read a Virtues server's log after its next daily sync.

### 2. The map cut runs on a temporary instance

Done 2026-11-19 (`deploy/maps/run.sh`). `/srv/maps` on the dedicated server
is slice 1's rollback and no longer gets newer. The planet download decides
how long a run takes: 15 minutes in the rehearsal and 86 in the first
published run. The intranet ends a run after five hours.

### 3. The new VPS and a rehearsal

- Check stock with a cart preview before ordering. On 2026-11-29 the
  provider's stock API reported plans as available that checkout refused.
- Restore the database from the backup bucket with archiving switched off, so
  the rehearsal cannot write into the live backup set.
- Build both images there (`DEPLOY_HOST`), and copy the Caddyfile, the
  certificates and `/srv/loader`.
- Check through `--resolve`, without touching DNS: both `/health` endpoints,
  a metered AI call, the payment webhook's signature check, a map file, and
  row counts against production.
- Write each step into `deployment.md` as it is done. That section becomes
  the rebuild runbook.

### 4. Cutover

About a minute of downtime; the last move took 53 seconds.

1. Stop both containers on the dedicated server, then Postgres, so the last
   WAL segment reaches the backup bucket. Disable Postgres and the backup
   timers there. Two servers must never archive into one backup set.
2. On the VPS, restore to the latest point and compare row counts and the
   ledger sum with the numbers taken in step 1.
3. Start both containers. Point the DNS names at the VPS, IPv6 included.
4. Check from outside, watch a real charge land, and take a fresh full
   backup.

Rollback: point DNS back and start the dedicated server's Postgres and
containers. Anything written after the cutover has to be dumped back first,
because the ledger is on the VPS by then.

The intranet moves to its own VPS the way it moved onto the server, which
took about two and a half minutes. That VPS needs a Caddy of its own. The
intranet's two root cron lines, its health check and its repo's `DEPLOY_HOST`
secret move with it.

### 5. After the cutover

- Remove the directory source from the maps routes, `VIRTUES_MAPS_DIR`, and
  the `/srv/maps` mount in `tools/deploy-service.sh` (dated TODO in
  `routes/maps.rs`).
- Remove the RAID and SMART checks from the VPS's `virtues-health`.
- Update `deployment.md`, `deploy/maps/README.md` and the serving paragraph
  of [record/map-tiles.md](../record/map-tiles.md).
- Cancel the dedicated server only after the intranet is off it.
- Add a dated entry to the record and delete this plan.

## What gets worse

Image builds share 4 cores with the live services, so a deploy will likely
trip the intranet's CPU alert. The VPS has one virtual disk and no mirror;
the provider's daily backup and the tested restore cover that.

Not part of this: the relay's second server, and the website's database
([cloud-consolidation-plan.md](cloud-consolidation-plan.md)).
