# Sites that save your answers

**Status:** Proposed 2026-12-08. The owner asked for this plan the same day
("Yes, plan it") and decided three of its five questions (below). Nothing is
built.

A site is a skill with a view (`agents/build/skill-shape.md`, "What a row
is"). Today a site can only read: `virtues.query` runs in a read-only
transaction as `virtues_view_reader`, and `virtues.open` asks the app to open
one of its routes (`virtues-core/src/server/faces.rs`). So a site can show a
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
  (`faces.rs`, `ensure_skill_db_grants`; `database/restricted.rs`). The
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

- **Each skill gets its own login,** `virtues_skill_<name>`, whose grants
  allow DML in `skill_<name>` and nothing else. The database refuses a
  statement that names another skill's schema, `public` or a `data_*` table;
  the server does not parse the SQL to decide. This is what makes raw SQL
  safe here. A site often shows text written by strangers (posts, emails,
  page titles), and a script injected through that text can reach only that
  skill's own tables. The shared `virtues_skill_writer` cannot be used for
  this, because its grants cover every skill's schema.
- **Creating the login needs a superuser on a box.** The server has
  `CREATEROLE` only in dev and CI (`database/restricted.rs`). On a box, logins
  are made by the root `db-logins` repair (`cli/system_repairs.rs`). So a
  skill installed or authored after setup has no login until a root step
  runs. Decision 4 below picks how that happens.
- **One statement, in a transaction,** with a statement timeout and
  `search_path` set to the skill's schema. Multiple statements in one call
  are refused.
- **Needs a token minted for the pane.** The token records the surface it
  was minted for. A token for `panel` or `background` reads and never writes,
  because nobody is answering on those surfaces. A page open longer than the
  token's hour gets a new one quietly from the app (`FaceFrame` mints again
  and posts it to the iframe), so a review left open over lunch still saves.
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

## Slices

1. **Per-skill logins.** `virtues_skill_<name>` created with the skill's
   schema, grants limited to it, password derived from the box secret like
   the other restricted logins. Tests: the login cannot write another skill's
   schema, `public` or a `data_*` table, and cannot create a function.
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
4. **How a per-skill login gets made on a box.** Pick: the server asks the
   root helper to run the `db-logins` repair when a skill with a view is
   installed or authored, so it happens without the owner doing anything.
   The alternative is giving the server `CREATEROLE` on a box, which is a
   wider grant than this needs.
5. **A limit on writes.** The per-token caps were dropped (the owner was
   worried by them). Pick: a rate limit of 60 writes a minute per skill,
   which a person clicking never reaches and which stops a broken page that
   loops. A site that hits it gets a sentence saying so and can retry.

## What each persona gets

- **Narrative seeker:** a site can ask a question about your day and keep the
  answer, without a chat turn for each one.
- **Quantified self:** a check-in or logging site where one tap saves the
  number, feeding the skill's charts.
- **Tech prosumer:** sites the assistant writes can do real work in one
  page, and the write log shows what each did.
- **Recovery:** nothing here adds a count or a streak. A site that logs
  something is still subject to the design rules against them.
- **Data sovereign:** answers stay on your server, every write is logged
  and names what it changed, a site cannot reach another skill's tables, and
  nothing a site does deletes one of your records without the delete card.
