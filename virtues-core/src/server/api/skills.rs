//! Skills, their runs, credentials and sources, plus the admin and
//! developer surfaces.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json,
    Router,
};
use serde::{Deserialize, Serialize};

use super::error_response;
use crate::error::Error;
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
/// A skill's id from the path, as its row has it now. An id from before ids
/// became skill names, which a paired phone, a page or a pin still holds,
/// resolves to the current one (`scheduler::skills::current_id`).
pub struct SkillIdPath(pub String);

#[axum::async_trait]
impl<S> axum::extract::FromRequestParts<S> for SkillIdPath
where
    sqlx::PgPool: axum::extract::FromRef<S>,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(id) = Path::<String>::from_request_parts(parts, state).await.map_err(IntoResponse::into_response)?;
        let pool = <sqlx::PgPool as axum::extract::FromRef<S>>::from_ref(state);
        crate::scheduler::skills::current_id(&pool, &id)
            .await
            .map(SkillIdPath)
            .map_err(IntoResponse::into_response)
    }
}

/// One skill's routes, under `/api/skills/:id`.
fn one_skill_routes(router: Router<AppState>) -> Router<AppState> {
    let prefix = "/api/skills";
    let router = router
            .route(
                &format!("{prefix}/:id"),
                get(get_skill_handler).patch(patch_skill_handler).delete(delete_skill_handler),
            )
            .route(&format!("{prefix}/:id/run"), post(trigger_skill_handler))
            // The owner opened the skill's page, which clears its "new" Inbox item.
            .route(&format!("{prefix}/:id/seen"), post(skill_seen_handler))
            .route(&format!("{prefix}/:id/message"), post(message_skill_handler))
            .route(&format!("{prefix}/:id/data"), get(get_skill_data_handler))
            // Read the skill's own code. Read-only, owner-authed like everything
            // in this group; see api/skill_source.rs for why it guards harder
            // than the view server does.
            .route(&format!("{prefix}/:id/source"), get(crate::api::skill_source::list_handler))
            .route(&format!("{prefix}/:id/source/*path"), get(crate::api::skill_source::file_handler))
            .route(&format!("{prefix}/:id/fork"), post(crate::api::skill_source::fork_handler))
            .route(&format!("{prefix}/:id/runs"), get(list_skill_runs_handler))
            .route(&format!("{prefix}/:id/log"), get(skill_log_handler))
            .route(&format!("{prefix}/:id/pages"), get(skill_pages_handler));
    // The view token — AUTHENTICATED. The app mints a short-lived per-skill
    // token and passes it into the frame's `src` (?vt=). It is the gate on the
    // whole view data door (skill_views.rs).
    router
        .route("/api/skills/:id/view-token", get(crate::server::skill_views::mint_view_token_handler))
}

pub fn routes() -> Router<AppState> {
    one_skill_routes(Router::new())
        // ─── Source OAuth + API-key connect flows ────────────────────
        // Device pairing (iOS / Mac / sensor) lives at /api/pair/* (server/mod.rs).
        .route(
            "/api/connect/:source_id/start",
            post(crate::api::source_auth::oauth_start_handler),
        )
        .route(
            "/api/connect/:source_id/complete",
            post(crate::api::source_auth::apikey_complete_handler),
        )
        .route(
            "/api/connect/:source_id/browser",
            get(crate::api::source_auth::browser_signin_state_handler)
                .post(crate::api::source_auth::browser_signin_handler),
        )
        .route(
            "/oauth/callback",
            get(crate::api::source_auth::oauth_callback_handler),
        )
        // Every skill.
        .route("/api/skills", get(list_skills_handler))
        // Chat-export upload (one-time import). Per-route body limit
        // overrides the router-wide 260MB cap: a ChatGPT zip carries every
        // uploaded file and image, and runs to gigabytes.
        .route(
            "/api/chat-import/upload",
            post(chat_import_upload_handler).layer(DefaultBodyLimit::max(CHAT_IMPORT_MAX_BYTES)),
        )
        .route("/api/chat-import/status", get(chat_import_status_handler))
        .route("/api/runs", get(list_runs_handler))
        // Credentials API
        .route("/api/credentials", get(list_credentials_handler))
        .route(
            "/api/credentials/:id",
            patch(patch_credential_handler).delete(delete_credential_handler),
        )
        // Source catalog (drives the Sources tile grid)
        .route("/api/sources", get(list_sources_handler))
        // Admin API — LLM-authoring on-ramp for new actions
        .route("/api/admin/reconcile", post(admin_reconcile_handler))
        // Developer API
        .route("/api/developer/sql", post(execute_sql_handler))
        .route("/api/developer/tables", get(list_tables_handler))
}


// ============================================================================
// Actions + runs API
// ============================================================================

/// Optional body for manual trigger — forwarded as the action payload.
#[derive(Debug, Deserialize, Default)]
pub struct TriggerSkillBody {
    #[serde(default)]
    pub payload: Option<serde_json::Value>,
}

/// Manually trigger an action run.
pub async fn trigger_skill_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
    body: Option<Json<TriggerSkillBody>>,
) -> Response {
    let payload = body.and_then(|Json(b)| b.payload);

    let deps = crate::skill_runner::RunnerDeps {
        db: state.db.pool().clone(),
        yjs: state.yjs_state.clone(),
    };

    // Detach the heavy phase (subprocess + agent) onto a tokio task so a
    // client disconnect can't drop the future mid-run and leave the row
    // stuck in `running`. The handler returns 202 with the run_id as soon
    // as the row is created; the UI polls `app_skill_runs` for the final
    // status.
    let result = match crate::skill_runner::run_skill_detached(
        &deps,
        &skill_id,
        "manual",
        payload.as_ref(),
    )
    .await
    {
        Ok(r) => r,
        Err(e) => return error_response(e),
    };

    run_status_response(result, &skill_id)
}

