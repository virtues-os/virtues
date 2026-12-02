# Wiki retrieval

**Status: steps 1 and 2 are built and have no recorded run on a real server;
the similarity row and step 3 are not built.** Delete when built. **Decided
(owner, 2026-09-23): the wiki is the index, and chat retrieves through it.**

## Problem

Search almost never returned the wiki. Chat can open a day by its date through
`sql_query`, but it could find a person, place or organization only by a name
it matched exactly.

## Step 0: what a measurement on one server found (2026-09-29)

Every recent chat turn that used retrieval was read. The counts stay off the
repo; the findings are these failure classes.

- **Search returned a wiki chunk almost never, and an article never.**
- **The agent already uses the wiki directly.** It reads wiki tables with
  `sql_query` and often passes `entities` and date filters. Its instructions
  are not the problem.
- **Both filters removed the whole wiki.** Every wiki chunk had a null
  `occurred_at`, so a date filter dropped all of them. No article was in
  `wiki_refs`, so `entities` dropped all of them. The agent lost the wiki
  exactly when it filtered correctly. Step 1 fixed this.
- **Without filters, articles rank too low to be returned,** even when the
  query names a subject that has an article. Short messages outscore long
  articles on dense similarity. This was measured on the embedding model of
  the time; measure again on the current one.
- **A wiki-only pool is not enough.** Dense similarity alone puts generic
  events above the named person's article.
- **Cost.** A question that names a subject takes many tool calls and a large
  result.

Not measured: whether the answers were right (the owner has to judge), and how
BM25 ranks a wiki-only pool.

## Step 1: filters keep the wiki (built 3fc8725b)

The indexer stored no date on any chunk, so every date-filtered search
returned nothing. It now stores one, with a backfill for chunks already
indexed (`search/indexer.rs`). A day's article is dated noon on its day; other
articles are undated. `entities` also matches the subject's own article
(`a_subjects_own_article_survives_its_entity_filter` in `search/query.rs`).
Verify on a real server after release: `occurred_at` is filled, and a date or
person filter returns wiki rows.

## Step 2: wiki results come first in every search

**Built (84a2d1f0): the deterministic rows,** in `search/wiki_first.rs`. When
the queries name a subject (by full name, nickname or alias; a first name only
when it is unique and nothing matched in full) or pass it as `entities`, its
article appears first under `from_your_wiki`, or a card with its id when it
has none. A date range of a week or less brings those days' articles. The
section has a 4,000-character budget, its pages are not repeated below, and it
is skipped when domains are named or the project scope is exclusive.

**Not built: the similarity row** (up to 3 wiki hits for searches that name
nothing). Run hybrid search over a wiki-only pool on real queries first; dense
similarity alone ranked the wrong things.

## Step 3: subject stubs (not built)

A subject without an article gets an embedding-only stub, with no model call:
name, nickname, aliases, handles, relationship, and anything the owner has
written on the subject. Leave out co-occurring subjects: subjects almost never
share a record, and sharing a day is noise for a stub.

## Open questions

- The relevance floor for the similarity row. Search has no reranker to set it
  from, and the fused score is comparable only within one query.
- Re-run step 0 after each step.

## Other findings

`entity_article_gen::build_dossier` offers links only to subjects that share a
record, which is rare. Subjects that share a day are the right source for that
allowlist.
