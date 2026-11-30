//! What you say to your server through a door you open: Siri, the Action
//! Button or Shortcuts (agents/plan/spoken-capture-plan.md, "The door you
//! open").
//!
//! The phone hands over text, with no recording. It becomes your message in
//! that day's chat, and the turn runs here as any chat turn does, with chat's
//! tools and chat's own approvals. Everything said on one day is one chat,
//! so a later request can refer to an earlier one.
//!
//! The reply is one line for the phone to say. It names what was done and
//! never reads an answer aloud: a question's answer waits in the chat.
//!
//! **Sent twice.** A request carries the phone's id for it. The phone sends
//! again when it got no reply, so an id this chat already has starts no
//! second turn.
//!
//! **Nobody watching.** No app follows this turn, so the unattended cap
//! (`live_turn::UNATTENDED_CAP`) is how long it may run.

use std::time::Duration;

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::api::chat::{chat_handler, ChatCancellationState, ChatRequest};
use crate::api::chat_permissions::GhostPermissions;
use crate::api::chats::{ChatMessage, ToolCall};
use crate::api::live_turn::LiveTurns;
use crate::error::Result;
use crate::middleware::auth::AuthUser;
use crate::server::yjs::YjsState;

/// How long the reply waits for the turn when the phone names no time.
const DEFAULT_WAIT: Duration = Duration::from_secs(8);
/// The longest the reply waits. Siri gives an intent about half a minute.
const MAX_WAIT: Duration = Duration::from_secs(25);
/// How long a new request waits for the turn before it in the same chat.
const TURN_BEFORE: Duration = Duration::from_secs(20);
/// The longest request taken. A spoken request is a sentence or two.
const MAX_CHARS: usize = 2_000;
/// How far back a request may say it was spoken. One held on a phone that
/// was out of reach arrives late and still belongs to its own day.
const MAX_AGE_DAYS: i64 = 7;

#[derive(Debug, Deserialize)]
pub struct SaidRequest {
    /// What was said, as Siri wrote it.
    pub text: String,
    /// The phone's id for this request, so one sent twice runs once.
    #[serde(default)]
    pub id: Option<String>,
    /// When it was said, when the phone held it before sending.
    #[serde(default)]
    pub said_at: Option<DateTime<Utc>>,
    /// Seconds to wait for the turn before replying.
    #[serde(default)]
    pub wait_seconds: Option<u64>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SaidReply {
    /// The day's chat the request is in.
    pub chat_id: String,
    /// Whether the turn finished before the reply.
    pub done: bool,
    /// What was done, in one line, when the turn finished.
    pub line: Option<String>,
}

/// POST /api/said
pub async fn said_handler(
    State(pool): State<PgPool>,
    State(yjs_state): State<YjsState>,
    State(cancel_state): State<ChatCancellationState>,
    State(live_turns): State<LiveTurns>,
    State(ghost_permissions): State<GhostPermissions>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Json(said): Json<SaidRequest>,
) -> Response {
    let text = said.text.trim();
    if text.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "Nothing was said.");
    }
    if text.chars().count() > MAX_CHARS {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "That is too long to take as one request.");
    }
    let said_at = spoken_at(said.said_at, Utc::now());
    let timezone = crate::timezone::home_timezone_or_utc(&pool, said_at.date_naive()).await;
    let chat_id = match day_chat(&pool, said_at, &timezone).await {
        Ok(id) => id,
        Err(e) => {
            tracing::error!(error = %e, "could not open the day's chat for a spoken request");
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "Your server could not open today's chat.");
        }
    };

    let id = said.id.as_deref().map(str::trim).filter(|id| !id.is_empty());
    match id {
        Some(id) => match has_message(&pool, id).await {
            Ok(true) => return reply_for(&pool, &live_turns, chat_id, Duration::ZERO).await,
            Ok(false) => {}
            Err(e) => {
                tracing::error!(error = %e, "could not check whether a spoken request was already taken");
                return refuse(StatusCode::INTERNAL_SERVER_ERROR, "Your server could not check that request.");
            }
        },
        None => {}
    }

    // One turn at a time in a chat. A request right behind another waits for
    // that turn; chat refuses it if the turn is still going after that.
    if let Some(turn) = live_turns.get(&chat_id) {
        turn.ended(TURN_BEFORE).await;
    }

    let request = match chat_request(&chat_id, id, text, &timezone) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "could not build the chat turn for a spoken request");
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "Your server could not start that request.");
        }
    };
    let started = chat_handler(
        State(pool.clone()),
        State(yjs_state),
        State(cancel_state),
        State(live_turns.clone()),
        State(ghost_permissions),
        user,
        headers,
        Json(request),
    )
    .await;
    // Chat's own refusals (no model set up, the wallet empty, a turn still
    // going) go back as they are. A turn that started answers 200 and keeps
    // running after this response is dropped.
    if started.status() != StatusCode::OK {
        return started;
    }
    drop(started);

    let wait = said.wait_seconds.map(Duration::from_secs).unwrap_or(DEFAULT_WAIT).min(MAX_WAIT);
    reply_for(&pool, &live_turns, chat_id, wait).await
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

