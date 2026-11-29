//! The morning pass: each morning your server reads each active thread that
//! is due and may rewrite its status or make one suggestion
//! (agents/plan/thread-agent-plan.md, slice 1).
//!
//! A thread is due once a day at most, from the morning on, when something in
//! it changed since it was last looked at (a task, a chat, a page or anything
//! filed into it), and at least twice a week when nothing did. A thread that
//! is not due costs no model call.
//!
//! For a due thread, SQL first gathers a pack: the thread's description,
//! target and status, its tasks, what is filed in it, records tied to the people and
//! places in it since it was last looked at, and what was already suggested.
//! Each record in the pack has a short handle (`e3`). The pack is the run's
//! one message. The chat model then reads across the rest of the record with
//! the chat's read tools, and may call `set_thread_status` and
//! `make_suggestion` (`crate::tools::thread_pass`). Most mornings it calls
//! neither.
//!
//! Every run is one headless pass of the agent loop with no chat
//! (`agent::headless`), on the standard slot, with a spend ceiling per run and
//! one across the day. A status the owner wrote is never rewritten.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use chrono::{DateTime, Timelike, Utc};
use serde_json::Value;
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::agent::headless::{model_for_slot, run_headless_with, HeadlessJob};
use crate::api::suggestions::{self, Evidence};
use crate::error::Result;
use crate::server::yjs::YjsState;

/// `app_ai_calls.feature` for the pass's model calls.
pub const FEATURE: &str = "thread_pass";
/// How often the loop checks for due threads.
const TICK: Duration = Duration::from_secs(15 * 60);
/// The first local hour a pass may run.
const MORNING_HOUR: u32 = 6;
/// A thread with nothing new gets a pass after this many days.
const QUIET_DAYS: i64 = 3;
/// How far back a thread's first pass reads.
const FIRST_LOOK_DAYS: i64 = 14;
/// Spend ceiling for one thread's pass, in micros-USD ($0.05).
const RUN_LIMIT_MICROS: i64 = 50_000;
/// Spend ceiling across every pass in a rolling day, in micros-USD ($0.20).
/// At ten active threads a pass costs one to three cents, so a day stays
/// under this and a month stays near the plan's $2 to $5.
const DAY_LIMIT_MICROS: i64 = 200_000;
/// The most lines of each section a pack carries.
const PACK_TASKS: i64 = 20;
const PACK_ITEMS: usize = 20;
const PACK_RECORDS: i64 = 25;
const PACK_CHATS: i64 = 10;
/// Characters of a record quoted in a pack line or an evidence line.
const QUOTE_CHARS: usize = 100;
/// The most model steps one pass takes. Measured on the dev threads before
/// this cap: 8 to 19 steps a thread, many of them spent guessing column
/// names. The last step runs with tools off, so a pass still ends in a reply.
const MAX_STEPS: u32 = 8;
/// The tables a pass most often reads, whose columns the pack lists so the
/// model does not spend steps finding them. Columns that hold no words or
/// dates (embeddings, raw payloads, editor state) are left out.
const PACK_TABLES: &[&str] = &[
    "app_tasks",
    "app_pages",
    "app_chats",
    "data_calendar_event",
    "data_communication_email",
    "data_communication_message",
    "data_communication_transcription",
    "data_location_visit",
    "data_health_workout",
    "data_financial_transaction",
    "wiki_people",
    "wiki_places",
    "wiki_refs",
];
const PACK_SKIPPED_COLUMNS: &[&str] = &[
    "embedding", "centroid", "yjs_state", "metadata", "raw", "tree_lineage", "source_stream_id", "source_table",
    "source_provider", "deleted_at_source", "audio_url", "thumbnail_url",
];

/// The tools a pass may use: the chat's reads and the pass's two writes.
pub const PASS_TOOLS: &[&str] = &["think", "sql_query", "semantic_search", "set_thread_status", "make_suggestion"];

/// The handles of the pack each running pass was given, by thread id, so the
/// write tools can turn a cited handle back into the record it stands for.
static PACKS: LazyLock<Mutex<HashMap<String, HashMap<String, Evidence>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Whether a pass over this thread is running now.
pub(crate) fn is_running(thread_id: &str) -> bool {
    PACKS.lock().expect("pack map").contains_key(thread_id)
}

