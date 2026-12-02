//! Titles, summaries, exchange headings and `continues` links for message
//! conversations, written by the Lite slot.
//!
//! The cut in [`super::messages`] makes every conversation, its page and its
//! search text with no model. This adds the words a person reads first: a
//! title, a summary of one to three sentences, a heading for each exchange,
//! and, when the conversation picks up where the previous one with the same
//! people left off, a `continues` link to it with the reason. See
//! `agents/plan/sessions-plan.md`, "Titles, summaries and arcs".
//!
//! **Which conversations.** A closed one with three or more turns and no
//! title. An open one can still grow, and one or two turns need no call. The
//! background pass takes the newest [`PER_PASS`] of those that ended in the
//! last [`RECENT`] days, and asks about them in the order they happened; `virtues summarize-conversations`
//! reaches further back when you ask it to.
//!
//! **Written once.** A title stays until a re-cut drops it, which happens only
//! when the conversation lost a message. A write checks that the conversation
//! still has the span and members the model read, so a re-cut during the call
//! wins and the conversation is asked again later.
//!
//! **Failure.** A call that fails (no Lite slot, a spending limit, an answer
//! that is not the JSON asked for) marks `summary_tried_at`, and the pass asks
//! again a day later. Nothing else waits on it: an untitled conversation still
//! has its page and its search text.
//!
//! **What is sent.** The turns of the conversation, with the names in it, and
//! the previous conversation's title and summary. The row in
//! `agents/build/privacy-boundary.md` says so.

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use sqlx::{PgPool, Row};
use virtues_registry::models::ModelSlot;

use super::messages::{content, load_messages, zone_at, Msg};
use super::Kind;
use crate::error::{Error, Result};

/// The spend tag on each call, for Usage.
pub const FEATURE: &str = "conversation_summary";

/// How far back the background pass looks for conversations to title.
pub const RECENT: Duration = Duration::days(14);

/// The most conversations the background pass titles at a time.
pub const PER_PASS: i64 = 25;

/// A conversation with fewer turns than this keeps its fixed label.
const MIN_TURNS: i32 = 3;

/// How long after a failed call the pass asks again.
const RETRY_AFTER: Duration = Duration::days(1);

/// The most characters of turns sent in one call.
const TEXT_BUDGET: usize = 16_000;

/// Every exchange gets at least this many characters, however many there are.
const EXCHANGE_FLOOR: usize = 600;

/// The longest title kept, in characters.
const TITLE_MAX: usize = 80;

const SYSTEM_PROMPT: &str = r#"You title one conversation from someone's record: their messages with people, an email thread, or a chat they had with an AI assistant. The person whose record this is is "you": their turns start with "You:". Other turns start with the sender's name or the assistant's.

Write:
- title: what the conversation was about, in two to six words, sentence case, with no names, dates, quotes or emoji. For example "Moving dinner to Friday".
- summary: one to three short, plain sentences, under 50 words in all, about what happened and who was there, written to "you". For example "You and David Okafor moved Thursday's dinner to Friday because David's flight was late. David offered to book the table."
- headings: one for each part marked "Exchange", in the order given, each two to six words in sentence case, naming what that exchange covered. [] when there are none.
- continues: when a previous conversation is shown and this one picks up its subject, one sentence saying how. Otherwise null.
- threads: the threads listed under "Your threads" that this conversation is clearly about, as {"thread": "T1", "exchange": 2, "reason": "one short line saying why"}. "exchange" is the number of the one exchange it is about, or null for the whole conversation. [] when none fits, which is most of the time.

Describe what was said and done. Do not judge, score, diagnose, give advice, or guess at feelings nobody wrote. Never write he, she, him, her, his or hers: use the person's name, or "they". Say when things happen by day name ("on Friday", "that evening"), never "today", "tonight" or "tomorrow", because the summary is read later. Write only from the turns shown. A long exchange may be cut short, marked […].

Answer with one JSON object and nothing else:
{"title": "...", "summary": "...", "headings": ["...", "..."], "continues": null, "threads": []}"#;

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassOutcome {
    /// Conversations the model was asked about.
    pub asked: usize,
    /// Conversations that got a title.
    pub written: usize,
    /// Conversations re-cut while the model answered, left for later.
    pub moved: usize,
    /// Calls that failed or answered badly.
    pub failed: usize,
}

/// Title the newest `limit` closed, untitled conversations of `kind` that
/// ended after `since`, oldest of them first. With `wait_after_failure`, a
/// conversation whose last call failed less than a day ago is left alone.
pub async fn run_pass(
    pool: &PgPool,
    kind: Kind,
    since: DateTime<Utc>,
    limit: i64,
    wait_after_failure: bool,
) -> Result<PassOutcome> {
    let ids = due(pool, kind, Some(since), limit, wait_after_failure, None).await?;
    ask_each(pool, kind, ids).await
}

/// Title one conversation again now, however old it is: what clearing your
/// own title asks for. One that is still open, or too short to be worth a
/// call, is left to the background pass like any other.
pub async fn title_again(pool: &PgPool, id: &str) -> Result<PassOutcome> {
    let (kind, id) = crate::api::conversations::resolve(pool, id).await?;
    let ids = due(pool, kind, None, 1, false, Some(&id)).await?;
    ask_each(pool, kind, ids).await
}

/// Ask about each conversation in turn. A failure is stamped, so the
/// background pass waits a day before asking again.
async fn ask_each(pool: &PgPool, kind: Kind, ids: Vec<String>) -> Result<PassOutcome> {
    let mut outcome = PassOutcome::default();
    for id in ids {
        outcome.asked += 1;
        match summarize(pool, kind, &id).await {
            Ok(true) => outcome.written += 1,
            Ok(false) => outcome.moved += 1,
            Err(e) => {
                outcome.failed += 1;
                tracing::debug!(session = %id, error = %e, "conversation not titled");
                stamp_failure(pool, kind, &id).await?;
            }
        }
    }
    Ok(outcome)
}

