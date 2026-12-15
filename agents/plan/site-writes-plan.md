# Sites that save your answers

**Status:** Proposed 2026-12-08. The owner asked for this plan the same day
("Yes, plan it") and decided all five of its questions (below). On
2026-12-10 the owner asked for the site to open in the Inbox's right side
and for that to be written up ("Yes, write it up"); see "Where a site opens".
Its one question, when the item leaves, was decided the same day. Nothing is
built.

A site is a skill with a view (`agents/build/skill-shape.md`, "What a row
is"). Today a site can only read: `virtues.query` runs in a read-only
transaction as `virtues_view_reader`, and `virtues.open` asks the app to open
one of its routes (`virtues-core/src/server/skill_views.rs`). So a site can show a
list of things for you to decide, and cannot keep your decision. This plan
lets a site save what you answer into its own skill's tables, and change
your records (tasks, pages, data) through the same paths chat uses.

## Why now

A skill that prepares things for you to judge needs your answers back. The
first one is a daily review queue: a run prepares ten items, you approve,
edit or skip each, and the next run learns from what you did. Others are the
same shape: a check-in where you tap what you drank or how you slept, a list
of photos to keep or drop, a reading list you mark as read. Each one works
now only through chat ("mark the third one done"), which is slow for ten
items.

The Inbox half already works. A scheduled run that reports something raises
one Inbox item per run, "<skill> has something for you" with the run's first
line, opening the site, and the Mac app notifies for it
(`virtues-core/src/api/attention.rs`, `skill_new`). The owner wants one item
per run, never one per entry ("one item (not all ten)", 2026-12-08), which is
what `skill_new` gives.

## What exists today

- **Each skill owns a schema,** `skill_<name>`, created from its
  `tables/NNNN_*.sql` files (`scheduler::skills::skill_schema_name`).
- **`virtues_skill_writer`** is a separate Postgres login whose grants allow
  DML inside `skill_*` schemas and nothing else
  (`skill_views.rs`, `ensure_skill_db_grants`; `database/restricted.rs`). The
  `sql_write` tool uses it. Its grants cover every skill's schema, not one.
- **A face token** is minted per iframe load by the signed-in app, lives an
  hour, and names one skill (`mint_token`, `validate_token`). The query
  endpoint reads only with it, and only its routes answer the iframe's
  opaque origin (CORS).
- **The surface** (`''` in the app's pane, `panel` on the box's screen,
  `background` behind a new chat) is passed to the page in its URL, not in
  the token.

## The shape

A site gets three calls:

| Call | Reaches | Runs as |
|---|---|---|
| `virtues.query(sql)` | what the site may read, as today | `virtues_view_reader`, read-only |
| `virtues.write(sql)` | the skill's own tables, nothing else | the skill's own login |
| `virtues.tool(name, args)` | your tasks, pages and records | chat's tools, on the server |

### `virtues.write(sql)`: the skill's own tables

The owner chose SQL over structured calls (2026-12-08: "ai models know sql
better than 'virtues speak'"). A site sends an `INSERT`, `UPDATE` or `DELETE`
and gets back the affected rows (`RETURNING` works).

- **Each skill gets its own login,** `virtues_skill_<name>`. Its grants are
  a list of permissions the skill declares in `SKILL.md`, the way a phone app
  lists what it may use: DML in `skill_<name>` always, plus any `data_*`
  table under `writes`. The skill's page in Settings shows the list. The
  database refuses a statement that names another skill's schema, `public`
  or an undeclared table; the server does not parse the SQL to decide. This
  is what makes raw SQL safe here. A site often shows text written by
  strangers (posts, emails, page titles), and a script injected through that
  text can reach only what its own skill declared.
- **One login per skill, not one for all skills,** because the login is the
  wall. The shared `virtues_skill_writer` reaches every skill's schema, so a
  script injected into one site could change another skill's tables, and
  the only defense left would be parsing SQL. One login that switches to a
  per-skill role (`SET ROLE`) is weaker too: the site's own SQL can switch
  back with `set_config('role', …)`.
- **The server creates the login** when a skill with a view is installed or
  authored. It needs `CREATEROLE` on a box, which today it has only in dev
  and CI (`database/restricted.rs`). On Postgres 16 and later, which every
  box runs, a role with `CREATEROLE` manages only the roles it created and
  cannot grant a privilege it lacks, so it cannot change the owner's login
  or the read-only one. The `db-logins` repair grants it once.
- **No separate database, container or SQLite file.** A site's most useful
  query joins your records with its skill's tables, and data triggers,
  backups and deletions all live in the one Postgres.
- **One statement, in a transaction,** with a statement timeout and
  `search_path` set to the skill's schema. Multiple statements in one call
  are refused.
- **Needs a token minted for the pane.** The token records the surface it
  was minted for. A token for `panel` or `background` reads and never writes,
  because nobody is answering on those surfaces. A page open longer than the
  token's hour gets a new one quietly from the app (`SkillViewFrame` mints again
  and posts it to the iframe), so a review left open over lunch still saves.
- **Has a rate limit:** 120 statements a minute per skill, counting
  statements, not rows, and at most 10,000 rows per statement. There is no
  daily cap, so a page that imports a spreadsheet of past entries still
  works. A site over the limit gets a sentence saying so and can retry. A
  high-volume signal such as heart rate does not come through a page: it is
  your data, so it lands in a `data_*` record type from a source or the
  skill's scheduled script, which this limit does not cover.
- **Is recorded.** Each write is logged with the skill, the statement's
  command and table, the rows affected and the time. The skill's page in
  Settings shows a site's writes the way it shows a run's network requests.

Deleting a row from the skill's own table does not go through the
`delete_data` card: that card is for the owner's records (`data_*` tables),
and a skill's own tables are its working state. A skill that wants a row to
come back after a mistake keeps a `status` column, as a review queue does
with `pending`, `approved` and `skipped`, and the site offers Undo.

### `virtues.tool(name, args)`: your records

A site may make and change your tasks, pages and records (owner, 2026-12-08:
"Yes write to your records tasks/pages/data etc."). It does that through the
tools chat already has, such as `create_task` and `edit_page`, with the same
arguments. The server runs the tool exactly as a chat turn would, so a task
made from a site follows every rule a task made in chat follows, and page
edits keep their versions. Only tools on a fixed list are callable from a
site; tools that read widely (`sql_query`, `semantic_search`), browse, or
send something off the box are not on it.

Deleting one of your records still goes through the `delete_data` card and
`api::deletions`, which keeps the tombstone that stops it coming back. A site
can ask for the card; it cannot skip it. The write log names the record a
tool call changed.

## Where a site opens: the Inbox's right side

The owner asked for one Inbox item a day "that opens the app view in the
[right] preview panel" (2026-12-10), so a day's queue is worked through
without leaving the Inbox. This part needs none of the writes above: a site
that only reads works in it today, and it can ship before slice 1.

### What happens today

- A scheduled run that says something or writes a page raises one
  `skill_new` item per skill, keyed by the run, so the Mac app notifies once
  per run (`api::attention`, `new_from_skills`).
- Choosing it in a wide Inbox shows its title, the run's first line and an
  Open button on the right (`InboxView.svelte`, the `current?.attention`
  branch). Open loads `/site/{id}` in another tab.
- Opening the skill's page sets `seen_at`, and that clears the item
  (`scheduler::skills::mark_seen`).

### The change

- **The right side draws the site.** For a `skill_new` item whose skill has
  a view, the right side shows the site in `SkillViewFrame`, filling the pane,
  with the item's title above it as the heading. "Open on its own" (↵) stays
  in the toolbar and opens `/site/{id}` as it does now. A skill with no view
  keeps today's title, line and Open button.
- **The item says which site.** `AttentionItem` gets `site: Option<String>`,
  the skill id when the skill has a view, so the web app neither parses the
  route nor asks again.
- **The site is told where it is.** The frame passes `surface=inbox`. A site
  reads `virtues.surface` and leaves out its own title and date controls
  there, because the Inbox draws the heading. Once slice 2 is built, `inbox`
  may write, as `''` may (see "Needs a token minted for the pane").
- **A narrow pane opens the page,** as an item with a page of its own does
  on a phone today.
- **Notifications do not change:** one per run.

### A site built for this

A site that prepares things to judge looks right in the pane when it shows
one entry at a time: what the entry is about, quoted, at the top; the
answer under it, editable where it is text; the actions; and progress such
as "3 of 10". After an answer the next entry takes its place, and answered
entries sit small below with Undo. It draws no card per entry and no page
frame of its own, because the Inbox gives it the frame. The `skill` tool's description
learns this shape with slice 4, so a site the assistant writes looks the
same.

### When the item leaves

Decided (owner, 2026-12-10): when the last entry is answered ("Yes, last
draft").

Today opening the skill's page clears the item. If showing the site in the
Inbox counted as opening it, the item would leave the list the moment it
was chosen, partway through the queue.

So showing a site in the Inbox does not set `seen_at`. The item
leaves when the site says nothing is left to answer (`virtues.done()`, a new
call in `virtues.js` that sets `seen_at`), when you mark it Done from its
row (attention items get Done beside Open), or when the next run's item
replaces it. Opening the page on its own still clears it, as today.

### Building it

1. `site` on `AttentionItem`, set from the skill's view. Test: a skill with
   a view gets it and one without does not.
2. The right side of `InboxView.svelte` draws `SkillViewFrame` with
   `surface=inbox` for an item with `site`, and Done on the row calls
   `mark_seen`.
3. `virtues.done()` in `virtues.js`, through a face-token route that sets
   that skill's `seen_at` and nothing else.

## Slices

1. **Per-skill logins.** `CREATEROLE` for the server through the
   `db-logins` repair; `virtues_skill_<name>` created with the skill's
   schema, granted what `SKILL.md` declares, password derived from the box
   secret like the other restricted logins. Tests: the login cannot write
   another skill's schema, `public` or an undeclared `data_*` table, and
   cannot create a function.
2. **`POST /api/view/write?vt=…`** with `{sql}`. One statement, the skill's
   login, timeout, the surface check, the rate limit, the write log. Tests: a
   write from a `panel` token, a second statement, and a write to another
   skill's table are refused; a write to the skill's own table lands and is
   logged.
3. **`POST /api/view/tool?vt=…`** with `{name, args}`, calling chat's tool
   code with the fixed list. Tests: a tool not on the list and a delete of a
   record are refused; `create_task` makes a task that matches one made in
   chat.
4. **`virtues.js`.** `write` and `tool`, each returning the result or
   throwing with the server's sentence, plus the quiet token refresh. The
   `skill` tool's description (`crates/virtues-registry/src/tools.rs`) learns
   that a view may write its own tables, with one example, so the assistant
   can write a site that records answers.
5. **The write log on the skill's page,** next to its runs.
6. **After it ships:** `skill-shape.md` ("What a skill may do") and the
   manual's page on skills say that a site may save your answers to its own
   tables and change your records through chat's tools, and this plan is
   deleted.

## Decisions

1. **Structured calls or SQL.** Decided: SQL (owner, 2026-12-08), on a login
   per skill so one site cannot reach another skill's tables.
2. **Whether a site may write to the owner's records.** Decided: yes, for
   tasks, pages and data (owner, 2026-12-08), through chat's tools, with
   deletes still going through the delete card.
3. **Whether a site's writes start a run.** Decided: yes (owner,
   2026-12-08), through the existing `new <table>` data trigger, which is
   how "approve" can lead to a follow-up run.
4. **How a skill's data is kept apart.** Decided (owner, 2026-12-08):
   Postgres, with "an IAM permissions Postgres like list of permissions" per
   skill, on its own login the server creates ("We def have over pg 16").
   No separate service, container or SQLite.
5. **A limit on writes.** Decided (owner, 2026-12-08): "maybe 120 writes a
   minute instead", counted per statement, with a 10,000-row cap per
   statement and no daily cap.
6. **When a site's Inbox item leaves.** Decided (owner, 2026-12-10): when
   the site's last entry is answered ("Yes, last draft"), through
   `virtues.done()`, or when you mark it Done, or when the next run's item
   replaces it.

## What each persona gets

- **Narrative seeker:** a site can ask a question about your day and keep the
  answer, without a chat turn for each one, and it opens in the Inbox
  beside everything else that waits on you.
- **Quantified self:** a check-in or logging site where one tap saves the
  number, feeding the skill's charts, answered from the Inbox's right side.
- **Tech prosumer:** sites the assistant writes can do real work in one
  page, and the write log shows what each did.
- **Recovery:** nothing here adds a count or a streak. A site that logs
  something is still subject to the design rules against them. "3 of 10"
  counts within one day's item; nothing counts days you did not open it, and
  the next run's item replaces an unanswered one quietly.
- **Data sovereign:** answers stay on your server, every write is logged
  and names what it changed, a site cannot reach another skill's tables, and
  nothing a site does deletes one of your records without the delete card.