pub fn spawn(pool: PgPool, yjs_state: YjsState) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = tick(&pool, &yjs_state).await {
                tracing::error!("thread pass: {e}");
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

/// Run every thread that is due, in the owner's order, until the day's
/// spend ceiling is reached.
async fn tick(pool: &PgPool, yjs_state: &YjsState) -> Result<()> {
    if !suggestions::owner_is_suggesting(pool).await? {
        return Ok(());
    }
    if local_hour(pool).await? < MORNING_HOUR {
        return Ok(());
    }
    let day_start = suggestions::local_day_start(pool).await?;
    for (id, name) in due_threads(pool, day_start).await? {
        if spend_last_day(pool).await? >= DAY_LIMIT_MICROS {
            tracing::debug!("thread pass: daily spend ceiling reached; the rest wait for tomorrow");
            break;
        }
        if let Err(e) = run_thread(pool, yjs_state, &id, &name).await {
            tracing::warn!(thread = %id, "thread pass failed: {e}");
        }
        // A failed pass is still a look: it is tried again the next day, not
        // every fifteen minutes.
        mark_looked(pool, &id).await?;
    }
    Ok(())
}

async fn local_hour(pool: &PgPool) -> Result<u32> {
    let tz = crate::api::profile::get_timezone(pool)
        .await?
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Tz::UTC);
    Ok(Utc::now().with_timezone(&tz).hour())
}

/// The active threads with suggestions on that are due today, in the
/// owner's order. A thread is due when it was not looked at today, and
/// either something in it changed since it was last looked at or it has not
/// been looked at for [`QUIET_DAYS`]. The thread row's own `updated_at` is not
/// a change: the pass writes to that row, so it would make every thread look
/// changed every day.
pub(crate) async fn due_threads(pool: &PgPool, day_start: DateTime<Utc>) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT t.id, t.name FROM app_threads t
          WHERE t.deleted_at IS NULL
            AND t.state = 'active'
            AND t.is_suggesting
            AND (t.last_looked_at IS NULL OR t.last_looked_at < $1)
            AND (
                 t.last_looked_at IS NULL
              OR t.last_looked_at < now() - make_interval(days => $2::int)
              OR EXISTS (SELECT 1 FROM app_tasks k WHERE k.thread_id = t.id AND k.updated_at > t.last_looked_at)
              OR EXISTS (SELECT 1 FROM app_thread_items i WHERE i.thread_id = t.id AND i.added_at > t.last_looked_at)
              OR EXISTS (SELECT 1 FROM app_chats c WHERE c.thread_id = t.id AND c.deleted_at IS NULL
                                                     AND c.updated_at > t.last_looked_at)
              OR EXISTS (SELECT 1 FROM app_thread_items i JOIN app_pages p ON i.url = '/page/' || p.id
                          WHERE i.thread_id = t.id AND p.deleted_at IS NULL AND p.updated_at > t.last_looked_at)
            )
          ORDER BY t.sort_order, t.created_at",
    )
    .bind(day_start)
    .bind(QUIET_DAYS as i32)
    .fetch_all(pool)
    .await?)
}

