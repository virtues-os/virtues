//! `create_task` and `update_task`: the assistant's hands on the task list.
//!
//! Both write through `api::tasks`, signed by the assistant and tagged with
//! the chat they came from, so every change lands in the task's history.
//! A task assigned to the assistant is a request: `api::tasks` queues it and
//! `crate::task_runner` works it in the background.
//! Reading the list is `sql_query` against `app_tasks`. Neither tool asks
//! first: a task is cheap to undo and its history shows who did what.

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::tasks::{self, Actor, NewTask, Origin, Priority, Status, Subject, TaskLink, TaskPatch, Writer};
use crate::types::Timestamp;

pub const CREATE_TOOL: &str = "create_task";
pub const UPDATE_TOOL: &str = "update_task";

/// More than anyone asks for in one breath; a longer list is a loop.
const MAX_PER_CALL: usize = 20;

/// `remind` when the person asked to be reminded and said no time.
const REMIND_SOON: &str = "in an hour";
/// How long after the task is added that reminder comes back.
const REMIND_SOON_MINUTES: i64 = 60;
/// The hour a reminder for a day with no time arrives, in the owner's zone.
const REMIND_DAY_HOUR: u32 = 9;
/// A said time that has passed by the time the request is read, such as one
/// heard a few minutes late, reminds this long after the task is added.
const REMIND_LATE_MINUTES: i64 = 1;

fn writer(context: &ToolContext) -> Writer {
    Writer {
        author: Actor::Assistant,
        chat_id: context.chat_id.clone(),
    }
}

