//! What waits on you that has no row of its own: a message or an email that
//! asks something of you and that you have not answered, and an invite you
//! have not answered. The Inbox lists these beside your tasks and what your
//! server noticed (agents/plan/inbox-tasks-threads-plan.md, "Which messages
//! count").
//!
//! An item is worked out each time it is read, so it leaves on its own once
//! you answer it anywhere your server can see. Its key names the last
//! message, so a new message from the same person is a new item. Done and
//! Later (`app_inbox_marks`) are kept by that key.
//!
//! What you told your Inbox from an item's ⋯ menu ("Don't bring messages
//! from Maya") is a rule (`app_inbox_rules`): a kind, narrowed by the
//! person, the sender or the project. An item a rule covers does not come in.
//! A bring rule ("Bring mail from David", `is_bring`) works the other way:
//! mail from that person or sender comes in even if you never wrote in the
//! conversation, and a rule for the whole kind or a project does not keep it
//! out.
//!
//! The rules, none of which needs a model:
//!
//! - A message conversation is one-to-one, its last message is theirs and
//!   arrived in the last seven days, you have written in it before, and one
//!   of their messages since your last reply has a question mark or starts
//!   as a request ([`ASKS`]).
//! - A mail conversation's last message was received in the last seven
//!   days, and you have sent a message in that conversation before or a
//!   bring rule names its sender. Every newsletter would come in without the
//!   second part.
//! - An invite you have not answered (`response_status = 'needsAction'`)
//!   for an event still ahead.
//!
//! An item's project is the one its own record is filed in: the part of the
//! message conversation it was asked in or the part just before, the mail
//! thread, or the event or its series ([`home`]). The person it is from does
//! not decide it. Someone you pinned to one project writes to you about
//! everything else too.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::{PgPool, Row};

use crate::error::{Error, Result};
use crate::ids::generate_id;

