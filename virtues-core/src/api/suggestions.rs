//! Suggestions: one change at a time your server offers you, from a
//! conversation's summary (`crate::sessionize::summaries`).
//!
//! A task suggestion (`task`) adds a task when you accept it. A question
//! about a name (`who`) is answered with a choice instead ([`answer`]): who a
//! first name several people share means in conversations with one person.
//! A question after similar removals (`description`) is made when you take
//! several records your server added out of a project and they have
//! something in common (`crate::api::project_records::ask_about_removals`).
//! Saying yes writes the note of what belongs in the project that your
//! server proposed, so records like them stop being added.
//! "Not now" sets any of them aside. Delete ([`delete`]) also takes its
//! words out and keeps only what stops it coming back. Nothing here changes
//! your data until you accept or answer.
//!
//! Your server never suggests adding a record to a project, since Smart
//! folder adds it or nothing does, and never suggests archiving one, since
//! only the person archives (owner, 2026-12-02).
//!
//! A task suggestion may be about a project, or about none: something a
//! skill heard that sounded like a request, with the recording it rests on.
//!
//! The gate is in this module, not in the prompt. Before a suggestion is
//! stored it must pass every check in [`propose`]:
//!
//! - It names at least one record it rests on. The caller resolves evidence
//!   from real rows, so its text is written by the server, never the model.
//! - Its key is new. The key is built here from the kind, the project and what
//!   the suggestion is about, and it is unique across every status, so
//!   something you accepted, set aside or deleted is never suggested again.
//!   A deleted suggestion keeps only a hash of its key ([`deleted_key`]).
//! - Its project is not archived, and the owner's Settings switch for
//!   suggestions is on. With no project, only the Settings switch applies.
//! - It is the only one made for its project today. With no project there is
//!   no daily limit.
//! - A task suggestion does not repeat a task you already have open, or one
//!   already offered from the same record in other words ([`same_task`]).
//!   No task is offered from a record you deleted a task suggestion from.
//!
//! An open suggestion withdraws itself once life settles it
//! ([`withdraw_settled`]): you added the task yourself, your server learned
//! who a name means, its project was archived or deleted, or its moment
//! passed. It leaves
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

/// What accepting a suggestion does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Who,
    Description,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Who => "who",
            Kind::Description => "description",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "task" => Some(Kind::Task),
            "who" => Some(Kind::Who),
            "description" => Some(Kind::Description),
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

/// The most characters of a record's own words an evidence line quotes.
const QUOTE_CHARS: usize = 100;

/// Turn what was cited into evidence lines written from real rows: a record
/// as `/record/<kind>/<id>` or `<kind>/<id>`, or a page, chat, person, place
/// or organization route. Anything that does not resolve is left out.
pub(crate) async fn resolve_evidence(pool: &PgPool, cited: &[String]) -> Vec<Evidence> {
    let tz = crate::api::profile::get_timezone(pool)
        .await
        .ok()
        .flatten()
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Tz::UTC);
    let mut out: Vec<Evidence> = Vec::new();
    for raw in cited {
        let c = raw.trim().trim_matches(|ch| matches!(ch, '[' | ']' | '"' | '\'' | '`')).trim();
        // A record is `/record/<kind>/<id>`, or `<kind>/<id>` with the prefix
        // dropped. Any other route (`/page/…`, `/person/…`) is an app route.
        let record = c.strip_prefix("/record/").or_else(|| (!c.starts_with('/')).then_some(c));
        let found = if let Some((kind, id)) = record.and_then(|r| r.split_once('/')).filter(|(_, id)| !id.is_empty()) {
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
        if out.len() >= MAX_EVIDENCE {
            break;
        }
    }
    out
}

