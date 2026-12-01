//! Suggestions: one change at a time your server offers you, from the morning
//! pass (`crate::thread_pass`, agents/plan/thread-agent-plan.md), from a
//! conversation's summary (`crate::sessionize::summaries`), and from a skill
//! that listens to what you say (`crate::tools::heard`).
//!
//! A suggestion does one thing when you accept it: adds a task (`task`),
//! files a record into a thread (`file`), or archives a thread that has gone
//! quiet (`archive`). "Not now" sets it aside. Nothing here changes your data
//! until you accept.
//!
//! Most are about one thread. A task suggestion may be about none: something
//! a skill heard that sounded like a request, with the recording it rests
//! on. Filing and archiving always name a thread.
//!
//! The gate is in this module, not in the prompt. Before a suggestion is
//! stored it must pass every check in [`propose`]:
//!
//! - It names at least one record it rests on. The caller resolves evidence
//!   from real rows, so its text is written by the server, never the model.
//! - Its key is new. The key is built here from the kind, the thread and what
//!   the suggestion is about, and it is unique across every status, so
//!   something you accepted or set aside is never suggested again.
//! - Its thread is open, it has suggestions on, and so does the owner's
//!   Settings switch. With no thread, only the Settings switch applies.
//! - It is the only one made for its thread today. With no thread, it is one
//!   of at most [`MAX_WITHOUT_THREAD_A_DAY`] made today.
//! - A task suggestion does not repeat a task you already have open.
//! - A file suggestion names something that is not already in the thread.
//!
//! An open suggestion withdraws itself once life settles it
//! ([`withdraw_settled`]): you added the task yourself, you filed the record
//! yourself, its thread ended or was deleted, or its moment passed. It leaves
//! the Inbox with no toast and keeps the reason in one sentence
//! (`withdrawn_reason`). A loop checks every few minutes ([`spawn`]).

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::error::{Error, Result};
use crate::ids::generate_id;
use crate::server::AppState;
use crate::types::Timestamp;

/// How often the loop withdraws the suggestions life has settled.
const WITHDRAW_EVERY_SECS: u64 = 5 * 60;

/// The id prefix of a suggestion row.
const PREFIX: &str = "sug";
/// The longest sentence a suggestion may carry. A suggestion is one line.
const MAX_SENTENCE_CHARS: usize = 240;
/// The most evidence lines one suggestion keeps.
pub const MAX_EVIDENCE: usize = 4;
/// The most suggestions with no thread made in one day. A thread's own
/// limit is one a day; these have no thread to count by.
pub const MAX_WITHOUT_THREAD_A_DAY: i64 = 5;

/// What accepting a suggestion does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    File,
    Archive,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::File => "file",
            Kind::Archive => "archive",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "task" => Some(Kind::Task),
            "file" => Some(Kind::File),
            "archive" => Some(Kind::Archive),
            _ => None,
        }
    }
}

/// One record a suggestion rests on: what it is, in the server's words, and
/// where it opens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub text: String,
    pub route: String,
}

/// What accepting does, beyond the kind: the task to add, or the record to
/// file. Empty for `archive`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Payload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_on: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
}

/// A suggestion the pass wants to make. What it is about, which the key is
/// built from, comes from the payload: a task's title, a record's route, or
/// the thread itself for `archive`.
#[derive(Debug, Clone)]
pub struct NewSuggestion {
    pub kind: Kind,
    /// The thread it is about. Only a `task` may have none.
    pub thread_id: Option<String>,
    pub sentence: String,
    pub evidence: Vec<Evidence>,
    pub payload: Payload,
    pub until: Option<DateTime<Utc>>,
}

/// Why the gate turned a suggestion away. Each says what the pass should know
/// in one sentence, because the tool hands it back to the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    NoEvidence,
    EmptySentence,
    MissingTitle,
    MissingRoute,
    ThreadClosed,
    SuggestionsOff,
    Repeat,
    DailyLimit,
    HaveTask,
    AlreadyFiled,
    NeedsThread,
}

