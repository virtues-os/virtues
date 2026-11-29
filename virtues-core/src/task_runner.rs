//! The request worker: works tasks assigned to the assistant in the
//! background (agents/plan/tasks-plan.md).
//!
//! Once a minute, and straight after each run, it takes the next request
//! that is due (`api::tasks::claim_next_request`) and runs one headless pass
//! of the agent loop in the request's own work chat. The run's reply becomes
//! the request's result and the request waits as `ready` until the owner
//! accepts it. Requests run one at a time.

use std::time::Duration;

use sqlx::PgPool;

use crate::agent::headless::{model_for_slot, run_headless, HeadlessJob};
use crate::api::tasks::{self, Actor, Task, Writer};
use crate::applet_runner::limits::format_usd;
use crate::error::Result;
use crate::server::yjs::YjsState;
use virtues_registry::models::ModelSlot;

/// How long the worker waits when nothing is due.
const IDLE: Duration = Duration::from_secs(60);

/// The wake for a run the owner said nothing new to, such as a retry after
/// a failed run.
const CARRY_ON: &str = "Please carry on with this request.";

/// `app_ai_calls.feature` for request runs.
const FEATURE: &str = "task";

pub fn spawn(pool: PgPool, yjs_state: YjsState) {
    tokio::spawn(async move {
        match tasks::requeue_interrupted_requests(&pool).await {
            Ok(0) => {}
            Ok(n) => tracing::info!(n, "tasks: requeued requests a restart interrupted"),
            Err(e) => tracing::error!("tasks: could not requeue interrupted requests: {e}"),
        }
        loop {
            match run_next(&pool, &yjs_state).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(e) => tracing::error!("tasks: request run failed: {e}"),
            }
            tokio::time::sleep(IDLE).await;
        }
    });
}

/// Run the next due request. `Ok(false)` when nothing ran. The owner's
/// spending limits live on the assistant profile (Settings, Assistant). When
/// the day's limit is reached, requests stay queued until the day's spend
/// falls under it.
async fn run_next(pool: &PgPool, yjs_state: &YjsState) -> Result<bool> {
    let profile = crate::api::assistant_profile::get_assistant_profile(pool).await?;
    let spent = spend_last_day(pool).await?;
    if spent >= profile.request_day_limit_micros {
        tracing::debug!(spent, "tasks: daily spend ceiling reached; requests wait");
        return Ok(false);
    }
    let Some(task) = tasks::claim_next_request(pool).await? else {
        return Ok(false);
    };
    let id = task.id.clone();
    if let Err(e) = run_request(pool, yjs_state, task, profile.request_run_limit_micros).await {
        // Anything that broke outside the model (the database, the chat)
        // counts against the request the same way a model failure does, so a
        // request never stays active with nothing working on it.
        let writer = Writer { author: Actor::Assistant, chat_id: None, from_request: true };
        tasks::fail_request_run(pool, &id, &e.to_string(), &writer).await?;
    }
    Ok(true)
}

async fn run_request(pool: &PgPool, yjs_state: &YjsState, task: Task, run_limit: i64) -> Result<()> {
    let first_run = task.chat_id.is_none();
    let chat_id = match &task.chat_id {
        Some(id) => id.clone(),
        None => {
            let chat = crate::api::chats::create_chat(pool, &task.title, Vec::new()).await?;
            tasks::set_request_chat(pool, &task.id, &chat.id).await?;
            chat.id
        }
    };
    let writer = Writer { author: Actor::Assistant, chat_id: Some(chat_id.clone()), from_request: true };

    let message = if first_run {
        brief(&task)
    } else {
        owner_replies(pool, &task).await?.unwrap_or_else(|| CARRY_ON.to_string())
    };

    let tool_context = crate::tools::ToolContext {
        user_id: Some("system".to_string()),
        chat_id: Some(chat_id.clone()),
        task_id: Some(task.id.clone()),
        thread_id: task.thread_id.clone(),
        turn: Some(crate::api::chat::generate_id()),
        ..Default::default()
    };
    // A request's result is prose the owner reads, so it gets the model chat
    // uses, not the background one.
    let model = model_for_slot(pool, ModelSlot::Standard).await;

    let outcome = run_headless(
        pool,
        yjs_state,
        HeadlessJob {
            label: &task.id,
            model,
            system_prompt: system_prompt(pool, &task).await,
            chat_id: Some(chat_id),
            message: Some(&message),
            tools: crate::tools::get_tools_for_request(),
            tool_context,
            max_cost_micros: Some(run_limit),
            feature: FEATURE,
            applet_run_id: None,
        },
    )
    .await?;

    if let Some(error) = outcome.error {
        tasks::fail_request_run(pool, &task.id, &error, &writer).await?;
    } else if outcome.budget_stopped.is_some() {
        let said = outcome.message.unwrap_or_default();
        let result = format!(
            "{said}\n\nI stopped here because this request reached its spending limit of {} for one run. \
             Reply to let me continue, or raise the limit in Settings under Billing.",
            format_usd(run_limit)
        );
        tasks::finish_request_run(pool, &task.id, result.trim(), &writer).await?;
    } else if let Some(result) = outcome.message.filter(|m| !m.trim().is_empty()) {
        tasks::finish_request_run(pool, &task.id, &result, &writer).await?;
    } else {
        tasks::fail_request_run(pool, &task.id, "The run ended without an answer.", &writer).await?;
    }
    Ok(())
}

/// The first message in a request's work chat: the request as the owner
/// wrote it.
fn brief(task: &Task) -> String {
    let mut out = task.title.clone();
    if let Some(notes) = &task.notes {
        out.push_str("\n\n");
        out.push_str(notes);
    }
    out
}

