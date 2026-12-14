//! Entity resolution: records to the people, places and organizations in them.
//!
//! Every link it writes is a `wiki_refs` row that code can prove from the
//! record itself, with no model:
//!
//! - `places`: location points become visits (`data_location_visit`) and
//!   places (`wiki_places`), and a transaction's merchant becomes an
//!   organization (`wiki_orgs`).
//! - `place_merge`: two places that are one place become one row.
//! - `people`: calendar attendees, email you sent and received, and messages
//!   by handle become people (`wiki_people`), for anyone you have had two-way
//!   contact with.
//!
//! ## Where it runs
//!
//! - The `entity-resolution` skill (`skills/entity-resolution/SKILL.md`) runs
//!   it after each skill that writes these records, and once a day. It keeps
//!   the message passes' fingerprint in its state between runs.
//! - `virtues resolve-entities` runs it once over a window you choose.
//! - The setup pass calls `people::resolve_people` directly, so a new box's
//!   first pages already know who is who.
//!
//! The order of the steps after it is in
//! `agents/plan/resolution-pipeline-plan.md`.
//!
//! ```ignore
//! let window = TimeWindow::from_lookback_hours(30);
//! let stats = entity_resolution::resolve_entities(db, window, &mut None).await?;
//! ```

pub mod people;
pub mod place_merge;
pub mod places;

use crate::database::Database;
use crate::error::Result;
use chrono::{DateTime, Utc};

/// Time window for entity resolution
#[derive(Debug, Clone, Copy)]
pub struct TimeWindow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl TimeWindow {
    pub fn new(start: DateTime<Utc>, end: DateTime<Utc>) -> Self {
        Self { start, end }
    }

    /// Create a window from now - duration to now
    pub fn from_lookback_hours(hours: i64) -> Self {
        let end = Utc::now();
        let start = end - chrono::Duration::hours(hours);
        Self { start, end }
    }
}

/// Statistics from entity resolution
#[derive(Debug, Default)]
pub struct ResolutionStats {
    pub places_resolved: usize,
    pub people_resolved: usize,
    /// The input rows that fall in the window (see [`rows_in_window`]).
    pub rows_read: i64,
    pub duration_ms: u128,
}

/// Resolve places, then people, over `window`.
///
/// `messages_seen` is the message passes' fingerprint from the last run, kept
/// by the caller (see [`people::resolve_people`]). Pass `&mut None` for a
/// one-off run.
pub async fn resolve_entities(
    db: &Database,
    window: TimeWindow,
    messages_seen: &mut Option<people::MessageWorkFingerprint>,
) -> Result<ResolutionStats> {
    let start = std::time::Instant::now();

    tracing::info!(
        start = %window.start,
        end = %window.end,
        "Starting entity resolution"
    );

    // 1. Resolve places (location clustering)
    let places_resolved = places::resolve_places(db, window).await?;

    // 2. Resolve people (calendar attendees, email, messages)
    let people_resolved = people::resolve_people(db, window, messages_seen).await?;

    let rows_read = rows_in_window(db, window).await?;

    // Names in prose are not resolved here. The graph is written by code and
    // by you, with one exception: the per-conversation read files `about`
    // links, choosing only among subjects code found named in the
    // conversation, each with its reason and removable (`sessionize::about`).
    // Do not bring back a model that extracts mentions and links them on its
    // own: one ran here, linked almost nothing an alias had not already
    // linked, and left a queue of unlinked mentions nobody cleared. Handle
    // matching, merchant resolution and place clustering above make nearly
    // every link.
    let duration_ms = start.elapsed().as_millis();

    tracing::info!(
        places_resolved,
        people_resolved,
        rows_read,
        duration_ms,
        "Entity resolution completed"
    );

    Ok(ResolutionStats {
        places_resolved,
        people_resolved,
        rows_read,
        duration_ms,
    })
}

/// How many input rows fall in the window: location points, calendar events,
/// email, messages and transactions.
///
/// The skill reports this as its record count. A skill that follows it with
/// `after entity-resolution` starts only when that count is above zero, and it
/// has to start whenever new records arrived, including a message from a number
/// that matches nobody and so links nothing. A count of links written would
/// stay at zero for that message. Each table has an index on its time column.
async fn rows_in_window(db: &Database, window: TimeWindow) -> Result<i64> {
    let rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM data_location_point \
                  WHERE occurred_at >= $1 AND occurred_at < $2) \
              + (SELECT count(*) FROM data_calendar_event \
                  WHERE started_at >= $1 AND started_at < $2) \
              + (SELECT count(*) FROM data_communication_email \
                  WHERE occurred_at >= $1 AND occurred_at < $2) \
              + (SELECT count(*) FROM data_communication_message \
                  WHERE occurred_at >= $1 AND occurred_at < $2) \
              + (SELECT count(*) FROM data_financial_transaction \
                  WHERE occurred_at >= $1 AND occurred_at < $2)",
    )
    .bind(window.start)
    .bind(window.end)
    .fetch_one(db.pool())
    .await?;
    Ok(rows)
}