impl Refused {
    pub fn reason(&self) -> &'static str {
        match self {
            Refused::NoEvidence => "A suggestion needs at least one record it rests on.",
            Refused::EmptySentence => "A suggestion needs a sentence of one line.",
            Refused::MissingTitle => "A task suggestion needs the task's title.",
            Refused::MissingRoute => "A file suggestion needs the record to file.",
            Refused::ThreadClosed => "That thread is ended or does not exist.",
            Refused::SuggestionsOff => "Suggestions are off for this thread.",
            Refused::Repeat => "This was suggested before. The person already accepted it or set it aside.",
            Refused::DailyLimit => "There has been a suggestion for this today already. No more are made until tomorrow.",
            Refused::HaveTask => "The person already has an open task like this.",
            Refused::AlreadyFiled => "That record is already in the thread.",
            Refused::NeedsThread => "Filing and archiving need a thread. Only a task can be suggested without one.",
        }
    }
}

/// What [`propose`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proposed {
    Made(String),
    Refused(Refused),
}

/// A suggestion as the Inbox lists it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Suggestion {
    pub id: String,
    pub kind: String,
    /// The thread it is about, when it is about one.
    pub thread_id: Option<String>,
    pub thread_name: Option<String>,
    pub sentence: String,
    pub evidence: sqlx::types::Json<Vec<Evidence>>,
    pub payload: sqlx::types::Json<Payload>,
    pub until: Option<Timestamp>,
    pub created_at: Timestamp,
}

/// What accepting made, so the app can open it.
#[derive(Debug, Clone, Serialize)]
pub struct Accepted {
    pub kind: String,
    /// The task that was added, for `task`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub thread_id: Option<String>,
}

/// The key for a suggestion: its kind, its thread, and what it is about,
/// folded so that small differences in wording ("Reply to Maya", "reply to
/// maya.") make the same key.
pub fn key(kind: Kind, thread_id: Option<&str>, about: &str) -> String {
    format!("{}:{}:{}", kind.as_str(), thread_id.unwrap_or_default(), fold(about))
}

