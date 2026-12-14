//! The `skill` tool: list, get, setup, edit, run and delete, chosen by its
//! `action`. Setup lives in `skill_setup`; the rest wrap the same core
//! helpers the HTTP layer uses in `crate::scheduler::skills` +
//! `crate::skill_runner`.
//!
//! System-row edit/delete protection is enforced inside the core helpers, so
//! these can just forward user input. The tool layer's job is parameter
//! validation and shaping the JSON response the LLM will see.

use sqlx::PgPool;

use super::executor::{ToolContext, ToolError, ToolResult};
use crate::skill_runner::{SkillRunStatus, RunnerDeps};
use crate::scheduler::skills;
use crate::server::yjs::YjsState;
use virtues_registry::tools::SKILL_READ_ACTIONS;

/// The `skill` tool's `action`.
pub fn action(arguments: &serde_json::Value) -> Option<&str> {
    arguments.get("action").and_then(|v| v.as_str())
}

/// Whether the call only reads (list or get).
pub fn is_read(arguments: &serde_json::Value) -> bool {
    action(arguments).is_some_and(|a| SKILL_READ_ACTIONS.contains(&a))
}

/// Run one `skill` call. A running skill may only read: it runs ungated,
/// with nobody present to approve a change, so its own tool list offers list
/// and get and this refuses anything else whatever the list says.
pub async fn execute(
    pool: &PgPool,
    yjs: Option<&YjsState>,
    arguments: serde_json::Value,
    context: &ToolContext,
) -> Result<ToolResult, ToolError> {
    let Some(action) = action(&arguments).map(str::to_string) else {
        return Err(ToolError::InvalidParameters(
            "action is required: list, get, setup, edit, run or delete".into(),
        ));
    };
    if context.skill_id.is_some() && !SKILL_READ_ACTIONS.contains(&action.as_str()) {
        return Err(ToolError::InvalidParameters(format!(
            "a running skill may list and get skills, not {action} them"
        )));
    }
    let mut arguments = arguments;
    if let Some(args) = arguments.as_object_mut() {
        args.remove("action");
    }
    match action.as_str() {
        "list" => list_skills(pool, arguments).await,
        "get" => get_skill(pool, arguments).await,
        "setup" => super::skill_setup::execute(pool, arguments).await,
        "edit" => edit_skill(pool, arguments).await,
        "delete" => delete_skill(pool, arguments).await,
        "run" => {
            let yjs = yjs.ok_or_else(|| {
                ToolError::ExecutionFailed("running a skill needs YjsState; this executor was built without it".into())
            })?;
            run_skill(pool, yjs, arguments, context).await
        }
        other => Err(ToolError::InvalidParameters(format!(
            "unknown action {other:?}: use list, get, setup, edit, run or delete"
        ))),
    }
}

fn map_err(e: crate::error::Error) -> ToolError {
    match e {
        crate::error::Error::NotFound(msg) => {
            ToolError::ExecutionFailed(format!("not found: {msg}"))
        }
        crate::error::Error::InvalidInput(msg) => ToolError::InvalidParameters(msg),
        other => ToolError::ExecutionFailed(other.to_string()),
    }
}