/// One record as an evidence line: what kind of record, its day, and the
/// words that name it. `None` when the row is gone.
async fn record_evidence(pool: &PgPool, tz: &chrono_tz::Tz, record_type: &str, id: &str) -> Option<Evidence> {
    let record = crate::api::records::get_record(pool, record_type, id).await.ok()?;
    let row = &record.row;
    let named = ["subject", "title", "item_name", "merchant_name", "place_name", "page_title", "workout_type", "summary", "body_preview", "body", "text", "name"]
        .iter()
        .find_map(|k| row.get(*k).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
        .map(|s| quote(s, QUOTE_CHARS));
    let when = row
        .get(&record.timestamp_column)
        .and_then(serde_json::Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(tz).format("%b %-d").to_string());
    let text = match (when, named) {
        (Some(w), Some(n)) => format!("{}, {w}: {n}", record.display_name),
        (Some(w), None) => format!("{}, {w}", record.display_name),
        (None, Some(n)) => format!("{}: {n}", record.display_name),
        (None, None) => record.display_name.clone(),
    };
    Some(Evidence { text, route: format!("/record/{}/{}", record.record_type, record.record_id) })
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

/// What a suggestion carries beyond its kind: the task to add, or the name a
/// `who` question asks about and the conversation it was heard in (`route`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Payload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_on: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// For `who`: the first name asked about, as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
    /// For `who`: the person the conversation was with. The answer holds in
    /// conversations with them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_person_id: Option<String>,
    /// For `who`: the people who have that first name, each with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<WhoOption>,
    /// For `description`: the note of what belongs in the project that
    /// accepting writes. `title` says what the records you removed have in
    /// common.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// For `description`: the project's note when this was suggested. Once
    /// the project's differs, the suggestion is withdrawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

/// One person a `who` question offers: their name and their strongest tie
/// to the person the conversation was with, in the server's words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhoOption {
    pub person_id: String,
    pub name: String,
    pub why: String,
}

/// A suggestion the pass wants to make. What it is about, which the key is
/// built from, comes from the payload: a task's title, a record's route, or a
/// `who` question's name and person.
#[derive(Debug, Clone)]
pub struct NewSuggestion {
    pub kind: Kind,
    /// The project it is about. Only a `task` or a `who` may have none.
    pub project_id: Option<String>,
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
    ProjectClosed,
    SuggestionsOff,
    Repeat,
    DailyLimit,
    HaveTask,
}

impl Refused {
    pub fn reason(&self) -> &'static str {
        match self {
            Refused::NoEvidence => "A suggestion needs at least one record it rests on.",
            Refused::EmptySentence => "A suggestion needs a sentence of one line.",
            Refused::MissingTitle => "A task suggestion needs the task's title.",
            Refused::ProjectClosed => "That project is archived or does not exist.",
            Refused::SuggestionsOff => "Suggestions are off for this project.",
            Refused::Repeat => "This was suggested before. The person already accepted it or set it aside.",
            Refused::DailyLimit => "There has been a suggestion for this today already. No more are made until tomorrow.",
            Refused::HaveTask => "The person already has an open task like this.",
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
    /// The project it is about, when it is about one.
    pub project_id: Option<String>,
    pub project_name: Option<String>,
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
    pub project_id: Option<String>,
}

/// The key for a suggestion: its kind, its project, and what it is about,
/// folded so that small differences in wording ("Reply to Maya", "reply to
/// maya.") make the same key.
pub fn key(kind: Kind, project_id: Option<&str>, about: &str) -> String {
    format!("{}:{}:{}", kind.as_str(), project_id.unwrap_or_default(), fold(about))
}

/// What a deleted suggestion keeps of its key: a hash, which still matches
/// the same suggestion made again but holds none of its words.
fn deleted_key(key: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("deleted:{}", hex::encode(Sha256::digest(key.as_bytes())))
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

/// Words too small to tell two tasks apart.
const SMALL_WORDS: &[&str] =
    &["a", "an", "the", "to", "for", "of", "on", "in", "at", "with", "and", "your", "my", "this", "that", "from", "by", "about"];

/// Whether two task titles that rest on the same record name one task. A
/// second read words a task differently ("Bring the chairs", then "Bring the
/// chairs for Lena"), so each title is compared as its leading verb and the
/// words after it, without the small ones. They are one task when the words
/// after the verb are the same, or when the verbs match and every word of
/// one title is in the other.
fn same_task(a: &str, b: &str) -> bool {
    let parts = |s: &str| -> (String, Vec<String>) {
        let folded = fold(s);
        let mut words = folded.split(' ').filter(|w| !SMALL_WORDS.contains(w)).map(str::to_string);
        let verb = words.next().unwrap_or_default();
        let mut rest: Vec<String> = words.collect();
        rest.sort();
        rest.dedup();
        (verb, rest)
    };
    let ((verb_a, a), (verb_b, b)) = (parts(a), parts(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    a == b || (verb_a == verb_b && short.iter().all(|w| long.contains(w)))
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
        // One question per name and person, ever.
        Kind::Who => match (new.payload.word.as_deref(), new.payload.with_person_id.as_deref()) {
            (Some(word), Some(with)) if !word.trim().is_empty() && new.payload.options.len() >= 2 => format!("{word} {with}"),
            _ => return Ok(Proposed::Refused(Refused::MissingTitle)),
        },
        // One suggestion for each thing removed records have in common. It
        // needs a project and the description to write.
        Kind::Description => {
            let filled = |s: &Option<String>| s.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            match (filled(&new.payload.title), filled(&new.payload.description), new.project_id.as_deref()) {
                (Some(common), Some(_), Some(project)) if !project.trim().is_empty() => common,
                _ => return Ok(Proposed::Refused(Refused::MissingTitle)),
            }
        }
    };
    let project_id = new.project_id.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if let Some(project_id) = project_id {
        // Virtues Tracking is not read here: a suggestion may name any
        // project that is not archived, tracked or not.
        let open: Option<bool> =
            sqlx::query_scalar("SELECT archived_at IS NULL FROM app_projects WHERE id = $1 AND deleted_at IS NULL")
                .bind(project_id)
                .fetch_optional(pool)
                .await?;
        if open != Some(true) {
            return Ok(Proposed::Refused(Refused::ProjectClosed));
        }
    }
    if !owner_is_suggesting(pool).await? {
        return Ok(Proposed::Refused(Refused::SuggestionsOff));
    }

    let key = key(new.kind, project_id, &about);
    let seen: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_suggestions WHERE key = $1 OR key = $2)")
        .bind(&key)
        .bind(deleted_key(&key))
        .fetch_one(pool)
        .await?;
    if seen {
        return Ok(Proposed::Refused(Refused::Repeat));
    }

    // A project takes one suggestion a day. Outside a project there is no
    // daily limit: what a suggestion rests on has been read by then, so one
    // refused here would never be offered again.
    if let Some(project_id) = project_id {
        let made_today: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM app_suggestions WHERE project_id = $1 AND created_at >= $2)",
        )
        .bind(project_id)
        .bind(local_day_start(pool).await?)
        .fetch_one(pool)
        .await?;
        if made_today {
            return Ok(Proposed::Refused(Refused::DailyLimit));
        }
    }

    match new.kind {
        Kind::Task => {
            let raw = new.payload.title.as_deref().unwrap_or_default();
            let title = fold(raw);
            let open: Vec<String> = sqlx::query_scalar(
                "SELECT title FROM app_tasks WHERE closed_at IS NULL",
            )
            .fetch_all(pool)
            .await?;
            if open.iter().any(|t| fold(t) == title) {
                return Ok(Proposed::Refused(Refused::HaveTask));
            }
            // A later read of a conversation words its task differently, so
            // the key does not catch it. A task already offered from the same
            // record, whatever became of it, is not offered again.
            let routes: Vec<&str> = new.evidence.iter().map(|e| e.route.as_str()).collect();
            let offered: Vec<String> = sqlx::query_scalar(
                "SELECT payload->>'title' FROM app_suggestions \
                 WHERE kind = 'task' AND payload->>'title' IS NOT NULL \
                   AND EXISTS (SELECT 1 FROM jsonb_array_elements(evidence) e WHERE e->>'route' = ANY($1))",
            )
            .bind(&routes)
            .fetch_all(pool)
            .await?;
            if offered.iter().any(|t| same_task(t, raw)) {
                return Ok(Proposed::Refused(Refused::Repeat));
            }
            // A deleted task suggestion keeps no title to compare, so no
            // task is offered again from a record you deleted one from.
            let deleted_from: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM app_suggestions \
                  WHERE kind = 'task' AND status = 'deleted' \
                    AND EXISTS (SELECT 1 FROM jsonb_array_elements(evidence) e WHERE e->>'route' = ANY($1)))",
            )
            .bind(&routes)
            .fetch_one(pool)
            .await?;
            if deleted_from {
                return Ok(Proposed::Refused(Refused::Repeat));
            }
        }
        Kind::Who | Kind::Description => {}
    }

    let evidence: Vec<Evidence> = new.evidence.into_iter().take(MAX_EVIDENCE).collect();
    let id = generate_id(PREFIX, &[&key]);
    // The unique key is the last word on a repeat: two passes racing for the
    // same suggestion store it once.
    let stored = sqlx::query(
        "INSERT INTO app_suggestions (id, key, kind, project_id, sentence, evidence, payload, until)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (key) DO NOTHING",
    )
    .bind(&id)
    .bind(&key)
    .bind(new.kind.as_str())
    .bind(project_id)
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
/// project that is open when they are about one.
pub async fn list_open(pool: &PgPool) -> Result<Vec<Suggestion>> {
    Ok(sqlx::query_as::<_, Suggestion>(
        "SELECT s.id, s.kind, s.project_id, t.name AS project_name, s.sentence, s.evidence, s.payload,
                s.until, s.created_at
           FROM app_suggestions s
           LEFT JOIN app_projects t ON t.id = s.project_id
          WHERE s.status = 'open'
            AND (s.until IS NULL OR s.until > now())
            AND (s.project_id IS NULL OR (t.deleted_at IS NULL AND t.archived_at IS NULL))
          ORDER BY s.created_at DESC",
    )
    .fetch_all(pool)
    .await?)
}

