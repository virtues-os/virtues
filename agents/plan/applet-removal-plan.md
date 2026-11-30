# Skills: one folder, three paths, and the end of "applet"

Status: decided on 2026-11-29. Slices 1 to 7 (release A) are built on
`wave`. Slice 6 was tried on a copy of a real server's snapshot on
2026-11-30, and so was release A as a whole, the same day. Release B is not
built.

People see three words: task, skill and site
([task-skill-site-plan.md](task-skill-site-plan.md)). The code and the
database still say "applet" for the one row a folder makes. This plan
replaces that word with "skill", in the sense the Agent Skills spec uses it:
a folder with a `SKILL.md`. It says what a skill is, the rules that make its
paths hold, the work in order, and how the stored names change. The
inventory of everything that depends on the old word is in
[applet-name-dependencies.md](../record/applet-name-dependencies.md).

## Decided

- One row per folder, and no table per word (2026-11-22).
- The folder is a skill. "Applet" leaves the code, the database and every
  stored name: tables, schemas, roles, routes and ids.
- A skill is code that runs with no model, a model, or code then a model,
  with an optional gate first.
- Source syncs are skills.
- Ids become the skill's name.
- Agent tasks are removed: a prompt that starts itself is a skill with a
  trigger. Assistant tasks already on servers are deleted.
- In the code, "skill" means the folder. On the Skills page it means a
  prompt nothing starts.
- The Skills page opens filtered to the skills you or the assistant made,
  with a way to see all of them.
- A skill that starts itself may change anything its tools allow.
- Embedding calls do not count as model calls.

## What a skill is

A skill is one folder with one `SKILL.md`. The server makes one row from it,
or one row per connected account for a source sync (`per_credential`,
`skill_templates/mod.rs`).

```
skills/<name>/
├── SKILL.md      name, description, allowed-tools, metadata
├── scripts/      optional code
├── references/   optional files the model may read (charts has one)
├── assets/       optional files the skill uses
├── view.html     optional view; a skill with a view is what people call a site
└── tables/       optional tables the skill owns, append-only
```

A skill takes one of three paths.

| Path | What runs | Example today |
|---|---|---|
| Code | The program `metadata.run` names runs on its trigger. No prompt. | the Gmail sync, document extraction, backups |
| Model | The body of `SKILL.md` is the prompt, run as an agent loop with the tools in `allowed-tools`. | weekly-review, morning-examen |
| Code, then model | The program runs first, and what it returns is given to the prompt (`skill_runner/mod.rs:536-541`). | wiki-editor |

Any path may have a gate: read-only SQL that runs first, on the reader
login (`skill_runner/run_sql.rs`, `server/faces.rs:415`). When it returns no
rows, the run stops before anything else starts and costs nothing. The model
sees what the gate returned. The gate applies only to runs that start
themselves; a skill started from chat skips it
(`skill_runner/mod.rs:446-458`).

"Code" means no prompt. A program can still call a model inside its own
code: transcription, bookmark reading, photo reading and the nightly day
chain all do. Rule 2 is how a skill says so.

### Examples

Both are invented.

A code skill with a gate, writing its own table:

```markdown
---
name: trip-costs
description: Each night, totals what you spent on each trip you named, into its own table.
metadata:
  invoke: none
  trigger: cron 0 0 3 * * *
  gate: SELECT 1 FROM data_financial_transaction WHERE created_at > now() - interval '1 day' LIMIT 1
  run: scripts/total.py
---
```

A model skill with a gate:

```markdown
---
name: plant-check
description: Looks at your new plant photos and says which plant looks dry.
allowed-tools: think sql_query
metadata:
  invoke: none
  trigger: new data_content_photo
  gate: SELECT id FROM new_rows WHERE extraction->>'subject' ILIKE '%plant%'
  model: lite
  limit: $0.02 per run, $0.10 per day
---
For each photo, say whether a plant in it looks dry...
```

## The rules that make the paths hold

### Rule 1: `gate` is its own key

Today `run` holds one value, a program or SQL, never both
(`skill_templates/skill.rs:202-206`). With SQL and no prompt, the runner
records the row count and returns (`skill_runner/mod.rs:474-481`). So a
program cannot have a gate today, and nothing reads `run: sql` as anything
but a gate in front of a prompt.

- `gate:` holds the SQL. `run:` holds only a program.
- A program after a gate is new behavior: the runner runs the gate, then the
  program, and hands the program the rows.
- A gate with nothing after it stays valid and records the row count, as a
  SQL-only skill does today. `skill.rs:224` refuses that shape once `run` is
  gone, so the reader changes with it.
- Skills already saved on servers say `run: sql`. The reader accepts it as a
  gate for one release with a dated `TODO`, and the setup tool writes `gate:`
  from the same slice: its guidance (`crates/virtues-registry/src/tools.rs:1291`),
  its `run` parameter and `explain_run_sql` (`api/skill_setup.rs:88, 222-229,
  332`), the reader's error at `skill.rs:578`, and the comments in
  `server/faces.rs:481, 567`.
- This reverses slice 7 of [applet-shape.md](applet-shape.md), which put the
  SQL into `run` (migration 0072).

### Rule 2: a program that calls a model says which