/// The largest chat export the upload takes.
const CHAT_IMPORT_MAX_BYTES: usize = 4 * 1024 * 1024 * 1024;

/// POST /api/chat-import/upload — multipart upload of a Claude or ChatGPT
/// conversation export: the zip the site emails, or a conversations JSON file
/// from inside it. The file streams into the staging folder, so a large
/// export never sits in memory, and the `chat_import` action starts in the
/// background. The response is 202 with the run id; the UI follows the run in
/// `/api/runs?skill_id=chat-import` for its summary or error.
pub async fn chat_import_upload_handler(
    State(state): State<AppState>,
    mut multipart: axum::extract::Multipart,
) -> Response {
    let staged = match super::imports::stage_upload(
        &mut multipart,
        "chat-import",
        "This file is larger than 4 GB. Upload the conversations.json from inside the zip instead.",
        &[],
    )
    .await
    {
        Ok(s) => s,
        Err(e) => return error_response(e),
    };
    super::imports::start_import(&state, "chat-import", staged).await
}

/// One chat site's history on this server: the months that have messages,
/// oldest first.
#[derive(Debug, Serialize)]
pub struct ChatHistory {
    pub provider: String,
    pub months: Vec<ChatMonth>,
}

#[derive(Debug, Serialize)]
pub struct ChatMonth {
    /// `YYYY-MM`, in UTC.
    pub month: String,
    pub messages: i64,
}

/// GET /api/chat-import/status — what has arrived from other AI chat sites,
/// by site and month: the rows the export import (`chat_import`) and the
/// live syncs (`grok_chats`) wrote. Setup's chats step reads it to say which
/// sites are in and over what span.
pub async fn chat_import_status_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<ChatHistory>>, Error> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT provider, to_char(date_trunc('month', occurred_at AT TIME ZONE 'UTC'), 'YYYY-MM'), \
                count(*)::bigint \
           FROM data_content_conversation \
          WHERE source_table IN ('chat_import', 'grok_chats') \
          GROUP BY 1, 2 \
          ORDER BY 1, 2",
    )
    .fetch_all(state.db.pool())
    .await
    .map_err(|e| Error::Database(format!("read imported chat months: {e}")))?;

    let mut out: Vec<ChatHistory> = Vec::new();
    for (provider, month, messages) in rows {
        match out.last_mut() {
            Some(h) if h.provider == provider => h.months.push(ChatMonth { month, messages }),
            _ => out.push(ChatHistory {
                provider,
                months: vec![ChatMonth { month, messages }],
            }),
        }
    }
    Ok(Json(out))
}