/// list: a lightweight array of actions with their last run.
///
/// Optional filters:
/// - `owner`: `"system"` or `"user"`
/// - `enabled`: bool
/// - `trigger`: one of `cron|manual|tool|webhook|message`
pub async fn list_skills(
    pool: &PgPool,
    arguments: serde_json::Value,
) -> Result<ToolResult, ToolError> {
    let owner_filter = arguments.get("owner").and_then(|v| v.as_str());
    let enabled_filter = arguments.get("enabled").and_then(|v| v.as_bool());
    let trigger_filter = arguments.get("trigger").and_then(|v| v.as_str());

    let include_archived = arguments
        .get("include_archived")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let all = skills::get_all_skills(pool).await.map_err(map_err)?;
    let mut items = Vec::with_capacity(all.len());
    for a in all {
        // Archived skills (lifecycle complete) are hidden by default —
        // the list holds living things.
        if a.archived_at.is_some() && !include_archived {
            continue;
        }
        if let Some(o) = owner_filter {
            if a.owner != o {
                continue;
            }
        }
        if let Some(e) = enabled_filter {
            if a.enabled != e {
                continue;
            }
        }
        if let Some(t) = trigger_filter {
            if !a.triggers.iter().any(|x| x == t) {
                continue;
            }
        }
        let last = skills::last_run(pool, &a.id).await.ok().flatten();
        items.push(serde_json::json!({
            "id": a.id,
            "name": a.name,
            "owner": a.owner,
            "enabled": a.enabled,
            "schedule": a.schedule,
            "triggers": a.triggers,
            "last_run": last.map(|r| serde_json::json!({
                "status": r.status,
                "started_at": r.started_at,
                "completed_at": r.completed_at,
                "error": r.error,
                "summary": r.result_summary,
            })),
        }));
    }

    Ok(ToolResult::success(serde_json::json!({
        "count": items.len(),
        "actions": items,
    })))
}

/// get: a single action with its last 10 runs inlined.
pub async fn get_skill(
    pool: &PgPool,
    arguments: serde_json::Value,
) -> Result<ToolResult, ToolError> {
    let id = arguments
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidParameters("id is required".into()))?;

    let action = skills::get_skill(pool, id).await.map_err(map_err)?;
    let runs = skills::query_runs(pool, Some(id), None, 10)
        .await
        .map_err(map_err)?;
    // What a person can set, each with its value, so the model can change
    // one with `edit` by its exact name.
    let (settings, settings_notes) = crate::skill_templates::settings::describe(
        &crate::skill_templates::declared_settings(id),
        action.config.get("settings"),
    );

    Ok(ToolResult::success(serde_json::json!({
        "action": action,
        "settings": settings,
        "settings_notes": settings_notes,
        "recent_runs": runs,
    })))
}

/// edit: a partial update. System rows accept only `enabled`,
/// `schedule`, `config`, `memory`; user rows accept all fields.
pub async fn edit_skill(
    pool: &PgPool,
    arguments: serde_json::Value,
) -> Result<ToolResult, ToolError> {
    let id = arguments
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidParameters("id is required".into()))?;
    let patch = arguments
        .get("patch")
        .cloned()
        .ok_or_else(|| ToolError::InvalidParameters("patch is required".into()))?;

    // What a skill is changes through setup, by its name, which writes its
    // file. `edit` sets only what the box keeps beside the file, which
    // includes the values of its settings.
    if let Some(key) = patch.as_object().and_then(|p| p.keys().find(|k| !matches!(k.as_str(), "enabled" | "memory" | "settings"))) {
        return Err(ToolError::InvalidParameters(format!(
            "`{key}` is part of what the skill is: change it with setup and the skill's name. `edit` takes `enabled`, `memory` and `settings`."
        )));
    }
    let updated = skills::update_skill(pool, id, &patch)
        .await
        .map_err(map_err)?;
    Ok(ToolResult::success(serde_json::json!({
        "action": updated,
    })))
}

/// delete: remove a user-owned action. System rows are refused.
pub async fn delete_skill(
    pool: &PgPool,
    arguments: serde_json::Value,
) -> Result<ToolResult, ToolError> {
    let id = arguments
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidParameters("id is required".into()))?;

    // Full teardown (row + on-disk folder) lives in `skills::delete_skill`.
    // The tool keeps the skill's data by default — dropping owned tables is a
    // user decision made on the delete confirm, not something the model does.
    skills::delete_skill(pool, id, false)
        .await
        .map_err(map_err)?;

    Ok(ToolResult::success(serde_json::json!({
        "deleted": true,
        "id": id,
    })))
}