/// How far back a message or an email can be and still wait on you.
const WINDOW_DAYS: i64 = 7;
/// How many of a conversation's last messages its page shows.
const TURNS: i64 = 4;
/// How one of their messages reads as a request when it has no question
/// mark: it starts with one of these, in lower case. A POSIX regex for SQL.
const ASKS: &str = r"^\s*(can you|could you|would you|will you|please|pls|let me know|lmk|are you|do you|did you|when |what |where |should )";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Waiting {
    /// `message:<conversation>:<last message>`, `email:…`, `invite:<event>`.
    pub key: String,
    /// `message` | `email` | `invite`.
    pub kind: &'static str,
    /// Who it is from: a known person's name, else the name or address the
    /// message carries.
    pub who: String,
    pub person_id: Option<String>,
    /// The sender as the message carries it: a phone number or handle, an
    /// address, or an invite's organizer. A rule names it when your server
    /// does not know the person.
    pub sender: String,
    /// The words that ask: their last message, an email's subject, an
    /// invite's title.
    pub title: String,
    /// When the last message arrived, or when the event starts.
    pub occurred_at: DateTime<Utc>,
    /// The active project the item's own record is filed in ([`home`]).
    pub project_id: Option<String>,
    /// Why it is here, in one sentence.
    pub why: String,
    /// Here only because a bring rule names its sender, so only a rule for
    /// that person or sender can keep it out.
    pub brought: bool,
    /// Where to answer it: Messages, Gmail or the calendar.
    pub open_url: Option<String>,
    /// A message's last few turns, oldest first.
    pub turns: Vec<Turn>,
    /// An email's first lines.
    pub preview: Option<String>,
    /// An invite's end and place, and whether it lasts all day: then
    /// `occurred_at` is midnight UTC of its date, not a time.
    pub ended_at: Option<DateTime<Utc>>,
    pub all_day: bool,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Turn {
    pub from_me: bool,
    pub body: String,
    pub occurred_at: DateTime<Utc>,
}

pub async fn waiting(pool: &PgPool) -> Result<Vec<Waiting>> {
    waiting_at(pool, Utc::now()).await
}

pub async fn waiting_at(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Waiting>> {
    collect(pool, now, true).await
}

/// The invites that wait on you, without messages and mail: what
/// `api::notices` reads every minute, so it skips the work it would throw
/// away.
pub async fn invites_at(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Waiting>> {
    collect(pool, now, false).await
}

/// Everything that waits (`whole`), or only invites. The rules and marks
/// apply either way.
async fn collect(pool: &PgPool, now: DateTime<Utc>, whole: bool) -> Result<Vec<Waiting>> {
    let rules = rules(pool).await?;
    let mut out = Vec::new();
    if whole {
        out.extend(messages(pool, now).await?);
        out.extend(emails(pool, now, &rules).await?);
    }
    out.extend(invites(pool, now).await?);
    // A rule for one person or sender settles it. Otherwise a bring rule
    // beats a rule for the whole kind or a project.
    out.retain(|w| {
        let covering = || rules.iter().filter(|r| r.covers(w));
        if covering().any(|r| !r.bring && (r.person_id.is_some() || r.sender.is_some())) {
            return false;
        }
        covering().any(|r| r.bring) || covering().next().is_none()
    });

    let keys: Vec<&str> = out.iter().map(|w| w.key.as_str()).collect();
    let marks = sqlx::query("SELECT key, is_done, remind_at FROM app_inbox_marks WHERE key = ANY($1)")
        .bind(&keys)
        .fetch_all(pool)
        .await?;
    let mut set_aside: HashMap<String, bool> = HashMap::new();
    for r in marks {
        let done: bool = r.try_get("is_done")?;
        let until: Option<DateTime<Utc>> = r.try_get("remind_at")?;
        set_aside.insert(r.try_get("key")?, done || until.is_some_and(|u| u > now));
    }
    out.retain(|w| !set_aside.get(&w.key).copied().unwrap_or(false));
    out.sort_by_key(|w| std::cmp::Reverse(w.occurred_at));
    Ok(out)
}

/// The message conversations that wait on you, by rule B, each with its last
/// few turns.
async fn messages(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Waiting>> {
    let rows = sqlx::query(
        // Each step reads one conversation by its index. A shared CTE over
        // every message was materialized and rescanned for each conversation,
        // which took minutes on a real record.
        "WITH last AS (
            SELECT DISTINCT ON (conversation_id) id, conversation_id, body, occurred_at, from_name,
                   from_identifier, from_handle, is_group_message,
                   COALESCE((metadata->>'is_from_me')::boolean, false) AS from_me
            FROM data_communication_message
            WHERE conversation_id IS NOT NULL AND deleted_at_source IS NULL
              AND occurred_at <= $1 AND occurred_at > $1 - make_interval(days => $2::int)
              AND COALESCE(NULLIF(metadata->>'reaction_type', '')::int, 0) < 2000
            ORDER BY conversation_id, occurred_at DESC, id DESC
         ), theirs AS (
            SELECT * FROM last WHERE NOT from_me AND NOT is_group_message
         )
         SELECT l.id, l.conversation_id, l.body, l.occurred_at, l.from_name, l.from_identifier,
                p.id AS person_id, p.name AS person_name
         FROM theirs l
         CROSS JOIN LATERAL (
            SELECT max(s.occurred_at) AS at FROM data_communication_message s
            WHERE s.conversation_id = l.conversation_id AND s.metadata->>'is_from_me' = 'true'
              AND s.occurred_at <= $1 AND s.deleted_at_source IS NULL
         ) mine
         LEFT JOIN LATERAL (
            SELECT id, NULLIF(name, '') AS name FROM wiki_people
            WHERE l.from_handle <> '' AND handles ? l.from_handle
            ORDER BY id LIMIT 1
         ) p ON true
         WHERE mine.at IS NOT NULL
           AND EXISTS (
              SELECT 1 FROM data_communication_message t
              WHERE t.conversation_id = l.conversation_id
                AND COALESCE((t.metadata->>'is_from_me')::boolean, false) = false
                AND t.occurred_at > mine.at AND t.occurred_at <= $1 AND t.deleted_at_source IS NULL
                AND (t.body LIKE '%?%' OR lower(t.body) ~ $3)
           )",
    )
    .bind(now)
    .bind(WINDOW_DAYS as i32)
    .bind(ASKS)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let conversation: String = r.try_get("conversation_id")?;
        let handle: String = r.try_get("from_identifier")?;
        let person_id: Option<String> = r.try_get("person_id")?;
        let who = r
            .try_get::<Option<String>, _>("person_name")?
            .or(r.try_get::<Option<String>, _>("from_name")?.filter(|n| !n.trim().is_empty()))
            .unwrap_or_else(|| handle.clone());
        let turns = turns(pool, &conversation, now).await?;
        let handle = handle.trim().to_string();
        let occurred_at: DateTime<Utc> = r.try_get("occurred_at")?;
        let project_id = home(pool, Filed::Message { conversation: &conversation, at: occurred_at }).await?;
        out.push(Waiting {
            key: format!("message:{conversation}:{}", r.try_get::<String, _>("id")?),
            kind: "message",
            title: r.try_get::<Option<String>, _>("body")?.unwrap_or_default(),
            occurred_at,
            why: format!("Here because {who} asked you something and you have not replied."),
            brought: false,
            open_url: Some(format!("sms:{handle}")),
            sender: handle.to_lowercase(),
            who,
            person_id,
            project_id,
            turns,
            preview: None,
            ended_at: None,
            all_day: false,
            location: None,
        });
    }
    Ok(out)
}

/// A conversation's last few turns, oldest first. Reactions are left out.
async fn turns(pool: &PgPool, conversation: &str, now: DateTime<Utc>) -> Result<Vec<Turn>> {
    let rows = sqlx::query(
        "SELECT body, occurred_at, COALESCE((metadata->>'is_from_me')::boolean, false) AS from_me
         FROM data_communication_message
         WHERE conversation_id = $1 AND occurred_at <= $2 AND deleted_at_source IS NULL
           AND COALESCE(NULLIF(metadata->>'reaction_type', '')::int, 0) < 2000
           AND COALESCE(body, '') <> ''
         ORDER BY occurred_at DESC, id DESC
         LIMIT $3",
    )
    .bind(conversation)
    .bind(now)
    .bind(TURNS)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows.iter().rev() {
        out.push(Turn { from_me: r.try_get("from_me")?, body: r.try_get("body")?, occurred_at: r.try_get("occurred_at")? });
    }
    Ok(out)
}

/// The mail conversations whose last message is theirs and that you have
/// written in, or whose sender a bring rule names.
async fn emails(pool: &PgPool, now: DateTime<Utc>, rules: &[Rule]) -> Result<Vec<Waiting>> {
    let bring = rules.iter().filter(|r| r.bring);
    let senders: Vec<&str> = bring.clone().filter_map(|r| r.sender.as_deref()).collect();
    let people: Vec<&str> = bring.filter_map(|r| r.person_id.as_deref()).collect();
    let rows = sqlx::query(
        "WITH last AS (
            SELECT DISTINCT ON (conversation_id) *
            FROM data_communication_email
            WHERE conversation_id IS NOT NULL AND deleted_at_source IS NULL
              AND occurred_at <= $1 AND occurred_at > $1 - make_interval(days => $2::int)
            ORDER BY conversation_id, occurred_at DESC, id DESC
         )
         SELECT l.id, l.conversation_id, l.subject, l.body_preview, l.occurred_at, l.from_name, l.from_email,
                l.metadata->>'gmail_id' AS gmail_id, p.id AS person_id, p.name AS person_name, wrote.yes AS wrote
         FROM last l
         LEFT JOIN LATERAL (
            SELECT id, NULLIF(name, '') AS name FROM wiki_people
            WHERE handles ? lower(trim(l.from_email)) OR emails ? lower(trim(l.from_email))
            ORDER BY id LIMIT 1
         ) p ON true
         CROSS JOIN LATERAL (
            SELECT EXISTS (
              SELECT 1 FROM data_communication_email s
              WHERE s.conversation_id = l.conversation_id AND s.direction = 'sent'
                AND s.occurred_at < l.occurred_at AND s.deleted_at_source IS NULL
            ) AS yes
         ) wrote
         WHERE l.direction = 'received'
           AND (wrote.yes OR lower(trim(l.from_email)) = ANY($3) OR p.id = ANY($4))",
    )
    .bind(now)
    .bind(WINDOW_DAYS as i32)
    .bind(&senders)
    .bind(&people)
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let person_id: Option<String> = r.try_get("person_id")?;
        let who = r
            .try_get::<Option<String>, _>("person_name")?
            .or(r.try_get::<Option<String>, _>("from_name")?.filter(|n| !n.trim().is_empty()))
            .unwrap_or(r.try_get("from_email")?);
        let gmail_id: Option<String> = r.try_get("gmail_id")?;
        let sender: String = r.try_get::<String, _>("from_email")?.trim().to_lowercase();
        let brought = !r.try_get::<bool, _>("wrote")?;
        let conversation: String = r.try_get("conversation_id")?;
        let why = if brought {
            format!("Here because you asked your Inbox to bring mail from {who}.")
        } else {
            format!("Here because {who} wrote back in a conversation you started or answered.")
        };
        out.push(Waiting {
            key: format!("email:{conversation}:{}", r.try_get::<String, _>("id")?),
            kind: "email",
            title: r.try_get::<Option<String>, _>("subject")?.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "(No subject)".into()),
            occurred_at: r.try_get("occurred_at")?,
            why,
            brought,
            open_url: gmail_id.map(|id| format!("https://mail.google.com/mail/u/0/#all/{id}")),
            project_id: home(pool, Filed::Email { conversation: &conversation }).await?,
            who,
            person_id,
            sender,
            turns: Vec::new(),
            preview: r.try_get("body_preview")?,
            ended_at: None,
            all_day: false,
            location: None,
        });
    }
    Ok(out)
}

