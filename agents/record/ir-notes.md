# Retrieval (IR) and the magnet: how the stack works and what to change

Notes from a full read of the retrieval stack on 2026-07-22, cut down to the
findings and the decisions. The pipeline is described at the top of
`virtues-core/src/search/query.rs`. Open calibration work is in
[`../plan/retrieval-plan.md`](../plan/retrieval-plan.md).

## 2. Findings, and what became of each

### 2.1 A threshold on a model's raw score breaks when the model changes

Servers ran two rerankers with incompatible score scales: a cross-encoder
with unbounded logits, and ColBERT MaxSim, whose scores sat near 28.6 with a
small spread between relevant and irrelevant. The magnet admitted an item at
`raw >= 2.0`, which suited the cross-encoder. Under ColBERT every candidate
passed, and nothing reported it.

Outcome: search has no reranker. Each one measured either made the fused
order worse (the local cross-encoder and ColBERT, 2026-10-08), or helped
only on our own data while sending candidates off the server and adding
about 300 ms per search (hosted models, 2026-10-13). The fused dense and
BM25 order is the ranking.

### 2.2 A second retrieval path drifts from the first

The magnet hand-wrote its own vector query and dedup beside `search()`. It
also asked `search()` for 60 results while `search()` returned at most 20,
so its hybrid arm ran on a third of the candidates it asked for, with no
error.

Outcome: the magnet was removed. `recall_and_fuse` takes a vector instead of
text, so a caller that has an embedding uses the one recall path.

### 2.3 Day pages and semantic search did not meet

Day pages were built from time-bounded SQL only. "Which days were like this
one" worked only when the chat model chose to search.

Outcome: `similar_days` in `api/day_article.rs` ranks days by the embedding
of each day page's opening chunk.

### 2.4 The transaction embed text is nearly empty

The text is the merchant name plus category labels
(`crates/virtues-registry/src/ontologies.rs`). On the server that was
measured, `category` was empty, so a transaction embedded as its merchant
name alone. Amount, date and account are never in the vector. This is
unchanged, and dropping transactions from the semantic index is in the
retrieval plan.

## 4.6 Decisions for multi-query search

Built as `search_multi`. The chat model already writes the query, so it
sends several phrasings in one tool call and no extra model call is needed.

- **Variants:** at most 4 (`queries` on `semantic_search`). Two or three is
  the useful range, and the model chooses.
- **One embed call** covers every variant, and one recall per variant runs
  in parallel. Measured on the NPU server on 2026-07-22: three queries came
  back as three vectors from one call.
- **Merge by rank.** Each variant's scores are z-normalized within its own
  pool, so scores are not comparable across variants. Reciprocal rank
  fusion merges the lists (`RRF_K = 60`, `RRF_POOL = 30`). A single
  phrasing skips the merge and keeps its fused scores.
- **Rerank:** the decision on 2026-07-22 was to always rerank the merged
  pool. It was overruled when the reranker was removed (2.1).
- **Filters and scope** are resolved once and passed to every variant, so a
  project-only search and the date and entity filters work unchanged.
- **Degenerate input:** near-duplicate variants reinforce the same records.
  An empty query list returns nothing.

## Still a guess

The lexical weight is `alpha = 0.4 * clip((mean_idf - 5) / 5, 0, 1)`, so
exact match never weighs more than 40%. Personal data is heavy in proper
nouns, where exact match may deserve more. Nobody has calibrated the
constants on a personal corpus.
