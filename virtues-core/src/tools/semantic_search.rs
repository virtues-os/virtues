//! Semantic search tool
//!
//! Wraps the search engine into a tool callable by the agent.

use sqlx::PgPool;
use std::sync::Arc;

use super::executor::{ToolError, ToolResult};
use crate::search::SemanticSearchEngine;

/// Semantic search tool executor
#[derive(Clone)]
pub struct SemanticSearchTool {
    engine: Arc<SemanticSearchEngine>,
    pool: Arc<PgPool>,
}

impl SemanticSearchTool {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self {
            engine: Arc::new(SemanticSearchEngine::new(pool.clone())),
            pool,
        }
    }

    pub async fn execute(
        &self,
        arguments: serde_json::Value,
        thread_id: Option<&str>,
        scope_mode: crate::search::ScopeMode,
        timezone: Option<&str>,
    ) -> Result<ToolResult, ToolError> {
        // Prefer `queries` (multi-facet recall); fall back to the single `query`
        // for back-compat. Blank phrasings are dropped; cap at 4.
        let mut queries: Vec<String> = arguments
            .get("queries")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if queries.is_empty() {
            if let Some(q) = arguments.get("query").and_then(|v| v.as_str()) {
                let q = q.trim();
                if !q.is_empty() {
                    queries.push(q.to_string());
                }
            }
        }
        if queries.is_empty() {
            return Err(ToolError::InvalidParameters(
                "queries (or query) is required".into(),
            ));
        }
        queries.truncate(4);

        // The tool advertises friendly domain names (email, calendar, document…)
        // that do NOT equal the real ontology names (calendar_event,
        // uploaded_document…). Normalize aliases to real ontology names and
        // DROP anything that resolves to nothing — a hallucinated or unknown
        // domain must degrade to "search everything", never zero the results.
        let domains: Option<Vec<String>> = arguments
            .get("domains")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .flat_map(normalize_domain)
                    .collect::<Vec<String>>()
            })
            .filter(|d| !d.is_empty());

        let date_after = arguments.get("date_after").and_then(|v| v.as_str());
        let date_before = arguments.get("date_before").and_then(|v| v.as_str());
        // Resolved entity IDs (person/place/org) to scope the search to.
        let entities: Option<Vec<String>> = arguments
            .get("entities")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect());
        let num_results = arguments
            .get("num_results")
            .and_then(|v| v.as_i64());
        // Ask for twice as many, so a conversation folded to its two best
        // hits still leaves as many results as were asked for.
        let want = num_results.unwrap_or(10).clamp(1, 50) as usize;

        let opts = crate::search::query::SearchOptions {
            ontologies: domains.unwrap_or_default(),
            date_after: date_after.map(str::to_string),
            date_before: date_before.map(str::to_string),
            entities: entities.unwrap_or_default(),
            thread_id: thread_id.map(str::to_string),
            scope_mode,
            limit: Some((want as i64 * 2).min(50)),
        };
        let mut results = self
            .engine
            .search_multi(&queries, &opts)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Semantic search failed: {}", e)))?;

        // What the wiki says about anything the search names, ahead of the
        // results. Not when the agent asked for particular sources, nor in a
        // chat scoped to a project's materials alone.
        let scoped = !opts.ontologies.is_empty()
            || (thread_id.is_some() && scope_mode == crate::search::ScopeMode::Exclusive);
        let mut from_wiki = Vec::new();
        if !scoped {
            let parse = |d: Option<&str>| d.and_then(crate::search::query::parse_date_filter);
            let range = crate::search::wiki_first::day_range(
                parse(date_after),
                parse(date_before),
                chrono::Utc::now().date_naive(),
            );
            match crate::search::wiki_first::wiki_first(&self.pool, &queries, &opts.entities, range)
                .await
            {
                Ok(lead) => {
                    // An article already above is not repeated below.
                    results.retain(|r| {
                        !(r.ontology == "wiki_article" && lead.page_ids.contains(&r.record_id))
                    });
                    from_wiki = lead.entries;
                }
                // The search still answers; it just loses its lead.
                Err(e) => tracing::warn!(error = %e, "wiki lead failed; returning the search alone"),
            }
        }

        // Document-chunk hits cite the FILE VIEWER at the right page (with a
        // quote snippet for passage landing), not the raw record route — the
        // see agents/record/researcher.md, decisions 3 and 8. One batch lookup
        // for all doc hits.
        let doc_chunk_ids: Vec<String> = results
            .iter()
            .filter(|r| r.ontology == "uploaded_document")
            .map(|r| r.record_id.clone())
            .collect();
        let doc_refs = self
            .engine
            .document_ref_info(&doc_chunk_ids)
            .await
            .unwrap_or_default();

        // Annotation hits cite the viewer at the highlight itself.
        let anno_ids: Vec<String> = results
            .iter()
            .filter(|r| r.ontology == "document_marginalia")
            .map(|r| r.record_id.clone())
            .collect();
        let anno_refs = self
            .engine
            .annotation_ref_info(&anno_ids)
            .await
            .unwrap_or_default();

        // A message hit carries its conversation: the title, the summary and
        // the turns around it, so an answer reads the exchange instead of one
        // stray line. One conversation holds at most two of the results.
        let message_ids: Vec<String> = results
            .iter()
            .filter(|r| r.ontology == "communication_message")
            .map(|r| r.record_id.clone())
            .collect();
        let contexts = crate::api::conversations::around_messages(&self.pool, &message_ids)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Semantic search failed: {}", e)))?;
        let conversation_of = |r: &crate::search::query::SearchResult| match r.ontology.as_str() {
            "communication_message" => contexts.get(&r.record_id).map(|c| c.id.clone()),
            "message_session" | "email_session" | "ai_chat_session" | "audio_session" => Some(r.record_id.clone()),
            _ => None,
        };
        results = collapse(results, conversation_of, CONVERSATION_SLOTS);
        results.truncate(want);
        // An untitled conversation hit is named by its day, as its page is.
        let is_conversation = |o: &str| matches!(o, "message_session" | "email_session" | "ai_chat_session");
        let session_ids: Vec<String> = results
            .iter()
            .filter(|r| is_conversation(&r.ontology))
            .map(|r| r.record_id.clone())
            .collect();
        let mut session_labels: std::collections::HashMap<String, String> =
            crate::api::conversations::labels(&self.pool, &session_ids)
                .await
                .map_err(|e| ToolError::ExecutionFailed(format!("Semantic search failed: {}", e)))?
                .into_iter()
                .collect();
        let browsing_ids: Vec<String> =
            results.iter().filter(|r| r.ontology == "browsing_session").map(|r| r.record_id.clone()).collect();
        session_labels.extend(
            crate::api::browsing::labels(&self.pool, &browsing_ids)
                .await
                .map_err(|e| ToolError::ExecutionFailed(format!("Semantic search failed: {}", e)))?,
        );

        // Each hit's time on the owner's clock, and spelled out with its
        // weekday, so the reply quotes a time instead of converting one.
        let zone = crate::timezone::resolve_timezone(&*self.pool, timezone)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Semantic search failed: {}", e)))?;

        let result_json: Vec<serde_json::Value> = results
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let at = r
                    .timestamp
                    .as_deref()
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|t| t.to_utc());
                let ref_route = if let Some((file_id, _filename, page, quote)) =
                    doc_refs.get(&r.record_id)
                {
                    let mut route = format!("/drive/{file_id}");
                    let mut sep = '?';
                    if let Some(p) = page {
                        route.push_str(&format!("{sep}page={p}"));
                        sep = '&';
                    }
                    if !quote.is_empty() {
                        route.push_str(&format!("{sep}q={}", urlencoding::encode(quote)));
                    }
                    route
                } else if let Some((file_id, page)) = anno_refs.get(&r.record_id) {
                    // hl=<annotation_id> lands on the highlight (D2.4 flashes it).
                    let mut route = format!("/drive/{file_id}");
                    let mut sep = '?';
                    if let Some(p) = page {
                        route.push_str(&format!("{sep}page={p}"));
                        sep = '&';
                    }
                    route.push_str(&format!("{sep}hl={}", r.record_id));
                    route
                } else if is_conversation(&r.ontology) {
                    format!("/conversation/{}", r.record_id)
                } else if r.ontology == "browsing_session" {
                    format!("/browsing/{}", r.record_id)
                } else {
                    format!("/record/{}/{}", r.ontology, r.record_id)
                };
                let title = match r.ontology.as_str() {
                    o if is_conversation(o) || o == "browsing_session" => {
                        session_labels.get(&r.record_id).cloned().or_else(|| r.title.clone())
                    }
                    _ => r.title.clone(),
                };
                let mut hit = serde_json::json!({
                    "ontology": r.ontology,
                    "record_id": r.record_id,
                    // Rank, not "score": the engine min-max normalizes within
                    // the result set, so the old 0–1 number made the top hit of
                    // a garbage pool look identical to the top hit of a great
                    // one ("1.000") — manufactured confidence the model then
                    // cited. Rank claims only what is true: relative order.
                    "rank": i + 1,
                    "title": title,
                    // Transcript previews carry per-chunk speaker numbers on old
                    // rows; flatten them as every other narrator read does.
                    "preview": r.preview.as_deref().map(crate::transcript::flatten_speaker_tags),
                    "author": r.author,
                    "timestamp": at.map(|t| crate::timezone::owner_rfc3339(t, Some(&zone))),
                    "local": at.map(|t| crate::timezone::owner_label(t, Some(&zone))),
                    // Viewable route for this exact source — document chunks
                    // open the file viewer at their page; everything else opens
                    // the raw record in the data viewer. Cite it inline (see
                    // the tool-usage prompt).
                    "ref": ref_route,
                });
                if let Some(c) = contexts.get(&r.record_id).filter(|_| r.ontology == "communication_message") {
                    hit["conversation"] = serde_json::json!({
                        "ref": format!("/conversation/{}", c.id),
                        "title": c.label,
                        "summary": c.summary,
                        "exchange": c.heading,
                        "around": c.around,
                    });
                }
                hit
            })
            .collect();

        let mut body = serde_json::json!({
            "results": result_json,
            "count": results.len(),
            "tip": "Use sql_query with record IDs to get full details for specific results. A message hit carries its conversation for context: cite the message's ref for what was said, and the conversation's ref when you describe the whole conversation."
        });
        // Keys serialize in sorted order, and this one sorts ahead of
        // `results`, so the model reads the wiki first.
        if !from_wiki.is_empty() {
            body["from_your_wiki"] = from_wiki.into();
        }
        Ok(ToolResult::success(body))
    }
}

