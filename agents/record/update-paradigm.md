# Box update paradigm

How a server moves between builds. Designed after one `virtues upgrade` on
2026-07-09 failed in three ways, and built by 2026-08-17. Current behavior
is in `virtues-core/src/cli/upgrade.rs` and `cli/slots.rs`. Read the three
failures before changing the design.

## The three failures

1. **A version string could not tell two prerelease builds apart.** Every
   prerelease reported the bare crate version, so the upgrade compared two
   equal strings and stopped with "nothing to do". The equality check ran
   before the `--force` check, so `--force` did not help.
2. **A migration mismatch stopped the upgrade after the swap.** A server
   that had run a branch build had that branch's migrations applied. The
   mainline build lacked them, and sqlx refuses a database with an applied
   migration the binary does not carry. That check ran after the binary,
   the web files and the skills had been replaced, so the server was left
   half-upgraded and down.
3. **The upgrade assumed one set of sidecar services.** It stopped and
   started two units by name. On a server with a different inference setup
   the real sidecar was never restarted, so a release that changed the
   sidecar's contract ran against the old process.

## What was built for each

- **Build identity is the commit.** A release carries a `BUILD.json` with
  its commit, and the upgrade compares that with the running binary's.
- **Preflight before any swap.** The staged binary runs a `--version` smoke
  test and `migrate --check`, which compares the applied migrations with
  its own set and applies nothing. A failure leaves the server untouched.
  `--force` skips the equality check and the lineage check, and never the
  smoke test.
- **Whole-release slots.** A release is staged into `releases/<slot>/` and
  activated by flipping the `current` symlink, so the binary, the web files
  and the skills move together. `virtues rollback` is the same flip in
  reverse. Two slots are kept: the current one and one previous. `prepare`
  stages and preflights ahead of time, and `activate` is a flip, a
  migration and a restart.
- **The installer records the server's shape** in `install.json`, and the
  upgrade reads the unit list from it (`install_manifest.rs`). Sidecars
  restart only when the release replaces their binaries.
- **`virtues upgrade --only web` or `--only skills`** refreshes files in
  the live slot with no migration and no restart.

## Migration lineage policy

- **A migration keeps its number and checksum from branch to main.** A
  server that ran the branch then accepts mainline after the merge. Never
  renumber a migration that has run anywhere.
- **A server that ran a branch build stays on that branch's builds** until
  the branch merges. The preflight refuses a mainline build that lacks the
  applied migrations.
- **Boot does not enforce lineage.** `run_migrations` sets
  `ignore_missing`, because one dev database serves many branches. The
  enforcement point is `migrate --check` in the upgrade path
  (`database/mod.rs`).
- **Crossing lineages is explicit and destructive:** `virtues reset` drops
  the schema, or the server is installed again.
