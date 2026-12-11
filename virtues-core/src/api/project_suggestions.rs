//! Projects your server suggests once Setup is done.
//!
//! A project is something in the person's life that is not settled, can be
//! finished, and takes more than one step (`api::projects`). The person makes
//! one, or says yes to a suggestion here. Nothing in this module makes a
//! project until they say yes.
//!
//! The setup pass calls [`generate_setup_suggestions`] once. It reads the last
//! 30 days into one capped digest: the owner's own lines in two-way message
//! conversations and who they were with, the calendar from 30 days back to 30
//! ahead, the owner's turns in AI chats imported from other sites, mail the
//! owner sent, and the titles of pages they touched. Each digest line carries
//! a short handle (`m3`, `c12`), the way chat citations do
//! (`agent::citations`), and the model cites lines by handle.
//!
//! The model proposes up to five projects, in one list. For a project that
//! touches health, intimacy, grief, family conflict, money trouble or a
//! habit the person may be trying to change, the prompt asks for a neutral
//! name, never a diagnosis, an addiction word or a judgment, and never one
//! framed as quitting or stopping something.
//!
//! Code then checks every suggestion against the digest. A cited line is kept
//! only when its handle (or its route, written out) is one the digest showed,
//! so every evidence line is a real row. Its text is written here from that
//! row, never by the model. A suggestion whose surviving lines fall on fewer
//! than two different days is dropped, and so is one named like a project the
//! person already has.

use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::error::{Error, Result};
use crate::ids::generate_id;
use crate::server::AppState;

/// The id prefix of a suggestion row.
const SUGGESTION_PREFIX: &str = "tsug";
/// The spend bucket in `app_ai_calls`. The setup pass counts it toward its
/// spend limit (`api::setup_pass`).
pub(crate) const FEATURE: &str = "setup_thread_suggestions";
/// How far back the digest reads, and how far ahead the calendar does.
const WINDOW_DAYS: i64 = 30;
/// The most suggestions of each kind that are kept.
const MAX_SUGGESTIONS: usize = 5;
/// The most evidence lines one suggestion keeps.
const MAX_EVIDENCE: usize = 6;
/// A suggestion needs lines from at least this many different days.
const MIN_DAYS: usize = 2;
/// The digest's budget per section, in characters. About four characters
/// make a token, so the whole digest stays near 45k tokens.
const MESSAGE_CHARS: usize = 90_000;
const CALENDAR_CHARS: usize = 25_000;
const AI_CHAT_CHARS: usize = 30_000;
const MAIL_CHARS: usize = 25_000;
const PAGE_CHARS: usize = 10_000;
/// The owner's lines shown per conversation, the most recent ones.
const LINES_PER_CONVERSATION: usize = 40;
/// The owner's turns shown per imported AI chat.
const TURNS_PER_AI_CHAT: usize = 8;
/// A repeating calendar event is shown this many times at most, so a daily
/// meeting cannot fill the calendar or count as many days on its own.
const REPEATS_PER_TITLE: usize = 3;
/// Characters of a row quoted in an evidence line.
const QUOTE_CHARS: usize = 120;

// ── What the page reads ─────────────────────────────────────────────────────

/// One record a suggestion rests on, as the setup page shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub text: String,
    pub route: Option<String>,
}

/// An open suggestion, in the shape `GET /api/setup/meet` returns it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: String,
    pub name: String,
    pub brief: String,
    pub evidence: Vec<Evidence>,
}

/// What saying yes made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Accepted {
    pub project_id: String,
    pub route: String,
}

/// An evidence line as it is stored: the page's two fields and the local day
/// the record fell on, which the two-day rule is checked against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StoredEvidence {
    text: String,
    route: String,
    date: NaiveDate,
}

// ── The digest ──────────────────────────────────────────────────────────────

/// One digest line: the row it came from and what an evidence line says
/// about it.
#[derive(Debug, Clone)]
struct Line {
    handle: String,
    route: String,
    date: NaiveDate,
    evidence: String,
}

/// The digest the model reads, and the rows behind each handle.
#[derive(Debug, Default)]
struct Digest {
    prompt: String,
    lines: Vec<Line>,
    /// Names of the projects the person already has, lowercased.
    taken: HashSet<String>,
}

impl Digest {
    /// The line a citation names: its handle, or its route written out.
    fn find(&self, cited: &str) -> Option<&Line> {
        let c = cited.trim().trim_matches(|ch| matches!(ch, '[' | ']' | '"' | '\'' | '`')).trim();
        self.lines.iter().find(|l| l.handle == c || l.route == c)
    }
}

/// Builds the digest one section at a time, numbering handles per kind.
struct DigestBuilder {
    tz: Tz,
    digest: Digest,
    counts: HashMap<char, usize>,
}

impl DigestBuilder {
    fn new(tz: Tz) -> Self {
        Self { tz, digest: Digest::default(), counts: HashMap::new() }
    }

    fn day(&self, at: &DateTime<Utc>) -> NaiveDate {
        at.with_timezone(&self.tz).date_naive()
    }

    /// Add a row and return its handle.
    fn line(&mut self, kind: char, route: String, at: &DateTime<Utc>, evidence: String) -> String {
        let n = self.counts.entry(kind).or_insert(0);
        *n += 1;
        let handle = format!("{kind}{n}");
        let date = self.day(at);
        self.digest.lines.push(Line { handle: handle.clone(), route, date, evidence: format!("{}, {evidence}", short_date(date)) });
        handle
    }
}

/// "Nov 3".
fn short_date(d: NaiveDate) -> String {
    d.format("%b %-d").to_string()
}

/// `s` on one line and at most `n` characters, with an ellipsis when cut.
fn quote(s: &str, n: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n {
        one
    } else {
        format!("{}…", one.chars().take(n).collect::<String>().trim_end())
    }
}

/// The person's zone, for which day a record fell on: the same home zone the
/// setup pass writes its days in (`timezone::home_timezone_or_utc`), so an
/// evidence line's day matches the day page it points to. UTC when none is
/// set or it can't be read.
async fn owner_tz(pool: &PgPool) -> Result<Tz> {
    let today = crate::timezone::home_today(pool).await;
    Ok(crate::timezone::home_timezone_or_utc(pool, today).await.parse::<Tz>().unwrap_or(Tz::UTC))
}

