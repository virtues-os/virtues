//! The week of projects: for each project not archived and each day of a week, the
//! minutes spent and the minutes ahead, and each day's recorded time that is
//! in no project. The Projects door draws it as dots, one per fifteen minutes.
//!
//! It counts only what needs no model to place:
//!
//! - A record with a start and an end (a calendar event, a workout, any
//!   `data_*` row with `started_at` and `ended_at`) that the owner added to the
//!   project. The part before now is spent; the part after is ahead.
//! - The project's own tasks. A task counts for the time it takes, or one dot
//!   when it has none: an open
//!   task with a date is ahead on that day (or today, once its day has
//!   passed, since it is still to do), and a task finished that week is spent
//!   on the day it was finished. A task counts only in its home.
//! - Time spent in the app on the project's tabs (`app_project_time`), merged
//!   per project so two devices at once count once. The app sends these spans
//!   through [`record_time`].
//! - A calendar event in no project is recorded time in no project, on the days
//!   before now.
//!
//! A span of twelve hours or more is left out, because an all-day or
//! multi-day event says when something was, not how long it took.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::api::day_summary::day_bounds;
use crate::error::{Error, Result};

/// Minutes in one dot, and what a task with no time of its own counts as.
pub const DOT_MINUTES: i64 = 15;

/// Longer than this, a span is not time spent.
const LONGEST_SPAN_HOURS: i64 = 12;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WeekDay {
    pub date: NaiveDate,
    pub done_minutes: i64,
    pub ahead_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectWeek {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    pub days: Vec<WeekDay>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Week {
    pub start: NaiveDate,
    pub today: NaiveDate,
    #[serde(rename = "threads")]
    pub projects: Vec<ProjectWeek>,
    /// Recorded minutes in no project, one per day.
    pub unfiled_minutes: Vec<i64>,
}

/// The seven days from `start`, in the box's home timezone.
pub async fn week(pool: &PgPool, start: NaiveDate) -> Result<Week> {
    week_at(pool, start, Utc::now()).await
}

pub async fn week_at(pool: &PgPool, start: NaiveDate, now: DateTime<Utc>) -> Result<Week> {
    let zone = crate::timezone::home_timezone_or_utc(pool, start).await;
    let days: Vec<NaiveDate> = (0..7).map(|i| start + Duration::days(i)).collect();
    let bounds: Vec<(DateTime<Utc>, DateTime<Utc>)> = days.iter().map(|d| day_bounds(*d, Some(&zone))).collect();
    let today = zone
        .parse::<chrono_tz::Tz>()
        .map(|tz| now.with_timezone(&tz).date_naive())
        .unwrap_or_else(|_| now.date_naive());
    let (week_start, week_end) = (bounds[0].0, bounds[6].1);

    let projects: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, name, icon, accent_color FROM app_projects
         WHERE deleted_at IS NULL AND archived_at IS NULL
         ORDER BY sort_order ASC, updated_at DESC",
    )
    .fetch_all(pool)
    .await?;
    let ids: Vec<String> = projects.iter().map(|t| t.0.clone()).collect();
    let mut tally: HashMap<String, Vec<WeekDay>> = ids
        .iter()
        .map(|id| (id.clone(), days.iter().map(|d| WeekDay { date: *d, ..Default::default() }).collect()))
        .collect();

    // Records with a span, added to a project by hand.
    for (project_id, started, ended) in filed_spans(pool, &ids, week_start, week_end).await? {
        if let Some(row) = tally.get_mut(&project_id) {
            add_span(row, &bounds, started, ended, now);
        }
    }

    // Each project's own tasks: the time each takes, or one dot when it has none.
    let tasks: Vec<(String, Option<NaiveDate>, Option<DateTime<Utc>>, String, Option<i32>)> = sqlx::query_as(
        "SELECT project_id, due_on, closed_at, status, duration_minutes FROM app_tasks
         WHERE project_id = ANY($1)
           AND ((status IN ('open', 'active') AND due_on IS NOT NULL)
                OR (status = 'done' AND closed_at >= $2 AND closed_at < $3))",
    )
    .bind(&ids)
    .bind(week_start)
    .bind(week_end)
    .fetch_all(pool)
    .await?;
    for (project_id, due_on, closed_at, status, duration) in tasks {
        let Some(row) = tally.get_mut(&project_id) else { continue };
        let minutes = duration.map_or(DOT_MINUTES, i64::from);
        if status == "done" {
            if let Some(i) = closed_at.and_then(|at| bounds.iter().position(|(s, e)| at >= *s && at < *e)) {
                row[i].done_minutes += minutes;
            }
        } else if let Some(due) = due_on {
            let day = due.max(today);
            if let Some(i) = days.iter().position(|d| *d == day) {
                row[i].ahead_minutes += minutes;
            }
        }
    }

    // Time in the app on the project's tabs, merged so overlapping spans from
    // two devices count once.
    let app_spans: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT project_id, started_at, ended_at FROM app_project_time
         WHERE project_id = ANY($1) AND started_at < $3 AND ended_at > $2
         ORDER BY project_id, started_at",
    )
    .bind(&ids)
    .bind(week_start)
    .bind(week_end)
    .fetch_all(pool)
    .await?;
    let mut by_project: HashMap<String, Vec<(DateTime<Utc>, DateTime<Utc>)>> = HashMap::new();
    for (project, started, ended) in app_spans {
        by_project.entry(project).or_default().push((started, ended));
    }
    for (project, spans) in by_project {
        let Some(row) = tally.get_mut(&project) else { continue };
        for (started, ended) in merge_spans(spans) {
            add_span(row, &bounds, started, ended, now);
        }
    }

    // Calendar time in no project, before now.
    let unfiled_spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT e.started_at, e.ended_at FROM data_calendar_event e
         WHERE e.started_at < $2 AND e.ended_at > $1 AND NOT e.is_all_day
           AND NOT EXISTS (
               SELECT 1 FROM app_project_items i
               JOIN app_projects t ON t.id = i.project_id AND t.deleted_at IS NULL
               WHERE i.url = '/record/calendar_event/' || e.id
           )",
    )
    .bind(week_start)
    .bind(week_end)
    .fetch_all(pool)
    .await?;
    let mut unfiled: Vec<WeekDay> = days.iter().map(|d| WeekDay { date: *d, ..Default::default() }).collect();
    for (started, ended) in unfiled_spans {
        add_span(&mut unfiled, &bounds, started, ended, now);
    }

    Ok(Week {
        start,
        today,
        projects: projects
            .into_iter()
            .map(|(id, name, icon, accent_color)| ProjectWeek {
                days: tally.remove(&id).unwrap_or_default(),
                id,
                name,
                icon,
                accent_color,
            })
            .collect(),
        unfiled_minutes: unfiled.into_iter().map(|d| d.done_minutes).collect(),
    })
}