/// Note a failed call, under the re-cut's lock so a re-cut running now does
/// not write the old row back over it.
async fn stamp_failure(pool: &PgPool, kind: Kind, id: &str) -> Result<()> {
    let mut tx = pool.begin().await?;
    let conversation_id: Option<String> =
        sqlx::query_scalar(&format!("SELECT conversation_id FROM {} WHERE id = $1", kind.table()))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    // absent-ok: a re-cut removed the conversation, so there is nothing to mark.
    let Some(conversation_id) = conversation_id else { return Ok(()) };
    super::carry::lock(&mut tx, kind.ontology(), &conversation_id).await?;
    sqlx::query(&format!("UPDATE {} SET summary_tried_at = now() WHERE id = $1", kind.table()))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Which conversations of a kind are worth a call. A message conversation
/// needs two people speaking (`is_conversation`) and [`MIN_TURNS`] turns; one email, or one question and its answer,
/// already says enough. A thread only automated senders wrote gets no call.
fn worth_a_call(kind: Kind) -> &'static str {
    match kind {
        Kind::Messages => "is_conversation AND cardinality(string_to_array(content, E'\\n')) >= $2",
        Kind::Email => "member_count >= 1 AND $2 > 0 AND NOT is_automated AND content <> ''",
        Kind::AiChat => "member_count >= 2 AND $2 > 0 AND content <> ''",
    }
}

/// The conversations [`run_pass`] asks about: the newest `limit` that are
/// due, in the order they happened, so a conversation is titled before the
/// one that may continue it. A conversation already asked about and failed
/// is due again whatever its age, so a title asked for by clearing yours, or
/// by `virtues summarize-conversations`, is tried again after its day.
/// With `since` None, however long ago they ended. With `only`, just that
/// conversation, if it is due.
async fn due(
    pool: &PgPool,
    kind: Kind,
    since: Option<DateTime<Utc>>,
    limit: i64,
    wait_after_failure: bool,
    only: Option<&str>,
) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT id FROM ( \
           SELECT id, ended_at FROM {} \
           WHERE NOT is_open AND summarized_at IS NULL \
             AND ($1::timestamptz IS NULL OR ended_at >= $1 OR summary_tried_at IS NOT NULL) AND {} \
             AND (NOT $3 OR summary_tried_at IS NULL OR summary_tried_at < now() - $4::interval) \
             AND ($6::text IS NULL OR id = $6) \
           ORDER BY ended_at DESC LIMIT $5 \
         ) newest ORDER BY ended_at",
        kind.table(),
        worth_a_call(kind),
    ))
    .bind(since)
    .bind(MIN_TURNS)
    .bind(wait_after_failure)
    .bind(format!("{} seconds", RETRY_AFTER.num_seconds()))
    .bind(limit)
    .bind(only)
    .fetch_all(pool)
    .await?)
}

/// One conversation as the model is shown it.
struct Session {
    id: String,
    conversation_id: String,
    is_group: bool,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    /// When the cut last wrote the row. The write checks it, so a conversation
    /// re-cut while the model answered is left for the next pass.
    updated_at: DateTime<Utc>,
}

struct Exchange {
    id: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
}

struct Previous {
    id: String,
    started_at: DateTime<Utc>,
    title: String,
    summary: Option<String>,
}

/// What the model answers.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Answer {
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub headings: Vec<String>,
    #[serde(default)]
    pub continues: Option<String>,
    #[serde(default)]
    pub threads: Vec<ThreadMatch>,
}

/// A thread the model says a conversation is about.
#[derive(Debug, Deserialize, PartialEq)]
pub struct ThreadMatch {
    /// The handle the prompt gave it: "T1".
    pub thread: String,
    /// The exchange it is about, numbered from 1, or None for all of it.
    #[serde(default)]
    pub exchange: Option<usize>,
    pub reason: String,
}

/// An active thread as the Lite call is shown it: its name and what belongs
/// in it (`instructions`). Nothing else about the thread is sent.
#[derive(Debug, Clone)]
struct ThreadHint {
    id: String,
    name: String,
    instructions: Option<String>,
    is_automatic: bool,
}

/// The most threads one call is shown.
const THREADS_SHOWN: i64 = 30;

/// The longest reason kept, in characters.
const REASON_MAX: usize = 140;

/// Your active threads, in your order.
async fn active_threads(pool: &PgPool) -> Result<Vec<ThreadHint>> {
    let rows = sqlx::query(
        "SELECT id, name, instructions, is_adding_automatic FROM app_projects \
         WHERE state = 'active' AND deleted_at IS NULL AND archived_at IS NULL \
         ORDER BY sort_order, created_at LIMIT $1",
    )
    .bind(THREADS_SHOWN)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(ThreadHint {
            id: r.try_get("id")?,
            name: r.try_get("name")?,
            instructions: r.try_get("instructions")?,
            is_automatic: r.try_get("is_adding_automatic")?,
        });
    }
    Ok(out)
}

/// The prompt's "Your threads" part, each thread with its handle.
fn threads_block(threads: &[ThreadHint]) -> String {
    if threads.is_empty() {
        return "\nYour threads: none. Answer threads as [].\n".into();
    }
    let mut out = String::from("\nYour threads (a name, then what belongs in it):\n");
    for (n, t) in threads.iter().enumerate() {
        let about = t.instructions.as_deref().map(str::trim).filter(|s| !s.is_empty());
        out.push_str(&format!("T{}. {}{}\n", n + 1, t.name.trim(), about.map(|a| format!(": {a}")).unwrap_or_default()));
    }
    out
}

