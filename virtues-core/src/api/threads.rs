//! Threads: something happening in the person's life that they are following.
//!
//! A thread unfolds and is not settled: raising a round, getting back to the
//! gym, a birthday dinner, health. Some finish and some never do. The person
//! makes it; the server never makes one on its own. Its `state` is active,
//! finished or archived (put away without finishing); `archived_at` says when
//! it ended, finished or archived, and a check keeps the two in step. A
//! fourth state, background (open, out of the way), is out of the app for
//! now: the column still allows it and a request for it is read as active
//! ([`open_state`]). It can sit under a thing
//! (`thing_id`, `crate::api::things`), the noun it is about. One step is a task.
//!
//! A thread gathers chats, pages, files and subjects as URL-native members
//! (`app_thread_items`) and carries an icon, a color and a brief
//! (`instructions`), the sentence that says what belongs in it.
//!
//! Its status (`current_status`, with `current_status_at`) is one to three
//! sentences on where it stands. `current_status_by` says who wrote it, the
//! owner or the server, and `current_status_refs` what it cites. A status the
//! owner wrote is never rewritten by the server.
//!
//! A thread can aim for a day, a week, a month or a season: `target_on` is the
//! first day of that span and `target_span` says which ([`target_start`]).
//! It is a date the owner set, shown as written and never as late.
//!
//! `answers_from` is how far a chat in the thread reaches: 0 is only the
//! thread's items, 1 is everything with no boost, 0.5 (the default) is
//! everything with the thread's items ranked first.
//!
//! A chat lives in at most one thread (`app_chats.thread_id`). Entering a thread
//! weights its members in retrieval; the chat is folded into the thread's
//! corpus. Membership is manual for now. A thread cannot be a member of a
//! thread.
//!
//! `thread_id` here is one of these threads. A message or email conversation
//! is `conversation_id` on `data_communication_message` and
//! `data_communication_email`.
//!
//! Ids keep the `nb_` prefix (`ids::THREAD_PREFIX`) from when threads were
//! notebooks; a thread's ref URL is `/thread/{id}` (`refs::split_ref`).

use crate::error::{Error, Result};
use crate::ids::{generate_id, THREAD_PREFIX};
use crate::types::Timestamp;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::PgPool;

/// Distinguishes a missing field from an explicit `null` for `Option<Option<T>>`:
/// missing → `None` (leave alone), `null` → `Some(None)` (clear), value → set.
/// Without this, serde folds an explicit `null` into `None`, so a field can be
/// set but never cleared — which is why "Remove icon" silently did nothing.
fn deserialize_double_option<'de, D, T>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?))
}

// ============================================================================
// Types
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Thread {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    /// A cover picture's url, as a page has. None is no cover.
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The brief: standing directions the assistant follows in every chat in
    /// this thread. Written by the owner, never by the model.
    pub instructions: Option<String>,
    /// What the thread aims for: the first day of a day, week, month or
    /// season ([`target_start`]). None is no target.
    #[serde(default)]
    pub target_on: Option<NaiveDate>,
    /// One of [`TARGET_SPANS`], set whenever `target_on` is.
    #[serde(default)]
    pub target_span: Option<String>,
    /// What the thread is mainly about: one person, place, organization or
    /// thing, as its ref url. None is no main subject.
    #[serde(default)]
    pub main_subject_url: Option<String>,
    pub sort_order: i32,
    /// When the thread ended: kept, out of the working view. Distinct from
    /// `deleted_at` (the trash): an ended thread is one the owner closed, a
    /// trashed one is one they removed. Ended threads leave the Home panel,
    /// the threads list and the "Add to thread" submenu; their chats and
    /// pages stay filed in them, and the thread reopens from the threads
    /// page.
    pub archived_at: Option<Timestamp>,
    /// `active`, `finished` or `archived`. The last two are set with
    /// `archived_at`.
    pub state: String,
    /// Worked out from `state` for apps older than API version 6, which read
    /// `outcome` and `is_backlog`. `outcome` says `dropped` for an archived
    /// thread, the word those apps know. The API only grows (`crate::api_version`).
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub is_backlog: bool,
    /// The thing it sits under, if any (`wiki_things.id`).
    #[serde(default)]
    pub thing_id: Option<String>,
    /// That thing's name, resolved on read.
    #[serde(default)]
    pub thing_title: Option<String>,
    /// Where it stands, in one to three sentences, and when that was last
    /// written.
    #[serde(default)]
    pub current_status: Option<String>,
    #[serde(default)]
    pub current_status_at: Option<Timestamp>,
    /// Who wrote the status: `you` or `server`.
    #[serde(default)]
    pub current_status_by: Option<String>,
    /// The refs the status cites (`/page/…`, `/chat/…`), in order.
    #[serde(default)]
    pub current_status_refs: serde_json::Value,
    /// How far a chat in this thread reaches, 0 to 1 (see the module doc).
    #[serde(default)]
    pub answers_from: f32,
    /// Suggestions and insights for this thread: the morning pass runs only
    /// when this is on.
    #[serde(default)]
    pub is_suggesting: bool,
    /// When the morning pass last read the thread.
    #[serde(default)]
    pub last_looked_at: Option<Timestamp>,
    /// Adding is automatic: your server also files what it is sure belongs.
    /// False is manual, where only what the owner adds is filed.
    #[serde(default)]
    pub is_adding_automatic: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// List-view summary — adds member and chat counts.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ThreadSummary {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    pub instructions: Option<String>,
    pub sort_order: i32,
    /// Members other than chats. Chats are counted in `chat_count` from the
    /// chat's own `thread_id`, so counting their `/chat/` rows here as well
    /// made every filed chat show up twice on a thread card.
    pub item_count: i64,
    pub chat_count: i64,
    pub archived_at: Option<Timestamp>,
    pub state: String,
    /// Worked out from `state` for apps older than API version 6.
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub is_backlog: bool,
    #[serde(default)]
    pub thing_id: Option<String>,
    #[serde(default)]
    pub thing_title: Option<String>,
    #[serde(default)]
    pub current_status: Option<String>,
    #[serde(default)]
    pub current_status_at: Option<Timestamp>,
    #[serde(default)]
    pub current_status_by: Option<String>,
    #[serde(default)]
    pub is_adding_automatic: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A single URL-native member of a Thread.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ThreadItem {
    pub url: String,
    pub sort_order: i32,
    /// `library` (grounds chat) | `manuscript` (yours to write; excluded from
    /// retrieval so a draft is never cited back at you) | `pin` (nav-only).
    pub role: String,
    pub added_at: Timestamp,
    /// `user` (you filed it), `magnet`, or `model` (the Lite slot filed a
    /// conversation into a thread set to Adding: Automatic).
    pub added_by: String,
    /// Why the model filed it, one line, shown beside it. None for yours.
    pub reason: Option<String>,
    /// What the member is called and what it is, resolved in one batch by
    /// `get_thread` (the same resolver the chat prompt uses). The page used
    /// to ask for each member's name itself, one request per member.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Drive files only: the extraction status, for the page's status column.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Records only: when it happened (`started_at` or `occurred_at`), so the
    /// thread's line puts it on its own day, not the day it was added.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurred_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadDetail {
    #[serde(flatten)]
    pub thread: Thread,
    pub items: Vec<ThreadItem>,
    /// Every live chat filed here, newest conversation first. The page used to
    /// list chats from the session list, which holds only the most recent
    /// chats across the whole box, so a thread's older chats were counted on
    /// its card and missing from its page.
    pub chats: Vec<ThreadChat>,
    /// Its open tasks: the ones whose home it is.
    #[serde(default, skip_deserializing)]
    pub tasks: Vec<crate::api::tasks::Task>,
    /// Open tasks homed elsewhere that are also about this thread.
    #[serde(default, skip_deserializing)]
    pub tasks_also_about: Vec<crate::api::tasks::Task>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ThreadChat {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub message_count: i64,
    pub last_message_at: Timestamp,
    /// When the chat began: its place on the thread's Timeline.
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadListResponse {
    pub threads: Vec<ThreadSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateThreadRequest {
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    /// The thing to start it under, when it is made from a thing's page.
    #[serde(default)]
    pub thing_id: Option<String>,
}

/// How a thread ended. An app from before API version 7 sends `dropped` for
/// archived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Finished,
    #[serde(alias = "dropped")]
    Archived,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Finished => "finished",
            Outcome::Archived => "archived",
        }
    }
}

/// The four values of `app_threads.state`.
pub const STATES: [&str; 4] = ["active", "background", "finished", "archived"];

/// The state a request for `state` gives a thread. Background is out of the
/// app for now, so an app that still asks for it gets an active thread.
fn open_state(state: String) -> String {
    if state == "background" { "active".to_string() } else { state }
}

/// The four values of `app_threads.target_span`.
pub const TARGET_SPANS: [&str; 4] = ["day", "week", "month", "season"];

/// The first day of the span that holds `day`: the day itself, its week's
/// Monday, the first of its month, or the first of its season. Seasons start
/// on the first of March, June, September and December, so January and
/// February belong to the season that began the December before. Which name
/// a season has depends on the hemisphere, so the app names it and the server
/// stores only where it starts.
pub fn target_start(day: NaiveDate, span: &str) -> NaiveDate {
    let first_of = |year: i32, month: u32| NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(day);
    match span {
        "week" => day - chrono::Duration::days(i64::from(day.weekday().num_days_from_monday())),
        "month" => first_of(day.year(), day.month()),
        "season" => match day.month() {
            1 | 2 => first_of(day.year() - 1, 12),
            m => first_of(day.year(), m - m % 3),
        },
        _ => day,
    }
}

/// A target in the words a model reads: "April 18, 2027", "the week of April
/// 12, 2027", "April 2027", "March to May 2027". A season is given by its
/// months, since its name depends on the hemisphere. `on` is the span's first
/// day, as stored.
pub fn target_words(on: NaiveDate, span: &str) -> String {
    match span {
        "week" => format!("the week of {}", on.format("%B %-d, %Y")),
        "month" => on.format("%B %Y").to_string(),
        "season" => {
            let last = on.checked_add_months(chrono::Months::new(2)).unwrap_or(on);
            if last.year() == on.year() {
                format!("{} to {}", on.format("%B"), last.format("%B %Y"))
            } else {
                format!("{} to {}", on.format("%B %Y"), last.format("%B %Y"))
            }
        }
        _ => on.format("%B %-d, %Y").to_string(),
    }
}

/// Update a Thread. `Option<Option<T>>` fields are tri-state: absent = leave,
/// `Some(None)` = clear, `Some(Some(v))` = set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateThreadRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub icon: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub accent_color: Option<Option<String>>,
    /// The cover picture. `null` removes it.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub cover_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub instructions: Option<Option<String>>,
    /// A day inside the span the thread aims for; it is stored as the span's
    /// first day. `null` removes the target. Sent without `target_span` it
    /// keeps the span the thread has, or is a day.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub target_on: Option<Option<NaiveDate>>,
    /// One of [`TARGET_SPANS`]. Sent alone it widens or narrows the target
    /// the thread already has, and does nothing to a thread without one.
    pub target_span: Option<String>,
    /// The main subject's ref url (`/person/<id>`, `/place/`, `/org/`,
    /// `/thing/`). `null` takes it away.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub main_subject_url: Option<Option<String>>,
    pub sort_order: Option<i32>,
    /// The thing this thread sits under. `null` takes it out from under one.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub thing_id: Option<Option<String>>,
    /// Where it stands, as the owner writes it. `null` or blank clears it.
    /// Writing it here marks it as the owner's and clears its refs.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub current_status: Option<Option<String>>,
    /// One of [`STATES`]. Moving to finished or archived stamps `archived_at`
    /// (kept if it was already ended); moving back to active clears it.
    /// `background` is read as active ([`open_state`]).
    pub state: Option<String>,
    /// What apps older than API version 6 send in place of `state`. Either
    /// value makes an open thread active, since background is out for now.
    /// Ignored on an ended thread and when `state` is given.
    pub is_backlog: Option<bool>,
    pub is_adding_automatic: Option<bool>,
    pub answers_from: Option<f32>,
    pub is_suggesting: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddThreadItemRequest {
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderThreadItemsRequest {
    pub urls: Vec<String>,
}

/// The owner's order of threads, most significant first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderThreadsRequest {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetThreadItemRoleRequest {
    pub url: String,
    /// `library` | `manuscript` | `pin`.
    pub role: String,
}

/// One entity referenced across a thread's members.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadGraphNode {
    /// Ref URL for the entity, e.g. `/person/pe_abc` — also the node's identity.
    pub url: String,
    pub entity_type: String,
    pub name: String,
    /// Member urls that reference this entity. Drives click-to-filter.
    pub item_urls: Vec<String>,
}

