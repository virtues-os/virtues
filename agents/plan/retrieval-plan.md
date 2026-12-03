# Retrieval — calibration and cleanup

**Status:** Open. Three items are left of the retrieval backlog from
[`ir-notes.md`](../record/ir-notes.md) (2026-07-22). Corrected against the code
on 2026-12-01: search has no reranker and the magnet is removed, so the
reranker calibration this plan used to lead with is gone.

## What the code has

- **One recall path**, `recall_and_fuse` in `virtues-core/src/search/query.rs`:
  dense recall and BM25 at 200 candidates each, z-scored over their union and
  blended with a query-adaptive lexical weight (`fusion_alpha`). The fused
  order is the ranking. It takes a vector, so a caller that already has an
  embedding uses the same path.
- **Multi-query search**, `search_multi`: up to four phrasings (`queries` on
  `semantic_search`), merged by rank (`RRF_K = 60`, `RRF_POOL = 30`).
- **No reranker.** Each one measured made the fused order worse, or helped
  only while sending candidates off the server. The reasons are at the top of
  `query.rs` and in ir-notes §2.1. Do not propose one without a new
  measurement.
- **No magnet.** It was the only second retrieval path, and nothing replaced
  it.
- "Days like this" is `similar_days` in `api/day_article.rs`, owned by
  `day-article-plan.md`.

Getting chat to retrieve through the wiki is
[`wiki-retrieval-plan.md`](wiki-retrieval-plan.md). The two plans share one
labeled query set (item 2).

## 1. Drop transactions from the semantic index

`financial_transaction` embeds the merchant name and the category labels
(`crates/virtues-registry/src/record_types.rs`). Amount, date and account never
reach the vector, so semantic search over transactions matches merchant tokens
and dilutes the pool. Set its `embedding` to `None`, reindex, and compare a few
real queries for a cleaner pool. Transactions stay answerable through
`sql_query`. If category enrichment makes the text useful, bring them back as a
synthesized sentence.

## 2. Calibrate the fusion cap on a labeled set

The lexical weight is `0.4 · clip((mean_idf − 5) / 5, 0, 1)`, so exact match
never counts for more than 40%. Nobody has calibrated the 0.4 on a personal
corpus. Build a small labeled query set from real questions on a server, the
same set [`wiki-retrieval-plan.md`](wiki-retrieval-plan.md) step 0 needs, and
sweep the cap. The set is made of real questions, so it stays on that server
and never enters the repo.

Questions it answers:

- Does personal search, which is heavy in proper nouns, want a cap above 0.4?
- Does merging 2 to 3 phrasings beat single-query recall enough to pay for the
  fan-out?

## 3. Document the two-engine rule

Questions about prose or aboutness go to `recall_and_fuse` through
`search_multi`. Structured and time-based questions go to SQL. There is no
third path, and a new retrieval feature is a thin caller of one of the two.
This belongs in `agents/build/` as a short section; it is not written there
yet.