`model:` today is the prompt's slot. A missing key reads as `standard`
(`skill.rs:242-250`), the writer only emits `deep` or `lite`
(`skill.rs:498-501`), and the slot is stored only when there is a prompt
(`skill.rs:341`). Ten shipped prompt skills have no `model:` line and run on
Standard, wiki-editor and charts among them. So `model:` cannot also mean
"this skill uses a model". A body already says that.

- `model:` stays the prompt's slot, unchanged.
- A new key, `models:`, lists the slots a program calls inside its own code:
  `models: omni` for transcription and photo reading, `models: lite, omni`
  for bookmark reading, `models: standard, lite` for the day chain.
- A model call made inside a run whose skill has no prompt and no `models:`
  is refused. The check sits in `BearerClient::post_json`
  (`virtues_api/client.rs:717`), which every shipped model call goes
  through, and which already reads the run id
  (`VIRTUES_APPLET_RUN_ID`, `client.rs:987`). It is per route, because the
  same client also carries calls that are not model calls, such as Plaid's
  (`skill_runner/mod.rs:1115-1118`).
- A `$ per run` limit does not reach a program today: `max_cost_micros`
  reaches only the agent loop (`agent/skill_runner.rs:135`), and the
  pre-run check covers only the daily cap (`skill_runner/limits.rs:227`).
  The same check in `post_json` sums the run's spend and refuses past the
  per-run limit.
- A refused call gets a plain sentence in
  `apps/web/src/lib/applets/palette.ts` (`PLAIN_REASONS`), not the raw
  error. Limits for the four programs are set above what they spend on an
  ordinary day: a refused transcription is a voice memo nobody can read.
- Code people add runs in the sandbox, with no route to the server's API
  (`skill_runner/sandboxed.rs`). It cannot spend the server's model money.
  An author who declares `secrets:` can pay a provider with their own key
  through the egress proxy.
- An override file may set `model` today (`skill.rs:54`). It may not set
  `models:`, so an override cannot turn model use on for a shipped program.
- Embeddings go to the on-box embedding server or an endpoint set in
  Settings (`search/embedder.rs`), not through `post_json`. They do not
  count as a model call under this rule.
- Nothing on screen says which path a skill takes. Where data goes is in the
  manual and in [privacy-boundary.md](../build/privacy-boundary.md).

### Rule 3: a skill that starts itself may change what its tools allow

A skill starts one of two ways: from chat or the `/` menu, or by itself on a
schedule, a data trigger or a webhook. Either way it may change anything its
tools allow, including tasks, threads, people, places and links you made.

What bounds a skill that starts itself is what bounds any skill:

- `allowed-tools` in its `SKILL.md`, which says which records it can write;
- its `limit:`, which caps what it spends and how long it runs;
- its run history, which records each run and the records the run made
  or changed;
- a deletion goes through `api::deletions` like any other, so it leaves a
  tombstone.

A skill may still ask before it changes something. The morning thread pass
does: it suggests tasks, filings and archiving in the Inbox
([thread-agent-plan.md](thread-agent-plan.md)), and stays as built.

The tool that carries suggestions works only inside a thread pass today:
`make_suggestion` refuses unless a pass is running
(`tools/thread_pass.rs:31-35`), and `propose` (`api/suggestions.rs:187`)
needs a thread, accepts only task, file or archive (migration 0116), keeps
one suggestion per thread per day, and has no author. A second skill that
wants to ask first needs it widened: a nullable thread, more kinds, an
author column, a daily cap per author, and new copy for the Triage row
(`apps/web/src/lib/components/inbox/SuggestionDetail.svelte:35`).

## How it fits the Agent Skills spec

`SKILL.md` already follows the open spec (agentskills.io).

- **The same as the spec:** `name` and `description` (required), `license`,
  `compatibility`, `allowed-tools`, a `metadata` map of strings, and the
  folders `scripts/`, `references/` and `assets/`. The runner offers
  `references/` to the model (`agent/skill_runner.rs:128`).
- **Ours, under `metadata`:** `invoke`, `trigger`, `gate`, `run`, `model`,
  `models`, `limit`, `source`, `writes`, `secrets`, `enabled`, `icon`,
  `color`, `forked-from`, `id`. The spec allows extra keys there.
- **Ours, beside `SKILL.md`:** `view.html` and `tables/`. The spec allows
  extra files.
- **Where we differ, and should not:** the reader refuses any `metadata` key
  it does not know (`skill.rs:165`) and any unknown name in `allowed-tools`
  (`skill.rs:947`). A skill from the market, with `author` or `version` in
  its metadata, is refused. The reader should ignore unknown metadata keys,
  drop unknown tool names, and say on the skill's page what it ignored.
- **Where we differ on purpose:** in the spec a model always reads the
  skill. Ours can run a program on a trigger with no model.
- **Not self-contained yet:** a shipped program is named by its binary
  (`skill.rs:1326`), and its source sits in a second folder
  (`applets/bookmark-enrichment/` holds `SKILL.md`, `applets/bookmark_enrichment/`
  holds `main.rs`).

## What a row is, said once

