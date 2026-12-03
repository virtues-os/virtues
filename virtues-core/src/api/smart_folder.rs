//! Smart folder's setup: the description your server drafts, the examples it
//! shows before it adds anything, and the look back over earlier records.
//!
//! Smart folder (`app_projects.is_adding_automatic`) adds the records that
//! fit a project's description. A person sets it up in a short exchange
//! (owner, 2026-12-03):
//!
//! 1. Your server says what it thinks the project is about ([`draft`]) and
//!    shows a few records in two groups, the ones it would add and the ones
//!    it is not sure of ([`preview`]).
//! 2. The person moves a record between the groups or types a correction,
//!    and your server rewrites the description and shows the records again
//!    ([`revise`], through [`preview`]).
//! 3. One question asks how far back to look ([`Back`]), with an answer
//!    proposed from when the records that fit start.
//! 4. Nothing is added until the person starts it ([`start`]). Then the look
//!    back runs in the background ([`look_back`]) and adds the close matches,
//!    each with its reason.
//!
//! Search on your server finds the candidates ([`shortlist`]) and the Lite
//! slot judges them ([`judge`]): `close`, `related` or no. Only a close match
//! is added. The preview judges a sample of the candidates in one round, so a
//! correction costs a fraction of a cent, and the rough count it shows is an
//! estimate from that sample ([`estimate`]). The look back judges every
//! candidate once.
//!
//! What the look back covers is the record types in [`RECORD_GROUPS`]:
//! conversations, calendar events, transactions, saved links, documents and
//! photo favorites. A single message, email or transcript line is covered by
//! its conversation. A chat with your assistant belongs to one project by its
//! own binding, and pages and files are yours to place.
//!
//! After setup, the `semantic-resolution` skill keeps a Smart folder filled.
//! Its read of each finished conversation files the ones that fit
//! (`sessionize::summaries`), and [`file_new_records`] files the single
//! records that arrived since its last run: it shows the Lite slot every
//! project with Smart folder on and the new records, and adds each record to
//! the projects it is clearly about.
//!
//! A record the person takes out of a project stays out. When they have
//! taken out a few that your server added, [`ask_about_removals`] asks the
//! Lite slot whether those have something in common, and if so asks once in
//! the Inbox whether to stop adding records like them. Accepting writes the
//! description it proposed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use pgvector::Vector;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use virtues_registry::models::ModelSlot;

use crate::api::projects::{self, AddProjectItemRequest, Project};
use crate::error::{Error, Result};
use crate::search::query::{rrf_merge, SearchFilters, SearchResult, SemanticSearchEngine, RRF_K};
use crate::server::AppState;
use crate::types::Timestamp;
use crate::virtues_api::completion::system_completion;
use crate::virtues_api::request::Thinking;

/// The spend tag of a drafted or rewritten description.
pub const DESCRIPTION_FEATURE: &str = "project_description";
/// The spend tag of a judgment of which records fit a project.
pub const JUDGE_FEATURE: &str = "smart_folder";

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
/// The candidates a drafted description is shown, by title.
const HINTS: usize = 12;
/// The preview judges the first [`SAMPLE_TOP`] candidates and
/// [`SAMPLE_SPREAD`] more spread evenly over the rest.
const SAMPLE_TOP: usize = 18;
const SAMPLE_SPREAD: usize = 30;
/// The most records one Lite call judges in the look back, and the calls
/// that run at once. The preview's calls are smaller, so its whole sample is
/// judged in one round and the person waits for one short answer.
const JUDGE_BATCH: usize = 25;
const PREVIEW_BATCH: usize = 12;
const JUDGE_AT_ONCE: usize = 4;
/// The most records the preview shows in each group.
const ADD_SHOWN: usize = 6;
const UNSURE_SHOWN: usize = 4;
/// The most characters of a record the judge is shown.
const RECORD_CHARS: usize = 500;
/// The longest description kept, and the longest reason, in characters.
const DESCRIPTION_MAX: usize = 700;
const REASON_MAX: usize = 140;
/// How often the loop looks for a look back the server lost, how long a run
/// keeps its claim, and how long after the person asked a lost one is still
/// started again.
const RESUME_EVERY_SECS: u64 = 5 * 60;
const CLAIM_MINUTES: i64 = 15;
const RESUME_FOR_HOURS: i64 = 24;

/// How far back the look back goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Back {
    /// Nothing earlier: only what arrives from now on.
    #[serde(rename = "today")]
    Today,
    #[serde(rename = "months_3")]
    Months3,
    #[serde(rename = "year")]
    Year,
    #[serde(rename = "all")]
    All,
}

impl Back {
    pub fn as_str(self) -> &'static str {
        match self {
            Back::Today => "today",
            Back::Months3 => "months_3",
            Back::Year => "year",
            Back::All => "all",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Back::Today, Back::Months3, Back::Year, Back::All].into_iter().find(|b| b.as_str() == s)
    }

    /// The earliest moment the look back covers, counted from when the person
    /// asked. None is no limit.
    pub fn since(self, asked_at: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self {
            Back::Today => Some(asked_at),
            Back::Months3 => Some(asked_at - Duration::days(92)),
            Back::Year => Some(asked_at - Duration::days(366)),
            Back::All => None,
        }
    }

    /// The shortest look back that reaches `first`, the earliest record that
    /// fits.
    pub fn covering(first: DateTime<Utc>, now: DateTime<Utc>) -> Self {
        [Back::Months3, Back::Year]
            .into_iter()
            .find(|b| b.since(now).is_some_and(|since| first >= since))
            .unwrap_or(Back::All)
    }
}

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
    url: String,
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

/// The page of a record the search found.
fn url_for(record_type: &str, id: &str) -> String {
    if CONVERSATION_TYPES.contains(&record_type) {
        format!("/conversation/{id}")
    } else {
        format!("/record/{record_type}/{id}")
    }
}

/// Whether `url` is the page of something Smart folder adds.
fn is_record_page(url: &str) -> bool {
    let id = |prefix: &str| url.strip_prefix(prefix).is_some_and(|rest| !rest.is_empty());
    id("/conversation/") || crate::api::record_refs::record_table(url).is_some_and(|_| url.starts_with("/record/"))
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
    tracing::warn!(error = %e, "smart folder: search failed");
    Error::Other("Search is not ready on your server yet, so Smart folder cannot look for records. Try again in a few minutes.".into())
}

/// The records that may fit, best first: each group of record types searched
/// for each phrasing, within `since..until`, without the pages in `skip`.
async fn shortlist(
    pool: &PgPool,
    queries: &[String],
    since: Option<DateTime<Utc>>,
    until: DateTime<Utc>,
    skip: &HashSet<String>,
    max: usize,
) -> Result<Vec<Candidate>> {
    let queries: Vec<String> = queries.iter().filter(|q| !q.trim().is_empty()).cloned().collect();
    if queries.is_empty() {
        return Ok(Vec::new());
    }
    let engine = SemanticSearchEngine::new(Arc::new(pool.clone()));
    let embedder = crate::search::embedder::searchable_embedder(pool).await.map_err(search_failed)?;
    let vectors = embedder.embed_query_batch(&queries).await.map_err(search_failed)?;

    let mut groups = Vec::with_capacity(RECORD_GROUPS.len());
    for types in RECORD_GROUPS {
        let filters = SearchFilters {
            record_types: types.iter().map(|t| (*t).to_string()).collect(),
            date_after: since.map(|t| t.to_rfc3339()),
            date_before: Some(until.to_rfc3339()),
            ..Default::default()
        };
        let mut lists = Vec::with_capacity(queries.len());
        for (query, vector) in queries.iter().zip(&vectors) {
            let hits = engine
                .recall_and_fuse(&Vector::from(vector.clone()), &crate::search::bm25::tokens(query), &filters, PER_SEARCH)
                .await
                .map_err(search_failed)?;
            lists.push(hits);
        }
        let merged = if lists.len() == 1 { lists.remove(0) } else { rrf_merge(lists, RRF_K, PER_SEARCH as usize) };
        groups.push(merged.into_iter().filter(|hit| !skip.contains(&url_for(&hit.record_type, &hit.record_id))).collect());
    }
    describe(pool, interleave(groups, max)).await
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
                url: url_for(&hit.record_type, &hit.record_id),
                at: hit.timestamp.as_deref().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Utc)),
                record_type: hit.record_type,
                title,
                text,
            }
        })
        .collect())
}

