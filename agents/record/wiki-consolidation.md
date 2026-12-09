# Wiki consolidation

**Written 2026-09-29**, of work built 2026-07-31 through 2026-09. How six
separate stores of prose about a subject became one — an article is a page —
and what that decision cost and what we learned from it. Supersedes `agents/plan/wiki-plan.md`
(deleted). What remains open from that plan (the note writer, merge) is in
[wiki-notes-plan.md](../plan/wiki-notes-plan.md); the standing rules it
produced are in [wiki-maintainer.md](../build/wiki-maintainer.md).

---

## What was wrong

Six independent implementations of one idea, "prose about a subject":

| Where | Machine-written | Person-written |
|---|---|---|
| `wiki_people` | `article`, `article_updated_at`, `article_ref_count` | `content`, `notes` |
| `wiki_places`, `wiki_orgs` | same three | `content` |
| `wiki_days` | `autobiography`, `autobiography_sections` | — |
| `wiki_stories` | — | `content` |
| `wiki_narrative_identity` | drafted by an applet | `content` |

None had revision history, an off switch for machine rewriting, or a shared
editor. `app_pages` had all three: Yjs editing, `app_page_versions`, and an AI
write path (`tools/page_editor.rs`) that goes *through* the CRDT and snapshots
before it edits. Beside them sat a notes table with zero producers and
`dirty_at` columns stamped by four call sites and read by none.

## Articles are stored as pages

The wiki owns a join row, `wiki_articles (subject_type, subject_id, page_id)`;
the prose lives in `app_pages` with `kind = 'article'`. A prose column would
have been a second AI write path with no CRDT and no pre-edit snapshot.

`kind` is a column on the page because a column with a default is always set,
while a predicate someone forgets to write causes a leak; the wiki's bookkeeping sits on the
join row. The two record one fact twice. That duplication is safe because there is
exactly one creation path, `api::wiki_articles::create_article`, which writes
both in one transaction. It is **pool-only** because applets link
virtues-core as a library and have nothing richer than a `PgPool`; a creation
path in the server layer would have broken that guarantee for every applet.

A first write stores markdown with no `yjs_state`, and the Yjs layer seeds
`Y.Text` from it on first open. An *edit* is different: once `yjs_state`
exists it is authoritative, and a pool-only write to `content` is silently
discarded on the next save. That is why the editor runs where a `YjsState`
is available, never in an applet subprocess.

`create_article` leaves `app_pages.date` NULL even for a day's article:
the page ontology's day source filters on it, so the day would show its own
article as "you wrote a page today".

## The `embed_where` trap

When two ontologies cover one table, they do not split its rows on their own.
Each one indexes every row, because an embedding is keyed `{ontology}:{record}:{chunk}`. `EmbeddingConfig`
had no filter field, so the split needed a registry change: `embed_where`,
spliced into the indexer's backlog query (`search/indexer.rs`).

The staleness test that query already carried is a disjunction — never indexed,
*or* indexed from different text. Appended unparenthesised, a scope parses as
`se.id IS NULL OR (stale AND kind = 'page')`, and every never-indexed row of
the *other* ontology satisfies the left branch and is embedded under the wrong
name while the run reports success. The indexer parenthesises the staleness
test first; two registry tests cover the rest —
`embed_where_carries_its_own_and` and
`tables_shared_by_two_ontologies_are_scoped`.

The split also broke `attach_record_refs` in `tools/sql_query.rs`, which
bailed when more than one ontology matched a table, so every SQL-tool row
touching `app_pages` silently lost its citation. It now counts tables, not
ontologies.

## A version row is a snapshot taken before an edit

`page_editor.rs` writes a version *before* it edits, stamped with the editor
about to write, and nothing after. So `created_by` names the author of the
*next* state, and the current text is in no version row. Reading the table
naively gets authorship backwards.

