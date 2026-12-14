//! How records reach a project: the note of what belongs in it, the look
//! back over earlier records, and the filing of new ones.
//!
//! A project gathers the records that are clearly about it, with nothing for
//! the person to turn on. Each is filed with a reason and can be taken out,
//! and a record taken out stays out.
//!
//! - **The note.** What a record is judged against is the project's name,
//!   its goal, and a note of what belongs in it (`app_projects.instructions`).
//!   Your server drafts the note once, when the project is made ([`draft`]).
//!   No page shows it.
//! - **The look back.** A new project looks back once over the last year,
//!   asked for when it is made ([`start_for_new`], [`look_back`]). Search on
//!   your server finds the candidates ([`shortlist`]) and the Lite slot
//!   judges them ([`judge`]): `close`, `related` or no. Only a close match is
//!   added.
//! - **New records.** The `semantic-resolution` skill files what arrives:
//!   its read of each finished conversation files the ones that fit
//!   (`sessionize::summaries`), and [`file_new_records`] shows the Lite slot
//!   every project that is not archived and the single records indexed since
//!   its last run, and adds each record to the projects it is clearly about.
//! - **Removals.** When the person has taken out a few records your server
//!   added, [`ask_about_removals`] asks the Lite slot whether those have
//!   something in common, and if so asks once in the Inbox whether to stop
//!   adding records like them. Saying yes rewrites the note.
//!
//! A record in a project is kept the way a link to a person's page is: a
//! `wiki_refs` row with the type `project`, the role `about`, the reason, and
//! who made it (`made_by`: `model` when your server filed it, `you` when the
//! person added it). What the person took out is in `wiki_ref_removals`.
//! `app_project_items` keeps what has no record behind it or is theirs to
//! place: pages, files, web links, chats and linked subjects. [`Source`]
//! names a record by its table and id, and by the page it opens on.
//!
//! The look back covers the record types in [`RECORD_GROUPS`]: conversations,
//! calendar events, transactions, saved links, documents and photo
//! favorites. A single message, email or transcript line is covered by its
//! conversation, and an automated mail thread is left out. A chat with your
//! assistant belongs to one project by its own binding, and pages and files
//! are yours to place.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use pgvector::Vector;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use virtues_registry::models::ModelSlot;

use crate::api::projects::{self, Project, ProjectItem};
use crate::error::{Error, Result};
use crate::search::query::{rrf_merge, SearchFilters, SearchResult, SemanticSearchEngine, RRF_K};
use crate::sessionize::about::ROLE;
use crate::types::Timestamp;
use crate::virtues_api::completion::system_completion;
use crate::virtues_api::request::Thinking;

/// The spend tag of a drafted or rewritten description.
pub const DESCRIPTION_FEATURE: &str = "project_description";
/// The spend tag of a judgment of which records fit a project.
pub const JUDGE_FEATURE: &str = "project_records";

/// The record types the look back covers, in groups searched apart, so a
/// project's few transactions are not crowded out by its many messages.
const RECORD_GROUPS: [&[&str]; 4] = [
    &CONVERSATION_TYPES,
    &["calendar_event"],
    &["financial_transaction"],
    &["content_bookmark", "content_document", "content_photo"],
];
/// The record types whose page is `/conversation/<id>`.
const CONVERSATION_TYPES: [&str; 4] = ["message_session", "email_session", "ai_chat_session", "audio_session"];
/// The record types [`file_new_records`] reads: everything the look back
/// covers that is not a conversation. A conversation is filed by its own read.
const SINGLE_TYPES: [&str; 5] =
    ["calendar_event", "financial_transaction", "content_bookmark", "content_document", "content_photo"];
/// The most new records one run reads. The rest wait for the next run.
const NEW_RECORDS_MAX: i64 = 100;
/// A new record older than this many days is left to a look back: a first
/// sync of years of history is not judged record by record.
const NEW_RECORD_DAYS: i64 = 30;
/// How far ahead of the moment the person asked the look back reaches, in
/// days, so a calendar event that is already on the calendar is covered.
const AHEAD_DAYS: i64 = 366;

/// The most candidates one search of one group returns for one phrasing.
const PER_SEARCH: i64 = 150;
/// The most candidates the look back judges.
const LOOK_BACK_MAX: usize = 300;
/// The most records one Lite call judges, and the calls that run at once.
const JUDGE_BATCH: usize = 25;
const JUDGE_AT_ONCE: usize = 4;
/// The most characters of a record the judge is shown.
const RECORD_CHARS: usize = 500;
/// The longest description kept, and the longest reason, in characters.
const DESCRIPTION_MAX: usize = 700;
const REASON_MAX: usize = 140;
/// How often the loop looks for a look back that has not finished, and how
/// long a run keeps its claim before another may start.
const RESUME_EVERY_SECS: u64 = 5 * 60;
const CLAIM_MINUTES: i64 = 15;

/// What a project's `look_back` says once it was asked to look back: over
/// the last year.
pub const LOOK_BACK: &str = "year";
/// How many days before the moment it was asked a look back reaches.
const LOOK_BACK_DAYS: i64 = 366;

/// What the judge is told about a project.
#[derive(Debug, Clone)]
struct Brief {
    name: String,
    goal: Option<String>,
    description: String,
}

impl Brief {
    /// The phrasings the search runs: the name with the goal, and the
    /// description.
    fn queries(&self) -> Vec<String> {
        let named = match &self.goal {
            Some(goal) => format!("{}. {goal}", self.name),
            None => self.name.clone(),
        };
        let mut out = vec![named];
        if !self.description.trim().is_empty() {
            out.push(self.description.clone());
        }
        out
    }
}

/// A record the search found that may fit a project.
#[derive(Debug, Clone)]
struct Candidate {
    source: Source,
    record_type: String,
    title: String,
    /// What the judge reads: the title and the record's own words, or a
    /// conversation's summary.
    text: String,
    at: Option<DateTime<Utc>>,
}

/// How well a record fits a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    Close,
    Related,
    No,
}

/// The judge's answer for one record.
#[derive(Debug, Clone, PartialEq)]
struct Judged {
    fit: Fit,
    why: Option<String>,
}

// ── Where a project's records are kept ──────────────────────────────────────

/// The type a project's link to a record has in `wiki_refs`.
pub const PROJECT: &str = "project";

/// The session tables, by the prefix their ids are made with. A session
/// opens on `/conversation/<id>`.
const SESSION_TABLES: [(&str, &str); 4] = [
    ("msess_", "data_message_session"),
    ("esess_", "data_email_session"),
    ("csess_", "data_ai_chat_session"),
    ("aud_", "data_audio_session"),
];
/// A recorded conversation's table. It has no page of its own.
const RECORDING_TABLE: &str = "data_audio_session";
/// A run of browsing opens on `/browsing/<id>`.
const BROWSING_TABLE: &str = "data_browsing_session";

/// Where a project's records come after what the person placed, when both
/// are listed together.
const AFTER_ITEMS: i32 = i32::MAX;

/// A record as a project's link names it: its table and id, and for a
/// conversation the one exchange the link is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Source {
    pub table: String,
    pub id: String,
    pub exchange: Option<String>,
}

impl Source {
    /// The record of `record_type` with this id. A record type's table is
    /// its name after `data_`.
    pub fn of_record(record_type: &str, id: &str) -> Self {
        Source { table: format!("data_{record_type}"), id: id.to_string(), exchange: None }
    }

    /// The page the record opens on, without the exchange.
    pub fn page(&self) -> String {
        if self.table == BROWSING_TABLE {
            format!("/browsing/{}", self.id)
        } else if SESSION_TABLES.iter().any(|(_, table)| *table == self.table) {
            format!("/conversation/{}", self.id)
        } else {
            format!("/record/{}/{}", self.table.trim_start_matches("data_"), self.id)
        }
    }

    /// The page with its exchange, as a project lists it.
    pub fn url(&self) -> String {
        match &self.exchange {
            Some(exchange) => format!("{}?exchange={exchange}", self.page()),
            None => self.page(),
        }
    }
}

/// Whether `url` is the page of a record, which a project keeps as a link,
/// and not something the person places, which it keeps as an item.
pub fn is_record_url(url: &str) -> bool {
    ["/record/", "/conversation/", "/browsing/"].iter().any(|prefix| url.trim().starts_with(prefix))
}