/// The most results one message conversation may hold.
const CONVERSATION_SLOTS: usize = 2;

/// Keep each result unless `key` puts it in a group that already has `slots`
/// results above it. Order is kept; results with no group are always kept.
fn collapse<T>(results: Vec<T>, key: impl Fn(&T) -> Option<String>, slots: usize) -> Vec<T> {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    results
        .into_iter()
        .filter(|r| match key(r) {
            Some(k) => {
                let n = seen.entry(k).or_insert(0);
                *n += 1;
                *n <= slots
            }
            None => true,
        })
        .collect()
}

/// Map a friendly domain alias to the real ontology name(s) the search filters
/// on (`se.ontology`). Unknown tokens that aren't already a real ontology name
/// map to nothing, so the caller drops them rather than zeroing the search.
fn normalize_domain(raw: &str) -> Vec<String> {
    let d = raw.trim().to_lowercase();
    let mapped: &[&str] = match d.as_str() {
        "document" | "documents" | "doc" | "docs" | "file" | "files" | "pdf" | "paper"
        | "papers" => &["uploaded_document"],
        "highlight" | "highlights" | "annotation" | "annotations" => &["document_marginalia"],
        // Message conversations come with messages; "conversation" stays the
        // assistant's own chats, the word's older meaning here.
        "message" | "messages" | "sms" | "text" | "texts" | "imessage" => {
            &["communication_message", "message_session"]
        }
        "email" | "emails" | "mail" => &["communication_email", "email_session"],
        "browsing" | "web" | "history" | "browser" | "websites" => &["browsing_session"],
        "transcription" | "transcript" | "transcripts" | "audio" | "recording" => {
            &["communication_transcription"]
        }
        "calendar" | "event" | "events" | "meeting" | "meetings" => &["calendar_event"],
        "transaction" | "transactions" | "finance" | "financial" | "purchase" => {
            &["financial_transaction"]
        }
        "chat" | "chats" | "conversation" | "conversations" | "ai_conversation" => {
            &["app_chat", "app_chat_message"]
        }
        "page" | "pages" | "note" | "notes" => &["app_page"],
        // Already a real ontology name → pass through; else it maps to nothing.
        other => {
            if virtues_registry::ontologies::get_ontology(other).is_some() {
                return vec![other.to_string()];
            }
            &[]
        }
    };
    mapped.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::normalize_domain;

    #[test]
    fn friendly_aliases_map_to_real_ontologies() {
        assert_eq!(normalize_domain("document"), vec!["uploaded_document"]);
        assert_eq!(normalize_domain("PDF"), vec!["uploaded_document"]);
        assert_eq!(normalize_domain("highlights"), vec!["document_marginalia"]);
        assert_eq!(normalize_domain("calendar"), vec!["calendar_event"]);
        assert_eq!(
            normalize_domain("chat"),
            vec!["app_chat", "app_chat_message"]
        );
    }

    #[test]
    fn messages_include_their_conversations() {
        assert_eq!(normalize_domain("messages"), vec!["communication_message", "message_session"]);
        assert_eq!(normalize_domain("email"), vec!["communication_email", "email_session"]);
    }

    #[test]
    fn one_conversation_holds_at_most_two_results() {
        let hits = vec![("a", Some("c1")), ("b", Some("c1")), ("c", None), ("d", Some("c1")), ("e", Some("c2"))];
        let kept = super::collapse(hits, |h| h.1.map(str::to_string), 2);
        assert_eq!(kept.iter().map(|h| h.0).collect::<Vec<_>>(), vec!["a", "b", "c", "e"]);
    }

    #[test]
    fn real_ontology_names_pass_through() {
        assert_eq!(normalize_domain("uploaded_document"), vec!["uploaded_document"]);
    }

    #[test]
    fn hallucinated_domains_drop_to_nothing() {
        // The exact failure seen on the box: a made-up ontology name must
        // resolve to nothing (→ caller searches everything, not zero).
        assert!(normalize_domain("data_content_document").is_empty());
        assert!(normalize_domain("nonsense").is_empty());
    }
}
