# Skill architecture

The implementation contract for the skill system: how core loads, reconciles
and runs skills. What a skill is and its keys are in
[skill-shape.md](skill-shape.md), and the first design record is
[`applets.md`](../record/applets.md). How to write one is
[`skills/AUTHORING.md`](../../skills/AUTHORING.md) (builtin, compiled) and
[`skills/AGENTS.md`](../../skills/AGENTS.md) (chat-authored, declarative).
This page does not repeat either.

## A skill's shape is derived from its fields

A skill is a folder with a `SKILL.md` (`skill_templates/skill.rs` reads it;
a `manifest.toml` in the state root is converted first by
`skill_templates/convert.rs`). There is no `runtime` field. `gate` is a
read-only query whose empty result skips the run, `run` naming code makes a
subprocess, the body is an agent loop (after `run`, if both are set), and a
`view.html` with none of these is a view core never invokes. Code that needs
the shape derives it from field presence. **Nothing may add a field that
declares the shape.**

## Field ownership

`SKILL.md` keys and `app_skills` columns are disjoint: the file owns what
the skill is, SQL owns what state it is in (`enabled`, the current schedule,
`memory`, runs, a fanned-out `credential_id`). The per-field table is in
AUTHORING.md's "Field ownership". The contract here is the direction:
**reconcile writes folder → SQL, never the reverse**, and a UI toggle writes
SQL only. A new field is assigned to exactly one side.

## Two skill roots

| root | path on a box | env override | lifecycle |
|---|---|---|---|
| **shipped** | `/usr/local/share/virtues/skills` | `VIRTUES_SKILLS_DIR` | package data: root-owned, replaced wholesale each release |
| **state** | `/var/lib/virtues/skills` | `VIRTUES_SKILL_STATE_DIR` | per-box state: service-owned, never touched by the installer |

In a dev checkout they are `skills/` and the gitignored `data/skills/`
(`shipped_root()` / `state_root()` in `skill_templates/mod.rs`).

- Everything core writes at runtime goes to the state root: chat-authored
  skills under `user/<name>/`, imported and forked skills under their own
  name, and the owner's changes to shipped skills under `overrides/`.
- `resolve_skill_dir()` checks state first, so a skill in the state root
  **shadows** a shipped one with the same dir, and deleting it reverts to
  the shipped version.
- Reconcile's system-row GC is guarded on the **shipped** root's template
  count, never the merged catalog's. A shipped root that failed to load plus
  one authored skill is a non-empty catalog, and guarding on that would
  delete every system row.

## Reconcile

`reconcile_templates(db)` is the only writer of folder → SQL.
`reload_and_reconcile()` is the one way to apply on-disk changes: it
converts any `manifest.toml` in the state root, swaps the cached catalog,
then reconciles. Callers are boot (`server/mod.rs`, after migrations),
`POST /api/admin/reconcile`, Git import, skill setup from chat, and
credential or device pairing changes (`api/source_auth.rs`, `api/pair.rs`),
which change per-credential fan-out.

- Reconcile is global and not transactional, so it serializes on
  `reconcile_lock()` internally. Every caller is covered.
- It must be idempotent: back-to-back runs produce no diff
  (`reconcile_is_idempotent` test).

## Dispatch

`skill_runner::run_skill` runs these gates in order, and an early exit never
reaches the heavy phase:

1. Fetch the row; reject a trigger the skill does not declare.
2. View-only (no `run`, no prompt): skip silently. The scheduler never
   enqueues these either.
3. A prompt needs a model. Until the owner connects AI, a run the owner did
   not start waits with no run row. "Run now" and a message still run and
   fail with the reason.
4. Webhook: must resolve to a `device_id` or a `credential_id`.
5. Singleton: a wake during a live run records a `skipped` run.
6. Limits (`skill_runner/limits.rs`), then the run row, then credentials,
   then the `gate` (no rows records a `skipped` run and starts no code or
   model; a `message` wake is exempt), then the subprocess, then the agent.

**Subprocess.** `command[0]` without a `/` resolves to a Cargo-built binary
(`VIRTUES_SKILLS_BIN_DIR`, then `/usr/local/libexec/virtues`, then beside
the running core binary in dev), else it is left for `PATH`. Input
(`config`, decrypted `credentials`, `payload`) goes on stdin. The
environment is cleared and rebuilt from `ENV_PASSTHROUGH`, which carries
service endpoints and paths, never secrets. That path is for shipped code,
which runs directly as the box user.

**Sandbox.** A skill whose folder does not resolve under the shipped root
runs in the sandbox (`sandbox`, `skill_runner/sandboxed.rs`): a transient
`systemd-run` unit with a throwaway user, no network and the box's data
hidden.

- It sees its folder read-only at `/skill` (its working directory), its own
  lake folder at `/lake` (indexed into `lake_objects` after each run, and
  refused while over 2 GB), the whole lake read-only at `/data/lake`, and
  the Postgres socket with `DATABASE_URL` logged in as
  `virtues_skill_writer`.
- Its credentials are a file, `$CREDENTIALS_DIRECTORY/credentials.json`, and
  stdin carries `"credentials": null`.
- It reaches the internet only through an egress proxy for the run
  (`egress`), which allows any public host, refuses the box and its network,
  and records each request in `app_skill_run_requests`.
- A release build without `systemd-run` refuses the run. It never runs the
  skill unsandboxed.

**Views** are served by `server/skill_views.rs` into a `sandbox="allow-scripts"`
iframe with an opaque origin, and every file carries a CSP `sandbox
allow-scripts`, so a view loaded on its own (a link to it, a typed address)
gets the same opaque origin and never the box's. Svelte components are never
loaded from a skill folder: the app bundle is trusted code and skill folders
are not.

## Why subprocesses

Fork-per-trigger via `tokio::process` costs no dependency and little time
per run. Containers were rejected: a cold container start is slower than a
fork, and a registry and image pipeline add nothing when the owner is the
only one installing extensions. Work that must outlive a core restart does
not belong in an in-process supervisor, which dies with core.

## Where things live

| What | Where |
|---|---|
| The format, and converting to it | [`virtues-core/src/skill_templates/skill.rs`](../../virtues-core/src/skill_templates/skill.rs), [`convert.rs`](../../virtues-core/src/skill_templates/convert.rs) |
| Catalog, roots, reconcile | [`virtues-core/src/skill_templates/mod.rs`](../../virtues-core/src/skill_templates/mod.rs) |
| Runner, sandbox, env | [`virtues-core/src/skill_runner/mod.rs`](../../virtues-core/src/skill_runner/mod.rs) |
| Views | [`virtues-core/src/server/skill_views.rs`](../../virtues-core/src/server/skill_views.rs) |
| Skills UI | [`apps/web/src/lib/components/skills/`](../../apps/web/src/lib/components/skills/) |