async fn mark_looked(pool: &PgPool, thread_id: &str) -> Result<()> {
    sqlx::query("UPDATE app_threads SET last_looked_at = now() WHERE id = $1")
        .bind(thread_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// What one thread's pass did, for whoever asked for it to run now.
#[derive(Debug, serde::Serialize)]
pub struct PassReport {
    pub thread_id: String,
    pub steps: u32,
    /// What the run spent with the model, in micros-USD.
    pub cost_micros: i64,
    /// The pass's closing line ("Nothing to do.", or what it did).
    pub reply: Option<String>,
    /// Set when the model stream failed or the spend ceiling stopped it.
    pub error: Option<String>,
    pub budget_stopped: bool,
    /// The thread's status after the pass, and who wrote it.
    pub status: Option<String>,
    pub status_by: Option<String>,
    /// The suggestion the pass made, if it made one.
    pub suggestion: Option<String>,
    /// The pack the model was given, so its input can be read beside its output.
    pub pack: String,
}

/// Run one thread's pass now, whatever the hour and whether or not it is
/// due, and say what it did. For trying the pass on a development server
/// (`POST /api/threads/:id/pass`); the morning loop never calls it.
pub async fn run_now(pool: &PgPool, yjs_state: &YjsState, thread_id: &str) -> Result<PassReport> {
    let name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM app_threads WHERE id = $1 AND deleted_at IS NULL AND state IN ('active', 'background')",
    )
    .bind(thread_id)
    .fetch_optional(pool)
    .await?;
    let Some(name) = name else {
        return Err(crate::error::Error::NotFound(format!("No open thread {thread_id}")));
    };
    let started = Utc::now();
    let (outcome, pack) = run_thread(pool, yjs_state, thread_id, &name).await?;
    mark_looked(pool, thread_id).await?;
    let (status, status_by): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT current_status, current_status_by FROM app_threads WHERE id = $1")
            .bind(thread_id)
            .fetch_one(pool)
            .await?;
    let suggestion: Option<String> = sqlx::query_scalar(
        "SELECT sentence FROM app_suggestions WHERE thread_id = $1 AND created_at >= $2 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(thread_id)
    .bind(started)
    .fetch_optional(pool)
    .await?;
    Ok(PassReport {
        thread_id: thread_id.to_string(),
        steps: outcome.steps,
        cost_micros: outcome.cost_micros,
        reply: outcome.message,
        error: outcome.error,
        budget_stopped: outcome.budget_stopped.is_some(),
        status,
        status_by,
        suggestion,
        pack,
    })
}

async fn run_thread(
    pool: &PgPool,
    yjs_state: &YjsState,
    thread_id: &str,
    name: &str,
) -> Result<(crate::agent::headless::HeadlessOutcome, String)> {
    let pack = build_pack(pool, thread_id).await?;
    let Pack { message, handles } = pack;
    PACKS.lock().expect("pack map").insert(thread_id.to_string(), handles);

    let tool_context = crate::tools::ToolContext {
        user_id: Some("system".to_string()),
        thread_id: Some(thread_id.to_string()),
        turn: Some(crate::api::chat::generate_id()),
        ..Default::default()
    };
    let outcome = run_headless_with(
        pool,
        yjs_state,
        HeadlessJob {
            label: thread_id,
            model: model_for_slot(pool, ModelSlot::Standard).await,
            system_prompt: system_prompt(pool, name).await,
            chat_id: None,
            message: Some(&message),
            tools: crate::tools::get_tools_for_thread_pass(),
            tool_context,
            max_cost_micros: Some(RUN_LIMIT_MICROS),
            feature: FEATURE,
            applet_run_id: None,
        },
        crate::agent::AgentConfig { max_steps: MAX_STEPS, ..Default::default() },
    )
    .await;
    PACKS.lock().expect("pack map").remove(thread_id);

    let outcome = outcome?;
    if let Some(error) = &outcome.error {
        tracing::warn!(thread = %thread_id, "thread pass ended with an error: {error}");
    }
    tracing::info!(thread = %thread_id, steps = outcome.steps, cost_micros = outcome.cost_micros, "thread pass done");
    Ok((outcome, message))
}

async fn system_prompt(pool: &PgPool, thread_name: &str) -> String {
    let user_name = crate::api::profile::get_display_name(pool)
        .await
        .unwrap_or_else(|_| "the owner".to_string());
    let datetime = crate::api::profile::local_datetime_line(pool).await;
    format!(
        "You look after one of {user_name}'s threads, \"{thread_name}\", while they are away. A thread is \
         something in their life they are following. Each morning you read what is new in it and decide \
         whether to do one of two things, or nothing.\n\n\
         Current date/time: {datetime}\n\n\
         The message holds the thread: its description, its target when {user_name} set one, its \
         status, its tasks, what is filed in it, and records tied to it since it was last looked at. A \
         target is the day, week, month or season they are aiming for; use it to judge what matters \
         now. Each record has a handle such as e3. Use \
         sql_query and semantic_search to look across the rest of {user_name}'s records for anything new \
         that bears on this thread. Look at what is recent, not at the whole history. The message lists \
         the columns of the tables you are most likely to need; use those names. You have at most five \
         queries, so make each one count.\n\n\
         Then you may:\n\
         1. Call set_thread_status with one to three short sentences on where the thread stands: what has \
         happened, what is next, and what it is waiting on. Write one when the thread has no status yet and \
         there is enough in it to say where it stands, and otherwise only when something meaningful \
         changed. Never list what is filed in the thread, and never describe the app's own chats or \
         pages about it. Write plain facts in the second person, with dates and numbers where they \
         matter, and no dashes. Cite the records you rely on.\n\
         2. Call make_suggestion with one change {user_name} can accept in one tap: a task to add, a \
         record to file into the thread, or archiving a thread that has gone quiet. Only suggest \
         something they would otherwise miss and would be glad to see. Every suggestion cites at least one \
         record. Never suggest what they already have as a task, and never repeat anything listed as \
         already suggested.\n\n\
         Most mornings the right answer is to do nothing. Never count days, never say a task is overdue or \
         late, and never judge. When a date has passed, leave it; the task shows that itself. The same \
         holds for the target: never count down to it and never say it was missed. When you are \
         done, reply with one short line saying what you did, or \"Nothing to do.\""
    )
}

/// What a pass is given: the message the model reads, and the records behind
/// each handle in it.
pub(crate) struct Pack {
    pub message: String,
    pub handles: HashMap<String, Evidence>,
}

/// Gather a thread into a pack. SQL only; no model call.
pub(crate) async fn build_pack(pool: &PgPool, thread_id: &str) -> Result<Pack> {
    let tz = crate::api::profile::get_timezone(pool)
        .await?
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Tz::UTC);
    #[allow(clippy::type_complexity)]
    let (name, brief, status, status_by, looked, target_on, target_span): (
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<DateTime<Utc>>,
        Option<chrono::NaiveDate>,
        Option<String>,
    ) = sqlx::query_as(
            "SELECT name, instructions, current_status, current_status_by, last_looked_at,
                    target_on, target_span
               FROM app_threads WHERE id = $1",
        )
        .bind(thread_id)
        .fetch_one(pool)
        .await?;
    // absent-ok: a thread never looked at has no last look; its first pass
    // reads the last FIRST_LOOK_DAYS.
    let since = looked.unwrap_or_else(|| Utc::now() - chrono::Duration::days(FIRST_LOOK_DAYS));
    let day = |at: DateTime<Utc>| at.with_timezone(&tz).format("%b %-d").to_string();

    let mut out = String::new();
    let mut handles = HashMap::new();
    out.push_str(&format!("<thread name=\"{name}\">\n"));
    if let Some(b) = brief.filter(|b| !b.trim().is_empty()) {
        out.push_str(&format!("Description: {}\n", b.trim()));
    }
    if let (Some(on), Some(span)) = (target_on, target_span.as_deref()) {
        out.push_str(&format!("Target, set by the owner: {}\n", crate::api::threads::target_words(on, span)));
    }
    match (status.filter(|s| !s.trim().is_empty()), status_by.as_deref()) {
        (Some(s), Some("you")) => out.push_str(&format!("Status, written by the owner (leave it): {}\n", s.trim())),
        (Some(s), _) => out.push_str(&format!("Status, written by you on an earlier morning: {}\n", s.trim())),
        (None, _) => out.push_str("Status: none yet.\n"),
    }
    match looked {
        Some(at) => out.push_str(&format!("Last looked at: {}\n", day(at))),
        None => out.push_str("This is the first look at this thread.\n"),
    }

    let open: Vec<(String, Option<chrono::NaiveDate>)> = sqlx::query_as(
        "SELECT title, due_on FROM app_tasks WHERE thread_id = $1 AND closed_at IS NULL
          ORDER BY due_on NULLS LAST, sort_order LIMIT $2",
    )
    .bind(thread_id)
    .bind(PACK_TASKS)
    .fetch_all(pool)
    .await?;
    out.push_str("\nOpen tasks:\n");
    if open.is_empty() {
        out.push_str("- none\n");
    }
    for (title, due) in &open {
        match due {
            Some(d) => out.push_str(&format!("- {title} (for {})\n", d.format("%b %-d"))),
            None => out.push_str(&format!("- {title}\n")),
        }
    }
    let closed: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT title, closed_at FROM app_tasks
          WHERE thread_id = $1 AND status = 'done' AND closed_at > $2
          ORDER BY closed_at DESC LIMIT $3",
    )
    .bind(thread_id)
    .bind(since)
    .bind(PACK_TASKS)
    .fetch_all(pool)
    .await?;
    if !closed.is_empty() {
        out.push_str("\nDone since the last look:\n");
        for (title, at) in &closed {
            out.push_str(&format!("- {title} ({})\n", day(*at)));
        }
    }

    // What is filed in the thread, by name. People, places and organizations
    // also tie records to the thread, below.
    let urls: Vec<String> = sqlx::query_scalar(
        "SELECT url FROM app_thread_items WHERE thread_id = $1 ORDER BY added_at DESC",
    )
    .bind(thread_id)
    .fetch_all(pool)
    .await?;
    // Each item is named with what it is and its day, and a record or page
    // with a few of its words, so the model can tell what is in the thread
    // without a query per item.
    let names = crate::api::refs::resolve_refs(pool, &urls).await;
    let mut n = 0;
    out.push_str("\nFiled in the thread:\n");
    for url in urls.iter().take(PACK_ITEMS) {
        let line = match filed_line(pool, &tz, url).await? {
            Some(line) => line,
            None => match names.get(url) {
                Some(r) => format!("{} ({})", r.title, r.kind),
                None => continue,
            },
        };
        n += 1;
        let handle = format!("f{n}");
        out.push_str(&format!("- {handle}: {line}\n"));
        handles.insert(handle, Evidence { text: line, route: url.clone() });
    }
    if n == 0 {
        out.push_str("- nothing\n");
    }

    let chats: Vec<(String, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, title, updated_at FROM app_chats
          WHERE thread_id = $1 AND deleted_at IS NULL AND updated_at > $2
          ORDER BY updated_at DESC LIMIT $3",
    )
    .bind(thread_id)
    .bind(since)
    .bind(PACK_CHATS)
    .fetch_all(pool)
    .await?;
    if !chats.is_empty() {
        out.push_str("\nChats in the thread since the last look:\n");
        for (i, (id, title, at)) in chats.iter().enumerate() {
            let handle = format!("c{}", i + 1);
            // absent-ok: a chat that was never given a title has none to show.
            let title = title.clone().unwrap_or_else(|| "Untitled chat".to_string());
            out.push_str(&format!("- {handle}: {title} ({})\n", day(*at)));
            handles.insert(handle, Evidence { text: format!("Chat, {}: {title}", day(*at)), route: format!("/chat/{id}") });
        }
    }

    // Records tied to the people, places and organizations filed in the
    // thread, since the last look.
    let mut entities: Vec<(String, String)> = Vec::new();
    for url in &urls {
        if let Some((kind, id)) = crate::api::refs::split_ref(url) {
            let entity_type = match kind {
                "person" => "person",
                "place" => "place",
                "org" => "organization",
                _ => continue,
            };
            entities.push((entity_type.to_string(), id.to_string()));
        }
    }
    let mut records = 0;
    if !entities.is_empty() {
        let (types, ids): (Vec<String>, Vec<String>) = entities.into_iter().unzip();
        let refs: Vec<(String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
            "SELECT DISTINCT r.source_table, r.source_id, r.occurred_at
               FROM wiki_refs r
               JOIN unnest($1::text[], $2::text[]) AS e(entity_type, entity_id)
                 ON r.entity_type = e.entity_type AND r.entity_id = e.entity_id
              WHERE r.occurred_at > $3
              ORDER BY r.occurred_at DESC NULLS LAST
              LIMIT $4",
        )
        .bind(&types)
        .bind(&ids)
        .bind(since)
        .bind(PACK_RECORDS)
        .fetch_all(pool)
        .await?;
        for (table, id, _) in refs {
            let Some(ev) = record_evidence(pool, &tz, &table, &id).await else { continue };
            records += 1;
            let handle = format!("e{records}");
            out.push_str(&format!("{}- {handle}: {}\n", if records == 1 { "\nRecords tied to the thread since the last look:\n" } else { "" }, ev.text));
            handles.insert(handle, ev);
        }
    }

    let suggested: Vec<(String, String)> = sqlx::query_as(
        "SELECT sentence, status FROM app_suggestions WHERE thread_id = $1 ORDER BY created_at DESC LIMIT 20",
    )
    .bind(thread_id)
    .fetch_all(pool)
    .await?;
    if !suggested.is_empty() {
        out.push_str("\nAlready suggested (never repeat these):\n");
        for (sentence, status) in &suggested {
            let said = match status.as_str() {
                "accepted" => "accepted",
                "dismissed" => "set aside",
                _ => "waiting",
            };
            out.push_str(&format!("- {sentence} ({said})\n"));
        }
    }
    out.push_str("</thread>\n");
    out.push_str(&table_columns(pool).await?);
    Ok(Pack { message: out, handles })
}

