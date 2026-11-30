//! `suggest_task`: something the owner said that sounded like a request,
//! when the skill that heard it is not sure it was one
//! (agents/plan/spoken-capture-plan.md, slice 6).
//!
//! A request that is plainly theirs becomes a task (`create_task`). One the
//! skill is unsure of is offered: a suggestion with no thread, resting on the
//! recording, which the Inbox lists and one tap adds. It goes through the
//! same gate as every suggestion (`api::suggestions::propose`), so it is not
//! made twice, not made for a task they already have, and held to a few a
//! day.
//!
//! The sentence and the evidence are written here from the record, never by
//! the model: it supplies the task's title and day and names the record.
//!
//! System-only: a skill that listens for spoken requests is given it
//! (`applets/spoken-capture`).

use chrono::NaiveDate;
use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::suggestions::{self, Kind, NewSuggestion, Payload, Proposed};

pub const SUGGEST_TOOL: &str = "suggest_task";

/// How long an offered task stays in the Inbox. What was said a week ago is
/// done or forgotten.
const WINDOW_DAYS: i64 = 7;

pub async fn suggest(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(title) = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) else {
        return ToolResult::error("Pass `title`: the task, in their words.");
    };
    let Some(route) = args.get("source").and_then(Value::as_str) else {
        return ToolResult::error("Pass `source`: the record they said it in. A suggestion names what it rests on.");
    };
    let source = match super::tasks::record_source(pool, route).await {
        Ok(route) => route,
        Err(e) => return ToolResult::error(e),
    };
    let due_on = match args.get("due").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()) {
        Some(raw) => match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(day) => Some(day),
            Err(_) => return ToolResult::error(format!("\"{raw}\" is not a day. Pass `due` as 2026-10-23, or leave it out.")),
        },
        None => None,
    };

    let evidence = crate::thread_pass::resolve_evidence(pool, "", std::slice::from_ref(&source)).await;
    let said_at = match super::notes::said_at(pool, &source).await {
        Ok(at) => at,
        Err(e) => return ToolResult::error(e.to_string()),
    };
    let zone = match context.timezone.clone() {
        Some(zone) => zone,
        None => crate::timezone::home_timezone_or_utc(pool, chrono::Utc::now().date_naive()).await,
    };
    let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let sentence = match said_at {
        Some(at) => format!("Heard something like a request at {}: {title}", at.with_timezone(&zone).format("%-I:%M %P")),
        None => format!("Heard something like a request: {title}"),
    };

    let new = NewSuggestion {
        kind: Kind::Task,
        thread_id: None,
        sentence,
        evidence,
        payload: Payload { title: Some(title.to_string()), due_on, route: None },
        until: Some(said_at.unwrap_or_else(chrono::Utc::now) + chrono::Duration::days(WINDOW_DAYS)),
    };
    match suggestions::propose(pool, new).await {
        Ok(Proposed::Made(id)) => ToolResult::success(json!({ "made": true, "id": id })),
        Ok(Proposed::Refused(why)) => ToolResult::error(why.reason()),
        Err(e) => ToolResult::error(format!("The suggestion could not be saved: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn heard(pool: &PgPool, id: &str, text: &str) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, $2, now() - interval '10 minutes', $1, 'stream_ios_microphone', 'ios')",
        )
        .bind(id)
        .bind(text)
        .execute(pool)
        .await
        .unwrap();
    }

    /// A request the skill was unsure of is offered with no thread, resting
    /// on the recording, and accepting it adds the task with that recording
    /// as its source. Every line is invented.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_unsure_request_is_offered_and_one_tap_adds_it(pool: PgPool) {
        heard(&pool, "tr_1", "[Speaker]: remind me to bring the charger tomorrow.").await;
        let ctx = ToolContext { timezone: Some("UTC".into()), ..Default::default() };
        let source = "/record/communication_transcription/tr_1";
        let made = suggest(&pool, &json!({ "title": "Bring the charger", "due": "2030-01-04", "source": source }), &ctx).await;
        assert!(made.success, "{:?}", made.error);

        let open = suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        let s = &open[0];
        assert_eq!((s.kind.as_str(), s.thread_id.as_deref(), s.thread_name.as_deref()), ("task", None, None));
        assert!(s.sentence.starts_with("Heard something like a request at ") && s.sentence.ends_with(": Bring the charger"), "{}", s.sentence);
        assert_eq!(s.evidence.0.iter().map(|e| e.route.as_str()).collect::<Vec<_>>(), [source]);
        assert!(s.until.is_some());

        // The same request is not offered twice, and one they already have
        // as a task is not offered at all.
        let again = suggest(&pool, &json!({ "title": "bring the charger.", "source": source }), &ctx).await;
        assert!(!again.success);

        let done = suggestions::accept(&pool, &s.id).await.unwrap();
        assert_eq!(done.thread_id, None);
        let (title, thread, task_source, due): (String, Option<String>, Option<String>, Option<NaiveDate>) =
            sqlx::query_as("SELECT title, thread_id, source_url, due_on FROM app_tasks WHERE id = $1")
                .bind(done.task_id.as_deref().unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((title.as_str(), thread, task_source.as_deref()), ("Bring the charger", None, Some(source)));
        assert_eq!(due, NaiveDate::from_ymd_opt(2030, 1, 4));
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }

    /// With no thread to count by, a few are made in a day and then no more.
    #[sqlx::test(migrations = "./migrations")]
    async fn only_a_few_are_offered_in_a_day(pool: PgPool) {
        heard(&pool, "tr_1", "A long afternoon of maybes.").await;
        let ctx = ToolContext::default();
        let source = "/record/communication_transcription/tr_1";
        for n in 0..suggestions::MAX_WITHOUT_THREAD_A_DAY {
            let made = suggest(&pool, &json!({ "title": format!("Errand number {n}"), "source": source }), &ctx).await;
            assert!(made.success, "{n}: {:?}", made.error);
        }
        let one_more = suggest(&pool, &json!({ "title": "One errand too many", "source": source }), &ctx).await;
        assert!(!one_more.success);
        assert_eq!(suggestions::list_open(&pool).await.unwrap().len() as i64, suggestions::MAX_WITHOUT_THREAD_A_DAY);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn it_needs_a_title_and_a_real_record(pool: PgPool) {
        let ctx = ToolContext::default();
        assert!(!suggest(&pool, &json!({ "source": "/record/communication_transcription/tr_1" }), &ctx).await.success);
        assert!(!suggest(&pool, &json!({ "title": "Bring the charger" }), &ctx).await.success);
        let made_up = json!({ "title": "Bring the charger", "source": "/record/communication_transcription/tr_none" });
        assert!(!suggest(&pool, &made_up, &ctx).await.success);
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }
}
