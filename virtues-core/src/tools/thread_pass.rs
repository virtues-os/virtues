//! `set_thread_status` and `make_suggestion`: the morning pass's two writes
//! (`crate::thread_pass`).
//!
//! Both are system-only and work only inside a pass over the thread the pass
//! is about, which the pass names in `ToolContext::project_id`. Evidence is
//! cited by handle or route and written from real rows by the server; the
//! gate for a suggestion is `api::suggestions::propose`.

use chrono::{NaiveDate, TimeZone};
use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::suggestions::{self, Kind, NewSuggestion, Payload, Proposed};
use crate::thread_pass::{self, StatusWrite};

pub const STATUS_TOOL: &str = "set_thread_status";
pub const SUGGEST_TOOL: &str = "make_suggestion";

/// The longest status the pass may write: three short sentences.
const MAX_STATUS_CHARS: usize = 320;

/// Why a sentence the person will read is refused, or `None` when it may
/// stand. The app's copy uses periods or commas where a dash would go.
fn refuse_dashes(text: &str) -> Option<&'static str> {
    (text.contains('\u{2014}') || text.contains('\u{2013}'))
        .then_some("Use a period or a comma instead of a dash, then call again.")
}

/// The thread this call may write to: the pass's own, and only during a pass.
fn pass_thread(context: &ToolContext) -> Result<&str, ToolResult> {
    match (&context.project_id, &context.chat_id) {
        (Some(id), None) if thread_pass::is_running(id) => Ok(id),
        _ => Err(ToolResult::error("This tool works only inside the morning pass over a thread.")),
    }
}

fn cited(args: &Value) -> Vec<String> {
    args.get("evidence")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub async fn set_status(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let project_id = match pass_thread(context) {
        Ok(id) => id,
        Err(refused) => return refused,
    };
    let text = args.get("status").and_then(Value::as_str).unwrap_or_default();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return ToolResult::error("Pass `status`: one to three sentences.");
    }
    if text.chars().count() > MAX_STATUS_CHARS {
        return ToolResult::error(format!("Keep the status to three short sentences, under {MAX_STATUS_CHARS} characters."));
    }
    if let Some(why) = refuse_dashes(&text) {
        return ToolResult::error(why);
    }
    let evidence = thread_pass::resolve_evidence(pool, project_id, &cited(args)).await;
    let refs: Vec<String> = evidence.into_iter().map(|e| e.route).collect();
    match thread_pass::write_status(pool, project_id, &text, &refs).await {
        Ok(StatusWrite::Written) => ToolResult::success(json!({ "written": true, "cites": refs.len() })),
        Ok(StatusWrite::OwnersWords) => {
            ToolResult::error("The owner wrote this thread's status, so it stays as they wrote it.")
        }
        Err(e) => ToolResult::error(format!("The status could not be saved: {e}")),
    }
}

pub async fn suggest(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let project_id = match pass_thread(context) {
        Ok(id) => id,
        Err(refused) => return refused,
    };
    let Some(kind) = args.get("kind").and_then(Value::as_str).and_then(Kind::parse) else {
        return ToolResult::error("Pass `kind`: task, file or archive.");
    };
    let sentence = args.get("sentence").and_then(Value::as_str).unwrap_or_default().to_string();
    if let Some(why) = refuse_dashes(&sentence) {
        return ToolResult::error(why);
    }
    let cited = cited(args);
    let evidence = thread_pass::resolve_evidence(pool, project_id, &cited).await;
    if evidence.is_empty() {
        return ToolResult::error(
            "None of the evidence resolved to a record. Cite handles from the thread (such as e3) or records as \
             <kind>/<id>, using the id a query returned.",
        );
    }

    let mut payload = Payload::default();
    match kind {
        Kind::Task => {
            payload.title = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            payload.due_on = args.get("due").and_then(Value::as_str).and_then(|d| NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok());
        }
        Kind::File => {
            // The record to file is the first one cited.
            payload.route = evidence.first().map(|e| e.route.clone());
        }
        Kind::Archive => {}
    }
    let until = args
        .get("until")
        .and_then(Value::as_str)
        .and_then(|d| NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok())
        .and_then(|d| d.and_hms_opt(23, 59, 59))
        .and_then(|t| chrono::Utc.from_local_datetime(&t).earliest());

    let new = NewSuggestion { kind, project_id: Some(project_id.to_string()), sentence, evidence, payload, until };
    match suggestions::propose(pool, new).await {
        Ok(Proposed::Made(id)) => ToolResult::success(json!({ "made": true, "id": id })),
        Ok(Proposed::Refused(why)) => ToolResult::error(why.reason()),
        Err(e) => ToolResult::error(format!("The suggestion could not be saved: {e}")),
    }
}