/// The record a page names: `/record/<type>/<id>`, `/browsing/<id>`, or
/// `/conversation/<id>` with an optional `?exchange=<id>`. A conversation's
/// table is read from its id's prefix, or looked up when the id has none of
/// them. None when the page names no record.
pub async fn source_of(pool: &PgPool, url: &str) -> Result<Option<Source>> {
    let url = url.trim();
    let (page, query) = url.split_once('?').unwrap_or((url, ""));
    let exchange = query.split('&').find_map(|part| part.strip_prefix("exchange=")).filter(|e| !e.is_empty()).map(str::to_string);
    if let Some(id) = page.strip_prefix("/browsing/").filter(|id| !id.is_empty()) {
        return Ok(Some(Source { table: BROWSING_TABLE.to_string(), id: id.to_string(), exchange: None }));
    }
    if let Some(id) = page.strip_prefix("/conversation/").filter(|id| !id.is_empty()) {
        if let Some((_, table)) = SESSION_TABLES.iter().find(|(prefix, _)| id.starts_with(prefix)) {
            return Ok(Some(Source { table: (*table).to_string(), id: id.to_string(), exchange }));
        }
        let table: Option<String> = sqlx::query_scalar(
            "SELECT 'data_message_session' FROM data_message_session WHERE id = $1 \
             UNION ALL SELECT 'data_email_session' FROM data_email_session WHERE id = $1 \
             UNION ALL SELECT 'data_ai_chat_session' FROM data_ai_chat_session WHERE id = $1 \
             UNION ALL SELECT 'data_audio_session' FROM data_audio_session WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?;
        return Ok(table.map(|table| Source { table, id: id.to_string(), exchange }));
    }
    if page.starts_with("/record/") {
        return Ok(crate::api::record_refs::record_table(page).map(|(table, id)| Source { table, id, exchange: None }));
    }
    Ok(None)
}

/// The lock that makes taking a record out of a project and filing into it
/// take turns, so a record removed while the model files cannot come back.
async fn lock_filing(conn: &mut sqlx::PgConnection, project_id: &str) -> Result<()> {
    crate::sessionize::carry::lock(conn, "project_filing", project_id).await
}

/// When the record happened, for the link's own time. None when its table
/// has no time or the row is gone.
async fn happened_at(pool: &PgPool, source: &Source) -> Result<Option<DateTime<Utc>>> {
    let key = (source.table.clone(), source.id.clone());
    Ok(crate::api::record_refs::record_facts(pool, std::slice::from_ref(&key)).await?.get(&key).and_then(|facts| facts.at))
}

/// File a record into a project as your server judged it: a link with
/// `made_by = 'model'` and the one-line reason. Only into a project that is
/// not archived, never over a link already there, yours or the model's, and
/// never a record you took out of this project before. Returns whether it was
/// filed.
pub async fn link_by_model(
    pool: &PgPool,
    project_id: &str,
    source: &Source,
    reason: &str,
    at: Option<DateTime<Utc>>,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    lock_filing(&mut tx, project_id).await?;
    let filed = sqlx::query(
        "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at, reason, exchange_id, made_by) \
         SELECT $1, $2, t.id, $4, $5, $6, $7, $8, $9, 'model' \
         FROM app_projects t \
         WHERE t.id = $3 AND t.deleted_at IS NULL AND t.archived_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM wiki_ref_removals x \
                            WHERE x.entity_id = t.id AND x.source_table = $4 AND x.source_id = $5) \
         ON CONFLICT (entity_id, source_table, source_id, role) DO NOTHING",
    )
    .bind(crate::ids::generate_id("eref", &[&source.id, project_id, ROLE]))
    .bind(PROJECT)
    .bind(project_id)
    .bind(&source.table)
    .bind(&source.id)
    .bind(ROLE)
    .bind(at)
    .bind(reason)
    .bind(&source.exchange)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if filed.rows_affected() == 0 {
        return Ok(false);
    }
    if let Err(e) = projects::touch_project(pool, project_id).await {
        tracing::warn!(project = %project_id, error = %e, "could not mark the project as changed");
    }
    Ok(true)
}

/// [`link_by_model`] for a record named by its page. A page that names no
/// record files nothing.
pub async fn file_by_model(pool: &PgPool, project_id: &str, url: &str, reason: &str) -> Result<bool> {
    let Some(source) = source_of(pool, url).await? else { return Ok(false) };
    let at = happened_at(pool, &source).await?;
    link_by_model(pool, project_id, &source, reason, at).await
}

/// One of a project's records as the project lists it, with what the page
/// reads for any item: its page, who added it, why, and when it happened.
fn as_item(source: &Source, made_by: &str, reason: Option<String>, at: Option<DateTime<Utc>>, added_at: DateTime<Utc>) -> ProjectItem {
    ProjectItem {
        url: source.url(),
        sort_order: AFTER_ITEMS,
        role: "library".to_string(),
        added_at: Timestamp::from(added_at),
        added_by: if made_by == "you" { "user" } else { "model" }.to_string(),
        reason,
        title: None,
        kind: None,
        status: None,
        occurred_at: at.map(Timestamp::from),
        open_url: None,
    }
}

/// Add a record to a project because the person asked: a link with
/// `made_by = 'you'`. A link your server made becomes theirs, and a record
/// they took out before is theirs to put back.
pub async fn add_by_person(pool: &PgPool, project_id: &str, source: &Source) -> Result<ProjectItem> {
    let at = happened_at(pool, source).await?;
    let mut tx = pool.begin().await?;
    lock_filing(&mut tx, project_id).await?;
    sqlx::query("DELETE FROM wiki_ref_removals WHERE entity_id = $1 AND source_table = $2 AND source_id = $3")
        .bind(project_id)
        .bind(&source.table)
        .bind(&source.id)
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query(
        "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at, exchange_id, made_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'you') \
         ON CONFLICT (entity_id, source_table, source_id, role) DO UPDATE SET made_by = 'you' \
         RETURNING reason, exchange_id, occurred_at, created_at",
    )
    .bind(crate::ids::generate_id("eref", &[&source.id, project_id, ROLE]))
    .bind(PROJECT)
    .bind(project_id)
    .bind(&source.table)
    .bind(&source.id)
    .bind(ROLE)
    .bind(at)
    .bind(&source.exchange)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let kept = Source { exchange: row.try_get("exchange_id")?, ..source.clone() };
    Ok(as_item(&kept, "you", row.try_get("reason")?, row.try_get("occurred_at")?, row.try_get("created_at")?))
}

/// Take a record out of a project. A link your server made is remembered as
/// removed, so it does not file the record there again; one the person added
/// just goes. Ok(false) when the project had no such record.
pub async fn remove(pool: &PgPool, project_id: &str, source: &Source) -> Result<bool> {
    let mut tx = pool.begin().await?;
    lock_filing(&mut tx, project_id).await?;
    let made_by: Option<Option<String>> = sqlx::query_scalar(
        "DELETE FROM wiki_refs WHERE entity_type = $1 AND entity_id = $2 AND source_table = $3 AND source_id = $4 AND role = $5 \
         RETURNING made_by",
    )
    .bind(PROJECT)
    .bind(project_id)
    .bind(&source.table)
    .bind(&source.id)
    .bind(ROLE)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(made_by) = made_by else { return Ok(false) };
    if made_by.as_deref() != Some("you") {
        sqlx::query("INSERT INTO wiki_ref_removals (entity_id, source_table, source_id) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING")
            .bind(project_id)
            .bind(&source.table)
            .bind(&source.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// A project's records as items, newest first by when each happened. The
/// caller fills in what each is called (`projects::name_items`).
pub async fn records_of(pool: &PgPool, project_id: &str) -> Result<Vec<ProjectItem>> {
    let rows = sqlx::query(
        "SELECT source_table, source_id, exchange_id, made_by, reason, occurred_at, created_at FROM wiki_refs \
         WHERE entity_type = $1 AND entity_id = $2 AND role = $3 \
         ORDER BY COALESCE(occurred_at, created_at) DESC, id",
    )
    .bind(PROJECT)
    .bind(project_id)
    .bind(ROLE)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let source = Source { table: r.try_get("source_table")?, id: r.try_get("source_id")?, exchange: r.try_get("exchange_id")? };
        let made_by: Option<String> = r.try_get("made_by")?;
        let at: Option<DateTime<Utc>> = r.try_get("occurred_at")?;
        // absent-ok: a link with no maker recorded is one your server made.
        let mut item = as_item(&source, made_by.as_deref().unwrap_or("model"), r.try_get("reason")?, at, r.try_get("created_at")?);
        // A recorded conversation opens on its day's page.
        if let (RECORDING_TABLE, Some(at)) = (source.table.as_str(), at) {
            item.open_url = Some(crate::api::conversations::recording_route(pool, at).await?);
        }
        out.push(item);
    }
    Ok(out)
}

// ── Search ──────────────────────────────────────────────────────────────────

/// What a record type is called in a prompt.
fn kind_word(record_type: &str) -> &'static str {
    match record_type {
        "message_session" => "Messages",
        "email_session" => "Email",
        "ai_chat_session" => "AI chat",
        "audio_session" => "Recording",
        "calendar_event" => "Calendar event",
        "financial_transaction" => "Transaction",
        "content_bookmark" => "Saved link",
        "content_document" => "Document",
        "content_photo" => "Photo",
        _ => "Record",
    }
}

fn clip(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return one;
    }
    format!("{}…", one.chars().take(max).collect::<String>().trim_end())
}

/// Take from each group in turn, best first, so every kind of record is
/// among the first candidates.
fn interleave<T>(groups: Vec<Vec<T>>, max: usize) -> Vec<T> {
    let mut groups: Vec<_> = groups.into_iter().map(Vec::into_iter).collect();
    let mut out = Vec::new();
    loop {
        let before = out.len();
        for group in groups.iter_mut() {
            if out.len() == max {
                return out;
            }
            out.extend(group.next());
        }
        if out.len() == before {
            return out;
        }
    }
}

/// What a search failure is called. The preview and the look back cannot
/// work without search, and the person can do nothing about the cause from
/// the project's page.
fn search_failed(e: anyhow::Error) -> Error {
    tracing::warn!(error = %e, "project records: search failed");
    Error::Other("Search is not ready on your server yet, so it cannot look for records.".into())
}

/// The records that may fit, best first: each group of record types searched
/// for each phrasing, within `since..until`, without the records in `skip`.
async fn shortlist(
    pool: &PgPool,
    queries: &[String],
    since: Option<DateTime<Utc>>,
    until: DateTime<Utc>,
    skip: &HashSet<Source>,
    max: usize,
) -> Result<Vec<Candidate>> {
    let queries: Vec<String> = queries.iter().filter(|q| !q.trim().is_empty()).cloned().collect();
    if queries.is_empty() {
        return Ok(Vec::new());
    }
    let engine = SemanticSearchEngine::new(Arc::new(pool.clone()));
    let embedder = crate::search::embedder::searchable_embedder(pool).await.map_err(search_failed)?;
    let vectors = embedder.embed_query_batch(&queries).await.map_err(search_failed)?;

    let mut groups: Vec<Vec<SearchResult>> = Vec::with_capacity(RECORD_GROUPS.len());
    for types in RECORD_GROUPS {
        // Automated mail threads are dropped from the group with mail, so it
        // looks twice as deep to keep as many of the rest.
        let has_mail = types.contains(&"email_session");
        let depth = if has_mail { PER_SEARCH * 2 } else { PER_SEARCH };
        let filters = SearchFilters {
            record_types: types.iter().map(|t| (*t).to_string()).collect(),
            date_after: since.map(|t| t.to_rfc3339()),
            date_before: Some(until.to_rfc3339()),
            ..Default::default()
        };
        let mut lists = Vec::with_capacity(queries.len());
        for (query, vector) in queries.iter().zip(&vectors) {
            let hits = engine
                .recall_and_fuse(&Vector::from(vector.clone()), &crate::search::bm25::tokens(query), &filters, depth)
                .await
                .map_err(search_failed)?;
            lists.push(hits);
        }
        let merged = if lists.len() == 1 { lists.remove(0) } else { rrf_merge(lists, RRF_K, depth as usize) };
        let mut hits: Vec<SearchResult> =
            merged.into_iter().filter(|hit| !skip.contains(&Source::of_record(&hit.record_type, &hit.record_id))).collect();
        if has_mail {
            let automated = automated_mail(pool, hits.iter()).await?;
            hits.retain(|hit| !automated.contains(&hit.record_id));
            hits.truncate(PER_SEARCH as usize);
        }
        groups.push(hits);
    }
    let candidates = describe(pool, interleave(groups, max)).await?;
    one_per_series(pool, candidates, skip).await
}

/// The mail threads among `hits` that are automated (`sessionize::threads`):
/// receipts, newsletters and notices, which belong in no project. The
/// conversation read skips them the same way.
async fn automated_mail<'a>(pool: &PgPool, hits: impl Iterator<Item = &'a SearchResult>) -> Result<HashSet<String>> {
    let ids: Vec<&str> = hits.filter(|h| h.record_type == "email_session").map(|h| h.record_id.as_str()).collect();
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(sqlx::query_scalar("SELECT id FROM data_email_session WHERE id = ANY($1) AND is_automated")
        .bind(&ids)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect())
}

/// The table of calendar events, whose rows may be instances of a series.
const EVENT_TABLE: &str = "data_calendar_event";

/// Keep one instance of each repeating calendar event: the next one still to
/// come, or the latest when none is. A project takes a series once
/// ([`link_series_instances`] adds its later instances as they happen), so
/// the model reads it once. A series with an instance in `settled` is left
/// out whole.
async fn one_per_series(pool: &PgPool, candidates: Vec<Candidate>, settled: &HashSet<Source>) -> Result<Vec<Candidate>> {
    let of_events = |sources: &mut dyn Iterator<Item = &Source>| -> Vec<String> {
        sources.filter(|s| s.table == EVENT_TABLE).map(|s| s.id.clone()).collect()
    };
    let ids = of_events(&mut candidates.iter().map(|c| &c.source));
    if ids.is_empty() {
        return Ok(candidates);
    }
    let rows = sqlx::query("SELECT id, series_id, started_at FROM data_calendar_event WHERE id = ANY($1) AND series_id IS NOT NULL")
        .bind(&ids)
        .fetch_all(pool)
        .await?;
    let mut series: HashMap<String, (String, DateTime<Utc>)> = HashMap::with_capacity(rows.len());
    for r in rows {
        series.insert(r.try_get("id")?, (r.try_get("series_id")?, r.try_get("started_at")?));
    }
    if series.is_empty() {
        return Ok(candidates);
    }
    let settled: HashSet<String> = sqlx::query_scalar(
        "SELECT DISTINCT series_id FROM data_calendar_event WHERE id = ANY($1) AND series_id IS NOT NULL",
    )
    .bind(of_events(&mut settled.iter()))
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();

    // Ahead sorts before past, the soonest first ahead and the latest first past.
    let now = Utc::now();
    let rank = |at: DateTime<Utc>| if at >= now { (0, at - now) } else { (1, now - at) };
    let mut best: HashMap<&str, (&str, DateTime<Utc>)> = HashMap::new();
    for (id, (series_id, at)) in &series {
        let kept = best.entry(series_id.as_str()).or_insert((id.as_str(), *at));
        if rank(*at) < rank(kept.1) {
            *kept = (id.as_str(), *at);
        }
    }
    Ok(candidates
        .into_iter()
        .filter(|c| match series.get(&c.source.id).filter(|_| c.source.table == EVENT_TABLE) {
            Some((series_id, _)) => !settled.contains(series_id) && best.get(series_id.as_str()).is_some_and(|b| b.0 == c.source.id),
            None => true,
        })
        .collect())
}

