//! Sessionization: rolling sensor-cadence fragments up into the units of a life.
//!
//! Raw capture arrives at the *recorder's* cadence, not yours — 5-minute audio
//! slices, per-message chat rows, per-batch GPS points. None of those is a unit of
//! experience; they are the integrand. Before anything reasons over them they must
//! roll up into **sessions**: a conversation, a stay, a stretch of one context.
//!
//! This module is the family of those rollups. [`audio`] cuts a day's
//! recordings into conversations, each a run of speech ended by a pause, and
//! the quiet stretches between them. [`messages`] cuts message conversations into
//! conversation-days at each night, with exchanges inside, and reads the gap
//! labels in [`labels`]. [`threads`] rolls up email threads and chats imported
//! from other assistants, whose source already groups them. [`browsing`] cuts
//! page visits into runs of browsing, which no model reads. (Location visits
//! live in `entity_resolution::places` for historical reasons.)
//!
//! Every sessionizer is **mechanical**: it finds boundaries and stitches content,
//! with no model call. Words written about a session come afterwards: message,
//! email and AI chat conversations get a title, a summary and exchange headings
//! from the Lite slot in [`summaries`]. Audio sessions are still labeled by the day pipeline. See
//! `agents/build/event-timeline.md`.
//!
//! **Where it runs.** The `session-cut` skill (`skills/session-cut/SKILL.md`)
//! calls [`run_pass`] after entity resolution, after a chat import and every
//! 15 minutes, and keeps
//! its [`Cursors`] in its state. The day pass (`day-summary-eod`) cuts each
//! finished day's audio with [`audio::sessionize_day`]. The order of the
//! steps is in `agents/plan/resolution-pipeline-plan.md`.

pub mod about;
pub mod arcs;
pub mod audio;
pub mod browsing;
pub mod carry;
pub mod labels;
pub mod messages;
pub mod summaries;
pub mod threads;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// A conversation a background pass failed to cut, handed to the next pass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Retry {
    /// The source's conversation id.
    pub conversation: String,
    /// Where the failed re-cut began; None for the whole conversation.
    pub from: Option<DateTime<Utc>>,
    /// How many passes have failed it in a row.
    pub tries: u32,
}

/// A conversation that fails this many passes in a row is left until its
/// messages change again: a warning names it, and no pass retries it
/// forever.
pub const MAX_TRIES: u32 = 4;

impl Retry {
    /// The entry for the next pass after this one failed again, or None when
    /// it has used its tries.
    pub(crate) fn again(conversation: String, from: Option<DateTime<Utc>>, tries: u32) -> Option<Retry> {
        (tries + 1 < MAX_TRIES).then(|| Retry { conversation, from, tries: tries + 1 })
    }
}

/// How many audio days written by an older cut one pass cuts again.
const OLD_AUDIO_DAYS_A_PASS: usize = 10;

/// The kinds of conversation a person reads on the conversation page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// One chat's messages between two nights (`messages`).
    Messages,
    /// One email thread (`threads`).
    Email,
    /// One chat imported from another assistant (`threads`).
    AiChat,
    /// A conversation your phone recorded, cut from a finished day
    /// (`audio`). It has no source conversation id and opens on its day's
    /// page, so it is not in [`Kind::ALL`].
    Audio,
}

impl Kind {
    /// The kinds that open on the conversation page, found through the
    /// conversation their members belong to.
    pub const ALL: [Kind; 3] = [Kind::Messages, Kind::Email, Kind::AiChat];

    /// Every kind the per-conversation read reads (`summaries`).
    pub const READ: [Kind; 4] = [Kind::Messages, Kind::Email, Kind::AiChat, Kind::Audio];

    /// The record type name, as the registry, links and redirects name it.
    pub fn record_type(self) -> &'static str {
        match self {
            Kind::Messages => "message_session",
            Kind::Email => "email_session",
            Kind::AiChat => "ai_chat_session",
            Kind::Audio => audio::RECORD_TYPE,
        }
    }

    pub fn table(self) -> &'static str {
        match self {
            Kind::Messages => "data_message_session",
            Kind::Email => "data_email_session",
            Kind::AiChat => "data_ai_chat_session",
            Kind::Audio => "data_audio_session",
        }
    }

    /// The table its members live in.
    pub fn member_table(self) -> &'static str {
        match self {
            Kind::Messages => "data_communication_message",
            Kind::Email => "data_communication_email",
            Kind::AiChat => "data_content_conversation",
            Kind::Audio => "data_communication_transcription",
        }
    }

    pub(crate) fn id_prefix(self) -> &'static str {
        match self {
            Kind::Messages => "msess",
            Kind::Email => "esess",
            Kind::AiChat => "csess",
            Kind::Audio => "aud",
        }
    }

    pub fn from_record_type(record_type: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.record_type() == record_type)
    }
}

/// Where the last pass left off. The `session-cut` skill keeps it in its
/// state between runs. An absent cursor resumes from the newest write, and a
/// server with no conversations of a kind builds them all from the start.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cursors {
    /// Per conversation kind: members written or changed after this are cut
    /// again.
    #[serde(default)]
    pub since: HashMap<Kind, DateTime<Utc>>,
    /// Per conversation kind: the conversations a pass failed. The cursor
    /// moves on past them, so each pass is handed the last one's failures to
    /// try again, up to [`MAX_TRIES`].
    #[serde(default)]
    pub retry: HashMap<Kind, Vec<Retry>>,
    /// Runs of browsing: visits written or changed after this are cut again.
    #[serde(default)]
    pub browsing: Option<DateTime<Utc>>,
    /// When the daily check of runs of browsing last finished.
    #[serde(default)]
    pub browsing_checked: Option<DateTime<Utc>>,
}