/// Read the last 30 days into a digest, as of `now`.
async fn build_digest(pool: &PgPool, now: DateTime<Utc>) -> Result<Digest> {
    let tz = owner_tz(pool).await?;
    let since = now - Duration::days(WINDOW_DAYS);
    let until = now + Duration::days(WINDOW_DAYS);
    let mut b = DigestBuilder::new(tz);

    let self_id: Option<String> =
        sqlx::query_scalar("SELECT self_person_id FROM app_user_profile LIMIT 1")
            .fetch_optional(pool)
            .await?
            .flatten();
    let owner = match &self_id {
        Some(id) => crate::api::day_article::owner_names(pool, id).await?,
        None => Vec::new(),
    };

    let mut p = String::new();
    p.push_str(&format!("<today>{}</today>\n\n", now.with_timezone(&tz).date_naive()));
    if let Some(name) = owner.first() {
        p.push_str(&format!("<you>These are {name}'s records. \"You\" is {name}.</you>\n\n"));
    }

    let projects: Vec<String> = sqlx::query_scalar("SELECT name FROM app_projects WHERE deleted_at IS NULL ORDER BY name")
        .fetch_all(pool)
        .await?;
    p.push_str("<projects_you_have>\n");
    for t in &projects {
        p.push_str(&format!("- {t}\n"));
    }
    p.push_str("</projects_you_have>\n\n");
    b.digest.taken = projects.iter().map(|t| t.trim().to_lowercase()).collect();

    p.push_str(&messages_section(pool, &mut b, since, now, self_id.as_deref()).await?);
    p.push_str(&calendar_section(pool, &mut b, since, until).await?);
    p.push_str(&ai_chat_section(pool, &mut b, since, now).await?);
    p.push_str(&mail_section(pool, &mut b, since, now).await?);
    p.push_str(&page_section(pool, &mut b, since).await?);

    b.digest.prompt = p;
    Ok(b.digest)
}

/// Conversations where the owner and someone else both wrote: the owner's
/// own lines, under who the conversation was with.
async fn messages_section(
    pool: &PgPool,
    b: &mut DigestBuilder,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    self_id: Option<&str>,
) -> Result<String> {
    let rows: Vec<(String, String, String, DateTime<Utc>)> = sqlx::query_as(
        r#"
        WITH win AS (
            SELECT m.id, m.conversation_id, m.body, m.occurred_at,
                   COALESCE((m.metadata->>'is_from_me')::boolean, false) AS from_me
            FROM data_communication_message m
            WHERE m.occurred_at >= $1 AND m.occurred_at < $2 AND m.conversation_id IS NOT NULL
              AND m.deleted_at_source IS NULL
        ), two_way AS (
            SELECT conversation_id FROM win
            GROUP BY conversation_id
            HAVING bool_or(from_me) AND bool_or(NOT from_me)
        )
        SELECT w.id, w.conversation_id, w.body, w.occurred_at
        FROM win w JOIN two_way USING (conversation_id)
        WHERE w.from_me AND btrim(COALESCE(w.body, '')) <> ''
          AND w.body !~ '^(Loved|Liked|Emphasized|Laughed at|Disliked|Questioned) '
        ORDER BY w.occurred_at
        "#,
    )
    .bind(since)
    .bind(now)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(String::new());
    }

    let conversations: Vec<String> = rows.iter().map(|r| r.1.clone()).collect::<HashSet<_>>().into_iter().collect();
    // Who each conversation was with: the people the wiki matched to its
    // messages, and the senders' own names where it matched none.
    let matched: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT m.conversation_id, p.name FROM data_communication_message m \
         JOIN wiki_refs r ON r.source_table = 'data_communication_message' AND r.source_id = m.id \
              AND r.entity_type = 'person' \
         JOIN wiki_people p ON p.id = r.entity_id \
         WHERE m.conversation_id = ANY($1) AND m.occurred_at >= $2 \
           AND ($3::text IS NULL OR p.id <> $3)",
    )
    .bind(&conversations)
    .bind(since)
    .bind(self_id)
    .fetch_all(pool)
    .await?;
    let senders: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT conversation_id, from_name FROM data_communication_message \
         WHERE conversation_id = ANY($1) AND occurred_at >= $2 AND from_name IS NOT NULL \
           AND NOT COALESCE((metadata->>'is_from_me')::boolean, false)",
    )
    .bind(&conversations)
    .bind(since)
    .fetch_all(pool)
    .await?;
    let mut with: HashMap<String, Vec<String>> = HashMap::new();
    for (c, n) in matched {
        with.entry(c).or_default().extend(crate::api::day_article::name_to_send(&n));
    }
    let mut named_by_sender: HashMap<String, Vec<String>> = HashMap::new();
    for (c, n) in senders {
        named_by_sender.entry(c).or_default().extend(crate::api::day_article::name_to_send(&n));
    }
    for (c, names) in named_by_sender {
        let entry = with.entry(c).or_default();
        if entry.is_empty() {
            *entry = names;
        }
    }
    for names in with.values_mut() {
        names.sort();
        names.dedup();
    }

    // Conversations by their latest line, newest first; lines in order.
    type Row = (String, String, String, DateTime<Utc>);
    let mut by_conversation: Vec<(String, Vec<&Row>)> = Vec::new();
    for r in &rows {
        match by_conversation.iter_mut().find(|(c, _)| *c == r.1) {
            Some((_, v)) => v.push(r),
            None => by_conversation.push((r.1.clone(), vec![r])),
        }
    }
    by_conversation.sort_by_key(|(_, v)| std::cmp::Reverse(v.last().map(|r| r.3)));

    let mut out = String::from("<messages>\nYour own lines in conversations where you and someone else both wrote.\n");
    let mut used = 0usize;
    'conversations: for (c, lines) in &by_conversation {
        let label = with.get(c).filter(|n| !n.is_empty()).map(|n| n.join(", ")).unwrap_or_else(|| "someone".to_string());
        let head = format!("### With {label}\n");
        if used + head.len() > MESSAGE_CHARS {
            break;
        }
        out.push_str(&head);
        used += head.len();
        let start = lines.len().saturating_sub(LINES_PER_CONVERSATION);
        for (id, _, body, at) in lines[start..].iter().copied() {
            let text = format!("{}: {}\n", b.day(at), quote(body, 240));
            if used + text.len() + 8 > MESSAGE_CHARS {
                break 'conversations;
            }
            let evidence = format!("to {label}: {}", quote(body, QUOTE_CHARS));
            let handle = b.line('m', format!("/record/communication_message/{id}"), at, evidence);
            let line = format!("[{handle}] {text}");
            used += line.len();
            out.push_str(&line);
        }
    }
    out.push_str("</messages>\n\n");
    Ok(out)
}