/// The invites you have not answered, for events still ahead.
async fn invites(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Waiting>> {
    let rows = sqlx::query(
        "SELECT e.id, e.title, e.started_at, e.ended_at, e.is_all_day, e.location_name, e.organizer_identifier, e.external_url,
                NULLIF(trim(e.metadata->'organizer'->>'displayName'), '') AS organizer_name,
                p.id AS person_id, p.name AS person_name
         FROM data_calendar_event e
         LEFT JOIN LATERAL (
            SELECT id, NULLIF(name, '') AS name FROM wiki_people
            WHERE e.organizer_identifier IS NOT NULL
              AND (handles ? lower(trim(e.organizer_identifier)) OR emails ? lower(trim(e.organizer_identifier)))
            ORDER BY id LIMIT 1
         ) p ON true
         WHERE e.response_status = 'needsAction' AND e.deleted_at_source IS NULL
           AND (e.started_at > $1 OR (e.is_all_day AND e.ended_at > $1))",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let person_id: Option<String> = r.try_get("person_id")?;
        let sender: String = r.try_get::<Option<String>, _>("organizer_identifier")?.unwrap_or_default().trim().to_lowercase();
        // An event on a shared calendar has the calendar as its organizer.
        // The calendar's address is a long id, so it is never shown as a name.
        let address = Some(sender.clone()).filter(|s| !s.is_empty() && !s.ends_with("calendar.google.com"));
        let who: String = r
            .try_get::<Option<String>, _>("person_name")?
            .or(r.try_get("organizer_name")?)
            .or(address)
            .unwrap_or_else(|| if sender.is_empty() { "Someone".into() } else { "A shared calendar".into() });
        let event: String = r.try_get("id")?;
        out.push(Waiting {
            key: format!("invite:{event}"),
            kind: "invite",
            title: r.try_get::<Option<String>, _>("title")?.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "An invite".into()),
            occurred_at: r.try_get("started_at")?,
            why: if who == "A shared calendar" {
                "Here because this is on a shared calendar and you have not answered.".into()
            } else {
                format!("Here because {who} invited you and you have not answered.")
            },
            brought: false,
            open_url: r.try_get("external_url")?,
            project_id: home(pool, Filed::Invite { event: &event }).await?,
            who,
            person_id,
            sender,
            turns: Vec::new(),
            preview: None,
            ended_at: r.try_get("ended_at")?,
            all_day: r.try_get::<Option<bool>, _>("is_all_day")?.unwrap_or(false),
            location: r.try_get("location_name")?,
        });
    }
    Ok(out)
}

/// The record an item rests on, as a project files it.
enum Filed<'a> {
    /// The message conversation's latest part that was read or is filed,
    /// started by the message sent `at` and ended no more than a day before
    /// it. A question that opens a new part is not read until you answer, so
    /// it takes the project of the talk just before it. A part that grows is
    /// read again and keeps its filing meanwhile. A part read and filed
    /// nowhere gives no project.
    Message { conversation: &'a str, at: DateTime<Utc> },
    /// The mail thread.
    Email { conversation: &'a str },
    /// The calendar event, or any event of its series: a project takes one
    /// instance of a repeating event.
    Invite { event: &'a str },
}

/// The first project, in your order, that the item's record is filed in and
/// that is open.
async fn home(pool: &PgPool, filed: Filed<'_>) -> Result<Option<String>> {
    // The record's rows, then which of them, with $1 the conversation or the
    // event and $2 the message's time.
    let (record, which, id, at) = match filed {
        Filed::Message { conversation, at } => (
            "data_message_session s
             JOIN wiki_project_records r ON r.source_table = 'data_message_session' AND r.source_id = s.id",
            "s.id = (SELECT p.id FROM data_message_session p
                      WHERE p.conversation_id = $1
                        AND p.started_at <= $2 AND p.ended_at >= $2 - interval '1 day'
                        AND (p.summarized_at IS NOT NULL
                             OR EXISTS (SELECT 1 FROM wiki_project_records f
                                         WHERE f.source_table = 'data_message_session' AND f.source_id = p.id))
                      ORDER BY p.started_at DESC LIMIT 1)",
            conversation,
            Some(at),
        ),
        Filed::Email { conversation } => (
            "data_email_session s
             JOIN wiki_project_records r ON r.source_table = 'data_email_session' AND r.source_id = s.id",
            "s.conversation_id = $1",
            conversation,
            None,
        ),
        Filed::Invite { event } => (
            "wiki_project_records r",
            "r.source_table = 'data_calendar_event'
             AND r.source_id IN (SELECT e.id FROM data_calendar_event e
                                  WHERE e.id = $1
                                     OR e.series_id = (SELECT o.series_id FROM data_calendar_event o WHERE o.id = $1))",
            event,
            None,
        ),
    };
    let sql = format!(
        "SELECT t.id FROM {record}
         JOIN app_projects t ON t.id = r.project_id
         WHERE {which} AND t.archived_at IS NULL AND t.deleted_at IS NULL
         ORDER BY t.sort_order, t.id LIMIT 1"
    );
    let mut query = sqlx::query_scalar(&sql).bind(id);
    if let Some(at) = at {
        query = query.bind(at);
    }
    Ok(query.fetch_optional(pool).await?)
}

/// What you told your Inbox: don't bring this kind of item, from this
/// person or sender, or for this project. With none of the three it covers
/// the whole kind. A bring rule (`bring`) brings mail from one person or
/// sender instead.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Rule {
    pub id: String,
    pub kind: String,
    pub person_id: Option<String>,
    pub sender: Option<String>,
    pub project_id: Option<String>,
    /// Bring this person's mail, rather than keep it out.
    pub bring: bool,
    /// The rule in one sentence: "Don't bring messages from Maya".
    pub sentence: String,
    pub created_at: DateTime<Utc>,
}

