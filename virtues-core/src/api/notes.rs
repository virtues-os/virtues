//! Notes: what your server noticed about your tasks and projects while you
//! can still act on it. The Projects door's Insights view lists them, a
//! project's or task's preview shows the ones about it, and home's notes line
//! shows them in turn.
//!
//! A note is worked out each time it is read, from the owner's tasks,
//! projects and calendar, so it leaves on its own once its condition clears
//! or its moment passes. Its key names the condition, so "Not now"
//! (`app_note_dismissals`) sets aside that condition only; a changed one is a
//! new note. "Fewer like this" (`app_note_mutes`) stops a kind of note for the
//! projects it names. What happened to a note is kept in `app_note_events` for
//! its page. Every rule here needs no model to find. The sentence is fixed
//! wording for now. The owner reads them as "insights", so that is the word
//! in every sentence they see.
//!
//! Reading writes nothing. When a note was raised is recorded by a loop
//! every few minutes (`spawn`), and by "Not now" and "Fewer like this" for a
//! note the loop has not seen yet.
//!
//! The rules:
//!
//! - Two calendar events in the coming week, filed in different projects,
//!   overlap.
//! - An open task in a project is due within the next three days, from
//!   tomorrow, and no calendar time is set aside for that project before the
//!   end of its day. On the day itself it is not raised: by then there is
//!   little time left to set aside, and a note on the day reads as an alarm.

use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Serialize;
use sqlx::PgPool;

use crate::api::day_summary::day_bounds;
use crate::error::Result;

/// How far ahead a clash is looked for.
const CLASH_DAYS: i64 = 7;
/// How soon a task's day has to be for a missing block of time to matter.
const UNPLANNED_DAYS: i64 = 3;
/// How often the loop records newly raised notes.
const RECORD_EVERY_SECS: u64 = 5 * 60;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Note {
    /// Stable while the condition holds.
    pub key: String,
    /// `clash` | `unplanned`.
    pub kind: &'static str,
    /// The note, in one sentence.
    pub text: String,
    /// The note in a few words, for a row in a list. The project and the time
    /// sit beside it there, so the title leaves them out.
    pub title: String,
    /// What it is about, as routes (`/project/…`, `/task/…`); the first is
    /// the one it is listed under.
    pub subjects: Vec<String>,
    /// The first subject's name, for the line under the sentence.
    pub about: String,
    /// When it matters, in words: "Saturday at 10:00 AM", "By Thursday".
    pub when: String,
    /// The one thing to do about it, and where that is.
    pub action: String,
    pub action_route: String,
    /// When its moment passes and it leaves on its own.
    pub until: DateTime<Utc>,
}

