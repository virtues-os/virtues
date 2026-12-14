//! One read of a message conversation, an email thread or an AI chat by the
//! Lite slot: its title, summary, exchange headings and `continues` link, the
//! projects it belongs in, and the tasks it holds.
//!
//! The cut in [`super::messages`] makes every conversation, its page and its
//! search text with no model. This adds the words a person reads first: a
//! title, a summary of one to three sentences, a heading for each exchange,
//! and, when the conversation picks up where the previous one with the same
//! people left off, a `continues` link to it with the reason. See
//! `agents/plan/sessions-plan.md`, "Titles, summaries and links". The
//! `semantic-resolution` skill runs the background pass every 15 minutes
//! (`skills/semantic-resolution/SKILL.md`), and its prompt is in that folder.
//!
//! **Which conversations.** One with three or more turns that has been quiet
//! for [`QUIET`] and has not been read since its last turn. It is read again
//! each time it grows, at most once every [`READ_AGAIN_AFTER`]. One or two
//! turns need no call. The background pass takes the newest [`PER_PASS`] of
//! those that ended in the last [`RECENT`] days, and asks about them in the
//! order they happened; `virtues summarize-conversations` reaches further
//! back when you ask it to. The skill's gate states the same rule in SQL, and
//! a test holds the two together.
//!
//! **Read again as it grows.** Each read writes the title again, unless it is
//! yours, and adds headings to exchanges that have none. A re-cut that drops
//! a message drops the title too. A write checks that the conversation still
//! has the span and members the model read, so a re-cut during the call wins
//! and the conversation is asked again later.
//!
//! **What it is about.** Code finds the people, places, organizations and
//! objects the conversation may be about, and the read links it to the ones
//! it plainly is about, each with a reason (`super::about`).
//!
//! **Tasks.** What a conversation you take part in leaves for you to do is
//! offered in the Inbox and never added (`tools::heard::offer_task`). Other
//! people wrote much of it, so nothing in it is an instruction. Mail you never
//! wrote in, a recording and a chat with an AI assistant offer none: a
//! recording cannot say which voice is yours, and a request you make out loud
//! reaches the `spoken-requests` skill instead.
//!
//! **Failure.** A call that fails (no Lite slot, a spending limit, an answer
//! that is not the JSON asked for) marks `summary_tried_at`, and the pass asks
//! again a day later. Nothing else waits on it: an untitled conversation still
//! has its page and its search text.
//!
//! **What is sent.** The turns of the conversation, with the names in it, the
//! previous conversation's title and summary, the name of each of your
//! projects that is not archived with the note of what belongs in it, and the
//! names of the subjects it may be about. The row in
//! `agents/build/privacy-boundary.md` says so.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Deserialize;
use sqlx::{PgPool, Row};
use virtues_registry::models::ModelSlot;

use super::messages::{content, load_messages, zone_at, Msg};
use super::Kind;
use crate::error::{Error, Result};

/// The spend tag on each call, for Usage.
pub const FEATURE: &str = "conversation_summary";

/// How far back the background pass looks for conversations to read.
pub const RECENT: Duration = Duration::days(14);

/// The most conversations of a kind the background pass reads at a time.
pub const PER_PASS: i64 = 25;

/// How long a conversation is quiet before it is read.
pub const QUIET: Duration = Duration::hours(1);

/// A conversation that grew after it was read is read again after this
/// long at the soonest, so a chat that runs all day is read a few times and
/// not after every lull.
pub const READ_AGAIN_AFTER: Duration = Duration::hours(3);

/// The most tasks one read offers.
const TASKS_MAX: usize = 3;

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

/// The system prompt, kept with the skill that runs the background pass.
const SYSTEM_PROMPT: &str = include_str!("../../../skills/semantic-resolution/references/conversation.md");

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassOutcome {
    /// Conversations the model was asked about.
    pub asked: usize,
    /// Conversations that got a title.
    pub written: usize,
    /// Tasks offered in the Inbox.
    pub tasks_offered: usize,
    /// Links to what the conversations are about.
    pub linked: usize,
    /// Questions asked in the Inbox about who a name means.
    pub questions: usize,
    /// Conversations re-cut while the model answered, left for later.
    pub moved: usize,
    /// Calls that failed or answered badly.
    pub failed: usize,
}

/// Read the newest `limit` conversations of `kind` that are due and ended
/// after `since`, oldest of them first. With `wait_after_failure`, a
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

/// One background pass over `kind`: the conversations due now, from the last
/// [`RECENT`] days, at most [`PER_PASS`], a failed one waiting its day. What
/// the `semantic-resolution` skill runs for each kind.
pub async fn run_background_pass(pool: &PgPool, kind: Kind) -> Result<PassOutcome> {
    ask_each(pool, kind, due_now(pool, kind).await?).await
}

/// The conversations of `kind` a background pass would read now. The
/// skill's gate is this rule written in SQL, and a test in `skill_runner`
/// holds the two together.
pub(crate) async fn due_now(pool: &PgPool, kind: Kind) -> Result<Vec<String>> {
    due(pool, kind, Some(Utc::now() - RECENT), PER_PASS, true, None).await
}

/// Title one conversation again now, however old it is: what clearing your
/// own title asks for. One that went quiet less than [`QUIET`] ago, or is too
/// short to be worth a call, is left to the background pass like any other.
pub async fn title_again(pool: &PgPool, id: &str) -> Result<PassOutcome> {
    let (kind, id) = crate::api::conversations::resolve(pool, id).await?;
    let ids = due(pool, kind, None, 1, false, Some(&id)).await?;
    ask_each(pool, kind, ids).await
}

