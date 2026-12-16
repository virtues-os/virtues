//! Message conversations as the conversation page reads them.
//!
//! A conversation is a `data_message_session` row (cut by
//! `sessionize::messages`, titled by `sessionize::summaries`); its turns are
//! the messages of its conversation inside its span, grouped by its exchanges.
//! This module is what `/conversation/<id>` shows, the "Part of" line on a
//! message, and the conversations on a person's page. See
//! `agents/plan/sessions-plan.md`, "The conversation page".
//!
//! An id that a re-cut merged away still opens: [`resolve`] follows
//! `wiki_session_redirects` to the conversation that holds its messages.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool, Row};

use crate::error::{Error, Result};
use crate::sessionize::messages::{day_tz, RECORD_TYPE};
use crate::sessionize::Kind;

/// The longest title you can give a conversation, in characters.
const TITLE_MAX: usize = 120;

/// A person in a conversation: a wiki person when the server knows who they
/// are, else the name the messages carry.
#[derive(Debug, Serialize, PartialEq)]
pub struct Person {
    pub id: Option<String>,
    pub name: String,
}

/// A reaction (a tapback) shown after the message it reacts to.
#[derive(Debug, Serialize)]
pub struct Reaction {
    pub who: String,
    /// loved, liked, disliked, laughed at, emphasized or questioned.
    pub kind: &'static str,
}

/// An attachment a message carried, addressed as
/// `/api/messages/<turn id>/attachments/<index>`.
#[derive(Debug, Serialize)]
pub struct Attachment {
    pub index: usize,
    pub mime_type: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Turn {
    pub id: String,
    pub at: DateTime<Utc>,
    pub from_me: bool,
    pub who: String,
    pub body: Option<String>,
    /// What was split off an email: its quoted replies and signature, shown
    /// folded under it.
    pub quoted: Option<String>,
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<Reaction>,
}

#[derive(Debug, Serialize)]
pub struct Exchange {
    pub id: String,
    pub ordinal: i32,
    pub heading: Option<String>,
    pub started_at: DateTime<Utc>,
    pub turns: Vec<Turn>,
}

/// Another conversation this page points to.
#[derive(Debug, Serialize)]
pub struct Neighbor {
    pub id: String,
    pub label: String,
    pub started_at: DateTime<Utc>,
}

/// A `continues` link, from this page's side.
#[derive(Debug, Serialize)]
pub struct Link {
    pub id: String,
    pub label: String,
    pub started_at: DateTime<Utc>,
    pub reason: Option<String>,
    /// `continues`: this conversation picks up that one. `continued_by`: that
    /// one picks up this.
    pub direction: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Conversation {
    pub id: String,
    /// "messages", "email" or "ai_chat".
    pub kind: &'static str,
    /// An email thread's subject, without its reply prefixes.
    pub subject: Option<String>,
    /// The title, or the fixed label ("Tuesday evening") while it has none.
    pub label: String,
    pub title: Option<String>,
    pub is_title_yours: bool,
    pub summary: Option<String>,
    pub summary_model: Option<String>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    /// The time zone of the day it started, for "When" and the day page.
    pub timezone: String,
    /// The local date it started, for the day page.
    pub day: NaiveDate,
    pub is_open: bool,
    pub is_group: bool,
    pub group_title: Option<String>,
    /// iMessage, SMS, or the source's own word.
    pub how: String,
    pub with: Vec<Person>,
    pub exchanges: Vec<Exchange>,
    pub earlier: Option<Neighbor>,
    pub later: Option<Neighbor>,
    pub links: Vec<Link>,
    /// The projects it, or one of its exchanges, is filed in.
    #[serde(rename = "threads")]
    pub projects: Vec<InProject>,
}

/// A project a conversation is filed in, for the page's "In" row.
#[derive(Debug, Serialize, PartialEq)]
pub struct InProject {
    pub id: String,
    pub name: String,
    /// Why the model filed it there; None when you did.
    pub reason: Option<String>,
}

/// The projects holding the session at `route` (`/conversation/<id>`,
/// `/browsing/<id>`), or any of its exchanges.
pub(crate) async fn in_projects(pool: &PgPool, route: &str) -> Result<Vec<InProject>> {
    let rows = sqlx::query(
        "SELECT t.id, t.name, i.reason FROM wiki_project_records i \
         JOIN app_projects t ON t.id = i.project_id AND t.deleted_at IS NULL \
         WHERE i.url = $1 \
         ORDER BY t.id",
    )
    .bind(route)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(InProject { id: r.try_get("id")?, name: r.try_get("name")?, reason: r.try_get("reason")? });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// One row of a list of conversations.
#[derive(Debug, Serialize)]
pub struct ConversationRow {
    pub id: String,
    pub label: String,
    pub summary: Option<String>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub timezone: String,
    pub is_group: bool,
    /// Why your server linked this conversation to the subject whose list it
    /// is on, when it is there for being about them (`sessionize::about`).
    /// None when they took part in it.
    pub reason: Option<String>,
    /// Where it opens: the conversation page, or the day's page for a
    /// conversation your phone recorded, which has no page of its own.
    pub route: String,
}

/// The conversation a message belongs to, for "Part of" on its card.
#[derive(Debug, Serialize)]
pub struct PartOf {
    pub id: String,
    pub label: String,
}

/// What kind of conversation `id` is, and the id it has now: `id` itself, or
/// where a merge sent it. NotFound when neither exists.
pub async fn resolve(pool: &PgPool, id: &str) -> Result<(Kind, String)> {
    let mut conn = pool.acquire().await?;
    for kind in Kind::ALL {
        if let Some(found) = find(&mut conn, kind, id).await? {
            return Ok((kind, found));
        }
    }
    Err(not_found())
}

fn not_found() -> Error {
    Error::NotFound("That conversation isn't on your server. Its messages may have been deleted.".into())
}

/// The id a conversation of `kind` has now: `id`, or where a merge sent it.
async fn find(conn: &mut PgConnection, kind: Kind, id: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT id FROM {table} WHERE id = $1 \
         UNION ALL \
         SELECT r.to_id FROM wiki_session_redirects r \
           JOIN {table} s ON s.id = r.to_id \
         WHERE r.from_record_type = $2 AND r.from_id = $1 \
         LIMIT 1",
        table = kind.table()
    ))
    .bind(id)
    .bind(kind.record_type())
    .fetch_optional(conn)
    .await?)
}

/// The message a rename answers with when a re-cut held the conversation for
/// longer than it waits.
const BUSY: &str = "Your server is regrouping this conversation right now. Try renaming it again in a moment.";