// ── The description ─────────────────────────────────────────────────────────

const DRAFT_SYSTEM: &str = "\
You write the description of a project in an app that keeps one person's messages, email, calendar, \
transactions, saved links, documents, photos and recordings. The description says what belongs in the \
project, and the app uses it to decide which of the person's records to add.

Write two or three plain sentences to the person, as \"you\". Say what the project is about, then which \
records belong: the people, places, shops, events or subjects that mark a record as part of it.

You may be given records that a search matched to the project's name. Some are unrelated. Use one only \
when it is clearly about this project.

State only what the name, the goal, the main link and those records show. Refer to a person by name, or as \
\"they\". Answer with the sentences alone.";

const REVISE_SYSTEM: &str = "\
You rewrite the description of a project in an app that keeps one person's messages, email, calendar, \
transactions, saved links, documents, photos and recordings. The description says what belongs in the \
project, and the app uses it to decide which of the person's records to add.

The person has corrected it. They may have marked records that belong, marked records that do not belong, \
and written a note. Rewrite the description so that it covers what they say belongs and leaves out what \
they say does not. Keep everything else it says.

Write two to four plain sentences to the person, as \"you\". Refer to a person by name, or as \"they\". \
Answer with the sentences alone.";

fn draft_prompt(name: &str, goal: Option<&str>, main_link: Option<&str>, hints: &[Candidate]) -> String {
    let mut out = format!("Name: {}\n", name.trim());
    if let Some(goal) = goal {
        out.push_str(&format!("Goal: {}\n", goal.trim()));
    }
    if let Some(link) = main_link {
        out.push_str(&format!("Main link: {}\n", link.trim()));
    }
    if !hints.is_empty() {
        out.push_str("\nRecords a search matched to the name:\n");
        for hint in hints {
            out.push_str(&format!("- {}: {}\n", kind_word(&hint.record_type), clip(&hint.title, 100)));
        }
    }
    out
}