/// File the conversation where the model said it belongs: into a thread set
/// to Adding: Automatic directly, into any other as a `file` suggestion
/// through the gate. A failure is logged; the title is already written.
async fn file_into_threads(
    pool: &PgPool,
    session_id: &str,
    label: &str,
    matches: &[ThreadMatch],
    threads: &[ThreadHint],
    exchanges: &[Exchange],
) {
    use crate::api::suggestions::{propose, Evidence, Kind as SuggestionKind, NewSuggestion, Payload};
    let mut seen = std::collections::HashSet::new();
    for m in matches {
        let Some(t) = m.thread.trim().strip_prefix('T').and_then(|n| n.parse::<usize>().ok()).and_then(|n| threads.get(n.wrapping_sub(1))) else {
            continue;
        };
        if !seen.insert(t.id.clone()) {
            continue;
        }
        let url = match m.exchange.and_then(|n| exchanges.get(n.wrapping_sub(1))) {
            Some(ex) => format!("/conversation/{session_id}?exchange={}", ex.id),
            None => format!("/conversation/{session_id}"),
        };
        let result = if t.is_automatic {
            crate::api::threads::file_by_model(pool, &t.id, &url, &m.reason).await.map(|_| ())
        } else {
            propose(
                pool,
                NewSuggestion {
                    kind: SuggestionKind::File,
                    project_id: Some(t.id.clone()),
                    sentence: format!("File \u{201c}{label}\u{201d} here: {}", m.reason),
                    evidence: vec![Evidence { text: label.to_string(), route: url.clone() }],
                    payload: Payload { route: Some(url), ..Default::default() },
                    until: None,
                },
            )
            .await
            .map(|_| ())
        };
        if let Err(e) = result {
            tracing::warn!(thread = %t.id, error = %e, "a conversation was not filed");
        }
    }
}

/// What one call needs: the conversation as the write checks it, the
/// exchanges the headings go to, the previous conversation a link may point
/// at, and the user turn.
struct Brief {
    session: Session,
    exchanges: Vec<Exchange>,
    previous: Option<Previous>,
    prompt: String,
}