/// The calendar from `since` to `until`, each title at most a few times. The
/// same events the findings read (`findings.rs`): not cancelled, not declined,
/// and not from a calendar the person only reads, such as holidays or a
/// subscribed one.
async fn calendar_section(pool: &PgPool, b: &mut DigestBuilder, since: DateTime<Utc>, until: DateTime<Utc>) -> Result<String> {
    let rows: Vec<(String, String, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, title, location_name, started_at FROM data_calendar_event \
         WHERE started_at >= $1 AND started_at < $2 AND btrim(title) <> '' \
           AND deleted_at_source IS NULL \
           AND COALESCE(status, '') <> 'cancelled' \
           AND COALESCE(response_status, '') <> 'declined' \
           AND (calendar_access_role IS NULL OR calendar_access_role NOT IN ('reader', 'freeBusyReader')) \
         ORDER BY started_at",
    )
    .bind(since)
    .bind(until)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from("<calendar>\nYour calendar, from 30 days ago to 30 days ahead.\n");
    let mut used = 0usize;
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (id, title, place, at) in &rows {
        let n = seen.entry(title.trim().to_lowercase()).or_insert(0);
        *n += 1;
        if *n > REPEATS_PER_TITLE {
            continue;
        }
        let title = quote(title, 160);
        let at_place = place.as_deref().filter(|p| !p.trim().is_empty()).map(|p| format!(" (at {})", quote(p, 60))).unwrap_or_default();
        let text = format!("{}: {title}{at_place}\n", b.day(at));
        if used + text.len() + 8 > CALENDAR_CHARS {
            break;
        }
        let handle = b.line('c', format!("/record/calendar_event/{id}"), at, format!("on your calendar: {title}"));
        let line = format!("[{handle}] {text}");
        used += line.len();
        out.push_str(&line);
    }
    out.push_str("</calendar>\n\n");
    Ok(out)
}

/// The owner's turns in AI chats imported from other sites: the export
/// import and the live syncs (`api::skills`' import status reads the same
/// two). Those chats carry no title, so each is shown by its turns.
async fn ai_chat_section(pool: &PgPool, b: &mut DigestBuilder, since: DateTime<Utc>, now: DateTime<Utc>) -> Result<String> {
    let rows: Vec<(String, String, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, conversation_id, content, occurred_at FROM data_content_conversation \
         WHERE role = 'user' AND source_table IN ('chat_import', 'grok_chats') \
           AND occurred_at >= $1 AND occurred_at < $2 AND btrim(content) <> '' \
         ORDER BY occurred_at",
    )
    .bind(since)
    .bind(now)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    type Row = (String, String, String, DateTime<Utc>);
    let mut by_chat: Vec<(String, Vec<&Row>)> = Vec::new();
    for r in &rows {
        match by_chat.iter_mut().find(|(c, _)| *c == r.1) {
            Some((_, v)) => v.push(r),
            None => by_chat.push((r.1.clone(), vec![r])),
        }
    }
    by_chat.sort_by_key(|(_, v)| std::cmp::Reverse(v.last().map(|r| r.3)));

    let mut out = String::from("<ai_chats>\nWhat you asked in chats with other AI assistants.\n");
    let mut used = 0usize;
    'chats: for (_, turns) in &by_chat {
        out.push_str("### A chat\n");
        used += 10;
        for (id, _, content, at) in turns.iter().take(TURNS_PER_AI_CHAT).copied() {
            let text = format!("{}: {}\n", b.day(at), quote(content, 240));
            if used + text.len() + 8 > AI_CHAT_CHARS {
                break 'chats;
            }
            let evidence = format!("in a chat with an AI: {}", quote(content, QUOTE_CHARS));
            let handle = b.line('a', format!("/record/content_conversation/{id}"), at, evidence);
            let line = format!("[{handle}] {text}");
            used += line.len();
            out.push_str(&line);
        }
    }
    out.push_str("</ai_chats>\n\n");
    Ok(out)
}

/// Mail the owner sent: who to, the subject and the start of it.
async fn mail_section(pool: &PgPool, b: &mut DigestBuilder, since: DateTime<Utc>, now: DateTime<Utc>) -> Result<String> {
    /// id, subject, opening, recipients' names, when.
    type Row = (String, Option<String>, Option<String>, Value, DateTime<Utc>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, subject, left(COALESCE(body_preview, body), 600), to_names, occurred_at FROM data_communication_email \
         WHERE direction = 'sent' AND occurred_at >= $1 AND occurred_at < $2 \
           AND deleted_at_source IS NULL \
         ORDER BY occurred_at DESC",
    )
    .bind(since)
    .bind(now)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from("<mail>\nMail you sent, newest first.\n");
    let mut used = 0usize;
    for (id, subject, body, to_names, at) in &rows {
        let to: Vec<String> = to_names
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str()).filter_map(crate::api::day_article::name_to_send).collect())
            .unwrap_or_default();
        let to = if to.is_empty() { "someone".to_string() } else { to.join(", ") };
        let subject = subject.as_deref().map(|s| quote(s, 160)).filter(|s| !s.is_empty());
        let body = body.as_deref().map(|s| quote(s, 240)).unwrap_or_default();
        let text = format!(
            "{} to {to}: {}{body}\n",
            b.day(at),
            subject.as_deref().map(|s| format!("\"{s}\". ")).unwrap_or_default()
        );
        if used + text.len() + 8 > MAIL_CHARS {
            break;
        }
        let about = subject.unwrap_or_else(|| quote(&body, QUOTE_CHARS));
        let handle = b.line('e', format!("/record/communication_email/{id}"), at, format!("email to {to}: {about}"));
        let line = format!("[{handle}] {text}");
        used += line.len();
        out.push_str(&line);
    }
    out.push_str("</mail>\n\n");
    Ok(out)
}