/// Spans sorted by start, joined where they overlap or touch.
fn merge_spans(mut spans: Vec<(DateTime<Utc>, DateTime<Utc>)>) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    spans.sort_by_key(|s| s.0);
    let mut out: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
    for (started, ended) in spans {
        match out.last_mut() {
            Some(last) if started <= last.1 => last.1 = last.1.max(ended),
            _ => out.push((started, ended)),
        }
    }
    out
}

/// One span of time spent in the app on a project's tabs.
#[derive(Debug, Clone, Deserialize)]
pub struct TimeSpan {
    pub project_id: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
}

/// What a device sends: the spans it counted since it last sent.
#[derive(Debug, Clone, Deserialize)]
pub struct RecordTimeRequest {
    pub device_id: String,
    pub spans: Vec<TimeSpan>,
}

/// The most spans one request may carry.
const MAX_SPANS: usize = 500;

/// Store spans of time spent in the app on projects. A span that ends before
/// it starts, lasts twelve hours or more, ends in the future, or names a
/// project that is gone is left out. Sending the same span twice stores it
/// once. Returns how many were stored.
pub async fn record_time(pool: &PgPool, req: RecordTimeRequest) -> Result<u64> {
    let device = req.device_id.trim();
    if device.is_empty() {
        return Err(Error::InvalidInput("device_id is required".into()));
    }
    if req.spans.len() > MAX_SPANS {
        return Err(Error::InvalidInput(format!("At most {MAX_SPANS} spans at a time")));
    }
    let latest = Utc::now() + Duration::minutes(5);
    let mut stored = 0;
    for span in req.spans {
        if span.ended_at <= span.started_at
            || span.ended_at - span.started_at >= Duration::hours(LONGEST_SPAN_HOURS)
            || span.ended_at > latest
        {
            continue;
        }
        let done = sqlx::query(
            "INSERT INTO app_project_time (project_id, device_id, started_at, ended_at)
             SELECT $1, $2, $3, $4 WHERE EXISTS (SELECT 1 FROM app_projects WHERE id = $1 AND deleted_at IS NULL)
             ON CONFLICT (project_id, device_id, started_at) DO UPDATE SET ended_at = GREATEST(app_project_time.ended_at, EXCLUDED.ended_at)",
        )
        .bind(&span.project_id)
        .bind(device)
        .bind(span.started_at)
        .bind(span.ended_at)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to store time spent: {e}")))?;
        stored += done.rows_affected();
    }
    Ok(stored)
}