/// Title one conversation. Ok(false) when it was re-cut while the model
/// answered, so nothing was written.
pub async fn summarize(pool: &PgPool, kind: Kind, id: &str) -> Result<bool> {
    let brief = match kind {
        Kind::Messages => message_brief(pool, id).await?,
        Kind::Email | Kind::AiChat => thread_brief(pool, kind, id).await?,
    };
    // A re-cut between choosing it and reading it removed it.
    let Some(Brief { session, exchanges, previous, prompt }) = brief else { return Ok(false) };
    let threads = active_threads(pool).await?;
    let prompt = format!("{prompt}{}", threads_block(&threads));

    let ask = |prompt: String| async move {
        crate::virtues_api::completion::system_completion(
            pool,
            ModelSlot::Lite,
            FEATURE,
            SYSTEM_PROMPT,
            &prompt,
            crate::virtues_api::request::Thinking::Off,
            0.2,
        )
        .await
    };
    let mut answer = read_answer(&ask(prompt.clone()).await?)?;
    // The turns rarely say anyone's pronouns, so a gendered one is a guess
    // from a name. That answer is asked for once more, told the rule; a Lite
    // call costs a fraction of a cent.
    if guesses_pronouns(&answer) {
        let again = format!(
            "{prompt}\nYour last answer used he, she, him, her, his or hers. Write it again \
             with each person's name, or \"they\"."
        );
        answer = read_answer(&ask(again).await?)?;
    }
    let model = crate::virtues_api::completion::background_model_for_slot(pool, ModelSlot::Lite).await?;

    let mut tx = pool.begin().await?;
    // Under the re-cut's lock, a re-cut cannot read the row before this write
    // and write the old row back after it.
    super::carry::lock(&mut tx, kind.ontology(), &session.conversation_id).await?;
    // `updated_at` is left alone: it is when the cut last wrote the row, and
    // the pass resumes from it. `summarized_at` says when this was written.
    // A re-cut since the brief was read changed `updated_at`, and the model
    // may have read words that are gone, so nothing is written.
    let written = sqlx::query(&format!(
        "UPDATE {} \
         SET title = CASE WHEN is_title_yours THEN title ELSE $2 END, summary = $3, summary_model = $4, summarized_at = now(), summary_tried_at = NULL \
         WHERE id = $1 AND summarized_at IS NULL AND NOT is_open AND updated_at = $5",
        kind.table()
    ))
    .bind(&session.id)
    .bind(&answer.title)
    .bind(&answer.summary)
    .bind(&model)
    .bind(session.updated_at)
    .execute(&mut *tx)
    .await?;
    if written.rows_affected() == 0 {
        return Ok(false);
    }

    for (exchange, heading) in exchanges.iter().zip(&answer.headings) {
        if heading.is_empty() {
            continue;
        }
        sqlx::query(
            "UPDATE data_session_exchange SET heading = $3 \
             WHERE id = $1 AND session_ontology = $2 AND session_id = $4 AND heading IS NULL",
        )
        .bind(&exchange.id)
        .bind(kind.ontology())
        .bind(heading)
        .bind(&session.id)
        .execute(&mut *tx)
        .await?;
    }

    // The model's link from this conversation is the one it gives now. An
    // older one it made (from before a re-cut) goes; yours and the rules' stay.
    let to = previous.as_ref().filter(|_| answer.continues.is_some()).map(|p| p.id.as_str());
    sqlx::query(
        "DELETE FROM wiki_session_links \
         WHERE from_ontology = $1 AND from_id = $2 AND kind = 'continues' AND made_by = 'model' \
           AND ($3::text IS NULL OR to_id <> $3)",
    )
    .bind(kind.ontology())
    .bind(&session.id)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    if let (Some(to), Some(reason)) = (to, answer.continues.as_deref()) {
        sqlx::query(
            "INSERT INTO wiki_session_links \
               (id, from_ontology, from_id, to_ontology, to_id, kind, reason, made_by) \
             VALUES ($1, $2, $3, $2, $4, 'continues', $5, 'model') \
             ON CONFLICT (from_ontology, from_id, to_ontology, to_id, kind) DO UPDATE \
               SET reason = EXCLUDED.reason, updated_at = now() \
               WHERE wiki_session_links.made_by = 'model' OR wiki_session_links.reason IS NULL",
        )
        .bind(crate::ids::generate_id("slink", &[&session.id, to]))
        .bind(kind.ontology())
        .bind(&session.id)
        .bind(to)
        .bind(reason)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    file_into_threads(pool, &session.id, &answer.title, &answer.threads, &threads, &exchanges).await;
    Ok(true)
}

/// The exchanges of a session, in order.
async fn load_exchanges(pool: &PgPool, kind: Kind, session_id: &str) -> Result<Vec<Exchange>> {
    let mut out = Vec::new();
    for r in sqlx::query(
        "SELECT id, started_at, ended_at FROM data_session_exchange \
         WHERE session_ontology = $1 AND session_id = $2 ORDER BY ordinal",
    )
    .bind(kind.ontology())
    .bind(session_id)
    .fetch_all(pool)
    .await?
    {
        out.push(Exchange { id: r.try_get("id")?, started_at: r.try_get("started_at")?, ended_at: r.try_get("ended_at")? });
    }
    Ok(out)
}

/// A message conversation's brief: its exchanges, the previous titled
/// conversation in the same chat, and the turns.
async fn message_brief(pool: &PgPool, id: &str) -> Result<Option<Brief>> {
    let row = sqlx::query(
        "SELECT id, conversation_id, is_group_message, started_at, ended_at, updated_at \
         FROM data_message_session WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let session = Session {
        id: row.try_get("id")?,
        conversation_id: row.try_get("conversation_id")?,
        is_group: row.try_get("is_group_message")?,
        started_at: row.try_get("started_at")?,
        ended_at: row.try_get("ended_at")?,
        updated_at: row.try_get("updated_at")?,
    };
    let exchanges = load_exchanges(pool, Kind::Messages, &session.id).await?;

    let previous = sqlx::query(
        "SELECT id, started_at, title, summary FROM data_message_session \
         WHERE conversation_id = $1 AND ended_at < $2 AND title IS NOT NULL \
         ORDER BY ended_at DESC LIMIT 1",
    )
    .bind(&session.conversation_id)
    .bind(session.started_at)
    .fetch_optional(pool)
    .await?
    .map(|r| -> Result<Previous> {
        Ok(Previous {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            title: r.try_get("title")?,
            summary: r.try_get("summary")?,
        })
    })
    .transpose()?;

    let mut msgs =
        load_messages(pool, &session.conversation_id, Some(session.started_at), Some(session.ended_at)).await?;
    // A sender with no contact name is a phone number or an address, which is
    // not sent: their turns read "Them".
    for m in &mut msgs {
        m.from_name = m.from_name.as_deref().and_then(crate::api::day_article::name_to_send);
    }
    let tz = zone_at(pool, session.started_at).await?;
    let prompt = user_prompt(&session, &exchanges, &msgs, previous.as_ref(), tz);
    Ok(Some(Brief { session, exchanges, previous, prompt }))
}

/// An email thread's or an AI chat's brief. An email thread is shown email
/// by email and has no exchanges to head; an AI chat is shown exchange by
/// exchange. Neither has a previous conversation to continue.
async fn thread_brief(pool: &PgPool, kind: Kind, id: &str) -> Result<Option<Brief>> {
    let subject = if kind == Kind::Email { ", subject" } else { ", NULL::text AS subject" };
    let row = sqlx::query(&format!(
        "SELECT id, conversation_id, started_at, ended_at, updated_at{subject} FROM {} WHERE id = $1",
        kind.table()
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let session = Session {
        id: row.try_get("id")?,
        conversation_id: row.try_get("conversation_id")?,
        is_group: false,
        started_at: row.try_get("started_at")?,
        ended_at: row.try_get("ended_at")?,
        updated_at: row.try_get("updated_at")?,
    };
    let subject: Option<String> = row.try_get("subject")?;
    let mut members = super::threads::load_members(pool, kind, &session.conversation_id).await?;
    // An address in place of a name is not sent.
    for m in &mut members {
        if !m.from_me {
            m.who = crate::api::day_article::name_to_send(&m.who).unwrap_or_else(|| "Someone".into());
        }
    }
    let exchanges = if kind == Kind::AiChat { load_exchanges(pool, kind, &session.id).await? } else { Vec::new() };
    let tz = zone_at(pool, session.started_at).await?;
    let prompt = thread_prompt(kind, subject.as_deref(), &members, &exchanges, tz);
    Ok(Some(Brief { session, exchanges, previous: None, prompt }))
}

/// The user turn for an email thread or an AI chat.
fn thread_prompt(
    kind: Kind,
    subject: Option<&str>,
    members: &[super::threads::Member],
    exchanges: &[Exchange],
    tz: chrono_tz::Tz,
) -> String {
    let day = |t: DateTime<Utc>| t.with_timezone(&tz).format("%A, %B %-d, %Y").to_string();
    let (Some(first), Some(last)) = (members.first(), members.last()) else { return String::new() };
    let mut out = match kind {
        Kind::Email => {
            let mut names: Vec<&str> = members.iter().filter(|m| !m.from_me).map(|m| m.who.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            let with = if names.is_empty() { "nobody else".to_string() } else { names.join(", ") };
            let about = subject.map(|s| format!(" about \"{s}\"")).unwrap_or_default();
            format!("An email thread{about} with {with}, from {} to {}. It has no exchanges: answer headings as [].\n", day(first.at), day(last.at))
        }
        _ => {
            let assistant = members.iter().find(|m| !m.from_me).map_or("an assistant", |m| m.who.as_str());
            format!("A chat between you and {assistant}, on {}.\n", day(first.at))
        }
    };
    out.push_str("\nThere is no previous conversation to continue.\n");
    match kind {
        Kind::Email => {
            let share = (TEXT_BUDGET / members.len().max(1)).max(EXCHANGE_FLOOR);
            for (n, m) in members.iter().enumerate() {
                out.push_str(&format!(
                    "\nEmail {}, from {}, {}:\n{}\n",
                    n + 1,
                    m.who,
                    m.at.with_timezone(&tz).format("%B %-d, %-I:%M %P"),
                    clip(&m.text, share)
                ));
            }
        }
        _ => {
            let share = (TEXT_BUDGET / exchanges.len().max(1)).max(EXCHANGE_FLOOR);
            for (n, ex) in exchanges.iter().enumerate() {
                let turns: Vec<super::threads::Member> =
                    members.iter().filter(|m| m.at >= ex.started_at && m.at <= ex.ended_at).cloned().collect();
                out.push_str(&format!(
                    "\nExchange {}, {}:\n{}\n",
                    n + 1,
                    ex.started_at.with_timezone(&tz).format("%-I:%M %P"),
                    clip(&super::threads::content(&turns), share)
                ));
            }
        }
    }
    out
}

/// The user turn: who, when, the previous conversation, then each exchange's
/// turns, each held to its share of [`TEXT_BUDGET`].
fn user_prompt(
    session: &Session,
    exchanges: &[Exchange],
    msgs: &[Msg],
    previous: Option<&Previous>,
    tz: chrono_tz::Tz,
) -> String {
    let mut names: Vec<&str> =
        msgs.iter().filter(|m| !m.from_me && !m.is_reaction).filter_map(|m| m.from_name.as_deref()).collect();
    names.sort_unstable();
    names.dedup();
    let with = match names.split_last() {
        None => "someone".to_string(),
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    };
    let kind = if session.is_group { "A group conversation" } else { "A conversation" };

    let start = session.started_at.with_timezone(&tz);
    let end = session.ended_at.with_timezone(&tz);
    let mut out = format!(
        "{kind} with {with}, {}, from {} to {}.\n",
        start.format("%A, %B %-d, %Y"),
        start.format("%-I:%M %P"),
        end.format("%-I:%M %P"),
    );
    match previous {
        Some(p) => {
            out.push_str(&format!(
                "\nThe previous conversation with them, {}: \"{}\".",
                p.started_at.with_timezone(&tz).format("%A, %B %-d, %Y"),
                p.title
            ));
            if let Some(s) = &p.summary {
                out.push_str(&format!(" {s}"));
            }
            out.push('\n');
        }
        None => out.push_str("\nThere is no previous conversation to continue.\n"),
    }

    let share = (TEXT_BUDGET / exchanges.len().max(1)).max(EXCHANGE_FLOOR);
    for (n, ex) in exchanges.iter().enumerate() {
        let members: Vec<Msg> =
            msgs.iter().filter(|m| m.at >= ex.started_at && m.at <= ex.ended_at).cloned().collect();
        out.push_str(&format!(
            "\nExchange {}, {}:\n{}\n",
            n + 1,
            ex.started_at.with_timezone(&tz).format("%-I:%M %P"),
            clip(&content(&members), share)
        ));
    }
    out
}

/// `text` held to `max` characters, cut at a line or a space and marked.
fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let at = cut.rfind('\n').or_else(|| cut.rfind(' ')).unwrap_or(cut.len());
    format!("{} […]", cut[..at].trim_end())
}

/// Whether the summary or the link's reason uses a gendered pronoun.
fn guesses_pronouns(a: &Answer) -> bool {
    const GENDERED: &[&str] = &["he", "she", "him", "her", "his", "hers", "himself", "herself"];
    std::iter::once(a.summary.as_str()).chain(a.continues.as_deref()).chain(a.threads.iter().map(|t| t.reason.as_str())).any(|text| {
        text.split(|c: char| !c.is_alphabetic()).any(|w| GENDERED.contains(&w.to_lowercase().as_str()))
    })
}

/// The model's answer, cleaned: the first JSON object in the reply, with a
/// title and a summary, a title of at most [`TITLE_MAX`] characters without
/// quotes or a closing period, and empty strings read as nothing.
pub fn read_answer(reply: &str) -> Result<Answer> {
    let bad = |why: &str| Error::Other(format!("the conversation title answer {why}"));
    let start = reply.find('{').ok_or_else(|| bad("has no JSON object"))?;
    let end = reply.rfind('}').ok_or_else(|| bad("has no JSON object"))?;
    if end < start {
        return Err(bad("has no JSON object"));
    }
    let mut a: Answer =
        serde_json::from_str(&reply[start..=end]).map_err(|e| bad(&format!("is not the JSON asked for: {e}")))?;
    a.title = a.title.trim().trim_matches(|c| c == '"' || c == '\'' || c == '“' || c == '”').trim().to_string();
    if let Some(t) = a.title.strip_suffix('.') {
        a.title = t.to_string();
    }
    a.summary = a.summary.trim().to_string();
    if a.title.is_empty() || a.summary.is_empty() {
        return Err(bad("has no title or no summary"));
    }
    if a.title.chars().count() > TITLE_MAX {
        return Err(bad("has a title that is too long"));
    }
    for h in &mut a.headings {
        *h = h.trim().trim_end_matches('.').to_string();
    }
    a.continues = a.continues.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
    a.threads.retain_mut(|t| {
        t.reason = t.reason.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string();
        !t.reason.is_empty() && t.reason.chars().count() <= REASON_MAX
    });
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_in_a_fence_is_read_and_cleaned() {
        let reply = "```json\n{\"title\": \"\\\"Moving dinner to Friday.\\\"\", \"summary\": \" You and David Okafor moved dinner. \", \
                     \"headings\": [\"The late flight.\", \"\"], \"continues\": \"\"}\n```";
        let a = read_answer(reply).unwrap();
        assert_eq!(a.title, "Moving dinner to Friday");
        assert_eq!(a.summary, "You and David Okafor moved dinner.");
        assert_eq!(a.headings, vec!["The late flight".to_string(), String::new()]);
        assert_eq!(a.continues, None);
    }

    #[test]
    fn an_answer_without_a_title_or_json_is_refused() {
        assert!(read_answer("I could not tell.").is_err());
        assert!(read_answer("{\"title\": \"\", \"summary\": \"You talked.\"}").is_err());
        assert!(read_answer(&format!("{{\"title\": \"{}\", \"summary\": \"x\"}}", "word ".repeat(30))).is_err());
    }

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn turn(id: &str, at: &str, from_me: bool, name: Option<&str>, body: &str) -> Msg {
        Msg {
            id: id.into(),
            at: t(at),
            is_reaction: false,
            is_group: false,
            from_me,
            from_name: name.map(Into::into),
            from_handle: None,
            body: Some(body.into()),
            provider: "test".into(),
        }
    }

    #[test]
    fn the_prompt_names_who_when_and_each_exchange() {
        let session = Session {
            id: "s".into(),
            conversation_id: "c".into(),
            is_group: false,
            started_at: t("2026-03-03T19:00:00Z"),
            ended_at: t("2026-03-03T22:00:00Z"),
            updated_at: t("2026-03-04T05:00:00Z"),
        };
        let exchanges = [
            Exchange { id: "e1".into(), started_at: t("2026-03-03T19:00:00Z"), ended_at: t("2026-03-03T19:05:00Z") },
            Exchange { id: "e2".into(), started_at: t("2026-03-03T22:00:00Z"), ended_at: t("2026-03-03T22:00:00Z") },
        ];
        let msgs = [
            turn("a", "2026-03-03T19:00:00Z", true, None, "Dinner Thursday?"),
            turn("b", "2026-03-03T19:05:00Z", false, Some("David Okafor"), "Yes"),
            turn("c", "2026-03-03T22:00:00Z", false, Some("David Okafor"), "Booked"),
        ];
        let p = user_prompt(&session, &exchanges, &msgs, None, chrono_tz::UTC);
        assert!(p.starts_with("A conversation with David Okafor, Tuesday, March 3, 2026, from 7:00 pm to 10:00 pm."), "{p}");
        assert!(p.contains("There is no previous conversation"));
        assert!(p.contains("Exchange 1, 7:00 pm:\nYou: Dinner Thursday?\nDavid Okafor: Yes\n"), "{p}");
        assert!(p.contains("Exchange 2, 10:00 pm:\nDavid Okafor: Booked"), "{p}");
    }

    fn member(id: &str, at: &str, from_me: bool, who: &str, text: &str) -> super::super::threads::Member {
        super::super::threads::Member {
            id: id.into(),
            at: t(at),
            from_me,
            who: who.into(),
            address: None,
            subject: None,
            text: text.into(),
            quoted: None,
            provider: "test".into(),
        }
    }

    #[test]
    fn an_email_thread_is_shown_email_by_email_with_no_exchanges() {
        let ms = [
            member("e1", "2026-03-03T09:00:00Z", false, "David Okafor", "Can you read clause 9?"),
            member("e2", "2026-03-05T10:00:00Z", true, "You", "Yes."),
        ];
        let p = thread_prompt(Kind::Email, Some("The lease"), &ms, &[], chrono_tz::UTC);
        assert!(p.starts_with("An email thread about \"The lease\" with David Okafor, from Tuesday, March 3, 2026 to Thursday, March 5, 2026. It has no exchanges"), "{p}");
        assert!(p.contains("Email 2, from You, March 5, 10:00 am:\nYes."), "{p}");
    }

    #[test]
    fn an_ai_chat_is_shown_exchange_by_exchange() {
        let ms = [
            member("c1", "2026-03-03T09:00:00Z", true, "You", "Which tomatoes grow in shade?"),
            member("c2", "2026-03-03T09:01:00Z", false, "Claude", "Cherry tomatoes cope best."),
        ];
        let ex = [Exchange { id: "x1".into(), started_at: t("2026-03-03T09:00:00Z"), ended_at: t("2026-03-03T09:01:00Z") }];
        let p = thread_prompt(Kind::AiChat, None, &ms, &ex, chrono_tz::UTC);
        assert!(p.starts_with("A chat between you and Claude, on Tuesday, March 3, 2026."), "{p}");
        assert!(p.contains("Exchange 1, 9:00 am:\nYou: Which tomatoes grow in shade?\n\nClaude: Cherry tomatoes cope best."), "{p}");
    }

    #[test]
    fn a_number_or_address_is_not_a_name_to_send() {
        use crate::api::day_article::name_to_send;
        assert_eq!(name_to_send("+15125550100"), None);
        assert_eq!(name_to_send("nick@example.com"), None);
        assert_eq!(name_to_send("David Okafor 🌷").as_deref(), Some("David Okafor"));
    }

    #[test]
    fn a_gendered_pronoun_is_found_in_the_summary_or_the_reason() {
        let answer = |summary: &str, continues: Option<&str>| Answer {
            title: "Planning a hike".into(),
            summary: summary.into(),
            headings: vec![],
            continues: continues.map(Into::into),
            threads: vec![],
        };
        assert!(guesses_pronouns(&answer("David Okafor said he could go.", None)));
        assert!(guesses_pronouns(&answer("Nick drove.", Some("It picks up Priya Nair's plan, and her poles."))));
        assert!(!guesses_pronouns(&answer("Nick and they planned the hike. The shelter was there.", None)));
    }

    #[test]
    fn threads_come_with_handles_and_reasons_are_cleaned() {
        let hints = vec![
            ThreadHint { id: "t_a".into(), name: "The lease".into(), instructions: Some("Renting the Elm flat".into()), is_automatic: true },
            ThreadHint { id: "t_b".into(), name: "Hiking".into(), instructions: None, is_automatic: false },
        ];
        let block = threads_block(&hints);
        assert!(block.contains("T1. The lease: Renting the Elm flat\nT2. Hiking\n"), "{block}");
        assert!(threads_block(&[]).contains("none"));

        let reply = r#"{"title": "Lease", "summary": "You talked.", "threads": [
            {"thread": "T1", "exchange": 2, "reason": "  about   the deposit. "},
            {"thread": "T2", "exchange": null, "reason": ""}]}"#;
        let a = read_answer(reply).unwrap();
        assert_eq!(a.threads, vec![ThreadMatch { thread: "T1".into(), exchange: Some(2), reason: "about the deposit".into() }]);
    }

    #[test]
    fn clip_cuts_at_a_line_and_marks_it() {
        assert_eq!(clip("You: hi\nNick: hello", 100), "You: hi\nNick: hello");
        assert_eq!(clip("You: hi\nNick: hello there", 12), "You: hi […]");
    }
}

#[cfg(test)]
mod db_tests {
    use super::*;

    async fn message(pool: &PgPool, id: &str, conv: &str, at: &str, from_me: bool, body: &str) {
        sqlx::query(
            "INSERT INTO data_communication_message \
               (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, metadata, \
                source_stream_id, source_table, source_provider) \
             VALUES ($1, $1, $2, 'imessage', $3, '+15125550100', $4, $5::timestamptz, $6, \
                     'test:' || $1, 'test', 'test')",
        )
        .bind(id)
        .bind(conv)
        .bind(body)
        .bind(if from_me { None } else { Some("David Okafor") })
        .bind(at)
        .bind(serde_json::json!({ "is_from_me": from_me }))
        .execute(pool)
        .await
        .unwrap();
    }

    /// Two invented evenings, each closed, the second picking up the first.
    async fn two_evenings(pool: &PgPool) -> (String, String) {
        message(pool, "m1", "c1", "2026-03-03T19:00:00Z", true, "Dinner Thursday?").await;
        message(pool, "m2", "c1", "2026-03-03T19:05:00Z", false, "Yes, the usual place").await;
        message(pool, "m3", "c1", "2026-03-03T19:06:00Z", true, "Booked for 7").await;
        message(pool, "m4", "c1", "2026-03-04T19:00:00Z", false, "My flight is late, can we do Friday?").await;
        message(pool, "m5", "c1", "2026-03-04T19:02:00Z", true, "Sure, I'll move it").await;
        message(pool, "m6", "c1", "2026-03-04T21:30:00Z", true, "Moved to Friday at 7").await;
        // A later message from the same source, so both evenings close.
        message(pool, "m7", "c2", "2026-03-06T12:00:00Z", false, "Unrelated").await;
        crate::sessionize::messages::run_pass(pool, crate::sessionize::messages::Scope::Everything, Vec::new()).await.unwrap();
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM data_message_session WHERE conversation_id = 'c1' ORDER BY started_at")
                .fetch_all(pool)
                .await
                .unwrap();
        (ids[0].clone(), ids[1].clone())
    }

    async fn write(pool: &PgPool, id: &str, title: &str, link_to: Option<&str>) {
        sqlx::query("UPDATE data_message_session SET title = $2, summary = 'Invented.', summarized_at = now() WHERE id = $1")
            .bind(id)
            .bind(title)
            .execute(pool)
            .await
            .unwrap();
        if let Some(to) = link_to {
            sqlx::query(
                "INSERT INTO wiki_session_links (id, from_ontology, from_id, to_ontology, to_id, kind, reason, made_by) \
                 VALUES ('l1', 'message_session', $1, 'message_session', $2, 'continues', 'Invented reason.', 'model')",
            )
            .bind(id)
            .bind(to)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    #[sqlx::test]
    async fn closed_conversations_with_three_turns_are_due_and_a_failure_waits(pool: PgPool) {
        let (first, second) = two_evenings(&pool).await;
        let all = at("2026-01-01T00:00:00Z");
        assert_eq!(
            due(&pool, Kind::Messages, Some(all), 10, true, None).await.unwrap(),
            vec![first.clone(), second.clone()],
            "in the order they happened, and the one-message conversation is not due"
        );
        assert_eq!(due(&pool, Kind::Messages, Some(at("2026-03-04T00:00:00Z")), 10, true, None).await.unwrap(), vec![second.clone()]);
        assert_eq!(due(&pool, Kind::Messages, Some(all), 1, true, None).await.unwrap(), vec![second.clone()], "the newest when there are more");

        sqlx::query("UPDATE data_message_session SET summary_tried_at = now() WHERE id = $1")
            .bind(&second)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(due(&pool, Kind::Messages, Some(all), 10, true, None).await.unwrap(), vec![first.clone()], "a failed call waits a day");
        assert_eq!(due(&pool, Kind::Messages, Some(all), 10, false, None).await.unwrap().len(), 2, "the command asks again at once");
        assert_eq!(
            due(&pool, Kind::Messages, Some(at("2030-01-01T00:00:00Z")), 10, false, None).await.unwrap(),
            vec![second.clone()],
            "a conversation asked about and failed is due again whatever its age"
        );
        assert_eq!(
            due(&pool, Kind::Messages, Some(at("2030-01-01T00:00:00Z")), 1, false, Some(&first)).await.unwrap(),
            Vec::<String>::new(),
            "one conversation still has to be in the window it is asked about in"
        );
        assert_eq!(
            due(&pool, Kind::Messages, None, 1, false, Some(&first)).await.unwrap(),
            vec![first.clone()],
            "title_again asks about one conversation, however old"
        );

        write(&pool, &first, "Planning dinner", None).await;
        assert_eq!(due(&pool, Kind::Messages, Some(all), 10, false, None).await.unwrap(), vec![second], "a titled conversation is done");
    }

    #[sqlx::test]
    async fn one_voice_is_not_a_conversation_and_gets_no_title(pool: PgPool) {
        // Three texts nobody answered that day, and a later one so the day closes.
        for (id, at) in [("a1", "2026-03-03T19:00:00Z"), ("a2", "2026-03-03T19:05:00Z"), ("a3", "2026-03-03T19:06:00Z")] {
            message(&pool, id, "alerts", at, false, "Your invented code is ready").await;
        }
        message(&pool, "a4", "alerts", "2026-03-06T12:00:00Z", false, "Another invented notice").await;
        let (first, _) = two_evenings(&pool).await;
        sqlx::query("UPDATE data_message_session SET participant_ids = '{person_1}'").execute(&pool).await.unwrap();

        let kinds: Vec<(String, bool)> = sqlx::query_as(
            "SELECT conversation_id, bool_or(is_conversation) FROM data_message_session GROUP BY 1 ORDER BY 1",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(kinds, vec![("alerts".into(), false), ("c1".into(), true), ("c2".into(), false)]);

        let due = due(&pool, Kind::Messages, Some(at("2026-01-01T00:00:00Z")), 10, true, None).await.unwrap();
        assert!(due.contains(&first) && due.len() == 2, "only the two evenings where both of you spoke are due");
        let listed = crate::api::conversations::for_person(&pool, "person_1", None, 50).await.unwrap();
        assert_eq!(listed.len(), 2, "a person's page lists conversations, not one-sided texts");
    }

    #[sqlx::test]
    async fn a_match_files_into_an_automatic_thread_and_suggests_into_another(pool: PgPool) {
        for sql in [
            "INSERT INTO app_projects (id, name, is_adding_automatic) VALUES ('t_auto', 'The lease', true), ('t_ask', 'Dinners', false)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        let threads = active_threads(&pool).await.unwrap();
        assert_eq!(threads.len(), 2);
        let auto = threads.iter().position(|t| t.id == "t_auto").unwrap() + 1;
        let ask = threads.iter().position(|t| t.id == "t_ask").unwrap() + 1;
        let exchanges = vec![Exchange { id: "exch_1".into(), started_at: at("2026-03-03T19:00:00Z"), ended_at: at("2026-03-03T19:05:00Z") }];
        let matches = vec![
            ThreadMatch { thread: format!("T{auto}"), exchange: Some(1), reason: "about the deposit".into() },
            ThreadMatch { thread: format!("T{ask}"), exchange: None, reason: "a dinner plan".into() },
            ThreadMatch { thread: "T99".into(), exchange: None, reason: "a thread that does not exist".into() },
        ];
        file_into_threads(&pool, "msess_1", "Planning dinner", &matches, &threads, &exchanges).await;

        let filed: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT url, added_by, reason FROM app_project_items WHERE project_id = 't_auto'").fetch_all(&pool).await.unwrap();
        assert_eq!(filed, vec![("/conversation/msess_1?exchange=exch_1".into(), "model".into(), Some("about the deposit".into()))]);
        let suggested: Vec<(String, String)> =
            sqlx::query_as("SELECT kind, project_id FROM app_suggestions").fetch_all(&pool).await.unwrap();
        assert_eq!(suggested, vec![("file".into(), "t_ask".into())]);
        let none: i64 = sqlx::query_scalar("SELECT count(*) FROM app_project_items WHERE project_id = 't_ask'").fetch_one(&pool).await.unwrap();
        assert_eq!(none, 0, "a thread not set to Automatic only gets a suggestion");

        // You take the filing out. A later title call that matches the same
        // thread does not put it back, and the set-aside filing does not use
        // up the thread's suggestion for the day.
        crate::api::threads::remove_thread_item(&pool, "t_auto", "/conversation/msess_1?exchange=exch_1").await.unwrap();
        file_into_threads(&pool, "msess_1", "Planning dinner", &matches, &threads, &exchanges).await;
        // The next title call matches the whole conversation this time.
        let whole = vec![ThreadMatch { thread: format!("T{auto}"), exchange: None, reason: "about the lease".into() }];
        file_into_threads(&pool, "msess_1", "Planning dinner", &whole, &threads, &exchanges).await;
        let back: i64 = sqlx::query_scalar("SELECT count(*) FROM app_project_items WHERE project_id = 't_auto'").fetch_one(&pool).await.unwrap();
        assert_eq!(back, 0, "a filing you took out stays out, for any part of the conversation");
    }

    #[sqlx::test]
    async fn an_automated_thread_is_never_due(pool: PgPool) {
        for (id, from) in [("e1", "noreply@shop.example.com"), ("e2", "david@example.com")] {
            sqlx::query(
                "INSERT INTO data_communication_email \
                   (id, message_id, conversation_id, subject, body, from_email, direction, occurred_at, \
                    source_stream_id, source_table, source_provider) \
                 VALUES ($1, $1, 'thread-' || $1, 'Invented', 'Invented words.', $2, 'received', \
                         '2026-03-03T09:00:00Z', 'test:' || $1, 'test', 'gmail')",
            )
            .bind(id)
            .bind(from)
            .execute(&pool)
            .await
            .unwrap();
            super::super::threads::resessionize(&pool, Kind::Email, &format!("thread-{id}")).await.unwrap();
        }
        let due = due(&pool, Kind::Email, Some(at("2026-01-01T00:00:00Z")), 10, true, None).await.unwrap();
        let person: String = sqlx::query_scalar("SELECT id FROM data_email_session WHERE conversation_id = 'thread-e2'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(due, vec![person], "the receipt gets no call");
    }

    #[sqlx::test]
    async fn a_lost_message_clears_the_reason_and_a_gone_session_its_link(pool: PgPool) {
        let (first, second) = two_evenings(&pool).await;
        write(&pool, &first, "Planning dinner", None).await;
        write(&pool, &second, "Moving dinner to Friday", Some(&first)).await;

        // Deleting one of the second evening's messages drops its words and
        // the reason on its link, which was written from them.
        sqlx::query("DELETE FROM data_communication_message WHERE id = 'm6'").execute(&pool).await.unwrap();
        crate::sessionize::messages::rebuild_span(&pool, at("2026-03-04T00:00:00Z"), at("2026-03-05T00:00:00Z"))
            .await
            .unwrap();
        let link: (String, Option<String>) = sqlx::query_as("SELECT to_id, reason FROM wiki_session_links")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(link, (first.clone(), None));

        // Deleting every message of the first evening removes it and the link.
        sqlx::query("DELETE FROM data_communication_message WHERE id IN ('m1', 'm2', 'm3')")
            .execute(&pool)
            .await
            .unwrap();
        crate::sessionize::messages::rebuild_span(&pool, at("2026-03-03T00:00:00Z"), at("2026-03-04T00:00:00Z"))
            .await
            .unwrap();
        let links: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_session_links").fetch_one(&pool).await.unwrap();
        assert_eq!(links, 0);
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }
}