/// What one pass did.
#[derive(Debug, Default)]
pub struct PassReport {
    /// Conversations cut again, per kind.
    pub cut: HashMap<Kind, usize>,
    /// Conversations that failed, per kind. Each is tried again next pass.
    pub failed: HashMap<Kind, usize>,
    /// Runs of browsing written.
    pub browsing_runs: usize,
    /// Audio days cut again by the speech-pause rule.
    pub audio_days: usize,
    /// A line for each part of the pass that failed as a whole. That part's
    /// cursor stays where it was, so the next pass covers it.
    pub notes: Vec<String>,
}

/// Cut every kind of conversation and the runs of browsing that changed
/// after `cursors`, and move the cursors on. No model is called.
///
/// A part that fails does not stop the rest: its cursor stays, and the
/// failure is a line in [`PassReport::notes`].
pub async fn run_pass(pool: &PgPool, cursors: &mut Cursors) -> PassReport {
    let mut report = PassReport::default();

    let started = Utc::now();
    let scope = cursors.since.get(&Kind::Messages).copied().map_or(messages::Scope::Auto, messages::Scope::Since);
    let retry = cursors.retry.get(&Kind::Messages).cloned().unwrap_or_default();
    match messages::run_pass(pool, scope, retry).await {
        Ok(o) => {
            cursors.since.insert(Kind::Messages, started - messages::SINCE_SLACK);
            cursors.retry.insert(Kind::Messages, o.retry);
            report.cut.insert(Kind::Messages, o.conversations);
            report.failed.insert(Kind::Messages, o.failed);
        }
        Err(e) => {
            tracing::warn!(error = %e, "message session pass failed");
            report.notes.push(format!("message conversations not cut: {e}"));
        }
    }

    for kind in [Kind::Email, Kind::AiChat] {
        let started = Utc::now();
        let since = match cursors.since.get(&kind) {
            Some(t) => Ok(Some(*t)),
            None => threads::resume_from(pool, kind).await,
        };
        let retry = cursors.retry.get(&kind).cloned().unwrap_or_default();
        let pass = match since {
            Ok(since) => threads::run_pass(pool, kind, since, retry).await,
            Err(e) => Err(e),
        };
        match pass {
            Ok(o) => {
                cursors.since.insert(kind, started - messages::SINCE_SLACK);
                cursors.retry.insert(kind, o.retry);
                report.cut.insert(kind, o.conversations);
                report.failed.insert(kind, o.failed);
            }
            Err(e) => {
                tracing::warn!(kind = kind.record_type(), error = %e, "conversation pass failed");
                report.notes.push(format!("{} not cut: {e}", kind.record_type()));
            }
        }
    }

    // Runs of browsing: cut on the server, read by no model.
    let started = Utc::now();
    match browsing::run_pass(pool, cursors.browsing).await {
        Ok(n) => {
            cursors.browsing = Some(started - messages::SINCE_SLACK);
            report.browsing_runs = n;
        }
        Err(e) => {
            tracing::warn!(error = %e, "browsing pass failed");
            report.notes.push(format!("browsing not cut: {e}"));
        }
    }

    // Audio days cut before the speech-pause rule are cut again, a few each
    // pass, newest first. The day pass cuts each new day.
    match audio::recut_old_days(pool, OLD_AUDIO_DAYS_A_PASS).await {
        Ok(days) => report.audio_days = days,
        Err(e) => {
            tracing::warn!(error = %e, "old audio days not cut again");
            report.notes.push(format!("old audio days not cut again: {e}"));
        }
    }

    // Once a day, re-cut any run of browsing holding fewer pages than it says.
    if cursors.browsing_checked.is_none_or(|t| Utc::now() - t >= chrono::Duration::days(1)) {
        match browsing::heal(pool).await {
            Ok(_) => cursors.browsing_checked = Some(Utc::now()),
            Err(e) => {
                tracing::warn!(error = %e, "browsing check failed");
                report.notes.push(format!("browsing check failed: {e}"));
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skill keeps the cursors as JSON between runs, so they have to come
    /// back exactly as they were written.
    #[test]
    fn the_cursors_survive_the_skill_state() {
        let t = Utc::now();
        let mut cursors = Cursors::default();
        cursors.since.insert(Kind::Messages, t);
        cursors.since.insert(Kind::AiChat, t);
        cursors.retry.insert(
            Kind::Email,
            vec![Retry { conversation: "thread-invented".into(), from: None, tries: 2 }],
        );
        cursors.browsing = Some(t);
        let json = serde_json::to_value(&cursors).unwrap();
        assert_eq!(json["since"]["ai_chat"], serde_json::to_value(t).unwrap(), "{json}");
        assert_eq!(serde_json::from_value::<Cursors>(json).unwrap(), cursors);
    }

    /// State written before a field existed still reads.
    #[test]
    fn missing_fields_read_as_empty() {
        let cursors: Cursors = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(cursors, Cursors::default());
    }
}