/// Two entities that appear together in at least one member.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadGraphEdge {
    pub source: String,
    pub target: String,
    pub weight: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadGraph {
    pub nodes: Vec<ThreadGraphNode>,
    pub edges: Vec<ThreadGraphEdge>,
}

// ============================================================================
// Thread CRUD
// ============================================================================

/// A thread row as [`Thread`] reads it, from `app_threads` unaliased. The
/// thing's name is resolved here so no reader needs a second query to say
/// what a thread sits under.
const THREAD_COLUMNS: &str = "id, name, icon, accent_color, cover_url, instructions, \
     target_on, target_span, main_subject_url, sort_order, \
     archived_at, state, \
     CASE state WHEN 'finished' THEN 'finished' WHEN 'archived' THEN 'dropped' END AS outcome, \
     (state = 'background') AS is_backlog, thing_id, \
     (SELECT t.title FROM wiki_things t WHERE t.id = app_threads.thing_id) AS thing_title, \
     current_status, current_status_at, current_status_by, current_status_refs, \
     answers_from, is_suggesting, last_looked_at, is_adding_automatic, \
     created_at, updated_at";

/// List Threads, most-recently-active first, with member and chat counts.
/// Open ones only unless `include_archived` — the threads page asks for both
/// and folds the ended ones; every other reader (Home panel, ⌘K, the
/// "Add to thread" submenu) wants the working set.
///
/// A trashed member keeps its membership row so a restore is whole (see
/// `api::trash`), which is why the counts and `get_thread`'s member list
/// filter members through their own table's `deleted_at` rather than trusting
/// the row's existence.
///
/// `member` narrows the list to the threads that hold that url — a page
/// asking which threads it is in. A page can be in several, unlike a chat.
pub async fn list_threads(
    pool: &PgPool,
    include_archived: bool,
    member: Option<&str>,
) -> Result<ThreadListResponse> {
    let threads = sqlx::query_as::<_, ThreadSummary>(
        r#"
        SELECT
            s.id, s.name, s.icon, s.accent_color,
            s.instructions, s.sort_order, s.archived_at, s.state,
            CASE s.state WHEN 'finished' THEN 'finished' WHEN 'archived' THEN 'dropped' END AS outcome,
            (s.state = 'background') AS is_backlog, s.thing_id,
            (SELECT t.title FROM wiki_things t WHERE t.id = s.thing_id) AS thing_title,
            COALESCE((SELECT COUNT(*) FROM app_thread_items
                      WHERE thread_id = s.id
              AND url NOT LIKE '/chat/%'
              AND NOT EXISTS (SELECT 1 FROM app_pages p WHERE url = '/page/' || p.id AND p.deleted_at IS NOT NULL)), 0) AS item_count,
            COALESCE((SELECT COUNT(*) FROM app_chats
                      WHERE thread_id = s.id AND deleted_at IS NULL), 0) AS chat_count,
            s.current_status, s.current_status_at, s.current_status_by,
            s.is_adding_automatic, s.created_at, s.updated_at
        FROM app_threads s
        WHERE s.deleted_at IS NULL AND ($1 OR s.archived_at IS NULL)
          AND ($2::text IS NULL OR EXISTS (
              SELECT 1 FROM app_thread_items i WHERE i.thread_id = s.id AND i.url = $2
          ))
        ORDER BY s.sort_order ASC, s.updated_at DESC
        "#,
    )
    .bind(include_archived)
    .bind(member)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list threads: {}", e)))?;

    Ok(ThreadListResponse { threads })
}

/// Get a single Thread with its ordered members.
pub async fn get_thread(pool: &PgPool, id: &str) -> Result<ThreadDetail> {
    let thread = sqlx::query_as::<_, Thread>(&format!(
        "SELECT {THREAD_COLUMNS} FROM app_threads WHERE id = $1 AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get thread: {}", e)))?
    .ok_or_else(|| Error::NotFound(format!("Thread not found: {}", id)))?;

    let mut items = sqlx::query_as::<_, ThreadItem>(
        r#"
        SELECT url, sort_order, role, added_at, added_by, reason
        FROM app_thread_items
        WHERE thread_id = $1
              AND NOT EXISTS (SELECT 1 FROM app_pages p WHERE url = '/page/' || p.id AND p.deleted_at IS NOT NULL)
              AND NOT EXISTS (SELECT 1 FROM app_chats c WHERE url = '/chat/' || c.id AND c.deleted_at IS NOT NULL)
        ORDER BY sort_order ASC, added_at ASC
        "#,
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get thread items: {}", e)))?;

    name_items(pool, &mut items).await?;

    let chats = sqlx::query_as::<_, ThreadChat>(
        r#"
        SELECT id, title, icon, message_count::bigint AS message_count,
               COALESCE(
                   (SELECT MAX(m.created_at) FROM app_chat_messages m WHERE m.chat_id = c.id),
                   c.created_at
               ) AS last_message_at,
               c.created_at
        FROM app_chats c
        WHERE thread_id = $1 AND deleted_at IS NULL
        ORDER BY last_message_at DESC
        "#,
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get thread chats: {}", e)))?;

    let (tasks, tasks_also_about) =
        crate::api::tasks::open_tasks_about(pool, crate::api::tasks::Subject::Thread, id).await?;

    Ok(ThreadDetail { thread, items, chats, tasks, tasks_also_about })
}

/// Create a new Thread.
pub async fn create_thread(pool: &PgPool, req: CreateThreadRequest) -> Result<Thread> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(Error::InvalidInput("Thread name cannot be empty".into()));
    }

    if let Some(thing_id) = &req.thing_id {
        crate::api::things::get_thing(pool, thing_id).await?;
    }

    let timestamp = chrono::Utc::now().to_rfc3339();
    let id = generate_id(THREAD_PREFIX, &[name, &timestamp]);

    let thread = sqlx::query_as::<_, Thread>(&format!(
        "INSERT INTO app_threads (id, name, icon, accent_color, thing_id) \
         VALUES ($1, $2, $3, $4, $5) \
         RETURNING {THREAD_COLUMNS}"
    ))
    .bind(&id)
    .bind(name)
    .bind(&req.icon)
    .bind(&req.accent_color)
    .bind(&req.thing_id)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to create thread: {}", e)))?;

    Ok(thread)
}