/// List all actions with their latest run status.
pub async fn list_skills_handler(State(state): State<AppState>) -> Response {
    let pool = state.db.pool();

    let rows = sqlx::query(
        r#"SELECT
            t.id, t.owner, t.name, t.description, t.agent, t.schedule,
            t.enabled, t.config, t.triggers,
            t.memory, t.credential_id, t.device_id,
            t.command,
            t.until, t.archived_at, t.watch,
            t.next_due_at, t.last_slot_at,
            t.created_at, t.updated_at,
            r.status AS last_run_status,
            r.started_at AS last_run_at,
            r.records_processed AS last_run_records,
            r.error AS last_run_error,
            r.result_summary AS last_run_summary,
            -- The card's pulse and its excerpt, fetched with the row instead
            -- of by the client afterwards. The list was firing two extra
            -- requests PER SKILL — around fifty on a page — for two small
            -- facts that the database can hand over in the same pass.
            p.pulse,
            s.summary AS last_success_summary,
            s.page AS last_success_page,
            w.cost_micros AS spend_week_micros
           FROM app_skills t
           LEFT JOIN LATERAL (
               SELECT array_agg(status ORDER BY started_at DESC) AS pulse
                 FROM (SELECT status, started_at FROM app_skill_runs
                        WHERE skill_id = t.id
                        ORDER BY started_at DESC LIMIT 10) recent
           ) p ON TRUE
           -- The latest run that left something to show: what it said, and
           -- the page it wrote when it wrote one. A run that wrote several
           -- names the one it made over one it changed, then the newest.
           LEFT JOIN LATERAL (
               SELECT sr.result_summary AS summary, pg.title AS page
                 FROM app_skill_runs sr
                 LEFT JOIN LATERAL (
                     SELECT p.title
                       FROM app_skill_run_outputs o
                       JOIN app_pages p ON p.id = o.ref_id AND p.deleted_at IS NULL
                      WHERE o.run_id = sr.id AND o.kind = 'page'
                      ORDER BY (o.change = 'made') DESC, o.created_at DESC
                      LIMIT 1
                 ) pg ON TRUE
                WHERE sr.skill_id = t.id AND sr.status = 'success'
                  AND (btrim(coalesce(sr.result_summary, '')) <> '' OR pg.title IS NOT NULL)
                ORDER BY sr.started_at DESC LIMIT 1
           ) s ON TRUE
           -- What this skill has actually spent on AI in the last week.
           -- Deterministic skills (every sync, every indexer) sum to zero,
           -- which is the point: the number only appears where something is
           -- burning money, so an AI-authored skill that runs hourly on a big
           -- model is visible as such before the bill is.
           --
           -- Joined through the run, the same path `spend_micros_last_day`
           -- takes for the cap. The `::bigint` cast is load-bearing —
           -- SUM(bigint) is NUMERIC in Postgres and sqlx will not decode that
           -- as i64.
           LEFT JOIN LATERAL (
               SELECT COALESCE(SUM(c.cost_micros), 0)::bigint AS cost_micros
                 FROM app_ai_calls c
                 JOIN app_skill_runs ar ON ar.id = c.skill_run_id
                WHERE ar.skill_id = t.id
                  AND c.created_at > now() - interval '7 days'
           ) w ON TRUE
           LEFT JOIN app_skill_runs r ON r.id = (
               SELECT id FROM app_skill_runs
               WHERE skill_id = t.id
               ORDER BY created_at DESC LIMIT 1
           )
           ORDER BY t.name"#,
    )
    .fetch_all(pool)
    .await;

    match rows {
        Ok(rows) => {
            use sqlx::Row;
            let actions: Vec<serde_json::Value> = rows
                .iter()
                .map(|r| {
                    let id: String = r.try_get("id").unwrap_or_default();
                    let owner: String = r.try_get("owner").unwrap_or_else(|_| "user".to_string());
                    let name: String = r.try_get("name").unwrap_or_default();
                    let description: Option<String> = r.try_get("description").unwrap_or(None);
                    let agent: Option<String> = r.try_get("agent").unwrap_or(None);
                    let cron: Option<String> = r.try_get("schedule").unwrap_or(None);
                    let enabled: bool = r.try_get("enabled").unwrap_or(false);
                    // `config`/`triggers` are JSONB — decode straight to a Value
                    // (decoding to String fails and the `unwrap_or` swallowed it,
                    // so every action came back with empty config/triggers).
                    let config: serde_json::Value =
                        r.try_get("config").unwrap_or_else(|_| serde_json::json!({}));
                    let triggers_val: serde_json::Value =
                        r.try_get("triggers").unwrap_or_else(|_| serde_json::json!([]));
                    let triggers: Vec<String> =
                        serde_json::from_value(triggers_val).unwrap_or_default();
                    let memory: Option<String> = r.try_get("memory").unwrap_or(None);
                    let credential_id: Option<String> = r.try_get("credential_id").unwrap_or(None);
                    let device_id: Option<String> = r.try_get("device_id").unwrap_or(None);
                    let command_raw: Option<String> = r.try_get("command").unwrap_or(None);
                    let command: Option<Vec<String>> = command_raw
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok());
                    let until: Option<String> = r.try_get("until").unwrap_or(None);
                    let watch: Option<serde_json::Value> = r.try_get("watch").unwrap_or(None);
                    let archived_at: Option<chrono::DateTime<chrono::Utc>> =
                        r.try_get("archived_at").unwrap_or(None);
                    let next_due_at: Option<chrono::DateTime<chrono::Utc>> =
                        r.try_get("next_due_at").unwrap_or(None);
                    let last_slot_at: Option<chrono::DateTime<chrono::Utc>> =
                        r.try_get("last_slot_at").unwrap_or(None);
                    let has_view = crate::server::skill_views::view_for(&id).is_some();
                    let origin = crate::scheduler::skills::origin_of(
                        &owner,
                        credential_id.is_some() || device_id.is_some(),
                    );
                    let kind =
                        crate::scheduler::skills::kind_of(has_view, command.as_ref().is_some_and(|c| !c.is_empty()));
                    // TIMESTAMPTZ columns decode to DateTime<Utc>; serde emits
                    // RFC3339 in the JSON. Reading them as String failed (empty).
                    let created: chrono::DateTime<chrono::Utc> =
                        r.try_get("created_at").unwrap_or_else(|_| chrono::Utc::now());
                    let updated: chrono::DateTime<chrono::Utc> =
                        r.try_get("updated_at").unwrap_or_else(|_| chrono::Utc::now());

                    let pulse: Vec<String> = r
                        .try_get::<Option<Vec<String>>, _>("pulse")
                        .unwrap_or(None)
                        .unwrap_or_default();
                    let last_success_summary: Option<String> =
                        r.try_get("last_success_summary").unwrap_or(None);
                    let last_success_page: Option<String> = r.try_get("last_success_page").unwrap_or(None);
                    // The SQL COALESCEs to 0, so a real "spent nothing" arrives
                    // as 0 and NULL can only mean the decode failed. Those must
                    // not collapse into each other: this is a money figure, and
                    // a silently-zero money column reads as good news. So it
                    // stays Option — null travels to the client as "unknown" —
                    // and a failure says so once per list rather than never.
                    let spend_week_micros: Option<i64> =
                        match r.try_get::<Option<i64>, _>("spend_week_micros") {
                            Ok(v) => v,
                            Err(e) => {
                                tracing::warn!(skill_id = %id, error = %e,
                                    "could not decode skill weekly spend");
                                None
                            }
                        };
                    let last_run_status: Option<String> =
                        r.try_get("last_run_status").unwrap_or(None);
                    let last_run = last_run_status.map(|s| {
                        let at: Option<chrono::DateTime<chrono::Utc>> =
                            r.try_get("last_run_at").unwrap_or(None);
                        let records: Option<i64> = r.try_get("last_run_records").unwrap_or(None);
                        let err: Option<String> = r.try_get("last_run_error").unwrap_or(None);
                        let sum: Option<String> = r.try_get("last_run_summary").unwrap_or(None);
                        serde_json::json!({
                            "status": s,
                            "started_at": at,
                            "records_processed": records,
                            "error": err,
                            "summary": sum,
                        })
                    });

                    serde_json::json!({
                        "id": id,
                        "owner": owner,
                        "name": name,
                        "description": description,
                        "agent": agent,
                        "schedule": cron,
                        "enabled": enabled,
                        "config": config,
                        "triggers": triggers,
                        "memory": memory,
                        "credential_id": credential_id,
                        "device_id": device_id,
                        "origin": origin,
                        "kind": kind,
                        "command": command,
                        "until": until,
                        "watch": watch,
                        "archived_at": archived_at,
                        "next_due_at": next_due_at,
                        "last_slot_at": last_slot_at,
                        "has_face": has_view,
                        "has_view": has_view,
                        "pulse": pulse,
                        "last_success_summary": last_success_summary,
                        "last_success_page": last_success_page,
                        "spend_week_micros": spend_week_micros,
                        "created_at": created,
                        "updated_at": updated,
                        "last_run": last_run,
                    })
                })
                .collect();

            (StatusCode::OK, Json(actions)).into_response()
        }
        Err(e) => error_response(e.into()),
    }
}

