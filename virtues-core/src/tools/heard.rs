//! What a skill that listens does with two kinds of thing it hears.
//!
//! # `tell_skill`
//!
//! A request said to the server by name that is for one of the owner's own
//! skills: "Virtues, log two glasses of water" (slice 7 of the plan below).
//! Called with no `skill`, it lists the skills that can take a request: the
//! ones the owner made, or had the assistant make, that are on and have a
//! prompt. Called with one, it starts that skill with the words as its
//! message and returns; the skill's run does the rest.
//!
//! The always-on mic can be anyone near the phone, so a run started this way
//! may only add. It is offered the tools that read and the one that adds rows
//! to the skill's own tables, and that tool takes an INSERT alone
//! (`ToolContext::add_only`, `tools_for_add_only_run`). A skill that needs
//! more than that to do its job says so in its run, and does nothing.
//!
//! # `suggest_task`
//!
//! Something the owner said that sounded like a request, when the skill that
//! heard it is not sure it was one (agents/plan/spoken-capture-plan.md,
//! slice 6).
//!
//! A request that is plainly theirs becomes a task (`create_task`). One the
//! skill is unsure of is offered: a suggestion with no thread, resting on the
//! recording, which the Inbox lists and one tap adds. It goes through the
//! same gate as every suggestion (`api::suggestions::propose`), so it is not
//! made twice, not made for a task they already have, and held to a few a
//! day.
//!
//! The sentence and the evidence are written here from the record, never by
//! the model: it supplies the task's title and day and names the record.
//!
//! System-only: a skill that listens for spoken requests is given it
//! (`skills/spoken-capture`).

use chrono::NaiveDate;
use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::suggestions::{self, Kind, NewSuggestion, Payload, Proposed};

pub const SUGGEST_TOOL: &str = "suggest_task";
pub const TELL_TOOL: &str = "tell_skill";

/// The longest request passed to a skill. A spoken request is a sentence.
const MAX_REQUEST_CHARS: usize = 500;

/// A skill that can take a spoken request.
#[derive(Debug, Clone, PartialEq, serde::Serialize, sqlx::FromRow)]
pub struct Listener {
    pub skill: String,
    pub name: String,
    pub description: Option<String>,
}

/// The owner's own skills that can take a request: made by them or by the
/// assistant for them, on, and with a prompt to read the request.
pub async fn listeners(pool: &PgPool) -> crate::error::Result<Vec<Listener>> {
    Ok(sqlx::query_as::<_, Listener>(
        "SELECT id AS skill, name, description FROM app_skills \
          WHERE owner IN ('user', 'ai') AND enabled AND archived_at IS NULL \
            AND agent IS NOT NULL AND btrim(agent) <> '' \
          ORDER BY name",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn tell(pool: &PgPool, yjs: Option<&crate::server::yjs::YjsState>, args: &Value) -> ToolResult {
    let can_listen = match listeners(pool).await {
        Ok(list) => list,
        Err(e) => return ToolResult::error(e.to_string()),
    };
    let Some(skill) = args.get("skill").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        return ToolResult::success(json!({ "skills": can_listen }));
    };
    let Some(request) = args.get("request").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()) else {
        return ToolResult::error("Pass `request`: what they asked for, in their words.");
    };
    if request.chars().count() > MAX_REQUEST_CHARS {
        return ToolResult::error(format!("A request is at most {MAX_REQUEST_CHARS} characters. Keep what they asked."));
    }
    if !can_listen.iter().any(|l| l.skill == skill) {
        return ToolResult::error(format!(
            "`{skill}` is not one of their skills that can take a request. Call tell_skill with no `skill` to see the ones that can."
        ));
    }

    let deps = crate::skill_runner::RunnerDeps {
        db: pool.clone(),
        yjs: yjs.cloned().unwrap_or_else(|| crate::server::yjs::YjsState::new(pool.clone())),
    };
    start_later(deps, skill.to_string(), request.to_string());
    ToolResult::success(json!({ "started": true, "skill": skill }))
}

/// Start the skill with the request as its message, marked as said aloud,
/// in its own task. The future is boxed with a named type: a skill's run
/// starts this, and this starts a skill's run.
fn start_later(deps: crate::skill_runner::RunnerDeps, skill: String, request: String) {
    let work: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
        let payload = json!({ "message": request, "said": true });
        match crate::skill_runner::run_skill(&deps, &skill, "message", Some(&payload)).await {
            Ok(run) => tracing::info!(skill_id = %skill, status = ?run.status, "a spoken request was passed to a skill"),
            Err(e) => tracing::error!(skill_id = %skill, error = %e, "a spoken request could not start its skill"),
        }
    });
    tokio::spawn(work);
}