impl Rule {
    fn covers(&self, w: &Waiting) -> bool {
        self.kind == w.kind
            && self.person_id.as_ref().is_none_or(|p| w.person_id.as_ref() == Some(p))
            && self.sender.as_ref().is_none_or(|s| *s == w.sender)
            && self.project_id.as_ref().is_none_or(|t| w.project_id.as_ref() == Some(t))
    }
}

/// A rule to add, from an item's ⋯ menu.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct NewRule {
    pub kind: String,
    #[serde(default)]
    pub person_id: Option<String>,
    #[serde(default)]
    pub sender: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub bring: bool,
}

/// The words for a kind of item in a rule's sentence.
fn kind_words(kind: &str) -> &'static str {
    match kind {
        "message" => "messages",
        "email" => "mail",
        _ => "invites",
    }
}

/// Every rule, newest first, each with its sentence.
pub async fn rules(pool: &PgPool) -> Result<Vec<Rule>> {
    let rows = sqlx::query(
        "SELECT r.id, r.kind, r.person_id, r.sender, r.project_id, r.is_bring, r.created_at,
                NULLIF(p.name, '') AS person_name, t.name AS project_name
         FROM app_inbox_rules r
         LEFT JOIN wiki_people p ON p.id = r.person_id
         LEFT JOIN app_projects t ON t.id = r.project_id
         ORDER BY r.created_at DESC, r.id",
    )
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let kind: String = r.try_get("kind")?;
        let person_id: Option<String> = r.try_get("person_id")?;
        let sender: Option<String> = r.try_get("sender")?;
        let project_id: Option<String> = r.try_get("project_id")?;
        let person_name: Option<String> = r.try_get("person_name")?;
        let project_name: Option<String> = r.try_get("project_name")?;
        let bring: bool = r.try_get("is_bring")?;
        let mut sentence = format!("{} {}", if bring { "Bring" } else { "Don't bring" }, kind_words(&kind));
        if let Some(who) = person_name.or(sender.clone()) {
            sentence.push_str(&format!(" from {who}"));
        }
        if let Some(name) = project_name {
            sentence.push_str(&format!(" for {name}"));
        }
        out.push(Rule { id: r.try_get("id")?, kind, person_id, sender, project_id, bring, sentence, created_at: r.try_get("created_at")? });
    }
    Ok(out)
}

/// Add a rule. The same rule twice is one rule, and a rule for one person or
/// sender replaces the opposite rule for them.
pub async fn add_rule(pool: &PgPool, new: NewRule) -> Result<Rule> {
    if !["message", "email", "invite"].contains(&new.kind.as_str()) {
        return Err(Error::InvalidInput(format!("{} is not something that waits in the Inbox", new.kind)));
    }
    let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let person_id = clean(new.person_id);
    let sender = clean(new.sender).map(|s| s.to_lowercase());
    let project_id = clean(new.project_id);
    if new.bring && (new.kind != "email" || project_id.is_some() || (person_id.is_none() && sender.is_none())) {
        return Err(Error::InvalidInput("Your Inbox can bring mail from one person or sender".into()));
    }
    let mut parts = vec![new.kind.as_str(), person_id.as_deref().unwrap_or(""), sender.as_deref().unwrap_or(""), project_id.as_deref().unwrap_or("")];
    if new.bring {
        parts.push("bring");
    }
    let id = generate_id("inrule", &parts);
    let mut tx = pool.begin().await?;
    if project_id.is_none() && (person_id.is_some() || sender.is_some()) {
        sqlx::query(
            "DELETE FROM app_inbox_rules
             WHERE kind = $1 AND is_bring <> $2 AND project_id IS NULL
               AND person_id IS NOT DISTINCT FROM $3 AND sender IS NOT DISTINCT FROM $4",
        )
        .bind(&new.kind)
        .bind(new.bring)
        .bind(&person_id)
        .bind(&sender)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO app_inbox_rules (id, kind, person_id, sender, project_id, is_bring) VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(&id)
    .bind(&new.kind)
    .bind(&person_id)
    .bind(&sender)
    .bind(&project_id)
    .bind(new.bring)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    rules(pool)
        .await?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| Error::NotFound(format!("The rule {id} was not saved")))
}

/// Remove a rule: what it kept out comes back, if it still waits on you.
pub async fn remove_rule(pool: &PgPool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM app_inbox_rules WHERE id = $1").bind(id).execute(pool).await?;
    Ok(())
}

fn check_key(key: &str) -> Result<()> {
    if ["message:", "email:", "invite:"].iter().any(|p| key.starts_with(p)) {
        Ok(())
    } else {
        Err(Error::InvalidInput(format!("{key} is not something that waits in the Inbox")))
    }
}