/// Take the lock a re-cut of this conversation takes, so a write here lands
/// before the re-cut reads the row or after it writes the new one. Returns
/// the id the conversation has now, and whether the lock is held: false when
/// a re-cut held it and `wait` gave up. The id is looked up again after the
/// lock, since a re-cut that finished while this waited may have merged it.
async fn hold(tx: &mut PgConnection, kind: Kind, id: &str, wait: crate::sessionize::carry::Wait) -> Result<(String, bool)> {
    // A merge since `resolve` moved the id: follow it before asking for the
    // conversation it belongs to.
    let current = find(&mut *tx, kind, id).await?.ok_or_else(not_found)?;
    let conversation_id: Option<String> =
        sqlx::query_scalar(&format!("SELECT conversation_id FROM {} WHERE id = $1", kind.table()))
            .bind(&current)
            .fetch_optional(&mut *tx)
            .await?;
    let conversation_id = conversation_id.ok_or_else(not_found)?;
    if !crate::sessionize::carry::lock_for_page(&mut *tx, kind.record_type(), &conversation_id, wait).await? {
        return Ok((current, false));
    }
    Ok((find(tx, kind, &current).await?.ok_or_else(not_found)?, true))
}

/// The label a conversation shows while it has no title: the day and the part
/// of it when it started, in that day's zone. A start before 4am belongs to
/// the night before, where a message conversation's night splits.
pub fn fixed_label(local: &DateTime<chrono_tz::Tz>) -> String {
    let hour = local.hour();
    let (day, part) = match hour {
        0..=3 => (local.date_naive().pred_opt().unwrap_or(local.date_naive()), "night"),
        4..=11 => (local.date_naive(), "morning"),
        12..=16 => (local.date_naive(), "afternoon"),
        17..=20 => (local.date_naive(), "evening"),
        _ => (local.date_naive(), "night"),
    };
    format!("{} {part}", weekday(day))
}

fn weekday(day: NaiveDate) -> &'static str {
    match day.weekday() {
        chrono::Weekday::Mon => "Monday",
        chrono::Weekday::Tue => "Tuesday",
        chrono::Weekday::Wed => "Wednesday",
        chrono::Weekday::Thu => "Thursday",
        chrono::Weekday::Fri => "Friday",
        chrono::Weekday::Sat => "Saturday",
        chrono::Weekday::Sun => "Sunday",
    }
}

/// The page of the day `at` falls on in `tz`, where a recorded conversation
/// opens: it has no page of its own.
fn day_route(at: DateTime<Utc>, tz: chrono_tz::Tz) -> String {
    let day = at.with_timezone(&tz).date_naive();
    crate::api::subjects::route_for("day", &format!("day_{day}")).unwrap_or_else(|| format!("/day/day_{day}"))
}

/// The day's page a recorded conversation that started at `at` opens on.
pub(crate) async fn recording_route(pool: &PgPool, at: DateTime<Utc>) -> Result<String> {
    let tz = Zones::default().of(pool, at).await?;
    Ok(day_route(at, tz))
}

/// The day and part of day of `at` in that day's zone, as `fixed_label`
/// writes it, for something with no title that started then.
pub(crate) async fn label_at(pool: &PgPool, at: DateTime<Utc>) -> Result<String> {
    Zones::default().label(pool, None, at).await
}

/// Day zones by local date, so a list asks once per day.
#[derive(Default)]
struct Zones(HashMap<NaiveDate, chrono_tz::Tz>);

impl Zones {
    /// The zone of the local day holding `at`, as `sessionize::messages::zone_at`
    /// finds it: by the UTC date, then by the local date that zone gives.
    async fn of(&mut self, pool: &PgPool, at: DateTime<Utc>) -> Result<chrono_tz::Tz> {
        let utc_date = at.date_naive();
        let tz = self.day(pool, utc_date).await?;
        let local_date = at.with_timezone(&tz).date_naive();
        if local_date == utc_date {
            return Ok(tz);
        }
        self.day(pool, local_date).await
    }

    async fn day(&mut self, pool: &PgPool, date: NaiveDate) -> Result<chrono_tz::Tz> {
        if let Some(tz) = self.0.get(&date) {
            return Ok(*tz);
        }
        let tz = day_tz(pool, date).await?;
        self.0.insert(date, tz);
        Ok(tz)
    }

    async fn label(&mut self, pool: &PgPool, title: Option<&str>, at: DateTime<Utc>) -> Result<String> {
        Ok(match title {
            Some(t) => t.to_string(),
            None => fixed_label(&at.with_timezone(&self.of(pool, at).await?)),
        })
    }
}

/// One conversation, whole, for its page. Opening it marks it opened, which
/// keeps its title from changing if a backfill later adds messages to it.
pub async fn get_conversation(pool: &PgPool, id: &str) -> Result<Conversation> {
    load_conversation(pool, id, true).await
}

/// One conversation, whole, shown somewhere other than its page (the texts
/// under an Inbox question). You haven't opened it, so it isn't marked.
pub async fn peek_conversation(pool: &PgPool, id: &str) -> Result<Conversation> {
    load_conversation(pool, id, false).await
}