fn revise_prompt(brief: &Brief, belong: &[String], do_not: &[String], note: Option<&str>) -> String {
    let mut out = format!("Name: {}\n", brief.name.trim());
    if let Some(goal) = &brief.goal {
        out.push_str(&format!("Goal: {}\n", goal.trim()));
    }
    out.push_str(&format!("Description now: {}\n", brief.description.trim()));
    let mut list = |heading: &str, titles: &[String]| {
        if !titles.is_empty() {
            out.push_str(&format!("\n{heading}\n"));
            for title in titles {
                out.push_str(&format!("- {}\n", clip(title, 100)));
            }
        }
    };
    list("Records the person says belong:", belong);
    list("Records the person says do not belong:", do_not);
    if let Some(note) = note {
        out.push_str(&format!("\nThe person's note: {}\n", clip(note, 400)));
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

/// Draft a description from a project's name, goal and main link, and from
/// the titles of the records a search matched to the name when the caller
/// has them.
async fn draft(pool: &PgPool, name: &str, goal: Option<&str>, main_link: Option<&str>, hints: &[Candidate]) -> Result<String> {
    let prompt = draft_prompt(name, goal, main_link, hints);
    let reply = system_completion(pool, ModelSlot::Lite, DESCRIPTION_FEATURE, DRAFT_SYSTEM, &prompt, Thinking::Off, 0.2).await?;
    read_description(&reply)
}

/// Rewrite a description from the person's corrections.
async fn revise(pool: &PgPool, brief: &Brief, belong: &[String], do_not: &[String], note: Option<&str>) -> Result<String> {
    let prompt = revise_prompt(brief, belong, do_not, note);
    let reply = system_completion(pool, ModelSlot::Lite, DESCRIPTION_FEATURE, REVISE_SYSTEM, &prompt, Thinking::Off, 0.2).await?;
    read_description(&reply)
}

/// What a project's main link is called.
async fn link_name(pool: &PgPool, url: Option<&str>) -> Option<String> {
    let url = url?.to_string();
    crate::api::refs::resolve_refs(pool, &[url.clone()]).await.remove(&url).map(|r| r.title)
}

/// The records a draft is shown, found by the name and goal alone. A search
/// that fails gives none: a draft from the name is still a draft.
async fn hints_for(pool: &PgPool, name: &str, goal: Option<&str>, skip: &HashSet<String>) -> Vec<Candidate> {
    let brief = Brief { name: name.to_string(), goal: goal.map(str::to_string), description: String::new() };
    match shortlist(pool, &brief.queries(), None, Utc::now(), skip, HINTS).await {
        Ok(found) => found,
        Err(_) => Vec::new(),
    }
}

/// Draft the description of a project that was made without one, and keep it
/// unless the person wrote one in the meantime. Your server drafts a
/// description once and never rewrites it. This draft is from the name, the
/// goal and the main link alone: nobody asked for it, so no record goes with
/// it. The setup's draft, which the person opens, is also shown the titles
/// of matching records ([`preview`]).
pub async fn draft_for(pool: &PgPool, project_id: &str) -> Result<bool> {
    let project = projects::get_project(pool, project_id).await?.project;
    if project.instructions.as_deref().is_some_and(|d| !d.trim().is_empty()) {
        return Ok(false);
    }
    let main_link = link_name(pool, project.main_subject_url.as_deref()).await;
    let text = draft(pool, &project.name, project.goal.as_deref(), main_link.as_deref(), &[]).await?;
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

/// [`draft_for`] off the request, for a project that was just made.
pub fn draft_in_background(pool: PgPool, project_id: String) {
    tokio::spawn(async move {
        if let Err(e) = draft_for(&pool, &project_id).await {
            tracing::warn!(project = %project_id, error = %e, "smart folder: the description was not drafted");
        }
    });
}

// ── The judge ───────────────────────────────────────────────────────────────

const JUDGE_SYSTEM: &str = "\
You decide which of a person's records belong in one of their projects. You are given the project's name, \
its goal when it has one, a description of what belongs in it, and numbered records.

For each record choose one:
- close: the record is clearly about this project.
- related: it touches the project's subject, and it is not clear that it is about this project.
- no: anything else.

When you are unsure between close and related, choose related. For a close or related record, give the \
reason as a plain phrase of at most twelve words, such as \"The tile shop's quote\". Refer to a person by \
name, or as \"they\".

Answer only with JSON: {\"records\":[{\"n\":1,\"fit\":\"close\",\"why\":\"...\"}]}. Leave out the records \
you answer no for.";

fn judge_prompt(brief: &Brief, records: &[&Candidate]) -> String {
    let mut out = format!("Project: {}\n", brief.name.trim());
    if let Some(goal) = &brief.goal {
        out.push_str(&format!("Goal: {}\n", goal.trim()));
    }
    out.push_str(&format!("What belongs in it: {}\n\nRecords:\n", brief.description.trim()));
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

/// Judge each record against the project, `batch` to a Lite call and
/// [`JUDGE_AT_ONCE`] calls at a time.
async fn judge(pool: &PgPool, brief: &Brief, records: &[&Candidate], batch: usize) -> Result<Vec<Judged>> {
    let prompts: Vec<(String, usize)> =
        records.chunks(batch).map(|batch| (judge_prompt(brief, batch), batch.len())).collect();
    let mut out = Vec::with_capacity(records.len());
    for group in prompts.chunks(JUDGE_AT_ONCE) {
        let calls = group.iter().map(|(prompt, n)| ask_judge(pool, prompt, *n));
        for batch in futures::future::try_join_all(calls).await? {
            out.extend(batch);
        }
    }
    Ok(out)
}

// ── The preview ─────────────────────────────────────────────────────────────

/// Which of `n` candidates the preview judges: the first [`SAMPLE_TOP`], and
/// [`SAMPLE_SPREAD`] spread evenly over the rest.
fn pick_sample(n: usize) -> Vec<usize> {
    if n <= SAMPLE_TOP + SAMPLE_SPREAD {
        return (0..n).collect();
    }
    let rest = n - SAMPLE_TOP;
    (0..SAMPLE_TOP).chain((0..SAMPLE_SPREAD).map(|k| SAMPLE_TOP + k * rest / SAMPLE_SPREAD)).collect()
}

/// Roughly how many candidates the look back would add: the close matches
/// the sample found inside the window, and, for the candidates it did not
/// judge, the share of close matches among the spread part of the sample.
fn estimate(in_window: &[bool], sample: &[usize], fits: &[Fit]) -> i64 {
    let judged: HashSet<usize> = sample.iter().copied().collect();
    let found = sample.iter().zip(fits).filter(|(i, fit)| **fit == Fit::Close && in_window[**i]).count();
    let spread: Vec<Fit> = sample.iter().zip(fits).filter(|(i, _)| **i >= SAMPLE_TOP).map(|(_, fit)| *fit).collect();
    let unjudged = (0..in_window.len()).filter(|i| in_window[*i] && !judged.contains(i)).count();
    if spread.is_empty() || unjudged == 0 {
        return found as i64;
    }
    let share = spread.iter().filter(|fit| **fit == Fit::Close).count() as f64 / spread.len() as f64;
    about(found as f64 + share * unjudged as f64)
}

/// A count rounded the way "About 140 records" is said: to the nearest 5
/// from 20, and to the nearest 10 from 100.
fn about(n: f64) -> i64 {
    let n = n.round() as i64;
    match n {
        ..=19 => n,
        20..=99 => (n + 2) / 5 * 5,
        _ => (n + 5) / 10 * 10,
    }
}

/// What the person sends for a preview. Everything is optional: with nothing,
/// your server uses the project's description, or drafts one, and proposes
/// how far back.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PreviewRequest {
    /// The description as the person has it now. Left out, the project's own
    /// is used, or one is drafted.
    #[serde(default)]
    pub description: Option<String>,
    /// How far back to count. Left out, your server's proposal is used.
    #[serde(default)]
    pub back: Option<Back>,
    /// Records the person said belong, by their pages.
    #[serde(default)]
    pub add: Vec<String>,
    /// Records the person said do not belong.
    #[serde(default)]
    pub leave: Vec<String>,
    /// A correction in the person's words.
    #[serde(default)]
    pub note: Option<String>,
    /// Rewrite the description from `add`, `leave` and `note` before looking.
    #[serde(default)]
    pub revise: bool,
}

/// One record in the preview.
#[derive(Debug, Clone, Serialize)]
pub struct Example {
    pub url: String,
    pub title: String,
    /// The record type, such as `message_session` or `calendar_event`.
    pub kind: String,
    pub occurred_at: Option<Timestamp>,
    /// Why it fits, in the judge's words. None for a record the person chose.
    pub why: Option<String>,
}

/// What Smart folder would do, shown before it does anything.
#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    /// The description the records were judged against: the one sent, the
    /// project's, a draft, or a rewrite.
    pub description: String,
    /// How far back your server proposes, from when the records that fit
    /// start.
    pub proposed_back: Back,
    /// How far back `count` and the examples cover.
    pub back: Back,
    /// Records that would be added: the ones the person chose, then close
    /// matches.
    pub add: Vec<Example>,
    /// Records your server is not sure of. They are not added unless the
    /// person moves them.
    pub unsure: Vec<Example>,
    /// Roughly how many earlier records the look back would add.
    pub count: i64,
    /// The day of the earliest record that fits.
    pub starts_on: Option<NaiveDate>,
}

fn page_of(url: &str) -> String {
    let url = url.trim();
    url.split_once('?').map_or(url, |(page, _)| page).to_string()
}

/// The pages Smart folder never offers for a project: what is in it already
/// and what the person took out of it.
async fn settled_pages(pool: &PgPool, project_id: &str) -> Result<HashSet<String>> {
    let urls: Vec<String> = sqlx::query_scalar(
        "SELECT url FROM app_project_items WHERE project_id = $1 \
         UNION SELECT url FROM app_project_removals WHERE project_id = $1",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await?;
    Ok(urls.iter().map(|u| page_of(u)).collect())
}

/// The records the person chose, as examples: their titles and times.
async fn chosen(pool: &PgPool, urls: &[String]) -> Result<Vec<Example>> {
    let mut names = crate::api::refs::resolve_refs(pool, urls).await;
    let keys: Vec<(String, String)> = urls.iter().filter_map(|u| crate::api::record_refs::record_table(u)).collect();
    let facts = crate::api::record_refs::record_facts(pool, &keys).await?;
    Ok(urls
        .iter()
        .map(|url| {
            let key = crate::api::record_refs::record_table(url);
            let kind = key.as_ref().map(|(table, _)| table.trim_start_matches("data_").to_string());
            Example {
                url: url.clone(),
                title: names.remove(url).map(|r| r.title).unwrap_or_else(|| "A record".to_string()),
                kind: kind.unwrap_or_else(|| "conversation".to_string()),
                occurred_at: key.and_then(|k| facts.get(&k)).and_then(|f| f.at).map(Timestamp::from),
                why: None,
            }
        })
        .collect())
}

fn example(candidate: &Candidate, why: Option<String>) -> Example {
    Example {
        url: candidate.url.clone(),
        title: clip(&candidate.title, 120),
        kind: candidate.record_type.clone(),
        occurred_at: candidate.at.map(Timestamp::from),
        why,
    }
}

const ARCHIVED: &str = "This project is archived. Unarchive it to set up Smart folder.";

fn record_pages(urls: &[String]) -> Result<Vec<String>> {
    let pages: Vec<String> = urls.iter().map(|u| page_of(u)).filter(|u| !u.is_empty()).collect();
    match pages.iter().find(|u| !is_record_page(u)) {
        Some(other) => Err(Error::InvalidInput(format!("Smart folder adds records and conversations, and {other} is neither."))),
        None => Ok(pages),
    }
}

/// Show what Smart folder would add to a project, and add nothing.
pub async fn preview(pool: &PgPool, project_id: &str, req: PreviewRequest) -> Result<Preview> {
    let project = projects::get_project(pool, project_id).await?.project;
    if project.archived_at.is_some() {
        return Err(Error::InvalidInput(ARCHIVED.into()));
    }
    let now = Utc::now();
    let add = record_pages(&req.add)?;
    let leave = record_pages(&req.leave)?;
    let mut skip = settled_pages(pool, project_id).await?;
    skip.extend(add.iter().cloned());
    skip.extend(leave.iter().cloned());

    let filled = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let goal = filled(project.goal.as_deref());
    let mut description = match filled(req.description.as_deref()).or(filled(project.instructions.as_deref())) {
        Some(written) => written,
        None => {
            let main_link = link_name(pool, project.main_subject_url.as_deref()).await;
            let hints = hints_for(pool, &project.name, goal.as_deref(), &skip).await;
            draft(pool, &project.name, goal.as_deref(), main_link.as_deref(), &hints).await?
        }
    };
    let pinned = chosen(pool, &add).await?;
    if req.revise {
        let belong: Vec<String> = pinned.iter().map(|e| e.title.clone()).collect();
        let do_not: Vec<String> = chosen(pool, &leave).await?.into_iter().map(|e| e.title).collect();
        let brief = Brief { name: project.name.clone(), goal: goal.clone(), description };
        description = revise(pool, &brief, &belong, &do_not, filled(req.note.as_deref()).as_deref()).await?;
    }
    let brief = Brief { name: project.name.clone(), goal, description };

    let candidates = shortlist(pool, &brief.queries(), None, now + Duration::days(AHEAD_DAYS), &skip, LOOK_BACK_MAX).await?;
    let sample = pick_sample(candidates.len());
    let shown: Vec<&Candidate> = sample.iter().map(|i| &candidates[*i]).collect();
    let judged = judge(pool, &brief, &shown, PREVIEW_BATCH).await?;
    let fits: Vec<Fit> = judged.iter().map(|j| j.fit).collect();

    let first = shown.iter().zip(&fits).filter(|(_, fit)| **fit == Fit::Close).filter_map(|(c, _)| c.at).min();
    let proposed_back = first.map_or(Back::Today, |first| Back::covering(first, now));
    let back = req.back.unwrap_or(proposed_back);
    // Looking back from today adds nothing earlier, and the examples still
    // show what fits, so the person can judge the description.
    let since = if back == Back::Today { None } else { back.since(now) };
    let inside = |c: &Candidate| since.is_none_or(|since| c.at.is_some_and(|at| at >= since));
    let in_window: Vec<bool> = candidates.iter().map(inside).collect();
    let count = if back == Back::Today { 0 } else { estimate(&in_window, &sample, &fits) };

    let of = |fit: Fit, most: usize| -> Vec<Example> {
        shown
            .iter()
            .zip(&judged)
            .filter(|(c, j)| j.fit == fit && inside(c))
            .take(most)
            .map(|(c, j)| example(c, j.why.clone()))
            .collect()
    };
    let mut adding = pinned;
    adding.extend(of(Fit::Close, ADD_SHOWN));
    Ok(Preview {
        description: brief.description,
        proposed_back,
        back,
        add: adding,
        unsure: of(Fit::Related, UNSURE_SHOWN),
        count,
        starts_on: first.map(|t| t.date_naive()),
    })
}

// ── Starting, and the look back ─────────────────────────────────────────────

/// What the person sends to start Smart folder.
#[derive(Debug, Clone, Deserialize)]
pub struct StartRequest {
    /// The description they accepted or fixed. Left out, the project's own is
    /// kept.
    #[serde(default)]
    pub description: Option<String>,
    pub back: Back,
    /// Records the person said belong. They are added as theirs.
    #[serde(default)]
    pub add: Vec<String>,
    /// Records the person said do not belong. Smart folder never adds them.
    #[serde(default)]
    pub leave: Vec<String>,
}

/// Turn Smart folder on for a project with the description the person
/// accepted, and record how far back to look. Looking back from today is
/// finished at once. For anything earlier the caller starts [`look_back`].
/// Starting again with a longer look back runs it again; what is already in
/// the project, and what the person took out, stays as it is.
pub async fn start(pool: &PgPool, project_id: &str, req: StartRequest) -> Result<Project> {
    let project = projects::get_project(pool, project_id).await?.project;
    if project.archived_at.is_some() {
        return Err(Error::InvalidInput(ARCHIVED.into()));
    }
    let filled = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let Some(description) = filled(req.description.as_deref()).or(filled(project.instructions.as_deref())) else {
        return Err(Error::InvalidInput("Smart folder needs a description of what belongs in this project.".into()));
    };
    let add = record_pages(&req.add)?;
    let leave = record_pages(&req.leave)?;

    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE app_projects \
         SET instructions = $2, is_adding_automatic = true, look_back = $3, look_back_asked_at = now(), \
             look_back_tried_at = NULL, looked_back_at = CASE WHEN $3 = 'today' THEN now() END \
         WHERE id = $1",
    )
    .bind(project_id)
    .bind(&description)
    .bind(req.back.as_str())
    .execute(&mut *tx)
    .await?;
    for url in &leave {
        projects::remember_removal(&mut tx, project_id, url).await?;
    }
    // The description the person just accepted already answers for every
    // record taken out so far, so none of them is asked about later.
    sqlx::query("UPDATE app_project_removals SET asked_at = now() WHERE project_id = $1 AND asked_at IS NULL")
        .bind(project_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for url in add {
        projects::add_project_item(pool, project_id, AddProjectItemRequest { url }).await?;
    }
    Ok(projects::get_project(pool, project_id).await?.project)
}

/// A look back this run has claimed.
struct Claimed {
    brief: Brief,
    back: Back,
    asked_at: DateTime<Utc>,
}

/// Claim a project's unfinished look back, so one run works on it at a time.
/// None when it is finished, another run holds it, or Smart folder is off.
async fn claim(pool: &PgPool, project_id: &str) -> Result<Option<Claimed>> {
    let row = sqlx::query(
        "UPDATE app_projects SET look_back_tried_at = now() \
         WHERE id = $1 AND look_back IS NOT NULL AND looked_back_at IS NULL \
           AND is_adding_automatic AND archived_at IS NULL AND deleted_at IS NULL \
           AND (look_back_tried_at IS NULL OR look_back_tried_at < now() - make_interval(mins => $2)) \
         RETURNING name, goal, instructions, look_back, look_back_asked_at",
    )
    .bind(project_id)
    .bind(CLAIM_MINUTES as i32)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let back: String = row.try_get("look_back")?;
    let description: Option<String> = row.try_get("instructions")?;
    Ok(Some(Claimed {
        brief: Brief {
            name: row.try_get("name")?,
            goal: row.try_get("goal")?,
            // absent-ok: `start` refuses a project without a description, so
            // this is empty only if the person cleared it since. The name
            // and goal still say what belongs.
            description: description.unwrap_or_default(),
        },
        back: Back::parse(&back).ok_or_else(|| Error::Other(format!("Unknown look back {back}")))?,
        asked_at: row.try_get("look_back_asked_at")?,
    }))
}

/// File the close matches into the project, each with the judge's reason.
/// `file_by_model` checks the switch and what the person took out, so a
/// project whose Smart folder was turned off during the run gets nothing.
async fn file_close(pool: &PgPool, project_id: &str, candidates: &[Candidate], judged: &[Judged]) -> Result<usize> {
    let mut filed = 0;
    for (candidate, answer) in candidates.iter().zip(judged) {
        if answer.fit != Fit::Close {
            continue;
        }
        // absent-ok: a close match the judge gave no reason for is still filed.
        let why = answer.why.clone().unwrap_or_default();
        if projects::file_by_model(pool, project_id, &candidate.url, &why).await? {
            filed += 1;
        }
    }
    Ok(filed)
}

/// Run a project's look back: find the earlier records that may fit, judge
/// each one, and add the close matches. Returns how many were added, or None
/// when there was no look back to run. A run that fails keeps its claim for
/// [`CLAIM_MINUTES`], and the loop starts it again after that.
pub async fn look_back(pool: &PgPool, project_id: &str) -> Result<Option<usize>> {
    let Some(Claimed { brief, back, asked_at }) = claim(pool, project_id).await? else { return Ok(None) };
    let filed = if back == Back::Today {
        0
    } else {
        let skip = settled_pages(pool, project_id).await?;
        let until = asked_at + Duration::days(AHEAD_DAYS);
        let candidates = shortlist(pool, &brief.queries(), back.since(asked_at), until, &skip, LOOK_BACK_MAX).await?;
        let judged = judge(pool, &brief, &candidates.iter().collect::<Vec<_>>(), JUDGE_BATCH).await?;
        file_close(pool, project_id, &candidates, &judged).await?
    };
    // Only the look back this run claimed is finished: the person may have
    // started another while it ran.
    sqlx::query("UPDATE app_projects SET looked_back_at = now() WHERE id = $1 AND look_back_asked_at = $2")
        .bind(project_id)
        .bind(asked_at)
        .execute(pool)
        .await?;
    Ok(Some(filed))
}

/// [`look_back`] off the request.
pub fn look_back_in_background(pool: PgPool, project_id: String) {
    tokio::spawn(async move {
        match look_back(&pool, &project_id).await {
            Ok(Some(filed)) => tracing::info!(project = %project_id, filed, "smart folder: looked back"),
            Ok(None) => {}
            Err(e) => tracing::warn!(project = %project_id, error = %e, "smart folder: the look back failed and will be tried again"),
        }
    });
}

/// The projects whose look back was asked for in the last
/// [`RESUME_FOR_HOURS`] and has not finished.
async fn unfinished(pool: &PgPool) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM app_projects \
         WHERE look_back IS NOT NULL AND looked_back_at IS NULL \
           AND is_adding_automatic AND archived_at IS NULL AND deleted_at IS NULL \
           AND look_back_asked_at > now() - make_interval(hours => $1) \
         ORDER BY look_back_asked_at",
    )
    .bind(RESUME_FOR_HOURS as i32)
    .fetch_all(pool)
    .await?)
}

/// Starts again any look back the server lost: one that was running when it
/// stopped, or one whose model call failed.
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
                    tracing::warn!(error = %e, "smart folder: could not list unfinished look backs");
                    continue;
                }
            };
            for id in ids {
                match look_back(&pool, &id).await {
                    Ok(Some(filed)) => tracing::info!(project = %id, filed, "smart folder: looked back"),
                    Ok(None) => {}
                    Err(e) => tracing::warn!(project = %id, error = %e, "smart folder: the look back failed and will be tried again"),
                }
            }
        }
    });
}