`kind_of` in `scheduler/skills.rs:1029` is the one rule that says what a
row is; `derived_kind` wraps it. Today it gives four kinds: a site (it has a
view), the server's task (a program), the assistant's task (a prompt that
starts itself), and a skill (a prompt nothing starts). With agent tasks
removed it gives three: site, server task, and skill. A prompt that starts
itself is a skill with a trigger, listed on the Skills page with when it
runs. Whether a row has a view is a file on disk, so the kind is worked out
when it is asked for.

Who made a row is worked out the same way, from where its folder lives:
`origin_of` (`scheduler/skills.rs:1008`) gives system, user, ai or source.
The server's own work has `invoke: none` and is listed only on Server
tasks.

- **The Skills page** opens filtered to yours (`origin_of` user or ai), with
  a way to see all of them, the built-in ones included.
- **The `/` menu** lists yours, and typing a name finds a built-in one too,
  so `/weekly-review` works on a new server.

## Slices

In order.

1. **The manifest.** Built on `wave`: `gate:` and the runner change that
   lets a program run after one, with the rows in its input's `gate`;
   `run: sql` read as a gate, and moved to `gate` by a save through setup;
   the setup tool, its guidance, `AUTHORING.md` and `AGENTS.md` rewritten
   around the three paths; the reader leaving out unknown metadata keys and
   tool names, which the load log and setup's reply (`left_out`) name, while
   a name one or two letters off a known one is still refused as a typo.
   Left: showing what was left out on the skill's page.
2. **The model check.** Built on `wave`: `models:` in the reader (a program
   only), on transcription, bookmark reading, photo reading and the day
   chain, with a test that exactly these four carry it; the check and the
   per-run sum in `post_json`, with the codes `skill_model_undeclared` and
   `skill_run_limit`; the plain reasons on the run log. The slot is logged,
   not enforced, because one model can fill several slots. The four keep
   the limits they had: none has a `$ per run` limit yet, and one is set
   only after what each spends in a run has been measured.
3. **What a run changed.** Built on `wave`: each record of what a run wrote
   (`app_applet_run_outputs`, migration 0122) says whether the run made it
   or changed something that was there. `create_page` and `create_task`
   make; `edit_page`, `revise_article` and `update_task` change. The run
   history reads "Made …. Changed …." No tool lets a run delete a record, so
   there is nothing to record for deletions; a program's own writes are
   rules and are not recorded here. Widening `suggest` for a second skill
   waits until a skill needs it.
