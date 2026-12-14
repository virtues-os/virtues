//! Your calendar for one week, every entry that is still on, as the Inbox's
//! Calendar draws it.
//!
//! The chat sky (`sky.rs`) reads the same table, but it shows at most three
//! entries still to come and leaves all-day ones out, because it only
//! decorates a new chat. A calendar has to show all of them.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};
use serde::Serialize;
use sqlx::{PgPool, Row};

use super::sky::{week_monday, DayClock};
use super::timeline::{calendar_between, CalendarEvent};
use crate::error::Result;

/// Instances removed per transaction.
const TRIM_BATCH: i64 = 1_000;

/// Remove the stored instances of repeating events that start after the
/// series horizon (`virtues_helpers::calendar`), with their search index rows
/// and their links. Returns how many went.
///
/// No tombstone is written (`api::deletions` writes one so that a sync cannot
/// bring a record back): each instance is stored again once it is near.
pub async fn trim_series(pool: &PgPool) -> Result<u64> {
    let horizon = virtues_helpers::calendar::series_horizon(chrono::Utc::now());
    let mut removed = 0;
    loop {
        let mut tx = pool.begin().await?;
        let ids: Vec<String> = sqlx::query_scalar(
            "DELETE FROM data_calendar_event WHERE id IN (                  SELECT id FROM data_calendar_event                  WHERE series_id IS NOT NULL AND started_at > $1 LIMIT $2)              RETURNING id",
        )
        .bind(horizon)
        .bind(TRIM_BATCH)
        .fetch_all(&mut *tx)
        .await?;
        if ids.is_empty() {
            return Ok(removed);
        }
        crate::search::evict::evict_records(&mut tx, &["calendar_event"], &ids).await?;
        sqlx::query("DELETE FROM wiki_refs WHERE source_table = 'data_calendar_event' AND source_id = ANY($1)")
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        removed += ids.len() as u64;
    }
}

/// Name the series of the phone's repeating events. The phone sends each
/// instance with the event's EventKit identifier and its start, joined by an
/// underscore, and does not say whether the event repeats. So an event is in
/// a series when another stored event has the same identifier.
pub async fn mark_ios_series(pool: &PgPool) -> Result<u64> {
    let marked = sqlx::query(
        "WITH repeating AS (              SELECT regexp_replace(external_id, '_[^_]*$', '') AS base              FROM data_calendar_event              WHERE source_table = $1 AND external_id IS NOT NULL              GROUP BY 1 HAVING count(*) > 1)          UPDATE data_calendar_event e SET series_id = 'ios:' || r.base          FROM repeating r          WHERE e.source_table = $1 AND e.series_id IS NULL            AND regexp_replace(e.external_id, '_[^_]*$', '') = r.base",
    )
    .bind(virtues_helpers::ios::EVENTKIT_STREAM_TABLE)
    .execute(pool)
    .await?;
    Ok(marked.rows_affected())
}

/// The Monday-to-Sunday week holding a day.
#[derive(Debug, Serialize)]
pub struct CalendarWeek {
    /// The Monday.
    pub start: NaiveDate,
    pub days: Vec<CalendarDay>,
}