/// The open suggestion with this id, or `NotFound`.
async fn get_open(pool: &PgPool, id: &str) -> Result<Suggestion> {
    sqlx::query_as::<_, Suggestion>(
        "SELECT s.id, s.kind, s.project_id, t.name AS project_name, s.sentence, s.evidence, s.payload,
                s.until, s.created_at
           FROM app_suggestions s
           LEFT JOIN app_projects t ON t.id = s.project_id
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
    if kind == Kind::Who {
        return Err(Error::InvalidInput("A question about a name is answered by choosing who it is.".into()));
    }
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
        Ok(task_id) => Ok(Accepted { kind: s.kind, task_id, project_id: s.project_id }),
        Err(e) => {
            sqlx::query("UPDATE app_suggestions SET status = 'open', decided_at = NULL WHERE id = $1 AND status = 'accepted'")
                .bind(id)
                .execute(pool)
                .await?;
            Err(e)
        }
    }
}

/// What answering a `who` question did.
#[derive(Debug, Clone, Serialize)]
pub struct Answered {
    /// The person the name now means with the person the conversation was
    /// with. None when you said it was someone else.
    pub person_id: Option<String>,
    /// Conversations your server reads again with the answer.
    pub read_again: u64,
}

/// The answer to a `who` question that says the name means you.
pub const ME: &str = "me";