/// Wait for the chat's turn, then say what it did.
async fn reply_for(pool: &PgPool, live_turns: &LiveTurns, chat_id: String, wait: Duration) -> Response {
    if let Some(turn) = live_turns.get(&chat_id) {
        turn.ended(wait).await;
        if !turn.is_done() {
            return Json(SaidReply { chat_id, done: false, line: None }).into_response();
        }
    }
    let line = match crate::api::chats::load_messages(pool, &chat_id).await {
        Ok(messages) => messages.iter().rev().find(|m| m.role == "assistant").map(line_for),
        Err(e) => {
            tracing::warn!(chat_id = %chat_id, error = %e, "could not read the reply to a spoken request");
            None
        }
    };
    Json(SaidReply { chat_id, done: line.is_some(), line }).into_response()
}

/// When a request was said. The phone's time counts when it is in the past
/// and no older than a held request can be; anything else is now.
fn spoken_at(claimed: Option<DateTime<Utc>>, now: DateTime<Utc>) -> DateTime<Utc> {
    match claimed {
        Some(at) if at <= now && now - at <= chrono::Duration::days(MAX_AGE_DAYS) => at,
        _ => now,
    }
}

/// Your day, in your zone, for a moment.
fn local_day(at: DateTime<Utc>, timezone: &str) -> NaiveDate {
    let zone: chrono_tz::Tz = timezone.parse().unwrap_or(chrono_tz::UTC);
    at.with_timezone(&zone).date_naive()
}

/// The id of the chat for a day. One day has one, whoever asks first.
fn day_chat_id(day: NaiveDate) -> String {
    crate::ids::generate_id(crate::ids::CHAT_PREFIX, &["said", &day.to_string()])
}

/// The chat for the day a request was said, made on the day's first request.
/// Its name is the day's, "Said on Tuesday", and chat titling leaves it.
pub async fn day_chat(pool: &PgPool, at: DateTime<Utc>, timezone: &str) -> Result<String> {
    let day = local_day(at, timezone);
    let id = day_chat_id(day);
    sqlx::query(
        "INSERT INTO app_chats (id, title, title_source, message_count) VALUES ($1, $2, 'settled', 0) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(&id)
    .bind(format!("Said on {}", day.format("%A")))
    .execute(pool)
    .await?;
    Ok(id)
}

/// Whether a message with this id is already stored.
pub(crate) async fn has_message(pool: &PgPool, id: &str) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_chat_messages WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await?)
}

/// The chat turn for a spoken request: one user message in the day's chat.
fn chat_request(chat_id: &str, id: Option<&str>, text: &str, timezone: &str) -> serde_json::Result<ChatRequest> {
    serde_json::from_value(serde_json::json!({
        "chatId": chat_id,
        "messageId": id,
        "timezone": timezone,
        "messages": [{ "id": id, "role": "user", "parts": [{ "type": "text", "text": text }] }],
    }))
}

/// What a finished reply did, in one line for the phone to say. It names a
/// change to your tasks, and for anything else says where the answer is. It
/// never carries the reply's own words, because they may be read aloud with
/// other people in the car.
fn line_for(reply: &ChatMessage) -> String {
    let calls = reply.tool_calls.as_deref().unwrap_or_default();
    let added: Vec<String> = calls.iter().filter(|c| c.tool_name == "create_task").flat_map(task_titles).collect();
    match added.as_slice() {
        [] => {}
        [one] => return format!("Added: {one}."),
        many => return format!("Added {} tasks.", many.len()),
    }
    let changed: Vec<(String, bool)> = calls
        .iter()
        .filter(|c| c.tool_name == "update_task")
        .flat_map(|c| task_titles(c).into_iter().map(|t| (t, c.arguments.get("status").and_then(|s| s.as_str()) == Some("done"))))
        .collect();
    match changed.as_slice() {
        [] => "The answer is in Virtues.".to_string(),
        [(title, true)] => format!("Marked done: {title}."),
        [(title, false)] => format!("Changed: {title}."),
        many => format!("Changed {} tasks.", many.len()),
    }
}

