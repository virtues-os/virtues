//! entity_resolution: records to the people, places and organizations in them.
//!
//! The subprocess wrapper for `virtues::entity_resolution::resolve_entities`,
//! which holds the work and says what it links. It runs after each skill that
//! writes messages, email, calendar events, location or transactions, and once
//! a day (`skills/entity-resolution/SKILL.md`). The order of the steps after
//! it is in `agents/plan/resolution-pipeline-plan.md`.
//!
//! Each run re-resolves a rolling window, so the day in progress stays
//! current. Resolution is idempotent: a re-clustered stay merges into its
//! stored visit by time and distance, refs dedup on a unique key, and merchant
//! lookups skip linked rows. Overlapping windows are safe.
//!
//! The message passes reconcile every message and skip only when nothing they
//! read has moved. What they read last time is kept in this skill's state as
//! `messages_seen`; the runner saves it only when the run succeeds.

use anyhow::Result;
use virtues::database::Database;
use virtues::entity_resolution::people::MessageWorkFingerprint;
use virtues::entity_resolution::{places, resolve_entities, TimeWindow};
use virtues_helpers::{connect_from_env, output_with_records, read_input};

/// The window each run re-resolves. Wide enough to cover the whole local day
/// so today fills in, plus slack for samples that arrive late.
const LOOKBACK_HOURS: i64 = 30;

/// Where the message passes' fingerprint lives in this skill's state.
const SEEN_KEY: &str = "messages_seen";

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-entity_resolution").await?;
    let db = Database::from_pool(pool);
    let mut notes: Vec<String> = Vec::new();

    // A no-op unless visits were written by an older stay detector. A failure
    // here leaves the stored visits as they are, and resolution below still
    // runs, so it is reported in the summary and the run goes on.
    if let Err(e) = places::rebuild_visits(&db).await {
        tracing::warn!(error = %e, "visit rebuild failed; it is tried again next run");
        notes.push(format!("visit rebuild failed: {e}"));
    }

    // Absent on the first run. Unreadable after a change to the fingerprint's
    // shape. Either way the message passes run in full once, which is the
    // safe direction: a wrong fingerprint could only skip work.
    let mut seen: Option<MessageWorkFingerprint> = input
        .config
        .get(SEEN_KEY)
        .filter(|v| !v.is_null())
        .and_then(|v| match serde_json::from_value(v.clone()) {
            Ok(fp) => Some(fp),
            Err(e) => {
                tracing::warn!(error = %e, "stored message fingerprint unreadable; reconciling in full");
                None
            }
        });

    let window = TimeWindow::from_lookback_hours(LOOKBACK_HOURS);
    let stats = resolve_entities(&db, window, &mut seen).await?;
    input.config[SEEN_KEY] = serde_json::to_value(&seen)?;

    // The daily run also checks that stays still cover the tracked time. A
    // `None` trigger comes from a runner older than the field and is a
    // scheduled run.
    if matches!(input.trigger.as_deref(), None | Some("cron")) {
        if let Some(note) = stay_coverage(&db).await {
            notes.push(note);
        }
    }

    // The passes count what they matched on this run, including records
    // matched before whose refs already exist, so the summary says "matched".
    let mut summary = if stats.places_resolved + stats.people_resolved == 0 {
        format!("read {} records, matched none", stats.rows_read)
    } else {
        format!(
            "read {} records, matched {} to places and {} to people",
            stats.rows_read, stats.places_resolved, stats.people_resolved
        )
    };
    for note in notes {
        summary.push_str("; ");
        summary.push_str(&note);
    }

    output_with_records(&summary, &input.config, stats.rows_read)?;
    Ok(())
}

/// A note for the summary when stays cover under half of the week's tracked
/// location time.
///
/// Location fixes keep arriving when the stay detector breaks, so no freshness
/// check notices it; the stays just thin out. A healthy week sits above 80%. A
/// week with under a day of tracked time says nothing either way.
async fn stay_coverage(db: &Database) -> Option<String> {
    let since = chrono::Utc::now() - chrono::Duration::days(7);
    match places::stay_coverage(db.pool(), since).await {
        Ok(c) if c.tracked_hours >= 24.0 && c.stay_hours < c.tracked_hours / 2.0 => {
            tracing::warn!(
                stay_hours = c.stay_hours,
                tracked_hours = c.tracked_hours,
                "stays cover under half of the week's tracked location time"
            );
            Some(format!(
                "stays cover {:.0} of {:.0} tracked hours this week",
                c.stay_hours, c.tracked_hours
            ))
        }
        Ok(c) => {
            tracing::debug!(stay_hours = c.stay_hours, tracked_hours = c.tracked_hours, "stay coverage");
            None
        }
        Err(e) => {
            tracing::warn!(error = %e, "stay coverage check failed");
            Some(format!("stay coverage check failed: {e}"))
        }
    }
}