/// Lowercase letters and digits, one space between words.
pub(crate) fn fold(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Run the gate and store the suggestion when it passes.
pub async fn propose(pool: &PgPool, new: NewSuggestion) -> Result<Proposed> {
    let sentence = new.sentence.split_whitespace().collect::<Vec<_>>().join(" ");
    if sentence.is_empty() || sentence.chars().count() > MAX_SENTENCE_CHARS {
        return Ok(Proposed::Refused(Refused::EmptySentence));
    }
    if new.evidence.is_empty() {
        return Ok(Proposed::Refused(Refused::NoEvidence));
    }
    let about = match new.kind {
        Kind::Task => match new.payload.title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            Some(title) => title.to_string(),
            None => return Ok(Proposed::Refused(Refused::MissingTitle)),
        },
        Kind::File => match new.payload.route.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
            Some(route) => route.to_string(),
            None => return Ok(Proposed::Refused(Refused::MissingRoute)),
        },
        // One archive suggestion per thread, ever: what it is about is the
        // thread itself.
        Kind::Archive => String::from("thread"),
    };
    let thread_id = new.thread_id.as_deref().map(str::trim).filter(|t| !t.is_empty());
    match thread_id {
        Some(thread_id) => {
            let thread: Option<(String, bool)> =
                sqlx::query_as("SELECT state, is_suggesting FROM app_threads WHERE id = $1 AND deleted_at IS NULL")
                    .bind(thread_id)
                    .fetch_optional(pool)
                    .await?;
            let Some((state, thread_on)) = thread else {
                return Ok(Proposed::Refused(Refused::ThreadClosed));
            };
            if !matches!(state.as_str(), "active" | "background") {
                return Ok(Proposed::Refused(Refused::ThreadClosed));
            }
            if !thread_on {
                return Ok(Proposed::Refused(Refused::SuggestionsOff));
            }
        }
        None if new.kind != Kind::Task => return Ok(Proposed::Refused(Refused::NeedsThread)),
        None => {}
    }
    if !owner_is_suggesting(pool).await? {
        return Ok(Proposed::Refused(Refused::SuggestionsOff));
    }

    let key = key(new.kind, thread_id, &about);
    let seen: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_suggestions WHERE key = $1)")
        .bind(&key)
        .fetch_one(pool)
        .await?;
    if seen {
        return Ok(Proposed::Refused(Refused::Repeat));
    }

    let today_start = local_day_start(pool).await?;
    let at_limit: bool = match thread_id {
        Some(thread_id) => {
            // A filing you took out of a thread (`set_aside_filing`) was never
            // suggested, so it does not count.
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM app_suggestions WHERE thread_id = $1 AND created_at >= $2 \
                 AND NOT payload ? 'taken_out')",
            )
                .bind(thread_id)
                .bind(today_start)
                .fetch_one(pool)
                .await?
        }
        None => {
            let made: i64 =
                sqlx::query_scalar("SELECT count(*) FROM app_suggestions WHERE thread_id IS NULL AND created_at >= $1")
                    .bind(today_start)
                    .fetch_one(pool)
                    .await?;
            made >= MAX_WITHOUT_THREAD_A_DAY
        }
    };
    if at_limit {
        return Ok(Proposed::Refused(Refused::DailyLimit));
    }

    match new.kind {
        Kind::Task => {
            let title = fold(new.payload.title.as_deref().unwrap_or_default());
            let open: Vec<String> = sqlx::query_scalar(
                "SELECT title FROM app_tasks WHERE closed_at IS NULL",
            )
            .fetch_all(pool)
            .await?;
            if open.iter().any(|t| fold(t) == title) {
                return Ok(Proposed::Refused(Refused::HaveTask));
            }
        }
        Kind::File => {
            let filed: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM app_thread_items WHERE thread_id = $1 AND url = $2)",
            )
            .bind(thread_id)
            .bind(new.payload.route.as_deref().unwrap_or_default().trim())
            .fetch_one(pool)
            .await?;
            if filed {
                return Ok(Proposed::Refused(Refused::AlreadyFiled));
            }
        }
        Kind::Archive => {}
    }

    let evidence: Vec<Evidence> = new.evidence.into_iter().take(MAX_EVIDENCE).collect();
    let id = generate_id(PREFIX, &[&key]);
    // The unique key is the last word on a repeat: two passes racing for the
    // same suggestion store it once.
    let stored = sqlx::query(
        "INSERT INTO app_suggestions (id, key, kind, thread_id, sentence, evidence, payload, until)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (key) DO NOTHING",
    )
    .bind(&id)
    .bind(&key)
    .bind(new.kind.as_str())
    .bind(thread_id)
    .bind(&sentence)
    .bind(sqlx::types::Json(&evidence))
    .bind(sqlx::types::Json(&new.payload))
    .bind(new.until)
    .execute(pool)
    .await?;
    if stored.rows_affected() == 0 {
        return Ok(Proposed::Refused(Refused::Repeat));
    }
    Ok(Proposed::Made(id))
}

/// The page a filing names, without the part of it (`?exchange=`): taking
/// one exchange of a conversation out of a thread takes the conversation out.
fn filed_page(route: &str) -> &str {
    let route = route.trim();
    route.split_once('?').map_or(route, |(page, _)| page)
}

/// Remember that you took a filing out of a thread, so neither a `file`
/// suggestion nor a thread set to Adding: Automatic puts it back, for the
/// whole page or any part of it. It is stored as a set-aside `file`
/// suggestion under the key a suggestion to file the page would have, since
/// that key is unique across every status. Its payload says `taken_out`, so
/// it never counts as a suggestion made; when a real suggestion already holds
/// the key, that one is set aside instead and still counts. It follows the
/// session through a merge (`sessionize::carry`).
pub async fn set_aside_filing(conn: &mut sqlx::PgConnection, thread_id: &str, route: &str) -> Result<()> {
    let page = filed_page(route);
    let key = key(Kind::File, Some(thread_id), page);
    sqlx::query(
        "INSERT INTO app_suggestions (id, key, kind, thread_id, sentence, evidence, payload, status, decided_at) \
         VALUES ($1, $2, 'file', $3, 'You took this out of the thread.', \
                 jsonb_build_array(jsonb_build_object('text', 'Taken out of the thread', 'route', $4::text)), \
                 jsonb_build_object('route', $4::text, 'taken_out', true), 'dismissed', now()) \
         ON CONFLICT (key) DO UPDATE SET status = 'dismissed', decided_at = now()",
    )
    .bind(generate_id(PREFIX, &[&key]))
    .bind(&key)
    .bind(thread_id)
    .bind(page)
    .execute(conn)
    .await?;
    Ok(())
}

