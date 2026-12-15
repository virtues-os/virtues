# Renaming "applet" to "skill"

Between 2026-11-29 and 2026-11-30 the word "applet" left the code, the
database, the routes, the settings and every stored name. A folder with a
`SKILL.md` is a skill, in the sense the Agent Skills spec uses, and the one
row the server makes from it is a skill too. People see three words: a skill,
a site (a skill with a view) and a server task (a skill that runs a program).
The words people see had changed on 2026-11-21; this record covers the code's
word. The shape a skill has now is in
[build/skill-shape.md](../build/skill-shape.md). The audit that listed
everything the old word reached is
`applet-name-dependencies.md` (removed 2026-12-01, in git history).

## What was decided first

The owner decided on 2026-11-29: one row per folder and no table per word;
the folder is a skill; ids become the skill's name; source syncs are skills;
and agent tasks are removed, so a prompt that starts itself is a skill with a
trigger. Assistant tasks already on servers were deleted.

## What changed, in order

Each slice was built on `wave` on its own, because several agents work in
the same files.

1. **The manifest.** `gate:` became its own key, so a program can run after
   a gate and receive its rows. A saved `run: sql` is read as a gate. The
   reader leaves out metadata keys and tool names it does not know and says
   which, and still refuses a name one or two letters off a known one.
2. **The model check.** A program that calls a model lists the slots in
   `models:`. `BearerClient::post_json` refuses a model call from a run whose
   skill has no prompt and no `models:`, and sums a run's spend against its
   per-run limit.
3. **What a run changed.** Each recorded output says whether the run made
   the record or changed one that was there (migration 0122).
4. **The thread pass became a skill**, `skills/thread-pass/`, with its due
   rule as the gate and `each: thread` running one pass per thread.
5. **Agent tasks were removed** (migration 0123), with the request worker,
   standing tasks and the request spending limits in Settings.
6. **The ids.** Migration 0125 added `former_id`. A skill's id became its
   name, and one account's row became `<name>.<account id>`. Every reconcile
   first moves rows still under a former id (`skill_templates/former_ids.rs`).
7. **The rename itself**, as release A:
   1. Tables and schemas: `app_skills`, `app_skill_runs`,
      `app_skill_run_outputs`, `app_skill_run_requests`,
      `app_skill_schema_migrations`, and `skill_<name>` schemas (migration
      0128). The saved-file rewrite (`skill_templates/skill_rename.rs`)
      rewrites a saved skill's gate, prompt, view and table files once and
      keeps a copy of each in `.before-skill-rename/` in the state root.
   2. Stored values: `applet` became `skill` in the AI call log, visits,
      attention keys, the lake's kind and folder, and the crash reporter's
      tag (migration 0129).
   3. What a device or page keeps: the pairing key `skill_ids` and the page
      block `<virtues-site>`.
   4. Routes: `/api/skills`, the `/` menu at `/api/composer/skills`, views at
      `/view/<id>/` and `/api/view/query`.
   5. The code's names: the tools `skill`, `use_skill` and
      `update_skill_memory` (migration 0131), the column `skill_id`
      (migration 0134), the page block's node `site` in document contract
      version 4, the web app's identifiers, the repo folder `skills/` and the
      crate `virtues-skills`.
   6. What the upgrade moves: the environment keys `VIRTUES_SKILLS_DIR`,
      `VIRTUES_SKILLS_BIN_DIR` and `VIRTUES_SKILL_STATE_DIR`, the installed
      paths, the release archive's folders, and the root repair
      `skill-folders`.
   7. The planned stop, an upgrade from before release A installing A first.

Release A shipped as `v0.2.0-staging.22`. In release A the server read both
names and wrote the new ones.

## The rehearsals on a copy of a real server

On 2026-11-30 a copy of a real server's database snapshot was migrated and
run in a scratch clone and a Postgres cluster of its own, with the server's
identity deleted from the copy first. Nothing from the copy entered the repo,
and the copy and the cluster were deleted afterwards.

- **The ids.** Reconciled with its own skill folders the way boot does it,
  every row with a folder in the catalog moved to its name, and no row, run,
  memory, saved state, on/off setting or table version was lost. A second
  reconcile moved nothing. Rows with no folder kept their old ids then; a
  later change (below) moves the ones you or the assistant made. The run
  found an older fault: a `manifest.toml` with only a view and tables
  converted to a `SKILL.md` the reader refused. The converter now writes such
  a folder as a plain site.