// ── New records after setup ─────────────────────────────────────────────────

const FILE_SYSTEM: &str = "\
You file a person's new records into their projects. You are given the projects, each with a handle, its \
name and what belongs in it, and numbered records.

Name a project for a record only when the record is clearly about that project. A record that only \
touches a project's subject belongs to none, and most records belong to none. A record may belong to more \
than one project.

For each record you file, give the reason as a plain phrase of at most twelve words, such as \"The tile \
shop's quote\". Refer to a person by name, or as \"they\".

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
/// [`NEW_RECORD_DAYS`] ago are left out.
async fn new_records(pool: &PgPool, through: &ReadThrough) -> Result<(Vec<SearchResult>, Option<ReadThrough>)> {
    let rows = sqlx::query(
        "SELECT id, record_type, record_id, title, preview, occurred_at, created_at FROM search_embeddings \
         WHERE chunk_index = 0 AND record_type = ANY($1) AND (created_at, id) > ($2, $3) \
           AND (occurred_at IS NULL OR occurred_at >= now() - make_interval(days => $4)) \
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
/// `file_by_model` leaves out what is already in the project and what the
/// person took out, and checks that Smart folder is still on.
async fn file_filings(
    pool: &PgPool,
    projects: &[crate::sessionize::summaries::ProjectHint],
    records: &[Candidate],
    filings: &[Filing],
) -> Result<usize> {
    let mut filed = 0;
    for filing in filings {
        if projects::file_by_model(pool, &projects[filing.project].id, &records[filing.record].url, &filing.why).await? {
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
/// documents and photo favorites, for every project with Smart folder on.
/// `through` is where the last run read to, and it is moved past what this
/// run read. The first run starts from now, because earlier records belong
/// to a look back. With no Smart folder on, nothing is read and the new
/// records are passed over: a project set up later looks back over them.
/// A model call that fails leaves `through` where it was, so the same
/// records are read again next run.
pub async fn file_new_records(pool: &PgPool, through: &mut Option<ReadThrough>) -> Result<FiledNew> {
    let now = Utc::now();
    let Some(from) = through.clone() else {
        *through = Some(ReadThrough { at: now, id: String::new() });
        return Ok(FiledNew::default());
    };
    let folders = crate::sessionize::summaries::smart_folders(pool).await?;
    if folders.is_empty() {
        *through = Some(ReadThrough { at: now, id: String::new() });
        return Ok(FiledNew::default());
    }
    let (hits, last) = new_records(pool, &from).await?;
    let Some(last) = last else { return Ok(FiledNew::default()) };
    let records = describe(pool, hits).await?;

    let mut filed = 0;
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

fn narrow_prompt(brief: &Brief, removed: &[Example]) -> String {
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
async fn take_removals(pool: &PgPool, project_id: &str) -> Result<Vec<String>> {
    let rows = sqlx::query(
        "UPDATE app_project_removals SET asked_at = now() \
         WHERE project_id = $1 AND asked_at IS NULL \
           AND (SELECT count(*) FROM app_project_removals WHERE project_id = $1 AND asked_at IS NULL) >= $2 \
         RETURNING url, created_at",
    )
    .bind(project_id)
    .bind(REMOVALS_TO_ASK)
    .fetch_all(pool)
    .await?;
    let mut taken = Vec::with_capacity(rows.len());
    for r in rows {
        taken.push((r.try_get::<DateTime<Utc>, _>("created_at")?, r.try_get::<String, _>("url")?));
    }
    taken.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(taken.into_iter().map(|(_, url)| url).collect())
}

/// Give removals back, so a later removal considers them again.
async fn give_back_removals(pool: &PgPool, project_id: &str, urls: &[String]) -> Result<()> {
    sqlx::query("UPDATE app_project_removals SET asked_at = NULL WHERE project_id = $1 AND url = ANY($2)")
        .bind(project_id)
        .bind(urls)
        .execute(pool)
        .await?;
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
    let (Some(description), true, None) = (description, project.is_adding_automatic, project.archived_at.as_ref()) else {
        return Ok(None);
    };
    let removed = take_removals(pool, project_id).await?;
    if removed.is_empty() {
        return Ok(None);
    }
    let shown: Vec<String> = removed.iter().take(REMOVALS_SHOWN).cloned().collect();
    let asked = async {
        let brief = Brief { name: project.name.clone(), goal: project.goal.clone(), description: description.to_string() };
        let prompt = narrow_prompt(&brief, &chosen(pool, &shown).await?);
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
            Ok(Some(id)) => tracing::info!(project = %project_id, suggestion = %id, "smart folder: asked about removed records"),
            Ok(None) => {}
            Err(e) => tracing::warn!(project = %project_id, error = %e, "smart folder: could not ask about removed records"),
        }
    });
}

// ── HTTP ────────────────────────────────────────────────────────────────────

/// What the New project dialog sends for a draft, before the project exists.
#[derive(Debug, Clone, Deserialize)]
pub struct DraftRequest {
    pub name: String,
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default)]
    pub main_subject_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Drafted {
    pub text: String,
}

/// POST /api/projects/description-draft - a description for a project that
/// is being made. Nothing is stored.
pub async fn draft_handler(State(state): State<AppState>, Json(req): Json<DraftRequest>) -> Response {
    let pool = state.db.pool();
    let name = req.name.trim();
    if name.is_empty() {
        return Error::InvalidInput("A description is drafted from the project's name. Name it first.".into()).into_response();
    }
    let goal = req.goal.as_deref().map(str::trim).filter(|g| !g.is_empty());
    let main_link = link_name(pool, req.main_subject_url.as_deref().map(str::trim).filter(|u| !u.is_empty())).await;
    match draft(pool, name, goal, main_link.as_deref(), &[]).await {
        Ok(text) => Json(Drafted { text }).into_response(),
        Err(e) => e.into_response(),
    }
}

/// POST /api/projects/:id/smart-folder/preview - what Smart folder would
/// add. Nothing is added or stored.
pub async fn preview_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PreviewRequest>,
) -> Response {
    match preview(state.db.pool(), &id, req).await {
        Ok(found) => Json(found).into_response(),
        Err(e) => e.into_response(),
    }
}

/// POST /api/projects/:id/smart-folder/start - turn Smart folder on with the
/// description the person accepted, and look back in the background.
pub async fn start_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<StartRequest>,
) -> Response {
    let pool = state.db.pool();
    match start(pool, &id, req).await {
        Ok(project) => {
            if project.looked_back_at.is_none() {
                look_back_in_background(pool.clone(), id);
            }
            Json(project).into_response()
        }
        Err(e) => e.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::projects::{create_project, update_project, CreateProjectRequest, UpdateProjectRequest};

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn candidate(url: &str, record_type: &str, title: &str, when: Option<&str>) -> Candidate {
        Candidate { url: url.into(), record_type: record_type.into(), title: title.into(), text: title.into(), at: when.map(at) }
    }

    fn named(name: &str) -> CreateProjectRequest {
        CreateProjectRequest { name: name.into(), icon: None, accent_color: None, main_subject_url: None, goal: None, description: None }
    }

    fn starting(description: Option<&str>, back: Back) -> StartRequest {
        StartRequest { description: description.map(str::to_string), back, add: Vec::new(), leave: Vec::new() }
    }

    #[test]
    fn a_look_back_reaches_the_first_record_that_fits() {
        let now = at("2026-12-03T12:00:00Z");
        assert_eq!(Back::covering(at("2026-10-20T00:00:00Z"), now), Back::Months3);
        assert_eq!(Back::covering(at("2026-03-01T00:00:00Z"), now), Back::Year);
        assert_eq!(Back::covering(at("2024-06-01T00:00:00Z"), now), Back::All);
        assert_eq!(Back::Today.since(now), Some(now), "from today covers nothing earlier");
        assert_eq!(Back::All.since(now), None);
        for back in [Back::Today, Back::Months3, Back::Year, Back::All] {
            assert_eq!(Back::parse(back.as_str()), Some(back));
            assert_eq!(serde_json::to_value(back).unwrap(), serde_json::json!(back.as_str()), "the wire name is the stored name");
        }
    }

    #[test]
    fn the_sample_is_the_first_candidates_and_a_spread_of_the_rest() {
        assert_eq!(pick_sample(7), (0..7).collect::<Vec<_>>(), "a short list is judged whole");
        let picked = pick_sample(300);
        assert_eq!(picked.len(), SAMPLE_TOP + SAMPLE_SPREAD);
        assert_eq!(picked[..SAMPLE_TOP], (0..SAMPLE_TOP).collect::<Vec<_>>()[..]);
        assert!(picked.windows(2).all(|w| w[0] < w[1]) && picked.iter().all(|i| *i < 300), "each once, in order, in range");
        assert!(picked[SAMPLE_TOP + SAMPLE_SPREAD - 1] > 250, "the spread reaches the end of the list");
        let near = pick_sample(SAMPLE_TOP + SAMPLE_SPREAD + 1);
        assert!(near.windows(2).all(|w| w[0] < w[1]), "no candidate is picked twice just past the whole-list size");
    }

    #[test]
    fn the_count_is_estimated_from_the_sample_inside_the_window() {
        // 138 candidates, all inside the window. Of the first 18, 10 are
        // close. Of the 30 spread over the other 120, 3 are close: a tenth
        // of the 90 not judged is 9 more, and 22 is said as about 20.
        let sample = pick_sample(138);
        let fits: Vec<Fit> = (0..sample.len())
            .map(|n| if n < 10 || (SAMPLE_TOP..SAMPLE_TOP + 3).contains(&n) { Fit::Close } else { Fit::No })
            .collect();
        assert_eq!(estimate(&vec![true; 138], &sample, &fits), 20);

        // Only the first five are inside the window: what the sample found
        // there is the count.
        let mut narrow = vec![false; 138];
        narrow[..5].fill(true);
        assert_eq!(estimate(&narrow, &sample, &fits), 5);
        assert_eq!(estimate(&[], &[], &[]), 0);

        assert_eq!((about(7.4), about(23.0), about(138.0), about(996.0)), (7, 25, 140, 1000));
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

        let drafted = draft_prompt("Kitchen remodel", None, Some("Nick"), &[thread.clone()]);
        assert_eq!(drafted, "Name: Kitchen remodel\nMain link: Nick\n\nRecords a search matched to the name:\n- Messages: Tile order with Nick\n");
        assert_eq!(draft_prompt("Model trains", None, None, &[]), "Name: Model trains\n");

        let revised = revise_prompt(&brief, &["Appliance order".into()], &[], Some("also the appliance orders"));
        assert!(revised.contains("Description now: Redoing the kitchen with Nick.\n"));
        assert!(revised.contains("Records the person says belong:\n- Appliance order\n"));
        assert!(!revised.contains("do not belong"), "an empty list has no heading");
        assert!(revised.ends_with("The person's note: also the appliance orders\n"));
    }

    #[test]
    fn a_description_is_cleaned_and_an_empty_one_is_refused() {
        assert_eq!(read_description("\"This project is about\n your kitchen.\"").unwrap(), "This project is about your kitchen.");
        assert!(read_description("  \n ").is_err());
        assert_eq!(read_description(&"word ".repeat(400)).unwrap().chars().count(), DESCRIPTION_MAX - 1, "cut, and no trailing space");
    }

    #[test]
    fn every_kind_of_record_is_among_the_first_candidates() {
        let groups = vec![vec!["m1", "m2", "m3", "m4"], vec![], vec!["t1"], vec!["l1", "l2"]];
        assert_eq!(interleave(groups.clone(), 10), ["m1", "t1", "l1", "m2", "l2", "m3", "m4"]);
        assert_eq!(interleave(groups, 4), ["m1", "t1", "l1", "m2"]);
        assert_eq!(url_for("email_session", "es_1"), "/conversation/es_1");
        assert_eq!(url_for("calendar_event", "ev_1"), "/record/calendar_event/ev_1");
        assert!(is_record_page("/conversation/es_1") && is_record_page("/record/calendar_event/ev_1"));
        assert!(!is_record_page("/page/pg_1") && !is_record_page("/conversation/") && !is_record_page("calendar_event/ev_1"));
        assert!(record_pages(&["/chat/chat_1".into()]).is_err(), "a chat is not something Smart folder adds");
        assert_eq!(record_pages(&["/conversation/msess_1?exchange=exch_2".into()]).unwrap(), ["/conversation/msess_1"]);
    }

    /// A project with only a name gets Smart folder through the setup, with
    /// the description the person accepted. Until then the switch is refused.
    /// What they said belongs is added as theirs, and what they said does not
    /// belong is never added.
    #[sqlx::test(migrations = "./migrations")]
    async fn starting_turns_smart_folder_on_with_the_description(pool: PgPool) {
        let p = create_project(&pool, named("Model trains")).await.unwrap();
        assert!(p.look_back.is_none() && p.looked_back_at.is_none() && !p.is_adding_automatic);
        let switch = || UpdateProjectRequest { is_adding_automatic: Some(true), ..Default::default() };
        let refused = update_project(&pool, &p.id, switch()).await.unwrap_err().to_string();
        assert!(refused.contains("what belongs in this project"), "{refused}");
        assert!(start(&pool, &p.id, starting(None, Back::Today)).await.is_err(), "no description, no start");
        assert!(start(&pool, &p.id, starting(Some("   "), Back::Today)).await.is_err(), "a blank one is none");

        let req = StartRequest {
            add: vec!["/record/financial_transaction/tx_1".into()],
            leave: vec!["/conversation/msess_club?exchange=exch_1".into()],
            ..starting(Some("  Your HO layout and the club's running days.  "), Back::Today)
        };
        let started = start(&pool, &p.id, req).await.unwrap();
        assert_eq!(started.instructions.as_deref(), Some("Your HO layout and the club's running days."));
        assert!(started.is_adding_automatic && !started.is_tracking);
        assert_eq!(started.look_back.as_deref(), Some("today"));
        assert!(started.look_back_asked_at.is_some() && started.looked_back_at.is_some(), "from today is finished at once");

        let items: Vec<(String, String)> =
            sqlx::query_as("SELECT url, added_by FROM app_project_items WHERE project_id = $1").bind(&p.id).fetch_all(&pool).await.unwrap();
        assert_eq!(items, vec![("/record/financial_transaction/tx_1".to_string(), "user".to_string())]);
        assert!(!projects::file_by_model(&pool, &p.id, "/conversation/msess_club", "the club").await.unwrap(), "left out stays out");
        assert!(settled_pages(&pool, &p.id).await.unwrap().contains("/conversation/msess_club"));

        // Set up once, the switch works from the menu again.
        let off = UpdateProjectRequest { is_adding_automatic: Some(false), ..Default::default() };
        assert!(!update_project(&pool, &p.id, off).await.unwrap().is_adding_automatic);
        assert!(update_project(&pool, &p.id, switch()).await.unwrap().is_adding_automatic);

        projects::archive_project(&pool, &p.id).await.unwrap();
        let archived = start(&pool, &p.id, starting(Some("Trains"), Back::Year)).await.unwrap_err().to_string();
        assert!(archived.contains("archived"), "{archived}");
        assert!(start(&pool, "nb_missing", starting(Some("Trains"), Back::Year)).await.is_err());
    }

    /// A project that got Smart folder from its goal keeps its description
    /// when the person starts the look back without sending one, and a look
    /// back over earlier records waits for a run.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_look_back_is_claimed_by_one_run_at_a_time(pool: PgPool) {
        let made = CreateProjectRequest {
            goal: Some("Finish the kitchen by March".into()),
            description: Some("Redoing the kitchen with Nick.".into()),
            ..named("Kitchen remodel")
        };
        let p = create_project(&pool, made).await.unwrap();
        assert_eq!(p.instructions.as_deref(), Some("Redoing the kitchen with Nick."), "a description sent with the project is kept");
        assert!(p.is_adding_automatic && p.look_back.is_none(), "a goal turns Smart folder on, and nothing has looked back");
        assert!(claim(&pool, &p.id).await.unwrap().is_none(), "nothing to run before the person starts it");

        let started = start(&pool, &p.id, starting(None, Back::Year)).await.unwrap();
        assert_eq!(started.instructions.as_deref(), Some("Redoing the kitchen with Nick."));
        assert!(started.looked_back_at.is_none(), "a look back over a year is not finished by starting it");
        assert_eq!(unfinished(&pool).await.unwrap(), [p.id.clone()]);

        let claimed = claim(&pool, &p.id).await.unwrap().expect("the first run claims it");
        assert_eq!(claimed.back, Back::Year);
        assert_eq!(claimed.brief.queries(), ["Kitchen remodel. Finish the kitchen by March", "Redoing the kitchen with Nick."]);
        assert!(claim(&pool, &p.id).await.unwrap().is_none(), "a second run does not work beside the first");

        // The first run was lost: after the wait another run takes it.
        sqlx::query("UPDATE app_projects SET look_back_tried_at = now() - interval '16 minutes' WHERE id = $1")
            .bind(&p.id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(claim(&pool, &p.id).await.unwrap().is_some());

        // Smart folder turned off: nothing runs, and the loop lets it be.
        let off = UpdateProjectRequest { is_adding_automatic: Some(false), is_tracking: Some(false), ..Default::default() };
        update_project(&pool, &p.id, off).await.unwrap();
        sqlx::query("UPDATE app_projects SET look_back_tried_at = NULL WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        assert!(claim(&pool, &p.id).await.unwrap().is_none());
        assert!(unfinished(&pool).await.unwrap().is_empty());

        // Starting again asks again, and from today finishes at once.
        let again = start(&pool, &p.id, starting(None, Back::Today)).await.unwrap();
        assert!(again.is_adding_automatic && again.looked_back_at.is_some());
        assert_eq!(look_back(&pool, &p.id).await.unwrap(), None, "a finished look back has nothing to run");
    }

    /// The look back files the close matches with their reasons, and nothing
    /// else: not a related record, not one you took out, and nothing once
    /// Smart folder is off.
    #[sqlx::test(migrations = "./migrations")]
    async fn only_close_matches_are_filed(pool: PgPool) {
        let made = CreateProjectRequest { goal: Some("Finish the kitchen by March".into()), ..named("Kitchen remodel") };
        let p = create_project(&pool, made).await.unwrap();
        let leave = StartRequest { leave: vec!["/record/calendar_event/ev_dinner".into()], ..starting(Some("Redoing the kitchen."), Back::Year) };
        start(&pool, &p.id, leave).await.unwrap();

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
        let filed: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT url, added_by, reason FROM app_project_items WHERE project_id = $1 ORDER BY sort_order")
                .bind(&p.id)
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            filed,
            vec![
                ("/conversation/msess_tile".to_string(), "model".to_string(), Some("The tile order".to_string())),
                ("/record/financial_transaction/tx_tile".to_string(), "model".to_string(), Some(String::new())),
            ]
        );
        assert_eq!(file_close(&pool, &p.id, &candidates, &judged).await.unwrap(), 0, "a second run adds nothing twice");
        let skip = settled_pages(&pool, &p.id).await.unwrap();
        assert!(candidates[..3].iter().all(|c| skip.contains(&c.url)) && !skip.contains(&candidates[3].url));

        let off = UpdateProjectRequest { is_adding_automatic: Some(false), is_tracking: Some(false), ..Default::default() };
        update_project(&pool, &p.id, off).await.unwrap();
        let late = [candidate("/conversation/msess_late", "message_session", "Grout color", None)];
        assert_eq!(file_close(&pool, &p.id, &late, &judged[..1]).await.unwrap(), 0, "Smart folder is off");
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
    /// records dated long ago. It makes no model call until a Smart folder is
    /// on and a record is new.
    #[sqlx::test(migrations = "./migrations")]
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

        // No Smart folder is on: the new records are passed over with no call.
        let before = through.clone();
        assert_eq!(file_new_records(&pool, &mut through).await.unwrap(), FiledNew::default());
        assert!(through.as_ref().unwrap().at >= before.unwrap().at);

        // A Smart folder is on and nothing is new since then: no call either.
        let made = CreateProjectRequest { goal: Some("Finish the kitchen by March".into()), ..named("Kitchen remodel") };
        create_project(&pool, made).await.unwrap();
        let mut caught_up = Some(last.clone());
        assert_eq!(file_new_records(&pool, &mut caught_up).await.unwrap(), FiledNew::default());
        assert_eq!(caught_up, Some(last), "with nothing new the place is kept");

        let state = serde_json::to_value(&caught_up).unwrap();
        assert_eq!(serde_json::from_value::<Option<ReadThrough>>(state).unwrap(), caught_up, "the place survives the skill's state");
    }

    /// A filing goes into the project the model named, with its reason, and
    /// not into a project you took the record out of.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_new_record_is_filed_where_the_model_said(pool: PgPool) {
        let kitchen = create_project(&pool, CreateProjectRequest { goal: Some("Finish the kitchen by March".into()), ..named("Kitchen remodel") })
            .await
            .unwrap();
        let trip = create_project(&pool, CreateProjectRequest { goal: Some("Book the lake trip".into()), ..named("Lake trip") }).await.unwrap();
        create_project(&pool, named("Model trains")).await.unwrap();
        let folders = crate::sessionize::summaries::smart_folders(&pool).await.unwrap();
        assert_eq!(folders.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), [kitchen.id.as_str(), trip.id.as_str()], "only Smart folders");

        let records = [
            candidate("/record/calendar_event/ev_tile", "calendar_event", "Tile shop visit", None),
            candidate("/record/financial_transaction/tx_cabin", "financial_transaction", "Lakeside Cabins", None),
        ];
        // Your server added the cabin to the trip before, and you took it out.
        assert!(projects::file_by_model(&pool, &trip.id, &records[1].url, "The cabin").await.unwrap());
        projects::remove_project_item(&pool, &trip.id, &records[1].url).await.unwrap();
        let filings = [
            Filing { record: 0, project: 0, why: "A visit for the kitchen tile".into() },
            Filing { record: 1, project: 1, why: "The cabin deposit".into() },
        ];
        assert_eq!(file_filings(&pool, &folders, &records, &filings).await.unwrap(), 1);
        let filed: Vec<(String, String, String, Option<String>)> =
            sqlx::query_as("SELECT project_id, url, added_by, reason FROM app_project_items").fetch_all(&pool).await.unwrap();
        assert_eq!(
            filed,
            vec![(kitchen.id.clone(), "/record/calendar_event/ev_tile".to_string(), "model".to_string(), Some("A visit for the kitchen tile".to_string()))]
        );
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
        let removed = [Example {
            url: "/record/financial_transaction/tx_1".into(),
            title: "Elm Street Hardware".into(),
            kind: "financial_transaction".into(),
            occurred_at: None,
            why: None,
        }];
        assert_eq!(
            narrow_prompt(&brief, &removed),
            "Name: Kitchen remodel\nDescription: Redoing your kitchen with Nick.\n\nRecords they took out:\n- Transaction: Elm Street Hardware\n"
        );
    }

    /// Removals are considered three at a time and each once. A setup marks
    /// the ones before it considered. The question is a suggestion that rests
    /// on the removed records; accepting writes the description, and it is
    /// withdrawn when you change the description yourself.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_few_removals_make_one_question_and_accepting_writes_the_description(pool: PgPool) {
        use crate::api::suggestions;
        let made = CreateProjectRequest {
            goal: Some("Finish the kitchen by March".into()),
            description: Some("Redoing your kitchen with Nick.".into()),
            ..named("Kitchen remodel")
        };
        let p = create_project(&pool, made).await.unwrap();
        let receipts: Vec<String> = (1..=3).map(|n| format!("/record/financial_transaction/tx_{n}")).collect();
        for (n, url) in receipts.iter().enumerate() {
            assert!(projects::file_by_model(&pool, &p.id, url, "A purchase").await.unwrap());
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
        let removed = vec!["/record/calendar_event/ev_store".to_string()];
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
        assert_eq!(after.instructions.as_deref(), Some(rewritten.as_str()), "accepting writes the description");

        // A second question, then you edit the description yourself: it is withdrawn.
        sqlx::query("UPDATE app_suggestions SET created_at = created_at - interval '2 days'").execute(&pool).await.unwrap();
        let (second, _) = propose_narrowing(&pool, &after, &removed, "site visits", "Only the cabinets.".into()).await.unwrap();
        assert!(second.is_some());
        assert_eq!(suggestions::withdraw_settled(&pool).await.unwrap(), 0, "the description has not changed");
        let edit = UpdateProjectRequest { instructions: Some(Some("Cabinets and tile only.".into())), ..Default::default() };
        update_project(&pool, &p.id, edit).await.unwrap();
        assert_eq!(suggestions::withdraw_settled(&pool).await.unwrap(), 1);
        let reason: String = sqlx::query_scalar("SELECT withdrawn_reason FROM app_suggestions WHERE status = 'withdrawn'").fetch_one(&pool).await.unwrap();
        assert_eq!(reason, "You changed the description yourself.");

        // Setting Smart folder up again answers for every removal so far.
        for n in 4..=6 {
            let url = format!("/record/financial_transaction/tx_{n}");
            projects::file_by_model(&pool, &p.id, &url, "A purchase").await.unwrap();
            projects::remove_project_item(&pool, &p.id, &url).await.unwrap();
        }
        start(&pool, &p.id, starting(None, Back::Today)).await.unwrap();
        assert!(take_removals(&pool, &p.id).await.unwrap().is_empty(), "a setup settles the removals before it");

        // With Smart folder off there is nothing to ask.
        let off = UpdateProjectRequest { is_adding_automatic: Some(false), is_tracking: Some(false), ..Default::default() };
        update_project(&pool, &p.id, off).await.unwrap();
        assert_eq!(ask_about_removals(&pool, &p.id).await.unwrap(), None);
    }
}