/// A filed record or page as one pack line: what it is, its day and a few of
/// its words. `None` for anything else, which is named by its title, and
/// for a record or page that is gone.
async fn filed_line(pool: &PgPool, tz: &chrono_tz::Tz, url: &str) -> Result<Option<String>> {
    if let Some(rest) = url.strip_prefix("/record/") {
        let Some((kind, id)) = rest.split_once('/') else { return Ok(None) };
        return Ok(record_evidence(pool, tz, kind, id).await.map(|e| e.text));
    }
    let Some((kind, id)) = crate::api::refs::split_ref(url) else { return Ok(None) };
    if kind != "page" {
        return Ok(None);
    }
    let page: Option<(Option<String>, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT title, content, updated_at FROM app_pages WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    // A page deleted after it was filed has no line.
    let Some((title, content, updated)) = page else { return Ok(None) };
    // absent-ok: a page with no title is named the way the app names it.
    let title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Untitled page".to_string());
    let day = updated.with_timezone(tz).format("%b %-d");
    Ok(Some(match content.map(|c| quote(&c, QUOTE_CHARS)).filter(|c| !c.is_empty()) {
        Some(words) => format!("Page, edited {day}: {title}: {words}"),
        None => format!("Page, edited {day}: {title}"),
    }))
}

/// The columns of the tables a pass most often reads, one line a table, so
/// its queries use real names.
async fn table_columns(pool: &PgPool) -> Result<String> {
    let rows: Vec<(String, Vec<String>)> = sqlx::query_as(
        "SELECT table_name::text, array_agg(column_name::text ORDER BY ordinal_position)
           FROM information_schema.columns
          WHERE table_schema = 'public' AND table_name = ANY($1) AND NOT (column_name = ANY($2))
          GROUP BY table_name
          ORDER BY array_position($1, table_name::text)",
    )
    .bind(PACK_TABLES)
    .bind(PACK_SKIPPED_COLUMNS)
    .fetch_all(pool)
    .await?;
    let mut out = String::from("\n<columns>\n");
    for (table, cols) in rows {
        out.push_str(&format!("{table}: {}\n", cols.join(", ")));
    }
    out.push_str("</columns>\n");
    Ok(out)
}

/// One record as an evidence line: what kind of record, its day, and the
/// words that name it. `None` when the row is gone.
async fn record_evidence(pool: &PgPool, tz: &chrono_tz::Tz, ontology: &str, id: &str) -> Option<Evidence> {
    let record = crate::api::records::get_record(pool, ontology, id).await.ok()?;
    let row = &record.row;
    let named = ["subject", "title", "item_name", "merchant_name", "place_name", "page_title", "workout_type", "summary", "body_preview", "body", "text", "name"]
        .iter()
        .find_map(|k| row.get(*k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
        .map(|s| quote(s, QUOTE_CHARS));
    let when = row
        .get(&record.timestamp_column)
        .and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(tz).format("%b %-d").to_string());
    let text = match (when, named) {
        (Some(w), Some(n)) => format!("{}, {w}: {n}", record.display_name),
        (Some(w), None) => format!("{}, {w}", record.display_name),
        (None, Some(n)) => format!("{}: {n}", record.display_name),
        (None, None) => record.display_name.clone(),
    };
    Some(Evidence { text, route: format!("/record/{}/{}", record.ontology, record.record_id) })
}

/// `s` on one line, at most `n` characters, with an ellipsis when cut.
fn quote(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n {
        one
    } else {
        format!("{}…", one.chars().take(n).collect::<String>().trim_end())
    }
}

/// Turn what a pass cited into evidence lines written from real rows: a
/// handle from its pack, a record as `/record/<kind>/<id>` or `<kind>/<id>`,
/// or a page, chat, person, place or organization route. Anything that does
/// not resolve is left out.
pub(crate) async fn resolve_evidence(pool: &PgPool, thread_id: &str, cited: &[String]) -> Vec<Evidence> {
    let tz = crate::api::profile::get_timezone(pool)
        .await
        .ok()
        .flatten()
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Tz::UTC);
    let pack = PACKS.lock().expect("pack map").get(thread_id).cloned().unwrap_or_default();
    let mut out: Vec<Evidence> = Vec::new();
    for raw in cited {
        let c = raw.trim().trim_matches(|ch| matches!(ch, '[' | ']' | '"' | '\'' | '`')).trim();
        // A record is `/record/<kind>/<id>`, or `<kind>/<id>` with the prefix
        // dropped. Any other route (`/page/…`, `/person/…`) is an app route.
        let record = c.strip_prefix("/record/").or_else(|| (!c.starts_with('/')).then_some(c));
        let found = if let Some(ev) = pack.get(c) {
            Some(ev.clone())
        } else if let Some((kind, id)) = record.and_then(|r| r.split_once('/')).filter(|(_, id)| !id.is_empty()) {
            record_evidence(pool, &tz, kind, id).await
        } else if c.starts_with('/') {
            let r = crate::api::refs::resolve_refs(pool, &[c.to_string()]).await;
            r.get(c).map(|r| Evidence { text: r.title.clone(), route: c.to_string() })
        } else {
            None
        };
        if let Some(ev) = found {
            if !out.iter().any(|e| e.route == ev.route) {
                out.push(ev);
            }
        }
        if out.len() >= suggestions::MAX_EVIDENCE {
            break;
        }
    }
    out
}

/// What [`write_status`] did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StatusWrite {
    Written,
    /// The owner wrote the status, so it stays.
    OwnersWords,
}

