//! Local content search — the server half of ⌘K.
//!
//! Distinct from the agent's `web_search` tool (Parallel, through the AI
//! gateway), which reaches outside the box. This one only ever returns what the box has already indexed, and is the only
//! search the command palette calls.
//!
//! The palette runs on every keystroke, so this is one phrasing through
//! `recall_and_fuse` — hybrid dense + BM25 with adaptive fusion — and no
//! multi-phrasing fan-out.
//!
//! Objects (a page, a chat, a project — the things you *navigate to*) are not
//! here either: the client already holds those in its stores and matches them
//! locally with zero latency. This endpoint is only the content half, and the
//! palette groups the two rather than interleaving them — their scores are on
//! incomparable scales, and merging them by score is precisely the failure the
//! IR notes call the score-scale schism.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;

use crate::error::{Error, Result};
use crate::search::query::{SearchFilters, SearchResult};
use crate::search::SemanticSearchEngine;

/// Hard ceiling on returned hits. The palette shows a handful; anything past
/// this is scroll nobody reads.
const MAX_LIMIT: i64 = 20;
const DEFAULT_LIMIT: i64 = 8;

/// Shortest query worth embedding. One or two characters match everything and
/// rank nothing, and the embed round-trip isn't free.
const MIN_QUERY_CHARS: usize = 2;

#[derive(Debug, Deserialize)]
pub struct LocalSearchRequest {
    pub q: String,
    pub limit: Option<i64>,
    /// Restrict to these record types. Absent or empty = everything.
    ///
    /// The palette is global by definition, but the wiki's own search box is
    /// not: asking a question from inside the wiki should search the wiki. That
    /// is a scope, not a ranking change — `SearchFilters` already carries the
    /// field; nothing had ever passed it here.
    #[serde(default)]
    // The wire name stays `ontologies`: released apps send it. A request
    // that says `record_types` is read too.
    #[serde(rename = "ontologies", alias = "record_types")]
    pub record_types: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct LocalSearchResponse {
    pub hits: Vec<SearchResult>,
    /// Echoed so a client dropping stale responses doesn't need to track them.
    pub query: String,
}

/// Content hits for a palette query. Returns empty (not an error) for a query
/// too short to be meaningful — the palette asks on every keystroke and an
/// error per character would be noise.
pub async fn search_local(
    pool: &PgPool,
    request: LocalSearchRequest,
) -> Result<LocalSearchResponse> {
    let query = request.q.trim().to_string();
    if query.chars().count() < MIN_QUERY_CHARS {
        return Ok(LocalSearchResponse { hits: Vec::new(), query });
    }

    let limit = request.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let engine = SemanticSearchEngine::new(Arc::new(pool.clone()));

    let embedder = crate::search::embedder::searchable_embedder(pool)
        .await
        .map_err(|e| Error::Other(format!("{e:#}")))?;
    let query_vec = embedder
        .embed_query_async(&query)
        .await
        .map_err(|e| Error::Other(format!("embed query: {e}")))?;
    let query_vector = pgvector::Vector::from(query_vec);
    let terms = crate::search::bm25::tokens(&query);

    // No PROJECT scoping: that is the project's own surface, not this one.
    // Record type scoping is different — it is the caller saying which room they
    // are standing in, and an empty list means the whole house.
    let filters = SearchFilters {
        record_types: request
            .record_types
            .unwrap_or_default()
            .into_iter()
            .filter(|o| !o.trim().is_empty())
            .collect(),
        ..SearchFilters::default()
    };

    let mut hits = engine
        .recall_and_fuse(&query_vector, &terms, &filters, limit)
        .await
        .map_err(|e| Error::Other(format!("recall: {e}")))?;

    // `SearchResult` documents its score as normalized to [0, 1]; that
    // normalization lives in `search_multi`, which this path skips.
    // Without this the endpoint returns raw fused scores while claiming
    // otherwise — harmless for the palette, which ignores score, and a trap
    // for anything that later believes the type's own contract.
    crate::search::query::normalize_scores(&mut hits);

    Ok(LocalSearchResponse { hits, query })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Released apps scope a search with `ontologies`. `record_types` is read
    /// as well, for a client written against the newer word.
    #[test]
    fn a_request_reads_its_scope_under_either_name() {
        let old: LocalSearchRequest =
            serde_json::from_value(serde_json::json!({ "q": "maps", "ontologies": ["wiki_article"] })).unwrap();
        assert_eq!(old.record_types.as_deref(), Some(&["wiki_article".to_string()][..]));
        let new: LocalSearchRequest =
            serde_json::from_value(serde_json::json!({ "q": "maps", "record_types": ["wiki_article"] })).unwrap();
        assert_eq!(new.record_types.as_deref(), Some(&["wiki_article".to_string()][..]));
    }
}