/// One shape for "a run was requested" — shared by the manual-run and the
/// message handlers so the two can never disagree about what a status means.
pub(crate) fn run_status_response(
    result: crate::skill_runner::SkillRunResult,
    skill_id: &str,
) -> Response {
    use crate::skill_runner::SkillRunStatus;
    let (status_code, status_label) = match result.status {
        SkillRunStatus::Running => (StatusCode::ACCEPTED, "running"),
        SkillRunStatus::Success => (StatusCode::OK, "success"),
        SkillRunStatus::Skipped => (StatusCode::OK, "skipped"),
        SkillRunStatus::Failed => (StatusCode::INTERNAL_SERVER_ERROR, "error"),
        // Not an error: a ceiling the owner set was reached. 200 so the UI
        // renders the run and its explanation rather than a failure toast.
        SkillRunStatus::BudgetExceeded => (StatusCode::OK, "budget_exceeded"),
        SkillRunStatus::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        SkillRunStatus::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
    };
    (
        status_code,
        Json(serde_json::json!({
            "run_id": result.run_id,
            "skill_id": skill_id,
            "status": status_label,
            "summary": result.summary,
            "error": result.error,
        })),
    )
        .into_response()
}

/// GET /api/skills/:id/pages — the pages this skill's runs wrote, newest
/// first, for its page to show what it made.
pub async fn skill_pages_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
) -> Result<Json<Vec<crate::scheduler::skills::SkillPage>>, Error> {
    Ok(Json(crate::scheduler::skills::skill_pages(state.db.pool(), &skill_id, 30).await?))
}

/// GET /api/skills/:id/log — the run log with identical outcomes collapsed.
///
/// 99% of run history on a real box is "the machine ticked and there was
/// nothing to do": transcription_resolution alone wrote 1,294 runs in a week,
/// every one of them a successful no-op. A raw list is unreadable, and worse,
/// it hides things — 3,449 consecutive errors sat in this box's history behind
/// a window of recent successes.
///
/// So consecutive runs sharing an outcome become one row with a count. The
/// grouping is mechanical, not semantic: same status, same summary, same
/// message. Nothing here decides what "did nothing" means, which is good,
/// because `records_processed = 0` does not reliably mean it. A skill whose
/// output varies — any agent, every message exchange — never collapses at all.
pub async fn skill_log_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
    axum::extract::Query(q): axum::extract::Query<RunsQuery>,
) -> Result<Json<Vec<crate::scheduler::skills::LogEntry>>, Error> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    Ok(Json(
        crate::scheduler::skills::collapsed_log(state.db.pool(), &skill_id, limit).await?,
    ))
}

/// POST /api/skills/:id/message — say something to a skill.
///
/// The sixth wake. Until this existed every trigger was the box acting on
/// itself — a clock, a poll, a device, a tool call — and a person could turn an
/// skill on, off, or run it, but could not tell it anything.
pub async fn message_skill_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let text = body
        .get("message")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(text) = text else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "message is required" })),
        )
            .into_response();
    };

    let deps = crate::skill_runner::RunnerDeps {
        db: state.db.pool().clone(),
        yjs: state.yjs_state.clone(),
    };
    // Detached, like the manual-run handler: a long agent turn must not hang on
    // the client staying connected. The run row exists before this returns, so
    // the UI can show the exchange immediately.
    let payload = serde_json::json!({ "message": text });
    match crate::skill_runner::run_skill_detached(&deps, &skill_id, "message", Some(&payload))
        .await
    {
        Ok(result) => run_status_response(result, &skill_id),
        Err(e) => error_response(e),
    }
}

/// The keys a skill declares (`secrets = [...]` in its manifest), each with
/// whether the owner has set it. Names only: a value never leaves the box here.
async fn declared_secrets_status(pool: &sqlx::PgPool, skill_id: &str) -> anyhow::Result<Vec<serde_json::Value>> {
    let declared = crate::skill_templates::declared_secrets(skill_id);
    if declared.is_empty() {
        return Ok(Vec::new());
    }
    let set: std::collections::HashSet<String> = crate::secrets::list(pool, crate::secrets::Kind::Env)
        .await?
        .into_iter()
        .map(|n| n.key)
        .collect();
    Ok(declared
        .into_iter()
        .map(|name| {
            let is_set = set.contains(&name);
            serde_json::json!({ "name": name, "is_set": is_set })
        })
        .collect())
}

/// One skill as the app reads it: its row, with what the row cannot say on
/// its own (whose it is, what kind of thing it is, whether it has a view, the
/// keys it names and its last run). The GET and the PATCH both answer with
/// this, so a page that takes the PATCH reply as the skill loses nothing.
async fn skill_detail(pool: &sqlx::PgPool, action: &crate::scheduler::skills::Skill) -> Result<serde_json::Value, Error> {
    // A failed read is an error here. Answering with no last run would say
    // the skill never ran.
    let last_run = crate::scheduler::skills::last_run(pool, &action.id).await?;
    let secrets = declared_secrets_status(pool, &action.id)
        .await
        .map_err(|e| Error::Other(format!("{e:#}")))?;
    let has_view = crate::server::skill_views::view_for(&action.id).is_some();
    let (settings, settings_notes) = crate::skill_templates::settings::describe(
        &crate::skill_templates::declared_settings(&action.id),
        action.config.get("settings"),
    );
    Ok(serde_json::json!({
        "id": action.id,
        "owner": action.owner,
        "name": action.name,
        "description": action.description,
        "agent": action.agent,
        "schedule": action.schedule,
        "enabled": action.enabled,
        "config": action.config,
        "triggers": action.triggers,
        "memory": action.memory,
        "command": action.command,
        "credential_id": action.credential_id,
        "device_id": action.device_id,
        "origin": crate::scheduler::skills::derived_origin(action),
        "kind": crate::scheduler::skills::derived_kind(action, has_view),
        "until": action.until,
        "watch": action.watch,
        "archived_at": action.archived_at,
        "next_due_at": action.next_due_at,
        "last_slot_at": action.last_slot_at,
        "has_face": has_view,
        "has_view": has_view,
        "has_override": action.has_override,
        "override_notes": crate::skill_templates::override_notes(&action.id),
        "settings": settings,
        "settings_notes": settings_notes,
        "secrets": secrets,
        "created_at": action.created_at,
        "updated_at": action.updated_at,
        "last_run": last_run,
    }))
}