pub async fn create(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(items) = args.get("tasks").and_then(Value::as_array) else {
        return ToolResult::error("Pass `tasks`: a list with one entry per task.");
    };
    if items.is_empty() || items.len() > MAX_PER_CALL {
        return ToolResult::error(format!("Pass between 1 and {MAX_PER_CALL} tasks."));
    }
    let origin = match args.get("origin").and_then(Value::as_str) {
        Some("own") => Origin::Assistant,
        _ => Origin::Chat,
    };

    let now = Utc::now();
    let mut new = Vec::with_capacity(items.len());
    let mut reminders = Vec::with_capacity(items.len());
    let mut already = Vec::new();
    for item in items {
        let Some(title) = item.get("title").and_then(Value::as_str) else {
            return ToolResult::error("Every task needs a `title`.");
        };
        let (due_on, planned_at) = match item.get("due").and_then(Value::as_str) {
            Some(raw) => match parse_due(raw, context.timezone.as_deref()) {
                Ok(due) => due,
                Err(e) => return ToolResult::error(e),
            },
            None => (None, None),
        };
        let remind = match item.get("remind").and_then(Value::as_str) {
            Some(raw) => match parse_remind(raw, context.timezone.as_deref(), now) {
                Ok(remind) => Some(remind),
                Err(e) => return ToolResult::error(e),
            },
            None => None,
        };
        // A reminder at a time the person said puts the task on the calendar
        // then, unless they gave it a planned time of its own.
        let planned_at = planned_at.or_else(|| remind.as_ref().and_then(|r| r.said));
        let remind_at = remind.map(|r| r.at);
        let priority = match item.get("priority").and_then(Value::as_str) {
            None => None,
            Some(word) => match Priority::parse(word) {
                Some(p) => Some(p),
                None => return ToolResult::error(format!("unknown priority '{word}' (low | medium | high)")),
            },
        };
        let (home, also_about) = match (home(item), links(item)) {
            (Ok(home), Ok(links)) => (home.flatten(), links),
            (Err(e), _) | (_, Err(e)) => return ToolResult::error(e),
        };
        let source = match item.get("source").and_then(Value::as_str) {
            Some(route) => match record_source(pool, route).await.and_then(|r| context.from_this_run(&r).map(|_| r)) {
                Ok(route) => Some(route),
                Err(e) => return ToolResult::error(e),
            },
            None => context.chat_id.as_ref().map(|id| format!("/chat/{id}")),
        };
        // A run that failed after adding this task is tried again, and the
        // second try reads the same record. The task it already made stands.
        if let Some(route) = source.as_deref().filter(|r| r.starts_with("/record/")) {
            let notes = item.get("notes").and_then(Value::as_str);
            match made_from(pool, route, title, notes).await {
                Ok(Some(id)) => {
                    already.push(json!({ "id": id, "title": title }));
                    continue;
                }
                Ok(None) => {}
                Err(e) => return ToolResult::error(e.to_string()),
            }
        }
        // A task given no home is filed in the chat's project.
        let home = home.or_else(|| context.project_id.clone().map(|id| TaskLink { kind: Subject::Project, id }));
        let at = |kind: Subject| home.as_ref().filter(|h| h.kind == kind).map(|h| h.id.clone());
        reminders.push(remind_at);
        new.push(NewTask {
            title: title.to_string(),
            notes: item.get("notes").and_then(Value::as_str).map(str::to_string),
            due_on,
            planned_at,
            project_id: at(Subject::Project),
            object_id: at(Subject::Thing),
            person_id: at(Subject::Person),
            place_id: at(Subject::Place),
            org_id: at(Subject::Org),
            also_about,
            recur_every: item.get("recur_every").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()),
            recur_unit: item.get("recur_unit").and_then(Value::as_str).map(str::to_string),
            source_url: source,
            priority,
            ..Default::default()
        });
    }

    if new.is_empty() {
        return ToolResult::success(json!({ "tasks": [], "already_made": already }));
    }
    match tasks::create_tasks(pool, new, origin, &writer(context)).await {
        Ok(mut created) => {
            tasks::estimate_durations_later(pool, &created);
            // `create_tasks` returns the tasks in the order it was given them.
            // The tasks are made by now, so a reminder that cannot be added is
            // reported beside them, and every task still counts as made.
            let mut not_reminded = Vec::new();
            for (task, remind_at) in created.iter_mut().zip(reminders) {
                let Some(remind_at) = remind_at else { continue };
                match tasks::add_reminder(pool, &task.id, remind_at).await {
                    Ok(with_reminder) => *task = with_reminder,
                    Err(e) => not_reminded.push(json!({ "id": task.id, "title": task.title, "error": e.to_string() })),
                }
            }
            if let Some(run_id) = context.skill_run_id.as_deref() {
                for task in &created {
                    if let Err(e) =
                        crate::scheduler::skills::record_task_output(pool, run_id, &task.id, crate::scheduler::skills::RunChange::Made).await
                    {
                        tracing::warn!(run_id, error = %e, "could not record the task a run added");
                    }
                }
            }
            let mut result = json!({ "tasks": created });
            if !already.is_empty() {
                result["already_made"] = json!(already);
            }
            if !not_reminded.is_empty() {
                result["reminders_not_added"] = json!(not_reminded);
            }
            ToolResult::success(result)
        }
        Err(e) => ToolResult::error(e.to_string()),
    }
}

/// The task already made from this record for this request: the same
/// record, and the same title or the same quoted words, compared without
/// case or punctuation. Two requests in one recording have different words,
/// and a second try at one request quotes the same ones.
async fn made_from(pool: &PgPool, route: &str, title: &str, notes: Option<&str>) -> Result<Option<String>, sqlx::Error> {
    use crate::api::suggestions::fold;
    let made: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT id, title, notes FROM app_tasks WHERE source_url = $1").bind(route).fetch_all(pool).await?;
    let (title, notes) = (fold(title), notes.map(fold).filter(|n| !n.is_empty()));
    Ok(made
        .into_iter()
        .find(|(_, t, n)| fold(t) == title || (notes.is_some() && n.as_deref().map(fold) == notes))
        .map(|(id, _, _)| id))
}