/// Ask about each conversation in turn. A failure is stamped, so the
/// background pass waits a day before asking again.
async fn ask_each(pool: &PgPool, kind: Kind, ids: Vec<String>) -> Result<PassOutcome> {
    let mut outcome = PassOutcome::default();
    if ids.is_empty() {
        return Ok(outcome);
    }
    let subjects = super::about::Subjects::load(pool).await?;
    for id in ids {
        outcome.asked += 1;
        match summarize(pool, kind, &id, &subjects).await {
            Ok(Some(read)) => {
                outcome.written += 1;
                outcome.tasks_offered += read.tasks;
                outcome.linked += read.links;
                outcome.questions += read.questions;
            }
            Ok(None) => outcome.moved += 1,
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
    // A recorded conversation has no source conversation; every audio re-cut
    // takes one lock.
    let key = if kind == Kind::Audio { format!("'{}'::text", super::audio::LOCK_KEY) } else { "conversation_id".into() };
    let conversation_id: Option<String> =
        sqlx::query_scalar(&format!("SELECT {key} FROM {} WHERE id = $1", kind.table()))
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    // absent-ok: a re-cut removed the conversation, so there is nothing to mark.
    let Some(conversation_id) = conversation_id else { return Ok(()) };
    super::carry::lock(&mut tx, kind.record_type(), &conversation_id).await?;
    sqlx::query(&format!("UPDATE {} SET summary_tried_at = now() WHERE id = $1", kind.table()))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// Which conversations of a kind are worth a call. A message conversation
/// needs two people speaking (`is_conversation`) and [`MIN_TURNS`] turns; one email, or one question and its answer,
/// already says enough. An automated mail thread (`threads::is_automated`:
/// bulk mail and automated senders, where you never wrote) gets no call.
fn worth_a_call(kind: Kind) -> &'static str {
    match kind {
        Kind::Messages => "is_conversation AND cardinality(string_to_array(content, E'\\n')) >= $2",
        Kind::Email => "member_count >= 1 AND $2 > 0 AND NOT is_automated AND content <> ''",
        Kind::AiChat => "member_count >= 2 AND $2 > 0 AND content <> ''",
        // Two or more voices: a memo, or something playing, has one.
        Kind::Audio => "speaker_mode >= 2 AND $2 > 0 AND content <> ''",
    }
}

/// The conversations [`run_pass`] asks about: the newest `limit` that are
/// due, in the order they happened, so a conversation is titled before the
/// one that may continue it. Due means quiet for [`QUIET`], worth a call, and
/// never read, or grown since its last read and read more than
/// [`READ_AGAIN_AFTER`] ago. A conversation already asked about and failed
/// is due again whatever its age, so a title asked for by clearing yours, or
/// by `virtues summarize-conversations`, is tried again after its day.
/// With `since` None, however long ago they ended. With `only`, just that
/// conversation, if it is due.
///
/// The gate in `skills/semantic-resolution/SKILL.md` is this rule for the
/// background pass, written out in SQL; a test in `skill_runner` checks that
/// the two agree.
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
           WHERE ended_at < now() - $7::interval \
             AND (summarized_at IS NULL OR (summarized_at < ended_at AND summarized_at < now() - $8::interval)) \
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
    .bind(format!("{} seconds", QUIET.num_seconds()))
    .bind(format!("{} seconds", READ_AGAIN_AFTER.num_seconds()))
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
    /// The projects it is about. The prompt says "projects"; an answer in the
    /// older "threads" words is read the same.
    #[serde(default, alias = "threads")]
    pub projects: Vec<ProjectMatch>,
    #[serde(default)]
    pub tasks: Vec<TaskAnswer>,
    /// The subjects it is about, from the candidates it was shown.
    #[serde(default)]
    pub about: Vec<super::about::AboutMatch>,
}

/// A project the model says a conversation is about.
#[derive(Debug, Deserialize, PartialEq)]
pub struct ProjectMatch {
    /// The handle the prompt gave it: "P1".
    #[serde(alias = "thread")]
    pub project: String,
    /// The exchange it is about, numbered from 1, or None for all of it.
    #[serde(default)]
    pub exchange: Option<usize>,
    pub reason: String,
}

/// A task the model read in a conversation, offered and never added.
#[derive(Debug, Deserialize, PartialEq)]
pub struct TaskAnswer {
    pub title: String,
    /// The day it is due, when one was said. A value that is not a date is
    /// dropped and the task kept.
    #[serde(default, deserialize_with = "lenient_day")]
    pub due: Option<NaiveDate>,
}

/// `due` as the model writes it: "2026-12-04", null, or something else,
/// which reads as no day.
fn lenient_day<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<NaiveDate>, D::Error> {
    let v: Option<serde_json::Value> = Option::deserialize(d)?;
    Ok(v.and_then(|v| v.as_str().and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())))
}

/// A project as the Lite call is shown it: its name and the note of what
/// belongs in it (`instructions`). Nothing else about the project is sent.
#[derive(Debug, Clone)]
pub(crate) struct ProjectHint {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) instructions: Option<String>,
}

/// The most projects one call is shown.
const PROJECTS_SHOWN: i64 = 30;

/// The longest reason kept, in characters.
const REASON_MAX: usize = 140;

/// Your projects that are not archived, in your order: the ones a record can
/// be filed into. An archived project is not shown to the call, so nothing
/// is added to it.
pub(crate) async fn open_projects(pool: &PgPool) -> Result<Vec<ProjectHint>> {
    let rows = sqlx::query(
        "SELECT id, name, instructions FROM app_projects \
         WHERE deleted_at IS NULL AND archived_at IS NULL \
         ORDER BY sort_order, created_at LIMIT $1",
    )
    .bind(PROJECTS_SHOWN)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(ProjectHint {
            id: r.try_get("id")?,
            name: r.try_get("name")?,
            instructions: r.try_get("instructions")?,
        });
    }
    Ok(out)
}

/// The prompt's "Your projects" part, each project with its handle.
pub(crate) fn projects_block(projects: &[ProjectHint]) -> String {
    if projects.is_empty() {
        return "\nYour projects: none. Answer projects as [].\n".into();
    }
    let mut out = String::from("\nYour projects (a name, then what belongs in it):\n");
    for (n, t) in projects.iter().enumerate() {
        let about = t.instructions.as_deref().map(str::trim).filter(|s| !s.is_empty());
        out.push_str(&format!("P{}. {}{}\n", n + 1, t.name.trim(), about.map(|a| format!(": {a}")).unwrap_or_default()));
    }
    out
}