4. **The thread pass becomes a skill.** Built on `wave`:
   `applets/thread-pass/SKILL.md` holds the prompt, the due rule as its
   `gate`, the morning start as its trigger (`cron 0 */15 6-23 * * *`, the
   server's time), and `$0.05 per run, $0.20 per day, 8 steps`. Three runner
   changes made it possible: `each: thread`, one pass per thread the gate
   returns, which opens the thread's pack and handles before the pass and
   marks the thread looked at after it (`skill_runner::run_each_thread`,
   `thread_pass::open` and `close`); the thread id in the run's tool context;
   and `N steps` in `limit:`. The reader login may now read
   `app_assistant_profile.is_suggesting` for the gate. The loop in
   `server/mod.rs` is gone, and `POST /api/threads/:id/pass` runs the skill
   for one thread, skipping the gate. This reverses the choice in
   [thread-agent-plan.md](thread-agent-plan.md), slice 1, that the pass has
   no skill file. Its model calls are now tagged `applet` in `app_ai_calls`,
   not `thread_pass`.
5. **Agent tasks removed.** Built on `wave`, as
   [Removing agent tasks](#removing-agent-tasks) lists, with migration 0123.
   The spending limits for requests in Settings (`request_run_limit_micros`,
   `request_day_limit_micros`) went with them, and the kind rule now gives
   three kinds. It comes before the ids, so the migration that rewrites ids
   has fewer columns to reach.
6. **The ids.** Built on `wave`, in two commits. The first made the server
   ready: migration 0125 adds `app_applets.former_id`, every route that
   takes an id from outside resolves a former id to the current one
   (`scheduler::skills::current_id`, the `AppletIdPath` extractor), and
   the code that reads meaning from an id reads both forms. The second
   switched: the reader gives a skill its name as its id and keeps the old
   one as its former id (`skill::id_for_dir`, `former_id_for_dir`); one
   account's row is `<name>.<account id>`; and every reconcile first moves
   rows still under a former id (`skill_templates/former_ids.rs`). See
   [The ids](#the-ids).

   **The rehearsal, 2026-11-30.** A copy of a real server's database from
   2026-11-29 was migrated to `wave` and reconciled with its own skill
   folders, the way boot does it, from a scratch clone. Every row with a
   folder in the catalog moved to its name. No row, run, memory, saved state,
   on/off setting or table version was lost, every run followed its skill, and
   a second reconcile moved nothing. Account rows came out as
   `<name>.cred_…` and device rows as `<name>.dev_…`. Rows with no folder
   keep their old ids and work as before: rows made outside a folder, and a
   skill the converter refuses. That refusal predates this plan: a
   `manifest.toml` with only a view and tables converts to a `SKILL.md`
   that says `invoke: assistant` with nothing to run, which the reader
   refuses, so the folder has not loaded since the converter shipped. The
   converter now writes such a folder as a plain site (`invoke: none`), so
   it loads and the next reconcile moves its row.
7. **The rename, in two releases.** See [The rename](#the-rename). Release
   A is built in this order, each piece on its own, because the word appears
   about 4,400 times across 330 files and several agents work in them:
   1. **The database's names.** One claimed migration renames the five
      tables to `app_skills`, `app_skill_runs`, `app_skill_run_outputs`,
      `app_skill_run_requests` and `app_skill_schema_migrations`, and each
      `applet_<name>` schema to `skill_<name>`; the Rust and the SQL catalog
      the model reads move with it. The saved-file rewrite ships in the
      same piece, because a skill's gate, prompt, view and table files name
      its schema and the tables: it rewrites them once, keeping a copy of
      each file it changes, and also rewrites a skill's own former id.
      Built on `wave` with migration 0128 and
      `skill_templates/skill_rename.rs`: the rewrite runs before every
      reconcile, keeps copies under `.before-skill-rename/` in the state
      root, and a table file changed only by the rename keeps its applied
      version (`tools::skill_schema::replay_pending` turns the text back to
      compare checksums). The migration also rewrites a skill's memory and
      the queries published pages run. A schema the server's login does not
      own keeps its name, with a warning. The column `applet_id` in the runs
      and table-version tables is renamed with piece 5, where the JSON keys
      and Rust names it maps to change.
   2. **Stored values**: `applet` in `app_ai_calls.feature`,
      `producer_kind`, `app_visits.kind` and attention keys, the lake's kind
      and folder, and the crash reporter's tag. Built on `wave` with
      migration 0129: each becomes `skill` (`skill:`, `skill_new:` for the
      keys, `skill.log` for the log kind), the lake's `applets/` folder moves
      to `skills/` with its rows at startup
      (`storage::lake::move_skill_folder`), a visit sent as `applet` by an
      app built before the rename is kept as `skill`, and the crash reporter
      reads both tags. The capability switch `applets` and the tool names in
      `enabled_tools` move with piece 5.
   3. **What a device or page keeps**: the pairing key `skill_ids` beside
      `applet_ids`, and the page block `virtues-site`, read in both forms.
      Built on `wave`: the pairing replies and the device-ids route send
      both keys; the reach client and the Mac collector read `skill_ids`
      and fall back to `applet_ids`, and save the map as `skill_ids` while
      still reading records saved as `applet_ids` or `action_ids`. The
      document contract writes `<virtues-site>` and still reads
      `<virtues-applet>`, so the model's tag guide names the new tag. The
      node's own name, `applet`, is stored in each page's document state;
      it is renamed with piece 5 through a contract version, since an app on
      the older contract drops a node it cannot name.
   4. **Routes**: the `/` menu moves to its own path, then `/api/skills`,
      with the old routes answering too. Built on `wave` for release A: the
      menu is at `/api/composer/skills` and still at `GET /api/skills` for
      apps built before the rename; each skill's routes are under
      `/api/skills/:id` and `/api/applets/:id`, its view token is
      `view-token`; views are served at `/view/<id>/` and query
      `/api/view/query`, with `/face/` and `/api/face/query` answering too;
      devices refetch at `/api/devices/skill-ids`, and the Mac collector
      falls back to `applet-ids` on a 404. The list of skills stays at
      `GET /api/applets` until release B, when `GET /api/skills` stops being
      the menu and becomes the list. Views are not at `/site/`, which is the
      app's own address for a site's page.
   5. **The code's names**: Rust modules and types, the repo folder, the
      crate, the web app's identifiers, the tool names (old names stay
      readable in stored chats and in a saved skill's `allowed-tools`), the
      command `virtues skill`, the lints and the docs. In parts, because
      other agents work in most of these files:
      1. The tool names `applet`, `use_applet` and `update_applet_memory`,
         the capability `applets`, and the tool names stored in
         `enabled_tools`. Built on `wave`: the tools are `skill`,
         `use_skill` and `update_skill_memory`, and what the model reads
         about them says skill; the capability is `skills`; migration 0131
         renames the keys in `enabled_tools` and in Settings' history; the
         saved-file rewrite renames them in a saved skill's
         `allowed-tools`; the web app draws the old names in old chats.
      2. The column `applet_id`, with the JSON keys and Rust names it maps
         to. Built on `wave`: migration 0134 renames `applet_id` in the runs
         and table-version tables and `app_ai_calls.applet_run_id` to
         `skill_id` and `skill_run_id`, with their constraints and indexes,
         and in a skill's memory and published pages' queries; the SQL in
         the code, the run struct and the runs filter (which still takes
         `applet_id`) follow, and the saved-file rewrite renames the columns
         in saved skills. Other JSON keys called `applet_id`, in tool
         results and the `/` menu, change with the Rust names in part 4.
      3. The page block's node name, through a contract version. Built on
         `wave` as contract version 4: the node is `site`, with
         `"formerly": ["applet"]`. The server reads an element stored under
         a former name as the new node and records it, so the repair it
         runs when it opens a page (`put_back_in_contract`) writes the
         block back as `site`, keeping its attributes and id, before any
         app binds. Apps on contract 3 are refused a page at 4, as with
         every bump, and take the new web bundle from their server.
      4. Rust modules and types, and the command `virtues skill`.
      5. The web app's identifiers. Built on `wave`: `lib/skills/`,
         `components/skills/`, `stores/skills.svelte.ts`, the components
         named Skill… and `ServerTasksPage`; the `/` menu's store is
         `skillMenu`. Data keys keep their old names (retired tool names,
         search words, icon names, the `applet_id` old chats hold). Tab
         types are `skill` and `skills`, and a tab saved under `applet`,
         `applets` or `applet-view` restores as one of them. The setup
         tool's result and the run trigger's reply say `skill_id`. Left:
         the word in comments and messages, in the server and the app.
      6. The repo folder and the crate, with piece 6's paths, and the lints
         and docs. Built on `wave` without piece 6's paths: the repo folder
         is `skills/` and the crate `virtues-skills`; the dev checkout, the
         tests, the build commands, the lints and their baseline,
         `.gitignore`, the rules' path globs, the docs and the comments that
         cite the folder follow, and the current docs say skill. The
         release archive still names its folders `applets` and
         `applets-bin`, which every installed server's upgrader looks for;
         the release script copies `skills/` into `applets/`. Piece 6 moves
         the archive's folders with the installed paths.
   6. **What the upgrade moves**: the environment variables, the installed
      paths, the archive's folders, and the two roles, which only `postgres`
      can rename. This piece needs a run on each platform the release script
      targets. In steps, each safe to ship before the next:
      1. Read either name. Built on `wave`: the server reads
         `VIRTUES_SKILLS_DIR`, `VIRTUES_SKILLS_BIN_DIR` and
         `VIRTUES_SKILL_STATE_DIR` before the old names, looks for
         `/usr/local/share/virtues/skills` before `applets`, reads a state
         root's `skills` folder once one sits beside `applets`, and in a dev
         checkout `.skill-state/` before `.applet-state/`. The runner gives a
         program its run id as `VIRTUES_SKILL_RUN_ID` and
         `VIRTUES_APPLET_RUN_ID`. Nothing on a server moves yet.
      2. The archive's folders. Built on `wave`: the upgrader (both of its
         paths and `--only skills`) and the installer take `skills/` and
         `skills-bin/` first, then `applets/` and `applets-bin/`, then
         `actions/`. Release A's archive keeps the old names, which the
         upgrader on a server before A looks for; with the stop (piece 7),
         every later upgrade is done by an upgrader from A on, so release B
         renames the archive's folders without carrying both.
      3. The upgrade and the installer write the new names. Built on
         `wave`: a root repair, `skill-folders` (`cli/system_repairs.rs`,
         Linux and Mac), moves the state root's `applets` to `skills` and
         leaves the link `applets -> skills`, links
         `share/virtues/skills` to what `share/virtues/applets` reaches, and
         adds `VIRTUES_SKILL_STATE_DIR`, `VIRTUES_SKILLS_DIR` and
         `VIRTUES_SKILLS_BIN_DIR` to the env file and the first to
         `install.json`. The installer moves the folder the same way before
         it makes `skills`, writes the new keys (from the old keys' values
         where those name a folder someone chose), and links
         `share/virtues/skills` on activation. The old keys, the old
         `install.json` entry and the links stay, so a binary from before A
         still finds both folders after a rollback. The state location's key
         is `VIRTUES_SKILL_STATE_DIR`; root reads the old key's value and
         install.json entry through `paths::moved_location` and removes the
         old key from its environment, so nothing in root reads it
         unchecked. The move is skipped under `migrate --check`, which runs
         while the old server is still up, and happens in the upgrade's own
         `migrate`, with the server stopped. A real `applets` beside
         `skills`, which a restore by a binary from before A can leave, is
         moved when `skills` is empty and otherwise stops the repair, which
         names both folders. `virtues storage set-path` writes the old key
         too. Release slots keep `applets/` and `applets-bin/` inside,
         which every upgrader before A writes. The service units name no
         skills path.
      4. The roles. Built on `wave` as the half that reads either name: the
         server and the root repair ask the cluster which names the roles
         have (`database::restricted::learn_role_names`) and use those in
         every login, password and grant, and the bundled `pg_hba.conf`
         that the installer and `virtues postgres move` write names each
         role under both names (an upgrade does not rewrite that file, so a
         bundled cluster installed earlier has the old names only). Every
         cluster keeps
         `virtues_face_reader` and `virtues_applet_writer` in release A.
         The rename itself, as `postgres`, to `virtues_view_reader` and
         `virtues_skill_writer`, with both passwords reset and the
         `pg_hba.conf` lines rewritten on both the distro's and the bundled
         Postgres, moves to release B. A rename in A would leave a rollback
         to a binary from before A unable to log in; in B, a rollback lands
         on A, which reads either name. B renames both roles in one
         transaction, because A reads a cluster with one renamed role as
         having the old names, and B's rename first drops roles that A's
         installer may have made again under the old names
         (`SEPARATION_ROLES`) after a rollback.
   7. **The stop**: an upgrade from before release A installs A first.
      Built on `wave` as release A's half. An upgrader from
      v0.2.0-staging.17 on picks the newest release that carries its server
      tarball under the one name it knows, `virtues-<tag>-<arch>-<os>.tar.gz`,
      so the stop is the tarball's name. From A on, the upgrader, the update
      check and the auto-update (`cli::upgrade::host_asset_names`) and the
      installer (`download::tarball_names`) also take
      `virtues-server-<tag>-<arch>-<os>.tar.gz`, and prefer it. Every release
      up to B keeps the old name; B and every release after it ship only the
      new one.

      What each server does once B is out:
      - From staging.17 on: it never sees B, upgrades to the newest release
        before B, which does everything A does, and reaches B on the next
        upgrade with A's upgrader. This holds while a release with the old
        name is among the newest 30 on GitHub (`list_releases` reads one
        page, Mac releases included); after that it finds no release and
        stays where it is.
      - v0.1.1 and staging.6 to .16: their upgrader picks a release without
        looking at its files, so it picks B, finds no tarball under the old
        name, and changes nothing, on every try. Such a server reaches the A
        line only with `virtues upgrade --version <A-line tag>`.
      - Any server asked for B by `--version` finds no tarball and changes
        nothing.

      So before B ships: publish an A-line release as stable (v0.1.1 is the
      only stable release, and stable servers run it), give servers time to
      take it, and put the `--version` step in B's release notes and the
      manual.

      Release B's half:
      - `tools/build-release.sh` names the tarball and its `.sha256`
        `virtues-server-…` (`tar_name` and the header comment) and
        `release-server.yml` checks for that name (the asset loop and its
        header comment); `THIRD_PARTY_NOTICES.txt` names the tarball too.
        The `find` in `build-release.sh` and `install-test.sh` already match
        either name.
      - A rolling `edge` release that ever carried an old-name tarball has
        it deleted, because uploading the new name leaves the old file.
      - A reinstall goes around the stop: `tools/bootstrap.sh` picks the
        installer by its own name, which does not change, so
        `curl virtues.com/sh | sudo sh` on a server from before A runs B's
        installer over it. B's installer refuses over an install that has
        not been through A (an `applets` state folder that is not the link
        to `skills` is the sign) and names the A-line release to install
        first.

**The rehearsal of release A, 2026-11-30.** A copy of a real server's
database from 2026-11-29 was restored into a Postgres cluster of its own,
with the two restricted roles made NOLOGIN as an installer makes them, and
the server's identity deleted from the copy. The server binary from
committed `wave` (cc766d520), built in a scratch clone, ran against it with
an env file of its own written the way an installer before A writes one,
and a copy of the snapshot's skill state folder. What it showed:

- `virtues migrate` applied every pending migration, release A's renames
  among them. Every row, run, run output, table version, value and page
  count matched before and after under the new names, every `applet`
  value became `skill`, and the only thing gone was the empty
  `applet_daily_readings` schema, which 0128 drops on purpose. Runs with no
  skill were already without one in the snapshot.
- The first boot rewrote every saved skill file that named an old table and
  kept a copy of each in `.before-skill-rename/`. The second rewrote
  nothing. Skill ids moved to names, the removed Daily Readings row went,
  and the newly shipped skills arrived switched on (switched off by hand at
  once, as before).
- With the logins switched on by hand, as `db-logins` does, a view logged in
  as the reader under its old name, read its own `skill_` schema through
  `/api/view/query` and through `/api/face/query`, and was refused
  `credentials`. `/api/skills/:id`, `/api/applets/:id` and `view-token`
  answered.
- After the folder was moved by hand the way `skill-folders` moves it
  (`applets -> skills`), the server read every skill and view with the env
  file's old key alone and with the new keys added.
- With both roles renamed in one transaction, as release B will, the same
  binary found the new names, logged in as `virtues_view_reader` and read a
  `skill_` schema, and both new names held the grants on every `skill_`
  schema. So a rollback from B to A works for the roles.
- No page in the snapshot holds an old `applet` block, so the block's
  rewrite on load (contract version 4) was not exercised; every page that
  mentions the word opened.

Not covered: the root repairs themselves (`skill-folders`, `db-logins`)
running as root, the installer, a Linux server, a rollback to a binary from
before A, the scheduler running skills, and anything that needs a model. The
copy and the scratch cluster were deleted afterwards.

What stays in code, in the server's own loops (`server/mod.rs`,
`spawn_background`):

- **People, place and merchant matching** (`maintenance/entity_resolver.rs`).
  It rebuilds visits at startup so it never races the writer, and the
  threads, the day chain and the people pages read what it writes. A switch
  on Server tasks would let a person turn off their own record.
- **Notes** (`api/notes.rs`). Its loop only records when a note was first
  seen; reading a note writes nothing.
- **The day picture** (`api/day_picture.rs`). It writes into a page's live
  document state, which a skill run does not have.
- **The loops that run the server itself**: telemetry, the model catalog,
  the scheduler, the sweeper, updates, pairing and the review pair code,
  maps, credential lapse, the outbox, the console socket, the document save
  processor, and the setup pass's resume.

## Removing agent tasks

A task assigned to the assistant comes in two forms today, and both go.

- **A request**: a one-time task with `assignee = 'assistant'`, worked
  headlessly by `task_runner.rs`, which ends at `ready` with a result to
  accept (migration 0059). The assistant can hand it back with
  `give_back_task`.
- **A standing task**: the row in `app_tasks` that stands for a skill with
  a schedule (`app_tasks.applet_id`, migration 0098), kept in step by
  `api/repeating_tasks.rs` and opened by `open_standing_task`
  (`api/tasks.rs:1345`).

What goes:

- Server: `task_runner.rs` and its loop in `server/mod.rs`,
  `api/repeating_tasks.rs`, the request queries in `api/tasks.rs` (the
  `assignee = 'assistant'` branches near lines 1175, 1258, 1324 and 1372),
  the tool `give_back_task`, the `assignee` argument of the task tools, and
  the request prompt.
- Rows and columns, in a claimed migration: every assistant task, request
  or standing, is deleted; then `assignee`, the `ready` status, `result`,
  `result_url`, `next_run_at`, `attempts`, `applet_id` and the queued index
  are dropped. `chat_id` stays only if something else reads it.
- App: `lib/tasks/requests.ts` and `lib/tasks/standing.ts` with their
  tests, the assistant branch of `nextMove` and the "With the assistant"
  section and shelf (`lib/inbox/items.ts`, `InboxView.svelte`), the
  Assignee property, and the assignee choice in `NewTaskDialog.svelte` and
  `TaskDetail.svelte`.
- Plans that describe them: requests in [tasks-plan.md](tasks-plan.md),
  slice D in [task-skill-site-plan.md](task-skill-site-plan.md), and the
  "With the assistant" work in [inbox-list-plan.md](inbox-list-plan.md).
  No manual page describes requests.

Something you want done once is a chat. Something you want done on a
schedule is a skill with a trigger, and its output is its pages and its run
history.

## The ids

Ids become the skill's name:

- A shipped skill: its name, `google-gmail-sync`.
- One account's row of a source sync: the name, a dot, the account id,
  `google-gmail-sync.<account id>`. A dot is safe in the webhook path.
- A skill of yours: its name. The `applet_user__` prefix goes, so the reader
  refuses a skill of yours whose name a shipped skill already has. Today
  the prefix is the only thing keeping them apart.

What has to change with it:

1. **A pass at the start of every reconcile** moves each row still under a
   former id, because SQL cannot turn `applet_user__water_log` back into
   `water-log` (an underscore stood for both). It maps each id with the
   catalog, which knows every template's former id. Runs and table versions
   follow through `ON UPDATE CASCADE`. The pass also rewrites the stores
   that keep an id by value: published pages, visits, failed-run notices
   and their dismissals, pins, and a site chosen as the background.
   `app_ai_calls` keeps run ids, not skill ids, and the schema and lake
   folder names are the same for both forms, so neither moves.
2. **Code that reads meaning out of an id**: `applet_slug`
   (`scheduler/skills.rs:268`), `template_for_applet_id`
   (`skill_templates/mod.rs:1329`), the id built from the folder path
   (`skill_templates/skill.rs`), the prefix match in `google_push.rs:24`,
   and the web's address reader.
3. **A `former_id` column** for what SQL cannot reach:
   - A paired phone keeps the ids from pairing until it is paired again,
     and a Mac asks again only when a post is refused. The webhook route
     answers to `former_id` while any device paired before the change is in
     use.
   - A page with a site placed in it stores the old id in its content, in
     the `virtues-applet` block's `ref`. The block resolves `former_id`.
   - Links in pages and chat text, and tabs kept in a browser, hold old
     addresses. The address reader resolves them.
4. **The pairing replies and the device-ids route** send the new ids, so a
   device picks them up when it next pairs or asks.

The schema a skill's tables live in, `applet_<name>`
(`scheduler/skills.rs:257`), is a separate name from the id. It is renamed
with the other stored names below.

## The rename

The code's names change from applet to skill, and the names the model and
people read change with them, so nobody meets two words for one thing.

- Rust modules and types, the folder `applets/` in the repo, the crate
  `virtues-applets`, and the web app's identifiers.
- What the model reads: the setup tool's description ("An applet is a short
  file", `tools.rs:1291`), the SQL catalog's description of the tables, and
  the tool names `applet`, `use_applet` and `update_applet_memory`. Stored
  chats draw a tool call by its name (`apps/web` tool presentation), so the
  old names stay readable there.
- The command `virtues applet`.
- `AUTHORING.md`, `docs/understand/glossary.md:123-126` (a skill there is
  instructions the assistant follows), and a page in `docs/whats-new/` for
  each slice that changes what an author writes.
- The names left from the rename before this one: the runner's "action"
  comments, `connect_from_env("virtues-action-…")`, and the old
  `VIRTUES_ACTIONS_*` variables.
- The lints that test for a folder named `applets` (`arch-lint.sh:207-210`,
  `check-swallowed-queries.sh:95`).
- Saved web state: tab types `applet`, `applets` and `applet-view`, and the
  sidebar door `applets` in the profile, are read in their old form and
  written in the new one.

### The stored names, in two releases

Each of these is saved on servers, in backups, in paired devices or in
pages, so each needs a release that reads both names before one that writes
only the new name. A server can skip a release (nothing makes an upgrade
stop at a given one), so the first release also adds that stop: an upgrade
from before release A to anything after it installs A first.

Release A reads both names and writes the new ones. Release B stops reading
the old ones, except where noted.

| Stored name | Where it is saved | Release A | Release B |
|---|---|---|---|
| Tables `app_applets`, `app_applet_runs`, `app_applet_run_outputs`, `app_applet_run_requests`, `app_applet_schema_migrations` | the database | a claimed migration renames them to `app_skills`, `app_skill_runs` and so on | nothing left |
| Text that names those tables or an `applet_` schema | gates and prompts in skills saved in the state root, table files (checksummed, `tools/skill_schema.rs`), one shipped prompt and one shipped program (`applet_daily_readings`) | the reader rewrites the names in saved skill files once, keeps a copy of each file it changed, and records new checksums; shipped files are changed in the repo | nothing left |
| Schemas `applet_<name>` | the database | `ALTER SCHEMA … RENAME TO skill_<name>` in the same migration | nothing left |
| Values `applet` in `app_ai_calls.feature`, `app_publications.producer_kind`, `app_visits.kind`, attention keys, the lake's kind and its `applets/<name>/` prefix, the crash reporter's `applet:` tag | the database, the lake | a migration rewrites the values; the lake folder is moved | nothing left |
| Roles `virtues_applet_writer`, `virtues_face_reader` | the Postgres cluster, `pg_hba.conf`, and each login's password, which is an HMAC over the role name (`database/restricted.rs:61-66`) | the server and the root repair work with either name (`learn_role_names`), and the bundled `pg_hba.conf` names both; the roles keep their old names | the upgrade, as `postgres`, renames each role (`ALTER ROLE … RENAME TO virtues_skill_writer`, `virtues_view_reader`), resets both passwords from the new names, rewrites the distro `pg_hba.conf` lines and reloads; the installer's `SEPARATION_ROLES`, `make db` and CI change with it |
| The server tarball's name, `virtues-<tag>-<arch>-<os>.tar.gz` | release assets, which an upgrader from before A picks by this name | the upgrader and the installer also take `virtues-server-<tag>-<arch>-<os>.tar.gz`; releases keep the old name | releases carry only `virtues-server-…`, which is the stop |
| Folders in the release archive, `applets` and `applets-bin` | release archives; the previous release's upgrader looks for them (`cli/upgrade.rs:173-176`) | the archive carries `skills` and `skills-bin`, and also the old names; the upgrader reads either | the archive carries only the new names |
| Installed paths `/usr/local/share/virtues/applets`, `applets-bin`, the state root `/var/lib/virtues/applets`, `.applet-state/` | each server's disk | the upgrade moves the state root to `skills` and links `share/virtues/skills`, leaving links under the old names; the server reads either | old paths and links no longer read; release slots name their folders `skills` and `skills-bin` |
| Variables `VIRTUES_APPLETS_DIR`, `VIRTUES_APPLETS_BIN_DIR`, `VIRTUES_APPLET_STATE_DIR`, `VIRTUES_APPLET_RUN_ID`, and the old `VIRTUES_ACTIONS_*` | each server's env file | the upgrade adds the new keys to the env file and keeps the old ones, and the server reads either | old names no longer read, and removed from the env file |
| Routes under `/api/applets` and `/api/face`, `/face/` | the CLI, outside agents, saved links | new routes under `/api/skills`; the old ones answer as well. `GET /api/skills` lists the `/` menu today, so the menu moves to its own path first | old routes removed |
| Ids `applet_…` | devices, pages | see [The ids](#the-ids) | `former_id` stays while a device paired before A is in use |
| The page block `virtues-applet` | page content, which SQL cannot rewrite | the document contract gains `virtues-site`; the reader reads the old tag and writes the new one when the page is next saved | old tag still read |
| The pairing key `applet_ids` and the Mac's `appletIds` | pairing replies, the Mac's config | replies carry `skill_ids` and `applet_ids`; the native apps read either | `applet_ids` dropped once no app older than A is in use |
| Backup members `applets/…` | backup archives already taken | restore reads either | restore keeps reading the old names, because old backups exist |

The last three rows keep reading an old name after B. Each gets a comment
saying which saved data needs it, which is the only reason a removed name
may stay in code.

## Traps

- **A saved skill may name its own former id in its text**, such as a
  cooldown in its `gate` that reads `app_applet_runs` for
  `'applet_user__workout_nudge'`, as `AGENTS.md` once showed. After the
  move that check matches nothing. Slice 7's rewrite of saved skill files
  rewrites these too, keeping a copy of each file.
- **Two folders with one name.** An id is the folder's name, so
  `user/charts` and the shipped `charts` collide. The shipped one is kept
  and the other is left out, logged.
- **`kind` cannot be a stored column** while a view is a file.
- **Shipped code is trusted.** The check in `post_json` is the only thing
  that stops a shipped program calling a model it did not list. A call that
  goes around `BearerClient` is not seen.
- **A limit that is too low stops the record.** Transcription, photo
  reading and the day chain fail a run that hits its limit.
- **Two folders per shipped program** until a later change gives each skill
  one folder.
- **The roles are cluster objects.** Only `postgres` can rename them, the
  server's own login cannot, and every platform the release script targets
  (Ubuntu, Arch, macOS) has to be tried. A role renamed without its password
  reset locks both logins out.
- **Rewriting saved skill files writes to files a person made.** It keeps a
  copy of each file it changes, and it is tried on a copy of a real server's
  snapshot before release A.

## Not in this plan

- A table per word, and any move of the server's work into `app_tasks`.
- Which skills do the thread, linking and conversation work. The shape here
  is what they are built on.