/// GET /api/skills/:id — single skill with its last run inlined.
pub async fn get_skill_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
) -> Response {
    let pool = state.db.pool();
    match crate::scheduler::skills::get_skill(pool, &skill_id).await {
        Ok(action) => match skill_detail(pool, &action).await {
            Ok(detail) => (StatusCode::OK, Json(detail)).into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response(),
        },
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// POST /api/skills/:id/seen — the owner opened the skill's page.
pub async fn skill_seen_handler(State(state): State<AppState>, SkillIdPath(skill_id): SkillIdPath) -> Result<StatusCode, Error> {
    crate::scheduler::skills::mark_seen(state.db.pool(), &skill_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// PATCH /api/skills/:id — partial update. Enforces system-owner guard.
pub async fn patch_skill_handler(
    State(state): State<AppState>,
    caller: Option<axum::Extension<crate::console_socket::ConsoleCaller>>,
    SkillIdPath(skill_id): SkillIdPath,
    Json(patch): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Error> {
    // An outside agent reaches this route for `virtues skill enable` and
    // nothing else (`console_socket::agent_may`): it may turn a skill on
    // or off, never rewrite its schedule, config or triggers.
    if matches!(caller, Some(axum::Extension(crate::console_socket::ConsoleCaller::Agent)))
        && !agent_patch_ok(&patch)
    {
        return Err(Error::Unauthorized("an agent key may only turn a skill on or off".into()));
    }
    let pool = state.db.pool();
    let skill = crate::scheduler::skills::update_skill(pool, &skill_id, &patch).await?;
    // The row as it serializes, with the detail's fields over it. The app
    // replaces the skill it holds with this reply, so a reply without
    // `has_view` or `kind` would turn the page of a skill with a view into a
    // list of runs.
    let mut reply = serde_json::to_value(&skill).map_err(|e| Error::Other(e.to_string()))?;
    if let (Some(row), serde_json::Value::Object(detail)) = (reply.as_object_mut(), skill_detail(pool, &skill).await?) {
        row.extend(detail);
    }
    Ok(Json(reply))
}

/// An agent's patch: exactly `{"enabled": <bool>}`.
fn agent_patch_ok(patch: &serde_json::Value) -> bool {
    patch.as_object().is_some_and(|o| o.len() == 1 && o.get("enabled").is_some_and(|v| v.is_boolean()))
}

#[cfg(test)]
mod agent_patch_tests {
    use super::agent_patch_ok;
    use serde_json::json;

    #[test]
    fn an_agent_may_only_flip_enabled() {
        assert!(agent_patch_ok(&json!({ "enabled": true })));
        assert!(agent_patch_ok(&json!({ "enabled": false })));
        assert!(!agent_patch_ok(&json!({ "enabled": true, "schedule": "* * * * *" })));
        assert!(!agent_patch_ok(&json!({ "config": {} })));
        assert!(!agent_patch_ok(&json!({ "enabled": "yes" })));
        assert!(!agent_patch_ok(&json!([])));
    }
}

/// DELETE /api/skills/:id?drop_data= — delete a user-owned skill. System rows
/// refused. `drop_data=true` also drops the skill's private `skill_<slug>`
/// schema; the default keeps its data.
#[derive(Debug, Deserialize)]
pub struct DeleteSkillQuery {
    #[serde(default)]
    pub drop_data: bool,
}

pub async fn delete_skill_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
    axum::extract::Query(q): axum::extract::Query<DeleteSkillQuery>,
) -> Result<StatusCode, Error> {
    crate::scheduler::skills::delete_skill(state.db.pool(), &skill_id, q.drop_data).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /api/skills/:id/data — the tables a skill owns in its private
/// `skill_<slug>` schema, so the delete confirm can show what `drop_data`
/// would remove. Empty `tables` (and null `schema`) when it owns none.
pub async fn get_skill_data_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
) -> Result<Json<serde_json::Value>, Error> {
    let tables = crate::scheduler::skills::skill_data_tables(state.db.pool(), &skill_id).await?;
    let schema = crate::scheduler::skills::skill_schema_name(&skill_id);
    Ok(Json(serde_json::json!({ "schema": schema, "tables": tables })))
}

/// GET /api/skills/:id/runs?limit= — run history, newest first.
#[derive(Debug, Deserialize)]
pub struct RunsQuery {
    pub limit: Option<i64>,
    pub status: Option<String>,
    pub skill_id: Option<String>,
}

pub async fn list_skill_runs_handler(
    State(state): State<AppState>,
    SkillIdPath(skill_id): SkillIdPath,
    axum::extract::Query(q): axum::extract::Query<RunsQuery>,
) -> Result<Json<Vec<crate::scheduler::skills::SkillRun>>, Error> {
    let limit = q.limit.unwrap_or(20).clamp(1, 200);
    let runs = crate::scheduler::skills::query_runs(
        state.db.pool(),
        Some(&skill_id),
        q.status.as_deref(),
        limit,
    )
    .await?;
    Ok(Json(runs))
}

/// GET /api/runs?status=&skill_id=&limit= — global run history.
pub async fn list_runs_handler(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<RunsQuery>,
) -> Result<Json<Vec<crate::scheduler::skills::SkillRun>>, Error> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let runs = crate::scheduler::skills::query_runs(
        state.db.pool(),
        q.skill_id.as_deref(),
        q.status.as_deref(),
        limit,
    )
    .await?;
    Ok(Json(runs))
}

// ============================================================================
// Credentials API
// ============================================================================

/// GET /api/credentials — list all credentials (active + pending + revoked).
pub async fn list_credentials_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<crate::api::credentials::CredentialListItem>>, Error> {
    Ok(Json(crate::api::credentials::list_credentials(state.db.pool()).await?))
}

// ============================================================================
// Sources API
// ============================================================================

/// One catalog tile, derived from a `[[source]]` row in `actions/templates.toml`
/// plus live credential counts.
#[derive(Debug, Serialize)]
pub struct SourceCatalogItem {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub description: String,
    /// `'self_issued_bearer' | 'via_proxy' | 'api_key'`.
    pub auth_kind: &'static str,
    /// Number of `active` credentials (passwords) for this source.
    pub credential_count: i64,
    /// Secret names an `api_key` source expects, in manifest order. Empty for
    /// every other auth kind. Without it the connect form had to guess, and it
    /// guessed `["token"]` — so a source declaring two fields could not be
    /// connected from the UI at all.
    pub fields: Vec<String>,
    /// Where this source's code can be read. Provenance only; never an install
    /// or update path. Null for sources whose code is entirely the box's.
    pub repo: Option<String>,
    pub repo_ref: Option<String>,
    /// Record types this source can produce, by display name — "what would
    /// connecting this give me". The catalog could previously only say what a
    /// source *is*, never what it would deliver.
    pub provides: Vec<String>,
    /// The life-domains those record types fall in (`health`, `financial`, …),
    /// which is the coarser grain worth showing in a table cell.
    pub domains: Vec<String>,
    /// How to connect by logging in instead of pasting (see `SourceLogin`).
    /// The app offers it where it can open a browser window; everywhere else
    /// the form falls back to the fields.
    pub login: Option<crate::skill_templates::SourceLogin>,
}

/// GET /api/sources — catalog tiles for the Sources UI.
///
/// Reads from the `[[source]]` rows in `actions/templates.toml`. Adding a new
/// provider = a TOML edit; no code change. Frontend dispatches the Connect
/// button on `auth_kind`:
///
///   self_issued_bearer → DevicePairModal
///   via_proxy          → server-side redirect to the proxy
///   api_key            → text-input modal
pub async fn list_sources_handler(State(state): State<AppState>) -> Response {
    let pool = state.db.pool();

    let sources = crate::skill_templates::list_sources_sorted();
    let mut items = Vec::with_capacity(sources.len());

    // One COUNT query per source — cheap; the catalog has at most a handful
    // of entries even at scale.
    for s in sources {
        let credential_count: i64 = match sqlx::query_scalar(
            "SELECT COUNT(*) FROM credentials WHERE kind = 'source' AND key = $1 AND status = 'active'",
        )
        .bind(&s.id)
        .fetch_one(pool)
        .await
        {
            Ok(n) => n,
            Err(e) => {
                tracing::error!(source = %s.id, error = %e, "source catalog: counting connections failed");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": "Your server couldn't read its connections. Try again." })),
                )
                    .into_response();
            }
        };
        if s.hidden && credential_count == 0 {
            continue;
        }

        let written = crate::skill_templates::record_types_written_by(&s.id);
        items.push(SourceCatalogItem {
            id: s.id.clone(),
            name: s.display_name.clone(),
            icon: s.icon.clone(),
            description: s.description.clone(),
            auth_kind: s.auth.kind_str(),
            credential_count,
            fields: match &s.auth {
                crate::skill_templates::SourceAuth::ApiKey { fields } => fields.clone(),
                _ => Vec::new(),
            },
            repo: s.repo.clone(),
            repo_ref: s.repo_ref.clone(),
            login: s.login.clone(),
            provides: written
                .iter()
                .map(|n| {
                    virtues_registry::record_types::registered_record_types()
                        .into_iter()
                        .find(|o| o.name == n)
                        .map(|o| o.display_name.to_string())
                        .unwrap_or_else(|| n.clone())
                })
                .collect(),
            domains: {
                let mut d: Vec<String> = written
                    .iter()
                    .filter_map(|n| n.split('_').next().map(str::to_string))
                    .collect();
                d.sort();
                d.dedup();
                d
            },
        });
    }

    (StatusCode::OK, Json(items)).into_response()
}


/// PATCH /api/credentials/:id — rename or toggle active.
#[derive(Debug, Deserialize)]
pub struct PatchCredentialBody {
    pub name: Option<String>,
    pub is_active: Option<bool>,
}

pub async fn patch_credential_handler(
    State(state): State<AppState>,
    Path(credential_id): Path<String>,
    Json(body): Json<PatchCredentialBody>,
) -> Response {
    let pool = state.db.pool();
    if let Some(name) = &body.name {
        if let Err(e) = crate::api::credentials::rename_credential(pool, &credential_id, name).await {
            let status = if e.http_status() == 404 {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            return (status, Json(serde_json::json!({ "error": e.to_string() }))).into_response();
        }
    }
    if let Some(active) = body.is_active {
        if !active {
            if let Err(e) = crate::api::credentials::revoke_credential(pool, &credential_id).await {
                return error_response(e);
            }
        } else {
            // Re-activating is not supported via PATCH. A revoked device must
            // be re-paired via the QR / manual-link flow so a fresh
            // device_token and the skill ids fan-out are generated.
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "re-activating a revoked credential requires re-pairing"
                })),
            )
                .into_response();
        }
    }
    StatusCode::NO_CONTENT.into_response()
}