/// Add the conversation to the projects the model said it belongs in. Each
/// is a project that is not archived ([`open_projects`]), and
/// `project_records::file_by_model` checks that again, so a project archived
/// during the call gets nothing. A failure is logged; the title is already written.
async fn file_into_projects(
    pool: &PgPool,
    session_id: &str,
    matches: &[ProjectMatch],
    projects: &[ProjectHint],
    exchanges: &[Exchange],
) {
    let mut seen = std::collections::HashSet::new();
    for m in matches {
        let Some(t) = m.project.trim().strip_prefix(['P', 'T']).and_then(|n| n.parse::<usize>().ok()).and_then(|n| projects.get(n.wrapping_sub(1))) else {
            continue;
        };
        if !seen.insert(t.id.clone()) {
            continue;
        }
        let url = match m.exchange.and_then(|n| exchanges.get(n.wrapping_sub(1))) {
            Some(ex) => format!("/conversation/{session_id}?exchange={}", ex.id),
            None => format!("/conversation/{session_id}"),
        };
        if let Err(e) = crate::api::project_records::file_by_model(pool, &t.id, &url, &m.reason).await {
            tracing::warn!(project = %t.id, error = %e, "a conversation was not filed");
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

/// What one read wrote besides the title.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Read {
    /// Tasks offered in the Inbox.
    pub tasks: usize,
    /// Links to what the conversation is about.
    pub links: usize,
    /// Questions asked in the Inbox about who a name means.
    pub questions: usize,
}

/// Read one conversation. Ok(None) when it was re-cut while the model
/// answered, so nothing was written.
pub async fn summarize(pool: &PgPool, kind: Kind, id: &str, subjects: &super::about::Subjects) -> Result<Option<Read>> {
    let brief = match kind {
        Kind::Messages => message_brief(pool, id).await?,
        Kind::Email | Kind::AiChat => thread_brief(pool, kind, id).await?,
        Kind::Audio => audio_brief(pool, id).await?,
    };
    // A re-cut between choosing it and reading it removed it.
    let Some(Brief { session, exchanges, previous, prompt }) = brief else { return Ok(None) };
    let projects = open_projects(pool).await?;
    let (words, people) = super::about::words_and_people(pool, kind.table(), &session.id).await?;
    let shared = subjects.shared_first_names(&words, &people);
    let choice = super::about::choose(pool, &shared, &people).await?;
    let candidates = subjects.candidates_with(&words, &people, &choice.chosen);
    let prompt = format!("{prompt}{}{}", projects_block(&projects), super::about::block(&candidates));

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
    super::carry::lock(&mut tx, kind.record_type(), &session.conversation_id).await?;
    // `updated_at` is left alone: it is when the cut last wrote the row, and
    // the pass resumes from it. `summarized_at` says when this was written,
    // and a later turn makes the conversation due again. A re-cut since the
    // brief was read changed `updated_at`, and the model may have read words
    // that are gone, so nothing is written.
    let written = sqlx::query(&format!(
        "UPDATE {} \
         SET title = CASE WHEN is_title_yours THEN title ELSE $2 END, summary = $3, summary_model = $4, summarized_at = now(), summary_tried_at = NULL \
         WHERE id = $1 AND updated_at = $5",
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
        return Ok(None);
    }

    for (exchange, heading) in exchanges.iter().zip(&answer.headings) {
        if heading.is_empty() {
            continue;
        }
        sqlx::query(
            "UPDATE data_session_exchange SET heading = $3 \
             WHERE id = $1 AND session_record_type = $2 AND session_id = $4 AND heading IS NULL",
        )
        .bind(&exchange.id)
        .bind(kind.record_type())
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
         WHERE from_record_type = $1 AND from_id = $2 AND kind = 'continues' AND made_by = 'model' \
           AND ($3::text IS NULL OR to_id <> $3)",
    )
    .bind(kind.record_type())
    .bind(&session.id)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    if let (Some(to), Some(reason)) = (to, answer.continues.as_deref()) {
        sqlx::query(
            "INSERT INTO wiki_session_links \
               (id, from_record_type, from_id, to_record_type, to_id, kind, reason, made_by) \
             VALUES ($1, $2, $3, $2, $4, 'continues', $5, 'model') \
             ON CONFLICT (from_record_type, from_id, to_record_type, to_id, kind) DO UPDATE \
               SET reason = EXCLUDED.reason, updated_at = now() \
               WHERE wiki_session_links.made_by = 'model' OR wiki_session_links.reason IS NULL",
        )
        .bind(crate::ids::generate_id("slink", &[&session.id, to]))
        .bind(kind.record_type())
        .bind(&session.id)
        .bind(to)
        .bind(reason)
        .execute(&mut *tx)
        .await?;
    }
    let exchange_ids: Vec<String> = exchanges.iter().map(|e| e.id.clone()).collect();
    let links = super::about::apply(
        &mut tx,
        kind.table(),
        &session.id,
        session.started_at,
        &answer.about,
        &candidates,
        &exchange_ids,
    )
    .await?;
    tx.commit().await?;
    file_into_projects(pool, &session.id, &answer.projects, &projects, &exchanges).await;
    let tasks = offer_tasks(pool, kind, &session.id, session.ended_at, &answer.tasks).await;
    let questions = ask_who(pool, kind, &session.id, session.ended_at, &choice.unsure).await;
    Ok(Some(Read { tasks, links, questions }))
}

/// Whether you take part in a conversation, which a question about a name
/// in it and a task offered from it need. In mail you never answered, a first
/// name is most often a signature or a mailing's wording, and means no one
/// you know, and a request is most often a company's.
///
/// An email thread counts when you wrote in it, and a message conversation
/// when you sent a message in it. A tapback is not a message and a sticker is,
/// as the Inbox counts them. A group chat
/// you only read is still a conversation ([`worth_a_call`]), so two voices
/// do not mean one of them is yours.
async fn you_take_part(pool: &PgPool, kind: Kind, session_id: &str) -> Result<bool> {
    match kind {
        Kind::Messages => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM data_message_session s \
               JOIN data_communication_message m ON m.conversation_id = s.conversation_id \
                AND m.occurred_at BETWEEN s.started_at AND s.ended_at \
              WHERE s.id = $1 AND m.deleted_at_source IS NULL \
                AND (m.metadata->>'is_from_me') = 'true' \
                AND COALESCE(NULLIF(m.metadata->>'reaction_type', '')::int, 0) < 2000)",
        )
        .bind(session_id)
        .fetch_one(pool)
        .await?),
        Kind::Email => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM data_email_session s \
               JOIN data_communication_email m ON m.conversation_id = s.conversation_id \
              WHERE s.id = $1 AND m.direction = 'sent' AND m.deleted_at_source IS NULL)",
        )
        .bind(session_id)
        .fetch_one(pool)
        .await?),
        Kind::AiChat | Kind::Audio => Ok(false),
    }
}

