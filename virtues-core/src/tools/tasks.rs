//! `create_task` and `update_task`: the assistant's hands on the task list.
//!
//! Both write through `api::tasks`, signed by the assistant and tagged with
//! the chat they came from, so every change lands in the task's history.
//! A task assigned to the assistant is a request: `api::tasks` queues it and
//! `crate::task_runner` works it in the background.
//! Reading the list is `sql_query` against `app_tasks`. Neither tool asks
//! first: a task is cheap to undo and its history shows who did what.

use chrono::{NaiveDate, NaiveDateTime, TimeZone};
use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::tasks::{self, Actor, NewTask, Origin, Status, Subject, TaskLink, TaskPatch, Writer};
use crate::types::Timestamp;

pub const CREATE_TOOL: &str = "create_task";
pub const UPDATE_TOOL: &str = "update_task";

/// More than anyone asks for in one breath; a longer list is a loop.
const MAX_PER_CALL: usize = 20;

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

    let mut new = Vec::with_capacity(items.len());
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
        let (home, also_about) = match (home(item), links(item)) {
            (Ok(home), Ok(links)) => (home.flatten(), links),
            (Err(e), _) | (_, Err(e)) => return ToolResult::error(e),
        };
        let source = match item.get("source").and_then(Value::as_str) {
            Some(route) => match record_source(pool, route).await {
                Ok(route) => Some(route),
                Err(e) => return ToolResult::error(e),
            },
            None => context.chat_id.as_ref().map(|id| format!("/chat/{id}")),
        };
        // A task given no home is filed in the chat's thread.
        let home = home.or_else(|| context.thread_id.clone().map(|id| TaskLink { kind: Subject::Thread, id }));
        let at = |kind: Subject| home.as_ref().filter(|h| h.kind == kind).map(|h| h.id.clone());
        new.push(NewTask {
            title: title.to_string(),
            notes: item.get("notes").and_then(Value::as_str).map(str::to_string),
            due_on,
            planned_at,
            thread_id: at(Subject::Thread),
            thing_id: at(Subject::Thing),
            person_id: at(Subject::Person),
            place_id: at(Subject::Place),
            org_id: at(Subject::Org),
            also_about,
            recur_every: item.get("recur_every").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()),
            recur_unit: item.get("recur_unit").and_then(Value::as_str).map(str::to_string),
            source_url: source,
            ..Default::default()
        });
    }

    match tasks::create_tasks(pool, new, origin, &writer(context)).await {
        Ok(created) => {
            tasks::estimate_durations_later(pool, &created);
            if let Some(run_id) = context.skill_run_id.as_deref() {
                for task in &created {
                    if let Err(e) =
                        crate::scheduler::skills::record_task_output(pool, run_id, &task.id, crate::scheduler::skills::RunChange::Made).await
                    {
                        tracing::warn!(run_id, error = %e, "could not record the task a run added");
                    }
                }
            }
            ToolResult::success(json!({ "tasks": created }))
        }
        Err(e) => ToolResult::error(e.to_string()),
    }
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
            patch.thread_id = Some(None);
            patch.thing_id = Some(None);
            patch.person_id = Some(None);
            patch.place_id = Some(None);
            patch.org_id = Some(None);
        }
        Ok(Some(Some(link))) => {
            let slot = match link.kind {
                Subject::Thread => &mut patch.thread_id,
                Subject::Thing => &mut patch.thing_id,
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

    let writer = writer(context);
    // The note first, so a note explaining a status change reads before it.
    if let Some(note) = note {
        if let Err(e) = tasks::add_note(pool, id, note, &writer).await {
            return ToolResult::error(e.to_string());
        }
    }
    match tasks::update_task(pool, id, patch, &writer).await {
        Ok(task) => {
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
/// `/record/<ontology>/<id>`, such as the transcript a skill run heard the
/// request in. The record must exist, so a model cannot cite one it made up.
/// A task's page shows it under "Where it came from".
pub(super) async fn record_source(pool: &PgPool, route: &str) -> Result<String, String> {
    let route = route.trim();
    let bad = || format!("`{route}` is not a record. Pass `source` as /record/<ontology>/<id>, from the rows you were given.");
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
    let zone: chrono_tz::Tz = tz.and_then(|t| t.parse().ok()).unwrap_or(chrono_tz::UTC);
    let at = zone
        .from_local_datetime(&local)
        .earliest()
        .ok_or_else(|| format!("{raw} does not exist in {zone} (the clocks skip it). Pick another time."))?;
    Ok((None, Some(Timestamp::from_utc(at.with_timezone(&chrono::Utc)))))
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

    /// The calls a chat makes: three tasks in one call, then the assistant
    /// finishing one of them. Every step is signed by the assistant and
    /// tagged with the chat, and the note reads before the status it explains.
    #[sqlx::test(migrations = "./migrations")]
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
    #[sqlx::test(migrations = "./migrations")]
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

}

/// A subject's ref, `/thread/…`, `/person/…`, `/place/…`, `/org/…` or
/// `/thing/…`, as a link.
fn subject(url: &str) -> Result<TaskLink, String> {
    let bad = || format!("`{url}` is not a thread, person, place, org or thing ref, such as /person/<id>.");
    let (kind, id) = crate::api::refs::split_ref(url.trim()).ok_or_else(bad)?;
    let kind = match kind {
        "thread" => Subject::Thread,
        "person" => Subject::Person,
        "place" => Subject::Place,
        "org" => Subject::Org,
        "thing" => Subject::Thing,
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