/// The titles of the tasks a task tool's call made or changed. A call that
/// failed has none.
fn task_titles(call: &ToolCall) -> Vec<String> {
    let Some(result) = &call.result else { return Vec::new() };
    let data = result.get("data").unwrap_or(result);
    let one = data.get("task").into_iter();
    let many = data.get("tasks").and_then(|t| t.as_array()).into_iter().flatten();
    one.chain(many)
        .filter_map(|t| t.get("title").and_then(|v| v.as_str()))
        .map(|t| t.trim().trim_end_matches('.').to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reply(calls: Vec<ToolCall>) -> ChatMessage {
        ChatMessage {
            id: None,
            role: "assistant".into(),
            content: "Your flight leaves at 9:40.".into(),
            timestamp: crate::types::Timestamp::now(),
            model: None,
            provider: None,
            agent_id: None,
            parts: None,
            tool_calls: Some(calls),
            reasoning: None,
            intent: None,
            subject: None,
            reasoning_details: None,
        }
    }

    fn call(tool: &str, arguments: serde_json::Value, result: Option<serde_json::Value>) -> ToolCall {
        ToolCall { tool_name: tool.into(), tool_call_id: None, arguments, result, timestamp: String::new() }
    }

    /// The line names a change to your tasks and never the reply's words.
    #[test]
    fn the_line_says_what_was_done_and_never_the_answer() {
        assert_eq!(line_for(&reply(vec![])), "The answer is in Virtues.");
        assert_eq!(
            line_for(&reply(vec![call("sql_query", json!({}), Some(json!({ "rows": [] })))])),
            "The answer is in Virtues."
        );

        let added = call("create_task", json!({}), Some(json!({ "tasks": [{ "title": "Call the vet" }] })));
        assert_eq!(line_for(&reply(vec![added])), "Added: Call the vet.");
        let wrapped = call("create_task", json!({}), Some(json!({ "data": { "tasks": [{ "title": "Call the vet." }] } })));
        assert_eq!(line_for(&reply(vec![wrapped])), "Added: Call the vet.");
        let two =
            call("create_task", json!({}), Some(json!({ "tasks": [{ "title": "Call the vet" }, { "title": "Buy stamps" }] })));
        assert_eq!(line_for(&reply(vec![two])), "Added 2 tasks.");

        let done = call("update_task", json!({ "status": "done" }), Some(json!({ "task": { "title": "Call the vet" } })));
        assert_eq!(line_for(&reply(vec![done])), "Marked done: Call the vet.");
        let moved = call("update_task", json!({ "due": "2030-01-04" }), Some(json!({ "task": { "title": "Call the vet" } })));
        assert_eq!(line_for(&reply(vec![moved])), "Changed: Call the vet.");

        // A call that failed did nothing to name.
        let failed = call("create_task", json!({}), None);
        assert_eq!(line_for(&reply(vec![failed])), "The answer is in Virtues.");
    }

    #[test]
    fn a_held_request_keeps_its_own_day_and_a_bad_time_is_now() {
        let now: DateTime<Utc> = "2030-01-04T12:00:00Z".parse().unwrap();
        let held: DateTime<Utc> = "2030-01-03T23:30:00Z".parse().unwrap();
        assert_eq!(spoken_at(Some(held), now), held);
        assert_eq!(spoken_at(None, now), now);
        assert_eq!(spoken_at(Some(now + chrono::Duration::hours(1)), now), now, "not from the future");
        assert_eq!(spoken_at(Some(now - chrono::Duration::days(30)), now), now, "too old to be a held request");

        // 23:30 UTC is still the afternoon of the 3rd in Chicago, and one
        // day has one chat.
        assert_eq!(local_day(held, "America/Chicago"), NaiveDate::from_ymd_opt(2030, 1, 3).unwrap());
        assert_eq!(local_day(now, "not a zone"), NaiveDate::from_ymd_opt(2030, 1, 4).unwrap());
        let day = NaiveDate::from_ymd_opt(2030, 1, 3).unwrap();
        assert_eq!(day_chat_id(day), day_chat_id(day));
        assert_ne!(day_chat_id(day), day_chat_id(day.succ_opt().unwrap()));
    }

    #[test]
    fn a_request_is_one_user_message_in_the_days_chat() {
        let r = chat_request("chat_x", Some("said_1"), "remind me to call the vet", "America/Chicago").unwrap();
        assert_eq!(r.chat_id, "chat_x");
        assert_eq!(r.message_id.as_deref(), Some("said_1"));
        assert_eq!(r.messages.len(), 1);
        assert_eq!((r.messages[0].role.as_str(), r.messages[0].text()), ("user", "remind me to call the vet".to_string()));
        assert!(!r.temporary);
    }

    /// The day's chat is made once, named for the day, and chat titling
    /// leaves the name alone.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_day_has_one_chat_named_for_it(pool: PgPool) {
        let thursday: DateTime<Utc> = "2030-01-03T18:00:00Z".parse().unwrap();
        let first = day_chat(&pool, thursday, "UTC").await.unwrap();
        let again = day_chat(&pool, thursday + chrono::Duration::hours(2), "UTC").await.unwrap();
        assert_eq!(first, again);
        let (title, source): (String, String) =
            sqlx::query_as("SELECT title, title_source FROM app_chats WHERE id = $1").bind(&first).fetch_one(&pool).await.unwrap();
        assert_eq!((title.as_str(), source.as_str()), ("Said on Thursday", "settled"));
        assert_ne!(day_chat(&pool, thursday + chrono::Duration::days(1), "UTC").await.unwrap(), first);
        assert!(!has_message(&pool, "said_1").await.unwrap());
    }
}