/// Answer a `who` question. With a person, the name means them in
/// conversations with the person the question was about: an alias scoped to
/// that person (`api::aliases`), and the recent conversations with them that
/// named it are read again. [`ME`] is you, on your own person page, and the
/// name is not asked about with them again. With none, it was someone else,
/// and nothing is written.
pub async fn answer(pool: &PgPool, id: &str, person_id: Option<&str>) -> Result<Answered> {
    let s = get_open(pool, id).await?;
    if s.kind != Kind::Who.as_str() {
        return Err(Error::InvalidInput("Only a question about a name is answered with a choice.".into()));
    }
    let (Some(word), Some(with)) = (s.payload.word.clone(), s.payload.with_person_id.clone()) else {
        return Err(Error::InvalidInput("The question has no name to answer.".into()));
    };
    // Your page is made only for a question that can be answered.
    let you = match person_id {
        Some(ME) => Some(crate::api::me::ensure_self_person(pool).await?.ok_or_else(|| {
            Error::InvalidInput("Your server doesn't know your name yet. Add it in Settings, then answer again.".into())
        })?),
        _ => None,
    };
    let person_id = you.as_deref().or(person_id);
    if let Some(pid) = person_id.filter(|_| you.is_none()) {
        if !s.payload.options.iter().any(|o| o.person_id == pid) {
            return Err(Error::InvalidInput("Choose one of the people the question offers.".into()));
        }
    }
    let status = if person_id.is_some() { "accepted" } else { "dismissed" };
    let mut tx = pool.begin().await?;
    let claimed: Option<String> = sqlx::query_scalar(
        "UPDATE app_suggestions SET status = $2, decided_at = now() WHERE id = $1 AND status = 'open' RETURNING id",
    )
    .bind(id)
    .bind(status)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Err(Error::NotFound(format!("No open suggestion {id}")));
    }
    if let Some(pid) = person_id {
        crate::api::aliases::add(&mut tx, "person", pid, &word, Some(&with), crate::api::aliases::MADE_BY_ANSWER).await?;
    }
    tx.commit().await?;
    let read_again = match person_id {
        Some(pid) => crate::sessionize::about::read_again(pool, &with, &word, pid).await?,
        None => 0,
    };
    Ok(Answered { person_id: person_id.map(str::to_string), read_again })
}