/// Update a Thread. Only provided fields change.
pub async fn update_thread(pool: &PgPool, id: &str, req: UpdateThreadRequest) -> Result<Thread> {
    let existing = sqlx::query_as::<_, Thread>(&format!(
        "SELECT {THREAD_COLUMNS} FROM app_threads WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get thread: {}", e)))?
    .ok_or_else(|| Error::NotFound(format!("Thread not found: {}", id)))?;

    let name = req.name.as_deref().unwrap_or(&existing.name).trim().to_string();
    if name.is_empty() {
        return Err(Error::InvalidInput("Thread name cannot be empty".into()));
    }

    let icon = match req.icon {
        Some(val) => val,
        None => existing.icon,
    };
    let accent_color = match req.accent_color {
        Some(val) => val,
        None => existing.accent_color,
    };
    let cover_url = match req.cover_url {
        Some(val) => val.filter(|u| !u.trim().is_empty()),
        None => existing.cover_url,
    };
    let sort_order = req.sort_order.unwrap_or(existing.sort_order);
    let instructions = match req.instructions {
        Some(val) => val,
        None => existing.instructions,
    };
    let thing_id = match req.thing_id {
        Some(val) => val.filter(|t| !t.is_empty()),
        None => existing.thing_id.clone(),
    };
    if let Some(thing_id) = thing_id.as_ref().filter(|t| existing.thing_id.as_ref() != Some(*t)) {
        crate::api::things::get_thing(pool, thing_id).await?;
    }
    let state = match (req.state, req.is_backlog) {
        (Some(state), _) => state,
        (None, Some(_)) if existing.archived_at.is_none() => "active".to_string(),
        _ => existing.state.clone(),
    };
    if !STATES.contains(&state.as_str()) {
        return Err(Error::InvalidInput(format!("A thread's state is one of {}", STATES.join(", "))));
    }
    let state = open_state(state);
    let answers_from = req.answers_from.unwrap_or(existing.answers_from);
    if !(0.0..=1.0).contains(&answers_from) {
        return Err(Error::InvalidInput("answers_from runs from 0 to 1".into()));
    }
    let status = match req.current_status {
        Some(value) => Some(value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())),
        None => None,
    };
    if let Some(span) = req.target_span.as_deref().filter(|s| !TARGET_SPANS.contains(s)) {
        return Err(Error::InvalidInput(format!(
            "A target is one of {}, not {span}",
            TARGET_SPANS.join(", ")
        )));
    }
    let main_subject_url = match req.main_subject_url {
        Some(Some(url)) => {
            let url = url.trim().to_string();
            if !ENTITY_PREFIXES.iter().any(|p| url.starts_with(p) && url.len() > p.len()) {
                return Err(Error::InvalidInput(
                    "A thread's main subject is a person, place, organization or thing".into(),
                ));
            }
            Some(url)
        }
        Some(None) => None,
        None => existing.main_subject_url.clone(),
    };
    let target_day = match req.target_on {
        Some(day) => day,
        None => existing.target_on,
    };
    let target = target_day.map(|day| {
        let span = req.target_span.or(existing.target_span).unwrap_or_else(|| "day".to_string());
        (target_start(day, &span), span)
    });

    let thread = sqlx::query_as::<_, Thread>(&format!(
        "UPDATE app_threads \
         SET name = $2, icon = $3, accent_color = $4, sort_order = $5, \
             instructions = $6, thing_id = $7, is_adding_automatic = $9, \
             state = $8, \
             archived_at = CASE WHEN $8 IN ('finished', 'archived') THEN COALESCE(archived_at, now()) \
                                ELSE NULL END, \
             answers_from = $11, is_suggesting = $12, cover_url = $14, \
             target_on = $15, target_span = $16, main_subject_url = $17, \
             current_status = CASE WHEN $13 THEN $10 ELSE current_status END, \
             current_status_at = CASE WHEN $13 AND current_status IS DISTINCT FROM $10 THEN now() \
                                      ELSE current_status_at END, \
             current_status_by = CASE WHEN $13 AND current_status IS DISTINCT FROM $10 \
                                      THEN CASE WHEN $10 IS NULL THEN NULL ELSE 'you' END \
                                      ELSE current_status_by END, \
             current_status_refs = CASE WHEN $13 AND current_status IS DISTINCT FROM $10 \
                                        THEN '[]'::jsonb ELSE current_status_refs END \
         WHERE id = $1 \
         RETURNING {THREAD_COLUMNS}"
    ))
    .bind(id)
    .bind(&name)
    .bind(&icon)
    .bind(&accent_color)
    .bind(sort_order)
    .bind(&instructions)
    .bind(&thing_id)
    .bind(&state)
    .bind(req.is_adding_automatic.unwrap_or(existing.is_adding_automatic))
    .bind(status.clone().flatten())
    .bind(answers_from)
    .bind(req.is_suggesting.unwrap_or(existing.is_suggesting))
    .bind(status.is_some())
    .bind(&cover_url)
    .bind(target.as_ref().map(|(day, _)| *day))
    .bind(target.as_ref().map(|(_, span)| span.as_str()))
    .bind(&main_subject_url)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to update thread: {}", e)))?;

    Ok(thread)
}

/// End a thread as finished or archived: it leaves the working surfaces and
/// keeps everything. Ending an ended thread again changes only how it ended
/// and keeps the day it ended, so "finished" can be corrected to "archived"
/// without reopening it.
pub async fn archive_thread(pool: &PgPool, id: &str, outcome: Outcome) -> Result<()> {
    let hit: Option<String> = sqlx::query_scalar(
        "UPDATE app_threads SET archived_at = COALESCE(archived_at, now()), state = $2 \
         WHERE id = $1 AND deleted_at IS NULL RETURNING id",
    )
    .bind(id)
    .bind(outcome.as_str())
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to end thread {id}: {e}")))?;
    hit.map(|_| ()).ok_or_else(|| Error::NotFound(format!("Thread not found: {id}")))
}

/// Reopen an ended thread.
pub async fn unarchive_thread(pool: &PgPool, id: &str) -> Result<()> {
    let hit: Option<String> = sqlx::query_scalar(
        "UPDATE app_threads SET archived_at = NULL, state = 'active' \
         WHERE id = $1 AND deleted_at IS NULL RETURNING id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to reopen thread {id}: {e}")))?;
    hit.map(|_| ()).ok_or_else(|| Error::NotFound(format!("Thread not found: {id}")))
}

/// Delete a Thread — into the trash. Members and the chats' `thread_id`
/// stay on the row so a restore brings the thread back whole; the FK
/// cascade and SET NULL only fire on `trash::purge`, the hard delete the
/// trash and the sweeper reach after `TRASH_RETENTION_DAYS`.
pub async fn delete_thread(pool: &PgPool, id: &str) -> Result<()> {
    crate::api::trash::trash(pool, crate::api::trash::TrashKind::Thread, id).await
}

