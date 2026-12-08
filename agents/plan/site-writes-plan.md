# Sites that save your answers

**Status:** Proposed 2026-12-08. The owner asked for this plan the same day
("Yes, plan it") and decided two of its four questions (below). Nothing is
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

A site gets `virtues.save(table, row)`, `virtues.update(table, id, fields)`
and `virtues.remove(table, id)`. Each one:

- **is not SQL.** The server builds the statement. The table must be one of
  the skill's own tables, checked against `information_schema` for
  `skill_<name>`, and every field must be a column of it. A site cannot name
  another schema, a function or a second statement. This matters because a
  site often shows text written by strangers (posts, emails, page titles); a
  script injected through that text can reach only the site's own tables.
- **runs as `virtues_skill_writer`,** with the skill's schema alone on the
  search path, in a transaction with a statement timeout. The grants stay
  the outer wall; the table check is the inner one.
- **needs a token minted for the pane.** The token records the surface it was
  minted for. A token for `panel` or `background` reads and never writes,
  because nobody is answering on those surfaces.
- **is recorded.** Each write is logged with the skill, the table, the row id
  and the time, and the skill's page in Settings shows a site's writes the
  way it shows a run's network requests. A site that writes a lot by itself
  (no click behind it) is visible there.
- **has a size limit,** a row count and a byte cap per token, so a broken
  page cannot fill the disk.

**Your records.** A site may also make and change your tasks, pages and
records (owner, 2026-12-08: "Yes write to your records tasks/pages/data
etc."). It does that through calls named for what they change, such as
`virtues.tasks.create` and `virtues.pages.update`, which run the same server
code chat's tools run (`api/tasks.rs`, `api/pages.rs`), so a task made from a
site follows every rule a task made in chat follows. A record a site adds to
a `data_*` table is one of the tables its skill declares in `writes`, as a
skill's code does today. Deleting one of your records still goes through the
`delete_data` card and `api::deletions`, which keeps the tombstone that stops
it coming back. The write log names the record a site changed.

Deleting a row from the skill's own table does not go through the
`delete_data` card: that card is for the owner's records (`data_*` tables),
and a skill's own tables are its working state. A skill that wants a row to
come back after a mistake keeps a `status` column, as a review queue does
with `pending`, `approved` and `skipped`, and the site offers Undo.

## Slices

1. **Writes on the server.** `POST /api/view/write?vt=…` with
   `{op, table, id?, row|fields}`. Table and column check, writer login,
   per-token caps, the write log. Tests: a write to another skill's table, to
   `public`, to a column that does not exist, and from a `panel` token are
   all refused; a write to the skill's own table lands and is logged.
2. **Your records.** `virtues.tasks`, `virtues.pages` and declared `data_*`
   writes, each calling the existing server function, with refusal tests for
   a `data_*` table the skill does not declare and for a delete of a record.
3. **`virtues.js`.** `save`, `update` and `remove`, each returning the row or
   throwing with the server's sentence. The `skill` tool's description
   (`crates/virtues-registry/src/tools.rs`) learns that a view may save to its
   own tables, with one example, so the assistant can write a site that
   records answers.
4. **The surface in the token.** `mint_face_token_handler` takes the surface
   the app is about to load, and `FaceFrame` passes it.
5. **The write log on the skill's page,** next to its runs.
6. **After it ships:** `skill-shape.md` ("What a skill may do") and the
   manual's page on skills say that a site may save your answers to its own
   tables, and this plan is deleted.

## Decisions

1. **Structured calls or SQL.** A `virtues.write(sql)` beside
   `virtues.query(sql)` would be smaller to build, but the writer login can
   reach every skill's schema, so SQL from one site could change another
   skill's tables. Pick: structured calls only.
2. **Whether a site may write to the owner's records.** Decided: yes, for
   tasks, pages and data (owner, 2026-12-08), through the paths chat uses,
   with deletes still going through the delete card.
3. **Whether a site's writes start a run.** Decided: yes (owner,
   2026-12-08), through the existing `new <table>` data trigger, which is
   how "approve" can lead to a follow-up run.
4. **The caps.** Pick: 500 writes and 1 MB per token, which is an hour of a
   person clicking.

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