/// Whether filing any part of `route`'s page into this thread was suggested
/// before, or taken out of it: either way it is not filed again without you.
pub async fn filing_seen(conn: &mut sqlx::PgConnection, thread_id: &str, route: &str) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM app_suggestions WHERE kind = 'file' AND thread_id = $1 \
                        AND (payload->>'route' = $2 OR payload->>'route' LIKE $2 || '?%'))",
    )
    .bind(thread_id)
    .bind(filed_page(route))
    .fetch_one(conn)
    .await?)
}

/// The lock that makes taking a filing out of a thread and the model filing
/// into it take turns, so a filing removed while the model files cannot come
/// back.
pub(crate) async fn lock_filing(conn: &mut sqlx::PgConnection, thread_id: &str) -> Result<()> {
    crate::sessionize::carry::lock(conn, "thread_filing", thread_id).await
}

/// Whether the owner's Settings switch for suggestions is on.
pub async fn owner_is_suggesting(pool: &PgPool) -> Result<bool> {
    let on: Option<bool> = sqlx::query_scalar("SELECT is_suggesting FROM app_assistant_profile LIMIT 1")
        .fetch_optional(pool)
        .await?;
    // absent-ok: a box with no profile row yet has never turned the switch
    // off, and the column's default is on.
    Ok(on.unwrap_or(true))
}

/// The start of today in the owner's zone, as an instant. UTC midnight when
/// no zone is set.
pub(crate) async fn local_day_start(pool: &PgPool) -> Result<DateTime<Utc>> {
    let tz = crate::api::profile::get_timezone(pool)
        .await?
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Tz::UTC);
    let local = Utc::now().with_timezone(&tz).date_naive();
    Ok(local
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| midnight.and_local_timezone(tz).earliest())
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(Utc::now))
}

/// The open suggestions, newest first: still inside their window, and on a
/// thread that is open when they are about one.
pub async fn list_open(pool: &PgPool) -> Result<Vec<Suggestion>> {
    Ok(sqlx::query_as::<_, Suggestion>(
        "SELECT s.id, s.kind, s.thread_id, t.name AS thread_name, s.sentence, s.evidence, s.payload,
                s.until, s.created_at
           FROM app_suggestions s
           LEFT JOIN app_threads t ON t.id = s.thread_id
          WHERE s.status = 'open'
            AND (s.until IS NULL OR s.until > now())
            AND (s.thread_id IS NULL OR (t.deleted_at IS NULL AND t.state IN ('active', 'background')))
          ORDER BY s.created_at DESC",
    )
    .fetch_all(pool)
    .await?)
}

