//! The morning card: yesterday's day page and today's calendar, in one read.
//!
//! The Mac app shows the card in the corner of the screen once a morning
//! (apps/web/src-tauri/src/morning_card.rs), and the card's page draws it
//! (apps/web/src/routes/(card)/morning-card). The app asks this first, so it opens
//! no window on a morning with nothing to show.

use std::collections::HashMap;

use axum::{extract::State, response::Response, routing::get, Router};
use chrono::{Duration, NaiveDate};
use serde::Serialize;
use sqlx::PgPool;

use super::api_response;
use crate::api::calendar::{entries_on, CalendarEntry};
use crate::api::sky::DayClock;
use crate::api::timeline::{calendar_between, CalendarEvent};
use crate::api::{day_memory, day_picture, wiki};
use crate::error::Result;
use crate::server::AppState;

/// The key in the assistant profile's `ui_preferences` that turns the card off.
const PREFERENCE_KEY: &str = "morning_card";

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/morning", get(morning_handler))
}

async fn morning_handler(State(state): State<AppState>) -> Response {
    api_response(morning(state.db.pool()).await)
}

#[derive(Debug, Serialize)]
pub struct Morning {
    /// False once you turn the card off on This Mac.
    pub enabled: bool,
    /// Yesterday, once its page is written. `None` before then, and for a day
    /// with no page: the card then waits, and skips a day that never gets one.
    pub yesterday: Option<Yesterday>,
    pub today: Today,
}

#[derive(Debug, Serialize)]
pub struct Yesterday {
    pub date: NaiveDate,
    /// The day page, as the app routes to it.
    pub route: String,
    /// The cover's image, when the page has one.
    pub cover: Option<String>,
    /// What the cover shows: the first half of its caption, "subject / note".
    pub subject: Option<String>,
    /// The page's Abstract, as plain words.
    pub summary: String,
    /// Places named for the first time that day.
    pub new_places: Vec<String>,
    /// People who wrote to you for the first time that day.
    pub new_people: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Today {
    pub date: NaiveDate,
    /// The zone the hours are on, so the card can place now among them.
    pub zone: String,
    /// Every entry still on, all-day ones first.
    pub events: Vec<CalendarEntry>,
    /// Open tasks due today or planned for today. Overdue ones are left out.
    pub tasks: i64,
}

pub async fn morning(pool: &PgPool) -> Result<Morning> {
    let today = crate::timezone::home_today(pool).await;
    Ok(Morning {
        enabled: enabled(pool).await?,
        yesterday: yesterday(pool, today - Duration::days(1)).await?,
        today: today_of(pool, today).await?,
    })
}

/// Unset is on: only "off" turns the card off.
async fn enabled(pool: &PgPool) -> Result<bool> {
    let value: Option<String> = sqlx::query_scalar("SELECT ui_preferences->>$1 FROM app_assistant_profile LIMIT 1")
        .bind(PREFERENCE_KEY)
        .fetch_optional(pool)
        .await?
        .flatten();
    Ok(!value.is_some_and(|v| v.trim().eq_ignore_ascii_case("off")))
}

async fn yesterday(pool: &PgPool, date: NaiveDate) -> Result<Option<Yesterday>> {
    // The view has no text for a page that was removed.
    let page: Option<Option<String>> = sqlx::query_scalar("SELECT prose FROM wiki_day_prose WHERE date = $1")
        .bind(date)
        .fetch_optional(pool)
        .await?;
    let Some(page) = page.flatten() else { return Ok(None) };
    let summary = day_memory::plain(day_memory::abstract_of(&page));
    if summary.is_empty() {
        return Ok(None);
    }
    let firsts = wiki::day_firsts(pool, date).await?;
    Ok(Some(Yesterday {
        date,
        route: format!("/day/day_{date}"),
        cover: day_picture::cover_src(&page),
        subject: day_picture::cover_caption(&page)
            .and_then(|c| c.split(" / ").next().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty()),
        summary,
        new_places: firsts.places.into_iter().filter_map(|p| p.name).collect(),
        new_people: firsts.people.into_iter().map(|p| p.name).collect(),
    }))
}

async fn today_of(pool: &PgPool, date: NaiveDate) -> Result<Today> {
    let zone = crate::timezone::day_timezone(pool, date).await?;
    let clock = DayClock::new(date, &zone);
    // A day either side, so an all-day entry stored at UTC midnight is read
    // whatever the zone; `entries_on` decides which day it belongs to.
    let events: Vec<CalendarEvent> = calendar_between(pool, clock.start - Duration::days(1), clock.end + Duration::days(1))
        .await?
        .into_iter()
        .filter(CalendarEvent::is_kept)
        .collect();
    let tasks: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM app_tasks \
         WHERE status IN ('open', 'active') \
           AND (due_on = $1 OR (planned_at >= $2 AND planned_at < $3))",
    )
    .bind(date)
    .bind(clock.start)
    .bind(clock.end)
    .fetch_one(pool)
    .await?;
    Ok(Today { date, events: entries_on(&clock, &events, &HashMap::new()), zone, tasks })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn profile(pool: &PgPool, prefs: &str) {
        sqlx::query("UPDATE app_assistant_profile SET ui_preferences = $1::jsonb")
            .bind(prefs)
            .execute(pool)
            .await
            .unwrap();
    }

    /// The card is on until you turn it off, and only "off" turns it off.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_card_is_on_unless_turned_off(pool: PgPool) {
        assert!(enabled(&pool).await.unwrap());
        profile(&pool, r#"{"morning_card": "off"}"#).await;
        assert!(!enabled(&pool).await.unwrap());
        profile(&pool, r#"{"morning_card": "on"}"#).await;
        assert!(enabled(&pool).await.unwrap());
    }

    /// The whole card reads on a server with nothing in it yet.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_empty_server_has_an_empty_card(pool: PgPool) {
        let card = morning(&pool).await.unwrap();
        assert!(card.enabled);
        assert!(card.yesterday.is_none());
        assert!(card.today.events.is_empty());
        assert_eq!(card.today.tasks, 0);
    }

    /// A day with no page has nothing for the card, so the Mac waits.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_day_with_no_page_is_none(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        assert!(yesterday(&pool, date).await.unwrap().is_none());
    }
}