/// The titles of pages the owner touched. The pages every server writes for
/// its owner (`default_pages`) are left out: the owner didn't write them.
async fn page_section(pool: &PgPool, b: &mut DigestBuilder, since: DateTime<Utc>) -> Result<String> {
    let rows: Vec<(String, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, title, updated_at FROM app_pages \
         WHERE kind = 'page' AND deleted_at IS NULL AND updated_at >= $1 \
           AND btrim(title) <> '' AND title <> 'Untitled' \
           AND id NOT IN (SELECT page_id FROM app_default_pages) \
         ORDER BY updated_at DESC",
    )
    .bind(since)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from("<pages>\nPages you wrote or changed, by title.\n");
    let mut used = 0usize;
    for (id, title, at) in &rows {
        let title = quote(title, 160);
        let text = format!("{}: {title}\n", b.day(at));
        if used + text.len() + 8 > PAGE_CHARS {
            break;
        }
        let handle = b.line('p', format!("/page/{id}"), at, format!("your page \"{title}\""));
        let line = format!("[{handle}] {text}");
        used += line.len();
        out.push_str(&line);
    }
    out.push_str("</pages>\n\n");
    Ok(out)
}

// ── The model call ──────────────────────────────────────────────────────────

const SYSTEM_PROMPT: &str = r#"You read a digest of one person's last 30 days, from their own server, and suggest projects they might want to follow.

A project is something in their life that is not settled yet, that can be finished, and that takes more than one step: moving house, planning a trip, a job search, a car repair, a friend's wedding. A person alone is not a project. A routine with no end ("work", "family") is not one, and neither is a single errand one message settles.

The person decides. They see each suggestion with the lines you cite and say yes or no. Nothing becomes a project unless they say yes.

Each line in the digest starts with a handle in brackets, like [m12] or [c3], then its date. Cite lines by handle only. Every suggestion cites at least two lines from two different days, and only lines that are about that project. Never cite a handle that is not in the digest, and never describe something the lines do not show.

Return up to 5 suggestions.

When a suggestion touches health, intimacy or sex, grief, conflict in the family, money trouble, or a habit the person may be trying to change:
- Name it neutrally, in plain words the person might use themselves, such as "Your knee", "Sleep", "Money this winter" or "Time with your dad".
- Never use a diagnosis, an addiction word or a judgment of the person.
- Never frame it as quitting, stopping, cutting down or fixing yourself.
- Never make it about one person alone. "Your mother's surgery" can be a project. A person's name by itself is not.

For every suggestion:
- name: two to six words, sentence case, no period at the end, no em dashes, no emoji.
- brief: one or two sentences to the person ("you"), saying what the project is about and where it stands, using only what the cited lines show. No em dashes.
- evidence: the handles of the lines it rests on, two to six of them.

Do not suggest anything already listed in <projects_you_have>. Suggest fewer, or none, rather than stretch. An empty list is a good answer when nothing fits.

Reply with JSON only, in this shape:
{"suggestions":[{"name":"...","brief":"...","evidence":["m12","c3"]}]}"#;

#[derive(Debug, Default, Deserialize)]
struct Reply {
    #[serde(default)]
    suggestions: Vec<Proposed>,
}

#[derive(Debug, Deserialize)]
struct Proposed {
    #[serde(default)]
    name: String,
    #[serde(default)]
    brief: String,
    /// Handles as strings. An object with a `ref`, `handle` or `route` is
    /// read too, since models sometimes wrap them.
    #[serde(default)]
    evidence: Vec<Value>,
}

/// A suggestion that passed the checks, ready to store.
#[derive(Debug, Clone, PartialEq)]
struct Checked {
    name: String,
    brief: String,
    evidence: Vec<StoredEvidence>,
}

/// The JSON object in a reply, fences and all around it.
fn parse_reply(raw: &str) -> Option<Reply> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str(raw.get(s..=e)?).ok()
}

/// A UI string the model wrote, with its em dashes made hyphens.
fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").replace(" — ", " - ").replace('—', "-")
}

/// Keep the suggestions every check passes, in the model's order. A cited
/// line must be one the digest showed. What is left must fall on at least
/// two different days, and the name must not be a project the person has.
fn check(reply: Reply, digest: &Digest) -> Vec<Checked> {
    let mut taken = digest.taken.clone();
    let mut out = Vec::new();
    for s in reply.suggestions {
        if out.len() >= MAX_SUGGESTIONS {
            break;
        }
        let name = tidy(&s.name).trim_end_matches('.').to_string();
        if name.is_empty() || name.chars().count() > 80 || taken.contains(&name.to_lowercase()) {
            continue;
        }
        let mut routes = HashSet::new();
        let mut evidence = Vec::new();
        for cited in &s.evidence {
            let cited = match cited {
                Value::String(s) => s.as_str(),
                Value::Object(o) => match ["ref", "handle", "route"].iter().find_map(|k| o.get(*k).and_then(Value::as_str)) {
                    Some(s) => s,
                    None => continue,
                },
                _ => continue,
            };
            let Some(line) = digest.find(cited) else { continue };
            if evidence.len() < MAX_EVIDENCE && routes.insert(line.route.clone()) {
                evidence.push(StoredEvidence { text: line.evidence.clone(), route: line.route.clone(), date: line.date });
            }
        }
        let days: HashSet<NaiveDate> = evidence.iter().map(|e| e.date).collect();
        if days.len() < MIN_DAYS {
            continue;
        }
        evidence.sort_by_key(|e| e.date);
        taken.insert(name.to_lowercase());
        out.push(Checked { name, brief: tidy(&s.brief), evidence });
    }
    out
}

/// Store the checked suggestions from one reply. Returns how many.
async fn store(pool: &PgPool, checked: &[Checked]) -> Result<usize> {
    let mut tx = pool.begin().await?;
    let stamp = Utc::now().to_rfc3339();
    for (i, s) in checked.iter().enumerate() {
        let id = generate_id(SUGGESTION_PREFIX, &[&s.name, &stamp, &i.to_string()]);
        sqlx::query(
            "INSERT INTO app_project_suggestions (id, name, brief, evidence, source, sort_order) \
             VALUES ($1, $2, $3, $4, 'setup', $5)",
        )
        .bind(&id)
        .bind(&s.name)
        .bind(&s.brief)
        .bind(serde_json::to_value(&s.evidence)?)
        .bind(i as i32)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("store a project suggestion: {e}")))?;
    }
    tx.commit().await?;
    Ok(checked.len())
}