/// Add the instances of a repeating calendar event that have happened since
/// your server added the series to a project, with the same reason. Nothing
/// is added for a series you took an instance of out of that project, and
/// nothing for an instance you added yourself. Returns how many were added.
pub async fn link_series_instances(pool: &PgPool) -> Result<usize> {
    let rows = sqlx::query(
        "SELECT r.entity_id, e.id, e.started_at, r.reason \
         FROM (SELECT DISTINCT ON (r.entity_id, first.series_id) r.entity_id, first.series_id, r.reason, r.created_at \
               FROM wiki_refs r \
               JOIN data_calendar_event first ON first.id = r.source_id AND first.series_id IS NOT NULL \
               WHERE r.entity_type = $1 AND r.role = $2 AND r.source_table = $3 \
                 AND COALESCE(r.made_by, 'model') = 'model' \
               ORDER BY r.entity_id, first.series_id, r.created_at) r \
         JOIN data_calendar_event e ON e.series_id = r.series_id \
         WHERE e.started_at > r.created_at AND e.started_at <= now() AND e.deleted_at_source IS NULL \
           AND NOT EXISTS (SELECT 1 FROM wiki_refs have \
                            WHERE have.entity_id = r.entity_id AND have.role = $2 \
                              AND have.source_table = $3 AND have.source_id = e.id) \
           AND NOT EXISTS (SELECT 1 FROM wiki_ref_removals x \
                            JOIN data_calendar_event gone ON gone.id = x.source_id \
                            WHERE x.entity_id = r.entity_id AND x.source_table = $3 AND gone.series_id = r.series_id) \
         ORDER BY e.started_at",
    )
    .bind(PROJECT)
    .bind(ROLE)
    .bind(EVENT_TABLE)
    .fetch_all(pool)
    .await?;
    let mut linked = 0;
    for r in rows {
        let project_id: String = r.try_get("entity_id")?;
        let source = Source { table: EVENT_TABLE.to_string(), id: r.try_get("id")?, exchange: None };
        let reason: Option<String> = r.try_get("reason")?;
        // absent-ok: a series added with no reason gives its instances none.
        if link_by_model(pool, &project_id, &source, reason.as_deref().unwrap_or_default(), Some(r.try_get("started_at")?)).await? {
            linked += 1;
        }
    }
    Ok(linked)
}

/// Give each search hit its page, title and the words the judge reads. A
/// conversation is read by its title and summary, which the Lite slot wrote
/// when the conversation ended; any other record by its own title and words.
async fn describe(pool: &PgPool, hits: Vec<SearchResult>) -> Result<Vec<Candidate>> {
    let sessions: Vec<String> =
        hits.iter().filter(|h| CONVERSATION_TYPES.contains(&h.record_type.as_str())).map(|h| h.record_id.clone()).collect();
    let mut written: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    if !sessions.is_empty() {
        let rows = sqlx::query(
            "SELECT id, title, summary FROM data_message_session WHERE id = ANY($1) \
             UNION ALL SELECT id, COALESCE(title, subject), summary FROM data_email_session WHERE id = ANY($1) \
             UNION ALL SELECT id, title, summary FROM data_ai_chat_session WHERE id = ANY($1) \
             UNION ALL SELECT id, title, summary FROM data_audio_session WHERE id = ANY($1)",
        )
        .bind(&sessions)
        .fetch_all(pool)
        .await?;
        for r in rows {
            written.insert(r.try_get("id")?, (r.try_get("title")?, r.try_get("summary")?));
        }
    }
    let filled = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Ok(hits
        .into_iter()
        .map(|hit| {
            let (session_title, summary) = written.remove(&hit.record_id).unwrap_or_default();
            let preview = filled(hit.preview);
            let title = filled(session_title)
                .or(filled(hit.title))
                .or_else(|| preview.as_deref().map(|p| clip(p, 80)))
                .unwrap_or_else(|| kind_word(&hit.record_type).to_string());
            let words = filled(summary).or(preview).filter(|w| *w != title);
            let text = match words {
                Some(words) => clip(&format!("{title}. {words}"), RECORD_CHARS),
                None => clip(&title, RECORD_CHARS),
            };
            Candidate {
                source: Source::of_record(&hit.record_type, &hit.record_id),
                at: hit.timestamp.as_deref().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc)),
                record_type: hit.record_type,
                title,
                text,
            }
        })
        .collect())
}

// ── The note of what belongs ─────────────────────────────────────────────────────────

const DRAFT_SYSTEM: &str = "\
You write the description of a project in an app that keeps one person's messages, email, calendar, \
transactions, saved links, documents, photos and recordings. The description says what belongs in the \
project, and the app uses it to decide which of the person's records to add.

Write two or three plain sentences to the person, as \"you\". Say what the project is about, then which \
records belong: the ones about doing it, such as planning it, buying or making what it needs, meeting or \
paying for it, and the steps toward its goal. A person, place, company or subject is never enough on its \
own: a message from someone in the project about something else does not belong, and neither does news, \
an ad or a lesson on the project's general subject. Say so when the name could pull those in.

State only what the name, the goal and the main link show. Refer to a person by name, or as \
\"they\". Answer with the sentences alone.";

fn draft_prompt(name: &str, goal: Option<&str>, main_link: Option<&str>) -> String {
    let mut out = format!("Name: {}\n", name.trim());
    if let Some(goal) = goal {
        out.push_str(&format!("Goal: {}\n", goal.trim()));
    }
    if let Some(link) = main_link {
        out.push_str(&format!("Main link: {}\n", link.trim()));
    }
    out
}

/// A description as the model wrote it, cleaned: one paragraph, no quotes
/// around it, at most [`DESCRIPTION_MAX`] characters. An empty one is an
/// error, because nothing can be judged against it.
fn read_description(reply: &str) -> Result<String> {
    let one = reply.split_whitespace().collect::<Vec<_>>().join(" ");
    let one = one.trim_matches(['"', '“', '”']).trim();
    if one.is_empty() {
        return Err(Error::Other("Your server could not write a description. Try again, or write one yourself.".into()));
    }
    Ok(one.chars().take(DESCRIPTION_MAX).collect::<String>().trim_end().to_string())
}

/// Draft the note of what belongs in a project from its name, goal and main
/// link. Nothing from the person's records goes with it.
async fn draft(pool: &PgPool, name: &str, goal: Option<&str>, main_link: Option<&str>) -> Result<String> {
    let prompt = draft_prompt(name, goal, main_link);
    let reply = system_completion(pool, ModelSlot::Lite, DESCRIPTION_FEATURE, DRAFT_SYSTEM, &prompt, Thinking::Off, 0.2).await?;
    read_description(&reply)
}

/// What a project's main link is called.
async fn link_name(pool: &PgPool, url: Option<&str>) -> Option<String> {
    let url = url?.to_string();
    crate::api::refs::resolve_refs(pool, &[url.clone()]).await.remove(&url).map(|r| r.title)
}

/// Draft the note for a project that has none, and keep it unless one was
/// written in the meantime. Your server drafts a note once and never
/// rewrites it by itself.
pub async fn draft_for(pool: &PgPool, project_id: &str) -> Result<bool> {
    let project = projects::get_project(pool, project_id).await?.project;
    if project.instructions.as_deref().is_some_and(|d| !d.trim().is_empty()) {
        return Ok(false);
    }
    let main_link = link_name(pool, project.main_subject_url.as_deref()).await;
    let text = draft(pool, &project.name, project.goal.as_deref(), main_link.as_deref()).await?;
    let kept = sqlx::query(
        "UPDATE app_projects SET instructions = $2 \
         WHERE id = $1 AND deleted_at IS NULL AND (instructions IS NULL OR btrim(instructions) = '')",
    )
    .bind(project_id)
    .bind(&text)
    .execute(pool)
    .await?;
    Ok(kept.rows_affected() > 0)
}

/// What a new project gets by itself: the note of what belongs in it,
/// drafted once, then the one look back over the last year that it was asked
/// for when it was made (`projects::create_project`). A draft that fails does
/// not stop the look back, which then judges by the name and the goal. A
/// look back that fails, or a project made where nothing calls this, is
/// started by the loop ([`spawn`]). Returns how many records were added, or
/// None when there was no look back to run.
pub async fn start_for_new(pool: &PgPool, project_id: &str) -> Result<Option<usize>> {
    if let Err(e) = draft_for(pool, project_id).await {
        tracing::warn!(project = %project_id, error = %e, "project: the note of what belongs was not drafted");
    }
    look_back(pool, project_id).await
}

/// [`start_for_new`] off the request that made the project.
pub fn start_for_new_in_background(pool: PgPool, project_id: String) {
    tokio::spawn(async move {
        match start_for_new(&pool, &project_id).await {
            Ok(Some(filed)) => tracing::info!(project = %project_id, filed, "project: looked back"),
            Ok(None) => {}
            Err(e) => tracing::warn!(project = %project_id, error = %e, "project: the look back failed and will be tried again"),
        }
    });
}

// ── The judge ───────────────────────────────────────────────────────────────

const JUDGE_SYSTEM: &str = "\
You decide which of a person's records belong in one of their projects. You are given the project's name, \
its goal when it has one, a note of what belongs in it when there is one, and numbered records.

For each record choose one:
- close: the record is clearly about this project.
- related: it touches the project's subject, and it is not clear that it is about this project.
- no: anything else.

The project is the person's own. A record about someone else's version of the same thing, such as a \
friend's trip to the same city or another person's remodel, is related at most. So is a record about the \
wider subject that does not bear on this project, a record that only names a person or place the note \
names, and one that only shares a word with the project's name, such as an app or company called the \
same. An ad, a newsletter or a receipt you did not act on for the project is no. When you are unsure \
between close and related, choose related.

For a close or related record, give the reason as a plain phrase of at most twelve words, such as \"The \
tile shop's quote\". Call the person whose records these are \"you\", and anyone else by name, or \"they\".

