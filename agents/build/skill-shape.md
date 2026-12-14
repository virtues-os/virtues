# Skill shape

A skill is one folder with one `SKILL.md`, in the
[Agent Skills](https://agentskills.io/specification) format. The file says
what the skill runs and when. The server keeps whether it is on and what
happened. Everything the server runs on its own behalf or yours is a skill: a
prompt you start from chat, a scheduled report, a tracker with a view, a
source sync, and the server's own work such as the day summary.

This page is the contract for the format. How core loads, reconciles and runs
skills is in [architecture.md](architecture.md). How to write one is in
[`skills/AUTHORING.md`](../../skills/AUTHORING.md) (shipped code) and
[`skills/AGENTS.md`](../../skills/AGENTS.md) (written from chat). The rename
from "applet" is in [record/skill-rename.md](../record/skill-rename.md), and
the reasoning behind the earlier slices is in
[archive/applet-shape.md](../archive/applet-shape.md).

## Decisions that stand

- **A skill is a process, in the sense of a systemd unit.** One file says
  what it is. The server keeps its on/off state, memory, sync cursor and run
  history apart from the file.
- **The file is the only source of truth for what a skill is.** The server
  rebuilds the skill's row from it, and nothing else writes those fields.
- **A change to a shipped skill is an override file**, like a systemd
  drop-in, so a shipped fix still reaches every key you did not change. A
  fork, a whole copy, is for changing the rest.
- **One row per folder, and no table per word** (2026-11-22). A source sync
  makes one row per connected account.
- **A skill's id is its name.** One account's row is `<name>.<account id>`.
- **A skill can do what chat can do**, with no permission system per skill
  and nothing gated per host. What a skill did is shown on its run.
- **The assistant writes prompt skills**: a prompt, when it runs, a gate, and
  optionally a table and a view. It does not write scripts. Code skills are
  the shipped ones and any a person writes by hand.
- **A skill the assistant makes starts on**, under a default limit of $1 a
  day.
- **There are no agent tasks.** A prompt that starts itself is a skill with a
  trigger.
- **Embedding calls do not count as model calls.**
- **No imported code for now.** When imports return, they come with one
  consent at import.
- Deep research is the shipped `deep-research` skill.

## What a skill is

```
skills/<name>/
├── SKILL.md      name, description, allowed-tools, metadata; the body is the prompt
├── scripts/      optional code
├── references/   optional files the model may read
├── assets/       optional files the skill uses
├── view.html     optional view: the skill's own screen
└── tables/       optional tables the skill owns, 0001_*.sql, append-only
```

| Path | What runs | Example |
|---|---|---|
| Code | The program `metadata.run` names runs on its trigger. No prompt. | the Gmail sync, document extraction, backups |
| Model | The body of `SKILL.md` is the prompt, run as an agent loop with the tools in `allowed-tools`. | weekly-review |
| Code, then model | The program runs first, and what it returns is given to the prompt. | the wiki editor |

Any path may have a gate: read-only SQL that runs first, on the reader login
(`skill_runner/run_sql.rs`). When it returns no rows, the run is recorded as
skipped and costs nothing. Otherwise the model or the program gets the rows.
The gate applies only to runs that start themselves; a skill started from
chat skips it.

"Code" means no prompt. A program can still call a model inside its own code,
as transcription, bookmark reading, photo reading and the day chain do, and
`models:` is how it says so.

### Example

Invented. A model skill with a data trigger and a gate:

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
may list `send_imessage`. A skill that lists `browse` must name its
`websites`, and its runs browse on the server's own browser only. Some tools only a shipped skill may list
(`SHIPPED_ONLY` in `skill_templates/skill.rs`): `dispatch_subagents` for
`deep-research`, the thread pass's writes, and the tools the spoken-request
skills use.

### Virtues keys, under `metadata`

Every value is a string, as the spec requires.

| Key | What it says | Values | Default |
|---|---|---|---|
| `invoke` | who may start it by hand | `chat`, `assistant`, both, or `none` | `chat, assistant` with a prompt, none without |
| `trigger` | what starts it on its own | comma-separated triggers, below | none |
| `gate` | whether a run that started itself goes ahead | one read-only SQL statement | none |
| `each` | `thread`: one prompt run per project the gate returns | `thread` | none |
| `run` | the program | a shipped binary or a script under `scripts/` | none |
| `source` | one copy per connected account, and the run gets that account's sign-in | a source id from the catalog, such as `plaid` | none |
| `limit` | the most it may spend and take | `$N per run`, `$N per day`, `N runs per day`, `N runs per hour`, `N steps`, and a duration, comma-separated | $1 per day for a skill the assistant makes |
| `model` | the prompt's model slot | `standard`, `deep`, `lite` | `standard` |
| `models` | the slots a program calls inside its own code | comma-separated slots | none |
| `enabled` | whether it starts on when first read | `true`, `false` | `true` |
| `icon`, `color` | | an icon id; a palette name | derived |
| `writes`, `secrets` | for code: the data tables it writes, and the named keys it needs | comma-separated names | none |
| `settings` | the values a person can set, each with a type and an optional default | `items (number 1-10, 3), city (text)`, below | none |
| `websites` | the websites the server's browser may reach for its runs: `browse` tasks, and a shipped program's requests through the browser | names separated by spaces or commas, each covering its subdomains, or `*` for any public website; no IP addresses or bare suffixes such as `com` | none; required with `browse` |
| `forked-from` | the shipped skill a fork was copied from | a name | none |
| `id` | an older id to keep, which only a converted folder carries | an id differing from the folder's former id only in hyphens and underscores | the folder's former id |

The reader leaves out a metadata key or tool name it does not know and says
which in the load log and in setup's reply (`left_out`), so a skill written
for another host still loads. A name one or two letters off a known one is
refused as a typo.

### `trigger`

Plain words separated by commas, in the server's timezone.

| Family | Value |
|---|---|
| Time | `every day at 07:00`, `every weekday at 08:30`, `every monday and thursday at 09:00`, `every month on day 1 at 09:00`, `every hour`, `every 15 minutes`, `cron 0 0 7 * * *` |
| | any of those followed by ` until 2026-12-01` |
| | `on 2026-11-02 at 09:00`, which runs once and archives itself |
| | `every day between 07:00 and 10:00`, and more windows as ` and between 20:00 and 23:00`: each run starts at a random moment inside its window. The windows in one trigger are the same length and start on the same minute of the hour, and a window may end at `24:00`. A restart during the wait starts the run at the same moment, or drops it when the server comes back more than an hour after that moment |
| Data | `new <table>`, `30 minutes before <table>`, `15 minutes after <table> ends`, one per skill |
| Outside | `webhook`, which needs `source` |
| Another skill | `after <skill>`: it starts when a run of that skill ends in success with at least one record. A skill may not name itself |

Run now is always available. A data trigger hands the rows to the gate and
the prompt as `new_rows`, the first 200 and the count. A skill may not watch a
table in its own `writes`, and a data trigger gets `6 runs per hour` when its
file sets no hourly limit.

### `run`

`run:` names a shipped binary (`run: plaid_transactions_sync`), which runs as
the server's user, or a script (`run: scripts/fetch_tides.py`), which runs in
the sandbox.

Code receives the trigger's input, and the gate's rows when there is a gate,
as JSON on stdin, and prints `{"result": …, "config": …}`. The server keeps
`config` as the skill's state for its next run. When a prompt follows, it is
given the result.

### `settings`

A value a person would change without rewriting the skill, such as how many
items, which city or which units. Entries are separated by commas, each a
name and its type in parentheses, with a default after a comma inside them:

```yaml
settings: items (number 1-10, 3), city (text), units (metric | imperial, metric)
```

| Part | Rule |
|---|---|
| name | lowercase letters, digits and underscores, starting with a letter; the page labels `max_words` as "Max words" |
| `number` | any number; `number 1-10` adds a range, smaller end first. A whole number reaches code as an integer |
| `text` | one line |
| `a \| b \| c` | one of the listed words, each without spaces |
| default | after the comma, checked against the type. A text default with a comma is quoted: `place (text, "Elmridge, VT")` |

A setting with no default is required. A run of a skill whose required
setting has no value is recorded as skipped, with a sentence that names
it, and adds no Inbox item. A data trigger asks first
(`skill_runner::unready`) and leaves the rows for when the value is set.

A run gets the values, the person's own over the defaults
(`settings::resolve`):

- **Code** reads `input.settings`, an object of every setting that has a
  value. It is apart from `input.config`, which is the skill's state.
- **A prompt** has each `{{name}}` replaced before the model reads it. This
  holds for a scheduled run, a `/name` turn and a prompt `use_skill`
  loads. A `{{name}}` with no setting stays as written; setup refuses one,
  and the reader notes one on the skill's page.
- **A gate** reads a one-row table named `settings`, put in front of its
  SQL beside `new_rows`: `select 1 from settings where settings.items > 2`.
  Every value is bound as a query parameter, so text settings are safe
  there.

The values are kept in the skill's row as `config.settings`, which
reconcile leaves alone, so a shipped change to the file keeps them. A value
whose setting was renamed, removed or given another type is not used: the
run takes the default and logs why, and the skill's page lists it under the
fields. A built-in skill's override cannot change its `settings`.

## Rule 1: `gate` is its own key

`gate:` holds the SQL and `run:` holds only a program. A program after a gate
gets the gate's rows in its input as `gate`. A gate with nothing after it is
valid and records the row count. The reader refuses SQL in `run`. A skill
file saved before `gate` existed, with `run: sql …` or a `.sql` file in
`run`, has it moved to `gate:` when the server starts
(`skill_templates/skill_rename.rs`).

## Rule 2: a program that calls a model says which

`model:` is the prompt's slot and defaults to `standard`, so it cannot also
mean "this skill uses a model". A program lists the slots it calls in
`models:`: `omni` for transcription and photo reading, `lite, omni` for
bookmark reading, `standard, lite` for the day chain.

- `BearerClient::post_json` (`virtues_api/client.rs`), which every shipped
  model call goes through, refuses a model call from a run whose skill has no
  prompt and no `models:` (`skill_model_undeclared`), and sums the run's
  spend against its per-run limit (`skill_run_limit`).
- The slot a call uses is logged and not enforced, because one model can fill
  several slots.
- An override file may set `model` and may not set `models`, so an override
  cannot turn model use on for a shipped program.
- Code that did not ship runs in the sandbox with no route to the server's
  API, so it cannot spend the server's model money. An author who declares
  `secrets:` can pay a provider with their own key through the egress proxy.
- Embeddings go through `search/embedder.rs` and not `post_json`, and are not
  model calls under this rule.

Nothing on screen says which path a skill takes. Where data goes is in the
manual and in [privacy-boundary.md](privacy-boundary.md).

## Rule 3: a skill that starts itself may change what its tools allow

A skill started from chat, or by a schedule, a data trigger or a webhook, may
change anything its tools allow, including tasks, projects, people, places
and links you made. What bounds it:

- `allowed-tools`, which says which records it can write;
- its `limit:`, which caps what it spends and how long it runs;
- its run history, which records each run and what the run made or changed;
- `api::deletions`, which every deletion goes through, leaving a tombstone.

A skill may still ask first. `suggest_task` offers a task as a suggestion in
the Inbox, and nothing changes until you accept it
(`virtues-core/src/tools/heard.rs`).

## The file and the server

1. The server reads files at start and whenever one changes, and rebuilds
   each skill's row from its file. That is the only writer of those fields.
2. Every edit, from Settings, the assistant or an editor, rewrites the file
   and reloads it. A PATCH writes only `enabled`, `memory` and the values
   of the skill's `settings` to the row. It checks every value against the
   file's declaration before it writes any.
3. A change to a shipped skill writes `<state root>/overrides/<name>.md`,
   which may change `description`, `trigger`, `limit`, `model`, `invoke` and
   the prompt. An empty value removes a key. Anything else is refused, so an
   override cannot change what a shipped skill runs or may use. Removing the
   override returns the shipped skill.
4. The server's record of a skill (on/off, memory, state, runs) never goes
   into the file.

## What a skill may do

- **Tools:** chat's ordinary tools, or the narrower list in `allowed-tools`.
- **Data:** your records, as chat reads them, and its own tables in its
  `skill_<name>` schema, which it writes through the `virtues_skill_writer`
  login. A view reads through `virtues_view_reader`.
- **The lake:** code reads it read-only and writes its own folder,
  `skills/<name>/` in the lake, which has a size limit and is indexed after
  each run.
- **Lines that stay:** deleting data asks, as it does in chat; no skill sends messages or drives your Mac's browser,
  and a skill browses on the server only the `websites` its file names;
  `dispatch_subagents` is deep research's alone, because of what it costs.

Code that did not ship runs in the sandbox (`skill_runner/sandboxed.rs`),
described in [architecture.md](architecture.md).

### Network

Prompts use chat's web tools. Code reaches the internet through the server's
proxy (`virtues-core/src/egress/`), which allows any public host, refuses the
server and its network, and records every request on the run. The server's
browser goes through its own copy of that proxy, which a skill's run holds to
the skill's `websites` (`chromium::Scope`, `chromium::run_socket`); what the
browser sent is recorded on the run too.

## What the assistant writes

The `skill` tool's `setup` action takes the file's keys with the same names.
Its description in `crates/virtues-registry/src/tools.rs` is the whole
authoring instruction, so a modest model writes a skill in one call.

`name` becomes the folder (`Weekly review` → `weekly-review`), `prompt` the
body, `tools` becomes `allowed-tools`, and `trigger`, `gate`, `invoke`,
`limit`, `model` and `settings` the same keys under `metadata`. `tables` is the whole
schema it wants, written as the next `tables/NNNN_schema.sql`; the server adds
what is missing and never drops a column. `view` becomes `view.html`.

Setup with an existing name changes only the keys sent. Setup with a shipped
skill's name writes that skill's override, and `run`, `tools`, `settings`,
`tables` and `view` of a shipped skill are refused with a finding that says
to give the skill a new name. Setup declares settings and does not set their
values: `edit` with `patch.settings` does that, by name, with null returning
one to its default, and `get` lists each setting with its value. `/api/mcp`
does not offer `edit`, so an outside agent can declare settings and cannot
set them. A new skill's defaults are written into its file:
`invoke: assistant`, `model: lite` for an unattended prompt, and `$1 per day`
added to a limit with no daily cap.

## Output and where results go

- **Kept:** every run, on the skill's page, with what it made or changed and
  what it reached.
- **Told:** the Inbox shows one item per skill that is on and whose latest
  finished run failed, until a run succeeds, and one per skill with an
  unattended run since you last opened it that wrote a page or said
  something. A shipped skill's own report and a sync's never add one.
- **A skill answers where it was started.** From `/` or loaded by the
  assistant, it replies in that chat. Started by a schedule, rows or a
  webhook, it writes into no chat.
- **Runs start clean.** A scheduled run reads its memory and its tables and
  never replays a chat.
- A prompt that ends with nothing said and nothing made is recorded as
  skipped and adds no Inbox item.

Nothing here counts streaks, shows overdue alarms or nags, because someone in
recovery sees every page.

## What a row is

`kind_of` in `scheduler/skills.rs` is the one rule, read in order: a row with
a view is `site`; a row that runs a program is `server_task`; otherwise it
is `skill`. Nothing stores the kind, because whether a row has a view is a
file on disk. `site` is only the API's value now. People see "skill" for a
row with a view, and the web app reads `kind` only to ask whether a row is a
server task (`isServerTask` in `apps/web/src/lib/skills/kind.ts`).

`origin_of` gives who made a row: `system`, `user`, `ai` or `source`. The
server's own work has `invoke: none` and is listed only on Server tasks, never
in Tasks or the Inbox. The Skills page opens filtered to yours (`user` or
`ai`) with a way to see all. The `/` menu lists yours, and typing a name
finds a shipped one too.

## How it fits the Agent Skills spec

- **The same as the spec:** the spec keys, a `metadata` map of strings, and
  `scripts/`, `references/` and `assets/`. Our keys sit under `metadata` and
  `view.html` and `tables/` sit beside `SKILL.md`; the spec allows both.
- **Where ours differs:** in the spec a model always reads the skill. Ours can
  run a program on a trigger with no model.
- **A shipped program is built apart from its folder:** its source sits in
  the skill's `src/` (`skills/bookmark-enrichment/src/`), `skills/Cargo.toml`
  builds it into a binary, and `run` names that binary.

## What each persona gets

- **Narrative seeker:** "every Sunday, write me how my week went", said in
  chat and written correctly by a cheap model the first time, with the result
  as a page.
- **Quantified self:** the same for a chart each morning, and trackers with
  their own table and a view.
- **Tech prosumer:** a readable file in the open format.
- **Recovery:** nothing counts or nags, and a run with nothing to say adds
  nothing.
- **Data sovereign:** every run shows what it reached and made, and a program
  that calls a model has to say so in its file.

## Traps

- **Two folders with one name.** An id is the folder's name, so an unshipped
  `charts` collides with the shipped one. The shipped one is kept and the
  other is left out, logged.
- **`kind` cannot be a stored column** while a view is a file.
- **Shipped code is trusted.** The check in `post_json` is the only thing that
  stops a shipped program calling a model it did not list. A call that goes
  around `BearerClient` is not seen.
- **A limit that is too low loses data.** Transcription, photo reading and the
  day chain fail a run that hits its limit, and a refused transcription is a
  voice memo nobody can read.

## Not decided

- Imports from a git URL or an archive, with one consent at import, and export
  of a folder as a zip.
- A view that is a whole app with its own back end on a port. Build it when
  someone asks for a view that cannot work any other way.
- Chat's own leak paths, which skills share: `browser_open` and
  `send_imessage` need their own pass.