/// How long an offered task stays in the Inbox. What was said a week ago is
/// done or forgotten.
const WINDOW_DAYS: i64 = 7;

pub async fn suggest(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(title) = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) else {
        return ToolResult::error("Pass `title`: the task, in their words.");
    };
    let Some(route) = args.get("source").and_then(Value::as_str) else {
        return ToolResult::error("Pass `source`: the record they said it in. A suggestion names what it rests on.");
    };
    let source = match super::tasks::record_source(pool, route).await {
        Ok(route) => route,
        Err(e) => return ToolResult::error(e),
    };
    let due_on = match args.get("due").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()) {
        Some(raw) => match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(day) => Some(day),
            Err(_) => return ToolResult::error(format!("\"{raw}\" is not a day. Pass `due` as 2026-10-23, or leave it out.")),
        },
        None => None,
    };

    let evidence = crate::thread_pass::resolve_evidence(pool, "", std::slice::from_ref(&source)).await;
    let said_at = match super::notes::said_at(pool, &source).await {
        Ok(at) => at,
        Err(e) => return ToolResult::error(e.to_string()),
    };
    let zone = match context.timezone.clone() {
        Some(zone) => zone,
        None => crate::timezone::home_timezone_or_utc(pool, chrono::Utc::now().date_naive()).await,
    };
    let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let sentence = match said_at {
        Some(at) => format!("Heard something like a request at {}: {title}", at.with_timezone(&zone).format("%-I:%M %P")),
        None => format!("Heard something like a request: {title}"),
    };

    let new = NewSuggestion {
        kind: Kind::Task,
        thread_id: None,
        sentence,
        evidence,
        payload: Payload { title: Some(title.to_string()), due_on, route: None },
        until: Some(said_at.unwrap_or_else(chrono::Utc::now) + chrono::Duration::days(WINDOW_DAYS)),
    };
    match suggestions::propose(pool, new).await {
        Ok(Proposed::Made(id)) => ToolResult::success(json!({ "made": true, "id": id })),
        Ok(Proposed::Refused(why)) => ToolResult::error(why.reason()),
        Err(e) => ToolResult::error(format!("The suggestion could not be saved: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn heard(pool: &PgPool, id: &str, text: &str) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, $2, now() - interval '10 minutes', $1, 'stream_ios_microphone', 'ios')",
        )
        .bind(id)
        .bind(text)
        .execute(pool)
        .await
        .unwrap();
    }

    /// A request the skill was unsure of is offered with no thread, resting
    /// on the recording, and accepting it adds the task with that recording
    /// as its source. Every line is invented.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_unsure_request_is_offered_and_one_tap_adds_it(pool: PgPool) {
        heard(&pool, "tr_1", "[Speaker]: remind me to bring the charger tomorrow.").await;
        let ctx = ToolContext { timezone: Some("UTC".into()), ..Default::default() };
        let source = "/record/communication_transcription/tr_1";
        let made = suggest(&pool, &json!({ "title": "Bring the charger", "due": "2030-01-04", "source": source }), &ctx).await;
        assert!(made.success, "{:?}", made.error);

        let open = suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        let s = &open[0];
        assert_eq!((s.kind.as_str(), s.thread_id.as_deref(), s.thread_name.as_deref()), ("task", None, None));
        assert!(s.sentence.starts_with("Heard something like a request at ") && s.sentence.ends_with(": Bring the charger"), "{}", s.sentence);
        assert_eq!(s.evidence.0.iter().map(|e| e.route.as_str()).collect::<Vec<_>>(), [source]);
        assert!(s.until.is_some());

        // The same request is not offered twice, and one they already have
        // as a task is not offered at all.
        let again = suggest(&pool, &json!({ "title": "bring the charger.", "source": source }), &ctx).await;
        assert!(!again.success);

        let done = suggestions::accept(&pool, &s.id).await.unwrap();
        assert_eq!(done.thread_id, None);
        let (title, thread, task_source, due): (String, Option<String>, Option<String>, Option<NaiveDate>) =
            sqlx::query_as("SELECT title, thread_id, source_url, due_on FROM app_tasks WHERE id = $1")
                .bind(done.task_id.as_deref().unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((title.as_str(), thread, task_source.as_deref()), ("Bring the charger", None, Some(source)));
        assert_eq!(due, NaiveDate::from_ymd_opt(2030, 1, 4));
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }

    /// With no thread to count by, a few are made in a day and then no more.
    #[sqlx::test(migrations = "./migrations")]
    async fn only_a_few_are_offered_in_a_day(pool: PgPool) {
        heard(&pool, "tr_1", "A long afternoon of maybes.").await;
        let ctx = ToolContext::default();
        let source = "/record/communication_transcription/tr_1";
        for n in 0..suggestions::MAX_WITHOUT_THREAD_A_DAY {
            let made = suggest(&pool, &json!({ "title": format!("Errand number {n}"), "source": source }), &ctx).await;
            assert!(made.success, "{n}: {:?}", made.error);
        }
        let one_more = suggest(&pool, &json!({ "title": "One errand too many", "source": source }), &ctx).await;
        assert!(!one_more.success);
        assert_eq!(suggestions::list_open(&pool).await.unwrap().len() as i64, suggestions::MAX_WITHOUT_THREAD_A_DAY);
    }

    async fn skill(pool: &PgPool, id: &str, owner: &str, prompt: Option<&str>, enabled: bool) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, description, owner, agent, triggers, enabled) \
             VALUES ($1, $1, 'Keeps a count of what you drink.', $2, $3, '[\"manual\",\"message\"]', $4)",
        )
        .bind(id)
        .bind(owner)
        .bind(prompt)
        .bind(enabled)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Only the owner's own skills take a spoken request: on, with a prompt,
    /// and not the ones that came with the server. A request for one starts
    /// its run with the words as the message.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_request_goes_to_one_of_their_own_skills(pool: PgPool) {
        skill(&pool, "water-log", "user", Some("Log what they drank."), true).await;
        skill(&pool, "trip-budget", "ai", Some("Add the spend."), true).await;
        skill(&pool, "morning-brief", "system", Some("Write the brief."), true).await;
        skill(&pool, "old-log", "user", Some("Log it."), false).await;
        skill(&pool, "water-chart", "user", None, true).await;

        let listed = tell(&pool, None, &json!({})).await;
        let names: Vec<&str> = listed.data["skills"].as_array().unwrap().iter().filter_map(|s| s["skill"].as_str()).collect();
        assert_eq!(names, ["trip-budget", "water-log"]);

        for not_theirs in ["morning-brief", "old-log", "water-chart", "nothing"] {
            let refused = tell(&pool, None, &json!({ "skill": not_theirs, "request": "log two glasses of water" })).await;
            assert!(!refused.success, "{not_theirs} should be refused");
        }
        assert!(!tell(&pool, None, &json!({ "skill": "water-log" })).await.success, "a request is needed");

        let started = tell(&pool, None, &json!({ "skill": "water-log", "request": "log two glasses of water" })).await;
        assert!(started.success, "{:?}", started.error);
        let mut said: Option<String> = None;
        for _ in 0..100 {
            said = crate::scheduler::skills::last_run(&pool, "water-log").await.unwrap().and_then(|r| r.message);
            if said.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(said.as_deref(), Some("log two glasses of water"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn it_needs_a_title_and_a_real_record(pool: PgPool) {
        let ctx = ToolContext::default();
        assert!(!suggest(&pool, &json!({ "source": "/record/communication_transcription/tr_1" }), &ctx).await.success);
        assert!(!suggest(&pool, &json!({ "title": "Bring the charger" }), &ctx).await.success);
        let made_up = json!({ "title": "Bring the charger", "source": "/record/communication_transcription/tr_none" });
        assert!(!suggest(&pool, &made_up, &ctx).await.success);
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }
}