pub async fn update(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(id) = args.get("id").and_then(Value::as_str) else {
        return ToolResult::error("Pass the task's `id` (from app_tasks).");
    };

    let mut patch = TaskPatch::default();
    if let Some(title) = args.get("title").and_then(Value::as_str) {
        patch.title = Some(title.to_string());
    }
    if let Some(notes) = args.get("notes").and_then(Value::as_str) {
        patch.notes = Some(Some(notes.to_string()).filter(|n| !n.trim().is_empty()));
    }
    if let Some(raw) = args.get("due").and_then(Value::as_str) {
        if raw.trim().is_empty() || raw == "none" {
            patch.due_on = Some(None);
            patch.planned_at = Some(None);
        } else {
            // A day moves the deadline; a time moves the plan. Neither touches the other.
            match parse_due(raw, context.timezone.as_deref()) {
                Ok((Some(on), _)) => patch.due_on = Some(Some(on)),
                Ok((None, at)) => patch.planned_at = Some(at),
                Err(e) => return ToolResult::error(e),
            }
        }
    }
    match home(args) {
        Ok(None) => {}
        // "none": no home. Clearing every slot leaves it with none.
        Ok(Some(None)) => {
            patch.project_id = Some(None);
            patch.object_id = Some(None);
            patch.person_id = Some(None);
            patch.place_id = Some(None);
            patch.org_id = Some(None);
        }
        Ok(Some(Some(link))) => {
            let slot = match link.kind {
                Subject::Project => &mut patch.project_id,
                Subject::Thing => &mut patch.object_id,
                Subject::Person => &mut patch.person_id,
                Subject::Place => &mut patch.place_id,
                Subject::Org => &mut patch.org_id,
            };
            *slot = Some(Some(link.id));
        }
        Err(e) => return ToolResult::error(e),
    }
    if args.get("also_about").is_some() {
        match links(args) {
            Ok(links) => patch.also_about = Some(links),
            Err(e) => return ToolResult::error(e),
        }
    }
    let recur_every = args.get("recur_every").and_then(Value::as_i64).map(|n| i32::try_from(n).ok());
    match args.get("recur_unit").and_then(Value::as_str) {
        Some(unit) if unit.trim().is_empty() || unit == "none" => {
            patch.recur_every = Some(None);
            patch.recur_unit = Some(None);
        }
        Some(unit) => {
            patch.recur_unit = Some(Some(unit.to_string()));
            patch.recur_every = recur_every;
        }
        None => patch.recur_every = recur_every,
    }
    match args.get("priority").and_then(Value::as_str) {
        None => {}
        Some(word) if word.trim().is_empty() || word == "none" => patch.priority = Some(None),
        Some(word) => match Priority::parse(word) {
            Some(p) => patch.priority = Some(Some(p)),
            None => return ToolResult::error(format!("unknown priority '{word}' (low | medium | high | none)")),
        },
    }
    if let Some(status) = args.get("status").and_then(Value::as_str) {
        patch.status = Some(match status {
            "open" => Status::Open,
            "active" => Status::Active,
            "done" => Status::Done,
            "dismissed" => Status::Dismissed,
            other => {
                return ToolResult::error(format!(
                    "unknown status '{other}' (open | active | done | dismissed)"
                ))
            }
        });
    }
    let note = args.get("note").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
    let remind_at = match args.get("remind").and_then(Value::as_str) {
        Some(raw) => match parse_remind(raw, context.timezone.as_deref(), Utc::now()) {
            Ok(remind) => Some(remind.at),
            Err(e) => return ToolResult::error(e),
        },
        None => None,
    };
    // Refused before anything is written, so a retry repeats nothing.
    if remind_at.is_some() {
        let closed = match tasks::get_task(pool, id).await {
            Ok(task) => task.closed_at.is_some(),
            Err(e) => return ToolResult::error(e.to_string()),
        };
        let closing = matches!(patch.status, Some(Status::Done | Status::Dismissed));
        let reopening = matches!(patch.status, Some(Status::Open | Status::Active));
        if closing || (closed && !reopening) {
            return ToolResult::error("A finished or put-away task takes no reminder. Reopen it with `status: \"open\"` to add one.");
        }
    }

    let writer = writer(context);
    // The note first, so a note explaining a status change reads before it.
    if let Some(note) = note {
        if let Err(e) = tasks::add_note(pool, id, note, &writer).await {
            return ToolResult::error(e.to_string());
        }
    }
    match tasks::update_task(pool, id, patch, &writer).await {
        Ok(mut task) => {
            if let Some(remind_at) = remind_at {
                match tasks::add_reminder(pool, id, remind_at).await {
                    Ok(with_reminder) => task = with_reminder,
                    Err(e) => return ToolResult::error(e.to_string()),
                }
            }
            if let Some(run_id) = context.skill_run_id.as_deref() {
                let changed = crate::scheduler::skills::RunChange::Changed;
                if let Err(e) = crate::scheduler::skills::record_task_output(pool, run_id, id, changed).await {
                    tracing::warn!(run_id, error = %e, "could not record the task a run changed");
                }
            }
            ToolResult::success(json!({ "task": task }))
        }
        Err(e) => ToolResult::error(e.to_string()),
    }
}