/// One note with what it rests on, for its page.
#[derive(Debug, Clone, Serialize)]
pub struct NoteDetail {
    #[serde(flatten)]
    pub note: Note,
    /// Set aside with "Not now". Its page still opens.
    pub is_dismissed: bool,
    /// The kind, in words: "A calendar clash".
    pub kind_label: &'static str,
    /// Why it was raised, in one sentence.
    pub why: String,
    /// How it was found.
    pub found_by: &'static str,
    /// The calendar entries it rests on.
    pub events: Vec<NoteEvent>,
    /// The task it is about, when it is about one.
    pub task: Option<NoteTask>,
    /// What acting on it would change, under a heading.
    pub remedy_title: &'static str,
    pub remedy: String,
    /// When your server first worked it out.
    pub raised_at: Option<DateTime<Utc>>,
    /// What happened to it, oldest first.
    pub history: Vec<NoteHistory>,
    /// "Fewer like this" is on for its kind and projects.
    pub is_muted: bool,
    /// The "Fewer like this" choice, in words.
    pub mute_label: String,
    /// The home time zone the sentences are written in (IANA), so the page
    /// shows the same times as its sentence wherever it is read.
    pub time_zone: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NoteHistory {
    /// `raised` | `set_aside` | `brought_back`.
    pub kind: String,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NoteEvent {
    pub id: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub project_id: String,
    pub project_name: String,
    pub project_icon: Option<String>,
    pub project_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct NoteTask {
    pub id: String,
    pub title: String,
    pub due_on: NaiveDate,
    pub project_id: String,
    pub project_name: String,
}

pub async fn notes(pool: &PgPool) -> Result<Vec<Note>> {
    notes_at(pool, Utc::now()).await
}

pub async fn notes_at(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Note>> {
    let seen = every_note(pool, now).await?;
    Ok(seen.notes.into_iter().filter(|n| !seen.dismissed.contains(&n.key) && !seen.muted.contains(&mute_scope(n))).collect())
}

/// The notes set aside with "Not now" whose condition still holds, so the
/// owner can find one again and bring it back.
pub async fn set_aside(pool: &PgPool) -> Result<Vec<Note>> {
    set_aside_at(pool, Utc::now()).await
}

pub async fn set_aside_at(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Note>> {
    let seen = every_note(pool, now).await?;
    Ok(seen.notes.into_iter().filter(|n| seen.dismissed.contains(&n.key) && !seen.muted.contains(&mute_scope(n))).collect())
}

/// Record when each note that holds now was first seen. Returns how many
/// were new.
pub async fn record_raised_at(pool: &PgPool, now: DateTime<Utc>) -> Result<u64> {
    let seen = every_note(pool, now).await?;
    let keys: Vec<&str> = seen.notes.iter().map(|n| n.key.as_str()).collect();
    raise(pool, &keys, now).await
}

async fn raise<'e, E: sqlx::PgExecutor<'e>>(executor: E, keys: &[&str], now: DateTime<Utc>) -> Result<u64> {
    let done = sqlx::query(
        "INSERT INTO app_note_events (key, kind, occurred_at)
         SELECT k, 'raised', $2 FROM unnest($1::text[]) AS k
         ON CONFLICT (key) WHERE kind = 'raised' DO NOTHING",
    )
    .bind(keys)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(done.rows_affected())
}

/// Records newly raised notes every few minutes, so their pages can say when
/// each was raised without a read writing anything.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(RECORD_EVERY_SECS));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            match record_raised_at(&pool, Utc::now()).await {
                Ok(0) => {}
                Ok(n) => tracing::debug!(n, "notes: recorded newly raised"),
                Err(e) => tracing::warn!(error = %e, "notes: recording raised notes failed"),
            }
        }
    });
}

/// Every note whose condition holds, with which are set aside and which
/// kinds are muted.
struct Seen {
    notes: Vec<Note>,
    dismissed: HashSet<String>,
    muted: HashSet<(String, String)>,
    tz: Option<chrono_tz::Tz>,
    zone: String,
}

async fn every_note(pool: &PgPool, now: DateTime<Utc>) -> Result<Seen> {
    let zone = crate::timezone::home_timezone_or_utc(pool, now.date_naive()).await;
    let tz = zone.parse::<chrono_tz::Tz>().ok();
    let today = tz.map(|tz| now.with_timezone(&tz).date_naive()).unwrap_or_else(|| now.date_naive());

    let mut notes = clashes(pool, now, tz).await?;
    notes.extend(unplanned(pool, now, today, &zone).await?);

    let dismissed: Vec<String> = sqlx::query_scalar("SELECT key FROM app_note_dismissals")
        .fetch_all(pool)
        .await?;
    let muted: Vec<(String, String)> = sqlx::query_as("SELECT rule, scope FROM app_note_mutes")
        .fetch_all(pool)
        .await?;
    // The page is told the zone the sentences were written in: the stored
    // one when it names a real zone, else UTC, as the sentences fell back.
    // absent-ok: `tz` is an Option read earlier, not a query result; no
    // stored zone means UTC.
    let zone = tz.map(|t| t.name().to_string()).unwrap_or_else(|| "UTC".into());
    Ok(Seen { notes, dismissed: dismissed.into_iter().collect(), muted: muted.into_iter().collect(), tz, zone })
}

/// The kind of note and the projects it names, which "Fewer like this" keys
/// on: a clash by its two projects in sorted order, a task with no time set
/// aside by its project.
fn mute_scope(note: &Note) -> (String, String) {
    let mut projects: Vec<&str> = note.subjects.iter().filter_map(|s| s.strip_prefix("/project/")).collect();
    projects.sort_unstable();
    (note.kind.to_string(), projects.join(":"))
}

