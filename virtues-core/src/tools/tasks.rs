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
pub const GIVE_BACK_TOOL: &str = "give_back_task";

/// More than anyone asks for in one breath; a longer list is a loop.
const MAX_PER_CALL: usize = 20;

fn writer(context: &ToolContext) -> Writer {
    Writer {
        author: Actor::Assistant,
        chat_id: context.chat_id.clone(),
        from_request: context.task_id.is_some(),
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
        let assignee = match item.get("for").and_then(Value::as_str) {
            Some("assistant") => Actor::Assistant,
            _ => Actor::Owner,
        };
        let (home, also_about) = match (home(item), links(item)) {
            (Ok(home), Ok(links)) => (home.flatten(), links),
            (Err(e), _) | (_, Err(e)) => return ToolResult::error(e),
        };
        // A task given no home is filed in the chat's thread.
        let home = home.or_else(|| context.thread_id.clone().map(|id| TaskLink { kind: Subject::Thread, id }));
        let at = |kind: Subject| home.as_ref().filter(|h| h.kind == kind).map(|h| h.id.clone());
        new.push(NewTask {
            title: title.to_string(),
            notes: item.get("notes").and_then(Value::as_str).map(str::to_string),
            assignee: Some(assignee),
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
            source_url: context.chat_id.as_ref().map(|id| format!("/chat/{id}")),
            ..Default::default()
        });
    }

    match tasks::create_tasks(pool, new, origin, &writer(context)).await {
        Ok(created) => {
            tasks::estimate_durations_later(pool, &created);
            if let Some(run_id) = context.applet_run_id.as_deref() {
                for task in &created {
                    if let Err(e) =
                        crate::scheduler::applets::record_task_output(pool, run_id, &task.id, crate::scheduler::applets::RunChange::Made).await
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
    if let Some(who) = args.get("for").and_then(Value::as_str) {
        patch.assignee = Some(if who == "assistant" { Actor::Assistant } else { Actor::Owner });
    }
    if let Some(status) = args.get("status").and_then(Value::as_str) {
        patch.status = Some(match status {
            "open" => Status::Open,
            "active" => Status::Active,
            "ready" => Status::Ready,
            "done" => Status::Done,
            "dismissed" => Status::Dismissed,
            other => {
                return ToolResult::error(format!(
                    "unknown status '{other}' (open | active | ready | done | dismissed)"
                ))
            }
        });
    }
    if let Some(result) = args.get("result").and_then(Value::as_str) {
        patch.result = Some(result.to_string());
    }
    if let Some(url) = args.get("result_url").and_then(Value::as_str) {
        patch.result_url = Some(Some(url.to_string()).filter(|u| !u.trim().is_empty()));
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
            if let Some(run_id) = context.applet_run_id.as_deref() {
                let changed = crate::scheduler::applets::RunChange::Changed;
                if let Err(e) = crate::scheduler::applets::record_task_output(pool, run_id, id, changed).await {
                    tracing::warn!(run_id, error = %e, "could not record the task a run changed");
                }
            }
            ToolResult::success(json!({ "task": task }))
        }
        Err(e) => ToolResult::error(e.to_string()),
    }
}

/// Hand the request this run is working on back to the owner, with one
/// sentence on why. Only a request's own run has a task to give back.
pub async fn give_back(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(id) = context.task_id.as_deref() else {
        return ToolResult::error("Only a request's own run can give it back.");
    };
    let Some(reason) = args.get("reason").and_then(Value::as_str) else {
        return ToolResult::error("Pass `reason`: one sentence on why the owner has to do this.");
    };
    match tasks::give_back_request(pool, id, reason, &writer(context)).await {
        Ok(task) => ToolResult::success(json!({ "task": task, "next": "Stop here. The owner sees your reason." })),
        Err(e) => ToolResult::error(e.to_string()),
    }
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
    /// working one of them. Every step is signed by the assistant and tagged
    /// with the chat, and the note reads before the status it explains.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_assistant_adds_and_works_tasks(pool: PgPool) {
        let ctx = ToolContext { chat_id: Some("chat_t".into()), ..Default::default() };
        let made = create(
            &pool,
            &json!({ "tasks": [
                { "title": "Renew passport" },
                { "title": "Call Nick", "due": "2030-01-04" },
                { "title": "Check whether the reply came in", "for": "assistant" }
            ], "origin": "asked" }),
            &ctx,
        )
        .await;
        assert!(made.success, "{:?}", made.error);
        let tasks = made.data["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[1]["due_on"], "2030-01-04");
        assert_eq!(tasks[2]["assignee"], "assistant");
        assert_eq!(tasks[0]["source_url"], "/chat/chat_t");
        assert_eq!(tasks[0]["origin"], "chat");

        let id = tasks[2]["id"].as_str().unwrap();
        assert!(tasks[2]["next_run_at"].is_string(), "a new request is queued");
        assert!(tasks[0]["next_run_at"].is_null(), "the owner's to-do never runs");

        // The assistant never closes its own request: it hands back a result.
        let closed = update(&pool, &json!({ "id": id, "status": "done" }), &ctx).await;
        assert!(!closed.success);
        let bare = update(&pool, &json!({ "id": id, "status": "ready" }), &ctx).await;
        assert!(!bare.success, "ready needs a result");
        let ready = update(
            &pool,
            &json!({ "id": id, "status": "ready", "result": "No reply yet.", "note": "Asked again." }),
            &ctx,
        )
        .await;
        assert!(ready.success, "{:?}", ready.error);
        assert_eq!(ready.data["task"]["status"], "ready");
        assert_eq!(ready.data["task"]["result"], "No reply yet.");
        assert!(ready.data["task"]["next_run_at"].is_null(), "a ready request is out of the queue");

        let events = crate::api::tasks::list_events(&pool, id).await.unwrap();
        let kinds: Vec<_> = events.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["created", "note", "status"]);
        assert!(events.iter().all(|e| e.author == "assistant" && e.chat_id.as_deref() == Some("chat_t")));

        let bad = update(&pool, &json!({ "id": id, "status": "finished" }), &ctx).await;
        assert!(!bad.success);
        assert!(!create(&pool, &json!({ "tasks": [] }), &ctx).await.success);
    }

    /// A run that finds only the owner can do the request gives it back:
    /// the task is theirs again, open and out of the queue, its history says
    /// why in one entry, and the run's closing words add nothing after it.
    /// Chat has no request to give back, and nothing else can be.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_run_gives_back_what_only_the_owner_can_do(pool: PgPool) {
        let chat = ToolContext { chat_id: Some("chat_g".into()), ..Default::default() };
        let made = create(&pool, &json!({ "tasks": [{ "title": "Return the library books", "for": "assistant" }] }), &chat).await;
        let id = made.data["tasks"][0]["id"].as_str().unwrap().to_string();
        let mine = create(&pool, &json!({ "tasks": [{ "title": "Oil the hinges" }] }), &chat).await;
        let mine_id = mine.data["tasks"][0]["id"].as_str().unwrap().to_string();

        assert!(!give_back(&pool, &json!({ "reason": "Not from chat." }), &chat).await.success);

        sqlx::query("UPDATE app_tasks SET next_run_at = now() - interval '1 minute' WHERE id = $1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        let claimed = crate::api::tasks::claim_next_request(&pool).await.unwrap().expect("the request is due");
        assert_eq!(claimed.id, id);

        let run = ToolContext { chat_id: Some("chat_run".into()), task_id: Some(id.clone()), ..Default::default() };
        assert!(!give_back(&pool, &json!({}), &run).await.success, "a reason is required");
        let back = give_back(&pool, &json!({ "reason": "It needs you at the library in person." }), &run).await;
        assert!(back.success, "{:?}", back.error);
        assert_eq!(back.data["task"]["assignee"], "owner");
        assert_eq!(back.data["task"]["status"], "open");
        assert!(back.data["task"]["next_run_at"].is_null());

        let writer = Writer { author: Actor::Assistant, chat_id: Some("chat_run".into()), from_request: true };
        crate::api::tasks::finish_request_run(&pool, &id, "I gave this back because it is an errand.", &writer)
            .await
            .unwrap();
        let events = crate::api::tasks::list_events(&pool, &id).await.unwrap();
        let last = events.last().unwrap();
        assert_eq!((last.kind.as_str(), last.author.as_str()), ("note", "assistant"));
        assert_eq!(last.body["given_back"], true);
        assert_eq!(last.body["text"], "It needs you at the library in person.");

        assert!(!give_back(&pool, &json!({ "reason": "Again." }), &run).await.success, "once it is the owner's, it stays");
        let other = ToolContext { task_id: Some(mine_id), ..run.clone() };
        assert!(!give_back(&pool, &json!({ "reason": "Not a request." }), &other).await.success);
    }

    /// A request's own run can add to-dos for the owner but cannot start
    /// another request, by creating one or by handing a to-do over.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_request_run_cannot_start_another_request(pool: PgPool) {
        let run = ToolContext { chat_id: Some("chat_r".into()), task_id: Some("task_r".into()), ..Default::default() };
        let own = create(&pool, &json!({ "tasks": [{ "title": "Look into it", "for": "assistant" }] }), &run).await;
        assert!(!own.success);
        let todo = create(&pool, &json!({ "tasks": [{ "title": "Sign the form" }] }), &run).await;
        assert!(todo.success, "{:?}", todo.error);
        let id = todo.data["tasks"][0]["id"].as_str().unwrap();
        assert!(!update(&pool, &json!({ "id": id, "for": "assistant" }), &run).await.success);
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