async fn load_conversation(pool: &PgPool, id: &str, mark: bool) -> Result<Conversation> {
    let (kind, id) = resolve(pool, id).await?;
    let mut tx = pool.begin().await?;
    // While a re-cut holds the conversation the page opens without the mark;
    // the next open sets it.
    let (id, held) = hold(&mut tx, kind, &id, crate::sessionize::carry::Wait::Not).await?;
    if held && mark {
        sqlx::query(&format!("UPDATE {} SET opened_at = COALESCE(opened_at, now()) WHERE id = $1", kind.table()))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    match kind {
        Kind::Messages => message_conversation(pool, id).await,
        Kind::Email | Kind::AiChat => thread_conversation(pool, kind, id).await,
        // `resolve` never finds one: a recorded conversation opens on its day.
        Kind::Audio => Err(not_found()),
    }
}

/// A message conversation, whole.
async fn message_conversation(pool: &PgPool, id: String) -> Result<Conversation> {
    let row = sqlx::query(
        "SELECT conversation_id, is_group_message, started_at, ended_at, participant_ids, title, \
                is_title_yours, summary, summary_model, is_open \
         FROM data_message_session WHERE id = $1",
    )
    .bind(&id)
    .fetch_one(pool)
    .await?;
    let conversation_id: String = row.try_get("conversation_id")?;
    let started_at: DateTime<Utc> = row.try_get("started_at")?;
    let ended_at: DateTime<Utc> = row.try_get("ended_at")?;
    let participant_ids: Vec<String> = row.try_get("participant_ids")?;
    let title: Option<String> = row.try_get("title")?;

    let mut zones = Zones::default();
    let tz = zones.of(pool, started_at).await?;
    let label = zones.label(pool, title.as_deref(), started_at).await?;

    let messages = sqlx::query(
        "SELECT id, message_id, occurred_at, body, from_name, from_identifier, reply_to_message_id, \
                (metadata->>'is_from_me') = 'true' AS from_me, \
                NULLIF(metadata->>'reaction_type', '')::int AS reaction_type, \
                metadata->>'service' AS service, metadata->>'group_title' AS group_title, \
                metadata->'attachments' AS attachments, channel \
         FROM data_communication_message \
         WHERE conversation_id = $1 AND occurred_at >= $2 AND occurred_at <= $3 \
           AND deleted_at_source IS NULL \
         ORDER BY occurred_at, id",
    )
    .bind(&conversation_id)
    .bind(started_at)
    .bind(ended_at)
    .fetch_all(pool)
    .await?;

    let mut how: Option<String> = None;
    let mut group_title: Option<String> = None;
    let mut turns: Vec<Turn> = Vec::new();
    // A reaction names its message by the source's message id.
    let mut by_source_id: HashMap<String, usize> = HashMap::new();
    let mut reactions: Vec<(String, Reaction)> = Vec::new();
    for r in &messages {
        // Absent outside iMessage: a sync that does not say treats a message
        // as someone else's, and the name says who.
        let from_me = r.try_get::<Option<bool>, _>("from_me")?.unwrap_or(false);
        let who = if from_me {
            "You".to_string()
        } else {
            let name: Option<String> = r.try_get("from_name")?;
            let handle: Option<String> = r.try_get("from_identifier")?;
            name.or(handle).unwrap_or_else(|| "Them".to_string())
        };
        if how.is_none() {
            let service: Option<String> = r.try_get("service")?;
            let channel: Option<String> = r.try_get("channel")?;
            how = service.or(channel).filter(|s| !s.is_empty());
        }
        let g: Option<String> = r.try_get("group_title")?;
        if let Some(g) = g.filter(|g| !g.trim().is_empty()) {
            group_title = Some(g);
        }
        let reaction_type: Option<i32> = r.try_get("reaction_type")?;
        if let Some(kind) = reaction_type {
            // 3000 and up take a reaction back; those are not shown.
            if let (Some(kind), Some(target)) = (reaction_kind(kind), r.try_get::<Option<String>, _>("reply_to_message_id")?) {
                reactions.push((target, Reaction { who, kind }));
            }
            continue;
        }
        let source_id: Option<String> = r.try_get("message_id")?;
        if let Some(s) = source_id {
            by_source_id.insert(s, turns.len());
        }
        let attachments: Option<serde_json::Value> = r.try_get("attachments")?;
        turns.push(Turn {
            id: r.try_get("id")?,
            at: r.try_get("occurred_at")?,
            from_me,
            who,
            body: r.try_get::<Option<String>, _>("body")?.filter(|b| !b.trim().is_empty()),
            quoted: None,
            attachments: read_attachments(attachments.as_ref()),
            reactions: Vec::new(),
        });
    }
    for (target, reaction) in reactions {
        if let Some(&n) = by_source_id.get(&target) {
            turns[n].reactions.push(reaction);
        }
    }

    let mut exchanges = Vec::new();
    for r in sqlx::query(
        "SELECT id, ordinal, heading, started_at, ended_at FROM data_session_exchange \
         WHERE session_record_type = $1 AND session_id = $2 ORDER BY ordinal",
    )
    .bind(RECORD_TYPE)
    .bind(&id)
    .fetch_all(pool)
    .await?
    {
        exchanges.push((
            Exchange {
                id: r.try_get("id")?,
                ordinal: r.try_get("ordinal")?,
                heading: r.try_get("heading")?,
                started_at: r.try_get("started_at")?,
                turns: Vec::new(),
            },
            r.try_get::<DateTime<Utc>, _>("ended_at")?,
        ));
    }
    // Each turn goes to the exchange whose span holds it; exchanges cover the
    // session from first message to last.
    for turn in turns {
        let at = turn.at;
        let slot = exchanges.iter().rposition(|(e, _)| e.started_at <= at).unwrap_or(0);
        if let Some((e, _)) = exchanges.get_mut(slot) {
            e.turns.push(turn);
        }
    }
    let exchanges: Vec<Exchange> = exchanges.into_iter().map(|(e, _)| e).collect();

    let with = people(pool, &participant_ids, &exchanges).await?;
    let earlier = neighbor(pool, &mut zones, Kind::Messages, &conversation_id, started_at, true).await?;
    let later = neighbor(pool, &mut zones, Kind::Messages, &conversation_id, started_at, false).await?;
    let links = links(pool, &mut zones, &id).await?;

    let projects = in_projects(pool, &format!("/conversation/{id}")).await?;
    Ok(Conversation {
        id,
        kind: "messages",
        subject: None,
        label,
        title,
        is_title_yours: row.try_get("is_title_yours")?,
        summary: row.try_get("summary")?,
        summary_model: row.try_get("summary_model")?,
        started_at,
        ended_at,
        timezone: tz.name().to_string(),
        day: started_at.with_timezone(&tz).date_naive(),
        is_open: row.try_get("is_open")?,
        is_group: row.try_get("is_group_message")?,
        group_title,
        how: how.unwrap_or_else(|| "Messages".to_string()),
        with,
        exchanges,
        projects,
        earlier,
        later,
        links,
    })
}

/// An email thread or an AI chat, whole. Each email is a section of its own,
/// its quoted replies and signature kept apart to be shown folded. Each
/// question and its answers in an AI chat is an exchange.
async fn thread_conversation(pool: &PgPool, kind: Kind, id: String) -> Result<Conversation> {
    let subject_col = if kind == Kind::Email { "subject" } else { "NULL::text AS subject" };
    let row = sqlx::query(&format!(
        "SELECT conversation_id, started_at, ended_at, participant_ids, title, is_title_yours, summary, \
                summary_model, is_open, source_provider, {subject_col} \
         FROM {} WHERE id = $1",
        kind.table()
    ))
    .bind(&id)
    .fetch_one(pool)
    .await?;
    let conversation_id: String = row.try_get("conversation_id")?;
    let started_at: DateTime<Utc> = row.try_get("started_at")?;
    let participant_ids: Vec<String> = row.try_get("participant_ids")?;
    let title: Option<String> = row.try_get("title")?;
    let subject: Option<String> = row.try_get("subject")?;
    let provider: String = row.try_get("source_provider")?;

    let mut zones = Zones::default();
    let tz = zones.of(pool, started_at).await?;
    let label = zones.label(pool, title.as_deref().or(subject.as_deref()), started_at).await?;
    let members = crate::sessionize::threads::load_members(pool, kind, &conversation_id).await?;
    let turn = |m: &crate::sessionize::threads::Member| Turn {
        id: m.id.clone(),
        at: m.at,
        from_me: m.from_me,
        who: m.who.clone(),
        body: (!m.text.is_empty()).then(|| m.text.clone()),
        quoted: m.quoted.clone(),
        attachments: Vec::new(),
        reactions: Vec::new(),
    };

    let mut exchanges = Vec::new();
    if kind == Kind::Email {
        for (n, m) in members.iter().enumerate() {
            exchanges.push(Exchange { id: m.id.clone(), ordinal: n as i32, heading: None, started_at: m.at, turns: vec![turn(m)] });
        }
    } else {
        for r in sqlx::query(
            "SELECT id, ordinal, heading, started_at, ended_at FROM data_session_exchange \
             WHERE session_record_type = $1 AND session_id = $2 ORDER BY ordinal",
        )
        .bind(kind.record_type())
        .bind(&id)
        .fetch_all(pool)
        .await?
        {
            let (from, to): (DateTime<Utc>, DateTime<Utc>) = (r.try_get("started_at")?, r.try_get("ended_at")?);
            exchanges.push(Exchange {
                id: r.try_get("id")?,
                ordinal: r.try_get("ordinal")?,
                heading: r.try_get("heading")?,
                started_at: from,
                turns: members.iter().filter(|m| m.at >= from && m.at <= to).map(turn).collect(),
            });
        }
    }

    let assistant = members.iter().find(|m| !m.from_me).map_or("an AI assistant".to_string(), |m| m.who.clone());
    let how = match kind {
        Kind::Email => match provider.to_ascii_lowercase().as_str() {
            "gmail" | "google" => "Gmail".to_string(),
            "outlook" | "microsoft" => "Outlook".to_string(),
            _ => "Email".to_string(),
        },
        _ => format!("Imported from {}", assistant),
    };
    let with = if kind == Kind::AiChat {
        vec![Person { id: None, name: assistant.clone() }]
    } else {
        people(pool, &participant_ids, &exchanges).await?
    };
    let earlier = neighbor(pool, &mut zones, kind, &conversation_id, started_at, true).await?;
    let later = neighbor(pool, &mut zones, kind, &conversation_id, started_at, false).await?;

    let projects = in_projects(pool, &format!("/conversation/{id}")).await?;
    Ok(Conversation {
        id,
        kind: if kind == Kind::Email { "email" } else { "ai_chat" },
        subject,
        label,
        title,
        is_title_yours: row.try_get("is_title_yours")?,
        summary: row.try_get("summary")?,
        summary_model: row.try_get("summary_model")?,
        started_at,
        ended_at: row.try_get("ended_at")?,
        timezone: tz.name().to_string(),
        day: started_at.with_timezone(&tz).date_naive(),
        is_open: row.try_get("is_open")?,
        is_group: false,
        group_title: None,
        how,
        with,
        exchanges,
        projects,
        earlier,
        later,
        links: Vec::new(),
    })
}

/// What a tapback type says, or None for one that takes a reaction back.
fn reaction_kind(kind: i32) -> Option<&'static str> {
    match kind {
        2000 => Some("loved"),
        2001 => Some("liked"),
        2002 => Some("disliked"),
        2003 => Some("laughed at"),
        2004 => Some("emphasized"),
        2005 => Some("questioned"),
        _ => None,
    }
}