Answer only with JSON: {\"records\":[{\"n\":1,\"fit\":\"close\",\"why\":\"...\"}]}. Leave out the records \
you answer no for.";

fn judge_prompt(brief: &Brief, records: &[&Candidate]) -> String {
    let mut out = format!("Project: {}\n", brief.name.trim());
    if let Some(goal) = &brief.goal {
        out.push_str(&format!("Goal: {}\n", goal.trim()));
    }
    // A project with no note is judged by its name and goal.
    if !brief.description.trim().is_empty() {
        out.push_str(&format!("What belongs in it: {}\n", brief.description.trim()));
    }
    out.push_str("\nRecords:\n");
    for (n, record) in records.iter().enumerate() {
        let day = record.at.map(|t| format!(", {}", t.format("%Y-%m-%d"))).unwrap_or_default();
        out.push_str(&format!("{}. {}{day}: {}\n", n + 1, kind_word(&record.record_type), record.text));
    }
    out
}

/// The judge's answers for `n` records, read from the first JSON object in
/// the reply. A record the answer leaves out, or gives a fit that is not one
/// of the three, is a no.
fn read_judgment(reply: &str, n: usize) -> Result<Vec<Judged>> {
    #[derive(Deserialize)]
    struct Line {
        n: usize,
        #[serde(default)]
        fit: String,
        #[serde(default)]
        why: Option<String>,
    }
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        records: Vec<Line>,
    }
    let (start, end) = (reply.find('{'), reply.rfind('}'));
    let json = match (start, end) {
        (Some(start), Some(end)) if start < end => &reply[start..=end],
        _ => return Err(Error::Other("The model's answer about which records fit was not JSON.".into())),
    };
    let answer: Answer = serde_json::from_str(json)
        .map_err(|e| Error::Other(format!("The model's answer about which records fit could not be read: {e}")))?;
    let mut out = vec![Judged { fit: Fit::No, why: None }; n];
    for line in answer.records {
        let Some(slot) = line.n.checked_sub(1).and_then(|i| out.get_mut(i)) else { continue };
        let fit = match line.fit.trim().to_lowercase().as_str() {
            "close" => Fit::Close,
            "related" => Fit::Related,
            _ => continue,
        };
        let why = line.why.map(|w| clip(&w, REASON_MAX)).filter(|w| !w.is_empty());
        *slot = Judged { fit, why };
    }
    Ok(out)
}

/// One Lite call: the judgment of the `n` records in `prompt`.
async fn ask_judge(pool: &PgPool, prompt: &str, n: usize) -> Result<Vec<Judged>> {
    let reply = system_completion(pool, ModelSlot::Lite, JUDGE_FEATURE, JUDGE_SYSTEM, prompt, Thinking::Off, 0.0).await?;
    read_judgment(&reply, n)
}

/// Judge each record against the project, [`JUDGE_BATCH`] to a Lite call and
/// [`JUDGE_AT_ONCE`] calls at a time.
async fn judge(pool: &PgPool, brief: &Brief, records: &[&Candidate]) -> Result<Vec<Judged>> {
    let prompts: Vec<(String, usize)> =
        records.chunks(JUDGE_BATCH).map(|batch| (judge_prompt(brief, batch), batch.len())).collect();
    let mut out = Vec::with_capacity(records.len());
    for group in prompts.chunks(JUDGE_AT_ONCE) {
        let calls = group.iter().map(|(prompt, n)| ask_judge(pool, prompt, *n));
        for batch in futures::future::try_join_all(calls).await? {
            out.extend(batch);
        }
    }
    Ok(out)
}

// ── The look back ───────────────────────────────────────────────────────────

/// The records your server never offers for a project: what is in it already
/// and what the person took out of it.
async fn settled(pool: &PgPool, project_id: &str) -> Result<HashSet<Source>> {
    let rows = sqlx::query(
        "SELECT source_table, source_id FROM wiki_refs WHERE entity_type = $1 AND entity_id = $2 AND role = $3 \
         UNION SELECT source_table, source_id FROM wiki_ref_removals WHERE entity_id = $2",
    )
    .bind(PROJECT)
    .bind(project_id)
    .bind(ROLE)
    .fetch_all(pool)
    .await?;
    let mut out = HashSet::with_capacity(rows.len());
    for r in rows {
        out.insert(Source { table: r.try_get("source_table")?, id: r.try_get("source_id")?, exchange: None });
    }
    Ok(out)
}

/// A record the person took out of a project, as the model is shown it.
#[derive(Debug, Clone, PartialEq)]
struct Removed {
    title: String,
    /// The record type, or `conversation`.
    kind: String,
}

/// What each removed record is called and what kind of record it is.
async fn removed_records(pool: &PgPool, urls: &[String]) -> Vec<Removed> {
    let mut names = crate::api::refs::resolve_refs(pool, urls).await;
    urls.iter()
        .map(|url| {
            let kind = crate::api::record_refs::record_table(url).map(|(table, _)| table.trim_start_matches("data_").to_string());
            Removed {
                title: names.remove(url).map(|r| r.title).unwrap_or_else(|| "A record".to_string()),
                kind: kind.unwrap_or_else(|| "conversation".to_string()),
            }
        })
        .collect()
}

/// A look back this run has claimed.
struct Claimed {
    brief: Brief,
    asked_at: DateTime<Utc>,
}

/// Claim a project's unfinished look back, so one run works on it at a time.
/// None when it is finished, another run holds it, or the project is archived.
async fn claim(pool: &PgPool, project_id: &str) -> Result<Option<Claimed>> {
    let row = sqlx::query(
        "UPDATE app_projects SET look_back_tried_at = now() \
         WHERE id = $1 AND look_back IS NOT NULL AND looked_back_at IS NULL \
           AND archived_at IS NULL AND deleted_at IS NULL \
           AND (look_back_tried_at IS NULL OR look_back_tried_at < now() - make_interval(mins => $2)) \
         RETURNING name, goal, instructions, look_back_asked_at",
    )
    .bind(project_id)
    .bind(CLAIM_MINUTES as i32)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let description: Option<String> = row.try_get("instructions")?;
    Ok(Some(Claimed {
        brief: Brief {
            name: row.try_get("name")?,
            goal: row.try_get("goal")?,
            // absent-ok: a project whose note was never drafted, or was
            // cleared, is judged by its name and goal.
            description: description.unwrap_or_default(),
        },
        asked_at: row.try_get("look_back_asked_at")?,
    }))
}

/// File the close matches into the project, each with the judge's reason.
/// [`link_by_model`] leaves out what the person took out, and a project
/// archived during the run gets nothing.
async fn file_close(pool: &PgPool, project_id: &str, candidates: &[Candidate], judged: &[Judged]) -> Result<usize> {
    let mut filed = 0;
    for (candidate, answer) in candidates.iter().zip(judged) {
        if answer.fit != Fit::Close {
            continue;
        }
        // absent-ok: a close match the judge gave no reason for is still filed.
        let why = answer.why.clone().unwrap_or_default();
        if link_by_model(pool, project_id, &candidate.source, &why, candidate.at).await? {
            filed += 1;
        }
    }
    Ok(filed)
}

/// Run a project's look back: find the records of the last year that may
/// fit, judge each one, and add the close matches. It reaches a year ahead
/// too, so an event already on the calendar is covered. Returns how many
/// were added, or None when there was no look back to run. A run that fails
/// keeps its claim for [`CLAIM_MINUTES`], and the loop starts it again after
/// that.
pub async fn look_back(pool: &PgPool, project_id: &str) -> Result<Option<usize>> {
    let Some(Claimed { brief, asked_at }) = claim(pool, project_id).await? else { return Ok(None) };
    let skip = settled(pool, project_id).await?;
    let since = asked_at - Duration::days(LOOK_BACK_DAYS);
    let until = asked_at + Duration::days(AHEAD_DAYS);
    let candidates = shortlist(pool, &brief.queries(), Some(since), until, &skip, LOOK_BACK_MAX).await?;
    let judged = judge(pool, &brief, &candidates.iter().collect::<Vec<_>>()).await?;
    let filed = file_close(pool, project_id, &candidates, &judged).await?;
    // Only the look back this run claimed is finished.
    sqlx::query("UPDATE app_projects SET looked_back_at = now() WHERE id = $1 AND look_back_asked_at = $2")
        .bind(project_id)
        .bind(asked_at)
        .execute(pool)
        .await?;
    Ok(Some(filed))
}

/// The projects whose look back was asked for and has not finished: one
/// that has not run yet, one the server lost, and one that failed. A look
/// back waits here until search is ready, however long that takes, as on a
/// server whose index is still being built.
async fn unfinished(pool: &PgPool) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM app_projects \
         WHERE look_back IS NOT NULL AND looked_back_at IS NULL \
           AND archived_at IS NULL AND deleted_at IS NULL \
         ORDER BY look_back_asked_at",
    )
    .fetch_all(pool)
    .await?)
}

/// Runs every look back that has not finished: one that was never started,
/// one that was running when the server stopped, and one that failed.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(RESUME_EVERY_SECS));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let ids = match unfinished(&pool).await {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::warn!(error = %e, "project records: could not list unfinished look backs");
                    continue;
                }
            };
            for id in ids {
                match look_back(&pool, &id).await {
                    Ok(Some(filed)) => tracing::info!(project = %id, filed, "project records: looked back"),
                    Ok(None) => {}
                    Err(e) => tracing::warn!(project = %id, error = %e, "project records: the look back failed and will be tried again"),
                }
            }
        }
    });
}

// ── New records ─────────────────────────────────────────────────

const FILE_SYSTEM: &str = "\
You file a person's new records into their projects. You are given the projects, each with a handle, its \
name and what belongs in it, and numbered records.

Name a project for a record only when the record is clearly about that project. A record that only \
touches a project's subject belongs to none, and so does one that only names a person or place the \
project names, or only shares a word with its name. Most records belong to none. The projects are the \
person's own: a record about someone else's version of the same thing, such as a friend's trip to the same \
city or another person's remodel, belongs to none. A record may belong to more than one project.

For each record you file, give the reason as a plain phrase of at most twelve words, such as \"The tile \
shop's quote\". Call the person whose records these are \"you\", and anyone else by name, or \"they\".

Answer only with JSON: {\"records\":[{\"n\":1,\"project\":\"P2\",\"why\":\"...\"}]}. Leave out the records \
that belong to no project.";

fn file_prompt(projects: &[crate::sessionize::summaries::ProjectHint], records: &[Candidate]) -> String {
    let mut out = crate::sessionize::summaries::projects_block(projects).trim_start().to_string();
    out.push_str("\nRecords:\n");
    for (n, record) in records.iter().enumerate() {
        let day = record.at.map(|t| format!(", {}", t.format("%Y-%m-%d"))).unwrap_or_default();
        out.push_str(&format!("{}. {}{day}: {}\n", n + 1, kind_word(&record.record_type), record.text));
    }
    out
}

/// One filing the model made: which record, into which project, and why.
#[derive(Debug, Clone, PartialEq)]
struct Filing {
    record: usize,
    project: usize,
    why: String,
}

/// The model's filings, read from the first JSON object in the reply. A
/// record or project number that is not in the prompt is dropped, and a
/// record is filed into a project once.
fn read_filings(reply: &str, records: usize, projects: usize) -> Result<Vec<Filing>> {
    #[derive(Deserialize)]
    struct Line {
        n: usize,
        #[serde(default)]
        project: String,
        #[serde(default)]
        why: Option<String>,
    }
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        records: Vec<Line>,
    }
    let json = match (reply.find('{'), reply.rfind('}')) {
        (Some(start), Some(end)) if start < end => &reply[start..=end],
        _ => return Err(Error::Other("The model's answer about where new records belong was not JSON.".into())),
    };
    let answer: Answer = serde_json::from_str(json)
        .map_err(|e| Error::Other(format!("The model's answer about where new records belong could not be read: {e}")))?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in answer.records {
        let record = line.n.checked_sub(1).filter(|i| *i < records);
        let project = line.project.trim().strip_prefix('P').and_then(|p| p.parse::<usize>().ok()).and_then(|p| p.checked_sub(1)).filter(|i| *i < projects);
        let (Some(record), Some(project)) = (record, project) else { continue };
        if seen.insert((record, project)) {
            // absent-ok: a filing the model gave no reason for is still made.
            out.push(Filing { record, project, why: clip(line.why.as_deref().unwrap_or_default(), REASON_MAX) });
        }
    }
    Ok(out)
}