/// DELETE /api/credentials/:id
///
/// Dispatch by current status:
/// - `pending`  → hard-delete the row (used when the user cancels mid-pair
///   modal; the row never had a token or fan-out actions, so nothing to
///   preserve).
/// - `active`   → revoke (drop fan-out actions, keep history with
///   `skill_id = NULL`).
/// - `revoked`  → already revoked, idempotent 204.
pub async fn delete_credential_handler(
    State(state): State<AppState>,
    Path(credential_id): Path<String>,
) -> Response {
    let pool = state.db.pool();

    let status: Option<(String,)> =
        match sqlx::query_as("SELECT status FROM credentials WHERE id = $1 AND kind = 'source'")
            .bind(&credential_id)
            .fetch_optional(pool)
            .await
        {
            Ok(s) => s,
            Err(e) => return error_response(e.into()),
        };

    let result = match status.as_ref().map(|s| s.0.as_str()) {
        None => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({ "error": "credential not found" })),
            )
                .into_response()
        }
        Some("pending") => crate::api::credentials::delete_pending_credential(pool, &credential_id).await,
        Some("revoked") => return StatusCode::NO_CONTENT.into_response(),
        _ => crate::api::credentials::revoke_credential(pool, &credential_id).await,
    };

    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

// ============================================================================
// Admin
// ============================================================================