/// Split a span over the days it touches: before `now` is spent, after is
/// ahead.
fn add_span(
    row: &mut [WeekDay],
    bounds: &[(DateTime<Utc>, DateTime<Utc>)],
    started: DateTime<Utc>,
    ended: DateTime<Utc>,
    now: DateTime<Utc>,
) {
    if ended <= started || ended - started >= Duration::hours(LONGEST_SPAN_HOURS) {
        return;
    }
    for (i, (day_start, day_end)) in bounds.iter().enumerate() {
        let (from, to) = (started.max(*day_start), ended.min(*day_end));
        if to <= from {
            continue;
        }
        let split = now.clamp(from, to);
        row[i].done_minutes += (split - from).num_minutes();
        row[i].ahead_minutes += (to - split).num_minutes();
    }
}

/// `(project, started_at, ended_at)` for every record with a span that is in
/// one of `projects` and touches the window. Only tables with both columns
/// are read.
async fn filed_spans(
    pool: &PgPool,
    projects: &[String],
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<(String, DateTime<Utc>, DateTime<Utc>)>> {
    let items: Vec<(String, String)> = sqlx::query_as(
        "SELECT project_id, url FROM app_project_items WHERE project_id = ANY($1) AND url LIKE '/record/%'",
    )
    .bind(projects)
    .fetch_all(pool)
    .await?;
    let mut by_table: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (project_id, url) in items {
        if let Some((table, id)) = crate::api::record_refs::record_table(&url) {
            by_table.entry(table).or_default().push((project_id, id));
        }
    }

    let mut out = Vec::new();
    for (table, members) in by_table {
        let columns = crate::api::record_refs::columns_of(pool, &table).await?;
        if !columns.contains("started_at") || !columns.contains("ended_at") {
            continue;
        }
        let record_ids: Vec<String> = members.iter().map(|(_, id)| id.clone()).collect();
        // `table` is `data_` plus a checked name (`record_table`), and
        // information_schema found it above.
        let rows: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(&format!(
            "SELECT id, started_at, ended_at FROM {table}
             WHERE id = ANY($1) AND started_at < $3 AND ended_at > $2"
        ))
        .bind(&record_ids)
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to read spans from {table}: {e}")))?;
        let span_of: HashMap<String, (DateTime<Utc>, DateTime<Utc>)> =
            rows.into_iter().map(|(id, s, e)| (id, (s, e))).collect();
        for (project_id, id) in members {
            if let Some((s, e)) = span_of.get(&id) {
                out.push((project_id, *s, *e));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tasks::{create_tasks, update_task, NewTask, Origin, Status, TaskPatch, Writer};

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    /// Time in the app counts as spent, and two devices on the project at once
    /// count once. A span that ends before it starts is left out.
    #[sqlx::test(migrations = "./migrations")]
    async fn time_in_the_app_counts_once(pool: PgPool) {
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('nb_tide', 'Read about tides')")
            .execute(&pool)
            .await
            .unwrap();
        let span = |from: &str, to: &str| TimeSpan { project_id: "nb_tide".into(), started_at: at(from), ended_at: at(to) };
        let first = RecordTimeRequest {
            device_id: "mac".into(),
            spans: vec![span("2026-01-06T10:00:00Z", "2026-01-06T10:30:00Z"), span("2026-01-06T11:00:00Z", "2026-01-06T10:00:00Z")],
        };
        assert_eq!(record_time(&pool, first).await.unwrap(), 1);
        let second = RecordTimeRequest { device_id: "phone".into(), spans: vec![span("2026-01-06T10:15:00Z", "2026-01-06T10:45:00Z")] };
        assert_eq!(record_time(&pool, second).await.unwrap(), 1);

        let start = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let w = week_at(&pool, start, at("2026-01-07T12:00:00Z")).await.unwrap();
        let tide = &w.projects.iter().find(|t| t.id == "nb_tide").unwrap().days;
        assert_eq!(tide[1].done_minutes, 45, "10:00 to 10:45 on Tuesday, counted once");
    }

    async fn event(pool: &PgPool, id: &str, start: &str, end: &str) {
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider)
             VALUES ($1, 'Event', $2, $3, 'stream_' || $1, 'google_calendar', 'google')",
        )
        .bind(id)
        .bind(at(start))
        .bind(at(end))
        .execute(pool)
        .await
        .unwrap();
    }

    /// A filed event splits at now into spent and ahead, a dated task is a
    /// dot ahead, a finished one a dot spent, a past open task waits on
    /// today, and an unfiled event is time in no project. Archived projects
    /// stay out, and so does an all-day span.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_week_counts_filed_time_and_tasks(pool: PgPool) {
        sqlx::query(
            "INSERT INTO app_projects (id, name, archived_at)
             VALUES ('nb_hall', 'Repaint the hallway', NULL), ('nb_later', 'Learn to bake', '2026-01-02T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        // Monday 2030-01-07 to Sunday 2030-01-13, UTC. Now is Wednesday at noon.
        let start = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();
        let now = at("2030-01-09T12:00:00Z");

        event(&pool, "ev_paint", "2030-01-09T11:00:00Z", "2030-01-09T13:00:00Z").await;
        event(&pool, "ev_lunch", "2030-01-08T12:00:00Z", "2030-01-08T13:00:00Z").await;
        event(&pool, "ev_trip", "2030-01-10T00:00:00Z", "2030-01-11T00:00:00Z").await;
        for url in ["/record/calendar_event/ev_paint", "/record/calendar_event/ev_trip"] {
            sqlx::query("INSERT INTO app_project_items (project_id, url) VALUES ('nb_hall', $1)")
                .bind(url)
                .execute(&pool)
                .await
                .unwrap();
        }

        let task = |title: &str, due: Option<&str>| NewTask {
            title: title.into(),
            project_id: Some("nb_hall".into()),
            due_on: due.map(|d| d.parse().unwrap()),
            ..Default::default()
        };
        let made = create_tasks(
            &pool,
            vec![
                NewTask { duration_minutes: Some(40), ..task("Buy tape", Some("2030-01-11")) },
                task("Pick a color", Some("2030-01-07")),
                task("Sand", None),
            ],
            Origin::Owner,
            &Writer::owner(),
        )
        .await
        .unwrap();
        update_task(&pool, &made[2].id, TaskPatch { status: Some(Status::Done), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        sqlx::query("UPDATE app_tasks SET closed_at = '2030-01-08T10:00:00Z' WHERE id = $1")
            .bind(&made[2].id)
            .execute(&pool)
            .await
            .unwrap();

        let week = week_at(&pool, start, now).await.unwrap();
        assert_eq!(week.projects.len(), 1, "an archived project is not in the week");
        let hall = &week.projects[0].days;
        // The filed event: an hour before noon spent, an hour after ahead.
        assert_eq!((hall[2].done_minutes, hall[2].ahead_minutes - DOT_MINUTES), (60, 60));
        // "Pick a color" was due Monday and is still open, so it waits on today.
        assert_eq!(hall[2].ahead_minutes, 60 + DOT_MINUTES);
        assert_eq!(hall[4].ahead_minutes, 40, "Buy tape takes forty minutes, on Friday");
        assert_eq!(hall[3], WeekDay { date: start + Duration::days(3), ..Default::default() }, "an all-day span is left out");
        assert_eq!(hall[1].done_minutes, DOT_MINUTES, "Sand was finished on Tuesday");
        assert_eq!(hall.iter().map(|d| d.done_minutes).sum::<i64>(), 60 + DOT_MINUTES);
        assert_eq!(week.unfiled_minutes[1], 60, "lunch is time in no project");
        assert_eq!(week.today, NaiveDate::from_ymd_opt(2030, 1, 9).unwrap());
    }

    #[test]
    fn a_span_splits_over_midnight() {
        let bounds = vec![
            (at("2030-01-07T00:00:00Z"), at("2030-01-08T00:00:00Z")),
            (at("2030-01-08T00:00:00Z"), at("2030-01-09T00:00:00Z")),
        ];
        let mut row = vec![WeekDay::default(), WeekDay::default()];
        add_span(&mut row, &bounds, at("2030-01-07T23:00:00Z"), at("2030-01-08T01:00:00Z"), at("2030-01-08T00:30:00Z"));
        assert_eq!((row[0].done_minutes, row[0].ahead_minutes), (60, 0));
        assert_eq!((row[1].done_minutes, row[1].ahead_minutes), (30, 30));
    }
}