/// The open suggestion with this id, or `NotFound`.
async fn get_open(pool: &PgPool, id: &str) -> Result<Suggestion> {
    sqlx::query_as::<_, Suggestion>(
        "SELECT s.id, s.kind, s.thread_id, t.name AS thread_name, s.sentence, s.evidence, s.payload,
                s.until, s.created_at
           FROM app_suggestions s
           LEFT JOIN app_threads t ON t.id = s.thread_id
          WHERE s.id = $1 AND s.status = 'open'",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::NotFound(format!("No open suggestion {id}")))
}

/// Accept: claim the suggestion, then do what it says. Claiming first is
/// what keeps a double tap, or two devices, from making two tasks: only one
/// claim finds it still open. If the change fails, the suggestion goes back
/// to open, so trying again is safe.
pub async fn accept(pool: &PgPool, id: &str) -> Result<Accepted> {
    let s = get_open(pool, id).await?;
    let kind = Kind::parse(&s.kind).ok_or_else(|| Error::InvalidInput(format!("Unknown kind {}", s.kind)))?;
    let claimed: Option<String> = sqlx::query_scalar(
        "UPDATE app_suggestions SET status = 'accepted', decided_at = now() \
         WHERE id = $1 AND status = 'open' RETURNING id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if claimed.is_none() {
        return Err(Error::NotFound(format!("No open suggestion {id}")));
    }
    match act(pool, &s, kind).await {
        Ok(task_id) => Ok(Accepted { kind: s.kind, task_id, thread_id: s.thread_id }),
        Err(e) => {
            sqlx::query("UPDATE app_suggestions SET status = 'open', decided_at = NULL WHERE id = $1 AND status = 'accepted'")
                .bind(id)
                .execute(pool)
                .await?;
            Err(e)
        }
    }
}

/// Do what an accepted suggestion says. Returns the task it made, if any.
async fn act(pool: &PgPool, s: &Suggestion, kind: Kind) -> Result<Option<String>> {
    let mut task_id = None;
    match kind {
        Kind::Task => {
            let title = s.payload.title.clone().ok_or_else(|| Error::InvalidInput("The suggestion has no title".into()))?;
            let new = crate::api::tasks::NewTask {
                title,
                due_on: s.payload.due_on,
                thread_id: s.thread_id.clone(),
                source_url: s.evidence.first().map(|e| e.route.clone()),
                ..Default::default()
            };
            let made = crate::api::tasks::create_tasks(
                pool,
                vec![new],
                crate::api::tasks::Origin::Assistant,
                &crate::api::tasks::Writer::owner(),
            )
            .await?;
            task_id = made.into_iter().next().map(|t| t.id);
        }
        Kind::File => {
            let url = s.payload.route.clone().ok_or_else(|| Error::InvalidInput("The suggestion has no record".into()))?;
            crate::api::threads::add_thread_item(pool, needs_thread(s)?, crate::api::threads::AddThreadItemRequest { url })
                .await?;
        }
        Kind::Archive => {
            crate::api::threads::archive_thread(pool, needs_thread(s)?, crate::api::threads::Outcome::Archived).await?;
        }
    }
    Ok(task_id)
}

/// The thread a filing or an archiving is about. The gate stores neither
/// without one.
fn needs_thread(s: &Suggestion) -> Result<&str> {
    s.thread_id.as_deref().ok_or_else(|| Error::InvalidInput("The suggestion names no thread".into()))
}

/// Not now: set the suggestion aside. It is never made again.
pub async fn dismiss(pool: &PgPool, id: &str) -> Result<()> {
    get_open(pool, id).await?;
    decide(pool, id, "dismissed").await
}

async fn decide(pool: &PgPool, id: &str, status: &str) -> Result<()> {
    sqlx::query("UPDATE app_suggestions SET status = $2, decided_at = now() WHERE id = $1 AND status = 'open'")
        .bind(id)
        .bind(status)
        .execute(pool)
        .await?;
    Ok(())
}

/// An open suggestion, with what the checks in [`withdraw_settled_at`] need.
#[derive(sqlx::FromRow)]
struct OpenRow {
    id: String,
    kind: String,
    thread_id: Option<String>,
    payload: sqlx::types::Json<Payload>,
    until: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    /// The thread's state, or none when it has no thread or the thread is gone.
    thread_state: Option<String>,
    thread_gone: bool,
}

/// Why an open suggestion no longer applies, in one sentence to you, or
/// `None` while it still does.
fn settled(s: &OpenRow, now: DateTime<Utc>, titles: &[(String, DateTime<Utc>, bool)], filed: bool) -> Option<&'static str> {
    if s.thread_gone {
        return Some("The thread was deleted.");
    }
    let ended = s.thread_id.is_some() && !matches!(s.thread_state.as_deref(), Some("active" | "background"));
    match Kind::parse(&s.kind) {
        Some(Kind::Archive) if ended => return Some("You ended the thread yourself."),
        _ if ended => return Some("The thread ended."),
        Some(Kind::Task) => {
            let title = fold(s.payload.title.as_deref().unwrap_or_default());
            // A task like it that is open now, or that you made after the
            // suggestion and may have finished already.
            if !title.is_empty() && titles.iter().any(|(t, made, open)| fold(t) == title && (*open || *made >= s.created_at)) {
                return Some("You added this task yourself.");
            }
        }
        Some(Kind::File) if filed => return Some("You added this to the thread yourself."),
        _ => {}
    }
    if s.until.is_some_and(|u| u <= now) {
        return Some("Its moment passed.");
    }
    None
}

