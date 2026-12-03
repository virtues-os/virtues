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
}