/// Do what an accepted suggestion says. Returns the task it made.
async fn act(pool: &PgPool, s: &Suggestion, kind: Kind) -> Result<Option<String>> {
    match kind {
        Kind::Task => {
            let title = s.payload.title.clone().ok_or_else(|| Error::InvalidInput("The suggestion has no title".into()))?;
            let new = crate::api::tasks::NewTask {
                title,
                due_on: s.payload.due_on,
                project_id: s.project_id.clone(),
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
            Ok(made.into_iter().next().map(|t| t.id))
        }
        // `accept` turns a question away before it gets here; it is answered.
        Kind::Who => Err(Error::InvalidInput("A question about a name is answered by choosing who it is.".into())),
        Kind::Description => {
            let description =
                s.payload.description.clone().ok_or_else(|| Error::InvalidInput("The suggestion has no description".into()))?;
            let written = sqlx::query("UPDATE app_projects SET instructions = $2 WHERE id = $1 AND deleted_at IS NULL")
                .bind(&s.project_id)
                .bind(description.trim())
                .execute(pool)
                .await?;
            if written.rows_affected() == 0 {
                return Err(Error::NotFound("That project is gone.".into()));
            }
            Ok(None)
        }
    }
}

/// Not now: set the suggestion aside. It is never made again.
pub async fn dismiss(pool: &PgPool, id: &str) -> Result<()> {
    get_open(pool, id).await?;
    decide(pool, id, "dismissed").await
}

/// Delete a suggestion you have not accepted. It leaves the Inbox like one
/// set aside, and its words go: the sentence and the task, name or
/// description it carried are emptied, each evidence line keeps only its
/// record's route, and the key becomes [`deleted_key`]. The row stays so the
/// same suggestion is not made again.
pub async fn delete(pool: &PgPool, id: &str) -> Result<()> {
    let key: Option<String> =
        sqlx::query_scalar("SELECT key FROM app_suggestions WHERE id = $1 AND status IN ('open', 'dismissed', 'withdrawn')")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    let Some(key) = key else {
        return Err(Error::NotFound(format!("No suggestion to delete {id}")));
    };
    sqlx::query(
        "UPDATE app_suggestions SET status = 'deleted', decided_at = COALESCE(decided_at, now()), \
                key = $2, sentence = '', payload = '{}'::jsonb, withdrawn_reason = NULL, \
                evidence = (SELECT coalesce(jsonb_agg(jsonb_build_object('route', e->>'route', 'text', '')), '[]'::jsonb) \
                              FROM jsonb_array_elements(evidence) e) \
          WHERE id = $1",
    )
    .bind(id)
    .bind(deleted_key(&key))
    .execute(pool)
    .await?;
    Ok(())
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
    payload: sqlx::types::Json<Payload>,
    until: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    /// Its project is archived. False when it has no project or the project is gone.
    project_archived: bool,
    project_gone: bool,
    /// Its project's note of what belongs in it now.
    project_description: Option<String>,
}

/// Why an open suggestion no longer applies, in one sentence to you, or
/// `None` while it still does. `known` is whether a `who` question's name
/// already means someone with that person.
fn settled(s: &OpenRow, now: DateTime<Utc>, titles: &[(String, DateTime<Utc>, bool)], known: bool) -> Option<&'static str> {
    if s.project_gone {
        return Some("The project was deleted.");
    }
    match Kind::parse(&s.kind) {
        _ if s.project_archived => return Some("The project was archived."),
        Some(Kind::Task) => {
            let title = fold(s.payload.title.as_deref().unwrap_or_default());
            // A task like it that is open now, or that you made after the
            // suggestion and may have finished already.
            if !title.is_empty() && titles.iter().any(|(t, made, open)| fold(t) == title && (*open || *made >= s.created_at)) {
                return Some("You added this task yourself.");
            }
        }
        Some(Kind::Who) if known => return Some("Your server already knows who that is."),
        Some(Kind::Description) => {
            let trimmed = |s: &Option<String>| s.as_deref().map(str::trim).unwrap_or_default().to_string();
            if trimmed(&s.project_description) != trimmed(&s.payload.was) {
                return Some("What belongs in the project changed.");
            }
        }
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
        "SELECT s.id, s.kind, s.payload, s.until, s.created_at,
                (t.deleted_at IS NULL AND t.archived_at IS NOT NULL) AS project_archived,
                (s.project_id IS NOT NULL AND (t.id IS NULL OR t.deleted_at IS NOT NULL)) AS project_gone,
                t.instructions AS project_description
           FROM app_suggestions s
           LEFT JOIN app_projects t ON t.id = s.project_id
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
        // A question is settled once the name already means someone with
        // that person: you answered it elsewhere, or added the alias.
        let known = match Kind::parse(&s.kind) {
            Some(Kind::Who) => {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM wiki_aliases WHERE lower(alias) = lower($1) AND with_person_id = $2)",
                )
                .bind(s.payload.word.as_deref().unwrap_or_default())
                .bind(s.payload.with_person_id.as_deref().unwrap_or_default())
                .fetch_one(pool)
                .await?
            }
            _ => false,
        };
        if let Some(reason) = settled(s, now, &titles, known) {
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

/// What answering a question sends: the person the name means, or none for
/// someone else.
#[derive(Debug, Deserialize)]
pub struct AnswerRequest {
    pub person_id: Option<String>,
}

/// POST /api/suggestions/:id/answer
pub async fn answer_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<AnswerRequest>,
) -> Response {
    match answer(state.db.pool(), &id, body.person_id.as_deref()).await {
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

/// `DELETE /api/suggestions/:id`.
pub async fn delete_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match delete(state.db.pool(), &id).await {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => e.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn project(pool: &PgPool, id: &str) {
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ($1, 'Spanish lessons')")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    fn task(project_id: &str, title: &str) -> NewSuggestion {
        NewSuggestion {
            kind: Kind::Task,
            project_id: Some(project_id.into()),
            sentence: format!("{title}?"),
            evidence: vec![Evidence { text: "Email from Maya, Nov 24".into(), route: "/record/communication_email/e1".into() }],
            payload: Payload { title: Some(title.into()), ..Default::default() },
            until: None,
        }
    }

    /// Two titles name one task when the words after the verb are the same,
    /// or the verbs match and one title's words are all in the other.
    #[test]
    fn a_task_worded_again_is_the_same_task() {
        assert!(same_task("Bring the folding chairs", "Bring the folding chairs for Lena Park"));
        assert!(same_task("Bring the folding chairs for Lena", "Bring the folding chairs"));
        assert!(same_task("Send Nick the slides", "Email the slides to Nick"), "another verb, the same words after it");
        assert!(same_task("Call Maya", "Call Maya about the invoice"));
        assert!(!same_task("Book flights to Denver", "Book a hotel in Denver"), "two things to book");
        assert!(!same_task("Call Maya", "Email Maya the invoice"), "another verb and more to it");
        assert!(!same_task("Bring the chairs", "Bring the tables"));
        assert!(!same_task("Call", "Call Maya"), "nothing after the verb to compare");
    }

    /// A second read of a conversation words its task differently. The gate
    /// refuses it, also once you set the first aside; another task from the
    /// same conversation, and the same words from another record, pass.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_already_offered_from_a_record_is_not_offered_again(pool: PgPool) {
        let from = |route: &str, title: &str| NewSuggestion {
            kind: Kind::Task,
            project_id: None,
            sentence: format!("A possible task from your messages: {title}"),
            evidence: vec![Evidence { text: "Messages with Lena Park".into(), route: route.into() }],
            payload: Payload { title: Some(title.into()), ..Default::default() },
            until: None,
        };
        let chat = "/record/message_session/ms_1";
        let Proposed::Made(first) = propose(&pool, from(chat, "Bring the folding chairs")).await.unwrap() else { panic!("offered") };
        let again = propose(&pool, from(chat, "Bring the folding chairs for Lena Park")).await.unwrap();
        assert_eq!(again, Proposed::Refused(Refused::Repeat));
        dismiss(&pool, &first).await.unwrap();
        let after = propose(&pool, from(chat, "Bring the folding chairs for Lena")).await.unwrap();
        assert_eq!(after, Proposed::Refused(Refused::Repeat), "set aside, and not offered again in other words");
        assert!(matches!(propose(&pool, from(chat, "Book the hall for Saturday")).await.unwrap(), Proposed::Made(_)));
        let other = propose(&pool, from("/record/message_session/ms_2", "Bring the folding chairs for Lena")).await.unwrap();
        assert!(matches!(other, Proposed::Made(_)), "another conversation is another request");
    }

    /// A task may be suggested with no project. Your server never suggests
    /// filing a record or archiving a project: neither kind exists, and the
    /// table takes neither.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_may_have_no_project_and_filing_and_archiving_are_never_suggested(pool: PgPool) {
        for word in ["file", "archive"] {
            assert_eq!(Kind::parse(word), None, "your server never suggests {word}");
            let stored = sqlx::query(
                "INSERT INTO app_suggestions (id, key, kind, project_id, sentence, evidence, payload) \
                 VALUES ('sug_' || $1, $1 || ':nb_none:x', $1, NULL, 'Do it?', \
                         '[{\"text\": \"Recording, 5:40 pm\", \"route\": \"/record/communication_transcription/tr_1\"}]'::jsonb, '{}'::jsonb)",
            )
            .bind(word)
            .execute(&pool)
            .await;
            let refused = stored.expect_err("the table takes neither kind").to_string();
            assert!(refused.contains("app_suggestions_kind_check"), "{refused}");
        }
        let loose = NewSuggestion { project_id: None, ..task("nb_none", "Bring the charger") };
        assert!(matches!(propose(&pool, loose).await.unwrap(), Proposed::Made(_)));
        assert_eq!(key(Kind::Task, None, "Bring the charger."), "task::bring the charger");

        // The owner's switch turns these off too.
        sqlx::query("UPDATE app_assistant_profile SET is_suggesting = false").execute(&pool).await.unwrap();
        let off = NewSuggestion { project_id: None, ..task("nb_none", "Water the ferns") };
        assert_eq!(propose(&pool, off).await.unwrap(), Proposed::Refused(Refused::SuggestionsOff));
    }

    fn who(word: &str) -> NewSuggestion {
        let option = |id: &str, name: &str| WhoOption { person_id: id.into(), name: name.into(), why: "Not seen with Lena Park".into() };
        NewSuggestion {
            kind: Kind::Who,
            project_id: None,
            sentence: format!("Who is \u{201c}{word}\u{201d} in your messages with Lena Park?"),
            evidence: vec![Evidence { text: "Messages with Lena Park".into(), route: "/record/message_session/ms_1".into() }],
            payload: Payload {
                route: Some("/record/message_session/ms_1".into()),
                word: Some(word.into()),
                with_person_id: Some("person_lena".into()),
                options: vec![option("person_theo_m", "Theo Marsh"), option("person_theo_a", "Theo Alvarez")],
                ..Default::default()
            },
            until: None,
        }
    }

    /// A question about a name is asked once, is not accepted with a plain
    /// tap, and is answered with one of the people it offers: that writes an
    /// alias that holds with Lena and marks the recent conversations with her
    /// that named the name to be read again, apart from one the person
    /// chosen takes part in. "Someone else" writes nothing.
    /// Every name is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_question_about_a_name_is_answered_with_a_choice(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, \
                                               source_provider, participant_ids, summarized_at) \
             VALUES ('ms_1', 'ms_1', now() - interval '3 hours', now() - interval '2 hours', 3, \
                     E'Lena Park: Theo lands at six\nYou: Great\nLena Park: See you there', true, 'imessage', '{person_lena}', now())",
        )
        .execute(&pool)
        .await
        .unwrap();
        // A group conversation Theo Marsh takes part in: the name heads his
        // own lines there.
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, \
                                               source_provider, participant_ids, summarized_at) \
             VALUES ('ms_group', 'ms_group', now() - interval '5 hours', now() - interval '4 hours', 3, \
                     E'Theo Marsh: Running late\nLena Park: No rush\nYou: See you soon', true, 'imessage', \
                     '{person_lena,person_theo_m}', now())",
        )
        .execute(&pool)
        .await
        .unwrap();
        let Proposed::Made(id) = propose(&pool, who("Theo")).await.unwrap() else { panic!("asked") };
        assert_eq!(propose(&pool, who("Theo")).await.unwrap(), Proposed::Refused(Refused::Repeat), "asked once");
        assert!(accept(&pool, &id).await.is_err(), "a question is answered, not accepted");
        assert!(answer(&pool, &id, Some("person_nobody")).await.is_err(), "only a person it offers");

        let done = answer(&pool, &id, Some("person_theo_m")).await.unwrap();
        assert_eq!((done.person_id.as_deref(), done.read_again), (Some("person_theo_m"), 1));
        let alias: (String, String, Option<String>, String) =
            sqlx::query_as("SELECT entity_id, alias, with_person_id, made_by FROM wiki_aliases").fetch_one(&pool).await.unwrap();
        assert_eq!(alias, ("person_theo_m".into(), "Theo".into(), Some("person_lena".into()), "answer".into()));
        let read: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT summarized_at FROM data_message_session WHERE id = 'ms_1'").fetch_one(&pool).await.unwrap();
        assert!(read.is_none(), "the conversation is read again");
        let group: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT summarized_at FROM data_message_session WHERE id = 'ms_group'").fetch_one(&pool).await.unwrap();
        assert!(group.is_some(), "a conversation Theo Marsh takes part in is not read again");

        let Proposed::Made(other) = propose(&pool, who("Sam")).await.unwrap() else { panic!("asked") };
        let none = answer(&pool, &other, None).await.unwrap();
        assert_eq!(none.person_id, None);
        let aliases: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_aliases").fetch_one(&pool).await.unwrap();
        assert_eq!(aliases, 1, "someone else writes nothing");
    }

    /// A question withdraws itself once the name already means someone with
    /// that person. Every name is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_question_settled_elsewhere_withdraws_itself(pool: PgPool) {
        let Proposed::Made(id) = propose(&pool, who("Theo")).await.unwrap() else { panic!("asked") };
        sqlx::query(
            "INSERT INTO wiki_aliases (id, entity_type, entity_id, alias, with_person_id, made_by) \
             VALUES ('alias_1', 'person', 'person_theo_a', 'theo', 'person_lena', 'you')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(withdraw_settled(&pool).await.unwrap(), 1);
        let (status, reason): (String, Option<String>) =
            sqlx::query_as("SELECT status, withdrawn_reason FROM app_suggestions WHERE id = $1").bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!((status.as_str(), reason.as_deref()), ("withdrawn", Some("Your server already knows who that is.")));
    }

    #[test]
    fn small_differences_in_wording_make_one_key() {
        assert_eq!(key(Kind::Task, Some("nb_1"), "Reply to Maya."), key(Kind::Task, Some("nb_1"), "reply  to maya"));
        assert_ne!(key(Kind::Task, Some("nb_1"), "Reply to Maya"), key(Kind::Who, Some("nb_1"), "Reply to Maya"));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_suggestion_set_aside_is_never_made_again(pool: PgPool) {
        project(&pool, "nb_sp").await;
        let Proposed::Made(id) = propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap() else {
            panic!("the first suggestion passes the gate");
        };
        dismiss(&pool, &id).await.unwrap();
        // A day later the pass tries the same thing in other words.
        sqlx::query("UPDATE app_suggestions SET created_at = now() - interval '2 days'").execute(&pool).await.unwrap();
        let again = propose(&pool, task("nb_sp", "reply to Maya.")).await.unwrap();
        assert_eq!(again, Proposed::Refused(Refused::Repeat));
    }

    /// A deleted suggestion keeps none of its words and is not made again,
    /// in the same words or, from the same record, in others.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_deleted_suggestion_keeps_no_words_and_is_never_made_again(pool: PgPool) {
        project(&pool, "nb_sp").await;
        let Proposed::Made(id) = propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap() else {
            panic!("the first suggestion passes the gate");
        };
        delete(&pool, &id).await.unwrap();

        let (status, key, sentence, payload, evidence): (String, String, String, serde_json::Value, serde_json::Value) =
            sqlx::query_as("SELECT status, key, sentence, payload, evidence FROM app_suggestions WHERE id = $1")
                .bind(&id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "deleted");
        assert!(key.starts_with("deleted:") && !key.contains("maya"), "{key}");
        assert_eq!(sentence, "");
        assert_eq!(payload, serde_json::json!({}));
        assert!(evidence.as_array().unwrap().iter().all(|e| e["text"] == "" && e["route"].as_str().is_some_and(|r| !r.is_empty())));
        assert!(list_open(&pool).await.unwrap().iter().all(|s| s.id != id), "it leaves the Inbox");

        sqlx::query("UPDATE app_suggestions SET created_at = now() - interval '2 days'").execute(&pool).await.unwrap();
        assert_eq!(propose(&pool, task("nb_sp", "reply to Maya.")).await.unwrap(), Proposed::Refused(Refused::Repeat));
        assert_eq!(propose(&pool, task("nb_sp", "Write back to Maya")).await.unwrap(), Proposed::Refused(Refused::Repeat), "same record, other words");
        assert!(matches!(delete(&pool, &id).await, Err(Error::NotFound(_))), "a second delete finds nothing");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn one_suggestion_per_project_per_day(pool: PgPool) {
        project(&pool, "nb_sp").await;
        assert!(matches!(propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap(), Proposed::Made(_)));
        let second = propose(&pool, task("nb_sp", "Book the next block of lessons")).await.unwrap();
        assert_eq!(second, Proposed::Refused(Refused::DailyLimit));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_gate_refuses_what_it_cannot_stand_behind(pool: PgPool) {
        project(&pool, "nb_sp").await;
        let mut bare = task("nb_sp", "Reply to Maya");
        bare.evidence.clear();
        assert_eq!(propose(&pool, bare).await.unwrap(), Proposed::Refused(Refused::NoEvidence));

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

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn accepting_a_task_suggestion_adds_the_task_to_the_project(pool: PgPool) {
        project(&pool, "nb_sp").await;
        let Proposed::Made(id) = propose(&pool, task("nb_sp", "Reply to Maya")).await.unwrap() else {
            panic!("passes the gate");
        };
        assert_eq!(list_open(&pool).await.unwrap().len(), 1);
        let done = accept(&pool, &id).await.unwrap();
        let task_id = done.task_id.expect("a task was added");
        let (title, project_id): (String, Option<String>) =
            sqlx::query_as("SELECT title, project_id FROM app_tasks WHERE id = $1").bind(&task_id).fetch_one(&pool).await.unwrap();
        assert_eq!(title, "Reply to Maya");
        assert_eq!(project_id.as_deref(), Some("nb_sp"));
        assert!(list_open(&pool).await.unwrap().is_empty());
    }

    /// A suggestion leaves on its own once life settles it, with the reason,
    /// and stays while it still applies.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_suggestion_withdraws_itself_once_life_settles_it(pool: PgPool) {
        for id in ["nb_task", "nb_end", "nb_wait"] {
            project(&pool, id).await;
        }
        let made = |p: Proposed| match p {
            Proposed::Made(id) => id,
            other => panic!("passes the gate: {other:?}"),
        };
        let task_id = made(propose(&pool, task("nb_task", "Reply to Maya")).await.unwrap());
        let end_id = made(propose(&pool, task("nb_end", "Book the hall")).await.unwrap());
        let wait_id = made(propose(&pool, task("nb_wait", "Call the plumber")).await.unwrap());

        // Nothing has happened yet: all three stay.
        assert_eq!(withdraw_settled(&pool).await.unwrap(), 0);

        // You add the task yourself and archive a project.
        sqlx::query("INSERT INTO app_tasks (id, origin, title, project_id) VALUES ('task_mine', 'owner', 'reply to Maya.', 'nb_task')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE app_projects SET archived_at = now() WHERE id = 'nb_end'")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(withdraw_settled(&pool).await.unwrap(), 2);
        let reasons: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT id, status, withdrawn_reason FROM app_suggestions ORDER BY id").fetch_all(&pool).await.unwrap();
        let of = |id: &str| reasons.iter().find(|r| r.0 == id).map(|r| (r.1.clone(), r.2.clone())).unwrap();
        assert_eq!(of(&task_id), ("withdrawn".into(), Some("You added this task yourself.".into())));
        assert_eq!(of(&end_id), ("withdrawn".into(), Some("The project was archived.".into())));
        assert_eq!(of(&wait_id), ("open".into(), None));
        assert_eq!(list_open(&pool).await.unwrap().len(), 1);

        // Its moment passing withdraws it too.
        sqlx::query("UPDATE app_suggestions SET until = now() - interval '1 hour' WHERE id = $1").bind(&wait_id).execute(&pool).await.unwrap();
        assert_eq!(withdraw_settled(&pool).await.unwrap(), 1);
        assert!(list_open(&pool).await.unwrap().is_empty());
    }
}
