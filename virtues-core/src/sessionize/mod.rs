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
use sqlx::PgPool;

/// A conversation a background pass failed to cut, handed to the next pass.
#[derive(Debug, Clone, PartialEq)]
pub struct Retry {
    /// The source's conversation id.
    pub conversation: String,
    /// Where the failed re-cut began; None for the whole conversation.
    pub from: Option<DateTime<Utc>>,
    /// How many passes have failed it in a row.
    pub tries: u32,
}

/// A conversation that fails this many passes in a row, an hour of them, is
/// left until its messages change again: a warning names it, and nothing
/// retries it every 15 minutes forever.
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// One chat's messages between two nights (`messages`).
    Messages,
    /// One email thread (`threads`).
    Email,
    /// One chat imported from another assistant (`threads`).
    AiChat,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Messages, Kind::Email, Kind::AiChat];

    /// The ontology name, as the registry, links and redirects name it.
    pub fn ontology(self) -> &'static str {
        match self {
            Kind::Messages => "message_session",
            Kind::Email => "email_session",
            Kind::AiChat => "ai_chat_session",
        }
    }

    pub fn table(self) -> &'static str {
        match self {
            Kind::Messages => "data_message_session",
            Kind::Email => "data_email_session",
            Kind::AiChat => "data_ai_chat_session",
        }
    }

    /// The table its members live in.
    pub fn member_table(self) -> &'static str {
        match self {
            Kind::Messages => "data_communication_message",
            Kind::Email => "data_communication_email",
            Kind::AiChat => "data_content_conversation",
        }
    }

    pub(crate) fn id_prefix(self) -> &'static str {
        match self {
            Kind::Messages => "msess",
            Kind::Email => "esess",
            Kind::AiChat => "csess",
        }
    }

    pub fn from_ontology(ontology: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.ontology() == ontology)
    }
}

/// Keep every conversation kind current in the background, every
/// `messages::TICK`: cut message conversations, roll up email threads and AI
/// chats, then title what closed on the Lite slot. The first pass runs at
/// once; on a server with no conversations it builds them all from the start.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(messages::TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut message_since: Option<DateTime<Utc>> = None;
        let mut thread_since: HashMap<Kind, DateTime<Utc>> = HashMap::new();
        // Conversations a pass failed. The cursor moves on past them, so each
        // pass is handed the last one's failures to try again, up to
        // MAX_TRIES. They are kept in memory: after a restart, one is cut
        // again when its messages next change.
        let mut message_retry: Vec<Retry> = Vec::new();
        let mut thread_retry: HashMap<Kind, Vec<Retry>> = HashMap::new();
        let mut browsing_since: Option<DateTime<Utc>> = None;
        let mut healed_at: Option<DateTime<Utc>> = None;
        loop {
            ticker.tick().await;
            let started = Utc::now();
            let scope = message_since.map_or(messages::Scope::Auto, messages::Scope::Since);
            match messages::run_pass(&pool, scope, message_retry.clone()).await {
                Ok(o) => {
                    message_since = Some(started - messages::SINCE_SLACK);
                    message_retry = o.retry;
                    if o.conversations > 0 || o.failed > 0 {
                        tracing::info!(
                            conversations = o.conversations,
                            failed = o.failed,
                            sessions = o.written.sessions,
                            exchanges = o.written.exchanges,
                            "message sessions rebuilt"
                        );
                    }
                }
                // `message_since` stays where it was, so the next pass covers this one.
                Err(e) => tracing::warn!(error = %e, "message session pass failed"),
            }
            for kind in [Kind::Email, Kind::AiChat] {
                let started = Utc::now();
                let since = match thread_since.get(&kind) {
                    Some(t) => Ok(Some(*t)),
                    None => threads::resume_from(&pool, kind).await,
                };
                let retry = thread_retry.get(&kind).cloned().unwrap_or_default();
                let pass = match since {
                    Ok(since) => threads::run_pass(&pool, kind, since, retry).await,
                    Err(e) => Err(e),
                };
                match pass {
                    Ok(o) => {
                        thread_since.insert(kind, started - messages::SINCE_SLACK);
                        thread_retry.insert(kind, o.retry);
                        if o.conversations > 0 || o.failed > 0 {
                            tracing::info!(kind = kind.ontology(), conversations = o.conversations, failed = o.failed, "conversations rebuilt");
                        }
                    }
                    Err(e) => tracing::warn!(kind = kind.ontology(), error = %e, "conversation pass failed"),
                }
            }
            // Runs of browsing: cut on the server, read by no model.
            let started = Utc::now();
            match browsing::run_pass(&pool, browsing_since).await {
                Ok(n) => {
                    browsing_since = Some(started - messages::SINCE_SLACK);
                    if n > 0 {
                        tracing::info!(runs = n, "browsing rebuilt");
                    }
                }
                Err(e) => tracing::warn!(error = %e, "browsing pass failed"),
            }
            // Audio days cut before the speech-pause rule are cut again, a
            // few each pass, newest first.
            match audio::recut_old_days(&pool, OLD_AUDIO_DAYS_A_PASS).await {
                Ok(0) => {}
                Ok(days) => tracing::info!(days, "audio days cut again by the speech-pause rule"),
                Err(e) => tracing::warn!(error = %e, "old audio days not cut again"),
            }
            // Once a day, re-cut any run holding fewer pages than it says.
            if healed_at.is_none_or(|t| Utc::now() - t >= chrono::Duration::days(1)) {
                match browsing::heal(&pool).await {
                    Ok(_) => healed_at = Some(Utc::now()),
                    Err(e) => tracing::warn!(error = %e, "browsing check failed"),
                }
            }
            // Then title what closed. A failure leaves the conversations
            // untitled and is tried again later.
            let since = Utc::now() - summaries::RECENT;
            for kind in Kind::ALL {
                match summaries::run_pass(&pool, kind, since, summaries::PER_PASS, true).await {
                    Ok(o) if o.asked > 0 => tracing::info!(
                        kind = kind.ontology(),
                        asked = o.asked,
                        written = o.written,
                        moved = o.moved,
                        failed = o.failed,
                        "conversations titled"
                    ),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(kind = kind.ontology(), error = %e, "conversation titles failed"),
                }
            }
            // A chain of linked conversations no thread holds is suggested
            // as a thread, at most one a day.
            if let Err(e) = arcs::suggest(&pool).await {
                tracing::warn!(error = %e, "story arcs not checked");
            }
        }
    });
}
