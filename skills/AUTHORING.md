# Authoring a Skill

This is the guide for **builtin skills — the ones that ship with the box and run compiled code.** If you are writing a skill from chat, or anything declarative (a prompt, a schedule, a view), [`AGENTS.md`](./AGENTS.md) is the contract you want. The format and the reasons for it are in [agents/build/skill-shape.md](../agents/build/skill-shape.md).

> **The whole story in one sentence.** A skill is a folder at `skills/<name>/` with a `SKILL.md` and, optionally, a view, tables or scripts. Drop the folder, hit `POST /api/admin/reconcile`, and the skill is live.

---

## There is no runtime field

A skill's shape is **derived from which keys you set**, never declared. It takes one of three paths: code, a model, or code then a model.

| You set | What it is |
|---|---|
| `metadata.run` naming a binary or a script | code: forked per trigger, stdin/stdout JSON |
| a body below the frontmatter | the prompt: an LLM agent loop, after `run` if both are set |
| `metadata.gate` | read-only SQL that runs first, before the code and the prompt; no rows skips the run |
| a `view.html` and none of the above | a view — never invoked server-side |

A program that calls a model inside its own code lists the slots in `metadata.models` (`models: lite, omni`). A model call from a program whose skill lists none is refused, and so is one past the skill's `$ per run` limit. `model` stays the prompt's slot.

`limit` also takes `N steps`, the most model steps in one run.

`trigger: after <skill>` starts a skill when a run of the named skill ends in success with at least one record, such as `after ios-ingest` on `transcription-resolution`. A start that finds the skill running is made again when that run ends. A data trigger (`new <table>`) takes rows as soon as a finished run has written them, and a run that fails gives its rows back to the next one, three times at most. A gate that reads `new_rows` decides what the prompt sees: the prompt gets the gate's rows, not every new row.

`trigger: never` is for a prompt that part of your server reads and nothing runs, such as `skills/voice`, which sets how the assistant talks in a voice conversation. It needs a prompt and `invoke: none`, and takes no `run`, `gate` or other trigger. The skill has no Run now, no schedule and no message box; its page shows the text to read and change.

A gate's rows reach the code as `gate` in its input (`{"columns", "rows", "total"}`, the first rows only) and the prompt as a table. SQL goes only in `gate`; the reader refuses it in `run`.