/// The attachments as `metadata.attachments` describes them.
fn read_attachments(value: Option<&serde_json::Value>) -> Vec<Attachment> {
    let Some(items) = value.and_then(|v| v.as_array()) else { return Vec::new() };
    items
        .iter()
        .enumerate()
        .map(|(index, a)| Attachment {
            index,
            mime_type: a.get("mime_type").and_then(|v| v.as_str()).map(str::to_string),
            name: a.get("filename").and_then(|v| v.as_str()).map(|f| f.rsplit('/').next().unwrap_or(f).to_string()),
        })
        .collect()
}

/// Who was in it: the people the server resolved, in name order, else the
/// names the other side's messages carry.
async fn people(pool: &PgPool, ids: &[String], exchanges: &[Exchange]) -> Result<Vec<Person>> {
    if !ids.is_empty() {
        let rows = sqlx::query(
            "SELECT id, COALESCE(NULLIF(name, ''), id) AS name \
             FROM wiki_people WHERE id = ANY($1) ORDER BY 2",
        )
        .bind(ids)
        .fetch_all(pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            out.push(Person { id: Some(r.try_get("id")?), name: r.try_get("name")? });
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    let mut names: Vec<String> = exchanges
        .iter()
        .flat_map(|e| &e.turns)
        .filter(|t| !t.from_me)
        .map(|t| t.who.clone())
        .collect();
    names.sort();
    names.dedup();
    Ok(names.into_iter().map(|name| Person { id: None, name }).collect())
}

/// The conversation just before (or after) this one in the same chat.
async fn neighbor(
    pool: &PgPool,
    zones: &mut Zones,
    kind: Kind,
    conversation_id: &str,
    started_at: DateTime<Utc>,
    earlier: bool,
) -> Result<Option<Neighbor>> {
    let sql = if earlier {
        format!(
            "SELECT id, title, started_at FROM {} \
             WHERE conversation_id = $1 AND started_at < $2 ORDER BY started_at DESC LIMIT 1",
            kind.table()
        )
    } else {
        format!(
            "SELECT id, title, started_at FROM {} \
             WHERE conversation_id = $1 AND started_at > $2 ORDER BY started_at LIMIT 1",
            kind.table()
        )
    };
    let Some(r) = sqlx::query(&sql).bind(conversation_id).bind(started_at).fetch_optional(pool).await? else {
        return Ok(None);
    };
    let at: DateTime<Utc> = r.try_get("started_at")?;
    let title: Option<String> = r.try_get("title")?;
    Ok(Some(Neighbor { id: r.try_get("id")?, label: zones.label(pool, title.as_deref(), at).await?, started_at: at }))
}

/// The `continues` links on both sides of this conversation, oldest first.
async fn links(pool: &PgPool, zones: &mut Zones, id: &str) -> Result<Vec<Link>> {
    let rows = sqlx::query(
        "SELECT s.id, s.title, s.started_at, l.reason, (l.from_id = $1) AS is_from \
         FROM wiki_session_links l \
         JOIN data_message_session s \
           ON s.id = CASE WHEN l.from_id = $1 THEN l.to_id ELSE l.from_id END \
         WHERE l.kind = 'continues' \
           AND ((l.from_record_type = $2 AND l.from_id = $1) OR (l.to_record_type = $2 AND l.to_id = $1)) \
         ORDER BY s.started_at",
    )
    .bind(id)
    .bind(RECORD_TYPE)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let at: DateTime<Utc> = r.try_get("started_at")?;
        let title: Option<String> = r.try_get("title")?;
        let is_from: bool = r.try_get("is_from")?;
        out.push(Link {
            id: r.try_get("id")?,
            label: zones.label(pool, title.as_deref(), at).await?,
            started_at: at,
            reason: r.try_get("reason")?,
            direction: if is_from { "continues" } else { "continued_by" },
        });
    }
    Ok(out)
}

/// Give a conversation your own title, or with `None` (or only spaces) give
/// it back to the fixed label until the Lite slot titles it again.
pub async fn rename(pool: &PgPool, id: &str, title: Option<&str>) -> Result<Conversation> {
    let (kind, id) = resolve(pool, id).await?;
    let table = kind.table();
    let title = title.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
    if title.as_ref().is_some_and(|t| t.chars().count() > TITLE_MAX) {
        return Err(Error::InvalidInput(format!("A conversation's title can be up to {TITLE_MAX} characters.")));
    }
    let mut tx = pool.begin().await?;
    let (id, held) = hold(&mut tx, kind, &id, crate::sessionize::carry::Wait::Briefly).await?;
    if !held {
        return Err(Error::InvalidInput(BUSY.into()));
    }
    match &title {
        Some(t) => {
            sqlx::query(&format!("UPDATE {table} SET title = $2, is_title_yours = true WHERE id = $1"))
                .bind(&id)
                .bind(t)
                .execute(&mut *tx)
                .await?;
        }
        // The server asks the Lite slot for a title again at once
        // (`sessionize::summaries::title_again`), however old the conversation.
        None => {
            sqlx::query(&format!(
                "UPDATE {table} \
                 SET title = NULL, is_title_yours = false, summarized_at = NULL, summary_tried_at = NULL \
                 WHERE id = $1"
            ))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    get_conversation(pool, &id).await
}

/// The conversation a message, an email or an AI chat turn belongs to, if it
/// has been rolled up into one.
pub async fn part_of(pool: &PgPool, member_id: &str) -> Result<Option<PartOf>> {
    let mut row = None;
    for kind in Kind::ALL {
        let title = if kind == Kind::Email { "COALESCE(s.title, s.subject)" } else { "s.title" };
        row = sqlx::query(&format!(
            "SELECT s.id, {title} AS title, s.started_at FROM {members} m \
             JOIN {table} s \
               ON s.conversation_id = m.conversation_id AND m.occurred_at BETWEEN s.started_at AND s.ended_at \
             WHERE m.id = $1 LIMIT 1",
            members = kind.member_table(),
            table = kind.table(),
        ))
        .bind(member_id)
        .fetch_optional(pool)
        .await?;
        if row.is_some() {
            break;
        }
    }
    let Some(r) = row else { return Ok(None) };
    let at: DateTime<Utc> = r.try_get("started_at")?;
    let title: Option<String> = r.try_get("title")?;
    Ok(Some(PartOf { id: r.try_get("id")?, label: Zones::default().label(pool, title.as_deref(), at).await? }))
}

/// What each of these conversations is called: its title, or its fixed
/// label. An id a merge sent elsewhere is named by where it went.
pub async fn labels(pool: &PgPool, ids: &[String]) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query(
        "SELECT asked.id, s.title, s.started_at FROM unnest($1::text[]) AS asked(id) \
         LEFT JOIN wiki_session_redirects r ON r.from_id = asked.id \
         JOIN ( \
           SELECT id, title, started_at FROM data_message_session \
           UNION ALL SELECT id, COALESCE(title, subject), started_at FROM data_email_session \
           UNION ALL SELECT id, title, started_at FROM data_ai_chat_session \
           UNION ALL SELECT id, title, started_at FROM data_audio_session \
         ) s ON s.id = COALESCE(r.to_id, asked.id)",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut zones = Zones::default();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let title: Option<String> = r.try_get("title")?;
        let label = zones.label(pool, title.as_deref(), r.try_get("started_at")?).await?;
        out.push((r.try_get("id")?, label));
    }
    Ok(out)
}

/// What a search hit on a message carries about its conversation, so an
/// answer can read the exchange instead of one stray line.
#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct HitContext {
    /// The conversation's id; `/conversation/<id>` opens it.
    pub id: String,
    pub label: String,
    pub summary: Option<String>,
    /// The heading of the exchange the message is in, once written.
    pub heading: Option<String>,
    /// The turns around the message in its exchange, one "Name: words" line
    /// each, the message's own line included.
    pub around: String,
}

/// Turns on each side of a hit that its context shows.
const AROUND_TURNS: usize = 4;

/// The longest `around` text, in characters. Ten hits at this size stay
/// well under what one tool result may carry.
const AROUND_CHARS: usize = 1_200;

/// The conversation context of each of these messages that has been cut into
/// a conversation, keyed by message id.
pub async fn around_messages(pool: &PgPool, message_ids: &[String]) -> Result<HashMap<String, HitContext>> {
    let mut out = HashMap::new();
    if message_ids.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query(
        "SELECT m.id AS message_id, s.id, s.conversation_id, s.title, s.summary, s.started_at, s.ended_at, \
                e.heading, e.started_at AS ex_started_at, e.ended_at AS ex_ended_at \
         FROM data_communication_message m \
         JOIN data_message_session s \
           ON s.conversation_id = m.conversation_id AND m.occurred_at BETWEEN s.started_at AND s.ended_at \
         LEFT JOIN data_session_exchange e \
           ON e.session_record_type = $2 AND e.session_id = s.id AND m.occurred_at BETWEEN e.started_at AND e.ended_at \
         WHERE m.id = ANY($1)",
    )
    .bind(message_ids)
    .bind(RECORD_TYPE)
    .fetch_all(pool)
    .await?;
    let mut zones = Zones::default();
    for r in rows {
        let message_id: String = r.try_get("message_id")?;
        let conversation_id: String = r.try_get("conversation_id")?;
        let started_at: DateTime<Utc> = r.try_get("started_at")?;
        // The exchange when the message falls in one, else the whole session.
        let from: DateTime<Utc> = r.try_get::<Option<DateTime<Utc>>, _>("ex_started_at")?.unwrap_or(started_at);
        let to: DateTime<Utc> = match r.try_get::<Option<DateTime<Utc>>, _>("ex_ended_at")? {
            Some(t) => t,
            None => r.try_get("ended_at")?,
        };
        let msgs = crate::sessionize::messages::load_messages(pool, &conversation_id, Some(from), Some(to)).await?;
        let title: Option<String> = r.try_get("title")?;
        out.insert(
            message_id.clone(),
            HitContext {
                id: r.try_get("id")?,
                label: zones.label(pool, title.as_deref(), started_at).await?,
                summary: r.try_get("summary")?,
                heading: r.try_get("heading")?,
                around: around(&msgs, &message_id),
            },
        );
    }
    Ok(out)
}

/// Up to [`AROUND_TURNS`] turns either side of `hit`, reactions left out,
/// dropping the farthest turns first until the text fits [`AROUND_CHARS`].
fn around(msgs: &[crate::sessionize::messages::Msg], hit: &str) -> String {
    let turns: Vec<&crate::sessionize::messages::Msg> = msgs.iter().filter(|m| !m.is_reaction).collect();
    if turns.is_empty() {
        return String::new();
    }
    // A hit on a reaction centres on the turn just before it.
    let at = match turns.iter().position(|m| m.id == hit) {
        Some(i) => i,
        None => {
            let when = msgs.iter().find(|m| m.id == hit).map(|m| m.at);
            when.map_or(0, |w| turns.iter().rposition(|m| m.at <= w).unwrap_or(0))
        }
    };
    let mut lo = at.saturating_sub(AROUND_TURNS);
    let mut hi = (at + AROUND_TURNS + 1).min(turns.len());
    loop {
        let window: Vec<crate::sessionize::messages::Msg> = turns[lo..hi].iter().map(|m| (*m).clone()).collect();
        let text = crate::sessionize::messages::content(&window);
        if text.chars().count() <= AROUND_CHARS || hi - lo == 1 {
            return if text.chars().count() <= AROUND_CHARS {
                text
            } else {
                format!("{}…", text.chars().take(AROUND_CHARS).collect::<String>())
            };
        }
        // Drop from the side that reaches farther from the hit.
        if at - lo >= hi - 1 - at && lo < at {
            lo += 1;
        } else {
            hi -= 1;
        }
    }
}

/// A person's conversations, newest first, `limit` at a time, before `before`.
/// A subject's conversations, newest first: the message and email
/// conversations a person took part in, and every conversation your server
/// linked as being about the subject, with its reason. `before` pages back.
pub async fn for_subject(
    pool: &PgPool,
    subject_id: &str,
    before: Option<DateTime<Utc>>,
    limit: i64,
) -> Result<Vec<ConversationRow>> {
    let rows = sqlx::query(
        "SELECT * FROM ( \
           SELECT DISTINCT ON (id) * FROM ( \
             SELECT id, title, summary, started_at, ended_at, is_group_message AS is_group, NULL::text AS reason, \
                    'messages'::text AS kind \
               FROM data_message_session WHERE $1 = ANY(participant_ids) AND is_conversation \
             UNION ALL \
             SELECT id, COALESCE(title, subject), summary, started_at, ended_at, false, NULL, 'email' FROM data_email_session \
               WHERE $1 = ANY(participant_ids) \
             UNION ALL \
             SELECT s.id, s.title, s.summary, s.started_at, s.ended_at, s.is_group_message, r.reason, 'messages' \
               FROM wiki_refs r JOIN data_message_session s ON s.id = r.source_id \
              WHERE r.entity_id = $1 AND r.role = $4 AND r.source_table = 'data_message_session' \
             UNION ALL \
             SELECT s.id, COALESCE(s.title, s.subject), s.summary, s.started_at, s.ended_at, false, r.reason, 'email' \
               FROM wiki_refs r JOIN data_email_session s ON s.id = r.source_id \
              WHERE r.entity_id = $1 AND r.role = $4 AND r.source_table = 'data_email_session' \
             UNION ALL \
             SELECT s.id, s.title, s.summary, s.started_at, s.ended_at, false, r.reason, 'ai_chat' \
               FROM wiki_refs r JOIN data_ai_chat_session s ON s.id = r.source_id \
              WHERE r.entity_id = $1 AND r.role = $4 AND r.source_table = 'data_ai_chat_session' \
             UNION ALL \
             SELECT s.id, s.title, s.summary, s.started_at, s.ended_at, false, r.reason, 'audio' \
               FROM wiki_refs r JOIN data_audio_session s ON s.id = r.source_id \
              WHERE r.entity_id = $1 AND r.role = $4 AND r.source_table = 'data_audio_session' \
           ) both_ways ORDER BY id, reason NULLS LAST \
         ) c WHERE ($2::timestamptz IS NULL OR started_at < $2) \
         ORDER BY started_at DESC LIMIT $3",
    )
    .bind(subject_id)
    .bind(before)
    .bind(limit.clamp(1, 100))
    .bind(crate::sessionize::about::ROLE)
    .fetch_all(pool)
    .await?;
    let mut zones = Zones::default();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let at: DateTime<Utc> = r.try_get("started_at")?;
        let title: Option<String> = r.try_get("title")?;
        let id: String = r.try_get("id")?;
        let kind: String = r.try_get("kind")?;
        let tz = zones.of(pool, at).await?;
        let route = if kind == "audio" {
            day_route(at, tz)
        } else {
            format!("/conversation/{id}")
        };
        out.push(ConversationRow {
            id,
            label: zones.label(pool, title.as_deref(), at).await?,
            summary: r.try_get("summary")?,
            started_at: at,
            ended_at: r.try_get("ended_at")?,
            timezone: tz.name().to_string(),
            is_group: r.try_get("is_group")?,
            reason: r.try_get("reason")?,
            route,
        });
    }
    Ok(out)
}