/// Check a model reply against the digest and store what passes.
async fn store_reply(pool: &PgPool, digest: &Digest, raw: &str) -> Result<usize> {
    let reply = parse_reply(raw)
        .ok_or_else(|| Error::ExternalApi(format!("{FEATURE}: the reply was not the JSON asked for")))?;
    let checked = check(reply, digest);
    store(pool, &checked).await
}

/// Whether the setup pass has made suggestions before, whatever became of
/// them. It runs once; a restart must not ask again.
async fn already_suggested(pool: &PgPool) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_project_suggestions WHERE source = 'setup')")
        .fetch_one(pool)
        .await?)
}

/// Suggest projects from the last 30 days, once. One Standard-slot call;
/// the spend goes to the wallet like any other background call, under
/// `setup_thread_suggestions`. Returns how many suggestions were stored:
/// zero when the pass already made them or there is nothing to read.
pub async fn generate_setup_suggestions(pool: &PgPool) -> Result<usize> {
    if already_suggested(pool).await? {
        return Ok(0);
    }
    let digest = build_digest(pool, Utc::now()).await?;
    if digest.lines.is_empty() {
        tracing::info!("setup project suggestions: nothing in the last 30 days to read - no model call");
        return Ok(0);
    }
    let raw = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Standard,
        FEATURE,
        SYSTEM_PROMPT,
        &digest.prompt,
        crate::virtues_api::request::Thinking::Low,
        0.4,
    )
    .await?;
    let stored = store_reply(pool, &digest, &raw).await?;
    tracing::info!(lines = digest.lines.len(), stored, "setup project suggestions written");
    Ok(stored)
}

// ── Reading and deciding ────────────────────────────────────────────────────

/// Evidence lines whose record is still on the server. A record deleted
/// since the suggestion was made drops out, and a suggestion left with
/// fewer than two days is not shown.
async fn live_routes(pool: &PgPool, routes: &[String]) -> Result<HashSet<String>> {
    let records: Vec<(String, String)> =
        routes.iter().filter_map(|r| crate::api::record_refs::record_table(r)).collect();
    let found = crate::api::record_refs::record_facts(pool, &records).await?;
    let mut live: HashSet<String> = found
        .keys()
        .map(|(table, id)| format!("/record/{}/{id}", table.trim_start_matches("data_")))
        .collect();
    // A conversation, as a story arc names it (`sessionize::arcs`).
    let conversations: Vec<String> =
        routes.iter().filter_map(|r| r.strip_prefix("/conversation/").map(str::to_string)).collect();
    if !conversations.is_empty() {
        for (id, _) in crate::api::conversations::labels(pool, &conversations).await? {
            live.insert(format!("/conversation/{id}"));
        }
    }
    let pages: Vec<String> = routes.iter().filter_map(|r| r.strip_prefix("/page/").map(str::to_string)).collect();
    if !pages.is_empty() {
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM app_pages WHERE id = ANY($1) AND deleted_at IS NULL")
            .bind(&pages)
            .fetch_all(pool)
            .await?;
        live.extend(ids.into_iter().map(|id| format!("/page/{id}")));
    }
    Ok(live)
}

/// The open suggestions, in the order the model gave them.
pub async fn list_open(pool: &PgPool) -> Result<Vec<Suggestion>> {
    let rows: Vec<(String, String, String, Value)> = sqlx::query_as(
        "SELECT id, name, brief, evidence FROM app_project_suggestions \
         WHERE status = 'open' ORDER BY sort_order, created_at",
    )
    .fetch_all(pool)
    .await?;
    let mut parsed: Vec<(String, String, String, Vec<StoredEvidence>)> = Vec::with_capacity(rows.len());
    for (id, name, brief, ev) in rows {
        parsed.push((id, name, brief, serde_json::from_value(ev)?));
    }
    let routes: Vec<String> = parsed.iter().flat_map(|p| p.3.iter().map(|e| e.route.clone())).collect();
    let live = live_routes(pool, &routes).await?;

    let mut open = Vec::new();
    for (id, name, brief, evidence) in parsed {
        let kept: Vec<StoredEvidence> = evidence.into_iter().filter(|e| live.contains(&e.route)).collect();
        if kept.iter().map(|e| e.date).collect::<HashSet<_>>().len() < MIN_DAYS {
            continue;
        }
        let s = Suggestion {
            id,
            name,
            brief,
            evidence: kept.into_iter().map(|e| Evidence { text: e.text, route: Some(e.route) }).collect(),
        };
        open.push(s);
    }
    Ok(open)
}