/// Withdraw every open suggestion that life has settled, and say how many.
pub async fn withdraw_settled(pool: &PgPool) -> Result<u64> {
    withdraw_settled_at(pool, Utc::now()).await
}

pub async fn withdraw_settled_at(pool: &PgPool, now: DateTime<Utc>) -> Result<u64> {
    let open: Vec<OpenRow> = sqlx::query_as(
        "SELECT s.id, s.kind, s.thread_id, s.payload, s.until, s.created_at,
                CASE WHEN t.deleted_at IS NULL THEN t.state END AS thread_state,
                (s.thread_id IS NOT NULL AND (t.id IS NULL OR t.deleted_at IS NOT NULL)) AS thread_gone
           FROM app_suggestions s
           LEFT JOIN app_threads t ON t.id = s.thread_id
          WHERE s.status = 'open'",
    )
    .fetch_all(pool)
    .await?;
    let Some(oldest) = open.iter().map(|s| s.created_at).min() else { return Ok(0) };
    let titles: Vec<(String, DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT title, created_at, closed_at IS NULL FROM app_tasks WHERE closed_at IS NULL OR created_at >= $1",
    )
    .bind(oldest)
    .fetch_all(pool)
    .await?;

    let mut withdrawn = 0;
    for s in &open {
        let filed = match (Kind::parse(&s.kind), s.thread_id.as_deref(), s.payload.route.as_deref()) {
            (Some(Kind::File), Some(thread), Some(route)) => {
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_thread_items WHERE thread_id = $1 AND url = $2)")
                    .bind(thread)
                    .bind(route.trim())
                    .fetch_one(pool)
                    .await?
            }
            _ => false,
        };
        if let Some(reason) = settled(s, now, &titles, filed) {
            withdrawn += sqlx::query(
                "UPDATE app_suggestions SET status = 'withdrawn', decided_at = $3, withdrawn_reason = $2
                  WHERE id = $1 AND status = 'open'",
            )
            .bind(&s.id)
            .bind(reason)
            .bind(now)
            .execute(pool)
            .await?
            .rows_affected();
        }
    }
    Ok(withdrawn)
}

/// Withdraws settled suggestions every few minutes, so one leaves the Inbox
/// soon after life settles it.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(45)).await;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(WITHDRAW_EVERY_SECS));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            match withdraw_settled(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::debug!(n, "suggestions: withdrew settled"),
                Err(e) => tracing::warn!(error = %e, "suggestions: withdrawing settled suggestions failed"),
            }
        }
    });
}

// ── HTTP ────────────────────────────────────────────────────────────────────

/// GET /api/suggestions: the open suggestions the Inbox lists.
pub async fn list_handler(State(state): State<AppState>) -> Response {
    match list_open(state.db.pool()).await {
        Ok(list) => Json(list).into_response(),
        Err(e) => e.into_response(),
    }
}

/// POST /api/suggestions/:id/accept
pub async fn accept_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match accept(state.db.pool(), &id).await {
        Ok(done) => Json(done).into_response(),
        Err(e) => e.into_response(),
    }
}