- **Release A as a whole.** `virtues migrate` applied every pending
  migration, and every row, run, output, table version and page count
  matched before and after under the new names. The first boot rewrote the
  saved skill files that named an old table, and the second rewrote nothing.
  A view logged in as the reader and read its own `skill_` schema, and was
  refused `credentials`. With both roles renamed in one transaction, the same
  binary found the new names and logged in.
- **Not covered:** the root repairs running as root, the installer, a Linux
  server, a rollback, the scheduler running skills, anything that needs a
  model, and the page block's rewrite on load, since no page in the copy held
  an old block.

## Release B was cancelled

The plan had a release B to stop reading the old names, after servers had
taken release A, with a renamed server tarball as the stop. On 2026-11-30 the
owner chose to remove the old names at once instead, and accepted that a
server which skips a step is fixed by hand. Commit 0c02cd74b removed the old
routes, the old environment keys and folders, the `virtues applet` command,
the old tool names, the old tab types and addresses, and the tarball stop.
The database roles became `virtues_view_reader` and `virtues_skill_writer`.
Commits 29befe82c and c41cda32c finished the web app's crumb and the console
socket's route.

Two audits of that commit found that it also removed code that was still
converting saved data. Commit 89001c97c put those converters back and fixed
two faults in the upgrade order: the preflight (`migrate --check`, run while
the old server is up) had renamed the roles under it, and a slot staged by an
older upgrader left the skill links pointing at folders it did not have.

What the removal breaks: a server older than `v0.2.0-staging.22` that
upgrades straight past it gets no shipped skills until it is reinstalled,
and old chats show setup cards as plain tool calls. Its commit also said an
old backup restores without your own skills; a later change made restore
read the old folder name, so it restores them.

Commit 0c5afce16 then made every id a name. A row you or the assistant made
that no template produces takes the name its old id spells, unless a
template has that name or the row is one account's or device's. A row the
move cannot rename keeps its old id, and its schema is the one its old id
named.

## What still converts old names, and why

Each of these reads data that a server, phone or page saved before the
rename, which nothing else can rewrite.

| Converter | Where | What it converts |
|---|---|---|
| The applied migrations | 0128, 0129, 0131, 0134 | tables, schemas, stored values, tool names and columns, for a server that has not yet migrated |
| `skill-folders` | `cli/system_repairs.rs`, and the installer | moves the state root's `applets` folder to `skills`, renames the folders in each release slot, and rewrites the env file and `install.json` to the new keys |
| `db-logins` | `cli/system_repairs.rs`, and the installer | renames the old database roles where a cluster still has them and resets both passwords; it leaves them alone under `migrate --check` |
| The saved-file rewrite | `skill_templates/skill_rename.rs` | table and schema names in skill files saved in the state root |
| The id move and the former-id lookup | `skill_templates/former_ids.rs`, `scheduler::skills::current_id` | rows still under an old id, including one of yours with no folder (`name_from_old_id`); a phone posting to `/webhook/<old id>` from its keychain, a page's site block and a pin that name an old id |
| The old id in the schema slug | `scheduler::skills::skill_slug` | a row the id move could not rename keeps the schema its old id named |
| Restore | `cli/restore.rs` | a backup taken before the rename keeps your skills under `applets/` |
| The old run-file folder | `skill-folders` in `cli/system_repairs.rs` | removes `<data dir>/applet-env`, which a run killed by an upgrade can leave with a decrypted key in it |
| `formerly` in the document contract | `crates/virtues-document/src/contract.rs` | a page saved under contract version 3 holds a skill's view as an `applet` element, and one saved under version 4 as a `site` element; either is read as `skillView` |
| The pairing record alias | `crates/virtues-reach-client/src/model.rs` | a phone's saved pairing record that says `applet_ids` |
| The outbox column migration | `crates/virtues-reach-client/src/outbox.rs` | a phone's local outbox whose key column is still `applet_key` or `action_key` |
| A gate written in `run` moved to `gate` | `skill_templates/skill_rename.rs` | skill files saved before `gate:` existed, with `run: sql …` or a `.sql` file in `run` |