/// Where [`file_new_records`] has read to: the time your server indexed the
/// last record it read, and that row's id for records indexed in the same
/// instant. Kept in the `semantic-resolution` skill's state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadThrough {
    pub at: DateTime<Utc>,
    #[serde(default)]
    pub id: String,
}

/// What one run of [`file_new_records`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FiledNew {
    /// New records shown to the model.
    pub read: usize,
    /// Records added to a project. One record added to two projects counts twice.
    pub filed: usize,
}

/// The single records search has indexed since `through`, oldest first. A
/// record is read when it becomes searchable, which for a photo or a saved
/// link is after its description is written. Records dated more than
/// [`NEW_RECORD_DAYS`] ago are left out. So is an instance of a repeating
/// calendar event when an earlier run already read an instance of its
/// series: a series is read once.
async fn new_records(pool: &PgPool, through: &ReadThrough) -> Result<(Vec<SearchResult>, Option<ReadThrough>)> {
    let rows = sqlx::query(
        "SELECT id, record_type, record_id, title, preview, occurred_at, created_at FROM search_embeddings \
         WHERE chunk_index = 0 AND record_type = ANY($1) AND (created_at, id) > ($2, $3) \
           AND (occurred_at IS NULL OR occurred_at >= now() - make_interval(days => $4)) \
           AND NOT (record_type = 'calendar_event' AND EXISTS ( \
               SELECT 1 FROM data_calendar_event me \
               JOIN data_calendar_event sib ON sib.series_id = me.series_id AND sib.id <> me.id \
               JOIN search_embeddings seen ON seen.record_type = 'calendar_event' AND seen.record_id = sib.id \
                                          AND seen.chunk_index = 0 \
               WHERE me.id = search_embeddings.record_id AND (seen.created_at, seen.id) <= ($2, $3) \
                 AND sib.started_at >= now() - make_interval(days => $4))) \
         ORDER BY created_at, id LIMIT $5",
    )
    .bind(SINGLE_TYPES.map(str::to_string).to_vec())
    .bind(through.at)
    .bind(&through.id)
    .bind(NEW_RECORD_DAYS as i32)
    .bind(NEW_RECORDS_MAX)
    .fetch_all(pool)
    .await?;
    let last = match rows.last() {
        Some(r) => Some(ReadThrough { at: r.try_get("created_at")?, id: r.try_get("id")? }),
        None => None,
    };
    let mut hits = Vec::with_capacity(rows.len());
    for r in rows {
        let at: Option<DateTime<Utc>> = r.try_get("occurred_at")?;
        hits.push(SearchResult {
            record_type: r.try_get("record_type")?,
            record_id: r.try_get("record_id")?,
            score: 0.0,
            title: r.try_get("title")?,
            preview: r.try_get("preview")?,
            author: None,
            timestamp: at.map(|t| t.to_rfc3339()),
        });
    }
    Ok((hits, last))
}

/// File the filings: each record into each project the model named.
/// [`link_by_model`] leaves out what is already in the project and what the
/// person took out, and files nothing into an archived project.
async fn file_filings(
    pool: &PgPool,
    projects: &[crate::sessionize::summaries::ProjectHint],
    records: &[Candidate],
    filings: &[Filing],
) -> Result<usize> {
    let mut filed = 0;
    for filing in filings {
        let record = &records[filing.record];
        if link_by_model(pool, &projects[filing.project].id, &record.source, &filing.why, record.at).await? {
            filed += 1;
        }
    }
    Ok(filed)
}

/// One Lite call: where the `records` records in `prompt` belong.
async fn ask_filings(pool: &PgPool, prompt: &str, records: usize, projects: usize) -> Result<Vec<Filing>> {
    let reply = system_completion(pool, ModelSlot::Lite, JUDGE_FEATURE, FILE_SYSTEM, prompt, Thinking::Off, 0.0).await?;
    read_filings(&reply, records, projects)
}

/// Add the single records that arrived since the last run to the projects
/// they are clearly about: calendar events, transactions, saved links,
/// documents and photo favorites, for every project that is not archived.
/// `through` is where the last run read to, and it is moved past what this
/// run read. The first run starts from now, because earlier records belong
/// to a look back. With no project, nothing is read and the new records are
/// passed over: a project made later looks back over them.
/// A repeating calendar event is read once, by one instance, and the
/// instances that happen after it is added follow it into the project
/// ([`link_series_instances`]).
/// A model call that fails leaves `through` where it was, so the same
/// records are read again next run.
pub async fn file_new_records(pool: &PgPool, through: &mut Option<ReadThrough>) -> Result<FiledNew> {
    let now = Utc::now();
    let Some(from) = through.clone() else {
        *through = Some(ReadThrough { at: now, id: String::new() });
        return Ok(FiledNew::default());
    };
    let folders = crate::sessionize::summaries::open_projects(pool).await?;
    if folders.is_empty() {
        *through = Some(ReadThrough { at: now, id: String::new() });
        return Ok(FiledNew::default());
    }
    // Before anything is read, so a model call that fails does not hold it up.
    let mut filed = link_series_instances(pool).await?;
    let (hits, last) = new_records(pool, &from).await?;
    let Some(last) = last else { return Ok(FiledNew { read: 0, filed }) };
    let records = one_per_series(pool, describe(pool, hits).await?, &HashSet::new()).await?;

    for group in records.chunks(JUDGE_BATCH * JUDGE_AT_ONCE) {
        let prompts: Vec<(String, &[Candidate])> = group.chunks(JUDGE_BATCH).map(|batch| (file_prompt(&folders, batch), batch)).collect();
        let calls = prompts.iter().map(|(prompt, batch)| ask_filings(pool, prompt, batch.len(), folders.len()));
        let answers = futures::future::try_join_all(calls).await?;
        for ((_, batch), filings) in prompts.iter().zip(&answers) {
            filed += file_filings(pool, &folders, batch, filings).await?;
        }
    }
    *through = Some(last);
    Ok(FiledNew { read: records.len(), filed })
}

// ── The question after similar removals ─────────────────────────────────────

/// How many records the person takes out of a project, of the ones your
/// server added, before your server considers asking, and the most it shows
/// the model.
const REMOVALS_TO_ASK: i64 = 3;
const REMOVALS_SHOWN: usize = 8;

const NARROW_SYSTEM: &str = "\
A person's project gathers the records that fit its description. They took some of the gathered records \
out. You are given the project's name, its goal when it has one, its description, and the records they \
took out.

Decide whether those records have something in common that the description should leave out, such as one \
kind of record, one sender, one shop or one subject. They often do not: a few unrelated records taken out \
is no pattern.

When they do, answer with JSON: {\"common\":\"...\",\"description\":\"...\"}. \"common\" names what they \
share as a short plural phrase that reads after the words \"Stop adding\", such as \"receipts from the \
hardware store\". \"description\" is the description rewritten in two to four plain sentences to the \
person, as \"you\", so that records like these are left out. Keep everything else it says. Refer to a \
person by name, or as \"they\".

When they do not, answer {\"common\":null}.";

fn narrow_prompt(brief: &Brief, removed: &[Removed]) -> String {
    let mut out = format!("Name: {}\n", brief.name.trim());
    if let Some(goal) = &brief.goal {
        out.push_str(&format!("Goal: {}\n", goal.trim()));
    }
    out.push_str(&format!("Description: {}\n\nRecords they took out:\n", brief.description.trim()));
    for record in removed {
        out.push_str(&format!("- {}: {}\n", kind_word(&record.kind), clip(&record.title, 100)));
    }
    out
}

/// What the removed records have in common and the description that leaves
/// such records out, or None when the model found no pattern.
fn read_narrowing(reply: &str) -> Result<Option<(String, String)>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        common: Option<String>,
        #[serde(default)]
        description: Option<String>,
    }
    let json = match (reply.find('{'), reply.rfind('}')) {
        (Some(start), Some(end)) if start < end => &reply[start..=end],
        _ => return Err(Error::Other("The model's answer about the removed records was not JSON.".into())),
    };
    let answer: Answer = serde_json::from_str(json)
        .map_err(|e| Error::Other(format!("The model's answer about the removed records could not be read: {e}")))?;
    let common = answer.common.map(|c| clip(c.trim().trim_end_matches(['.', '?']), 80)).filter(|c| !c.is_empty());
    let (Some(common), Some(description)) = (common, answer.description) else { return Ok(None) };
    Ok(Some((common, read_description(&description)?)))
}

/// Take the removals nobody has asked about, when there are enough of them,
/// and mark them asked so one removal is considered once. Newest first.
async fn take_removals(pool: &PgPool, project_id: &str) -> Result<Vec<Source>> {
    let rows = sqlx::query(
        "UPDATE wiki_ref_removals SET asked_at = now() \
         WHERE entity_id = $1 AND asked_at IS NULL \
           AND (SELECT count(*) FROM wiki_ref_removals WHERE entity_id = $1 AND asked_at IS NULL) >= $2 \
         RETURNING source_table, source_id, created_at",
    )
    .bind(project_id)
    .bind(REMOVALS_TO_ASK)
    .fetch_all(pool)
    .await?;
    let mut taken = Vec::with_capacity(rows.len());
    for r in rows {
        let source = Source { table: r.try_get("source_table")?, id: r.try_get("source_id")?, exchange: None };
        taken.push((r.try_get::<DateTime<Utc>, _>("created_at")?, source));
    }
    taken.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(taken.into_iter().map(|(_, source)| source).collect())
}