/// The trigger a run action runs under. The owner typing
/// `virtues skill run` is a manual run, the same as the app's Run button;
/// the model calling the tool from chat is `tool`, which a skill has to
/// opt into (sync skills allow only `cron` and `manual`).
fn run_trigger(context: &ToolContext) -> &'static str {
    if context.console {
        "manual"
    } else {
        "tool"
    }
}

/// run: dispatch an action now, under [`run_trigger`].
/// Optional `payload` is forwarded to the runner; optional `date` goes into
/// the payload as `date` for actions that accept a date override (e.g.
/// `day_summary_eod`). It is never written to the row, so it lasts one run.
pub async fn run_skill(
    pool: &PgPool,
    yjs: &YjsState,
    arguments: serde_json::Value,
    context: &ToolContext,
) -> Result<ToolResult, ToolError> {
    let id = arguments
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolError::InvalidParameters("id is required".into()))?;

    let payload = with_date(arguments.get("payload").cloned(), arguments.get("date").and_then(|v| v.as_str()));

    let deps = RunnerDeps {
        db: pool.clone(),
        yjs: yjs.clone(),
    };

    let result = crate::skill_runner::run_skill(&deps, id, run_trigger(context), payload.as_ref())
        .await
        .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;

    let status_label = match result.status {
        SkillRunStatus::Success => "success",
        SkillRunStatus::Skipped => "skipped",
        SkillRunStatus::Failed => "error",
        SkillRunStatus::BudgetExceeded => "budget_exceeded",
        SkillRunStatus::NotFound => "not_found",
        SkillRunStatus::Forbidden => "forbidden",
        // Tool-call dispatch awaits the full run via `run_skill`, never
        // `run_skill_detached`, so this arm is unreachable in practice.
        SkillRunStatus::Running => "running",
    };

    Ok(ToolResult::success(serde_json::json!({
        "run_id": result.run_id,
        "status": status_label,
        "summary": result.summary,
        "error": result.error,
    })))
}

/// The run's payload with a date override added. The runner saves a run's
/// returned config to `state` only, so an override written to the row's
/// `config` would stay there and pin every later scheduled run to that day.
fn with_date(payload: Option<serde_json::Value>, date: Option<&str>) -> Option<serde_json::Value> {
    let Some(date) = date else { return payload };
    let mut obj = match payload {
        Some(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    obj.insert("date".to_string(), serde_json::json!(date));
    Some(serde_json::Value::Object(obj))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_override_rides_in_the_payload() {
        assert_eq!(with_date(None, None), None);
        assert_eq!(with_date(None, Some("2026-03-02")), Some(serde_json::json!({ "date": "2026-03-02" })));
        assert_eq!(
            with_date(Some(serde_json::json!({ "x": 1 })), Some("2026-03-02")),
            Some(serde_json::json!({ "x": 1, "date": "2026-03-02" }))
        );
    }

    #[test]
    fn the_console_runs_an_skill_manually() {
        let console = ToolContext { console: true, ..Default::default() };
        assert_eq!(run_trigger(&console), "manual");
    }

    #[test]
    fn chat_runs_an_skill_as_a_tool() {
        assert_eq!(run_trigger(&ToolContext::default()), "tool");
    }
    /// `edit` takes settings values and passes them to the row's check,
    /// which refuses a name the skill does not declare. A key that is part
    /// of the file is still sent to setup.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn edit_takes_settings_and_the_row_checks_them(pool: sqlx::PgPool) {
        sqlx::query("INSERT INTO app_skills (id, name, owner, agent) VALUES ('trip', 'trip', 'user', 'x')")
            .execute(&pool)
            .await
            .unwrap();
        let refused = edit_skill(&pool, serde_json::json!({ "id": "trip", "patch": { "settings": { "town": "Elmridge" } } })).await.unwrap_err();
        assert!(refused.to_string().contains("`town` is not a setting"), "{refused}");
        let file_key = edit_skill(&pool, serde_json::json!({ "id": "trip", "patch": { "agent": "y" } })).await.unwrap_err();
        assert!(file_key.to_string().contains("setup"), "{file_key}");
    }
}