/// Say yes: make the project with the suggestion's name, give it the brief,
/// and file the records it rests on as its members. Saying yes again returns
/// the same project.
pub async fn accept(pool: &PgPool, id: &str) -> Result<Accepted> {
    /// status, name, brief, evidence, project_id, decided_at.
    type Row = (String, String, String, Value, Option<String>, Option<DateTime<Utc>>);
    let row: Option<Row> = sqlx::query_as(
        "SELECT status, name, brief, evidence, project_id, decided_at FROM app_project_suggestions WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some((status, name, brief, evidence, project_id, decided_at)) = row else {
        return Err(Error::NotFound(format!("Project suggestion not found: {id}")));
    };

    // The project functions each run on the pool, so accepting can't be one
    // transaction. It is made safe to repeat instead: a yes that stopped
    // partway finishes on the next tap, and two taps make one project.
    if status == "accepted" {
        if let Some(t) = project_id {
            // Made. A yes that stopped while filing the records finishes the
            // filing, which adds nothing twice (`add_project_item`).
            if decided_at.is_some_and(|at| Utc::now() - at < chrono::Duration::minutes(FINISH_WITHIN_MINUTES)) {
                file_evidence(pool, &t, evidence).await?;
            }
            return Ok(Accepted { route: format!("/project/{t}"), project_id: t });
        }
        // Claimed and not made. A claim this recent is another tap still
        // making the project. An older one stopped before the project was made,
        // and this tap makes it.
        let stale = decided_at.is_none_or(|at| Utc::now() - at >= chrono::Duration::minutes(STALE_CLAIM_MINUTES));
        if !stale {
            return Err(Error::InvalidInput("Your server is still starting this project. Try again in a moment.".into()));
        }
    }

    // Claim it first, so two taps make one project. The claim names what it
    // replaces (the status, and the stamp of a stale claim), so only one tap
    // wins it.
    let claimed: Option<String> = sqlx::query_scalar(
        "UPDATE app_project_suggestions SET status = 'accepted', decided_at = now() \
         WHERE id = $1 AND status = $2 AND project_id IS NULL AND decided_at IS NOT DISTINCT FROM $3 RETURNING id",
    )
    .bind(id)
    .bind(&status)
    .bind(decided_at)
    .fetch_optional(pool)
    .await?;
    if claimed.is_none() {
        return Err(Error::InvalidInput("This suggestion changed while you were looking. Reload the page and try again.".into()));
    }

    let made = crate::api::projects::create_project(
        pool,
        crate::api::projects::CreateProjectRequest { name, icon: None, accent_color: None, main_subject_url: None, goal: None },
    )
    .await;
    let project = match made {
        Ok(t) => t,
        Err(e) => {
            // Put it back as it was. A stale claim goes back to waiting.
            let (back, back_at) = if status == "accepted" { ("open", None) } else { (status.as_str(), decided_at) };
            sqlx::query("UPDATE app_project_suggestions SET status = $2, decided_at = $3 WHERE id = $1")
                .bind(id)
                .bind(back)
                .bind(back_at)
                .execute(pool)
                .await?;
            return Err(e);
        }
    };
    sqlx::query("UPDATE app_project_suggestions SET project_id = $2 WHERE id = $1")
        .bind(id)
        .bind(&project.id)
        .execute(pool)
        .await?;

    if !brief.trim().is_empty() {
        let set = crate::api::projects::UpdateProjectRequest { instructions: Some(Some(brief)), ..Default::default() };
        crate::api::projects::update_project(pool, &project.id, set).await?;
    }
    file_evidence(pool, &project.id, evidence).await?;

    Ok(Accepted { route: format!("/project/{}", project.id), project_id: project.id })
}

/// How long after a yes a repeated tap still finishes filing its records.
const FINISH_WITHIN_MINUTES: i64 = 10;

/// How long a claim with no project yet is another tap still at work.
const STALE_CLAIM_MINUTES: i64 = 2;

/// File the records a suggestion rests on into its project, those that still
/// exist. Filing one twice adds nothing.
async fn file_evidence(pool: &PgPool, project_id: &str, evidence: Value) -> Result<()> {
    let evidence: Vec<StoredEvidence> = serde_json::from_value(evidence)?;
    let routes: Vec<String> = evidence.into_iter().map(|e| e.route).collect();
    let live = live_routes(pool, &routes).await?;
    for url in routes.into_iter().filter(|r| live.contains(r)) {
        crate::api::projects::add_project_item(pool, project_id, crate::api::projects::AddProjectItemRequest { url }).await?;
    }
    Ok(())
}

/// Say no. Saying no again is fine; saying no to one that is already a
/// project is not, since the project is where to end it.
pub async fn dismiss(pool: &PgPool, id: &str) -> Result<()> {
    let hit: Option<String> = sqlx::query_scalar(
        "UPDATE app_project_suggestions SET status = 'dismissed', decided_at = COALESCE(decided_at, now()) \
         WHERE id = $1 AND status IN ('open', 'dismissed') RETURNING id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if hit.is_some() {
        return Ok(());
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_project_suggestions WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await?;
    if exists {
        Err(Error::InvalidInput("This suggestion is already a project. You can end the project from its page.".into()))
    } else {
        Err(Error::NotFound(format!("Project suggestion not found: {id}")))
    }
}

/// Delete a project suggestion that is not a project. It leaves the Inbox
/// like one set aside, and its words go: the name and brief are emptied and
/// each evidence line keeps only its record's route. The row stays, so the
/// setup pass does not run again and a story arc resting on the same records
/// is not suggested again (`sessionize::arcs`).
pub async fn delete(pool: &PgPool, id: &str) -> Result<()> {
    let hit: Option<String> = sqlx::query_scalar(
        "UPDATE app_project_suggestions SET status = 'deleted', decided_at = COALESCE(decided_at, now()), \
                name = '', brief = '', \
                evidence = (SELECT coalesce(jsonb_agg(jsonb_build_object('route', e->>'route', 'text', '')), '[]'::jsonb) \
                              FROM jsonb_array_elements(evidence) e) \
          WHERE id = $1 AND status IN ('open', 'dismissed') RETURNING id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    if hit.is_some() {
        return Ok(());
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_project_suggestions WHERE id = $1 AND status <> 'deleted')")
        .bind(id)
        .fetch_one(pool)
        .await?;
    if exists {
        Err(Error::InvalidInput("This suggestion is already a project. You can end the project from its page.".into()))
    } else {
        Err(Error::NotFound(format!("Project suggestion not found: {id}")))
    }
}

// ── HTTP ────────────────────────────────────────────────────────────────────

/// `POST /api/project-suggestions/:id/accept` -> `{ project_id, route }`.
pub async fn accept_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<AcceptBody>>,
) -> Response {
    let pool = state.db.pool();
    let task_ids = body.map(|Json(b)| b.task_ids).unwrap_or_default();
    async {
        let made = accept(pool, &id).await?;
        crate::api::setup_meet::accept_tasks(pool, &id, &made.project_id, &task_ids).await?;
        Ok::<_, Error>(made)
    }
    .await
    .map(Json)
    .into_response()
}

/// What Meet yourself sends with a yes: the first tasks the person kept
/// (`api::setup_meet`). Other callers send no body.
#[derive(Debug, Default, Deserialize)]
pub struct AcceptBody {
    #[serde(default)]
    pub task_ids: Vec<String>,
}

/// `DELETE /api/project-suggestions/:id` -> `{}`.
pub async fn delete_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    delete(state.db.pool(), &id).await.map(|()| Json(serde_json::json!({}))).into_response()
}