/// `POST /api/admin/reconcile`
///
/// Re-reads `skills/sources.toml` and every skill folder's `SKILL.md` from
/// disk and upserts `app_skills` rows accordingly.
///
/// This is the authoring on-ramp: a new skill folder goes live when this
/// endpoint is called, without restarting the server.
///
/// Response shape: `{ "upserted": <count> }`
pub async fn admin_reconcile_handler(State(state): State<AppState>) -> Response {
    // 1. Force a re-read of the on-disk catalog (sources.toml + per-action
    //    manifests). Subsequent lookup_source / list_sources_sorted /
    //    reconcile calls see the new data.
    crate::skill_templates::reload_catalog();

    // 2. Reconcile `app_skills` SQL rows against the fresh catalog. Manifest
    //    fields overwrite for system actions; user-managed runtime state
    //    (enabled, schedule, config) is preserved per the field-ownership
    //    rule documented in skill_templates/mod.rs.
    let upserted = match crate::skill_templates::reconcile_templates(state.db.pool()).await {
        Ok(n) => n,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({
                    "error": format!("reconcile_templates failed: {e}")
                })),
            )
                .into_response();
        }
    };

    (
        StatusCode::OK,
        Json(serde_json::json!({ "upserted": upserted })),
    )
        .into_response()
}

// ============================================================================
// Developer API
// ============================================================================

/// Execute a read-only SQL query.
///
/// Takes the owner proof (`api::owner_proof`): the query runs as the server's
/// own database role and can read every table, the ones that authenticate
/// the owner included, so a process that only reaches the app's loopback
/// port must not be able to call it.
pub async fn execute_sql_handler(
    State(state): State<AppState>,
    _proof: crate::api::owner_proof::OwnerProven,
    Json(request): Json<crate::api::developer::ExecuteSqlRequest>,
) -> Response {
    match crate::api::developer::execute_sql(state.db.pool(), request).await {
        Ok(results) => (StatusCode::OK, Json(results)).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": e.to_string()
            })),
        )
            .into_response(),
    }
}

/// List all tables
pub async fn list_tables_handler(
    State(state): State<AppState>,
) -> Result<Json<Vec<String>>, Error> {
    Ok(Json(crate::api::developer::list_tables(state.db.pool()).await?))
}


/// GET /api/devices/skill-ids — devices refresh their skill_id routing map.
///
/// Used by paired devices when their local routing table goes stale (e.g. after
/// templates.toml adds a new stream, or the device reinstalls). Authenticated by
/// the proven iroh key (`AuthUser`, a hard extractor) — the map is the device's
/// own ingest actions, keyed on its `device_id`.
pub async fn device_skill_ids_handler(
    State(state): State<AppState>,
    user: crate::middleware::auth::AuthUser,
) -> Response {
    match virtues_helpers::auth::fanout_skill_ids(state.db.pool(), &user.device_id).await {
        Ok(skill_ids) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "device_id": user.device_id,
                "skill_ids": skill_ids,
            })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// Sends the SQL console a request through the whole app the box serves, as