/// Touch a Thread's updated_at to reflect activity.
pub async fn touch_thread(pool: &PgPool, id: &str) -> Result<()> {
    sqlx::query(r#"UPDATE app_threads SET updated_at = now() WHERE id = $1"#)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to touch thread: {}", e)))?;
    Ok(())
}

// ============================================================================
// Membership
// ============================================================================

/// Add a member URL to a Thread. Idempotent on (thread_id, url).
/// File a conversation (or one exchange of it) into a thread as the Lite slot
/// read it: `added_by = 'model'`, with the model's one-line reason. Only into
/// an active thread set to Adding: Automatic, and never over something
/// already there, yours or the model's. Returns whether it was filed.
pub async fn file_by_model(pool: &PgPool, thread_id: &str, url: &str, reason: &str) -> Result<bool> {
    let mut tx = pool.begin().await?;
    crate::api::suggestions::lock_filing(&mut tx, thread_id).await?;
    // You took it out of this thread before, or a suggestion to file it was
    // already made: the model does not put it back.
    if crate::api::suggestions::filing_seen(&mut tx, thread_id, url).await? {
        return Ok(false);
    }
    let filed = sqlx::query(
        "INSERT INTO app_thread_items (thread_id, url, sort_order, role, added_by, reason) \
         SELECT t.id, $2, (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_thread_items WHERE thread_id = t.id), \
                'library', 'model', $3 \
         FROM app_threads t \
         WHERE t.id = $1 AND t.is_adding_automatic AND t.deleted_at IS NULL AND t.archived_at IS NULL \
         ON CONFLICT (thread_id, url) DO NOTHING",
    )
    .bind(thread_id)
    .bind(url)
    .bind(reason)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if filed.rows_affected() == 0 {
        return Ok(false);
    }
    if let Err(e) = touch_thread(pool, thread_id).await {
        tracing::warn!(thread = %thread_id, error = %e, "could not mark the thread as changed");
    }
    Ok(true)
}

pub async fn add_thread_item(pool: &PgPool, thread_id: &str, req: AddThreadItemRequest) -> Result<ThreadItem> {
    let url = req.url.trim();
    if url.is_empty() {
        return Err(Error::InvalidInput("Member url cannot be empty".into()));
    }

    // A thread cannot be a member of a thread. A nested one would be a cycle
    // in scope resolution, and this keeps those rows from being written.
    if url.starts_with("/thread/") {
        return Err(Error::InvalidInput(
            "You can't put a thread inside another thread.".into(),
        ));
    }

    let found: Option<Option<Timestamp>> = sqlx::query_scalar(
        r#"SELECT archived_at FROM app_threads WHERE id = $1 AND deleted_at IS NULL"#,
    )
    .bind(thread_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to verify thread: {}", e)))?;
    let Some(archived_at) = found else {
        return Err(Error::NotFound(format!("Thread not found: {}", thread_id)));
    };
    // An ended thread does not take new members; reopen it first.
    if archived_at.is_some() {
        return Err(Error::InvalidInput("this thread has ended".into()));
    }

    // A chat is filed by its own `thread_id`, not by a member row: the
    // thread view lists chats from the session list and ignores `/chat/`
    // member rows, so a bare row here was an add that did nothing (VIR-359).
    // Bind the chat; the insert below then keeps the membership row in step.
    if let Some(chat_id) = url.strip_prefix("/chat/") {
        refuse_reserved_chat(chat_id)?;
        set_chat_thread(pool, chat_id, Some(thread_id)).await?;
    }

    // role='library' = grounds chat, which is what membership means. (The old
    // nav-only 'pin' role for a nested notebook is gone with nesting itself;
    // 'pin' survives only as a role the user can set explicitly.)
    let item = sqlx::query_as::<_, ThreadItem>(
        r#"
        INSERT INTO app_thread_items (thread_id, url, sort_order, role)
        VALUES (
            $1, $2,
            (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_thread_items WHERE thread_id = $1),
            'library'
        )
        -- Re-adding an existing member upgrades a legacy nav-only 'pin' to
        -- 'library', but must not demote a 'manuscript' back to source material.
        ON CONFLICT (thread_id, url) DO UPDATE SET
            role = CASE
                WHEN app_thread_items.role = 'pin' THEN 'library'
                ELSE app_thread_items.role
            END
        RETURNING url, sort_order, role, added_at, added_by, reason
        "#,
    )
    .bind(thread_id)
    .bind(url)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to add thread item: {}", e)))?;

    // A link is saved as a bookmark too, so it is fetched and indexed and a
    // chat in the thread can search it (`search::query::resolve_project_scope`).
    // The link is filed either way; a bookmark that fails is logged.
    if url.starts_with("https://") || url.starts_with("http://") {
        let req = crate::api::bookmarks::SaveBookmarkRequest { url: url.to_string(), note: None, tags: None };
        if let Err(e) = crate::api::bookmarks::save_bookmark(pool, req).await {
            tracing::warn!(thread = %thread_id, error = %e, "a link filed in a thread could not be saved as a bookmark");
        }
    }

    // The item is filed; a thread whose last-changed time did not move is
    // logged rather than turned into a failed add.
    if let Err(e) = touch_thread(pool, thread_id).await {
        tracing::warn!(thread = %thread_id, error = %e, "could not mark the thread as changed");
    }
    // The app puts this answer straight into the thread it is showing, so it
    // carries the item's name and kind as the thread's own read does.
    let mut named = [item];
    name_items(pool, &mut named).await?;
    let [item] = named;
    Ok(item)
}

/// Fill in what each item is called, what kind of thing it is, a file's
/// extraction status and a record's time, in one batch
/// (`refs::resolve_refs`). Every answer that carries items goes through
/// this, so an item is never shown by its kind alone.
async fn name_items(pool: &PgPool, items: &mut [ThreadItem]) -> Result<()> {
    let urls: Vec<String> = items.iter().map(|i| i.url.clone()).collect();
    let mut resolved = crate::api::refs::resolve_refs(pool, &urls).await;
    let record_keys: Vec<(String, String)> =
        urls.iter().filter_map(|u| crate::api::record_refs::record_table(u)).collect();
    let record_times = crate::api::record_refs::record_facts(pool, &record_keys).await?;
    for item in items.iter_mut() {
        if let Some(at) = crate::api::record_refs::record_table(&item.url)
            .and_then(|key| record_times.get(&key))
            .and_then(|facts| facts.at)
        {
            item.occurred_at = Some(Timestamp::from(at));
        }
        if let Some(r) = resolved.remove(&item.url) {
            item.title = Some(r.title);
            item.kind = Some(r.kind);
            item.status = r.status;
        }
    }
    Ok(())
}

/// Setup and the interview are rooms of their own, and the interview is the
/// most private text on the box: neither is ever filed, so a thread's brief
/// and members can't reach them and their words can't reach a thread.
fn refuse_reserved_chat(chat_id: &str) -> Result<()> {
    if chat_id == crate::api::getting_started::GETTING_STARTED_CHAT_ID
        || chat_id == crate::api::narrative_draft::INTERVIEW_CHAT_ID
    {
        return Err(Error::InvalidInput(
            "You can't file Setup or the interview in a thread.".into(),
        ));
    }
    Ok(())
}

/// Remove a member URL from a Thread.
pub async fn remove_thread_item(pool: &PgPool, thread_id: &str, url: &str) -> Result<()> {
    // The mirror of the add: a chat leaves by its `thread_id`, which is what
    // the thread view lists it by. Deleting only the row left the chat
    // filed, so "Remove from thread" on a chat did nothing you could see.
    // Guarded on this thread so a stale remove cannot unfile a chat that has
    // since moved elsewhere.
    if let Some(chat_id) = url.strip_prefix("/chat/") {
        sqlx::query(r#"UPDATE app_chats SET thread_id = NULL WHERE id = $1 AND thread_id = $2"#)
            .bind(chat_id)
            .bind(thread_id)
            .execute(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to detach chat from thread: {}", e)))?;
    }

    // Removing and setting aside commit together, under the lock the model's
    // filing takes.
    let mut tx = pool.begin().await?;
    crate::api::suggestions::lock_filing(&mut tx, thread_id).await?;
    let removed: Option<String> =
        sqlx::query_scalar(r#"DELETE FROM app_thread_items WHERE thread_id = $1 AND url = $2 RETURNING added_by"#)
            .bind(thread_id)
            .bind(url)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| Error::Database(format!("Failed to remove thread item: {}", e)))?;

    let Some(added_by) = removed else {
        return Err(Error::NotFound(format!(
            "Member not found in thread: {} / {}",
            thread_id, url
        )));
    };
    // A conversation the model filed is titled again after a re-cut, and that
    // call would file it here again. Setting the filing aside stops it.
    if added_by == "model" {
        crate::api::suggestions::set_aside_filing(&mut tx, thread_id, url).await?;
    }
    tx.commit().await?;

    if let Err(e) = touch_thread(pool, thread_id).await {
        tracing::warn!(thread = %thread_id, error = %e, "could not mark the thread as changed");
    }
    Ok(())
}

/// Remove all membership entries for a given URL across every Thread.
/// Called when the underlying entity (chat/page/...) is deleted.
pub async fn remove_items_by_url(pool: &PgPool, url: &str) -> Result<i64> {
    let result = sqlx::query(r#"DELETE FROM app_thread_items WHERE url = $1"#)
        .bind(url)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to remove items by URL: {}", e)))?;

    Ok(result.rows_affected() as i64)
}

/// Put threads in the order given: each one's `sort_order` becomes its place
/// in `ids`. The owner sets this order by hand, and it says which threads
/// matter most to them. A thread left out keeps its place, an id that names
/// no thread is ignored, and `updated_at` does not move, since changing the
/// order is not activity in the thread.
pub async fn reorder_threads(pool: &PgPool, ids: &[String]) -> Result<()> {
    sqlx::query(
        "UPDATE app_threads t SET sort_order = (o.ord - 1)::int \
         FROM unnest($1::text[]) WITH ORDINALITY AS o(id, ord) \
         WHERE t.id = o.id AND t.deleted_at IS NULL",
    )
    .bind(ids)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to reorder threads: {}", e)))?;
    Ok(())
}

/// Reorder a Thread's members. Unknown URLs are ignored.
pub async fn reorder_thread_items(
    pool: &PgPool,
    thread_id: &str,
    req: ReorderThreadItemsRequest,
) -> Result<()> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("Failed to start transaction: {}", e)))?;

    for (idx, url) in req.urls.iter().enumerate() {
        sqlx::query(
            r#"UPDATE app_thread_items SET sort_order = $1 WHERE thread_id = $2 AND url = $3"#,
        )
        .bind(idx as i64)
        .bind(thread_id)
        .bind(url)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to reorder thread items: {}", e)))?;
    }

    sqlx::query(r#"UPDATE app_threads SET updated_at = now() WHERE id = $1"#)
        .bind(thread_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to touch thread: {}", e)))?;

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("Failed to commit reorder: {}", e)))?;

    Ok(())
}

// ============================================================================
// Previews: the first words of each thing in a thread
// ============================================================================

/// The first words of one thing in a thread, for its sheet in the icons view
/// and for the preview beside the list.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemPreview {
    /// A link's own title, when the bookmark has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A chat's first question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    /// The opening text: a page's first lines, a file's first extracted
    /// text, a link's description, a chat's first reply.
    pub text: String,
}

/// How much opening text a preview carries.
const PREVIEW_CHARS: i32 = 900;

/// Markdown marks off the front of each line, so a preview reads as text.
fn plain(text: &str) -> String {
    text.lines()
        .map(|l| l.trim_start_matches(|c: char| c == '#' || c == '>' || c == '-' || c == '*' || c.is_whitespace()))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .replace("**", "")
        .replace('`', "")
}

/// The previews of a thread's pages, files, links and chats, keyed by the
/// item's url. A thing with no text (a record, a person, a file not yet read)
/// has no entry.
pub async fn thread_previews(pool: &PgPool, thread_id: &str) -> Result<std::collections::HashMap<String, ItemPreview>> {
    let detail = get_thread(pool, thread_id).await?;
    let urls: Vec<String> = detail.items.iter().map(|i| i.url.clone()).collect();
    let ids = |prefix: &str| -> Vec<String> {
        urls.iter().filter_map(|u| u.strip_prefix(prefix)).map(|s| s.split(['?', '#']).next().unwrap_or(s).to_string()).collect()
    };
    let mut out = std::collections::HashMap::new();
    let db = |what: &'static str| move |e: sqlx::Error| Error::Database(format!("Failed to read {what} previews: {e}"));

    let pages: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, left(content, $2) FROM app_pages WHERE id = ANY($1) AND deleted_at IS NULL",
    )
    .bind(ids("/page/"))
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("page"))?;
    for (id, text) in pages {
        let text = plain(&text);
        if !text.is_empty() {
            out.insert(format!("/page/{id}"), ItemPreview { text, ..Default::default() });
        }
    }

    let files: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (file_id) file_id, left(text, $2) FROM extracted_document_chunks
         WHERE file_id = ANY($1) ORDER BY file_id, chunk_index",
    )
    .bind(ids("/drive/"))
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("file"))?;
    for (id, text) in files {
        out.insert(format!("/drive/{id}"), ItemPreview { text: text.trim().to_string(), ..Default::default() });
    }

    let links: Vec<String> = urls.iter().filter(|u| u.starts_with("http://") || u.starts_with("https://")).cloned().collect();
    let saved: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT url, title, left(description, $2) FROM data_content_bookmark WHERE url = ANY($1)",
    )
    .bind(&links)
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("link"))?;
    for (url, title, description) in saved {
        let title = title.filter(|t| !t.trim().is_empty());
        // absent-ok: a saved link with no description still previews by its title.
        let text = description.unwrap_or_default().trim().to_string();
        if title.is_some() || !text.is_empty() {
            out.insert(url, ItemPreview { title, text, ..Default::default() });
        }
    }

    let chats: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (chat_id, role) chat_id, role, left(content, $2) FROM app_chat_messages
         WHERE chat_id = ANY($1) AND role IN ('user', 'assistant') AND content <> ''
         ORDER BY chat_id, role, sequence_num",
    )
    .bind(ids("/chat/"))
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("chat"))?;
    for (id, role, content) in chats {
        let entry = out.entry(format!("/chat/{id}")).or_insert_with(ItemPreview::default);
        if role == "user" {
            entry.question = Some(content.trim().to_string());
        } else {
            entry.text = plain(&content);
        }
    }
    Ok(out)
}