/// `POST /api/project-suggestions/:id/dismiss` -> `{}`.
pub async fn dismiss_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    dismiss(state.db.pool(), &id).await.map(|()| Json(serde_json::json!({}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn digest(lines: &[(&str, &str, &str)]) -> Digest {
        Digest {
            prompt: String::new(),
            lines: lines
                .iter()
                .map(|(handle, route, date)| Line {
                    handle: handle.to_string(),
                    route: route.to_string(),
                    date: d(date),
                    evidence: format!("line {handle}"),
                })
                .collect(),
            taken: ["repaint the hallway".to_string()].into_iter().collect(),
        }
    }

    fn reply(json: &str) -> Reply {
        parse_reply(json).expect("stub reply parses")
    }

    /// A suggestion needs real lines from two different days. Lines the
    /// digest never showed are dropped first, and what is left is counted.
    #[test]
    fn evidence_must_be_real_and_span_two_days() {
        let dg = digest(&[
            ("m1", "/record/communication_message/msg_a", "2030-03-01"),
            ("m2", "/record/communication_message/msg_b", "2030-03-01"),
            ("c1", "/record/calendar_event/ev_a", "2030-03-04"),
            ("p1", "/page/page_a", "2030-03-02"),
        ]);
        let stub = r#"Here you go:
```json
{"suggestions":[
  {"name":"Move to the new flat","brief":"You are moving — the lease starts soon.","evidence":["m1","c1","m9"]},
  {"name":"One day only","brief":"x","evidence":["m1","m2"]},
  {"name":"Invented support","brief":"x","evidence":["m1","/record/calendar_event/ev_never"]},
  {"name":"Written out","brief":"x","evidence":["/page/page_a",{"ref":"[m2]"}]},
  {"name":"Repaint the hallway","brief":"x","evidence":["m1","c1"]},
  {"name":"Sleep","brief":"Late nights.","evidence":["m1","p1"]}
]}
```"#;
        let kept = check(reply(stub), &dg);
        let names: Vec<&str> = kept.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Move to the new flat", "Written out", "Sleep"]);

        let flat = &kept[0];
        assert_eq!(flat.brief, "You are moving - the lease starts soon.");
        let routes: Vec<&str> = flat.evidence.iter().map(|e| e.route.as_str()).collect();
        assert_eq!(routes, ["/record/communication_message/msg_a", "/record/calendar_event/ev_a"], "m9 is not in the digest");
        assert_eq!(flat.evidence[0].text, "line m1", "the text is the row's, never the model's");
    }

    #[test]
    fn the_list_is_capped() {
        let dg = digest(&[("m1", "/record/x/1", "2030-03-01"), ("m2", "/record/x/2", "2030-03-02")]);
        let many = |n: usize| {
            (0..n).map(|i| format!(r#"{{"name":"Project {i}","brief":"","evidence":["m1","m2"]}}"#)).collect::<Vec<_>>().join(",")
        };
        let stub = format!(r#"{{"suggestions":[{}]}}"#, many(8));
        let kept = check(reply(&stub), &dg);
        assert_eq!(kept.len(), MAX_SUGGESTIONS);
    }

    async fn message(pool: &PgPool, id: &str, conversation: &str, body: &str, from_me: bool, at: DateTime<Utc>, from_name: &str) {
        sqlx::query(
            "INSERT INTO data_communication_message \
               (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, \
                source_stream_id, source_table, source_provider, metadata) \
             VALUES ($1, $1, $2, 'imessage', $3, '+15125550100', $4, $5, $1, 'imessage', 'apple', $6)",
        )
        .bind(id)
        .bind(conversation)
        .bind(body)
        .bind(if from_me { None } else { Some(from_name) })
        .bind(at)
        .bind(serde_json::json!({ "is_from_me": from_me }))
        .execute(pool)
        .await
        .expect("seed a message");
    }

    async fn event(pool: &PgPool, id: &str, title: &str, at: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, $2, $3, $3 + interval '1 hour', $1, 'google_calendar', 'google')",
        )
        .bind(id)
        .bind(title)
        .bind(at)
        .execute(pool)
        .await
        .expect("seed an event");
    }

    /// Invented rows: a two-way conversation with Nick, one where only
    /// David Okafor wrote, and a calendar event ahead.
    async fn seed(pool: &PgPool, now: DateTime<Utc>) {
        let ago = |days: i64| now - Duration::days(days);
        message(pool, "msg_1", "conv_nick", "Can you help me move the couch on Saturday?", true, ago(9), "").await;
        message(pool, "msg_2", "conv_nick", "Sure, what time?", false, ago(9), "Nick").await;
        message(pool, "msg_3", "conv_nick", "The movers cancelled, so it's just us and the van.", true, ago(3), "").await;
        message(pool, "msg_4", "conv_david", "Your invoice is ready.", false, ago(5), "David Okafor").await;
        message(pool, "msg_5", "conv_old", "Long ago", true, ago(60), "").await;
        event(pool, "ev_1", "Lease signing", now + Duration::days(4)).await;
        event(pool, "ev_far", "Too far ahead", now + Duration::days(45)).await;
    }

    /// The digest shows the owner's own lines in two-way conversations and the
    /// calendar around today, each with a handle that maps to its row.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_digest_shows_your_side_of_two_way_conversations(pool: PgPool) {
        let now = Utc::now();
        seed(&pool, now).await;
        let dg = build_digest(&pool, now).await.unwrap();

        assert!(dg.prompt.contains("### With Nick"), "{}", dg.prompt);
        assert!(dg.prompt.contains("movers cancelled"));
        assert!(!dg.prompt.contains("Sure, what time"), "only the owner's lines");
        assert!(!dg.prompt.contains("invoice"), "a conversation only the other side wrote in is left out");
        assert!(!dg.prompt.contains("Long ago") && !dg.prompt.contains("Too far ahead"));
        assert!(!dg.prompt.contains("+1512555"), "a phone number is never sent");

        let routes: Vec<&str> = dg.lines.iter().map(|l| l.route.as_str()).collect();
        assert_eq!(
            routes,
            ["/record/communication_message/msg_1", "/record/communication_message/msg_3", "/record/calendar_event/ev_1"]
        );
        assert_eq!(dg.find("m2").map(|l| l.route.as_str()), Some("/record/communication_message/msg_3"));
        assert!(dg.lines[1].evidence.ends_with("to Nick: The movers cancelled, so it's just us and the van."));
    }

    /// From a stubbed reply to a project: the checks drop what has no support,
    /// the page reads the rest, and saying yes makes the project with its
    /// brief and its records.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_stubbed_reply_becomes_suggestions_and_a_project(pool: PgPool) {
        let now = Utc::now();
        seed(&pool, now).await;
        let dg = build_digest(&pool, now).await.unwrap();
        let stub = r#"{"suggestions":[
            {"name":"Move to the new flat","brief":"You are moving with Nick's help and sign the lease soon.","evidence":["m1","m2","c1"]},
            {"name":"Made up","brief":"x","evidence":["m1","/record/communication_message/msg_4"]},
            {"name":"Money this winter","brief":"You have been thinking about costs.","evidence":["m2","c1"]}
          ]}"#;
        assert_eq!(store_reply(&pool, &dg, stub).await.unwrap(), 2, "msg_4 was never in the digest");

        let open = list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 2);
        let flat = &open[0];
        assert_eq!(flat.evidence.len(), 3);
        assert!(flat.evidence.iter().all(|e| e.route.is_some()));

        let made = accept(&pool, &flat.id).await.unwrap();
        assert_eq!(made.route, format!("/project/{}", made.project_id));
        assert_eq!(accept(&pool, &flat.id).await.unwrap(), made, "saying yes twice makes one project");
        let project = crate::api::projects::get_project(&pool, &made.project_id).await.unwrap();
        assert_eq!(project.project.name, "Move to the new flat");
        assert_eq!(project.project.instructions.as_deref(), Some("You are moving with Nick's help and sign the lease soon."));
        let mut members: Vec<String> = project.items.iter().map(|i| i.url.clone()).collect();
        members.sort();
        assert_eq!(
            members,
            [
                "/record/calendar_event/ev_1",
                "/record/communication_message/msg_1",
                "/record/communication_message/msg_3",
            ]
        );

        dismiss(&pool, &open[1].id).await.unwrap();
        dismiss(&pool, &open[1].id).await.unwrap();
        assert!(dismiss(&pool, &flat.id).await.is_err(), "a suggestion that is a project is ended from the project");
        assert!(list_open(&pool).await.unwrap().is_empty());
    }

    /// A record deleted after the suggestion was made drops out of it, and a
    /// suggestion left on one day is not shown.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_record_leaves_its_suggestion(pool: PgPool) {
        let now = Utc::now();
        seed(&pool, now).await;
        let dg = build_digest(&pool, now).await.unwrap();
        let stub = r#"{"suggestions":[{"name":"Move to the new flat","brief":"","evidence":["m1","c1"]}]}"#;
        assert_eq!(store_reply(&pool, &dg, stub).await.unwrap(), 1);
        sqlx::query("DELETE FROM data_calendar_event WHERE id = 'ev_1'").execute(&pool).await.unwrap();
        assert!(list_open(&pool).await.unwrap().is_empty());
    }

    /// A deleted project suggestion leaves the Inbox with no name, brief or
    /// quoted line, and keeps the routes its evidence rested on. One that is
    /// already a project cannot be deleted.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_deleted_project_suggestion_keeps_no_words(pool: PgPool) {
        sqlx::query(
            "INSERT INTO app_project_suggestions (id, name, brief, evidence, status) VALUES \
             ('tsug_gone', 'Move to the new flat', 'Boxes and a van.', \
              '[{\"route\": \"/record/message/m1\", \"text\": \"Van is booked\"}]'::jsonb, 'open'), \
             ('tsug_made', 'Spring ride', '', '[]'::jsonb, 'accepted')",
        )
        .execute(&pool)
        .await
        .unwrap();

        delete(&pool, "tsug_gone").await.unwrap();
        let (status, name, brief, evidence): (String, String, String, serde_json::Value) =
            sqlx::query_as("SELECT status, name, brief, evidence FROM app_project_suggestions WHERE id = 'tsug_gone'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((status.as_str(), name.as_str(), brief.as_str()), ("deleted", "", ""));
        assert_eq!(evidence, serde_json::json!([{ "route": "/record/message/m1", "text": "" }]));
        assert!(list_open(&pool).await.unwrap().iter().all(|s| s.id != "tsug_gone"));

        assert!(matches!(delete(&pool, "tsug_made").await, Err(Error::InvalidInput(_))));
        assert!(matches!(delete(&pool, "tsug_gone").await, Err(Error::NotFound(_))));
    }

    /// A yes that stopped after the claim and before the project was made
    /// finishes on the next tap. A claim that recent is another tap at work.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_yes_that_stopped_partway_finishes_on_the_next_tap(pool: PgPool) {
        sqlx::query(
            "INSERT INTO app_project_suggestions (id, name, status, decided_at) VALUES \
             ('tsug_stale', 'Move to the new flat', 'accepted', now() - interval '5 minutes'), \
             ('tsug_busy', 'Spring ride', 'accepted', now())",
        )
        .execute(&pool)
        .await
        .unwrap();

        let made = accept(&pool, "tsug_stale").await.unwrap();
        let again = accept(&pool, "tsug_stale").await.unwrap();
        assert_eq!(made.project_id, again.project_id, "a second tap made a second project");
        let projects: i64 = sqlx::query_scalar("SELECT count(*) FROM app_projects WHERE name = 'Move to the new flat'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(projects, 1);

        let busy = accept(&pool, "tsug_busy").await.unwrap_err().to_string();
        assert!(busy.contains("still starting this project"), "{busy}");
    }

    /// The pass runs once: with suggestions already made, it returns before
    /// reading anything or calling a model.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_pass_suggests_once(pool: PgPool) {
        sqlx::query("INSERT INTO app_project_suggestions (id, name, status) VALUES ('tsug_1', 'Plan Maya''s birthday dinner', 'dismissed')")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(generate_setup_suggestions(&pool).await.unwrap(), 0);
    }

    /// With nothing in the window there is no model call either.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_empty_month_makes_no_call(pool: PgPool) {
        assert_eq!(generate_setup_suggestions(&pool).await.unwrap(), 0);
    }
}