/// Write a thread's status as the server's. A status the owner wrote or
/// edited is left as it is until they clear it.
pub(crate) async fn write_status(pool: &PgPool, thread_id: &str, text: &str, refs: &[String]) -> Result<StatusWrite> {
    let written = sqlx::query(
        "UPDATE app_threads
            SET current_status = $2, current_status_at = now(), current_status_by = 'server',
                current_status_refs = $3
          WHERE id = $1
            AND NOT (current_status_by = 'you' AND COALESCE(btrim(current_status), '') <> '')",
    )
    .bind(thread_id)
    .bind(text)
    .bind(sqlx::types::Json(refs))
    .execute(pool)
    .await?;
    Ok(if written.rows_affected() == 0 { StatusWrite::OwnersWords } else { StatusWrite::Written })
}

/// Wallet spend on passes in the last 24 hours, in micros-USD. BYO calls
/// report no cost, so they never count against the ceiling.
async fn spend_last_day(pool: &PgPool) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(SUM(cost_micros), 0)::bigint FROM app_ai_calls
          WHERE feature = $1 AND route = 'wallet' AND created_at > now() - interval '24 hours'",
    )
    .bind(FEATURE)
    .fetch_one(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn thread(pool: &PgPool, id: &str) {
        sqlx::query("INSERT INTO app_threads (id, name, instructions) VALUES ($1, 'Spanish lessons', 'Lessons with Maya on Thursdays')")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_thread_is_due_once_a_day_and_only_when_something_changed(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        let day_start = suggestions::local_day_start(&pool).await.unwrap();
        assert_eq!(due_threads(&pool, day_start).await.unwrap().len(), 1, "never looked at");

        mark_looked(&pool, "nb_sp").await.unwrap();
        assert!(due_threads(&pool, day_start).await.unwrap().is_empty(), "looked at today");

        // Yesterday's look, with nothing new since: not due.
        sqlx::query("UPDATE app_threads SET last_looked_at = now() - interval '1 day'").execute(&pool).await.unwrap();
        let tomorrow = Utc::now() + chrono::Duration::hours(1);
        assert!(due_threads(&pool, tomorrow).await.unwrap().is_empty(), "nothing changed");

        // A task added since: due.
        crate::api::tasks::create_tasks(
            &pool,
            vec![crate::api::tasks::NewTask { title: "Book the next block".into(), thread_id: Some("nb_sp".into()), ..Default::default() }],
            crate::api::tasks::Origin::Owner,
            &crate::api::tasks::Writer::owner(),
        )
        .await
        .unwrap();
        assert_eq!(due_threads(&pool, tomorrow).await.unwrap().len(), 1, "a task changed");

        // Nothing new for four days still gets a look.
        sqlx::query("UPDATE app_threads SET last_looked_at = now() - interval '4 days'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE app_tasks SET updated_at = now() - interval '5 days'").execute(&pool).await.unwrap();
        assert_eq!(due_threads(&pool, tomorrow).await.unwrap().len(), 1, "quiet for four days");

        sqlx::query("UPDATE app_threads SET is_suggesting = false").execute(&pool).await.unwrap();
        assert!(due_threads(&pool, tomorrow).await.unwrap().is_empty(), "suggestions off");
    }

    /// A page filed in the thread is named with its day and a few of its
    /// words, so the model need not query it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_filed_page_shows_its_day_and_words(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        sqlx::query("INSERT INTO app_pages (id, title, content) VALUES ('pg_notes', 'Lesson notes', 'Past tense with Maya: preterite and imperfect.')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_thread_items (thread_id, url) VALUES ('nb_sp', '/page/pg_notes')").execute(&pool).await.unwrap();
        let pack = build_pack(&pool, "nb_sp").await.unwrap();
        assert!(pack.message.contains("- f1: Page, edited "), "{}", pack.message);
        assert!(pack.message.contains("Lesson notes: Past tense with Maya: preterite and imperfect."), "{}", pack.message);
        assert_eq!(pack.handles["f1"].route, "/page/pg_notes");
    }

    /// Run now refuses a thread that is ended or missing before it spends
    /// anything.
    #[sqlx::test(migrations = "./migrations")]
    async fn run_now_refuses_a_thread_that_is_not_open(pool: PgPool) {
        let yjs = YjsState::new(pool.clone());
        assert!(matches!(run_now(&pool, &yjs, "nb_missing").await, Err(crate::error::Error::NotFound(_))));
        thread(&pool, "nb_sp").await;
        crate::api::threads::archive_thread(&pool, "nb_sp", crate::api::threads::Outcome::Finished).await.unwrap();
        assert!(matches!(run_now(&pool, &yjs, "nb_sp").await, Err(crate::error::Error::NotFound(_))));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_pass_never_rewrites_a_status_the_owner_wrote(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        assert_eq!(write_status(&pool, "nb_sp", "Eight lessons since September.", &[]).await.unwrap(), StatusWrite::Written);
        assert_eq!(write_status(&pool, "nb_sp", "Nine lessons.", &[]).await.unwrap(), StatusWrite::Written, "its own words");

        sqlx::query("UPDATE app_threads SET current_status = 'Taking a break until January.', current_status_by = 'you'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(write_status(&pool, "nb_sp", "Ten lessons.", &[]).await.unwrap(), StatusWrite::OwnersWords);
        let kept: String = sqlx::query_scalar("SELECT current_status FROM app_threads").fetch_one(&pool).await.unwrap();
        assert_eq!(kept, "Taking a break until January.");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_pack_names_the_thread_and_lists_what_was_suggested(pool: PgPool) {
        thread(&pool, "nb_sp").await;
        crate::api::tasks::create_tasks(
            &pool,
            vec![crate::api::tasks::NewTask { title: "Book the next block".into(), thread_id: Some("nb_sp".into()), ..Default::default() }],
            crate::api::tasks::Origin::Owner,
            &crate::api::tasks::Writer::owner(),
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_suggestions (id, key, kind, thread_id, sentence, evidence, status, decided_at)
             VALUES ('sug_1', 'task:nb_sp:reply to maya', 'task', 'nb_sp', 'Reply to Maya?',
                     '[{\"text\":\"Email\",\"route\":\"/record/communication_email/e1\"}]', 'dismissed', now())",
        )
        .execute(&pool)
        .await
        .unwrap();
        let pack = build_pack(&pool, "nb_sp").await.unwrap();
        assert!(!pack.message.contains("Target"), "a thread with no target says nothing about one: {}", pack.message);
        sqlx::query("UPDATE app_threads SET target_on = '2027-03-01', target_span = 'season' WHERE id = 'nb_sp'")
            .execute(&pool)
            .await
            .unwrap();
        let pack = build_pack(&pool, "nb_sp").await.unwrap();
        assert!(pack.message.contains("Target, set by the owner: March to May 2027"), "{}", pack.message);
        assert!(pack.message.contains("Description: Lessons with Maya on Thursdays"), "{}", pack.message);
        assert!(pack.message.contains("- Book the next block"), "{}", pack.message);
        assert!(pack.message.contains("Reply to Maya? (set aside)"), "{}", pack.message);
        assert!(pack.message.contains("first look"), "{}", pack.message);
        assert!(pack.message.contains("<columns>") && pack.message.contains("\napp_tasks: id, title"), "{}", pack.message);
        assert!(!pack.message.contains("embedding"), "columns that hold no words are left out: {}", pack.message);
    }
}