/// POST /api/suggestions/:id/dismiss
pub async fn dismiss_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match dismiss(state.db.pool(), &id).await {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => e.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn thread(pool: &PgPool, id: &str) {
        sqlx::query("INSERT INTO app_threads (id, name) VALUES ($1, 'Spanish lessons')")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    fn task(thread_id: &str, title: &str) -> NewSuggestion {
        NewSuggestion {
            kind: Kind::Task,
            thread_id: Some(thread_id.into()),
            sentence: format!("{title}?"),
            evidence: vec![Evidence { text: "Email from Maya, Nov 24".into(), route: "/record/communication_email/e1".into() }],
            payload: Payload { title: Some(title.into()), ..Default::default() },
            until: None,
        }
    }

    /// Only a task may be suggested with no thread. Filing and archiving
    /// are about a thread, so the gate stores neither without one.
    #[sqlx::test]
    async fn only_a_task_may_have_no_thread(pool: PgPool) {
        let evidence = vec![Evidence { text: "Recording, 5:40 pm".into(), route: "/record/communication_transcription/tr_1".into() }];
        for kind in [Kind::File, Kind::Archive] {
            let loose = NewSuggestion {
                kind,
                thread_id: None,
                sentence: "File this somewhere.".into(),
                evidence: evidence.clone(),
                payload: Payload { route: Some("/record/communication_transcription/tr_1".into()), ..Default::default() },
                until: None,
            };
            assert_eq!(propose(&pool, loose).await.unwrap(), Proposed::Refused(Refused::NeedsThread));
        }
        let loose = NewSuggestion { thread_id: None, ..task("nb_none", "Bring the charger") };
        assert!(matches!(propose(&pool, loose).await.unwrap(), Proposed::Made(_)));
        assert_eq!(key(Kind::Task, None, "Bring the charger."), "task::bring the charger");

        // The owner's switch turns these off too.
        sqlx::query("UPDATE app_assistant_profile SET is_suggesting = false").execute(&pool).await.unwrap();
        let off = NewSuggestion { thread_id: None, ..task("nb_none", "Water the ferns") };
        assert_eq!(propose(&pool, off).await.unwrap(), Proposed::Refused(Refused::SuggestionsOff));
    }

    #[test]
    fn small_differences_in_wording_make_one_key() {
        assert_eq!(key(Kind::Task, Some("nb_1"), "Reply to Maya."), key(Kind::Task, Some("nb_1"), "reply  to maya"));
        assert_ne!(key(Kind::Task, Some("nb_1"), "Reply to Maya"), key(Kind::File, Some("nb_1"), "Reply to Maya"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_suggestion_set_aside_is_never_made_again(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        let Proposed::Made(id) = propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap() else {
            panic!("the first suggestion passes the gate");
        };
        dismiss(&pool, &id).await.unwrap();
        // A day later the pass tries the same thing in other words.
        sqlx::query("UPDATE app_suggestions SET created_at = now() - interval '2 days'").execute(&pool).await.unwrap();
        let again = propose(&pool, task("nb_sp", "reply to Maya.")).await.unwrap();
        assert_eq!(again, Proposed::Refused(Refused::Repeat));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn one_suggestion_per_thread_per_day(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        assert!(matches!(propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap(), Proposed::Made(_)));
        let second = propose(&pool, task("nb_sp", "Book the next block of lessons")).await.unwrap();
        assert_eq!(second, Proposed::Refused(Refused::DailyLimit));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_gate_refuses_what_it_cannot_stand_behind(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        let mut bare = task("nb_sp", "Reply to Maya");
        bare.evidence.clear();
        assert_eq!(propose(&pool, bare).await.unwrap(), Proposed::Refused(Refused::NoEvidence));

        sqlx::query("UPDATE app_threads SET is_suggesting = false WHERE id = 'nb_sp'").execute(&pool).await.unwrap();
        assert_eq!(propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap(), Proposed::Refused(Refused::SuggestionsOff));
        sqlx::query("UPDATE app_threads SET is_suggesting = true WHERE id = 'nb_sp'").execute(&pool).await.unwrap();

        crate::api::tasks::create_tasks(
            &pool,
            vec![crate::api::tasks::NewTask { title: "Reply to Maya".into(), ..Default::default() }],
            crate::api::tasks::Origin::Owner,
            &crate::api::tasks::Writer::owner(),
        )
        .await
        .unwrap();
        assert_eq!(propose(&pool, task("nb_sp", "reply to maya")).await.unwrap(), Proposed::Refused(Refused::HaveTask));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn accepting_a_task_suggestion_adds_the_task_to_the_thread(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        let Proposed::Made(id) = propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap() else {
            panic!("passes the gate");
        };
        assert_eq!(list_open(&pool).await.unwrap().len(), 1);
        let done = accept(&pool, &id).await.unwrap();
        let task_id = done.task_id.expect("a task was added");
        let (title, thread_id): (String, Option<String>) =
            sqlx::query_as("SELECT title, thread_id FROM app_tasks WHERE id = $1").bind(&task_id).fetch_one(&pool).await.unwrap();
        assert_eq!(title, "Reply to Maya");
        assert_eq!(thread_id.as_deref(), Some("nb_sp"));
        assert!(list_open(&pool).await.unwrap().is_empty());
    }

    /// A suggestion leaves on its own once life settles it, with the reason,
    /// and stays while it still applies.
    #[sqlx::test]
    async fn a_suggestion_withdraws_itself_once_life_settles_it(pool: PgPool) {
        for id in ["nb_task", "nb_file", "nb_end", "nb_wait"] {
            thread(&pool, id).await;
        }
        let made = |p: Proposed| match p {
            Proposed::Made(id) => id,
            other => panic!("passes the gate: {other:?}"),
        };
        let task_id = made(propose(&pool, task("nb_task", "Reply to Maya")).await.unwrap());
        let file_id = made(
            propose(
                &pool,
                NewSuggestion {
                    kind: Kind::File,
                    thread_id: Some("nb_file".into()),
                    sentence: "Add the lease email to this thread?".into(),
                    evidence: vec![Evidence { text: "Email from David Okafor".into(), route: "/record/communication_email/e2".into() }],
                    payload: Payload { route: Some("/record/communication_email/e2".into()), ..Default::default() },
                    until: None,
                },
            )
            .await
            .unwrap(),
        );
        let end_id = made(propose(&pool, task("nb_end", "Book the hall")).await.unwrap());
        let wait_id = made(propose(&pool, task("nb_wait", "Call the plumber")).await.unwrap());

        // Nothing has happened yet: all four stay.
        assert_eq!(withdraw_settled(&pool).await.unwrap(), 0);

        // You add the task yourself, file the email yourself, and end a thread.
        sqlx::query("INSERT INTO app_tasks (id, origin, title, thread_id) VALUES ('task_mine', 'owner', 'reply to Maya.', 'nb_task')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_thread_items (thread_id, url) VALUES ('nb_file', '/record/communication_email/e2')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE app_threads SET state = 'finished', archived_at = now() WHERE id = 'nb_end'")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(withdraw_settled(&pool).await.unwrap(), 3);
        let reasons: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT id, status, withdrawn_reason FROM app_suggestions ORDER BY id").fetch_all(&pool).await.unwrap();
        let of = |id: &str| reasons.iter().find(|r| r.0 == id).map(|r| (r.1.clone(), r.2.clone())).unwrap();
        assert_eq!(of(&task_id), ("withdrawn".into(), Some("You added this task yourself.".into())));
        assert_eq!(of(&file_id), ("withdrawn".into(), Some("You added this to the thread yourself.".into())));
        assert_eq!(of(&end_id), ("withdrawn".into(), Some("The thread ended.".into())));
        assert_eq!(of(&wait_id), ("open".into(), None));
        assert_eq!(list_open(&pool).await.unwrap().len(), 1);

        // Its moment passing withdraws it too.
        sqlx::query("UPDATE app_suggestions SET until = now() - interval '1 hour' WHERE id = $1").bind(&wait_id).execute(&pool).await.unwrap();
        assert_eq!(withdraw_settled(&pool).await.unwrap(), 1);
        assert!(list_open(&pool).await.unwrap().is_empty());
    }
}