/// What the owner said since the last run started: their notes, in order,
/// and the request as it reads now when they changed its title or
/// description, which is how they answer from the task's page. `None` when
/// they said nothing new, as on a retry after a failed run.
async fn owner_replies(pool: &PgPool, task: &Task) -> Result<Option<String>> {
    let events = tasks::list_events(pool, &task.id).await?;
    // The newest start is this run's own; the one before it is the last run.
    let starts: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "status" && e.body.get("to").and_then(|v| v.as_str()) == Some("active"))
        .map(|e| e.created_at)
        .collect();
    let since = starts.len().checked_sub(2).map(|i| starts[i]);
    let fresh = |e: &&tasks::TaskEvent| e.author == "owner" && since.map_or(true, |at| e.created_at > at);
    let mut said: Vec<String> = events
        .iter()
        .filter(fresh)
        .filter(|e| e.kind == "note")
        .filter_map(|e| e.body.get("text").and_then(|v| v.as_str()).map(str::to_string))
        .collect();
    let rewrote = events
        .iter()
        .filter(fresh)
        .any(|e| e.kind == "edited" && (e.body.get("title").is_some() || e.body.get("notes").is_some()));
    if rewrote {
        said.push(format!("I changed the request. It now reads:\n\n{}", brief(task)));
    }
    Ok((!said.is_empty()).then(|| said.join("\n\n")))
}

async fn system_prompt(pool: &PgPool, task: &Task) -> String {
    let assistant_name = crate::api::assistant_profile::get_assistant_name(pool)
        .await
        .unwrap_or_else(|_| crate::api::assistant_profile::DEFAULT_ASSISTANT_NAME.to_string());
    let user_name = crate::api::profile::get_display_name(pool)
        .await
        .unwrap_or_else(|_| "there".to_string());
    let datetime = crate::api::profile::local_datetime_line(pool).await;
    let mut due = String::new();
    if let Some(day) = task.due_on {
        due.push_str(&format!("\nWanted by: {day}"));
    }
    if let Some(at) = task.planned_at {
        due.push_str(&format!("\nPlanned for: {}", at.to_rfc3339()));
    }

    format!(
        "You are {assistant_name}, {user_name}'s personal AI assistant. {user_name} left you a \
         request on their task list, and you are working on it in the background while they are away.\n\n\
         Current date/time: {datetime}\n\n\
         <request id=\"{id}\">\n{title}{due}\n</request>\n\n\
         Use your tools to do the work. Your final reply is the result {user_name} reads on their task \
         list, so write it to them in plain prose. Start with the answer or what you did, in a sentence \
         or two, then give only the detail they need to act on it: a few short paragraphs at most. If \
         only {user_name} can do it, such as an errand in person or a call they must make, call \
         give_back_task with one sentence on why, and stop. This run marks the request ready with your reply, so do not change its \
         status yourself. If you wrote a page for it, call update_task with only result_url, and keep \
         the detail on the page. If you cannot finish without something from them, say exactly what \
         you need. {user_name} accepts the result.",
        id = task.id,
        title = task.title,
    )
}

/// Wallet spend on request runs in the last 24 hours, in micros-USD. BYO
/// calls report no cost, so they never count against the ceiling.
async fn spend_last_day(pool: &PgPool) -> Result<i64> {
    let total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(cost_micros), 0)::bigint FROM app_ai_calls
         WHERE feature = $1 AND route = 'wallet' AND created_at > now() - interval '24 hours'",
    )
    .bind(FEATURE)
    .fetch_one(pool)
    .await?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::tasks::TaskPatch;
    use crate::tools::ToolContext;
    use serde_json::json;

    async fn claim(pool: &PgPool, id: &str) -> Task {
        sqlx::query("UPDATE app_tasks SET next_run_at = now() - interval '1 minute' WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
        tasks::claim_next_request(pool).await.unwrap().expect("the request is due")
    }

    /// The owner answers a result by rewriting the request on its page and
    /// sending it back. The next run hears the request as it reads now; a
    /// retry with nothing new from them hears nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_rerun_reads_the_request_as_the_owner_rewrote_it(pool: PgPool) {
        let chat = ToolContext { chat_id: Some("chat_r".into()), ..Default::default() };
        let made = crate::tools::tasks::create(&pool, &json!({ "tasks": [{ "title": "Find a low-odor primer", "for": "assistant" }] }), &chat).await;
        let id = made.data["tasks"][0]["id"].as_str().unwrap().to_string();
        let assistant = Writer { author: Actor::Assistant, chat_id: Some("chat_r".into()), from_request: true };
        let owner = Writer { author: Actor::Owner, chat_id: None, from_request: false };

        let first = claim(&pool, &id).await;
        assert_eq!(owner_replies(&pool, &first).await.unwrap(), None);
        tasks::finish_request_run(&pool, &id, "Two primers are low-odor.", &assistant).await.unwrap();

        let patch = TaskPatch { notes: Some(Some("The hallway has no window.".into())), ..Default::default() };
        tasks::update_task(&pool, &id, patch, &owner).await.unwrap();
        let reopen = TaskPatch { status: Some(tasks::Status::Open), ..Default::default() };
        tasks::update_task(&pool, &id, reopen, &owner).await.unwrap();

        let second = claim(&pool, &id).await;
        let said = owner_replies(&pool, &second).await.unwrap().expect("the rewrite is heard");
        assert!(said.starts_with("I changed the request. It now reads:"), "{said}");
        assert!(said.contains("Find a low-odor primer\n\nThe hallway has no window."), "{said}");
    }
}