`SKILL.md` follows the [Agent Skills](https://agentskills.io/specification) spec: `name` (the folder's name, lowercase words joined by `-`) and `description` are required, and the Virtues keys live under `metadata` as strings. The reader (`virtues-core/src/skill_templates/skill.rs`) refuses a file with a sentence for each problem. A `metadata` key or a tool name it does not know is left out and logged, so a skill written for another runner still loads.

---

## Quick start

### A subprocess skill (Rust)

```
skills/
└── my-skill/
    ├── SKILL.md
    └── src/
        └── main.rs
```

The Rust source lives in the skill's `src/` folder, and `skills/Cargo.toml` lists it as a binary. A release ships the skill folder without its `.rs` files, since the binary is built separately.

`skills/my-skill/SKILL.md`:

```markdown
---
name: my-skill
description: What this does, in one sentence.
metadata:
  invoke: none
  trigger: cron 0 */15 * * * *
  run: my_skill
---
```

`run: my_skill` is a bare name, so it resolves to the Cargo-built binary. Only a shipped skill may run a binary by name.

`skills/my-skill/src/main.rs`:

```rust
use anyhow::Result;
use virtues_helpers::{connect_from_env, output, read_input};

#[tokio::main]
async fn main() -> Result<()> {
    let input = read_input()?;
    let _db = connect_from_env().await?;

    // Do work — read/write data_* tables, call APIs, run an agent.
    // input.config holds the skill's config, its state laid under it.
    // input.credentials is populated for skills linked to a credential.
    // input.payload is the trigger body (webhook request or manual args).
    // input.settings holds the values the owner set, over their defaults,
    // when the SKILL.md declares `settings`.

    let summary = "ran ok";
    output(summary, &input.config)
}
```

`skills/Cargo.toml` — add the bin:

```toml
[[bin]]
name = "my_skill"
path = "my-skill/src/main.rs"
```

Build + reconcile:

```bash
cargo build --bin my_skill
sudo curl -X POST --unix-socket /run/virtues/console.sock http://localhost/api/admin/reconcile
```

The skill appears in Settings, Server tasks, and fires on its cron schedule.

### A script skill (Python / shell)

The contract is **stdin JSON in, stdout JSON out, exit 0 on success**. Put the script under `scripts/`:

```markdown
---
name: my-python-skill
description: What this does, in one sentence.
metadata:
  invoke: none
  trigger: every 30 minutes
  run: scripts/main.py
---
```

`scripts/main.py`:

```python
#!/usr/bin/env python3
import json, sys

inp = json.load(sys.stdin)
# inp = { "config": {...}, "credentials": {...} | None, "payload": ... | None }

# do the work...
result = "synced 42 records"

print(json.dumps({"result": result, "config": inp["config"], "wrote": {"skill_tides.tides": 42}}))
```

`config` comes back as the skill's state for its next run. `wrote`, optional,
says how many rows it wrote into each table; the run's page shows it as what
the run made, and nothing else reads it. A `.py` runs with `python3`, a `.sh`
with `sh`, anything else directly. Reconcile picks it up after the folder lands.

That example ships with the box, so it runs directly as the box user. Code
that did not ship (a skill in the state root) runs in a sandbox, as a
throwaway user, and sees:

| Path or variable | What it is |
|---|---|
| `/skill` | its folder, read-only; the working directory |
| `/lake`, `STORAGE_PATH` | its own lake folder, writable; indexed after each run, refused while over 2 GB |
| `/data/lake` | the whole lake, read-only, only when `allowed-tools` lists `lake` |
| `DATABASE_URL` | the Postgres socket as `virtues_skill_writer`, which writes skill schemas only |
| `$CREDENTIALS_DIRECTORY/credentials.json` | its credentials; `inp["credentials"]` is `None` |
| `HTTPS_PROXY`, `HTTP_PROXY` | the box's egress proxy, which reaches any public host and refuses the box and its network. Every request is recorded on the run |

### A view-only skill

A view is `view.html`, one file of at most 48 KB, rendered in a sandboxed iframe. There is no Svelte option: a skill folder must not mount components inside the app bundle, which is the whole point of the iframe's opaque origin.

```
skills/
└── my-dashboard/
    ├── SKILL.md
    └── view.html
```

```markdown
---
name: my-dashboard
description: What this shows you, in one sentence.
---
```

Inside `view.html`, link `virtues.css` for the box's theme and use `await virtues.query(sql)` in `<script type="module">` for read-only access to your data. The water log's view in `skills/AGENTS.md` is a working one. A folder an import brings with a multi-file `face/` keeps serving it from there.

A view cannot leave its frame, so the app does two things for it while the person is using it. `await virtues.browse(url)` opens a website beside the view, in the Mac app's Browser or the person's default browser, but only an `https` address on a website the skill lists under `metadata.links` (such as `links: reddit.com x.com`, each covering its subdomains; `*` is refused). `await virtues.copy(text)` puts text on the clipboard. Each resolves `true` when the app did it and `false` otherwise: the person clicked nowhere in the view, the website is not listed, or the app is too old to know the call. A view should offer another way then, such as the address as text to select. `links` is apart from `websites`, which is where the server's own browser may go.

A view can also save to the skill's own tables, the ones its `tables/` files make. `await virtues.write(sql)` runs one `INSERT`, `UPDATE` or `DELETE` and resolves to `{ count, rows }`: how many rows it changed, and the rows a `RETURNING` clause returned. Name the tables without the schema. The write runs as a Postgres login that has the skill's own schema and nothing else, so a statement that names another skill's tables or your records fails with Postgres's permission error. Your server takes one statement at a time, at most 120 a minute per skill and 10,000 rows each, and keeps a log of each write for 90 days. A view writes only where someone is using it: on the skill's page, in a page or on its card. Behind a new chat and on the box's screen `virtues.write` throws. It throws with a sentence to show on every refusal, so catch it and show the message. A view that should also run on a server from before this checks `typeof virtues.write === 'function'` first.

#### A view as the background behind a new chat

A person can choose any skill that has a view as their background (Settings › Appearance › Background › From your skills). Home then draws its view behind a new chat, edge to edge, and the person can click it wherever the greeting, the message box and the tiles are not in the way. A view meant for that should:

- **Check `virtues.surface`.** It is `'background'` behind a new chat, `''` on the skill's own page and `'panel'` on the box's screen. Behind a chat, leave out the title and the sentence that explains the data; the page around it is the chat.
- **Fill the window.** Size to the viewport, keep no margins or card around the content, and paint the whole background so no white edge shows.
- **Keep the middle clear.** The greeting sits a little above the center and the message box at it, with the tiles below. Put the busy parts toward the edges and the bottom.
- **Match the theme.** `virtues.theme` is `'light'` or `'dark'`, and `virtues.css` sets the colors for both. The frame loads again when the person switches, so read the theme once at load.
- **Hold still when asked.** Stop animating under `@media (prefers-reduced-motion: reduce)`. The app cannot pause a view for you.

Clicks in the view's empty space reach it, so it can respond to them. `virtues.open(route)` works there as on the skill's page.

---

## Reconcile

Anytime you create, edit, or delete a `SKILL.md` on disk, tell core to pick up the change:

```bash
sudo curl -X POST --unix-socket /run/virtues/console.sock http://localhost/api/admin/reconcile
```

Code changes (editing `main.rs`, etc.) require a `cargo build` first if Rust.

A `manifest.toml` folder in the state root (an import, a restore from an older box) is converted to `SKILL.md` before the catalog reads it (`skill_templates::convert`); one that cannot convert is logged and not loaded.

---

## Field ownership

`SKILL.md` is **declarative** — what the skill *is*. SQL (`app_skills`) holds **runtime state** — what it's doing right now:

| Field | Lives in | Wins on conflict |
|---|---|---|
| `description`, `gate`, `run`, `trigger`, `invoke`, `source`, `limit`, `model`, `settings` (what can be set), `enabled` (the default), the prompt | SKILL.md | the file, for every skill; `enabled` is read from it only when the row is first made |
| current `enabled`, `memory`, `state`, the values of its `settings`, `last_slot_at` / `next_due_at`, runs, `credential_id` (if fanned out), the hosts the owner allowed | SQL | always SQL |

An edit to an assistant-made skill from the app writes its `SKILL.md`, so reconcile reads the edit back.

---

## per_credential fan-out

If your skill needs to run **once per connected account** (e.g. one Google Calendar sync per Google credential), name the source:

```markdown
metadata:
  source: google
```

Reconcile materializes one `app_skills` row per active credential of that source. Each row gets `credential_id` set; runtime auto-injects the matching credential into `SkillInput.credentials` when the skill fires.

A `webhook` trigger **requires** a `source`, so the post resolves to an identity.

---

## Naming conventions

- The folder name is the skill's `name`, which is also its id.
- A bare `run` (e.g. `my_skill`) must match a `[[bin]]` in `skills/Cargo.toml`.
- A view-only skill sets neither `run` nor a prompt.
- `metadata.writes` names the data streams the code writes, for the streams page.

---

## What gets invoked when

| Skill shape | Schedule | Webhook POST `/webhook/:id` | Run now | Detail page |
|---|---|---|---|---|
| has a `gate` | runs it first; no rows skips the run | same | same | run log |
| has `run` code | spawns subprocess | spawns subprocess | spawns subprocess | run log |
| has a prompt | runs the agent loop | same | same | run log |
| view only | never scheduled | n/a | n/a | renders the view |

For a subprocess, the trigger payload is delivered as JSON on stdin.

A data trigger (`new <table>`, `30 minutes before <table>`,
`15 minutes after <table> ends`) starts a run once a minute when rows are
waiting, and every run of the skill takes the rows that came since its last
one. A `gate` reads them as `new_rows`, and the prompt is given them as a
table under that name, before what the gate returned. Code gets `{"table", "after", "through"}` as its payload,
the times the rows' moments fall between. `before` and `after … ends` may
watch several tables the same way, such as `1 hour after data_message_session
ends, 1 hour after data_email_session ends`. Their rows come as one `new_rows`
with four columns: `from_table`, `id`, `moment`, and `row`, the whole row as
JSON. `new` watches one table. The
design is in `virtues-core/src/scheduler/watch.rs`.

---

## When to choose what

| You want | Pick | Why |
|---|---|---|
| Run every N minutes/hours | `run` + `trigger: every …` | Lowest overhead; fork-per-trigger is fine |
| React to a device webhook | `run` + `trigger: webhook` + `source` | Standard pattern for iOS/Mac streams |
| A prompt only when something is true | `gate: select …` + a prompt | No model call on the days it is false |
| Code only when something is true | `gate: select …` + `run` | The code starts only when the gate finds rows, and reads them |
| React to new rows in a data table | `trigger: new <table>` + `gate: select … from new_rows` | No model call unless the new rows match |
| Multi-step LLM agent loop | a prompt, no `run` | Built-in agent runner |
| Dashboard of `data_*` tables | `view.html` only | No backend needed; the view queries directly |

---

## Common pitfalls

- **Forgot to `cargo build`** — for Rust skills, the binary must exist before it runs. Builds happen at the workspace level: `cargo build --bin <bin-name>`.
- **`webhook` trigger without `source`** — the reader refuses it. Webhooks need a credential to authenticate.
- **A prompt skill missing `invoke: none`** — without it, a skill with a prompt is offered in the `/` menu and to the assistant.
- **A prompt nothing should run, without `trigger: never`** — a prompt skill always has Run now and a message box, so a text your server only reads would be offered as something to run.
- **Live editing `main.rs`** — reconcile doesn't trigger `cargo build`. You still need to rebuild manually for Rust changes.
- **A setting read from `input.config`** — the owner's values arrive in `input.settings`. `config` is the skill's own state, which the program prints back.

---

## Where things live

```
skills/
├── sources.toml                     # [[source]] catalog (auth providers)
├── Cargo.toml                       # [[bin]] entries for Rust code
└── <name>/                          # the skill
    ├── SKILL.md                     # frontmatter and prompt
    ├── view.html                    # optional view (sandboxed iframe)
    ├── tables/NNNN_*.sql            # optional owned tables, append-only
    ├── scripts/                     # optional code
    └── src/                         # optional Rust source for its binary
```

That's the whole story.