/// `source`: the record a task or a note was made from,
/// `/record/<record_type>/<id>`, such as the transcript a skill run heard the
/// request in. The record must exist, so a model cannot cite one it made up.
/// A task's page shows it under "Where it came from".
pub(super) async fn record_source(pool: &PgPool, route: &str) -> Result<String, String> {
    let route = route.trim();
    let bad = || format!("`{route}` is not a record. Pass `source` as /record/<record_type>/<id>, from the rows you were given.");
    let Some((table, id)) = route.starts_with("/record/").then(|| crate::api::record_refs::record_table(route)).flatten()
    else {
        return Err(bad());
    };
    let columns = crate::api::record_refs::columns_of(pool, &table).await.map_err(|e| e.to_string())?;
    if !columns.contains("id") {
        return Err(bad());
    }
    let found: bool = sqlx::query_scalar(&format!("SELECT EXISTS (SELECT 1 FROM public.{table} WHERE id = $1)"))
        .bind(&id)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    if !found {
        return Err(format!("There is no record at `{route}`."));
    }
    Ok(format!("/record/{}/{id}", table.trim_start_matches("data_")))
}

/// A due date as the model writes it: a day (`2026-10-23`), or a day and a
/// local time in the owner's zone (`2026-10-23T17:00`).
/// `due` as the model passes it: a day is the deadline (`due_on`), a day with
/// a time is when the task is planned (`planned_at`), in the owner's zone.
fn parse_due(raw: &str, tz: Option<&str>) -> Result<(Option<NaiveDate>, Option<Timestamp>), String> {
    let raw = raw.trim();
    if let Ok(day) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok((Some(day), None));
    }
    let local = ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(raw, f).ok())
        .ok_or_else(|| format!("\"{raw}\" is not a date. Pass `due` as 2026-10-23, or 2026-10-23T17:00 for a time."))?;
    Ok((None, Some(Timestamp::from_utc(in_zone(local, raw, tz)?))))
}

/// A local time in the owner's zone, as an instant.
fn in_zone(local: NaiveDateTime, raw: &str, tz: Option<&str>) -> Result<DateTime<Utc>, String> {
    let zone: chrono_tz::Tz = tz.and_then(|t| t.parse().ok()).unwrap_or(chrono_tz::UTC);
    zone.from_local_datetime(&local)
        .earliest()
        .map(|at| at.with_timezone(&Utc))
        .ok_or_else(|| format!("{raw} does not exist in {zone} (the clocks skip it). Pick another time."))
}

/// When to tell the owner about a task.
struct Remind {
    at: Timestamp,
    /// The clock time the person said, which also plans the task. None for
    /// a day alone or "in an hour", which plan nothing.
    said: Option<Timestamp>,
}