async fn find(pool: &PgPool, key: &str, now: DateTime<Utc>) -> Result<(Note, Seen)> {
    let mut seen = every_note(pool, now).await?;
    let at = seen.notes.iter().position(|n| n.key == key).ok_or_else(|| {
        crate::error::Error::NotFound(
            "This insight has gone: what it was about has changed or its moment has passed.".into(),
        )
    })?;
    Ok((seen.notes.swap_remove(at), seen))
}

/// One note and what it rests on. A note whose condition has cleared is
/// gone, and says so.
pub async fn note(pool: &PgPool, key: &str) -> Result<NoteDetail> {
    note_at(pool, key, Utc::now()).await
}

pub async fn note_at(pool: &PgPool, key: &str, now: DateTime<Utc>) -> Result<NoteDetail> {
    let (note, seen) = find(pool, key, now).await?;
    let is_dismissed = seen.dismissed.contains(&note.key);
    let is_muted = seen.muted.contains(&mute_scope(&note));
    let history: Vec<NoteHistory> =
        sqlx::query_as("SELECT kind, occurred_at FROM app_note_events WHERE key = $1 ORDER BY id")
            .bind(key)
            .fetch_all(pool)
            .await?;
    let raised_at = history.iter().find(|h| h.kind == "raised").map(|h| h.occurred_at);
    let mut parts = note.key.split(':');
    // absent-ok: this splits the note's key, not a query result; an empty kind falls to the task rule.
    let kind = parts.next().unwrap_or_default();
    if kind == "clash" {
        let ids: Vec<String> = parts.map(str::to_string).collect();
        let events: Vec<NoteEvent> = sqlx::query_as(
            "SELECT DISTINCT ON (e.id) e.id, e.title, e.started_at, e.ended_at,
                    t.id AS project_id, t.name AS project_name, t.icon AS project_icon, t.accent_color AS project_color
             FROM data_calendar_event e
             JOIN wiki_project_records i ON i.source_table = 'data_calendar_event' AND i.source_id = e.id
             JOIN app_projects t ON t.id = i.project_id AND t.deleted_at IS NULL
             WHERE e.id = ANY($1)
             ORDER BY e.id, i.added_at",
        )
        .bind(&ids)
        .fetch_all(pool)
        .await?;
        let mut events = events;
        events.sort_by_key(|e| e.started_at);
        let remedy = match events.as_slice() {
            [first, second] => format!(
                "If {} started on {}, when {} ends, the two would no longer overlap and this insight would leave. \
                 Your server reads your calendar but doesn't change it, so make that change in your calendar app.",
                second.title,
                at_label(first.ended_at, seen.tz),
                first.title
            ),
            _ => "Move one of the two entries so they no longer overlap, and this insight leaves.".into(),
        };
        let mute_label = match events.as_slice() {
            [first, second] => format!(
                "Don't raise clashes between {} and {}",
                first.project_name, second.project_name
            ),
            _ => "Don't raise clashes between these two projects".into(),
        };
        return Ok(NoteDetail {
            why: "Two entries on your calendar overlap, and they belong to different projects.".into(),
            kind_label: "A calendar clash",
            found_by: "A rule that compares your calendar entries. The sentence is fixed wording.",
            note,
            is_dismissed,
            events,
            task: None,
            remedy_title: "If you move it",
            remedy,
            raised_at,
            history,
            is_muted,
            mute_label,
            time_zone: seen.zone.clone(),
        });
    }
    let task_id = parts.next().unwrap_or_default().to_string();
    let task: Option<NoteTask> = sqlx::query_as(
        "SELECT t.id, t.title, t.due_on, th.id AS project_id, th.name AS project_name
         FROM app_tasks t JOIN app_projects th ON th.id = t.project_id
         WHERE t.id = $1 AND t.due_on IS NOT NULL",
    )
    .bind(&task_id)
    .fetch_optional(pool)
    .await?;
    let project = task.as_ref().map_or("its project".to_string(), |t| t.project_name.clone());
    let why = format!("It is due soon, and nothing on your calendar is filed in {project} between now and then.");
    let remedy = format!(
        "Put time for {project} on your calendar before then and file it in that project, and this insight leaves."
    );
    Ok(NoteDetail {
        why,
        kind_label: "No time set aside",
        found_by: "A rule that compares a task's day with the calendar entries in its project. The sentence is fixed wording.",
        note,
        is_dismissed,
        events: Vec::new(),
        task,
        remedy_title: "If you set aside time",
        remedy,
        raised_at,
        history,
        is_muted,
        mute_label: format!("Don't raise these for {project}"),
        time_zone: seen.zone,
    })
}