/// a paired Mac with no owner proof, and expects the refusal.
// TODO(2026-11-25): move this route into `owner_proof_route_tests::GATED`
// (server/mod.rs) and delete this module.
#[cfg(test)]
mod sql_console_tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use std::sync::Arc;
    use tower::Service;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_sql_console_needs_the_owner_proof(pool: sqlx::PgPool) {
        let mac = virtues_iroh::SecretKey::from_bytes(&[43; 32]);
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label, endpoint_id) \
             VALUES ('dev_sql_mac', $1, 'desktop_app', 'Mac', $2)",
        )
        .bind(crate::middleware::http::OWNER_USER_ID)
        .bind(mac.public().to_string())
        .execute(&pool)
        .await
        .unwrap();

        let dir = std::env::temp_dir().join(format!("virtues-sql-console-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = Arc::new(crate::storage::Storage::file(dir.to_string_lossy().into_owned()).unwrap());
        let mut app = crate::server::build_app(AppState {
            db: Arc::new(crate::database::Database::from_pool(pool.clone())),
            storage: storage.clone(),
            drive_config: crate::api::drive::DriveConfig::new(storage),
            tool_executor: None,
            yjs_state: crate::server::yjs::YjsState::new(pool.clone()),
            chat_cancel_state: crate::api::chat::ChatCancellationState::new(),
            ghost_permissions: crate::api::chat_permissions::GhostPermissions::new(),
            live_turns: crate::api::live_turn::LiveTurns::new(),
            day_rewrites: crate::api::day_rewrites::DayRewrites::new(),
        });
        let mut req = Request::builder()
            .method("POST")
            .uri("/api/developer/sql")
            .header("host", "127.0.0.1:7117")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"sql":"SELECT 1"}"#))
            .unwrap();
        req.extensions_mut().insert(virtues_iroh::ProvenPeer(mac.public()));
        let res = app.call(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["code"], "owner_proof_required");
    }

    /// A skill answers at `/api/skills/:id`, under its id or the id it had
    /// before ids were names, the list at `/api/skills` and the `/` menu at
    /// its own path; nothing answers under the old paths.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_skill_answers_at_its_path_and_the_menu_at_its_own(pool: sqlx::PgPool) {
        let mac = virtues_iroh::SecretKey::from_bytes(&[44; 32]);
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label, endpoint_id) \
             VALUES ('dev_routes_mac', $1, 'desktop_app', 'Mac', $2)",
        )
        .bind(crate::middleware::http::OWNER_USER_ID)
        .bind(mac.public().to_string())
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO app_skills (id, name, owner, former_id) VALUES ('tea-log', 'Tea log', 'ai', 'applet_user__tea_log')")
            .execute(&pool)
            .await
            .unwrap();

        let dir = std::env::temp_dir().join(format!("virtues-skill-routes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = Arc::new(crate::storage::Storage::file(dir.to_string_lossy().into_owned()).unwrap());
        let mut app = crate::server::build_app(AppState {
            db: Arc::new(crate::database::Database::from_pool(pool.clone())),
            storage: storage.clone(),
            drive_config: crate::api::drive::DriveConfig::new(storage),
            tool_executor: None,
            yjs_state: crate::server::yjs::YjsState::new(pool.clone()),
            chat_cancel_state: crate::api::chat::ChatCancellationState::new(),
            ghost_permissions: crate::api::chat_permissions::GhostPermissions::new(),
            live_turns: crate::api::live_turn::LiveTurns::new(),
            day_rewrites: crate::api::day_rewrites::DayRewrites::new(),
        });
        for uri in ["/api/skills/tea-log", "/api/skills/applet_user__tea_log"] {
            let mut req = Request::builder().uri(uri).header("host", "127.0.0.1:7117").body(Body::empty()).unwrap();
            req.extensions_mut().insert(virtues_iroh::ProvenPeer(mac.public()));
            let res = app.call(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK, "{uri}");
            let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
            let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(v["id"], "tea-log", "{uri}");
        }
        for uri in ["/api/composer/skills", "/api/skills"] {
            let mut req = Request::builder().uri(uri).header("host", "127.0.0.1:7117").body(Body::empty()).unwrap();
            req.extensions_mut().insert(virtues_iroh::ProvenPeer(mac.public()));
            assert_eq!(app.call(req).await.unwrap().status(), StatusCode::OK, "{uri}");
        }
        for uri in ["/api/applets", "/api/applets/tea-log"] {
            let mut req = Request::builder().uri(uri).header("host", "127.0.0.1:7117").body(Body::empty()).unwrap();
            req.extensions_mut().insert(virtues_iroh::ProvenPeer(mac.public()));
            assert_eq!(app.call(req).await.unwrap().status(), StatusCode::NOT_FOUND, "{uri}");
        }
    }

    /// The list says what each skill's latest run left: what it said, and
    /// the page it wrote. A run that wrote a page and said nothing counts,
    /// a failed run and a deleted page do not.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_list_says_what_a_skill_last_made(pool: sqlx::PgPool) {
        let mac = virtues_iroh::SecretKey::from_bytes(&[45; 32]);
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label, endpoint_id) \
             VALUES ('dev_made_mac', $1, 'desktop_app', 'Mac', $2)",
        )
        .bind(crate::middleware::http::OWNER_USER_ID)
        .bind(mac.public().to_string())
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent) VALUES \
             ('trail-notes', 'Trail notes', 'ai', 'x'), ('tide-watch', 'Tide watch', 'ai', 'x'), \
             ('seed-list', 'Seed list', 'ai', 'x'), ('never-ran', 'Never ran', 'ai', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skill_runs (id, skill_id, status, trigger, result_summary, started_at) VALUES \
             ('run_page_old', 'trail-notes', 'success', 'cron', 'Wrote the first page.', now() - interval '3 days'), \
             ('run_page_new', 'trail-notes', 'success', 'cron', NULL, now() - interval '2 days'), \
             ('run_page_failed', 'trail-notes', 'error', 'cron', NULL, now() - interval '1 day'), \
             ('run_said', 'tide-watch', 'success', 'cron', 'High tide at 6:40.', now() - interval '2 days'), \
             ('run_quiet', 'tide-watch', 'success', 'cron', '  ', now() - interval '1 day'), \
             ('run_gone', 'seed-list', 'success', 'cron', NULL, now() - interval '1 day')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_pages (id, title, deleted_at) VALUES \
             ('page_ridge', 'Ridge loop', NULL), ('page_creek', 'Creek trail', NULL), ('page_gone', 'Old list', now())",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skill_run_outputs (run_id, kind, ref_id, change) VALUES \
             ('run_page_new', 'page', 'page_ridge', 'changed'), ('run_page_new', 'page', 'page_creek', 'made'), \
             ('run_gone', 'page', 'page_gone', 'made')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut app = crate::server::test_app(&pool);
        let mut req = Request::builder().uri("/api/skills").header("host", "127.0.0.1:7117").body(Body::empty()).unwrap();
        req.extensions_mut().insert(virtues_iroh::ProvenPeer(mac.public()));
        let res = app.call(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        let list: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        let made = |id: &str| {
            let skill = list.iter().find(|s| s["id"] == id).unwrap_or_else(|| panic!("{id} is in the list"));
            (skill["last_success_page"].as_str().map(str::to_string), skill["last_success_summary"].as_str().map(str::to_string))
        };
        assert_eq!(made("trail-notes"), (Some("Creek trail".into()), None), "the newest run, and the page it made");
        assert_eq!(made("tide-watch"), (None, Some("High tide at 6:40.".into())), "a run that said nothing is passed over");
        assert_eq!(made("seed-list"), (None, None), "its only page is deleted");
        assert_eq!(made("never-ran"), (None, None));
    }
}