/// Give removals back, so a later removal considers them again.
async fn give_back_removals(pool: &PgPool, project_id: &str, removed: &[Source]) -> Result<()> {
    for source in removed {
        sqlx::query("UPDATE wiki_ref_removals SET asked_at = NULL WHERE entity_id = $1 AND source_table = $2 AND source_id = $3")
            .bind(project_id)
            .bind(&source.table)
            .bind(&source.id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Store the question: a `description` suggestion that rests on the removed
/// records. Returns its id, or None when the gate in
/// `suggestions::propose` turned it away. `retry` says whether the removals
/// should be considered again later.
async fn propose_narrowing(
    pool: &PgPool,
    project: &Project,
    removed: &[String],
    common: &str,
    description: String,
) -> Result<(Option<String>, bool)> {
    use crate::api::suggestions::{self, Kind, NewSuggestion, Payload, Proposed, Refused};
    let new = NewSuggestion {
        kind: Kind::Description,
        project_id: Some(project.id.clone()),
        sentence: format!("You took a few records out of {}. Stop adding {common}?", project.name.trim()),
        evidence: suggestions::resolve_evidence(pool, removed).await,
        payload: Payload {
            title: Some(common.to_string()),
            description: Some(description),
            was: project.instructions.clone(),
            ..Default::default()
        },
        until: None,
    };
    Ok(match suggestions::propose(pool, new).await? {
        Proposed::Made(id) => (Some(id), false),
        // The project had its one suggestion today: ask after a later removal.
        Proposed::Refused(Refused::DailyLimit) => (None, true),
        Proposed::Refused(_) => (None, false),
    })
}

/// After the person takes a record your server added out of a project: when
/// they have taken out [`REMOVALS_TO_ASK`] or more since your server last
/// considered it, ask the Lite slot whether those records have something in
/// common, and if they do, ask once in the Inbox whether to stop adding
/// records like them. Accepting writes the description the model proposed
/// (`api::suggestions`). Your server never rewrites a description by itself.
/// Returns the suggestion's id when one was made.
pub async fn ask_about_removals(pool: &PgPool, project_id: &str) -> Result<Option<String>> {
    let project = projects::get_project(pool, project_id).await?.project;
    let description = project.instructions.as_deref().map(str::trim).filter(|d| !d.is_empty());
    // With no note there is nothing to rewrite, so nothing to ask.
    let (Some(description), None) = (description, project.archived_at.as_ref()) else {
        return Ok(None);
    };
    let removed = take_removals(pool, project_id).await?;
    if removed.is_empty() {
        return Ok(None);
    }
    let shown: Vec<String> = removed.iter().take(REMOVALS_SHOWN).map(Source::page).collect();
    let asked = async {
        let brief = Brief { name: project.name.clone(), goal: project.goal.clone(), description: description.to_string() };
        let prompt = narrow_prompt(&brief, &removed_records(pool, &shown).await);
        let reply = system_completion(pool, ModelSlot::Lite, DESCRIPTION_FEATURE, NARROW_SYSTEM, &prompt, Thinking::Off, 0.2).await?;
        match read_narrowing(&reply)? {
            Some((common, rewritten)) => propose_narrowing(pool, &project, &shown, &common, rewritten).await,
            None => Ok((None, false)),
        }
    }
    .await;
    match asked {
        Ok((made, false)) => Ok(made),
        Ok((made, true)) => {
            give_back_removals(pool, project_id, &removed).await?;
            Ok(made)
        }
        // The call failed: the removals are considered again after the next one.
        Err(e) => {
            give_back_removals(pool, project_id, &removed).await?;
            Err(e)
        }
    }
}

/// [`ask_about_removals`] off the request that removed the record.
pub fn ask_about_removals_in_background(pool: PgPool, project_id: String) {
    tokio::spawn(async move {
        match ask_about_removals(&pool, &project_id).await {
            Ok(Some(id)) => tracing::info!(project = %project_id, suggestion = %id, "project records: asked about removed records"),
            Ok(None) => {}
            Err(e) => tracing::warn!(project = %project_id, error = %e, "project records: could not ask about removed records"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::projects::{create_project, update_project, CreateProjectRequest, UpdateProjectRequest};

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    /// A candidate for the record a page names: `/conversation/<id>` is a
    /// session of `record_type`, and `/record/<type>/<id>` names its own.
    fn candidate(url: &str, record_type: &str, title: &str, when: Option<&str>) -> Candidate {
        let id = url.rsplit('/').next().unwrap();
        let source = Source::of_record(record_type, id);
        assert_eq!(source.page(), url, "the page and the record type name one record");
        Candidate { source, record_type: record_type.into(), title: title.into(), text: title.into(), at: when.map(at) }
    }

    /// A project's records as (page, who added it, reason), in the order the project lists them.
    async fn records(pool: &PgPool, project_id: &str) -> Vec<(String, String, Option<String>)> {
        records_of(pool, project_id).await.unwrap().into_iter().map(|i| (i.url, i.added_by, i.reason)).collect()
    }

    fn named(name: &str) -> CreateProjectRequest {
        CreateProjectRequest { name: name.into(), icon: None, accent_color: None, main_subject_url: None, goal: None }
    }

    fn with_goal(name: &str, goal: &str) -> CreateProjectRequest {
        CreateProjectRequest { goal: Some(goal.into()), ..named(name) }
    }

    async fn note(pool: &PgPool, project_id: &str, text: &str) {
        let edit = UpdateProjectRequest { instructions: Some(Some(text.into())), ..Default::default() };
        update_project(pool, project_id, edit).await.unwrap();
    }

    #[test]
    fn a_judgment_is_read_and_what_is_left_out_is_a_no() {
        let reply = "```json\n{\"records\":[{\"n\":1,\"fit\":\"close\",\"why\":\"The tile shop's quote\"},\
                     {\"n\":3,\"fit\":\"Related\",\"why\":\"  \"},{\"n\":4,\"fit\":\"maybe\"},{\"n\":9,\"fit\":\"close\"}]}\n```";
        let read = read_judgment(reply, 4).unwrap();
        assert_eq!(read[0], Judged { fit: Fit::Close, why: Some("The tile shop's quote".into()) });
        assert_eq!(read[1].fit, Fit::No, "a record the answer leaves out is a no");
        assert_eq!(read[2], Judged { fit: Fit::Related, why: None }, "a blank reason is no reason");
        assert_eq!(read[3].fit, Fit::No, "an unknown fit is a no");
        assert!(read_judgment("I could not decide.", 2).is_err(), "prose is not an answer");
        assert_eq!(read_judgment("{\"records\":[]}", 2).unwrap().iter().filter(|j| j.fit != Fit::No).count(), 0);
    }

    #[test]
    fn the_prompts_name_the_project_and_number_the_records() {
        let brief = Brief {
            name: "Kitchen remodel".into(),
            goal: Some("Finish by March".into()),
            description: "Redoing the kitchen with Nick.".into(),
        };
        assert_eq!(brief.queries(), ["Kitchen remodel. Finish by March", "Redoing the kitchen with Nick."]);
        let thread = candidate("/conversation/msess_1", "message_session", "Tile order with Nick", Some("2026-10-03T15:00:00Z"));
        let payment = candidate("/record/financial_transaction/tx_1", "financial_transaction", "Lakeside Tile", None);
        let prompt = judge_prompt(&brief, &[&thread, &payment]);
        assert!(prompt.starts_with("Project: Kitchen remodel\nGoal: Finish by March\nWhat belongs in it: Redoing the kitchen with Nick.\n"));
        assert!(prompt.contains("1. Messages, 2026-10-03: Tile order with Nick\n"));
        assert!(prompt.contains("2. Transaction: Lakeside Tile\n"), "a record with no time has no date");

        // A project with no note is judged by its name and goal.
        let bare = Brief { name: "Model trains".into(), goal: None, description: String::new() };
        assert_eq!(bare.queries(), ["Model trains"]);
        let link = candidate("/record/content_bookmark/bm_1", "content_bookmark", "HO scale track plans", None);
        assert_eq!(judge_prompt(&bare, &[&link]), "Project: Model trains\n\nRecords:\n1. Saved link: HO scale track plans\n");

        assert_eq!(draft_prompt("Kitchen remodel", Some("Finish by March"), Some("Nick")), "Name: Kitchen remodel\nGoal: Finish by March\nMain link: Nick\n");
        assert_eq!(draft_prompt("Model trains", None, None), "Name: Model trains\n");
    }

    #[test]
    fn a_note_is_cleaned_and_an_empty_one_is_refused() {
        assert_eq!(read_description("\"This project is about\n your kitchen.\"").unwrap(), "This project is about your kitchen.");
        assert!(read_description("  \n ").is_err());
        assert_eq!(read_description(&"word ".repeat(400)).unwrap().chars().count(), DESCRIPTION_MAX - 1, "cut, and no trailing space");
    }

    #[test]
    fn every_kind_of_record_is_among_the_first_candidates() {
        let groups = vec![vec!["m1", "m2", "m3", "m4"], vec![], vec!["t1"], vec!["l1", "l2"]];
        assert_eq!(interleave(groups.clone(), 10), ["m1", "t1", "l1", "m2", "l2", "m3", "m4"]);
        assert_eq!(interleave(groups, 4), ["m1", "t1", "l1", "m2"]);
    }

    /// A record is named by its table and id, and by the page it opens on.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_names_its_record(pool: PgPool) {
        let of = |url: &'static str| { let pool = pool.clone(); async move { source_of(&pool, url).await.unwrap() } };
        let thread = of(" /conversation/msess_1?exchange=exch_2 ").await.unwrap();
        assert_eq!((thread.table.as_str(), thread.id.as_str(), thread.exchange.as_deref()), ("data_message_session", "msess_1", Some("exch_2")));
        assert_eq!((thread.page(), thread.url()), ("/conversation/msess_1".to_string(), "/conversation/msess_1?exchange=exch_2".to_string()));
        assert_eq!(of("/conversation/esess_9").await.unwrap().table, "data_email_session");
        assert_eq!(of("/conversation/aud_9").await.unwrap().table, "data_audio_session");
        assert_eq!(of("/browsing/bsess_3").await.unwrap().page(), "/browsing/bsess_3");
        let event = of("/record/calendar_event/ev_1").await.unwrap();
        assert_eq!(event, Source::of_record("calendar_event", "ev_1"));
        assert_eq!(event.url(), "/record/calendar_event/ev_1");
        assert_eq!(Source::of_record("email_session", "es_1").page(), "/conversation/es_1");
        assert!(of("/conversation/unknown_1").await.is_none(), "an id no session table holds names nothing");
        assert!(of("/page/pg_1").await.is_none() && of("/conversation/").await.is_none());
        assert!(is_record_url("/record/calendar_event/ev_1") && is_record_url("/browsing/b") && !is_record_url("/page/pg_1"));
    }

    /// A new project is asked to look back over the last year when it is
    /// made, so the answer to the request already says so. It waits for a run
    /// until one finishes it, however long search takes to be ready, and one
    /// run works on it at a time. An archived project is left alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_new_project_is_asked_to_look_back_and_one_run_claims_it(pool: PgPool) {
        let p = create_project(&pool, with_goal("Kitchen remodel", "Finish the kitchen by March")).await.unwrap();
        assert_eq!(p.look_back.as_deref(), Some(LOOK_BACK));
        assert!(p.looked_back_at.is_none());
        note(&pool, &p.id, "Redoing the kitchen with Nick.").await;
        assert_eq!(unfinished(&pool).await.unwrap(), [p.id.clone()], "the loop runs it if nothing else does");

        // It still waits days later: a look back runs once search is ready.
        sqlx::query("UPDATE app_projects SET look_back_asked_at = now() - interval '9 days' WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        assert_eq!(unfinished(&pool).await.unwrap(), [p.id.clone()]);

        let claimed = claim(&pool, &p.id).await.unwrap().expect("the first run claims it");
        assert_eq!(claimed.brief.queries(), ["Kitchen remodel. Finish the kitchen by March", "Redoing the kitchen with Nick."]);
        assert!(claim(&pool, &p.id).await.unwrap().is_none(), "a second run does not work beside the first");

        // The first run was lost: after the wait another run takes it.
        sqlx::query("UPDATE app_projects SET look_back_tried_at = now() - interval '16 minutes' WHERE id = $1")
            .bind(&p.id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(claim(&pool, &p.id).await.unwrap().is_some());

        // An archived project is left alone by a run and by the loop.
        sqlx::query("UPDATE app_projects SET look_back_tried_at = NULL WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        projects::archive_project(&pool, &p.id).await.unwrap();
        assert!(claim(&pool, &p.id).await.unwrap().is_none());
        assert!(unfinished(&pool).await.unwrap().is_empty());
        projects::unarchive_project(&pool, &p.id).await.unwrap();

        // Once finished there is nothing to run.
        sqlx::query("UPDATE app_projects SET looked_back_at = now() WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        assert_eq!(look_back(&pool, &p.id).await.unwrap(), None);
        assert!(unfinished(&pool).await.unwrap().is_empty());

        // A project with only a name is looked back over too.
        let trains = create_project(&pool, named("Model trains")).await.unwrap();
        let claimed = claim(&pool, &trains.id).await.unwrap().expect("a project with only a name");
        assert_eq!(claimed.brief.queries(), ["Model trains"], "with no note, the name is what is searched for");
    }

    /// A recorded conversation in a project is named by its conversation
    /// page and opens on its day's page, since it has no page of its own.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_recording_opens_on_its_day(pool: PgPool) {
        let p = create_project(&pool, named("Kitchen remodel")).await.unwrap();
        let talk = Source::of_record("audio_session", "aud_walk");
        let thread = Source::of_record("message_session", "msess_tile");
        assert!(link_by_model(&pool, &p.id, &talk, "The walk-through", Some(at("2026-10-03T15:00:00Z"))).await.unwrap());
        assert!(link_by_model(&pool, &p.id, &thread, "The tile order", Some(at("2026-10-02T15:00:00Z"))).await.unwrap());
        let listed = records_of(&pool, &p.id).await.unwrap();
        assert_eq!(listed[0].url, "/conversation/aud_walk", "its page is still how it is named and taken out");
        assert!(listed[0].open_url.as_deref().is_some_and(|u| u.starts_with("/day/day_2026-10-0")), "{:?}", listed[0].open_url);
        assert_eq!(listed[1].open_url, None, "a written conversation opens on its own page");
        projects::remove_project_item(&pool, &p.id, "/conversation/aud_walk").await.unwrap();
        assert_eq!(records_of(&pool, &p.id).await.unwrap().len(), 1);
    }

    /// The look back files the close matches with their reasons, and nothing
    /// else: not a related record, not one you took out, and nothing into an
    /// archived project.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_close_matches_are_filed(pool: PgPool) {
        let p = create_project(&pool, named("Kitchen remodel")).await.unwrap();
        // Your server added the dinner before, and you took it out.
        assert!(file_by_model(&pool, &p.id, "/record/calendar_event/ev_dinner", "At Nick's").await.unwrap());
        projects::remove_project_item(&pool, &p.id, "/record/calendar_event/ev_dinner").await.unwrap();

        let candidates = vec![
            candidate("/conversation/msess_tile", "message_session", "Tile order with Nick", Some("2026-10-03T15:00:00Z")),
            candidate("/record/financial_transaction/tx_tile", "financial_transaction", "Lakeside Tile", None),
            candidate("/record/calendar_event/ev_dinner", "calendar_event", "Dinner at Nick's", None),
            candidate("/conversation/esess_house", "email_session", "David Okafor's new house", None),
        ];
        let judged = vec![
            Judged { fit: Fit::Close, why: Some("The tile order".into()) },
            Judged { fit: Fit::Close, why: None },
            Judged { fit: Fit::Close, why: Some("At Nick's".into()) },
            Judged { fit: Fit::Related, why: Some("Another remodel".into()) },
        ];
        assert_eq!(file_close(&pool, &p.id, &candidates, &judged).await.unwrap(), 2);
        let mut filed = records(&pool, &p.id).await;
        filed.sort();
        assert_eq!(
            filed,
            vec![
                ("/conversation/msess_tile".to_string(), "model".to_string(), Some("The tile order".to_string())),
                ("/record/financial_transaction/tx_tile".to_string(), "model".to_string(), Some(String::new())),
            ]
        );
        assert_eq!(file_close(&pool, &p.id, &candidates, &judged).await.unwrap(), 0, "a second run adds nothing twice");
        let skip = settled(&pool, &p.id).await.unwrap();
        assert!(candidates[..3].iter().all(|c| skip.contains(&c.source)) && !skip.contains(&candidates[3].source));

        // You add a record yourself: it is yours, and one your server filed becomes yours too.
        let add = |url: &'static str| projects::AddProjectItemRequest { url: url.into() };
        let own = projects::add_project_item(&pool, &p.id, add("/record/calendar_event/ev_dinner")).await.unwrap();
        assert_eq!((own.url.as_str(), own.added_by.as_str()), ("/record/calendar_event/ev_dinner", "user"), "what you took out is yours to put back");
        projects::add_project_item(&pool, &p.id, add("/conversation/msess_tile")).await.unwrap();
        let mine: Vec<String> = records(&pool, &p.id).await.into_iter().filter(|r| r.1 == "user").map(|r| r.0).collect();
        assert_eq!(mine.len(), 2);
        // Taking out one you added is not remembered, so your server may file it later.
        projects::remove_project_item(&pool, &p.id, "/record/calendar_event/ev_dinner").await.unwrap();
        assert!(!settled(&pool, &p.id).await.unwrap().contains(&candidates[2].source));
        let detail = projects::get_project(&pool, &p.id).await.unwrap();
        assert_eq!(detail.items.len(), 2, "the project lists its records with what you placed");
        assert!(projects::remove_project_item(&pool, &p.id, "/record/calendar_event/ev_gone").await.is_err());

        projects::archive_project(&pool, &p.id).await.unwrap();
        let late = [candidate("/conversation/msess_late", "message_session", "Grout color", None)];
        assert_eq!(file_close(&pool, &p.id, &late, &judged[..1]).await.unwrap(), 0, "an archived project takes nothing");
    }

    #[test]
    fn filings_are_read_and_a_number_not_in_the_prompt_is_dropped() {
        let reply = "{\"records\":[{\"n\":2,\"project\":\"P1\",\"why\":\"The tile shop's quote\"},\
                     {\"n\":2,\"project\":\"P1\",\"why\":\"again\"},{\"n\":2,\"project\":\" p2\"},\
                     {\"n\":3,\"project\":\"P2\"},{\"n\":9,\"project\":\"P1\"},{\"n\":1,\"project\":\"P7\"},{\"n\":1,\"project\":\"\"}]}";
        let read = read_filings(reply, 3, 2).unwrap();
        assert_eq!(
            read,
            vec![
                Filing { record: 1, project: 0, why: "The tile shop's quote".into() },
                Filing { record: 2, project: 1, why: String::new() },
            ],
            "once per record and project, and only handles and numbers the prompt gave"
        );
        assert!(read_filings("None of these belong anywhere.", 3, 2).is_err());
        assert!(read_filings("{}", 3, 2).unwrap().is_empty(), "no records filed is an answer");

        let folders = [
            crate::sessionize::summaries::ProjectHint { id: "nb_k".into(), name: "Kitchen remodel".into(), instructions: Some("Redoing the kitchen with Nick.".into()) },
            crate::sessionize::summaries::ProjectHint { id: "nb_t".into(), name: "Model trains".into(), instructions: None },
        ];
        let records = [candidate("/record/calendar_event/ev_1", "calendar_event", "Tile shop visit", Some("2026-12-05T15:00:00Z"))];
        assert_eq!(
            file_prompt(&folders, &records),
            "Your projects (a name, then what belongs in it):\nP1. Kitchen remodel: Redoing the kitchen with Nick.\nP2. Model trains\n\nRecords:\n1. Calendar event, 2026-12-05: Tile shop visit\n"
        );
    }

    async fn indexed(pool: &PgPool, record_type: &str, id: &str, title: &str, occurred: &str, created: &str) {
        sqlx::query(
            "INSERT INTO search_embeddings (id, record_type, record_id, model, chunk_index, title, preview, occurred_at, created_at) \
             VALUES ($1 || ':' || $2 || ':0', $1, $2, 'test', 0, $3, $3, now() + $4::interval, now() + $5::interval)",
        )
        .bind(record_type)
        .bind(id)
        .bind(title)
        .bind(occurred)
        .bind(created)
        .execute(pool)
        .await
        .unwrap();
    }

    /// The step reads the single records indexed after where it last read
    /// to, oldest first, and leaves out conversations, other chunks and
    /// records dated long ago. It makes no model call until there is a project
    /// and a record is new.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn new_records_are_read_once_from_where_the_last_run_stopped(pool: PgPool) {
        let mut through = None;
        assert_eq!(file_new_records(&pool, &mut through).await.unwrap(), FiledNew::default());
        let first = through.clone().expect("the first run starts from now");

        indexed(&pool, "calendar_event", "ev_old", "Dentist", "-2 days", "-1 hour").await;
        indexed(&pool, "calendar_event", "ev_tile", "Tile shop visit", "2 days", "10 minutes").await;
        indexed(&pool, "financial_transaction", "tx_tile", "Lakeside Tile", "-1 hour", "20 minutes").await;
        indexed(&pool, "financial_transaction", "tx_2019", "Hardware store", "-400 days", "20 minutes").await;
        indexed(&pool, "message_session", "msess_1", "Tile order with Nick", "-1 hour", "20 minutes").await;
        sqlx::query("UPDATE search_embeddings SET chunk_index = 1, id = id || 'b' WHERE record_id = 'msess_1'").execute(&pool).await.unwrap();

        let (hits, last) = new_records(&pool, &first).await.unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.record_id.as_str()).collect();
        assert_eq!(ids, ["ev_tile", "tx_tile"], "indexed since the last run, dated lately or ahead, oldest first");
        let last = last.expect("where this run read to");
        assert_eq!(last.id, "financial_transaction:tx_tile:0");
        assert!(new_records(&pool, &last).await.unwrap().0.is_empty(), "nothing is read twice");

        // There is no project: the new records are passed over with no call.
        let before = through.clone();
        assert_eq!(file_new_records(&pool, &mut through).await.unwrap(), FiledNew::default());
        assert!(through.as_ref().unwrap().at >= before.unwrap().at);

        // There is a project and nothing is new since then: no call either.
        create_project(&pool, named("Kitchen remodel")).await.unwrap();
        let mut caught_up = Some(last.clone());
        assert_eq!(file_new_records(&pool, &mut caught_up).await.unwrap(), FiledNew::default());
        assert_eq!(caught_up, Some(last), "with nothing new the place is kept");

        let state = serde_json::to_value(&caught_up).unwrap();
        assert_eq!(serde_json::from_value::<Option<ReadThrough>>(state).unwrap(), caught_up, "the place survives the skill's state");
    }

    /// A filing goes into the project the model named, with its reason, and
    /// not into a project you took the record out of. Every project that is
    /// not archived is shown to the model, with or without a goal.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_new_record_is_filed_where_the_model_said(pool: PgPool) {
        let kitchen = create_project(&pool, with_goal("Kitchen remodel", "Finish the kitchen by March")).await.unwrap();
        let trip = create_project(&pool, with_goal("Lake trip", "Book the lake trip")).await.unwrap();
        let trains = create_project(&pool, named("Model trains")).await.unwrap();
        let old = create_project(&pool, named("Old flat")).await.unwrap();
        projects::archive_project(&pool, &old.id).await.unwrap();
        let folders = crate::sessionize::summaries::open_projects(&pool).await.unwrap();
        let mut shown: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
        shown.sort_unstable();
        let mut open = vec![kitchen.id.as_str(), trip.id.as_str(), trains.id.as_str()];
        open.sort_unstable();
        assert_eq!(shown, open);
        let at = |id: &str| folders.iter().position(|f| f.id == id).unwrap();

        let records = [
            candidate("/record/calendar_event/ev_tile", "calendar_event", "Tile shop visit", None),
            candidate("/record/financial_transaction/tx_cabin", "financial_transaction", "Lakeside Cabins", None),
        ];
        // Your server added the cabin to the trip before, and you took it out.
        assert!(link_by_model(&pool, &trip.id, &records[1].source, "The cabin", None).await.unwrap());
        projects::remove_project_item(&pool, &trip.id, &records[1].source.page()).await.unwrap();
        let filings = [
            Filing { record: 0, project: at(&kitchen.id), why: "A visit for the kitchen tile".into() },
            Filing { record: 1, project: at(&trip.id), why: "The cabin deposit".into() },
        ];
        assert_eq!(file_filings(&pool, &folders, &records, &filings).await.unwrap(), 1);
        assert_eq!(
            super::records_of(&pool, &kitchen.id).await.unwrap().into_iter().map(|i| (i.url, i.added_by, i.reason)).collect::<Vec<_>>(),
            vec![("/record/calendar_event/ev_tile".to_string(), "model".to_string(), Some("A visit for the kitchen tile".to_string()))]
        );
        assert!(super::records_of(&pool, &trip.id).await.unwrap().is_empty() && super::records_of(&pool, &trains.id).await.unwrap().is_empty());
    }

    #[test]
    fn a_narrowing_is_read_or_there_is_no_pattern() {
        let reply = "{\"common\":\"receipts from the hardware store.\",\"description\":\"Redoing your kitchen with Nick.\\nLeave out hardware store receipts.\"}";
        assert_eq!(
            read_narrowing(reply).unwrap(),
            Some(("receipts from the hardware store".to_string(), "Redoing your kitchen with Nick. Leave out hardware store receipts.".to_string()))
        );
        assert_eq!(read_narrowing("{\"common\":null}").unwrap(), None);
        assert_eq!(read_narrowing("{\"common\":\"  \",\"description\":\"x\"}").unwrap(), None, "a blank phrase is no pattern");
        assert_eq!(read_narrowing("{\"common\":\"receipts\"}").unwrap(), None, "nothing to write is nothing to ask");
        assert!(read_narrowing("They look unrelated.").is_err());

        let brief = Brief { name: "Kitchen remodel".into(), goal: None, description: "Redoing your kitchen with Nick.".into() };
        let removed = [Removed { title: "Elm Street Hardware".into(), kind: "financial_transaction".into() }];
        assert_eq!(
            narrow_prompt(&brief, &removed),
            "Name: Kitchen remodel\nDescription: Redoing your kitchen with Nick.\n\nRecords they took out:\n- Transaction: Elm Street Hardware\n"
        );
    }

    /// Removals are considered three at a time and each once. The question
    /// is a suggestion that rests on the removed records; saying yes writes
    /// the note, and the question is withdrawn when the note changes first.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_few_removals_make_one_question_and_yes_writes_the_note(pool: PgPool) {
        use crate::api::suggestions;
        let p = create_project(&pool, with_goal("Kitchen remodel", "Finish the kitchen by March")).await.unwrap();
        assert_eq!(ask_about_removals(&pool, &p.id).await.unwrap(), None, "with no note there is nothing to rewrite");
        note(&pool, &p.id, "Redoing your kitchen with Nick.").await;
        let receipts: Vec<String> = (1..=3).map(|n| format!("/record/financial_transaction/tx_{n}")).collect();
        for (n, url) in receipts.iter().enumerate() {
            assert!(file_by_model(&pool, &p.id, url, "A purchase").await.unwrap());
            projects::remove_project_item(&pool, &p.id, url).await.unwrap();
            if n < 2 {
                assert!(take_removals(&pool, &p.id).await.unwrap().is_empty(), "fewer than three is not considered");
            }
        }
        let taken = take_removals(&pool, &p.id).await.unwrap();
        assert_eq!(taken.len(), 3);
        assert!(take_removals(&pool, &p.id).await.unwrap().is_empty(), "a removal is considered once");
        give_back_removals(&pool, &p.id, &taken).await.unwrap();
        assert_eq!(take_removals(&pool, &p.id).await.unwrap().len(), 3, "given back after a failed call");

        // The gate needs a record the question rests on, so one removed
        // record is a real row here.
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('ev_store', 'Hardware store run', now(), now(), 'ev_store', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let project = projects::get_project(&pool, &p.id).await.unwrap().project;
        let removed = vec![Source::of_record("calendar_event", "ev_store").page()];
        let rewritten = "Redoing your kitchen with Nick. Leave out hardware store runs.".to_string();
        let (made, retry) = propose_narrowing(&pool, &project, &removed, "hardware store runs", rewritten.clone()).await.unwrap();
        let id = made.expect("a question in the Inbox");
        assert!(!retry);
        let open = suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].kind, "description");
        assert_eq!(open[0].sentence, "You took a few records out of Kitchen remodel. Stop adding hardware store runs?");
        assert_eq!(open[0].evidence.0[0].route, "/record/calendar_event/ev_store");
        let (again, _) = propose_narrowing(&pool, &project, &removed, "Hardware store runs.", rewritten.clone()).await.unwrap();
        assert!(again.is_none(), "the same pattern is asked about once");

        suggestions::accept(&pool, &id).await.unwrap();
        let after = projects::get_project(&pool, &p.id).await.unwrap().project;
        assert_eq!(after.instructions.as_deref(), Some(rewritten.as_str()), "saying yes writes the note");

        // A second question, then the note changes: it is withdrawn.
        sqlx::query("UPDATE app_suggestions SET created_at = created_at - interval '2 days'").execute(&pool).await.unwrap();
        let (second, _) = propose_narrowing(&pool, &after, &removed, "site visits", "Only the cabinets.".into()).await.unwrap();
        assert!(second.is_some());
        assert_eq!(suggestions::withdraw_settled(&pool).await.unwrap(), 0, "the note has not changed");
        note(&pool, &p.id, "Cabinets and tile only.").await;
        assert_eq!(suggestions::withdraw_settled(&pool).await.unwrap(), 1);

        // An archived project is asked nothing, and its removals are left untaken.
        for n in 7..=9 {
            let url = format!("/record/financial_transaction/tx_{n}");
            file_by_model(&pool, &p.id, &url, "A purchase").await.unwrap();
            projects::remove_project_item(&pool, &p.id, &url).await.unwrap();
        }
        projects::archive_project(&pool, &p.id).await.unwrap();
        assert_eq!(ask_about_removals(&pool, &p.id).await.unwrap(), None);
        assert_eq!(take_removals(&pool, &p.id).await.unwrap().len(), 3);
    }

    async fn event(pool: &PgPool, id: &str, title: &str, series: Option<&str>, starts: &str) {
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider, series_id) \
             VALUES ($1, $2, now() + $4::interval, now() + $4::interval, $1, 'google_calendar', 'google', $3)",
        )
        .bind(id)
        .bind(title)
        .bind(series)
        .bind(starts)
        .execute(pool)
        .await
        .unwrap();
    }

    fn pages(candidates: &[Candidate]) -> Vec<String> {
        candidates.iter().map(|c| c.source.page()).collect()
    }

    /// The model reads one instance of a repeating event: the next one to
    /// come. A series with an instance already in the project, or taken out
    /// of it, is not read at all. Other records pass through in order.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_series_is_offered_once(pool: PgPool) {
        event(&pool, "ev_past", "Tile crew check-in", Some("cal:crew"), "-7 days").await;
        event(&pool, "ev_next", "Tile crew check-in", Some("cal:crew"), "1 day").await;
        event(&pool, "ev_later", "Tile crew check-in", Some("cal:crew"), "8 days").await;
        event(&pool, "ev_club", "Model train club", Some("cal:club"), "2 days").await;
        event(&pool, "ev_club_old", "Model train club", Some("cal:club"), "-5 days").await;
        event(&pool, "ev_visit", "Tile shop visit", None, "3 days").await;
        let offered = || {
            ["ev_past", "ev_later", "ev_visit", "ev_next", "ev_club"]
                .map(|id| candidate(&format!("/record/calendar_event/{id}"), "calendar_event", id, None))
                .to_vec()
        };

        let kept = one_per_series(&pool, offered(), &HashSet::new()).await.unwrap();
        assert_eq!(pages(&kept), ["/record/calendar_event/ev_visit", "/record/calendar_event/ev_next", "/record/calendar_event/ev_club"]);

        let settled = HashSet::from([Source::of_record("calendar_event", "ev_club_old")]);
        let kept = one_per_series(&pool, offered(), &settled).await.unwrap();
        assert_eq!(pages(&kept), ["/record/calendar_event/ev_visit", "/record/calendar_event/ev_next"]);
    }

    /// After your server adds a repeating event to a project, the instances
    /// that happen later follow it, with the same reason. Instances from
    /// before it was added and instances still to come do not. Taking one
    /// instance out stops the series for that project.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn later_instances_follow_a_series_into_its_project(pool: PgPool) {
        let p = create_project(&pool, named("Kitchen remodel")).await.unwrap();
        event(&pool, "ev_before", "Tile crew check-in", Some("cal:crew"), "-7 days").await;
        event(&pool, "ev_first", "Tile crew check-in", Some("cal:crew"), "-2 days").await;
        event(&pool, "ev_ahead", "Tile crew check-in", Some("cal:crew"), "5 days").await;
        assert!(file_by_model(&pool, &p.id, "/record/calendar_event/ev_first", "The tile crew").await.unwrap());
        assert_eq!(link_series_instances(&pool).await.unwrap(), 0);

        // The series was added three days ago, and an instance happened since.
        sqlx::query("UPDATE wiki_refs SET created_at = now() - interval '3 days'").execute(&pool).await.unwrap();
        event(&pool, "ev_since", "Tile crew check-in", Some("cal:crew"), "-1 day").await;
        assert_eq!(link_series_instances(&pool).await.unwrap(), 1);
        let since = records(&pool, &p.id).await.into_iter().find(|r| r.0.ends_with("ev_since")).expect("the later instance is in the project");
        assert_eq!((since.1.as_str(), since.2.as_deref()), ("model", Some("The tile crew")));
        assert_eq!(records(&pool, &p.id).await.len(), 2);
        assert_eq!(link_series_instances(&pool).await.unwrap(), 0);

        projects::remove_project_item(&pool, &p.id, "/record/calendar_event/ev_since").await.unwrap();
        event(&pool, "ev_today", "Tile crew check-in", Some("cal:crew"), "-1 hour").await;
        assert_eq!(link_series_instances(&pool).await.unwrap(), 0, "a series you took an instance of out stays out");
    }

    /// An instance of a series is not read as a new record when an earlier
    /// run already read another instance of it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_instance_of_a_series_already_read_is_not_new(pool: PgPool) {
        event(&pool, "ev_a", "Tile crew check-in", Some("cal:crew"), "1 day").await;
        event(&pool, "ev_b", "Tile crew check-in", Some("cal:crew"), "8 days").await;
        event(&pool, "ev_c", "Model train club", Some("cal:club"), "2 days").await;
        indexed(&pool, "calendar_event", "ev_a", "Tile crew check-in", "1 day", "-1 hour").await;
        indexed(&pool, "calendar_event", "ev_b", "Tile crew check-in", "8 days", "10 minutes").await;
        indexed(&pool, "calendar_event", "ev_c", "Model train club", "2 days", "10 minutes").await;

        let (hits, _) = new_records(&pool, &ReadThrough { at: Utc::now(), id: String::new() }).await.unwrap();
        assert_eq!(hits.iter().map(|h| h.record_id.as_str()).collect::<Vec<_>>(), ["ev_c"]);
    }
}