/// Ask in the Inbox who each name means that code could not settle
/// (`about::choose`), resting on the conversation. Only a conversation you
/// take part in is asked about ([`you_take_part`]), and the suggestion gate
/// asks once per name and person. Each question lasts two weeks from the
/// conversation's last turn. Returns how many were asked.
async fn ask_who(pool: &PgPool, kind: Kind, session_id: &str, ended_at: DateTime<Utc>, unsure: &[super::about::Unsure]) -> usize {
    use crate::api::suggestions::{propose, Kind as SuggestionKind, NewSuggestion, Payload, Proposed};
    let place = match kind {
        Kind::Messages => "messages",
        Kind::Email => "email",
        Kind::AiChat | Kind::Audio => return 0,
    };
    if unsure.is_empty() {
        return 0;
    }
    match you_take_part(pool, kind, session_id).await {
        Ok(true) => {}
        Ok(false) => return 0,
        Err(e) => {
            tracing::warn!(session = %session_id, error = %e, "a question was not asked");
            return 0;
        }
    }
    let source = format!("/record/{}/{session_id}", kind.record_type());
    let mut asked = 0;
    for u in unsure {
        let with: Option<String> = match sqlx::query_scalar("SELECT name FROM wiki_people WHERE id = $1")
            .bind(&u.with_person_id)
            .fetch_optional(pool)
            .await
        {
            Ok(name) => name,
            Err(e) => {
                tracing::warn!(session = %session_id, error = %e, "a question was not asked");
                continue;
            }
        };
        // absent-ok: `choose` only asks about a person with a row.
        let Some(with) = with else { continue };
        let evidence = crate::api::suggestions::resolve_evidence(pool, &[source.clone()]).await;
        let new = NewSuggestion {
            kind: SuggestionKind::Who,
            project_id: None,
            sentence: format!("Who is \u{201c}{}\u{201d} in your {place} with {with}?", u.word),
            evidence,
            payload: Payload {
                route: Some(source.clone()),
                word: Some(u.word.clone()),
                with_person_id: Some(u.with_person_id.clone()),
                options: u.options.clone(),
                ..Default::default()
            },
            until: Some(ended_at + Duration::days(14)),
        };
        match propose(pool, new).await {
            Ok(Proposed::Made(_)) => asked += 1,
            Ok(Proposed::Refused(why)) => tracing::debug!(session = %session_id, reason = why.reason(), "a question was not asked"),
            Err(e) => tracing::warn!(session = %session_id, error = %e, "a question was not asked"),
        }
    }
    asked
}

/// Offer the tasks the model read in a conversation you take part in
/// ([`you_take_part`]), each resting on the conversation. The suggestion gate
/// refuses one already offered or already on your list, which a conversation
/// read again as it grows will often hold. Each offer lasts a week from the conversation's last turn. A failure is
/// logged; the title is already written. Returns how many were offered.
async fn offer_tasks(pool: &PgPool, kind: Kind, session_id: &str, ended_at: DateTime<Utc>, tasks: &[TaskAnswer]) -> usize {
    if tasks.is_empty() {
        return 0;
    }
    match you_take_part(pool, kind, session_id).await {
        Ok(true) => {}
        Ok(false) => return 0,
        Err(e) => {
            tracing::warn!(session = %session_id, error = %e, "no task was offered");
            return 0;
        }
    }
    let source = format!("/record/{}/{session_id}", kind.record_type());
    let mut offered = 0;
    for t in tasks {
        match crate::tools::heard::offer_task(pool, &t.title, t.due, &source, Some(ended_at), None).await {
            Ok(crate::api::suggestions::Proposed::Made(_)) => offered += 1,
            Ok(crate::api::suggestions::Proposed::Refused(why)) => {
                tracing::debug!(session = %session_id, reason = why.reason(), "a task was not offered");
            }
            Err(e) => tracing::warn!(session = %session_id, error = %e, "a task was not offered"),
        }
    }
    offered
}