/// Remove your server's link from a conversation to a subject. The next read
/// of the conversation does not link it again. A conversation id a re-cut
/// replaced is followed to its heir.
pub async fn remove_about(pool: &PgPool, conversation_id: &str, subject_id: &str) -> Result<()> {
    // A recorded conversation is not found through a source conversation, so
    // it is looked up by its own id when the others do not have it.
    let (kind, id) = match resolve(pool, conversation_id).await {
        Ok(found) => found,
        Err(Error::NotFound(_)) => {
            let mut conn = pool.acquire().await?;
            let id = find(&mut conn, Kind::Audio, conversation_id).await?.ok_or_else(not_found)?;
            (Kind::Audio, id)
        }
        Err(e) => return Err(e),
    };
    if crate::sessionize::about::remove(pool, subject_id, kind.table(), &id).await? {
        Ok(())
    } else {
        Err(Error::NotFound("Your server has no link from that conversation to that page.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_fixed_label_names_the_day_and_its_part() {
        let tz = chrono_tz::America::Chicago;
        let at = |h| tz.with_ymd_and_hms(2026, 3, 3, h, 30, 0).unwrap();
        assert_eq!(fixed_label(&at(9)), "Tuesday morning");
        assert_eq!(fixed_label(&at(14)), "Tuesday afternoon");
        assert_eq!(fixed_label(&at(19)), "Tuesday evening");
        assert_eq!(fixed_label(&at(23)), "Tuesday night");
        assert_eq!(fixed_label(&at(2)), "Monday night", "before 4am is the night before");
        assert_eq!(fixed_label(&at(4)), "Tuesday morning", "4am starts the next day, as the night splits there");
    }

    fn turn(id: &str, minute: u32, body: &str) -> crate::sessionize::messages::Msg {
        crate::sessionize::messages::Msg {
            id: id.into(),
            at: chrono::Utc.with_ymd_and_hms(2026, 3, 3, 19, minute, 0).unwrap(),
            is_reaction: false,
            is_group: false,
            from_me: false,
            from_name: Some("Nick".into()),
            from_handle: None,
            body: Some(body.into()),
            provider: "test".into(),
        }
    }

    #[test]
    fn around_keeps_the_nearest_turns_and_fits_its_cap() {
        let msgs: Vec<_> = (0..20).map(|i| turn(&format!("m{i}"), i, &format!("turn {i}"))).collect();
        let text = around(&msgs, "m10");
        assert_eq!(text.lines().count(), 2 * AROUND_TURNS + 1);
        assert!(text.contains("Nick: turn 6") && text.contains("Nick: turn 14") && !text.contains("turn 5\n"));

        let long: Vec<_> = (0..9).map(|i| turn(&format!("l{i}"), i, &"word ".repeat(80))).collect();
        let text = around(&long, "l4");
        assert!(text.chars().count() <= AROUND_CHARS);
        assert!(text.lines().count() >= 1);
    }

    #[test]
    fn a_reaction_that_takes_one_back_is_not_shown() {
        assert_eq!(reaction_kind(2000), Some("loved"));
        assert_eq!(reaction_kind(3000), None);
    }
}

#[cfg(test)]
mod db_tests {
    use super::*;

    async fn message(pool: &PgPool, id: &str, at: &str, from_me: bool, body: &str, metadata: serde_json::Value) {
        let mut meta = metadata;
        meta["is_from_me"] = serde_json::json!(from_me);
        sqlx::query(
            "INSERT INTO data_communication_message \
               (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, metadata, \
                reply_to_message_id, source_stream_id, source_table, source_provider) \
             VALUES ($1, 'g-' || $1, 'c1', 'imessage', $2, '+15125550100', $3, $4::timestamptz, $5, \
                     $6, 'test:' || $1, 'test', 'test')",
        )
        .bind(id)
        .bind(body)
        .bind(if from_me { None } else { Some("David Okafor") })
        .bind(at)
        .bind(&meta)
        .bind(meta.get("target").and_then(|t| t.as_str()))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn cut(pool: &PgPool) {
        crate::sessionize::messages::run_pass(pool, crate::sessionize::messages::Scope::Everything, Vec::new()).await.unwrap();
    }

    async fn ids(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar("SELECT id FROM data_message_session ORDER BY started_at").fetch_all(pool).await.unwrap()
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_has_its_turns_reactions_neighbors_and_label(pool: PgPool) {
        let svc = serde_json::json!({ "service": "iMessage" });
        message(&pool, "m1", "2026-03-03T19:00:00Z", true, "Dinner Thursday?", svc.clone()).await;
        message(&pool, "m2", "2026-03-03T19:04:00Z", false, "Yes", svc.clone()).await;
        message(&pool, "m3", "2026-03-03T19:05:00Z", true, "", serde_json::json!({ "reaction_type": 2000, "target": "g-m2" })).await;
        message(&pool, "m4", "2026-03-03T21:30:00Z", false, "Booked", svc.clone()).await;
        message(&pool, "m5", "2026-03-05T19:00:00Z", false, "Friday instead?", svc).await;
        cut(&pool).await;
        let [first, second] = <[String; 2]>::try_from(ids(&pool).await).unwrap();

        let c = get_conversation(&pool, &first).await.unwrap();
        assert_eq!(c.label, "Tuesday evening", "no title yet, so the fixed label in the day's zone (UTC here)");
        assert_eq!(c.how, "iMessage");
        assert_eq!(c.with, vec![Person { id: None, name: "David Okafor".into() }]);
        assert_eq!(c.exchanges.len(), 2, "the gap before 21:30 starts an exchange");
        let yes = &c.exchanges[0].turns[1];
        assert_eq!((yes.body.as_deref(), yes.reactions.len()), (Some("Yes"), 1), "the tapback sits on its message");
        assert_eq!(yes.reactions[0].kind, "loved");
        assert_eq!(c.exchanges[0].turns.len(), 2, "a tapback is not a turn");
        assert!(c.earlier.is_none());
        assert_eq!(c.later.as_ref().map(|n| n.id.as_str()), Some(second.as_str()));

        let opened: bool = sqlx::query_scalar("SELECT opened_at IS NOT NULL FROM data_message_session WHERE id = $1")
            .bind(&first)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(opened, "opening the page marks it opened");

        let part = part_of(&pool, "m2").await.unwrap().unwrap();
        assert_eq!(part.id, first);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn your_title_survives_a_lost_message_and_the_model(pool: PgPool) {
        let svc = serde_json::json!({});
        for (id, at) in [("m1", "2026-03-03T19:00:00Z"), ("m2", "2026-03-03T19:01:00Z"), ("m3", "2026-03-03T19:02:00Z")] {
            message(&pool, id, at, false, "Invented", svc.clone()).await;
        }
        cut(&pool).await;
        let id = ids(&pool).await.remove(0);
        let renamed = rename(&pool, &id, Some("  The dinner  ")).await.unwrap();
        assert_eq!((renamed.label.as_str(), renamed.is_title_yours), ("The dinner", true));

        sqlx::query("DELETE FROM data_communication_message WHERE id = 'm3'").execute(&pool).await.unwrap();
        crate::sessionize::messages::rebuild_span(&pool, "2026-03-03T00:00:00Z".parse().unwrap(), "2026-03-04T00:00:00Z".parse().unwrap())
            .await
            .unwrap();
        let after = get_conversation(&pool, &id).await.unwrap();
        assert_eq!(after.title.as_deref(), Some("The dinner"), "a lost message does not take your title");

        let back = rename(&pool, &id, Some(" ")).await.unwrap();
        assert_eq!((back.title, back.is_title_yours), (None, false));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_search_hit_on_a_message_carries_its_exchange(pool: PgPool) {
        let svc = serde_json::json!({});
        message(&pool, "m1", "2026-03-03T19:00:00Z", true, "Dinner Thursday?", svc.clone()).await;
        message(&pool, "m2", "2026-03-03T19:04:00Z", false, "Yes, the noodle place", svc.clone()).await;
        message(&pool, "m3", "2026-03-03T21:30:00Z", false, "Can you bring the game back?", svc.clone()).await;
        message(&pool, "m4", "2026-03-03T21:31:00Z", true, "Will do", svc).await;
        cut(&pool).await;
        sqlx::query("UPDATE data_session_exchange SET heading = 'The board game' WHERE ordinal = 1")
            .execute(&pool)
            .await
            .unwrap();

        let ctx = around_messages(&pool, &["m4".to_string(), "missing".to_string()]).await.unwrap();
        assert_eq!(ctx.len(), 1, "a message with no conversation has no context");
        let c = &ctx["m4"];
        assert_eq!(c.heading.as_deref(), Some("The board game"));
        assert_eq!(c.around, "David Okafor: Can you bring the game back?\nYou: Will do", "only its own exchange");
        assert_eq!(c.label, "Tuesday evening");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_email_thread_opens_email_by_email_with_its_quotes_folded(pool: PgPool) {
        for sql in [
            "INSERT INTO wiki_people (id, name) VALUES ('person_david', 'David Okafor')",
            "INSERT INTO data_communication_email
               (id, message_id, conversation_id, subject, body, from_email, from_name, direction, occurred_at,
                source_stream_id, source_table, source_provider)
             VALUES ('e1', 'e1', 'thread-1', 'The lease', 'Can you read clause 9?', 'david@example.com', 'David Okafor',
                     'received', '2026-03-03T09:00:00Z', 'test:e1', 'test', 'gmail'),
                    ('e2', 'e2', 'thread-1', 'Re: The lease', E'Yes.\n\nOn Tue David wrote:\n> Can you read clause 9?',
                     'me@example.com', NULL, 'sent', '2026-03-05T10:00:00Z', 'test:e2', 'test', 'gmail')",
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role)
             VALUES ('r1', 'person', 'person_david', 'data_communication_email', 'e1', 'sender')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        crate::sessionize::threads::resessionize(&pool, Kind::Email, "thread-1").await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM data_email_session").fetch_one(&pool).await.unwrap();

        let c = get_conversation(&pool, &id).await.unwrap();
        assert_eq!((c.kind, c.label.as_str(), c.how.as_str()), ("email", "The lease", "Gmail"), "untitled, it reads as its subject");
        assert_eq!(c.with, vec![Person { id: Some("person_david".into()), name: "David Okafor".into() }]);
        assert_eq!(c.exchanges.len(), 2, "one section per email");
        let reply = &c.exchanges[1].turns[0];
        assert_eq!((reply.body.as_deref(), reply.from_me), (Some("Yes."), true));
        assert!(reply.quoted.as_deref().is_some_and(|q| q.starts_with("On Tue")), "the quote is kept, apart");

        assert_eq!(part_of(&pool, "e2").await.unwrap().map(|p| p.id), Some(id.clone()));
        let rows = for_subject(&pool, "person_david", None, 10).await.unwrap();
        assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec![id.as_str()]);
        assert_eq!(labels(&pool, &[id.clone()]).await.unwrap(), vec![(id.clone(), "The lease".to_string())]);

        let renamed = rename(&pool, &id, Some("Clause 9")).await.unwrap();
        assert_eq!(renamed.label, "Clause 9");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_ai_chat_opens_question_by_question(pool: PgPool) {
        for (i, (role, at)) in [("user", "09:00"), ("assistant", "09:01"), ("user", "09:05"), ("assistant", "09:06")].iter().enumerate() {
            sqlx::query(
                "INSERT INTO data_content_conversation \
                   (id, conversation_id, message_id, role, content, provider, occurred_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, 'chat-1', $1, $2, 'An invented turn.', 'claude', $3::timestamptz, 'test:' || $1, 'test', 'claude')",
            )
            .bind(format!("c{i}"))
            .bind(role)
            .bind(format!("2026-03-03T{at}:00Z"))
            .execute(&pool)
            .await
            .unwrap();
        }
        crate::sessionize::threads::resessionize(&pool, Kind::AiChat, "chat-1").await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM data_ai_chat_session").fetch_one(&pool).await.unwrap();
        let c = get_conversation(&pool, &id).await.unwrap();
        assert_eq!((c.kind, c.how.as_str()), ("ai_chat", "Imported from Claude"));
        assert_eq!(c.with, vec![Person { id: None, name: "Claude".into() }]);
        assert_eq!(c.exchanges.iter().map(|e| e.turns.len()).collect::<Vec<_>>(), vec![2, 2]);
        assert_eq!(c.exchanges[0].turns[1].who, "Claude");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_merged_id_still_opens_the_conversation(pool: PgPool) {
        let svc = serde_json::json!({});
        message(&pool, "m1", "2026-03-03T22:00:00Z", false, "Late one", svc.clone()).await;
        message(&pool, "m2", "2026-03-03T23:00:00Z", false, "Later one", svc.clone()).await;
        message(&pool, "m3", "2026-03-04T06:00:00Z", false, "Early one", svc.clone()).await;
        cut(&pool).await;
        let [night, morning] = <[String; 2]>::try_from(ids(&pool).await).unwrap();

        // You added the morning to a project.
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('t_1', 'Late nights')").execute(&pool).await.unwrap();
        let add = crate::api::projects::AddProjectItemRequest { url: format!("/conversation/{morning}") };
        crate::api::projects::add_project_item(&pool, "t_1", add).await.unwrap();

        // Sleep recorded from 6:30 moves that night's split from 4am to 6:30,
        // so the two are one conversation. The night has more messages and
        // keeps its id; the morning's id points at it.
        sqlx::query(
            "INSERT INTO data_health_sleep (id, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('s1', '2026-03-04T06:30:00Z', '2026-03-04T10:30:00Z', 'test:s1', 'test', 'test')",
        )
        .execute(&pool)
        .await
        .unwrap();
        crate::sessionize::messages::rebuild_span(&pool, "2026-03-03T00:00:00Z".parse().unwrap(), "2026-03-05T00:00:00Z".parse().unwrap())
            .await
            .unwrap();
        assert_eq!(ids(&pool).await, vec![night.clone()], "the two are one");
        assert_eq!(resolve(&pool, &morning).await.unwrap(), (Kind::Messages, night.clone()), "the merged id redirects");
        let merged = get_conversation(&pool, &morning).await.unwrap();
        assert_eq!(merged.id, night);
        let url: String = sqlx::query_scalar("SELECT url FROM wiki_project_records").fetch_one(&pool).await.unwrap();
        assert_eq!(url, format!("/conversation/{night}"), "the project's link moved with the merge");
        assert_eq!(merged.projects, vec![InProject { id: "t_1".into(), name: "Late nights".into(), reason: None }]);
    }
}
