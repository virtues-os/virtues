//! Whether Meet yourself has enough to read, asked before the setup pass
//! starts (`GET /api/setup/readiness`).
//!
//! Meet yourself is written from the last week. When fewer than
//! [`READY_DAYS`] of those days have enough for a day page, or nothing has
//! come from an iPhone, the page it makes is thin: no sleep, places or
//! photos, and few pages to read. The Meet yourself step asks this first,
//! and shows what would add the most, with "Continue with what's here" and
//! "Skip for now", before it starts the pass. The step decides; this only
//! reports.
//!
//! It reads in code and makes no model call. It says which sources have
//! sent anything and whether the days are enough, never how many of anything
//! there are.

use axum::{extract::State, response::IntoResponse, response::Response, Json};
use chrono::Duration;
use serde::Serialize;
use sqlx::PgPool;

use crate::error::Result;
use crate::server::AppState;

/// The days the pass writes: the last 7 finished days (`setup_pass::DAYS`).
const WINDOW_DAYS: i64 = 7;
/// At least this many of them need enough for a page.
const READY_DAYS: usize = 3;

/// Each source the page can name, from the streams that feed it. The ids are
/// the wall's (`setup_meet::SOURCES`), with the bank added.
const SOURCES: &[(&str, &[&str])] = &[
    ("messages", &["communication_message"]),
    ("calendar", &["calendar_event"]),
    ("health", &["health_sleep", "health_heart_rate", "health_steps", "health_workout"]),
    ("places", &["location_visit", "location_point"]),
    ("browser", &["activity_web_browsing"]),
    ("mail", &["communication_email"]),
    ("photos", &["content_photo"]),
    ("bank", &["financial_transaction"]),
];

#[derive(Debug, Serialize, PartialEq)]
pub struct Readiness {
    /// At least [`READY_DAYS`] of the last [`WINDOW_DAYS`] finished days have
    /// enough for a page, by the test the day writer itself applies.
    pub enough_days: bool,
    /// The sources that have sent this server something, by id.
    pub sources: Vec<&'static str>,
}

pub async fn readiness(pool: &PgPool) -> Result<Readiness> {
    let today = crate::timezone::home_today(pool).await;
    let mut enough = 0usize;
    for n in 1..=WINDOW_DAYS {
        if crate::api::day_summary::day_has_enough_to_segment(pool, today - Duration::days(n)).await? {
            enough += 1;
            if enough >= READY_DAYS {
                break;
            }
        }
    }
    let db = crate::database::Database::from_pool(pool.clone());
    let health = crate::api::stream_health::stream_health(&db).await?;
    let sources = SOURCES
        .iter()
        // A source counts once something of it has arrived: a stream that
        // is connected and still empty has given the server nothing to read.
        .filter(|(_, streams)| health.iter().any(|h| h.connected && h.total > 0 && streams.contains(&h.name.as_str())))
        .map(|(id, _)| *id)
        .collect();
    Ok(Readiness { enough_days: enough >= READY_DAYS, sources })
}

pub async fn readiness_handler(State(state): State<AppState>) -> Response {
    readiness(state.db.pool()).await.map(Json).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_empty_server_is_not_ready_and_names_no_source(pool: PgPool) {
        let r = readiness(&pool).await.unwrap();
        assert_eq!(r, Readiness { enough_days: false, sources: vec![] });
    }

    #[test]
    fn every_wall_source_is_here_with_the_bank() {
        let ids: Vec<&str> = SOURCES.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ["messages", "calendar", "health", "places", "browser", "mail", "photos", "bank"]);
    }
}