`get_article_history` recovers it at read time by pairing `version[n]`
against `version[n+1]`, or the live page for the newest. Changing how
versions are written would have invalidated every row on disk. Diff text comes
from `yjs_snapshot`; `content_preview` contains a label ("Auto-saved before AI
edit"), never prose. The History feed left the wiki rail but `/wiki/history`
still exists and is linked from the wiki.

**Reversed 2026-10-07.** Every writer, `page_editor.rs` included, now cuts its
version AFTER the edit and credits whoever produced that state; a writer that
changes a whole page keeps the state before it first, as an `auto` restore
point (`pages::cut_restore_point`), which History reads as a diff base and not
an entry. Rows on disk from before, the ones described "Auto-saved before AI
edit", are still read the old way: the change out of one is the chat's.

## Dropping a column cannot be undone

Once a column is gone the previous binary cannot boot against the database,
and `virtues upgrade` restarts the prior slot on its own when a start fails
after migrations succeed (`flip_back` in `cli/upgrade.rs`). Boot migrations
run with `set_ignore_missing(true)`, so an older binary boots cleanly against
a newer schema and fails per query, which is the worst way for it to fail. So:

- a column is dropped only once the release `rollback` would land on has
  stopped reading it — expand, migrate, contract, with the contract a release
  later;
- readers come out in the commit *before* the drop;
- the drops were batched into two terminal migrations, 0024 (what article
  resolution replaced) and 0025 (columns with a reader and no writer).

A drop also passes CI and 500s on a real box if `.sqlx/` is stale, since
every build runs `SQLX_OFFLINE=true`; `ci.yml` now runs
`cargo sqlx prepare --check --workspace`. The first reason given for
expand/contract — a concurrent-reader window — was wrong: `upgrade` stops the
old binary before it migrates. Rollback is the real reason.

## Smaller decisions that were kept

- **Links point to subjects instead of articles.** A mention of someone with no
  prose still surfaces on their subject view. `get_subject_backlinks` derives
  them at read time from `LIKE '%/{route}/{id})%'`; no edge table, because
  nothing measured a need for one.
- **Notes and marginalia are stored separately.** `app_marginalia` anchors to a
  passage in a document you are reading; `wiki_notes` is about a subject and
  never anchors to a character range. A unified table was tried in design and
  dropped. The `/api/annotations` routes kept their path because the installed
  iOS build does not update with the box.
- **Low-ranked subjects sort lower instead of being deleted.** People, places and orgs sort by a ref count
  derived per query from `wiki_refs` (`api/wiki.rs`); automated senders sink
  rather than being hidden by a bar someone has to justify.
- **The self row is a pointer on the profile** (`app_user_profile.self_person_id`,
  no FK, like `home_place_id`), so one column on a one-row table makes a
  second self structurally impossible.
- **The masthead is computed at read time**, so there is no Overview article.
- **Lifeline lanes derive from the registry `domain`**, bucketed in Postgres.

## Where the plan was changed

- **Articles were opt-in** — nothing written until asked. Replaced by
  [article-resolution.md](article-resolution.md): every subject gets an
  article. 0022 added `maintenance` defaulting to `'auto'`; 0034 cut it to
  `auto`/`never`, since `'always'` behaved identically.
- **The one-pen rule** — the first human edit claimed an article and froze it.
  Replaced by the same document: ownership never flips, and the server refuses
  a machine edit that loses the person's sentences (`api/wiki_maintainer.rs`).
  `auto_update` and `wiki_days.last_edited_by` were dropped.
- **Narrative identity** as its own table. `wiki_narrative_identity` was
  dropped in 0024; the life document is an article whose subject has no brief,
  so the editor structurally cannot touch it. Proposals arrived as notes through
  `propose_narrative_identity_edit` until that tool was removed on 2026-10-10;
  only the person edits it now.
- **The day article** shipped, moving `autobiography` into article pages. Its
  narration is being redone from the day's own evidence in
  `agents/plan/day-article-plan.md`.
- **`wiki_stories.content` was to be kept.** It was dropped in 0024 with the
  rest of the table's writerless columns; a story's prose now lives in its article.

## Assumptions that turned out to be wrong

- That the AI page-write path carried a permission gate. It never did;
  `edit_page` runs freely because a page edit is reversible.
- That the day narration could write notes. Its dossier contained only message
  *counts*, and a note is made entirely of what was said.
- A dedupe key for notes. A note is prose with citations and has no structured
  identity; two phrasings of one observation would get two keys.
- A post-hoc matcher linking bare names: it would rewrite human text.
- Month and week rooms, and level-of-detail caching for the lifeline — people
  do not think of their life in month or week rooms, and the caching solved a
  scale problem no box had.