/// Done: you answered it somewhere your server cannot see.
pub async fn done(pool: &PgPool, key: &str) -> Result<()> {
    check_key(key)?;
    sqlx::query(
        "INSERT INTO app_inbox_marks (key, is_done) VALUES ($1, true)
         ON CONFLICT (key) DO UPDATE SET is_done = true, updated_at = now()",
    )
    .bind(key)
    .execute(pool)
    .await?;
    Ok(())
}

/// Later: out of the Inbox until `remind_at`.
pub async fn later(pool: &PgPool, key: &str, remind_at: DateTime<Utc>) -> Result<()> {
    later_at(pool, key, remind_at, Utc::now()).await
}

pub async fn later_at(pool: &PgPool, key: &str, remind_at: DateTime<Utc>, now: DateTime<Utc>) -> Result<()> {
    check_key(key)?;
    if remind_at <= now {
        return Err(Error::InvalidInput("Later needs a time that has not passed".into()));
    }
    if remind_at > now + Duration::days(366) {
        return Err(Error::InvalidInput("Later can be at most a year away".into()));
    }
    sqlx::query(
        "INSERT INTO app_inbox_marks (key, remind_at) VALUES ($1, $2)
         ON CONFLICT (key) DO UPDATE SET remind_at = $2, is_done = false, updated_at = now()",
    )
    .bind(key)
    .bind(remind_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// The Inbox items of your server's that were showing at your last look.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InboxSeen {
    pub keys: Vec<String>,
    pub seen_at: DateTime<Utc>,
}

/// Your last look at the Inbox, or None if you have not opened it since
/// your server began keeping it.
pub async fn seen(pool: &PgPool) -> Result<Option<InboxSeen>> {
    let row: Option<(Vec<String>, DateTime<Utc>)> =
        sqlx::query_as("SELECT keys, seen_at FROM app_inbox_seen").fetch_optional(pool).await?;
    Ok(row.map(|(keys, seen_at)| InboxSeen { keys, seen_at }))
}

/// The most keys one look records. The Inbox shows far fewer.
const SEEN_KEYS_MAX: usize = 2000;

/// You opened the Inbox: what is showing now is what you have seen. The
/// set replaces the last one, so an item that left and comes back later
/// reads as new.
pub async fn mark_seen(pool: &PgPool, keys: &[String]) -> Result<()> {
    if keys.len() > SEEN_KEYS_MAX {
        return Err(Error::InvalidInput(format!("At most {SEEN_KEYS_MAX} keys at once")));
    }
    let mut keys: Vec<&str> = keys.iter().map(|k| k.trim()).filter(|k| !k.is_empty()).collect();
    keys.sort_unstable();
    keys.dedup();
    sqlx::query(
        "INSERT INTO app_inbox_seen (id, keys, seen_at) VALUES (true, $1, now())
         ON CONFLICT (id) DO UPDATE SET keys = $1, seen_at = now()",
    )
    .bind(&keys)
    .execute(pool)
    .await?;
    Ok(())
}

/// Undo Done or Later: the item is back if it still waits on you.
pub async fn unmark(pool: &PgPool, key: &str) -> Result<()> {
    check_key(key)?;
    sqlx::query("DELETE FROM app_inbox_marks WHERE key = $1").bind(key).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    async fn message(pool: &PgPool, id: &str, conversation: &str, from_me: bool, body: &str, when: &str, group: bool) {
        sqlx::query(
            "INSERT INTO data_communication_message
               (id, message_id, conversation_id, channel, body, from_identifier, from_name, from_handle,
                is_group_message, occurred_at, metadata, source_stream_id, source_table, source_provider)
             VALUES ($1, $1, $2, 'imessage', $3, $4, $5, $6, $7, $8, jsonb_build_object('is_from_me', $9::boolean),
                     'stream_' || $1, 'imessage', 'mac')",
        )
        .bind(id)
        .bind(conversation)
        .bind(body)
        .bind(if from_me { "me" } else { "+15125550101" })
        .bind(if from_me { None } else { Some("Maya") })
        .bind(if from_me { "" } else { "+15125550101" })
        .bind(group)
        .bind(at(when))
        .bind(from_me)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_message_waits_only_when_it_asks_and_you_have_not_replied(pool: PgPool) {
        let now = at("2030-01-09T12:00:00Z");
        // Asks, and you wrote in it before: waits.
        message(&pool, "m1", "c_run", true, "Long run this weekend?", "2030-01-07T09:00:00Z", false).await;
        message(&pool, "m2", "c_run", false, "Does Sunday still work? I can do 7 or 8 am.", "2030-01-08T18:00:00Z", false).await;
        // Ends with their thanks: does not wait.
        message(&pool, "m3", "c_thanks", true, "Here is the recipe", "2030-01-07T09:00:00Z", false).await;
        message(&pool, "m4", "c_thanks", false, "thanks!", "2030-01-08T09:00:00Z", false).await;
        // A request with no question mark: waits.
        message(&pool, "m5", "c_lease", true, "Sent it over", "2030-01-06T09:00:00Z", false).await;
        message(&pool, "m6", "c_lease", false, "Can you sign page two by Friday", "2030-01-08T10:00:00Z", false).await;
        // You have the last word: does not wait.
        message(&pool, "m7", "c_done", false, "Are you coming?", "2030-01-08T10:00:00Z", false).await;
        message(&pool, "m8", "c_done", true, "Yes", "2030-01-08T11:00:00Z", false).await;
        // You never wrote in it: does not wait.
        message(&pool, "m9", "c_code", false, "What is your code?", "2030-01-08T10:00:00Z", false).await;
        // A group that does not name you: does not wait.
        message(&pool, "m10", "c_group", true, "Count me in", "2030-01-07T10:00:00Z", true).await;
        message(&pool, "m11", "c_group", false, "Who brings drinks?", "2030-01-08T10:00:00Z", true).await;
        // Too old: does not wait.
        message(&pool, "m12", "c_old", true, "See you", "2029-12-20T10:00:00Z", false).await;
        message(&pool, "m13", "c_old", false, "Did you get home?", "2029-12-21T10:00:00Z", false).await;

        let keys: Vec<String> = waiting_at(&pool, now).await.unwrap().into_iter().map(|w| w.key).collect();
        assert_eq!(keys, vec!["message:c_run:m2", "message:c_lease:m6"]);

        let first = &waiting_at(&pool, now).await.unwrap()[0];
        assert_eq!(first.who, "Maya");
        assert_eq!(first.turns.len(), 2);
        assert!(first.turns[0].from_me && !first.turns[1].from_me);

        // Your reply clears it on the next read.
        message(&pool, "m14", "c_run", true, "Sunday at 8 works", "2030-01-09T08:00:00Z", false).await;
        let keys: Vec<String> = waiting_at(&pool, now).await.unwrap().into_iter().map(|w| w.key).collect();
        assert_eq!(keys, vec!["message:c_lease:m6"]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_look_at_the_inbox_replaces_the_keys_seen(pool: PgPool) {
        assert_eq!(seen(&pool).await.unwrap(), None, "never opened");
        mark_seen(&pool, &["who:b".into(), "note:a".into(), " ".into(), "note:a".into()]).await.unwrap();
        assert_eq!(seen(&pool).await.unwrap().unwrap().keys, vec!["note:a".to_string(), "who:b".to_string()]);
        mark_seen(&pool, &["who:c".into()]).await.unwrap();
        assert_eq!(seen(&pool).await.unwrap().unwrap().keys, vec!["who:c".to_string()]);
        mark_seen(&pool, &[]).await.unwrap();
        assert_eq!(seen(&pool).await.unwrap().unwrap().keys, Vec::<String>::new(), "opened while empty is still a look");
        let too_many: Vec<String> = (0..=SEEN_KEYS_MAX).map(|i| format!("note:{i}")).collect();
        assert!(mark_seen(&pool, &too_many).await.is_err());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn done_and_later_set_an_item_aside_until_a_new_message(pool: PgPool) {
        let now = at("2030-01-09T12:00:00Z");
        message(&pool, "m1", "c_run", true, "Long run?", "2030-01-07T09:00:00Z", false).await;
        message(&pool, "m2", "c_run", false, "Does Sunday work?", "2030-01-08T18:00:00Z", false).await;

        done(&pool, "message:c_run:m2").await.unwrap();
        assert!(waiting_at(&pool, now).await.unwrap().is_empty());
        unmark(&pool, "message:c_run:m2").await.unwrap();
        assert_eq!(waiting_at(&pool, now).await.unwrap().len(), 1);

        later_at(&pool, "message:c_run:m2", at("2030-01-10T08:00:00Z"), now).await.unwrap();
        assert!(waiting_at(&pool, now).await.unwrap().is_empty());
        assert_eq!(waiting_at(&pool, at("2030-01-10T09:00:00Z")).await.unwrap().len(), 1);

        // A new question from them is a new item.
        done(&pool, "message:c_run:m2").await.unwrap();
        message(&pool, "m3", "c_run", false, "Or Saturday?", "2030-01-09T10:00:00Z", false).await;
        let keys: Vec<String> = waiting_at(&pool, now).await.unwrap().into_iter().map(|w| w.key).collect();
        assert_eq!(keys, vec!["message:c_run:m3"]);

        assert!(later_at(&pool, "message:c_run:m3", at("2030-01-01T00:00:00Z"), now).await.is_err());
        assert!(done(&pool, "task:t1").await.is_err());
    }

    /// A question that opens a new part of a conversation is not read until
    /// you answer, so it takes the project of the part read just before it,
    /// within a day. A part that grew keeps its filing until it is read
    /// again. An invite takes the project its series is filed in.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_item_takes_the_project_of_the_talk_or_series_before_it(pool: PgPool) {
        sqlx::query("INSERT INTO app_projects (id, name, sort_order) VALUES ('thr_run', 'Marathon in April', 1)")
            .execute(&pool)
            .await
            .unwrap();
        let file = |table: &'static str, id: &'static str| {
            let pool = pool.clone();
            async move {
                let source = crate::api::project_records::Source::of_record(table, id);
                crate::api::project_records::link_by_model(&pool, "thr_run", &source, "the long run", None).await.unwrap();
            }
        };
        // Two conversations, each with a part that was read and filed, then a
        // new question in a part of one voice: one the next morning, one
        // three days on.
        for (conv, read_at, asked_at) in
            [("c_run", "2030-01-07T09:00:00Z", "2030-01-08T08:00:00Z"), ("c_old", "2030-01-05T09:00:00Z", "2030-01-08T09:00:00Z")]
        {
            message(&pool, &format!("{conv}_1"), conv, true, "Long run Sunday?", read_at, false).await;
            message(&pool, &format!("{conv}_2"), conv, false, "Same pace as last week?", asked_at, false).await;
            sqlx::query(
                "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, \
                                                   source_provider, summarized_at) \
                 VALUES ($1 || '_read', $1, $2::timestamptz, $2::timestamptz, 2, 'You: Long run Sunday?', true, 'mac', $2::timestamptz), \
                        ($1 || '_new', $1, $3::timestamptz, $3::timestamptz, 1, 'Maya: Same pace as last week?', false, 'mac', NULL)",
            )
            .bind(conv)
            .bind(read_at)
            .bind(asked_at)
            .execute(&pool)
            .await
            .unwrap();
        }
        file("message_session", "c_run_read").await;
        file("message_session", "c_old_read").await;
        // A part that grew with the question is read again later, and keeps
        // its filing meanwhile.
        message(&pool, "c_grow_1", "c_grow", true, "Long run Sunday?", "2030-01-08T07:00:00Z", false).await;
        message(&pool, "c_grow_2", "c_grow", false, "Same pace as last week?", "2030-01-08T08:30:00Z", false).await;
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider) \
             VALUES ('c_grow_part', 'c_grow', '2030-01-08T07:00:00Z', '2030-01-08T08:30:00Z', 2, 'You: Long run Sunday?', true, 'mac')",
        )
        .execute(&pool)
        .await
        .unwrap();
        file("message_session", "c_grow_part").await;

        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, response_status, organizer_identifier, series_id,
                                              source_stream_id, source_table, source_provider)
             VALUES ('ev_run_1', 'Club run', '2030-01-04T07:00:00Z', '2030-01-04T08:00:00Z', 'accepted',
                     'coach@example.com', 'ser_run', 'stream_r1', 'google_calendar', 'google'),
                    ('ev_run_2', 'Club run', '2030-01-11T07:00:00Z', '2030-01-11T08:00:00Z', 'needsAction',
                     'coach@example.com', 'ser_run', 'stream_r2', 'google_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        file("calendar_event", "ev_run_1").await;

        let got = waiting_at(&pool, at("2030-01-08T12:00:00Z")).await.unwrap();
        let home = |key: &str| match got.iter().find(|w| w.key == key) {
            Some(w) => w.project_id.clone(),
            None => panic!("no Inbox item {key}"),
        };
        assert_eq!(home("message:c_run:c_run_2").as_deref(), Some("thr_run"), "the talk just before");
        assert_eq!(home("message:c_old:c_old_2"), None, "talk three days old does not say");
        assert_eq!(home("message:c_grow:c_grow_2").as_deref(), Some("thr_run"), "a part that grew");
        assert_eq!(home("invite:ev_run_2").as_deref(), Some("thr_run"), "the series");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_rule_keeps_out_what_it_names_and_removing_it_brings_it_back(pool: PgPool) {
        let now = at("2030-01-09T12:00:00Z");
        sqlx::query("INSERT INTO wiki_people (id, name, handles) VALUES ('person_maya', 'Maya', '[\"+15125550101\"]')")
            .execute(&pool)
            .await
            .unwrap();
        // Maya is pinned to the first project, and the conversation is filed
        // in the second: the filing decides the item's project.
        sqlx::query("INSERT INTO app_projects (id, name, sort_order) VALUES ('thr_gifts', 'Gifts', 1), ('thr_run', 'Marathon in April', 2)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_project_items (project_id, url) VALUES ('thr_gifts', '/person/person_maya')").execute(&pool).await.unwrap();
        message(&pool, "m1", "c_run", true, "Long run?", "2030-01-07T09:00:00Z", false).await;
        message(&pool, "m2", "c_run", false, "Does Sunday work?", "2030-01-08T18:00:00Z", false).await;
        let w = &waiting_at(&pool, now).await.unwrap()[0];
        assert_eq!(w.project_id, None, "a pinned person does not give the item a project");
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider, summarized_at) \
             VALUES ('msess_run', 'c_run', '2030-01-07T09:00:00Z', '2030-01-08T18:00:00Z', 2, E'You: Long run?\\nMaya: Does Sunday work?', true, 'mac', '2030-01-08T19:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let source = crate::api::project_records::Source::of_record("message_session", "msess_run");
        crate::api::project_records::link_by_model(&pool, "thr_run", &source, "the long run", None).await.unwrap();
        let w = &waiting_at(&pool, now).await.unwrap()[0];
        assert_eq!((w.person_id.as_deref(), w.project_id.as_deref(), w.sender.as_str()), (Some("person_maya"), Some("thr_run"), "+15125550101"));

        // From the person.
        let r = add_rule(&pool, NewRule { kind: "message".into(), person_id: Some("person_maya".into()), ..Default::default() }).await.unwrap();
        assert_eq!(r.sentence, "Don't bring messages from Maya");
        assert!(waiting_at(&pool, now).await.unwrap().is_empty());
        // The same rule twice is one rule.
        add_rule(&pool, NewRule { kind: "message".into(), person_id: Some("person_maya".into()), ..Default::default() }).await.unwrap();
        assert_eq!(rules(&pool).await.unwrap().len(), 1);
        remove_rule(&pool, &r.id).await.unwrap();
        assert_eq!(waiting_at(&pool, now).await.unwrap().len(), 1);

        // For the project, by the sender, and the whole kind.
        for new in [
            NewRule { kind: "message".into(), project_id: Some("thr_run".into()), ..Default::default() },
            NewRule { kind: "message".into(), sender: Some("+15125550101".into()), ..Default::default() },
            NewRule { kind: "message".into(), ..Default::default() },
        ] {
            let r = add_rule(&pool, new).await.unwrap();
            assert!(waiting_at(&pool, now).await.unwrap().is_empty(), "{}", r.sentence);
            remove_rule(&pool, &r.id).await.unwrap();
        }
        // A rule for another kind does not touch messages.
        add_rule(&pool, NewRule { kind: "email".into(), ..Default::default() }).await.unwrap();
        assert_eq!(waiting_at(&pool, now).await.unwrap().len(), 1);
        assert_eq!(rules(&pool).await.unwrap()[0].sentence, "Don't bring mail");
        assert!(add_rule(&pool, NewRule { kind: "task".into(), ..Default::default() }).await.is_err());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn mail_waits_in_conversations_you_wrote_in_and_invites_until_answered(pool: PgPool) {
        let now = at("2030-01-09T12:00:00Z");
        let mail = |id: &'static str, conv: &'static str, dir: &'static str, when: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query(
                    "INSERT INTO data_communication_email
                       (id, message_id, conversation_id, subject, from_email, from_name, direction, occurred_at,
                        metadata, source_stream_id, source_table, source_provider)
                     VALUES ($1, $1, $2, 'The lease', 'david@example.com', 'David Okafor', $3, $4,
                             jsonb_build_object('gmail_id', $1), 'stream_' || $1, 'gmail', 'google')",
                )
                .bind(id)
                .bind(conv)
                .bind(dir)
                .bind(at(when))
                .execute(&pool)
                .await
                .unwrap();
            }
        };
        mail("e1", "t_lease", "sent", "2030-01-06T09:00:00Z").await;
        mail("e2", "t_lease", "received", "2030-01-08T09:00:00Z").await;
        mail("e3", "t_news", "received", "2030-01-08T09:00:00Z").await;
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, response_status, organizer_identifier,
                                              source_stream_id, source_table, source_provider)
             VALUES ('ev_dinner', 'Dinner at Nick''s', '2030-01-12T19:00:00Z', '2030-01-12T22:00:00Z', 'needsAction',
                     'nick@example.com', 'stream_ev', 'google_calendar', 'google'),
                    ('ev_past', 'Old party', '2030-01-02T19:00:00Z', '2030-01-02T22:00:00Z', 'needsAction',
                     'nick@example.com', 'stream_ev2', 'google_calendar', 'google'),
                    ('ev_yes', 'Lunch', '2030-01-11T12:00:00Z', '2030-01-11T13:00:00Z', 'accepted',
                     'nick@example.com', 'stream_ev3', 'google_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        // Two events on shared calendars: one calendar has a name, one has only its address.
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, response_status, organizer_identifier,
                                              metadata, source_stream_id, source_table, source_provider)
             VALUES ('ev_club', 'Book club', '2030-01-13T19:00:00Z', '2030-01-13T20:00:00Z', 'needsAction',
                     'c_0a1b2c@group.calendar.google.com',
                     '{\"organizer\": {\"email\": \"c_0a1b2c@group.calendar.google.com\", \"displayName\": \"Book club\"}}',
                     'stream_ev4', 'google_calendar', 'google'),
                    ('ev_bare', 'Choir', '2030-01-14T19:00:00Z', '2030-01-14T20:00:00Z', 'needsAction',
                     'c_3d4e5f@group.calendar.google.com', '{}', 'stream_ev5', 'google_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let got = waiting_at(&pool, now).await.unwrap();
        let keys: Vec<&str> = got.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys, vec!["invite:ev_bare", "invite:ev_club", "invite:ev_dinner", "email:t_lease:e2"]);
        let of = |key: &str| got.iter().find(|w| w.key == key).unwrap();
        assert_eq!(of("invite:ev_dinner").who, "nick@example.com");
        assert_eq!(of("invite:ev_club").who, "Book club");
        assert_eq!(of("invite:ev_club").sender, "c_0a1b2c@group.calendar.google.com");
        assert_eq!(of("invite:ev_bare").who, "A shared calendar");
        assert_eq!(of("invite:ev_bare").why, "Here because this is on a shared calendar and you have not answered.");
        let mail = &got[3];
        assert_eq!(mail.who, "David Okafor");
        assert_eq!(mail.open_url.as_deref(), Some("https://mail.google.com/mail/u/0/#all/e2"));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_bring_rule_brings_mail_you_never_answered_and_replaces_its_opposite(pool: PgPool) {
        let now = at("2030-01-09T12:00:00Z");
        sqlx::query(
            "INSERT INTO data_communication_email
               (id, message_id, conversation_id, subject, from_email, from_name, direction, occurred_at,
                source_stream_id, source_table, source_provider)
             VALUES ('e1', 'e1', 't_quote', 'Your quote', 'Ana@Example.com', 'Ana Ruiz', 'received', '2030-01-08T09:00:00Z',
                     'stream_e1', 'gmail', 'google'),
                    ('e2', 'e2', 't_news', 'This week', 'news@example.com', 'The Weekly', 'received', '2030-01-08T10:00:00Z',
                     'stream_e2', 'gmail', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let keys = |got: &[Waiting]| got.iter().map(|w| w.key.clone()).collect::<Vec<_>>();
        assert!(waiting_at(&pool, now).await.unwrap().is_empty());

        let bring = |sender: &str| NewRule { kind: "email".into(), sender: Some(sender.into()), bring: true, ..Default::default() };
        let rule = add_rule(&pool, bring(" ana@example.com ")).await.unwrap();
        assert_eq!(rule.sentence, "Bring mail from ana@example.com");
        let got = waiting_at(&pool, now).await.unwrap();
        assert_eq!(keys(&got), vec!["email:t_quote:e1"]);
        assert_eq!(got[0].why, "Here because you asked your Inbox to bring mail from Ana Ruiz.");
        assert!(got[0].brought);

        // A rule for the whole kind keeps the rest of the mail out, not hers.
        add_rule(&pool, NewRule { kind: "email".into(), ..Default::default() }).await.unwrap();
        assert_eq!(keys(&waiting_at(&pool, now).await.unwrap()), vec!["email:t_quote:e1"]);

        // "Don't bring mail from Ana" replaces the bring rule, and the reverse.
        let dont = add_rule(&pool, NewRule { kind: "email".into(), sender: Some("ana@example.com".into()), ..Default::default() })
            .await
            .unwrap();
        let ids = |rules: Vec<Rule>| rules.into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert!(!ids(rules(&pool).await.unwrap()).contains(&rule.id));
        assert!(waiting_at(&pool, now).await.unwrap().is_empty());
        add_rule(&pool, bring("ana@example.com")).await.unwrap();
        assert!(!ids(rules(&pool).await.unwrap()).contains(&dont.id));

        // A person whose address is stored in another case is still found,
        // through the lower-case handle entity resolution derives from it.
        sqlx::query(
            "INSERT INTO wiki_people (id, name, emails, handles)
             VALUES ('p_ana', 'Ana Ruiz', '[\"ANA@example.com\"]', '[\"ana@example.com\"]')",
        )
            .execute(&pool)
            .await
            .unwrap();
        let got = waiting_at(&pool, now).await.unwrap();
        assert_eq!(got[0].person_id.as_deref(), Some("p_ana"));

        // A rule that keeps out one person beats a bring rule for her address.
        add_rule(&pool, NewRule { kind: "email".into(), person_id: Some("p_ana".into()), ..Default::default() }).await.unwrap();
        assert!(waiting_at(&pool, now).await.unwrap().is_empty());

        // A bring rule names one person or sender, and only mail.
        for bad in [
            NewRule { kind: "email".into(), bring: true, ..Default::default() },
            NewRule { kind: "message".into(), sender: Some("ana@example.com".into()), bring: true, ..Default::default() },
        ] {
            assert!(add_rule(&pool, bad).await.is_err());
        }
    }
}