/// One local day: the zone it was lived in and the entries on it.
#[derive(Debug, Serialize)]
pub struct CalendarDay {
    pub date: NaiveDate,
    pub zone: String,
    /// All-day entries first, then by start.
    pub events: Vec<CalendarEntry>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CalendarEntry {
    pub id: String,
    pub title: String,
    /// Hours since the day's local midnight, cut to the day, so an entry that
    /// runs past midnight shows on both days. An all-day entry is 0 to 24.
    pub start_hour: f64,
    pub end_hour: f64,
    pub is_all_day: bool,
    pub calendar_name: Option<String>,
    pub location_name: Option<String>,
    /// The record it opens.
    pub url: String,
    /// The project it is filed in: the entry itself, or else one of the people
    /// on it. With several, the first in your project order.
    pub project_id: Option<String>,
}

/// Every entry still on in the week holding `date`, by local day.
pub async fn get_week(pool: &PgPool, date: NaiveDate) -> Result<CalendarWeek> {
    let start = week_monday(date);
    let mut days: Vec<(DayClock, String)> = Vec::with_capacity(7);
    for i in 0..7 {
        let d = start + Duration::days(i);
        let zone = crate::timezone::day_timezone(pool, d).await?;
        days.push((DayClock::new(d, &zone), zone));
    }
    // A day either side, so an all-day entry stored at UTC midnight is read
    // whatever the zone; `entries_on` decides which day it belongs to.
    let from = days[0].0.start - Duration::days(1);
    let to = days[6].0.end + Duration::days(1);
    let events: Vec<CalendarEvent> = calendar_between(pool, from, to).await?.into_iter().filter(CalendarEvent::is_kept).collect();
    let ids: Vec<String> = events.iter().map(|e| e.id.clone()).collect();
    let projects = projects_of(pool, &ids).await?;
    Ok(CalendarWeek {
        start,
        days: days
            .into_iter()
            .map(|(clock, zone)| CalendarDay { date: clock.date, events: entries_on(&clock, &events, &projects), zone })
            .collect(),
    })
}

/// The entries on one local day, with their hours on its clock.
pub fn entries_on(clock: &DayClock, events: &[CalendarEvent], projects: &HashMap<String, String>) -> Vec<CalendarEntry> {
    let mut out: Vec<CalendarEntry> = events
        .iter()
        .filter_map(|e| {
            let (start_hour, end_hour) = if e.is_all_day {
                let (first, n) = all_day_dates(e);
                if clock.date < first || clock.date >= first + Duration::days(n) {
                    return None;
                }
                (0.0, 24.0)
            } else if e.ended_at > e.started_at {
                if e.started_at >= clock.end || e.ended_at <= clock.start {
                    return None;
                }
                (clock.hours(e.started_at.max(clock.start)), clock.hours(e.ended_at.min(clock.end)))
            } else {
                // An entry with no length is a moment on the day it starts.
                if e.started_at < clock.start || e.started_at >= clock.end {
                    return None;
                }
                let h = clock.hours(e.started_at);
                (h, h)
            };
            Some(CalendarEntry {
                id: e.id.clone(),
                title: e.title.clone(),
                start_hour,
                end_hour,
                is_all_day: e.is_all_day,
                calendar_name: e.calendar_name.clone(),
                location_name: e.location_name.clone(),
                url: format!("/record/calendar_event/{}", e.id),
                project_id: projects.get(&e.id).cloned(),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.is_all_day
            .cmp(&a.is_all_day)
            .then(a.start_hour.total_cmp(&b.start_hour))
            .then(a.title.cmp(&b.title))
    });
    out
}

/// An all-day entry's first date and how many days it covers. Sources store
/// its days as midnights in UTC (Google, Outlook) or in the device's own zone
/// (EventKit). Half a day past the start falls inside the first date either
/// way, for any zone within twelve hours of UTC.
fn all_day_dates(e: &CalendarEvent) -> (NaiveDate, i64) {
    let first = (e.started_at + Duration::hours(12)).date_naive();
    let days = ((e.ended_at - e.started_at).num_minutes() as f64 / 1440.0).round().max(1.0) as i64;
    (first, days)
}

/// The project each entry is filed in, by entry id: the entry's own record
/// first, then a person on it (you left out), the first in project order.
async fn projects_of(pool: &PgPool, ids: &[String]) -> Result<HashMap<String, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT x.event_id, i.project_id FROM ( \
             SELECT id AS event_id, '/record/calendar_event/' || id AS url, 0 AS rank FROM unnest($1::text[]) AS id \
             UNION ALL \
             SELECT r.source_id, '/person/' || r.entity_id, 1 FROM wiki_refs r \
             WHERE r.source_table = 'data_calendar_event' AND r.entity_type = 'person' AND r.source_id = ANY($1) \
               AND r.entity_id IS DISTINCT FROM (SELECT self_person_id FROM app_user_profile LIMIT 1) \
         ) x \
         JOIN (SELECT project_id, url FROM app_project_items \
               UNION ALL SELECT project_id, url FROM wiki_project_records) i ON i.url = x.url \
         JOIN app_projects t ON t.id = i.project_id AND t.deleted_at IS NULL AND t.archived_at IS NULL \
         ORDER BY x.event_id, x.rank, t.sort_order, t.id",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::new();
    for r in rows {
        out.entry(r.try_get::<String, _>("event_id")?).or_insert(r.try_get::<String, _>("project_id")?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, TimeZone, Utc};

    fn event(id: &str, from: DateTime<Utc>, to: DateTime<Utc>, all_day: bool) -> CalendarEvent {
        CalendarEvent {
            id: id.into(),
            title: id.into(),
            started_at: from,
            ended_at: to,
            is_all_day: all_day,
            calendar_name: None,
            location_name: None,
            status: None,
            response_status: None,
        }
    }
    fn utc(d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 3, d, h, 0, 0).unwrap()
    }
    fn day(d: u32, zone: &str) -> DayClock {
        DayClock::new(NaiveDate::from_ymd_opt(2026, 3, d).unwrap(), zone)
    }
    fn ids(es: &[CalendarEntry]) -> Vec<&str> {
        es.iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn keeps_every_entry_still_to_come() {
        let es: Vec<_> = (0..6).map(|i| event(&format!("e{i}"), utc(10, 14 + i), utc(10, 15 + i), false)).collect();
        assert_eq!(entries_on(&day(10, "UTC"), &es, &HashMap::new()).len(), 6);
    }

    #[test]
    fn all_day_lands_on_its_date_in_any_zone() {
        // Google and Outlook store the date's UTC midnight.
        let google = [event("g", utc(10, 0), utc(11, 0), true)];
        for zone in ["America/Los_Angeles", "UTC", "Australia/Sydney"] {
            assert_eq!(ids(&entries_on(&day(10, zone), &google, &HashMap::new())), ["g"], "{zone}");
            assert!(entries_on(&day(9, zone), &google, &HashMap::new()).is_empty(), "{zone}");
            assert!(entries_on(&day(11, zone), &google, &HashMap::new()).is_empty(), "{zone}");
        }
        // EventKit stores the device's local midnight: in Sydney (UTC+11 in
        // March) the 10th starts at 13:00 UTC on the 9th.
        let sydney = [event("k", utc(9, 13), utc(10, 13), true)];
        assert_eq!(ids(&entries_on(&day(10, "Australia/Sydney"), &sydney, &HashMap::new())), ["k"]);
        assert!(entries_on(&day(9, "Australia/Sydney"), &sydney, &HashMap::new()).is_empty());
    }

    #[test]
    fn all_day_spans_its_days_and_sorts_first() {
        let es = [event("t", utc(10, 9), utc(10, 10), false), event("trip", utc(9, 0), utc(12, 0), true)];
        let on = entries_on(&day(10, "UTC"), &es, &HashMap::new());
        assert_eq!(ids(&on), ["trip", "t"]);
        assert_eq!((on[0].start_hour, on[0].end_hour), (0.0, 24.0));
        assert!(entries_on(&day(12, "UTC"), &es, &HashMap::new()).is_empty());
    }

    #[test]
    fn past_midnight_shows_on_both_days() {
        let es = [event("late", utc(10, 22), utc(11, 2), false)];
        let a = entries_on(&day(10, "UTC"), &es, &HashMap::new());
        let b = entries_on(&day(11, "UTC"), &es, &HashMap::new());
        assert_eq!((a[0].start_hour, a[0].end_hour), (22.0, 24.0));
        assert_eq!((b[0].start_hour, b[0].end_hour), (0.0, 2.0));
    }

    #[test]
    fn carries_its_project() {
        let es = [event("e", utc(10, 9), utc(10, 10), false)];
        let projects = HashMap::from([("e".to_string(), "th1".to_string())]);
        assert_eq!(entries_on(&day(10, "UTC"), &es, &projects)[0].project_id.as_deref(), Some("th1"));
    }

    async fn stored(pool: &PgPool, id: &str, source_table: &str, external_id: &str, series: Option<&str>, starts: &str) {
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider, external_id, series_id) \
             VALUES ($1, 'Standup', now() + $5::interval, now() + $5::interval, $1, $2, 'test', $3, $4)",
        )
        .bind(id)
        .bind(source_table)
        .bind(external_id)
        .bind(series)
        .bind(starts)
        .execute(pool)
        .await
        .unwrap();
    }
    async fn event_ids(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar("SELECT id FROM data_calendar_event ORDER BY id").fetch_all(pool).await.unwrap()
    }

    /// The trim removes instances of a series beyond the horizon, with their
    /// index rows and links, and writes no tombstone, so the same instance
    /// can be stored again when it is near. Past instances, near ones and
    /// events that happen once stay.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn far_instances_of_a_series_are_trimmed_and_can_return(pool: PgPool) {
        stored(&pool, "ev_far", "google_calendar", "far", Some("cal:standup"), "400 days").await;
        stored(&pool, "ev_near", "google_calendar", "near", Some("cal:standup"), "7 days").await;
        stored(&pool, "ev_past", "google_calendar", "past", Some("cal:standup"), "-400 days").await;
        stored(&pool, "ev_wedding", "google_calendar", "wedding", None, "400 days").await;
        sqlx::query(
            "INSERT INTO search_embeddings (id, record_type, record_id, model, chunk_index, title) \
             VALUES ('calendar_event:ev_far:0', 'calendar_event', 'ev_far', 'test', 0, 'Standup')",
        )
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(trim_series(&pool).await.unwrap(), 1);
        assert_eq!(event_ids(&pool).await, ["ev_near", "ev_past", "ev_wedding"]);
        let indexed: i64 = sqlx::query_scalar("SELECT count(*) FROM search_embeddings").fetch_one(&pool).await.unwrap();
        assert_eq!(indexed, 0);
        assert_eq!(trim_series(&pool).await.unwrap(), 0);

        stored(&pool, "ev_far", "google_calendar", "far", Some("cal:standup"), "30 days").await;
        assert_eq!(event_ids(&pool).await.len(), 4, "a trimmed instance is stored again once it is near");
    }

    /// Phone events that share an EventKit identifier are one series. An
    /// event whose identifier no other event has is left as it is.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn phone_events_with_one_identifier_are_a_series(pool: PgPool) {
        let table = virtues_helpers::ios::EVENTKIT_STREAM_TABLE;
        stored(&pool, "a", table, "AB12:CD_34_2026-12-07T15:00:00Z", None, "4 days").await;
        stored(&pool, "b", table, "AB12:CD_34_2026-12-14T15:00:00Z", None, "11 days").await;
        stored(&pool, "c", table, "EF56_2027-05-01T18:00:00Z", None, "150 days").await;

        assert_eq!(mark_ios_series(&pool).await.unwrap(), 2);
        let series: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, series_id FROM data_calendar_event ORDER BY id").fetch_all(&pool).await.unwrap();
        let standup = Some("ios:AB12:CD_34".to_string());
        assert_eq!(series, [("a".to_string(), standup.clone()), ("b".to_string(), standup), ("c".to_string(), None)]);
        assert_eq!(mark_ios_series(&pool).await.unwrap(), 0);
    }
}