/// Set a note aside. Its condition changing makes a new note, which shows.
pub async fn dismiss(pool: &PgPool, key: &str) -> Result<()> {
    dismiss_at(pool, key, Utc::now()).await
}

pub async fn dismiss_at(pool: &PgPool, key: &str, now: DateTime<Utc>) -> Result<()> {
    // A note set aside before the loop saw it was raised now, at the latest.
    // A key for a note that no longer holds gets no such line.
    let holds = every_note(pool, now).await?.notes.iter().any(|n| n.key == key);
    let mut tx = pool.begin().await?;
    if holds {
        raise(&mut *tx, &[key], now).await?;
    }
    let added = sqlx::query("INSERT INTO app_note_dismissals (key) VALUES ($1) ON CONFLICT (key) DO NOTHING")
        .bind(key)
        .execute(&mut *tx)
        .await?;
    if added.rows_affected() > 0 {
        sqlx::query("INSERT INTO app_note_events (key, kind) VALUES ($1, 'set_aside')")
            .bind(key)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Bring a set-aside note back.
pub async fn restore(pool: &PgPool, key: &str) -> Result<()> {
    let mut tx = pool.begin().await?;
    let removed = sqlx::query("DELETE FROM app_note_dismissals WHERE key = $1").bind(key).execute(&mut *tx).await?;
    if removed.rows_affected() > 0 {
        sqlx::query("INSERT INTO app_note_events (key, kind) VALUES ($1, 'brought_back')")
            .bind(key)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// "Fewer like this": stop raising this kind of note for the projects it
/// names, or start again. The note itself has to still hold, since its
/// projects come from it.
pub async fn set_muted(pool: &PgPool, key: &str, muted: bool) -> Result<()> {
    set_muted_at(pool, key, muted, Utc::now()).await
}

pub async fn set_muted_at(pool: &PgPool, key: &str, muted: bool, now: DateTime<Utc>) -> Result<()> {
    let (note, _) = find(pool, key, now).await?;
    raise(pool, &[key], now).await?;
    let (rule, scope) = mute_scope(&note);
    if muted {
        sqlx::query("INSERT INTO app_note_mutes (rule, scope) VALUES ($1, $2) ON CONFLICT DO NOTHING")
    } else {
        sqlx::query("DELETE FROM app_note_mutes WHERE rule = $1 AND scope = $2")
    }
    .bind(rule)
    .bind(scope)
    .execute(pool)
    .await?;
    Ok(())
}

fn at_label(at: DateTime<Utc>, tz: Option<chrono_tz::Tz>) -> String {
    match tz {
        Some(tz) => at.with_timezone(&tz).format("%A at %-I:%M %p").to_string(),
        None => at.format("%A at %-I:%M %p UTC").to_string(),
    }
}

/// A task's day, in words, from tomorrow on: a note is never raised for today.
fn day_name(day: NaiveDate, today: NaiveDate) -> String {
    if day == today + Duration::days(1) {
        "tomorrow".into()
    } else {
        day.format("%A").to_string()
    }
}

type ClashRow = (String, String, String, String, DateTime<Utc>, String, String, String, String, DateTime<Utc>);

async fn clashes(pool: &PgPool, now: DateTime<Utc>, tz: Option<chrono_tz::Tz>) -> Result<Vec<Note>> {
    let rows: Vec<ClashRow> = sqlx::query_as(
        "WITH filed AS (
             SELECT i.project_id, t.name AS project_name, e.id, e.title, e.started_at, e.ended_at
             FROM wiki_project_records i
             JOIN app_projects t ON t.id = i.project_id AND t.deleted_at IS NULL AND t.archived_at IS NULL
             JOIN data_calendar_event e ON i.source_table = 'data_calendar_event' AND i.source_id = e.id
             WHERE e.ended_at > $1 AND e.started_at < $2 AND NOT e.is_all_day
         )
         SELECT a.project_id, a.project_name, a.id, a.title, a.started_at,
                b.project_id, b.project_name, b.id, b.title, b.started_at
         FROM filed a
         JOIN filed b ON a.id < b.id AND a.project_id <> b.project_id
                     AND a.started_at < b.ended_at AND b.started_at < a.ended_at
         ORDER BY LEAST(a.started_at, b.started_at)",
    )
    .bind(now)
    .bind(now + Duration::days(CLASH_DAYS))
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            // The event that starts first leads the sentence and lists the note.
            let (a_project, a_name, a_id, a_title, a_start, b_project, b_name, b_id, b_title, b_start) =
                if row.9 < row.4 { (row.5, row.6, row.7, row.8, row.9, row.0, row.1, row.2, row.3, row.4) } else { row };
            // The overlap begins when the later of the two starts.
            let start = a_start.max(b_start);
            let day = tz.map(|tz| start.with_timezone(&tz).date_naive()).unwrap_or_else(|| start.date_naive());
            Note {
                key: format!("clash:{}:{}", a_id.as_str().min(b_id.as_str()), a_id.as_str().max(b_id.as_str())),
                kind: "clash",
                text: format!("{a_title} for {a_name} and {b_title} for {b_name} overlap on {}.", at_label(start, tz)),
                title: format!("{a_title} overlaps {b_title}"),
                subjects: vec![format!("/project/{a_project}"), format!("/project/{b_project}")],
                about: a_name,
                when: at_label(start, tz),
                action: "See the day".into(),
                action_route: format!("/day/day_{}", day.format("%Y-%m-%d")),
                until: start,
            }
        })
        .collect())
}