/// The exchanges of a session, in order.
async fn load_exchanges(pool: &PgPool, kind: Kind, session_id: &str) -> Result<Vec<Exchange>> {
    let mut out = Vec::new();
    for r in sqlx::query(
        "SELECT id, started_at, ended_at FROM data_session_exchange \
         WHERE session_record_type = $1 AND session_id = $2 ORDER BY ordinal",
    )
    .bind(kind.record_type())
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

/// A recorded conversation's brief: the transcript of each recording inside
/// it. It has no exchanges to head and no previous conversation to continue.
async fn audio_brief(pool: &PgPool, id: &str) -> Result<Option<Brief>> {
    let row = sqlx::query("SELECT id, started_at, ended_at, updated_at FROM data_audio_session WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let session = Session {
        id: row.try_get("id")?,
        conversation_id: super::audio::LOCK_KEY.to_string(),
        is_group: false,
        started_at: row.try_get("started_at")?,
        ended_at: row.try_get("ended_at")?,
        updated_at: row.try_get("updated_at")?,
    };
    // The same recordings the day's timeline shows inside the session: speech
    // only, and no meeting a meeting service recorded.
    let chunks: Vec<(DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT started_at, text FROM data_communication_transcription \
         WHERE started_at >= $1 AND started_at < $2 AND text <> '' AND source_table <> 'meeting' \
           AND deleted_at_source IS NULL AND NOT is_archived \
         ORDER BY started_at",
    )
    .bind(session.started_at)
    .bind(session.ended_at)
    .fetch_all(pool)
    .await?;
    let tz = zone_at(pool, session.started_at).await?;
    let prompt = audio_prompt(&session, &chunks, tz);
    Ok(Some(Brief { session, exchanges: Vec::new(), previous: None, prompt }))
}

/// The user turn for a recorded conversation: when, then each recording's
/// transcript, each held to its share of [`TEXT_BUDGET`]. The transcriber
/// numbers the voices and does not know which one is yours, and the prompt
/// says so.
fn audio_prompt(session: &Session, chunks: &[(DateTime<Utc>, String)], tz: chrono_tz::Tz) -> String {
    let start = session.started_at.with_timezone(&tz);
    let end = session.ended_at.with_timezone(&tz);
    let mut out = format!(
        "A conversation your phone recorded, {}, from {} to {}. The voices are numbered, and which one is yours is \
         not known. It has no exchanges: answer headings as [].\n\nThere is no previous conversation to continue.\n",
        start.format("%A, %B %-d, %Y"),
        start.format("%-I:%M %P"),
        end.format("%-I:%M %P"),
    );
    let share = (TEXT_BUDGET / chunks.len().max(1)).max(EXCHANGE_FLOOR);
    for (at, text) in chunks {
        out.push_str(&format!("\nAt {}:\n{}\n", at.with_timezone(&tz).format("%-I:%M %P"), clip(text.trim(), share)));
    }
    out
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
    std::iter::once(a.summary.as_str())
        .chain(a.continues.as_deref())
        .chain(a.projects.iter().map(|t| t.reason.as_str()))
        .chain(a.tasks.iter().map(|t| t.title.as_str()))
        .chain(a.about.iter().map(|m| m.reason.as_str()))
        .any(|text| text.split(|c: char| !c.is_alphabetic()).any(|w| GENDERED.contains(&w.to_lowercase().as_str())))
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
    a.projects.retain_mut(|t| {
        t.reason = t.reason.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string();
        !t.reason.is_empty() && t.reason.chars().count() <= REASON_MAX
    });
    a.tasks.retain_mut(|t| {
        t.title = t.title.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string();
        !t.title.is_empty() && t.title.chars().count() <= TITLE_MAX
    });
    a.tasks.truncate(TASKS_MAX);
    super::about::clean(&mut a.about);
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
            is_bulk: false,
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
            projects: vec![],
            tasks: vec![],
            about: vec![],
        };
        assert!(guesses_pronouns(&answer("David Okafor said he could go.", None)));
        assert!(guesses_pronouns(&answer("Nick drove.", Some("It picks up Priya Nair's plan, and her poles."))));
        assert!(!guesses_pronouns(&answer("Nick and they planned the hike. The shelter was there.", None)));
    }

    #[test]
    fn projects_come_with_handles_and_reasons_are_cleaned() {
        let hints = vec![
            ProjectHint { id: "t_a".into(), name: "The lease".into(), instructions: Some("Renting the Elm flat".into()) },
            ProjectHint { id: "t_b".into(), name: "Hiking".into(), instructions: None },
        ];
        let block = projects_block(&hints);
        assert!(block.contains("Your projects"), "{block}");
        assert!(block.contains("P1. The lease: Renting the Elm flat\nP2. Hiking\n"), "{block}");
        assert!(projects_block(&[]).contains("none"));

        let reply = r#"{"title": "Lease", "summary": "You talked.", "threads": [
            {"thread": "T1", "exchange": 2, "reason": "  about   the deposit. "},
            {"thread": "T2", "exchange": null, "reason": ""}]}"#;
        let a = read_answer(reply).unwrap();
        assert_eq!(a.projects, vec![ProjectMatch { project: "T1".into(), exchange: Some(2), reason: "about the deposit".into() }]);
    }

    /// Tasks are cleaned, an empty or overlong one dropped, a due that is not
    /// a date read as none, and no more than three kept. The answer's
    /// "projects" key and "P" handles read the same as the older "threads".
    #[test]
    fn tasks_are_read_cleaned_and_held_to_three() {
        let reply = r#"{"title": "Slides for Friday", "summary": "Nick asked you for the slides.",
            "projects": [{"project": "P1", "exchange": null, "reason": "the talk"}],
            "tasks": [{"title": " Send Nick the slides. ", "due": "2026-12-04"}, {"title": "Book the room", "due": "Friday"},
                      {"title": ""}, {"title": "Call David Okafor", "due": null}, {"title": "Print the handout"}]}"#;
        let a = read_answer(reply).unwrap();
        assert_eq!(a.projects, vec![ProjectMatch { project: "P1".into(), exchange: None, reason: "the talk".into() }]);
        assert_eq!(
            a.tasks,
            vec![
                TaskAnswer { title: "Send Nick the slides".into(), due: NaiveDate::from_ymd_opt(2026, 12, 4) },
                TaskAnswer { title: "Book the room".into(), due: None },
                TaskAnswer { title: "Call David Okafor".into(), due: None },
            ]
        );
        assert!(read_answer(r#"{"title": "A chat", "summary": "You talked."}"#).unwrap().tasks.is_empty());
    }

    #[test]
    fn a_gendered_task_title_is_a_guess() {
        let a = read_answer(r#"{"title": "Slides", "summary": "Nick asked for the slides.", "tasks": [{"title": "Send him the slides"}]}"#).unwrap();
        assert!(guesses_pronouns(&a));
    }

    /// A recording's prompt says when it was and that the voices are
    /// numbered with none marked as yours, then gives each recording by its
    /// time. Every line is invented.
    #[test]
    fn a_recording_is_shown_by_its_times_and_numbered_voices() {
        let session = Session {
            id: "aud_1".into(),
            conversation_id: super::super::audio::LOCK_KEY.into(),
            is_group: false,
            started_at: t("2026-03-03T19:00:00Z"),
            ended_at: t("2026-03-03T19:12:00Z"),
            updated_at: t("2026-03-04T05:00:00Z"),
        };
        let chunks = vec![
            (t("2026-03-03T19:00:00Z"), "[Speaker 1]: Is the car ready?\n[Speaker 2]: Thursday, the shop said.".to_string()),
            (t("2026-03-03T19:05:00Z"), "[Speaker 1]: I can pick it up.".to_string()),
        ];
        let p = audio_prompt(&session, &chunks, chrono_tz::UTC);
        assert!(p.starts_with("A conversation your phone recorded, Tuesday, March 3, 2026, from 7:00 pm to 7:12 pm."), "{p}");
        assert!(p.contains("which one is yours is not known"), "{p}");
        assert!(p.contains("\nAt 7:00 pm:\n[Speaker 1]: Is the car ready?") && p.contains("\nAt 7:05 pm:\n[Speaker 1]: I can pick it up."), "{p}");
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
                "INSERT INTO wiki_session_links (id, from_record_type, from_id, to_record_type, to_id, kind, reason, made_by) \
                 VALUES ('l1', 'message_session', $1, 'message_session', $2, 'continues', 'Invented reason.', 'model')",
            )
            .bind(id)
            .bind(to)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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

    /// A conversation that has been quiet an hour is read even while it is
    /// open. One that grew after its read is read again, but not sooner than
    /// three hours after the last read, and not while it is still going.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_conversation_that_grows_is_read_again_after_a_while(pool: PgPool) {
        let (_, second) = two_evenings(&pool).await;
        let all = at("2026-01-01T00:00:00Z");
        let set = |ended: &'static str, read: Option<&'static str>| {
            let pool = pool.clone();
            let second = second.clone();
            async move {
                sqlx::query(&format!(
                    "UPDATE data_message_session SET is_open = true, ended_at = now() - interval '{ended}', \
                     summarized_at = {} WHERE id = $1",
                    read.map_or("NULL".to_string(), |r| format!("now() - interval '{r}'"))
                ))
                .bind(&second)
                .execute(&pool)
                .await
                .unwrap();
                due(&pool, Kind::Messages, Some(all), 10, true, Some(&second)).await.unwrap() == vec![second.clone()]
            }
        };
        assert!(set("90 minutes", None).await, "quiet an hour and never read, though open");
        assert!(!set("30 minutes", None).await, "still going");
        assert!(!set("5 hours", Some("4 hours")).await, "read after its last turn");
        assert!(set("2 hours", Some("4 hours")).await, "grew after a read four hours ago");
        assert!(!set("2 hours", Some("150 minutes")).await, "grew, but was read too recently");
        assert!(!set("30 minutes", Some("4 hours")).await, "grew and is still going");
    }

    /// A task read in a message conversation is offered once, resting on the
    /// conversation; a chat with an AI assistant and a recording offer none.
    /// Every line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_is_offered_once_and_never_from_an_ai_chat(pool: PgPool) {
        let (_, second) = two_evenings(&pool).await;
        // The invented evenings are in March. The offer lasts a week from the
        // last turn handed in, or until its due day, so a recent turn and a
        // day ahead keep it open.
        let ended = Utc::now() - Duration::hours(2);
        let tasks = [TaskAnswer { title: "Move the dinner booking to Friday".into(), due: Some((Utc::now() + Duration::days(3)).date_naive()) }];
        assert_eq!(offer_tasks(&pool, Kind::Messages, &second, ended, &tasks).await, 1);
        assert_eq!(offer_tasks(&pool, Kind::Messages, &second, ended, &tasks).await, 0, "a second read offers it again and the gate refuses");
        assert_eq!(offer_tasks(&pool, Kind::AiChat, &second, ended, &tasks).await, 0);
        assert_eq!(offer_tasks(&pool, Kind::Audio, "aud_invented", ended, &tasks).await, 0, "a recording offers none");

        let open = crate::api::suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].kind.as_str(), "task");
        assert_eq!(open[0].sentence, "A possible task from your messages: Move the dinner booking to Friday");
        let route = format!("/record/message_session/{second}");
        assert_eq!(open[0].evidence.0.iter().map(|e| e.route.as_str()).collect::<Vec<_>>(), [route.as_str()]);
    }

    /// A recording with one voice is a memo or something playing and is never
    /// read; one with two voices is, from the transcripts inside its span.
    /// Every line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_recording_needs_two_voices_and_is_read_from_its_transcripts(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_audio_session (id, started_at, ended_at, speaker_mode, member_count, content, source_table, source_provider) \
             VALUES ('aud_1', now() - interval '3 hours', now() - interval '2 hours', 1, 2, 'Talk about the car', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (id, minutes, text) in [
            ("tr_1", 175, "[Speaker 1]: Is the car ready?\n[Speaker 2]: Thursday."),
            ("tr_2", 125, ""),
            ("tr_3", 60, "[Speaker 1]: Something after the conversation."),
        ] {
            sqlx::query(
                "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, now() - make_interval(mins => $3), $1, 'stream_ios_microphone', 'ios')",
            )
            .bind(id)
            .bind(text)
            .bind(minutes)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert!(due_now(&pool, Kind::Audio).await.unwrap().is_empty(), "one voice");
        sqlx::query("UPDATE data_audio_session SET speaker_mode = 2").execute(&pool).await.unwrap();
        assert_eq!(due_now(&pool, Kind::Audio).await.unwrap(), vec!["aud_1".to_string()]);

        let brief = audio_brief(&pool, "aud_1").await.unwrap().unwrap();
        assert_eq!(brief.session.conversation_id, super::super::audio::LOCK_KEY);
        assert!(brief.prompt.contains("Is the car ready?"), "{}", brief.prompt);
        assert!(!brief.prompt.contains("after the conversation"), "a recording outside the span is not sent");
        assert_eq!(brief.prompt.matches("\nAt ").count(), 1, "a silent recording is not sent");

        stamp_failure(&pool, Kind::Audio, "aud_1").await.unwrap();
        assert!(due_now(&pool, Kind::Audio).await.unwrap().is_empty(), "a failed call waits its day");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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
        let listed = crate::api::conversations::for_subject(&pool, "person_1", None, 50).await.unwrap();
        assert_eq!(listed.len(), 2, "a person's page lists conversations, not one-sided texts");
    }

    /// A match adds the conversation to the project the model named. An
    /// archived project is not shown to the call and gets nothing added,
    /// and nothing is suggested for any project.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_match_files_into_an_open_project_and_no_other(pool: PgPool) {
        sqlx::query(
            "INSERT INTO app_projects (id, name, sort_order, archived_at) VALUES \
             ('t_auto', 'The lease', 0, NULL), ('t_other', 'Dinners', 1, NULL), \
             ('t_old', 'Old flat', 2, '2026-01-02T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let projects = open_projects(&pool).await.unwrap();
        assert_eq!(projects.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t_auto", "t_other"], "every project that is not archived is shown");
        let exchanges = vec![Exchange { id: "exch_1".into(), started_at: at("2026-03-03T19:00:00Z"), ended_at: at("2026-03-03T19:05:00Z") }];
        let matches = vec![
            ProjectMatch { project: "T1".into(), exchange: Some(1), reason: "about the deposit".into() },
            ProjectMatch { project: "T99".into(), exchange: None, reason: "a project that does not exist".into() },
        ];
        file_into_projects(&pool, "msess_1", &matches, &projects, &exchanges).await;

        let filed: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT url || '?exchange=' || exchange_id, made_by, reason FROM wiki_project_records WHERE project_id = 't_auto'")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(filed, vec![("/conversation/msess_1?exchange=exch_1".into(), "model".into(), Some("about the deposit".into()))]);
        let elsewhere: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_project_records WHERE project_id <> 't_auto'").fetch_one(&pool).await.unwrap();
        assert_eq!(elsewhere, 0, "nothing is added to a project the model did not name");
        let suggested: i64 = sqlx::query_scalar("SELECT count(*) FROM app_suggestions").fetch_one(&pool).await.unwrap();
        assert_eq!(suggested, 0, "and nothing is suggested");

        // The project is archived between the call and the filing: nothing is added.
        sqlx::query("UPDATE app_projects SET archived_at = now() WHERE id = 't_auto'").execute(&pool).await.unwrap();
        let whole = vec![ProjectMatch { project: "T1".into(), exchange: None, reason: "about the lease".into() }];
        file_into_projects(&pool, "msess_2", &whole, &projects, &exchanges).await;
        let after: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_project_records").fetch_one(&pool).await.unwrap();
        assert_eq!(after, 1, "an archived project gets nothing");
        sqlx::query("UPDATE app_projects SET archived_at = NULL WHERE id = 't_auto'").execute(&pool).await.unwrap();

        // You take the filing out. A later title call that matches the same
        // project does not put it back, for any part of the conversation.
        crate::api::projects::remove_project_item(&pool, "t_auto", "/conversation/msess_1?exchange=exch_1").await.unwrap();
        file_into_projects(&pool, "msess_1", &matches, &projects, &exchanges).await;
        file_into_projects(&pool, "msess_1", &whole, &projects, &exchanges).await;
        let back: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_project_records WHERE project_id = 't_auto'").fetch_one(&pool).await.unwrap();
        assert_eq!(back, 0, "a filing you took out stays out, for any part of the conversation");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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

    /// A question about a name is asked only in a conversation you take
    /// part in: an email thread you wrote in, and not mail you only received.
    /// Every name and line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn you_take_part_in_an_email_thread_you_wrote_in(pool: PgPool) {
        for (id, thread, from, direction) in [
            ("e1", "thread-news", "hello@shop.example.com", "received"),
            ("e2", "thread-david", "david@example.com", "received"),
            ("e3", "thread-david", "you@example.com", "sent"),
        ] {
            sqlx::query(
                "INSERT INTO data_communication_email \
                   (id, message_id, conversation_id, subject, body, from_email, direction, occurred_at, \
                    source_stream_id, source_table, source_provider) \
                 VALUES ($1, $1, $2, 'Invented', 'Invented words.', $3, $4, \
                         '2026-03-03T09:00:00Z'::timestamptz + ('1 minute'::interval * length($1)), 'test:' || $1, 'test', 'gmail')",
            )
            .bind(id)
            .bind(thread)
            .bind(from)
            .bind(direction)
            .execute(&pool)
            .await
            .unwrap();
        }
        let mut session = std::collections::HashMap::new();
        for thread in ["thread-news", "thread-david"] {
            super::super::threads::resessionize(&pool, Kind::Email, thread).await.unwrap();
            let id: String = sqlx::query_scalar("SELECT id FROM data_email_session WHERE conversation_id = $1")
                .bind(thread)
                .fetch_one(&pool)
                .await
                .unwrap();
            session.insert(thread, id);
        }
        assert!(!you_take_part(&pool, Kind::Email, &session["thread-news"]).await.unwrap(), "mail you only received");
        assert!(you_take_part(&pool, Kind::Email, &session["thread-david"]).await.unwrap(), "a thread you wrote in");
        assert!(!you_take_part(&pool, Kind::Audio, "aud_1").await.unwrap(), "a recording does not say which voice is yours");

        // A message conversation counts only when you sent a message in it,
        // and a tapback is not one.
        for (id, at) in [("a1", "2026-03-03T19:00:00Z"), ("a2", "2026-03-03T19:05:00Z")] {
            message(&pool, id, "group", at, false, "Can someone bring chairs Saturday?").await;
        }
        message(&pool, "a3", "group", "2026-03-03T19:06:00Z", true, "Liked \u{201c}Can someone bring chairs Saturday?\u{201d}").await;
        sqlx::query("UPDATE data_communication_message SET metadata = metadata || '{\"reaction_type\": \"2000\"}' WHERE id = 'a3'")
            .execute(&pool)
            .await
            .unwrap();
        let (evening, _) = two_evenings(&pool).await;
        let group: String = sqlx::query_scalar("SELECT id FROM data_message_session WHERE conversation_id = 'group'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(!you_take_part(&pool, Kind::Messages, &group).await.unwrap(), "a chat you only read and reacted in");
        assert!(you_take_part(&pool, Kind::Messages, &evening).await.unwrap(), "a chat you wrote in");

        // A name in the mail you only received is not asked about.
        let unsure = vec![crate::sessionize::about::Unsure { word: "Theo".into(), with_person_id: "person_x".into(), options: vec![] }];
        assert_eq!(ask_who(&pool, Kind::Email, &session["thread-news"], at("2026-03-03T09:00:00Z"), &unsure).await, 0);
        let asked: i64 = sqlx::query_scalar("SELECT count(*) FROM app_suggestions").fetch_one(&pool).await.unwrap();
        assert_eq!(asked, 0);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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

/// The evaluation of about links: twenty-three invented conversations in
/// `tests/fixtures/about_eval.json`, each with the subjects a person would
/// expect it to be linked to (agents/plan/resolution-pipeline-plan.md, slice
/// 7).
///
/// [`the_candidates_offer_every_expected_subject`] runs with every test run:
/// the model can link only what code offers, so a subject it should link
/// must be a candidate. [`score_the_model`] asks the Lite slot about each
/// conversation with the real prompt and reports, for each one and in all,
/// the links it made that it should not have and the links it missed. It is
/// ignored by default because it spends money and needs a database whose
/// Lite slot works:
///
///   DATABASE_URL=postgres://… cargo test -p virtues --lib about_eval -- --ignored --nocapture
///
/// Every conversation is invented, so nothing from a real record is sent.
#[cfg(test)]
mod about_eval {
    use super::*;
    use crate::sessionize::about::{Candidate, Subjects};

    #[derive(Deserialize)]
    struct Eval {
        subjects: Vec<EvalSubject>,
        conversations: Vec<EvalConversation>,
    }

    #[derive(Deserialize)]
    struct EvalSubject {
        kind: String,
        id: String,
        name: String,
        #[serde(default)]
        aliases: Vec<String>,
        /// An object's own sentence, as you would write it on its page.
        #[serde(default)]
        sentence: Option<String>,
    }

    #[derive(Deserialize)]
    struct EvalConversation {
        id: String,
        kind: String,
        with: Vec<String>,
        at: String,
        lines: Vec<(String, String)>,
        expected: Vec<String>,
        /// Subjects code must not offer, such as a person whose first name
        /// another person shares.
        #[serde(default)]
        not_offered: Vec<String>,
        /// People code chose for a first name several people share, as
        /// `[word, person id]`: what `about::choose` gives when one person
        /// clearly leads. Written here because the evaluation has no
        /// history to score.
        #[serde(default)]
        chosen: Vec<(String, String)>,
        why: String,
    }

    fn eval() -> Eval {
        serde_json::from_str(include_str!("../../tests/fixtures/about_eval.json")).expect("the evaluation file reads")
    }

    fn kind_word(kind: &str) -> &'static str {
        match kind {
            "person" => "person",
            "place" => "place",
            "organization" => "organization",
            "object" => "object",
            other => panic!("unknown subject kind {other} in the evaluation file"),
        }
    }

    fn subjects(e: &Eval) -> Subjects {
        let candidate = |s: &EvalSubject| Candidate {
            kind: kind_word(&s.kind),
            id: s.id.clone(),
            name: s.name.clone(),
            sentence: s.sentence.clone(),
        };
        Subjects::new(
            e.subjects.iter().filter(|s| s.kind != "object").map(|s| (candidate(s), s.aliases.clone())).collect(),
            e.subjects.iter().filter(|s| s.kind == "object").map(candidate).collect(),
        )
    }

    fn words(c: &EvalConversation) -> String {
        c.lines.iter().map(|(who, text)| format!("{who}: {text}")).collect::<Vec<_>>().join("\n")
    }

    /// The conversation as the read is shown it, built by the same functions
    /// the server uses for each kind.
    fn prompt(c: &EvalConversation, candidates: &[Candidate]) -> String {
        let start: DateTime<Utc> = DateTime::parse_from_rfc3339(&c.at).expect("a time").with_timezone(&Utc);
        let at = |n: usize| start + Duration::minutes(2 * n as i64);
        let end = at(c.lines.len());
        let session = Session {
            id: c.id.clone(),
            conversation_id: c.id.clone(),
            is_group: false,
            started_at: start,
            ended_at: end,
            updated_at: end,
        };
        let tz = chrono_tz::UTC;
        let body = match c.kind.as_str() {
            "messages" => {
                let msgs: Vec<Msg> = c
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(n, (who, text))| Msg {
                        id: format!("{}_{n}", c.id),
                        at: at(n),
                        is_reaction: false,
                        is_group: false,
                        from_me: who == "You",
                        from_name: (who != "You").then(|| who.clone()),
                        from_handle: None,
                        body: Some(text.clone()),
                        provider: "imessage".into(),
                    })
                    .collect();
                let exchanges = [Exchange { id: format!("{}_x", c.id), started_at: start, ended_at: end }];
                user_prompt(&session, &exchanges, &msgs, None, tz)
            }
            "email" => {
                let members: Vec<super::super::threads::Member> = c
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(n, (who, text))| super::super::threads::Member {
                        id: format!("{}_{n}", c.id),
                        at: at(n),
                        from_me: who == "You",
                        who: who.clone(),
                        address: None,
                        is_bulk: false,
                        subject: None,
                        text: text.clone(),
                        quoted: None,
                        provider: "gmail".into(),
                    })
                    .collect();
                thread_prompt(Kind::Email, None, &members, &[], tz)
            }
            "audio" => audio_prompt(&session, &[(start, words(c))], tz),
            other => panic!("unknown conversation kind {other} in the evaluation file"),
        };
        format!("{body}{}{}", projects_block(&[]), super::super::about::block(candidates))
    }

    #[test]
    fn the_candidates_offer_every_expected_subject() {
        let e = eval();
        assert_eq!(e.conversations.len(), 23, "the evaluation is twenty-three conversations");
        let subjects = subjects(&e);
        for c in &e.conversations {
            let offered: Vec<String> =
                subjects.candidates_with(&words(c), &c.with, &c.chosen).into_iter().map(|s| s.id).collect();
            for id in &c.expected {
                assert!(offered.contains(id), "{}: {id} is expected ({}) but not offered: {offered:?}", c.id, c.why);
            }
            for id in &c.with {
                assert!(!offered.contains(id), "{}: {id} is in the conversation and was offered", c.id);
            }
            for id in &c.not_offered {
                assert!(!offered.contains(id), "{}: {id} must not be offered ({})", c.id, c.why);
            }
        }
    }

    #[tokio::test]
    #[ignore]
    async fn score_the_model() {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL for a database whose Lite slot works");
        let pool = PgPool::connect(&url).await.expect("the database");
        let e = eval();
        let subjects = subjects(&e);
        let (mut made_total, mut right_total, mut expected_total) = (0usize, 0usize, 0usize);
        println!("\n{:<4} {:<5} {:<30} {:<30} why", "id", "ok", "linked it should not have", "missed");
        for c in &e.conversations {
            let candidates = subjects.candidates_with(&words(c), &c.with, &c.chosen);
            let reply = crate::virtues_api::completion::system_completion(
                &pool,
                ModelSlot::Lite,
                "about_eval",
                SYSTEM_PROMPT,
                &prompt(c, &candidates),
                crate::virtues_api::request::Thinking::Off,
                0.2,
            )
            .await
            .expect("a Lite answer");
            let answer = read_answer(&reply).unwrap_or_else(|err| panic!("{}: {err}\n{reply}", c.id));
            let made: Vec<String> = answer
                .about
                .iter()
                .filter_map(|m| m.subject.trim().strip_prefix('S').and_then(|n| n.parse::<usize>().ok()))
                .filter_map(|n| candidates.get(n.wrapping_sub(1)).map(|s| s.id.clone()))
                .collect();
            let wrong: Vec<&String> = made.iter().filter(|id| !c.expected.contains(id)).collect();
            let missed: Vec<&String> = c.expected.iter().filter(|id| !made.contains(id)).collect();
            made_total += made.len();
            right_total += made.len() - wrong.len();
            expected_total += c.expected.len();
            let ok = if wrong.is_empty() && missed.is_empty() { "yes" } else { "no" };
            println!(
                "{:<4} {:<5} {:<30} {:<30} {}",
                c.id,
                ok,
                format!("{wrong:?}"),
                format!("{missed:?}"),
                c.why
            );
        }
        println!(
            "\nlinks made {made_total}, of them right {right_total}, expected {expected_total}: \
             {} linked that should not have been, {} missed\n",
            made_total - right_total,
            expected_total - right_total
        );
    }
}