/// `remind` as the model passes it: when to tell the owner about the task.
/// A day and a local time (`2026-10-23T17:00`) is that time. A day alone is
/// `REMIND_DAY_HOUR` that day. `REMIND_SOON` is for a request to be reminded
/// that named no time, and code works out the hour so the model does no
/// arithmetic. A time that has passed is never refused, because a request
/// read late must not be lost: a day alone falls back to `REMIND_SOON`, and a
/// said time to `REMIND_LATE_MINUTES` from now.
fn parse_remind(raw: &str, tz: Option<&str>, now: DateTime<Utc>) -> Result<Remind, String> {
    let raw = raw.trim();
    let from_now = |minutes| Timestamp::from_utc(now + chrono::Duration::minutes(minutes));
    if raw.eq_ignore_ascii_case(REMIND_SOON) {
        return Ok(Remind { at: from_now(REMIND_SOON_MINUTES), said: None });
    }
    if let Ok(day) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let morning = day.and_hms_opt(REMIND_DAY_HOUR, 0, 0).ok_or_else(|| format!("{raw} has no {REMIND_DAY_HOUR}:00."))?;
        let at = in_zone(morning, raw, tz)?;
        let at = if at > now { Timestamp::from_utc(at) } else { from_now(REMIND_SOON_MINUTES) };
        return Ok(Remind { at, said: None });
    }
    let local = ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(raw, f).ok())
        .ok_or_else(|| {
            format!("\"{raw}\" is not a time. Pass `remind` as 2026-10-23T17:00, as 2026-10-23 for that morning, or as \"{REMIND_SOON}\" when no time was said.")
        })?;
    let said = in_zone(local, raw, tz)?;
    let at = if said > now { Timestamp::from_utc(said) } else { from_now(REMIND_LATE_MINUTES) };
    Ok(Remind { at, said: Some(Timestamp::from_utc(said)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_reads_a_day_as_the_deadline_and_a_time_as_the_plan() {
        let (on, at) = parse_due("2030-01-04", None).unwrap();
        assert_eq!(on, NaiveDate::from_ymd_opt(2030, 1, 4));
        assert!(at.is_none());

        // 17:00 in New York in January is 22:00 UTC; a time is a plan, not a deadline.
        let (on, at) = parse_due("2030-01-04T17:00", Some("America/New_York")).unwrap();
        assert!(on.is_none());
        assert_eq!(at.unwrap().to_rfc3339(), "2030-01-04T22:00:00Z");

        assert!(parse_due("friday", None).is_err());
    }

    #[test]
    fn remind_reads_a_time_a_day_and_no_time() {
        let now = DateTime::parse_from_rfc3339("2030-01-03T15:00:00Z").unwrap().with_timezone(&Utc);
        let at = |raw: &str| parse_remind(raw, Some("America/New_York"), now).map(|r| r.at.to_rfc3339());
        let said = |raw: &str| parse_remind(raw, Some("America/New_York"), now).unwrap().said.map(|t| t.to_rfc3339());
        assert_eq!(said("2030-01-04T17:00").as_deref(), Some("2030-01-04T22:00:00Z"), "a said time plans the task");
        assert_eq!(said("2030-01-04"), None);
        assert_eq!(said("in an hour"), None);

        // No time said: one hour after the task is added.
        assert_eq!(at("in an hour").unwrap(), "2030-01-03T16:00:00Z");
        // A time is that time in the owner's zone.
        assert_eq!(at("2030-01-04T17:00").unwrap(), "2030-01-04T22:00:00Z");
        // A day alone is nine that morning.
        assert_eq!(at("2030-01-04").unwrap(), "2030-01-04T14:00:00Z");

        // Read late, nothing is refused. A said time that has passed reminds
        // in a minute and still plans the task when it was said. Today's
        // morning that has passed is the same as no time said.
        assert_eq!(at("2030-01-03T09:00").unwrap(), "2030-01-03T15:01:00Z");
        assert_eq!(said("2030-01-03T09:00").as_deref(), Some("2030-01-03T14:00:00Z"));
        assert_eq!(at("2030-01-03").unwrap(), "2030-01-03T16:00:00Z");
        assert!(at("friday").is_err());
    }

    /// A task asked for with a reminder gets one the notices can read, and a
    /// reminder can be added to a task that already exists.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_asked_for_with_a_reminder_gets_one(pool: PgPool) {
        let ctx = ToolContext { chat_id: Some("chat_t".into()), ..Default::default() };
        let made = create(
            &pool,
            &json!({ "tasks": [
                { "title": "Call the vet", "remind": "in an hour" },
                { "title": "Water the ferns" }
            ] }),
            &ctx,
        )
        .await;
        assert!(made.success, "{:?}", made.error);
        let tasks = made.data["tasks"].as_array().unwrap();
        assert_eq!(tasks[0]["reminders"].as_array().unwrap().len(), 1);
        assert_eq!(tasks[1]["reminders"].as_array().unwrap().len(), 0);
        assert!(tasks[0]["planned_at"].is_null(), "\"in an hour\" does not plan the task");

        let minutes: f64 = sqlx::query_scalar(
            "SELECT (extract(epoch FROM remind_at - now()) / 60)::float8 FROM app_task_reminders WHERE task_id = $1",
        )
        .bind(tasks[0]["id"].as_str().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!((58.0..=60.0).contains(&minutes), "one hour from now, was {minutes}");

        let at_five = create(&pool, &json!({ "tasks": [{ "title": "Call Nick", "remind": "2099-01-04T17:00" }] }), &ctx).await;
        assert!(at_five.success, "{:?}", at_five.error);
        let task = &at_five.data["tasks"][0];
        assert_eq!(task["planned_at"], task["reminders"][0]["remind_at"], "a said time also plans the task");

        let id = tasks[1]["id"].as_str().unwrap();
        let later = update(&pool, &json!({ "id": id, "remind": "2099-01-04T17:00" }), &ctx).await;
        assert!(later.success, "{:?}", later.error);
        assert_eq!(later.data["task"]["reminders"].as_array().unwrap().len(), 1);

        let late = create(&pool, &json!({ "tasks": [{ "title": "Renew passport", "remind": "2001-01-04T17:00" }] }), &ctx).await;
        assert!(late.success, "a time read after it passed still gets a reminder: {:?}", late.error);
        assert_eq!(late.data["tasks"][0]["reminders"].as_array().unwrap().len(), 1);

        // A reminder on a task that is being closed is refused before
        // anything is written, so the note and the status stay as they were.
        let refused = update(&pool, &json!({ "id": id, "status": "done", "note": "Done.", "remind": "in an hour" }), &ctx).await;
        assert!(!refused.success);
        let events = crate::api::tasks::list_events(&pool, id).await.unwrap();
        assert!(events.iter().all(|e| e.kind != "note" && e.kind != "status"), "{events:?}");
    }

    /// The calls a chat makes: three tasks in one call, then the assistant
    /// finishing one of them. Every step is signed by the assistant and
    /// tagged with the chat, and the note reads before the status it explains.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_assistant_adds_and_works_tasks(pool: PgPool) {
        let ctx = ToolContext { chat_id: Some("chat_t".into()), ..Default::default() };
        let made = create(
            &pool,
            &json!({ "tasks": [
                { "title": "Renew passport" },
                { "title": "Call Nick", "due": "2030-01-04" },
                { "title": "Check whether the reply came in" }
            ], "origin": "asked" }),
            &ctx,
        )
        .await;
        assert!(made.success, "{:?}", made.error);
        let tasks = made.data["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[1]["due_on"], "2030-01-04");
        assert_eq!(tasks[0]["source_url"], "/chat/chat_t");
        assert_eq!(tasks[0]["origin"], "chat");

        let id = tasks[2]["id"].as_str().unwrap();
        let done = update(&pool, &json!({ "id": id, "status": "done", "note": "The reply came in." }), &ctx).await;
        assert!(done.success, "{:?}", done.error);
        assert_eq!(done.data["task"]["status"], "done");
        assert!(!update(&pool, &json!({ "id": id, "status": "ready" }), &ctx).await.success, "there is no ready");

        let events = crate::api::tasks::list_events(&pool, id).await.unwrap();
        let kinds: Vec<_> = events.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["created", "note", "status"]);
        assert!(events.iter().all(|e| e.author == "assistant" && e.chat_id.as_deref() == Some("chat_t")));

        let bad = update(&pool, &json!({ "id": id, "status": "finished" }), &ctx).await;
        assert!(!bad.success);
        assert!(!create(&pool, &json!({ "tasks": [] }), &ctx).await.success);
    }

    /// A run that started on a record names it as the task's source. A
    /// record that does not exist, or a route that is not a record, is
    /// refused, so a model cannot cite one it made up.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_names_the_record_it_was_asked_for_in(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'Virtues, remind me to water the ferns.', now(), 'rec_1', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let ctx = ToolContext { skill_run_id: None, ..Default::default() };
        let source = "/record/communication_transcription/tr_1";
        let made = create(
            &pool,
            &json!({ "tasks": [{ "title": "Water the ferns", "notes": "Virtues, remind me to water the ferns.", "source": source }], "origin": "asked" }),
            &ctx,
        )
        .await;
        assert!(made.success, "{:?}", made.error);
        assert_eq!(made.data["tasks"][0]["source_url"], source);

        for route in ["/record/communication_transcription/tr_missing", "/record/no_such_table/tr_1", "/chat/x", "tr_1"] {
            let refused = create(&pool, &json!({ "tasks": [{ "title": "Water the ferns", "source": route }] }), &ctx).await;
            assert!(!refused.success, "{route} should be refused");
        }
    }

    /// A run that fails after adding a task is tried again from the same
    /// recording. The second try may word the title differently, and it
    /// quotes the same words, so the task is not made twice. A second request
    /// in the same recording is still made.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_second_try_from_the_same_recording_adds_no_second_task(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'Virtues, remind me to water the ferns, and to call the vet.', now(), 'rec_1', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let ctx = ToolContext::default();
        let source = "/record/communication_transcription/tr_1";
        let quote = "Virtues, remind me to water the ferns.";
        let task = |title: &str, notes: &str| json!({ "tasks": [{ "title": title, "notes": notes, "source": source }] });

        assert!(create(&pool, &task("Water the ferns", quote), &ctx).await.success);
        let again = create(&pool, &task("Water the ferns.", "\"virtues, remind me to water the ferns\""), &ctx).await;
        assert!(again.success, "{:?}", again.error);
        assert_eq!(again.data["tasks"], json!([]));
        assert_eq!(again.data["already_made"][0]["title"], "Water the ferns.");
        let reworded = create(&pool, &task("Give the ferns water", quote), &ctx).await;
        assert_eq!(reworded.data["tasks"], json!([]), "the same quoted words");

        let other = create(&pool, &task("Call the vet", "and to call the vet."), &ctx).await;
        assert_eq!(other.data["tasks"].as_array().unwrap().len(), 1);
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM app_tasks").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 2);
    }

}