// ============================================================================
// Chat ↔ Thread binding (one active Thread per chat)
// ============================================================================

/// Set or clear a chat's Thread. Passing `Some(thread_id)` also folds the chat
/// into that Thread's membership (idempotent); passing `None` detaches it. A
/// chat lives in one thread, so its `/chat/<id>` row in any other thread goes
/// in the same transaction — the chat's `thread_id` and its membership rows
/// can never diverge.
pub async fn set_chat_thread(pool: &PgPool, chat_id: &str, thread_id: Option<&str>) -> Result<()> {
    if thread_id.is_some() {
        refuse_reserved_chat(chat_id)?;
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("Failed to start transaction: {}", e)))?;

    // Filing the chat, or taking it out, answers any open suggestion.
    sqlx::query(r#"UPDATE app_chats SET thread_id = $2, suggested_thread_id = NULL WHERE id = $1"#)
        .bind(chat_id)
        .bind(thread_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to set chat thread: {}", e)))?;

    sqlx::query(r#"DELETE FROM app_thread_items WHERE url = $1 AND thread_id IS DISTINCT FROM $2"#)
        .bind(format!("/chat/{}", chat_id))
        .bind(thread_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to clear chat's old membership: {}", e)))?;

    if let Some(thread_id) = thread_id {
        sqlx::query(
            r#"
            INSERT INTO app_thread_items (thread_id, url, sort_order)
            VALUES (
                $1, $2,
                (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_thread_items WHERE thread_id = $1)
            )
            ON CONFLICT (thread_id, url) DO NOTHING
            "#,
        )
        .bind(thread_id)
        .bind(format!("/chat/{}", chat_id))
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to fold chat into thread: {}", e)))?;

        sqlx::query(r#"UPDATE app_threads SET updated_at = now() WHERE id = $1"#)
            .bind(thread_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| Error::Database(format!("Failed to touch thread: {}", e)))?;
    }

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("Failed to commit chat thread binding: {}", e)))?;

    Ok(())
}

/// Set a member's role. `library` grounds chat, `manuscript` is yours to write
/// (kept out of retrieval), `pin` is nav-only.
pub async fn set_thread_item_role(
    pool: &PgPool,
    thread_id: &str,
    req: SetThreadItemRoleRequest,
) -> Result<ThreadItem> {
    if !matches!(req.role.as_str(), "library" | "manuscript" | "pin") {
        return Err(Error::InvalidInput(format!(
            "Unknown thread item role: {}",
            req.role
        )));
    }

    let item = sqlx::query_as::<_, ThreadItem>(
        r#"
        UPDATE app_thread_items SET role = $3
        WHERE thread_id = $1 AND url = $2
        RETURNING url, sort_order, role, added_at, added_by, reason
        "#,
    )
    .bind(thread_id)
    .bind(&req.url)
    .bind(&req.role)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to set thread item role: {}", e)))?
    .ok_or_else(|| Error::NotFound(format!("Thread member not found: {}", req.url)))?;

    if let Err(e) = touch_thread(pool, thread_id).await {
        tracing::warn!(thread = %thread_id, error = %e, "could not mark the thread as changed");
    }
    Ok(item)
}

/// Entity ref-URL prefixes that can appear as a thread member or inside a
/// page's markdown. Kept in sync with the frontend's ref routes.
const ENTITY_PREFIXES: [&str; 4] = ["/person/", "/place/", "/org/", "/thing/"];

/// Pull entity ref URLs out of markdown. Refs are stored inline as
/// `[@Label](/person/pe_x)` — there is no link table — so this scans for the
/// closing `](` of a link and reads the URL, mirroring `get_page_backlinks`.
pub(crate) fn extract_entity_urls(content: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for prefix in ENTITY_PREFIXES {
        let needle = format!("]({}", prefix);
        let mut from = 0usize;
        while let Some(hit) = content[from..].find(&needle) {
            let start = from + hit + 2; // skip "]("
            let rest = &content[start..];
            match rest.find(')') {
                Some(end) => {
                    let url = &rest[..end];
                    // Ignore anything with a fragment/query — a ref is a bare route.
                    if !url.is_empty() && !url.contains(['#', '?', ' ']) {
                        out.insert(url.to_string());
                    }
                    from = start + end;
                }
                None => break,
            }
        }
    }
    out
}

/// The entities referenced across a thread's members, with co-occurrence
/// edges. Nodes come only from things the user explicitly wrote or filed —
/// entity members, and `[@ref]` links inside member pages. Nothing is inferred:
/// there is no NER over free text, so an entity that is merely *mentioned* in a
/// PDF does not appear here.
pub async fn thread_graph(pool: &PgPool, thread_id: &str) -> Result<ThreadGraph> {
    use std::collections::{HashMap, HashSet};

    // Nav-only pins are excluded: they are shortcuts, not content.
    let members: Vec<String> = sqlx::query_scalar(
        r#"
        SELECT url FROM app_thread_items
        WHERE thread_id = $1 AND role <> 'pin'
        ORDER BY sort_order ASC, added_at ASC
        "#,
    )
    .bind(thread_id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to load thread members: {}", e)))?;

    if members.is_empty() {
        return Ok(ThreadGraph { nodes: Vec::new(), edges: Vec::new() });
    }

    // item url -> the entity urls it references.
    let mut per_item: Vec<(String, HashSet<String>)> = Vec::new();

    // Page members contribute whatever they link to; fetch their content in one go.
    let page_ids: Vec<String> = members
        .iter()
        .filter_map(|u| u.strip_prefix("/page/").map(str::to_string))
        .collect();
    let mut page_content: HashMap<String, String> = HashMap::new();
    if !page_ids.is_empty() {
        let rows: Vec<(String, String)> =
            sqlx::query_as(r#"SELECT id, content FROM app_pages WHERE id = ANY($1) AND deleted_at IS NULL"#)
                .bind(&page_ids)
                .fetch_all(pool)
                .await
                .map_err(|e| Error::Database(format!("Failed to load member pages: {}", e)))?;
        page_content.extend(rows);
    }

    for url in &members {
        let mut refs = HashSet::new();
        if ENTITY_PREFIXES.iter().any(|p| url.starts_with(p)) {
            // An entity filed directly in the thread is a node in its own right.
            refs.insert(url.clone());
        } else if let Some(pid) = url.strip_prefix("/page/") {
            if let Some(content) = page_content.get(pid) {
                refs = extract_entity_urls(content);
            }
        }
        if !refs.is_empty() {
            per_item.push((url.clone(), refs));
        }
    }

    // Resolve display names. Ids are prefixed and unique across types, so one
    // id array filters every table.
    let entity_ids: Vec<String> = per_item
        .iter()
        .flat_map(|(_, refs)| refs.iter())
        .filter_map(|u| u.rsplit('/').next().map(str::to_string))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut names: HashMap<String, String> = HashMap::new();
    if !entity_ids.is_empty() {
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"
            SELECT id, name AS name FROM wiki_people WHERE id = ANY($1)
            UNION ALL SELECT id, name FROM wiki_places WHERE id = ANY($1)
            UNION ALL SELECT id, name AS name FROM wiki_orgs WHERE id = ANY($1)
            UNION ALL SELECT id, title AS name FROM wiki_things WHERE id = ANY($1)
            "#,
        )
        .bind(&entity_ids)
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to resolve entity names: {}", e)))?;
        names.extend(rows);
    }

    // Nodes, in descending reference count so the caller can size them.
    let mut node_items: HashMap<String, Vec<String>> = HashMap::new();
    for (item_url, refs) in &per_item {
        for ent in refs {
            node_items.entry(ent.clone()).or_default().push(item_url.clone());
        }
    }

    let mut nodes: Vec<ThreadGraphNode> = node_items
        .into_iter()
        .filter_map(|(url, item_urls)| {
            let mut parts = url.trim_start_matches('/').splitn(2, '/');
            let entity_type = parts.next()?.to_string();
            let id = parts.next()?.to_string();
            // An unresolvable id is a dangling ref (entity deleted, stale link).
            // Drop it rather than render a node with no name.
            let name = names.get(&id)?.clone();
            Some(ThreadGraphNode { url, entity_type, name, item_urls })
        })
        .collect();
    nodes.sort_by(|a, b| {
        b.item_urls
            .len()
            .cmp(&a.item_urls.len())
            .then_with(|| a.name.cmp(&b.name))
    });

    let live: HashSet<&str> = nodes.iter().map(|n| n.url.as_str()).collect();

    // Edges: entities sharing a member. Undirected, deduped by sorted pair.
    let mut pair_weight: HashMap<(String, String), i64> = HashMap::new();
    for (_, refs) in &per_item {
        let mut present: Vec<&str> = refs
            .iter()
            .map(String::as_str)
            .filter(|u| live.contains(u))
            .collect();
        present.sort_unstable();
        for i in 0..present.len() {
            for j in (i + 1)..present.len() {
                *pair_weight
                    .entry((present[i].to_string(), present[j].to_string()))
                    .or_insert(0) += 1;
            }
        }
    }

    let mut edges: Vec<ThreadGraphEdge> = pair_weight
        .into_iter()
        .map(|((source, target), weight)| ThreadGraphEdge { source, target, weight })
        .collect();
    edges.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.source.cmp(&b.source)));

    Ok(ThreadGraph { nodes, edges })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seed_chat(pool: &PgPool, id: &str) {
        sqlx::query("INSERT INTO app_chats (id, title, message_count) VALUES ($1, 'Chat', 0)")
            .bind(id)
            .execute(pool)
            .await
            .expect("seed a chat");
    }

    async fn chat_rows(pool: &PgPool, chat_id: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT thread_id FROM app_thread_items WHERE url = $1 ORDER BY thread_id")
            .bind(format!("/chat/{chat_id}"))
            .fetch_all(pool)
            .await
            .expect("read membership")
    }

    async fn chat_project(pool: &PgPool, chat_id: &str) -> Option<String> {
        sqlx::query_scalar("SELECT thread_id FROM app_chats WHERE id = $1")
            .bind(chat_id)
            .fetch_one(pool)
            .await
            .expect("read chat")
    }

    fn named(name: &str) -> CreateThreadRequest {
        CreateThreadRequest { name: name.into(), icon: None, accent_color: None, thing_id: None }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_chat_moved_between_projects_leaves_the_first(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        let b = create_thread(&pool, named("B")).await.expect("create B");
        seed_chat(&pool, "chat_move").await;

        set_chat_thread(&pool, "chat_move", Some(&a.id)).await.expect("file in A");
        set_chat_thread(&pool, "chat_move", Some(&b.id)).await.expect("move to B");

        assert_eq!(chat_project(&pool, "chat_move").await.as_deref(), Some(b.id.as_str()));
        assert_eq!(chat_rows(&pool, "chat_move").await, vec![b.id.clone()]);

        set_chat_thread(&pool, "chat_move", None).await.expect("unfile");
        assert_eq!(chat_project(&pool, "chat_move").await, None);
        assert!(chat_rows(&pool, "chat_move").await.is_empty());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn removing_a_chat_from_its_project_unfiles_it(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        seed_chat(&pool, "chat_rm").await;
        add_thread_item(&pool, &a.id, AddThreadItemRequest { url: "/chat/chat_rm".into() })
            .await
            .expect("add chat");
        assert_eq!(chat_project(&pool, "chat_rm").await.as_deref(), Some(a.id.as_str()));

        remove_thread_item(&pool, &a.id, "/chat/chat_rm").await.expect("remove chat");
        assert_eq!(chat_project(&pool, "chat_rm").await, None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_detail_lists_every_chat_filed_there(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        for i in 0..30 {
            let id = format!("chat_many_{i}");
            seed_chat(&pool, &id).await;
            set_chat_thread(&pool, &id, Some(&a.id)).await.expect("file chat");
        }
        let detail = get_thread(&pool, &a.id).await.expect("detail");
        assert_eq!(detail.chats.len(), 30);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn setup_and_the_interview_are_never_filed(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        for id in [
            crate::api::getting_started::GETTING_STARTED_CHAT_ID,
            crate::api::narrative_draft::INTERVIEW_CHAT_ID,
        ] {
            seed_chat(&pool, id).await;
            let url = format!("/chat/{id}");
            assert!(add_thread_item(&pool, &a.id, AddThreadItemRequest { url }).await.is_err());
            assert!(set_chat_thread(&pool, id, Some(&a.id)).await.is_err());
            assert_eq!(chat_project(&pool, id).await, None);
        }
    }

    /// The app shows an added item from the add's own answer, so that answer
    /// names it. Without the name the list showed "Person" until a reload.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_added_item_comes_back_named(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_1', 'Nick')")
            .execute(&pool)
            .await
            .expect("seed a person");
        let a = create_thread(&pool, named("A")).await.expect("create A");
        let added = add_thread_item(&pool, &a.id, AddThreadItemRequest { url: "/person/person_1".into() })
            .await
            .expect("add a person");
        assert_eq!((added.title.as_deref(), added.kind.as_deref()), (Some("Nick"), Some("person")));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_detail_names_its_members(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        add_thread_item(&pool, &a.id, AddThreadItemRequest { url: "https://www.example.com/quotes".into() })
            .await
            .expect("add link");
        let detail = get_thread(&pool, &a.id).await.expect("detail");
        let item = &detail.items[0];
        assert_eq!(item.title.as_deref(), Some("example.com/quotes"), "host and path until the page's title is known");
        assert_eq!(item.kind.as_deref(), Some("web"));

        // Filing the link saved it as a bookmark; once its page has been
        // fetched, the link is called by the page's title.
        sqlx::query("UPDATE data_content_bookmark SET title = 'Quotes worth keeping' WHERE url = 'https://www.example.com/quotes'")
            .execute(&pool)
            .await
            .expect("title the bookmark");
        let detail = get_thread(&pool, &a.id).await.expect("detail");
        assert_eq!(detail.items[0].title.as_deref(), Some("Quotes worth keeping"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_page_lists_the_projects_it_is_in(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        let b = create_thread(&pool, named("B")).await.expect("create B");
        create_thread(&pool, named("C")).await.expect("create C");
        for p in [&a, &b] {
            add_thread_item(&pool, &p.id, AddThreadItemRequest { url: "/page/page_x".into() })
                .await
                .expect("file page");
        }
        let listed = list_threads(&pool, false, Some("/page/page_x")).await.expect("list");
        let mut ids: Vec<String> = listed.threads.into_iter().map(|p| p.id).collect();
        ids.sort();
        let mut want = vec![a.id, b.id];
        want.sort();
        assert_eq!(ids, want);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn item_count_does_not_count_chats_twice(pool: PgPool) {
        let a = create_thread(&pool, named("A")).await.expect("create A");
        seed_chat(&pool, "chat_count").await;
        set_chat_thread(&pool, "chat_count", Some(&a.id)).await.expect("file chat");
        add_thread_item(&pool, &a.id, AddThreadItemRequest { url: "https://example.com".into() })
            .await
            .expect("add link");

        let listed = list_threads(&pool, false, None).await.expect("list");
        let row = listed.threads.iter().find(|p| p.id == a.id).expect("thread listed");
        assert_eq!((row.chat_count, row.item_count), (1, 1));
    }

    /// A block page's `content` is its export, and a mention exports as the
    /// ref the graph reads, so a person a block page mentions is on the
    /// graph of a thread the page is in.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_block_page_puts_who_it_mentions_on_the_graph(pool: PgPool) {
        use crate::api::pages::{create_page_as, CreatePageRequest, PageFormat};
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_1', 'Nick')")
            .execute(&pool)
            .await
            .expect("seed a person");
        let a = create_thread(&pool, named("Trip")).await.expect("create");
        let page = create_page_as(
            &pool,
            CreatePageRequest {
                title: "Plan".into(),
                content: "## Plan\n\nLunch with [@Nick](/person/person_1).\n".into(),
                thread_id: Some(a.id.clone()),
                icon: None,
                icon_color: None,
                cover_url: None,
                tags: None,
                format: Some(crate::api::pages::PageFormat::Markdown),
            },
            PageFormat::Tree,
        )
        .await
        .expect("create a block page")
        .page;

        let graph = thread_graph(&pool, &a.id).await.expect("graph");
        assert_eq!(graph.nodes.len(), 1, "{:?}", graph.nodes.iter().map(|n| &n.url).collect::<Vec<_>>());
        let nick = &graph.nodes[0];
        assert_eq!((nick.url.as_str(), nick.name.as_str()), ("/person/person_1", "Nick"));
        assert_eq!(nick.item_urls, [format!("/page/{}", page.id)]);
    }

    /// The owner's order is the order threads list in. A thread left out of
    /// a reorder keeps its place, and an unknown id changes nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn threads_list_in_the_order_the_owner_gives(pool: PgPool) {
        let hall = create_thread(&pool, named("Repaint the hallway")).await.unwrap();
        let bike = create_thread(&pool, named("Fix the bike")).await.unwrap();
        let garden = create_thread(&pool, named("Plan the garden")).await.unwrap();
        let order = |list: ThreadListResponse| list.threads.into_iter().map(|t| t.id).collect::<Vec<_>>();

        let ids = vec![garden.id.clone(), "thread_missing".to_string(), hall.id.clone(), bike.id.clone()];
        reorder_threads(&pool, &ids).await.unwrap();
        assert_eq!(order(list_threads(&pool, false, None).await.unwrap()), [garden.id.clone(), hall.id.clone(), bike.id.clone()]);

        // Two of the three change places. The one left out keeps its number.
        reorder_threads(&pool, &[bike.id.clone(), hall.id.clone()]).await.unwrap();
        let after = list_threads(&pool, false, None).await.unwrap();
        let hall_at = after.threads.iter().find(|t| t.id == hall.id).unwrap().sort_order;
        let bike_at = after.threads.iter().find(|t| t.id == bike.id).unwrap().sort_order;
        assert!(bike_at < hall_at, "the two named threads take the order given");
        assert_eq!(after.threads.iter().find(|t| t.id == garden.id).unwrap().sort_order, 0);
    }

    /// The status the owner writes: writing it stamps when and marks it as
    /// theirs, a blank clears it, and leaving it out of an edit keeps it. The
    /// state is kept the same way.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_status_and_state_are_kept(pool: PgPool) {
        let p = create_thread(&pool, named("Repaint the hallway")).await.unwrap();
        assert!(p.current_status.is_none() && p.state == "active" && !p.is_adding_automatic);
        assert!(p.is_suggesting && (p.answers_from - 0.5).abs() < f32::EPSILON);

        // Background is out of the app for now: asking for it gives an active thread.
        let set = UpdateThreadRequest {
            current_status: Some(Some("  Waiting on the paint samples. ".into())),
            state: Some("background".into()),
            ..Default::default()
        };
        let t = update_thread(&pool, &p.id, set).await.unwrap();
        assert_eq!(t.current_status.as_deref(), Some("Waiting on the paint samples."));
        assert_eq!(t.current_status_by.as_deref(), Some("you"));
        assert!(t.current_status_at.is_some() && t.state == "active" && !t.is_backlog && t.archived_at.is_none());
        let old_app = UpdateThreadRequest { is_backlog: Some(true), ..Default::default() };
        assert_eq!(update_thread(&pool, &p.id, old_app).await.unwrap().state, "active");

        let rename = UpdateThreadRequest { name: Some("Repaint the hall".into()), ..Default::default() };
        let kept = update_thread(&pool, &p.id, rename).await.unwrap();
        assert_eq!(kept.current_status, t.current_status);
        assert_eq!(kept.current_status_at, t.current_status_at);
        assert_eq!(kept.state, "active");

        let clear = UpdateThreadRequest { current_status: Some(Some(" ".into())), ..Default::default() };
        let cleared = update_thread(&pool, &p.id, clear).await.unwrap();
        assert!(cleared.current_status.is_none() && cleared.current_status_by.is_none());

        let bad = UpdateThreadRequest { state: Some("backlog".into()), ..Default::default() };
        assert!(update_thread(&pool, &p.id, bad).await.is_err());
        let far = UpdateThreadRequest { answers_from: Some(1.5), ..Default::default() };
        assert!(update_thread(&pool, &p.id, far).await.is_err());
    }

    /// Setting the state to finished or archived through an edit ends the
    /// thread and stamps when; setting it open again reopens it.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_state_pill_ends_and_reopens(pool: PgPool) {
        let p = create_thread(&pool, named("Repaint the hallway")).await.unwrap();
        let end = UpdateThreadRequest { state: Some("finished".into()), ..Default::default() };
        let ended = update_thread(&pool, &p.id, end).await.unwrap();
        assert!(ended.archived_at.is_some() && ended.state == "finished");
        let back = UpdateThreadRequest { state: Some("active".into()), ..Default::default() };
        let open = update_thread(&pool, &p.id, back).await.unwrap();
        assert!(open.archived_at.is_none() && open.state == "active");
    }

    /// A thread ends finished or archived and leaves the working list. An app
    /// from before the rename still sends and reads `dropped`.
    /// Correcting how it ended keeps the day it ended, and reopening clears
    /// both.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_thread_ends_finished_or_archived(pool: PgPool) {
        let p = create_thread(&pool, named("Repaint the hallway")).await.unwrap();
        assert!(p.archived_at.is_none() && p.state == "active");

        archive_thread(&pool, &p.id, Outcome::Finished).await.unwrap();
        let ended = get_thread(&pool, &p.id).await.unwrap().thread;
        assert_eq!(ended.state, "finished");
        let ended_at = ended.archived_at.expect("an ended thread says when");
        assert!(list_threads(&pool, false, None).await.unwrap().threads.is_empty());
        assert_eq!(list_threads(&pool, true, None).await.unwrap().threads[0].state, "finished");

        let sent_by_an_older_app: Outcome = serde_json::from_str("\"dropped\"").unwrap();
        assert_eq!(sent_by_an_older_app, Outcome::Archived);
        archive_thread(&pool, &p.id, Outcome::Archived).await.unwrap();
        let corrected = get_thread(&pool, &p.id).await.unwrap().thread;
        assert_eq!(corrected.state, "archived");
        assert_eq!(corrected.outcome.as_deref(), Some("dropped"), "older apps read the old word");
        assert_eq!(corrected.archived_at, Some(ended_at), "correcting how it ended keeps when");

        unarchive_thread(&pool, &p.id).await.unwrap();
        let open = get_thread(&pool, &p.id).await.unwrap().thread;
        assert!(open.archived_at.is_none() && open.state == "active");
        assert!(archive_thread(&pool, "nb_missing", Outcome::Finished).await.is_err());
    }

    /// A cover is set and removed through an edit, and a page in the thread
    /// previews with its first words, its markdown marks left off.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_cover_and_a_preview(pool: PgPool) {
        let t = create_thread(&pool, named("Read about tides")).await.unwrap();
        let set = UpdateThreadRequest { cover_url: Some(Some("/api/drive/files/file_tide/download".into())), ..Default::default() };
        assert!(update_thread(&pool, &t.id, set).await.unwrap().cover_url.is_some());
        let rename = UpdateThreadRequest { name: Some("Tides".into()), ..Default::default() };
        assert!(update_thread(&pool, &t.id, rename).await.unwrap().cover_url.is_some(), "an edit that leaves it out keeps it");
        let clear = UpdateThreadRequest { cover_url: Some(None), ..Default::default() };
        assert!(update_thread(&pool, &t.id, clear).await.unwrap().cover_url.is_none());

        sqlx::query("INSERT INTO app_pages (id, title, content) VALUES ('page_tide', 'Tide notes', '# Spring tides\n\nThey come at **new** and full moon.')")
            .execute(&pool)
            .await
            .unwrap();
        add_thread_item(&pool, &t.id, AddThreadItemRequest { url: "/page/page_tide".into() }).await.unwrap();
        let previews = thread_previews(&pool, &t.id).await.unwrap();
        assert_eq!(previews["/page/page_tide"].text, "Spring tides\nThey come at new and full moon.");
    }

    #[test]
    fn a_target_is_stored_as_the_first_day_of_its_span() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        // 2027-04-18 is a Sunday, so its week began on Monday the 12th.
        let on = day(2027, 4, 18);
        assert_eq!(target_start(on, "day"), on);
        assert_eq!(target_start(on, "week"), day(2027, 4, 12));
        assert_eq!(target_start(on, "month"), day(2027, 4, 1));
        assert_eq!(target_start(on, "season"), day(2027, 3, 1));
        assert_eq!(target_start(day(2027, 12, 31), "season"), day(2027, 12, 1));
        assert_eq!(target_start(day(2027, 1, 9), "season"), day(2026, 12, 1), "January belongs to the season December began");
        assert_eq!(target_start(day(2027, 3, 1), "week"), day(2027, 3, 1), "a Monday is its own week's start");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_main_subject_is_set_kept_and_taken_away(pool: PgPool) {
        let t = create_thread(&pool, named("Garden")).await.expect("create");
        assert!(t.main_subject_url.is_none());
        let set = UpdateThreadRequest { main_subject_url: Some(Some("/place/place_1".into())), ..Default::default() };
        assert_eq!(update_thread(&pool, &t.id, set).await.unwrap().main_subject_url.as_deref(), Some("/place/place_1"));
        let rename = UpdateThreadRequest { name: Some("Garden plan".into()), ..Default::default() };
        assert_eq!(update_thread(&pool, &t.id, rename).await.unwrap().main_subject_url.as_deref(), Some("/place/place_1"));
        let wrong = UpdateThreadRequest { main_subject_url: Some(Some("/page/page_1".into())), ..Default::default() };
        assert!(update_thread(&pool, &t.id, wrong).await.is_err());
        let clear = UpdateThreadRequest { main_subject_url: Some(None), ..Default::default() };
        assert!(update_thread(&pool, &t.id, clear).await.unwrap().main_subject_url.is_none());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_thing_filed_in_a_thread_is_on_its_graph(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_things (id, title) VALUES ('thing_1', 'The old greenhouse')")
            .execute(&pool)
            .await
            .expect("seed a thing");
        let t = create_thread(&pool, named("Garden")).await.expect("create");
        add_thread_item(&pool, &t.id, AddThreadItemRequest { url: "/thing/thing_1".into() }).await.expect("add");
        let graph = thread_graph(&pool, &t.id).await.expect("graph");
        assert_eq!(graph.nodes.iter().map(|n| (n.entity_type.as_str(), n.name.as_str())).collect::<Vec<_>>(), [("thing", "The old greenhouse")]);
    }

    #[test]
    fn a_target_is_put_in_words_for_a_model() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(target_words(day(2027, 4, 18), "day"), "April 18, 2027");
        assert_eq!(target_words(day(2027, 4, 12), "week"), "the week of April 12, 2027");
        assert_eq!(target_words(day(2027, 4, 1), "month"), "April 2027");
        assert_eq!(target_words(day(2027, 3, 1), "season"), "March to May 2027");
        assert_eq!(target_words(day(2026, 12, 1), "season"), "December 2026 to February 2027");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_target_is_set_widened_kept_and_removed(pool: PgPool) {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let t = create_thread(&pool, named("Race")).await.expect("create");
        assert!(t.target_on.is_none() && t.target_span.is_none());

        let set = UpdateThreadRequest { target_on: Some(Some(day(2027, 4, 18))), ..Default::default() };
        let got = update_thread(&pool, &t.id, set).await.unwrap();
        assert_eq!((got.target_on, got.target_span.as_deref()), (Some(day(2027, 4, 18)), Some("day")), "a date alone is a day");

        let widen = UpdateThreadRequest { target_span: Some("month".into()), ..Default::default() };
        let got = update_thread(&pool, &t.id, widen).await.unwrap();
        assert_eq!((got.target_on, got.target_span.as_deref()), (Some(day(2027, 4, 1)), Some("month")));

        let rename = UpdateThreadRequest { name: Some("Spring race".into()), ..Default::default() };
        let got = update_thread(&pool, &t.id, rename).await.unwrap();
        assert_eq!(got.target_on, Some(day(2027, 4, 1)), "an edit that leaves it out keeps it");

        let wrong = UpdateThreadRequest { target_span: Some("year".into()), ..Default::default() };
        assert!(update_thread(&pool, &t.id, wrong).await.is_err());

        let clear = UpdateThreadRequest { target_on: Some(None), ..Default::default() };
        let got = update_thread(&pool, &t.id, clear).await.unwrap();
        assert!(got.target_on.is_none() && got.target_span.is_none());

        let span_only = UpdateThreadRequest { target_span: Some("week".into()), ..Default::default() };
        let got = update_thread(&pool, &t.id, span_only).await.unwrap();
        assert!(got.target_span.is_none(), "a span with no date sets nothing");
    }

    /// A link filed in a thread is saved as a bookmark, so it gets indexed
    /// and the thread's chats can search it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_filed_link_is_saved_as_a_bookmark(pool: PgPool) {
        let t = create_thread(&pool, named("Read about tides")).await.unwrap();
        let url = "https://example.com/tides";
        add_thread_item(&pool, &t.id, AddThreadItemRequest { url: url.into() }).await.unwrap();
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM data_content_bookmark WHERE url = $1")
            .bind(url)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(saved, 1);
    }

    /// A thread sits under a thing or alone, and reads back the thing's name.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_project_sits_under_a_thing(pool: PgPool) {
        let house = crate::api::things::create_thing(&pool, "The house").await.unwrap();
        let under = CreateThreadRequest { thing_id: Some(house.id.clone()), ..named("Repaint the hallway") };
        let p = create_thread(&pool, under).await.unwrap();
        assert_eq!(p.thing_title.as_deref(), Some("The house"));
        let listed = list_threads(&pool, false, None).await.unwrap().threads.remove(0);
        assert_eq!(listed.thing_id.as_deref(), Some(house.id.as_str()));
        assert_eq!(listed.thing_title.as_deref(), Some("The house"));

        // An edit that says nothing about the thing leaves it where it is.
        let renamed = UpdateThreadRequest { name: Some("Repaint the hall".into()), ..Default::default() };
        assert_eq!(update_thread(&pool, &p.id, renamed).await.unwrap().thing_id, Some(house.id.clone()));

        let alone = UpdateThreadRequest { thing_id: Some(None), ..Default::default() };
        let out = update_thread(&pool, &p.id, alone).await.unwrap();
        assert!(out.thing_id.is_none() && out.thing_title.is_none());

        let nowhere = UpdateThreadRequest { thing_id: Some(Some("thing_missing".into())), ..Default::default() };
        assert!(update_thread(&pool, &p.id, nowhere).await.is_err());
        let orphan = CreateThreadRequest { thing_id: Some("thing_missing".into()), ..named("Fix the gate") };
        assert!(create_thread(&pool, orphan).await.is_err());
    }
}
