# Skill shape

A skill is one folder with one `SKILL.md`, in the
[Agent Skills](https://agentskills.io/specification) format. The file says
what the skill runs and when. The server keeps whether it is on and what
happened. Everything the server runs on its own behalf or yours is a skill: a
prompt you start from chat, a scheduled report, a tracker with a view, a
source sync, and the server's own work such as the day summary.

This page is the contract for the format: what a skill is, its keys, what the
server keeps beside the file, what a skill may do and what the assistant
writes. How core loads, reconciles and runs skills is in
[architecture.md](architecture.md). How to write one is in
[`skills/AUTHORING.md`](../../skills/AUTHORING.md) (shipped code) and
[`skills/AGENTS.md`](../../skills/AGENTS.md) (written from chat). How the
code's word changed from "applet" is in
[record/skill-rename.md](../record/skill-rename.md), and the reasoning behind
the earlier slices is in [archive/applet-shape.md](../archive/applet-shape.md).

## Decisions that stand

- **A skill is a process, in the sense of a systemd unit.** One file says
  what it is. The server holds its on/off state, its memory, a sync's cursor
  and the run history, the way systemd keeps enablement and the journal apart
  from the unit file.
- **The file is the only source of truth for what a skill is.** The server
  reads it and rebuilds the skill's row from it, and nothing else writes
  those fields. Every edit, from chat, Settings or an editor, rewrites the
  file and reloads it.
- **A change to a shipped skill is an override file**, like a systemd
  drop-in. It holds only the keys you changed and is read on top of the
  shipped file, so a shipped fix still reaches every key you did not change.
  A fork, a whole copy, is for changing the rest.
- **One row per folder, and no table per word** (2026-11-22). A source sync
  makes one row per connected account.
- **A skill's id is its name.** One account's row is `<name>.<account id>`.
- **A skill can do what chat can do**, with no permission system per skill.
  What a skill did is shown on its run, and nothing is gated per host.
- **The assistant writes prompt skills**: a prompt, when it runs, a gate,
  and optionally a table and a view. It does not write scripts. Code skills
  are the shipped ones and any a person writes by hand.
- **A skill the assistant makes starts on**, under a default limit of $1 a
  day.
- **There are no agent tasks.** A prompt that starts itself is a skill with a
  trigger.
- **A skill that starts itself may change anything its tools allow.**
- **Embedding calls do not count as model calls.**
- **No imported code for now.** When imports return, they come with one
  consent at import, not a permission system.
- Deep research and the root shell are the shipped `deep-research` and
  `admin` skills.

## What a skill is

```
skills/<name>/
├── SKILL.md      name, description, allowed-tools, metadata; the body is the prompt
├── scripts/      optional code
├── references/   optional files the model may read
├── assets/       optional files the skill uses
├── view.html     optional view; a skill with a view is what people call a site
└── tables/       optional tables the skill owns, 0001_*.sql, append-only
```

A skill takes one of three paths.

| Path | What runs | Example |
|---|---|---|
| Code | The program `metadata.run` names runs on its trigger. No prompt. | the Gmail sync, document extraction, backups |
| Model | The body of `SKILL.md` is the prompt, run as an agent loop with the tools in `allowed-tools`. | weekly-review, morning-examen |
| Code, then model | The program runs first, and what it returns is given to the prompt. | the wiki editor |

Any path may have a gate: read-only SQL that runs first, on the reader login
(`skill_runner/run_sql.rs`). When it returns no rows, the run is recorded as
skipped before anything else starts, and it costs nothing. The model, or the
program, gets the rows the gate returned. The gate applies only to runs that
start themselves; a skill started from chat skips it.

"Code" means no prompt. A program can still call a model inside its own code:
transcription, bookmark reading, photo reading and the nightly day chain do.
`models:` is how a skill says so.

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

A model skill with a data trigger and a gate:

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

## The keys

### Spec keys

| Key | Required | Values | Use |
|---|---|---|---|
| `name` | yes | 1–64 lowercase letters, digits and single hyphens; equals the folder | the id, the folder, and the displayed name |
| `description` | yes | 1–1024 characters, saying what it does and when to use it | lists, and how the assistant decides to load it |
| `allowed-tools` | | space-separated tool ids | narrows the tools from chat's ordinary set |
| `license`, `compatibility` | | as the spec says | shown; the server does not read them |

When `allowed-tools` is absent the skill gets chat's ordinary tools. No skill
may list `browse` or `send_imessage`. Some tools only a shipped skill may list
(`SHIPPED_ONLY` in `skill_templates/skill.rs`): `sudo`, which only `admin`
has, `dispatch_subagents` for `deep-research`, and the thread pass's writes
among them.

### Virtues keys, under `metadata`

Every value is a string, as the spec requires. Most skills set one to three.

| Key | What it says | Values | Default |
|---|---|---|---|
| `invoke` | who may start it by hand | `chat`, `assistant`, both, or `none` | `chat, assistant` with a prompt, none without |
| `trigger` | what starts it on its own | comma-separated triggers, below | none |
| `gate` | whether a run that started itself goes ahead | one read-only SQL statement | none |
| `each` | `thread`: one prompt run per thread the gate returns | `thread` | none |
| `run` | the program | a shipped binary or a script under `scripts/` | none |
| `source` | one copy per connected account, and the run gets that account's sign-in | a source id from the catalog, such as `plaid` | none |
| `limit` | the most it may spend and take | `$N per run`, `$N per day`, `N runs per day`, `N runs per hour`, `N steps`, and a duration, comma-separated | $1 per day for a skill the assistant makes |
| `model` | the prompt's model slot | `standard`, `deep`, `lite` | `standard` |
| `models` | the slots a program calls inside its own code | comma-separated slots | none |
| `enabled` | whether it starts on when first read | `true`, `false` | `true` |
| `icon`, `color` | | an icon id; a palette name | derived |
| `writes`, `secrets` | for code: the data tables it writes, and the named keys it needs | comma-separated names | none |
| `forked-from` | the shipped skill a fork was copied from | a name | none |
| `id` | an older id to keep, which only a converted folder carries | an id differing from the folder's former id (`applet_` and the folder path) only in hyphens and underscores | the folder's former id |

The reader leaves out a metadata key or tool name it does not know and says
which in the load log and in setup's reply (`left_out`), so a skill written
for another host with `author` or `version` still loads. A name one or two
letters off a known one is refused as a typo.

A skill saved before `gate` existed says `run: sql …`. The reader still
accepts that as a gate, under a dated `TODO` in `skill_templates/skill.rs`.

### `trigger`

Plain words separated by commas, in the server's timezone.

| Family | Value |
|---|---|
| Time | `every day at 07:00`, `every weekday at 08:30`, `every monday and thursday at 09:00`, `every month on day 1 at 09:00`, `every hour`, `every 15 minutes`, `cron 0 0 7 * * *` |
| | any of those followed by ` until 2026-12-01` |
| | `on 2026-11-02 at 09:00`, which runs once and archives itself |
| Data | `new <table>`, `30 minutes before <table>`, `15 minutes after <table> ends`, one per skill |
| Outside | `webhook`, which needs `source` |
| Another skill | `after <skill>`: it starts when a run of that skill ends in success with at least one record. A skill may not name itself |

Run now is always available and is not listed. A data trigger hands the
rows to the gate and the prompt as `new_rows`, the first 200 and the count. A
skill may not watch a table in its own `writes`, and a data trigger gets
`6 runs per hour` when its file sets no hourly limit.

### `run`

| Form | Example | Runs as |
|---|---|---|
| A shipped binary | `run: plaid_transactions_sync` | the server's user |
| A script | `run: scripts/fetch_tides.py` | the sandbox |

Code receives the trigger's input, and the gate's rows when there is a gate,
as JSON on stdin, and prints `{"result": …, "config": …}`. The server keeps
`config` as the skill's state for its next run. When a prompt follows, it is
given the result.

## Rule 1: `gate` is its own key

`gate:` holds the SQL and `run:` holds only a program. A program after a
gate gets the gate's rows in its input as `gate`. A gate with nothing after
it is valid and records the row count. A skill saved with `run: sql …` is
read as a gate, and a save through setup moves it to `gate:`.

## Rule 2: a program that calls a model says which

`model:` is the prompt's slot, and a missing key reads as `standard`, so it
cannot also mean "this skill uses a model". A program lists the slots it
calls in `models:` instead: `omni` for transcription and photo reading,
`lite, omni` for bookmark reading, `standard, lite` for the day chain.

- `BearerClient::post_json` (`virtues_api/client.rs`), which every shipped
  model call goes through, refuses a model call from a run whose skill has no
  prompt and no `models:` (`skill_model_undeclared`), and sums the run's
  spend against its per-run limit (`skill_run_limit`). The check is per
  route, since the same client carries calls that are not model calls.
- The slot a call uses is logged, not enforced, because one model can fill
  several slots.
- The run log shows a refused call as a plain sentence.
- An override file may set `model` and may not set `models`, so an override
  cannot turn model use on for a shipped program.
- Code that did not ship runs in the sandbox with no route to the server's
  API, so it cannot spend the server's model money. An author who declares
  `secrets:` can pay a provider with their own key through the egress proxy.
- Embeddings go to the on-box embedding server or an endpoint set in
  Settings (`search/embedder.rs`), not through `post_json`, and are not model
  calls under this rule.

Nothing on screen says which path a skill takes. Where data goes is in the
manual and in [privacy-boundary.md](privacy-boundary.md).

## Rule 3: a skill that starts itself may change what its tools allow

A skill starts one of two ways: from chat or the `/` menu, or by itself on a
schedule, a data trigger or a webhook. Either way it may change anything its
tools allow, including tasks, threads, people, places and links you made.
What bounds it:

- `allowed-tools`, which says which records it can write;
- its `limit:`, which caps what it spends and how long it runs;
- its run history, which records each run and the records the run made or
  changed;
- `api::deletions`, which every deletion goes through, leaving a tombstone.

A skill may still ask before it changes something. The thread pass
(`skills/thread-pass/`) suggests tasks, filings and archiving in the Inbox
([thread-agent-plan.md](../plan/thread-agent-plan.md)).

## The file and the server

| In the file | On the server |
|---|---|
| name, description, prompt | whether it is on |
| when it runs, its gate, what it runs, its limit and model | its memory |
| its tools, its tables, its view | a sync's state (cursor) |
| which account kind it runs as | its run history: inputs, results, what it reached and made, cost |
| | the copies per account, and the sign-ins they use |

The rules:

1. The server reads files at start and whenever one changes, and rebuilds
   each skill's row from its file. That is the only writer of those fields.
2. Every edit rewrites the file, then reloads it. Settings, the assistant
   and a person in an editor go through the same path. A PATCH writes only
   `enabled` and `memory` to the row.
3. A change to a shipped skill writes `<state root>/overrides/<name>.md`,
   which may change `description`, `trigger`, `limit`, `model`, `invoke` and
   the prompt. An empty value removes a key. Anything else is refused, which
   keeps an override from changing what a shipped skill runs or may use.
   Removing the override returns the shipped skill.
4. The server's record of a skill (on/off, memory, state, runs) never goes
   into the file.

## What a skill may do

- **Tools:** chat's ordinary tools, or the narrower list in `allowed-tools`.
- **Data:** your records, as chat reads them, and its own tables in its
  `skill_<name>` schema, which it writes through the `virtues_skill_writer`
  login. A view reads through `virtues_view_reader`.
- **The network:** prompts use chat's web tools. Code reaches the internet
  through the server's proxy, which allows any public host, refuses the
  server and its network, and records every request on the run.
- **The lake:** code reads it read-only and writes its own folder,
  `skills/<name>/` in the lake, which has a size limit and is indexed after
  each run.
- **Lines that stay:** only `admin` has `sudo`, the root shell; deleting data
  asks, as it does in chat; no skill sends messages or drives your Mac's
  browser; `dispatch_subagents` is deep research's alone, because of what it
  costs.

Code that did not ship runs in the sandbox (`skill_runner/sandboxed.rs`),
described in [architecture.md](architecture.md).

## What the assistant writes

The `skill` tool's `setup` action takes the file's keys with the same names.
Its description in `crates/virtues-registry/src/tools.rs` is the whole
authoring instruction, so a modest model writes a skill in one call.

| Parameter | Becomes |
|---|---|
| `name` | `name` and the folder (`Weekly review` → `weekly-review`) |
| `description` | `description` |
| `prompt` | the body |
| `trigger`, `gate`, `invoke`, `limit`, `model` | the same keys under `metadata` |
| `tools` | `allowed-tools` |
| `tables` | the next `tables/NNNN_schema.sql`: the whole schema it wants; the server adds what is missing and never drops a column |
| `view` | `view.html` |

Calling setup with an existing name changes only the keys sent. Setup with a
shipped skill's name writes that skill's override, and `run`, `tools`,
`tables` and `view` of a shipped skill are refused with "give it a new name".
A finding names the key and says how to fix it. A new skill's defaults are
written into its file: `invoke: assistant`, `model: lite` for an unattended
prompt, and `$1 per day` added to a limit with no daily cap.

## Output and where results go

- **Kept:** every run, on the skill's page, with what it made or changed and
  what it reached.
- **Told:** the Inbox shows one item per skill that is on and whose latest
  finished run failed, until a run succeeds, and one per skill with an
  unattended run since you last opened it that wrote a page or said
  something. A shipped skill's own report and a sync's never light it.
- **Answers where it was started.** From `/` or loaded by the assistant, it
  replies in that chat. Started by a schedule, rows or a webhook, it writes
  into no chat.
- **Runs start clean.** A scheduled run reads its memory and its tables and
  never replays a chat.
- A prompt that ends with nothing said and nothing made is recorded as
  skipped and adds no Inbox item.

Nothing here counts streaks, shows overdue alarms or nags, because someone in
recovery sees every page.

## What a row is

`kind_of` in `scheduler/skills.rs` is the one rule that says what a row is,
read in order:

1. It has a view: a **site**.
2. It runs a program: a **server task**.
3. Otherwise it is a **skill**, a prompt, whether someone starts it from chat
   or it starts on its own.

Nothing stores the kind. Whether a row has a view is a file on disk, so the
kind is worked out when it is asked for.

Who made a row is worked out the same way: `origin_of` gives `system`,
`user`, `ai` or `source`. The server's own work has `invoke: none` and is
listed only on Server tasks, never in Tasks or the Inbox.

- **The Skills page** opens filtered to yours (`user` or `ai`), with a way to
  see all of them, the shipped ones included.
- **The `/` menu** lists yours, and typing a name finds a shipped one too.

## How it fits the Agent Skills spec

- **The same as the spec:** `name` and `description` (required), `license`,
  `compatibility`, `allowed-tools`, a `metadata` map of strings, and the
  folders `scripts/`, `references/` and `assets/`. The runner offers
  `references/` to the model.
- **Ours, under `metadata`:** the keys above. The spec allows extra keys
  there.
- **Ours, beside `SKILL.md`:** `view.html` and `tables/`. The spec allows
  extra files.
- **Where ours differs from the spec:** in the spec a model always reads the
  skill. Ours can run a program on a trigger with no model.
- **Not self-contained yet:** a shipped program is named by its binary, and
  its source sits in a second folder (`skills/bookmark-enrichment/` holds
  `SKILL.md`, `skills/bookmark_enrichment/` holds the code).

## What each persona gets

- **Narrative seeker:** "every Sunday, write me how my week went", said in
  chat and written correctly by a cheap model the first time; the result is
  a page on the skill's page.
- **Quantified self:** the same for a chart each morning, and trackers with
  their own table and a view, which is a site.
- **Tech prosumer:** a readable file in the open format.
- **Recovery:** skills stay quiet by default. Nothing counts or nags, and a
  run with nothing to say adds nothing.
- **Data sovereign:** every run shows what it reached and made, and a
  program that calls a model has to say so in its file.

## Traps

- **Two folders with one name.** An id is the folder's name, so `user/charts`
  and the shipped `charts` collide. The shipped one is kept and the other is
  left out, logged.
- **`kind` cannot be a stored column** while a view is a file.
- **Shipped code is trusted.** The check in `post_json` is the only thing that
  stops a shipped program calling a model it did not list. A call that goes
  around `BearerClient` is not seen.
- **A limit that is too low stops the record.** Transcription, photo reading
  and the day chain fail a run that hits its limit, and a refused
  transcription is a voice memo nobody can read.

## Not decided

- Imports from a git URL or an archive, with one consent at import, and
  export of a folder as a zip.
- A site that is a whole app with its own back end on a port. It needs a
  process with no time limit, a port the server assigns, memory and CPU caps,
  and its own origin. Build it when someone asks for a site that cannot work
  any other way.
- Chat's own leak paths, which skills share: `browser_open` and
  `send_imessage` need their own pass.