/// A subject's ref, `/project/…`, `/person/…`, `/place/…`, `/org/…` or
/// `/object/…`, as a link.
fn subject(url: &str) -> Result<TaskLink, String> {
    let bad = || format!("`{url}` is not a project, person, place, org or object ref, such as /person/<id>.");
    let (kind, id) = crate::api::refs::split_ref(url.trim()).ok_or_else(bad)?;
    let kind = match kind {
        "project" => Subject::Project,
        "person" => Subject::Person,
        "place" => Subject::Place,
        "org" => Subject::Org,
        "object" => Subject::Thing,
        _ => return Err(bad()),
    };
    Ok(TaskLink { kind, id: id.to_string() })
}

/// `home`: absent, "none", or a subject's ref.
fn home(args: &Value) -> Result<Option<Option<TaskLink>>, String> {
    match args.get("home").and_then(Value::as_str).map(str::trim) {
        None => Ok(None),
        Some("" | "none") => Ok(Some(None)),
        Some(url) => subject(url).map(|l| Some(Some(l))),
    }
}

/// `also_about`: a list of subject refs.
fn links(args: &Value) -> Result<Vec<TaskLink>, String> {
    match args.get("also_about") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(urls)) => urls
            .iter()
            .map(|u| u.as_str().ok_or_else(|| "`also_about` is a list of refs.".to_string()).and_then(subject))
            .collect(),
        Some(_) => Err("`also_about` is a list of refs.".into()),
    }
}