async fn unplanned(pool: &PgPool, now: DateTime<Utc>, today: NaiveDate, zone: &str) -> Result<Vec<Note>> {
    let rows: Vec<(String, String, NaiveDate, String, String)> = sqlx::query_as(
        "SELECT t.id, t.title, t.due_on, t.project_id, th.name
         FROM app_tasks t
         JOIN app_projects th ON th.id = t.project_id AND th.deleted_at IS NULL AND th.archived_at IS NULL
         WHERE t.status IN ('open', 'active')
           AND t.due_on BETWEEN $1 AND $2
         ORDER BY t.due_on, t.sort_order",
    )
    .bind(today + Duration::days(1))
    .bind(today + Duration::days(UNPLANNED_DAYS))
    .fetch_all(pool)
    .await?;

    let mut out = Vec::new();
    for (id, title, due, project_id, project_name) in rows {
        let (_, end_of_day) = day_bounds(due, Some(zone));
        let set_aside: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                 SELECT 1 FROM wiki_project_records i
                 JOIN data_calendar_event e ON i.source_table = 'data_calendar_event' AND i.source_id = e.id
                 WHERE i.project_id = $1 AND e.ended_at > $2 AND e.started_at < $3 AND NOT e.is_all_day
             )",
        )
        .bind(&project_id)
        .bind(now)
        .bind(end_of_day)
        .fetch_one(pool)
        .await?;
        if set_aside {
            continue;
        }
        let day = day_name(due, today);
        out.push(Note {
            key: format!("unplanned:{id}:{due}"),
            kind: "unplanned",
            text: format!("{title} is due {day}, and no time is set aside for {project_name} before then."),
            title: format!("{title} has no time set aside"),
            subjects: vec![format!("/task/{id}"), format!("/project/{project_id}")],
            about: title,
            when: format!("By {}", day),
            action: "Open the task".into(),
            action_route: format!("/task/{id}"),
            until: end_of_day,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    async fn event(pool: &PgPool, id: &str, title: &str, start: &str, end: &str, project: &str) {
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider)
             VALUES ($1, $2, $3, $4, 'stream_' || $1, 'google_calendar', 'google')",
        )
        .bind(id)
        .bind(title)
        .bind(at(start))
        .bind(at(end))
        .execute(pool)
        .await
        .unwrap();
        let add = crate::api::projects::AddProjectItemRequest { url: format!("/record/calendar_event/{id}") };
        crate::api::projects::add_project_item(pool, project, add).await.unwrap();
    }

    /// Overlapping events in two projects make one note about both, a task
    /// due soon with nothing set aside makes another, and "Not now" sets a
    /// note aside until its condition changes.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn notes_come_from_clashes_and_unplanned_tasks(pool: PgPool) {
        sqlx::query(
            "INSERT INTO app_projects (id, name) VALUES ('nb_hall', 'Repaint the hallway'), ('nb_trip', 'Plan the trip'), ('nb_tax', 'Tax paperwork')",
        )
        .execute(&pool)
        .await
        .unwrap();
        // Wednesday 2030-01-09 at noon, UTC.
        let now = at("2030-01-09T12:00:00Z");
        event(&pool, "ev_paint", "Second coat", "2030-01-12T10:00:00Z", "2030-01-12T13:00:00Z", "nb_hall").await;
        event(&pool, "ev_call", "Call with the agent", "2030-01-12T12:00:00Z", "2030-01-12T12:30:00Z", "nb_trip").await;
        event(&pool, "ev_later", "Pack", "2030-01-12T15:00:00Z", "2030-01-12T16:00:00Z", "nb_trip").await;

        let task = |title: &str, project: &str, due: &str| crate::api::tasks::NewTask {
            title: title.into(),
            project_id: Some(project.into()),
            due_on: Some(due.parse().unwrap()),
            ..Default::default()
        };
        crate::api::tasks::create_tasks(
            &pool,
            vec![
                task("File the receipts", "nb_tax", "2030-01-10"),
                task("Call the bank", "nb_tax", "2030-01-09"),
                task("Buy tape", "nb_hall", "2030-01-12"),
                task("Book the ferry", "nb_tax", "2030-02-01"),
            ],
            crate::api::tasks::Origin::Owner,
            &crate::api::tasks::Writer::owner(),
        )
        .await
        .unwrap();

        // Reading writes nothing; the loop records when each was raised.
        let found = notes_at(&pool, now).await.unwrap();
        let raised: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_note_events").fetch_one(&pool).await.unwrap();
        assert_eq!(raised, 0);
        assert_eq!(record_raised_at(&pool, now).await.unwrap(), found.len() as u64);
        assert_eq!(record_raised_at(&pool, now).await.unwrap(), 0);
        let clash = found.iter().find(|n| n.kind == "clash").expect("a clash");
        assert_eq!(clash.subjects, ["/project/nb_hall", "/project/nb_trip"]);
        assert_eq!(clash.action_route, "/day/day_2030-01-12");
        assert!(clash.text.contains("Second coat") && clash.text.contains("Call with the agent"), "{}", clash.text);
        assert!(!clash.title.contains(" for "), "the title leaves the projects to the row: {}", clash.title);

        // Receipts are due tomorrow with nothing set aside for Tax paperwork.
        // Buy tape has the second coat set aside before its day, the ferry is
        // too far off, and the bank call is due today, which is too late.
        let unplanned: Vec<&Note> = found.iter().filter(|n| n.kind == "unplanned").collect();
        assert_eq!(unplanned.len(), 1);
        assert_eq!(unplanned[0].about, "File the receipts");
        assert_eq!(unplanned[0].when, "By tomorrow");

        dismiss(&pool, &clash.key).await.unwrap();
        dismiss(&pool, &clash.key).await.unwrap();
        assert!(notes_at(&pool, now).await.unwrap().iter().all(|n| n.kind != "clash"));
        // A set-aside note is listed on its own, to bring it back.
        assert_eq!(set_aside_at(&pool, now).await.unwrap().iter().map(|n| n.key.as_str()).collect::<Vec<_>>(), [clash.key.as_str()]);
        restore(&pool, &clash.key).await.unwrap();
        assert!(notes_at(&pool, now).await.unwrap().iter().any(|n| n.kind == "clash"));
        assert!(set_aside_at(&pool, now).await.unwrap().is_empty());

        // Its page has both events, in order, with their projects, and still
        // opens once it is set aside.
        dismiss(&pool, &clash.key).await.unwrap();
        let detail = note_at(&pool, &clash.key, now).await.unwrap();
        assert!(detail.is_dismissed);
        assert_eq!(detail.events.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Second coat", "Call with the agent"]);
        assert_eq!(detail.events[1].project_name, "Plan the trip");
        let task_note = note_at(&pool, &unplanned[0].key, now).await.unwrap();
        assert_eq!(task_note.task.as_ref().map(|t| t.project_name.as_str()), Some("Tax paperwork"));
        restore(&pool, &clash.key).await.unwrap();

        // Its history: raised on the first read, then set aside and brought
        // back twice. Asking twice to set it aside writes one line.
        let detail = note_at(&pool, &clash.key, now).await.unwrap();
        assert_eq!(detail.raised_at, Some(now));
        assert!(!detail.time_zone.is_empty());
        let kinds: Vec<&str> = detail.history.iter().map(|h| h.kind.as_str()).collect();
        assert_eq!(kinds, ["raised", "set_aside", "brought_back", "set_aside", "brought_back"]);
        assert!(detail.remedy.starts_with("If Call with the agent started on Saturday at 1:00 PM, when Second coat ends"), "{}", detail.remedy);
        assert_eq!(detail.mute_label, "Don't raise clashes between Repaint the hallway and Plan the trip");

        // "Fewer like this" hides clashes between these two projects; the page
        // still opens and can turn it off.
        set_muted_at(&pool, &clash.key, true, now).await.unwrap();
        assert!(notes_at(&pool, now).await.unwrap().iter().all(|n| n.kind != "clash"));
        assert!(note_at(&pool, &clash.key, now).await.unwrap().is_muted);
        set_muted_at(&pool, &clash.key, false, now).await.unwrap();
        assert!(notes_at(&pool, now).await.unwrap().iter().any(|n| n.kind == "clash"));

        // Once both events have passed, the clash has gone on its own, and
        // its page says so.
        assert!(notes_at(&pool, at("2030-01-13T00:00:00Z")).await.unwrap().iter().all(|n| n.kind != "clash"));
        assert!(note_at(&pool, &clash.key, at("2030-01-13T00:00:00Z")).await.is_err());
    }

    /// A note set aside or muted before the loop has seen it is recorded as
    /// raised then, ahead of the set-aside line; a key for no note gets no
    /// line; and the page is told the home zone, or UTC when the stored one
    /// names no zone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn raised_is_recorded_by_writes_and_the_zone_is_real(pool: PgPool) {
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('nb_a', 'Garden plan'), ('nb_b', 'Book club')")
            .execute(&pool)
            .await
            .unwrap();
        let now = at("2030-01-09T12:00:00Z");
        event(&pool, "ev_a", "Plant bulbs", "2030-01-11T15:00:00Z", "2030-01-11T17:00:00Z", "nb_a").await;
        event(&pool, "ev_b", "Read chapter two", "2030-01-11T16:00:00Z", "2030-01-11T16:30:00Z", "nb_b").await;
        let key = notes_at(&pool, now).await.unwrap()[0].key.clone();

        dismiss_at(&pool, &key, now).await.unwrap();
        let detail = note_at(&pool, &key, now).await.unwrap();
        assert_eq!(detail.raised_at, Some(now));
        assert_eq!(detail.history.iter().map(|h| h.kind.as_str()).collect::<Vec<_>>(), ["raised", "set_aside"]);

        dismiss_at(&pool, "clash:ev_gone:ev_none", now).await.unwrap();
        let stray: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_note_events WHERE key = 'clash:ev_gone:ev_none' AND kind = 'raised'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stray, 0);

        sqlx::query("UPDATE app_user_profile SET home_timezone = 'America/Chicago'").execute(&pool).await.unwrap();
        assert_eq!(note_at(&pool, &key, now).await.unwrap().time_zone, "America/Chicago");
        sqlx::query("UPDATE app_user_profile SET home_timezone = 'Not a zone'").execute(&pool).await.unwrap();
        assert_eq!(note_at(&pool, &key, now).await.unwrap().time_zone, "UTC");
    }
}
