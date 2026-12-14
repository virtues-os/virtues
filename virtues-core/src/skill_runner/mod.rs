//! Unified action runner.
//!
//! Single entry point for every action execution — cron, manual, webhook, api,
//! or tool-call. Dispatches to a subprocess binary, an LLM agent loop, or both
//! based on which fields are populated on the action row.
//!
//! ## Dispatch flow
//!
//! 1. Fetch action. Not found / disabled → return `NotFound`.
//! 2. Validate `trigger` is in `action.triggers`. Otherwise → `Forbidden`.
//! 3. Concurrency gate (skip if previous run still active, unless parallel).
//! 4. Create `running` run row; `run_sql`, if set, runs next, and no rows
//!    records the run as skipped.
//! 5. Resolve credentials from the `credentials` Vault and decrypt secrets
//!    (if `credential_id` set). Subprocess receives plaintext JSON.
//! 6. **Subprocess phase**: if `command` set, resolve argv[0] + spawn, pipe stdin
//!    JSON, read stdout JSON, save returned config to `app_skills.state`.
//! 7. **Agent phase**: if `agent` (instruction) set, run LLM agent loop with the
//!    subprocess result as context.
//! 8. Complete run row with final status + result summary.
//!
//! ## Subprocess contract
//!
//! Stdin (one JSON object):
//! ```json
//! { "config": { ... }, "credentials": { ... } | null, "payload": [...] | null }
//! ```
//!
//! Stdout (one JSON object):
//! ```json
//! { "result": "summary string", "config": { ... } }
//! ```
//!
//! Exit 0 = success. Exit non-0 = failure; stderr becomes the run error.

use sqlx::PgPool;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tracing::Instrument;

pub mod limits;
mod run_sql;
pub(crate) mod sandboxed;


use crate::error::{Error, Result};
use crate::scheduler::skills::{self, Skill};
use crate::scheduler::watch::Batch;
use crate::server::yjs::YjsState;
use limits::Limits;

/// Dependencies threaded into the runner. Cheap to clone; holds references.
#[derive(Clone)]
pub struct RunnerDeps {
    pub db: PgPool,
    pub yjs: YjsState,
}

// Subprocess contract types live in `virtues_helpers::contract`. Re-export so
// existing call sites (`skill_runner::SkillInput`) keep working.
pub use virtues_helpers::contract::{SkillInput, SkillOutput};

/// Outcome of a single action run.
#[derive(Debug)]
pub struct SkillRunResult {
    pub run_id: Option<String>,
    pub status: SkillRunStatus,
    pub summary: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillRunStatus {
    Success,
    Failed,
    Skipped,
    NotFound,
    Forbidden,
    /// Stopped by a spend ceiling the owner set (`config.limits.max_llm_cost`
    /// or `max_llm_cost_per_day`). Distinct from `Failed` on purpose: nothing
    /// broke, so it does not belong in the needs-attention strip beside
    /// genuine breakage.
    BudgetExceeded,
    /// Run row was created and execution was spawned on a detached task.
    /// Used only by `run_skill_detached` so the HTTP handler can return
    /// immediately with the run_id while the subprocess/agent finishes.
    Running,
}

impl SkillRunResult {
    fn not_found() -> Self {
        Self {
            run_id: None,
            status: SkillRunStatus::NotFound,
            summary: String::new(),
            error: None,
        }
    }

    fn forbidden(msg: impl Into<String>) -> Self {
        Self {
            run_id: None,
            status: SkillRunStatus::Forbidden,
            summary: String::new(),
            error: Some(msg.into()),
        }
    }
}

/// Outcome of `prepare_run`: either an early-exit result (no/short execution
/// needed) or a created run row that the caller should drive to completion.
enum PrepareOutcome {
    Early(SkillRunResult),
    Ready { action: Skill, run_id: String, batch: Option<Batch> },
}

/// Run an action end-to-end. The single inline-await dispatch entry point.
///
/// Used by cron, webhooks, and tool-call paths that want to await the full
/// result. The HTTP handler uses `run_skill_detached` instead so a client
/// disconnect can't drop the future mid-subprocess.
pub async fn run_skill(
    deps: &RunnerDeps,
    skill_id: &str,
    trigger: &str,
    payload: Option<&serde_json::Value>,
) -> Result<SkillRunResult> {
    match prepare_run(deps, skill_id, trigger, false).await? {
        PrepareOutcome::Early(result) => {
            if trigger == "webhook" && result.summary == STILL_RUNNING {
                if let Some(channels) = push_channels(payload) {
                    owe_signals(deps, skill_id, channels).await;
                }
            }
            Ok(result)
        }
        PrepareOutcome::Ready { action, run_id, batch } => {
            let payload = payload.cloned();
            Ok(execute_prepared(deps.clone(), action, run_id, trigger.to_string(), payload, batch).await)
        }
    }
}

/// The channel ids of a change signal's run (`scheduler::google_push`).
fn push_channels(payload: Option<&serde_json::Value>) -> Option<&Vec<serde_json::Value>> {
    payload?.get("push_channels")?.as_array().filter(|a| !a.is_empty())
}

/// Keep a change signal that found its skill running, so the skill runs
/// again with it when the run ends. Every signal that arrives meanwhile goes
/// to that one run.
async fn owe_signals(deps: &RunnerDeps, skill_id: &str, channels: &[serde_json::Value]) {
    owe(skill_id, channels);
    // The run may have ended between the busy check and the line above, and
    // its end would then have found nothing to start.
    if !skills::has_active_run(&deps.db, skill_id).await.unwrap_or(true) {
        let owed = START_AGAIN.lock().expect("start-again map").remove(skill_id);
        if let Some(owed) = owed {
            start_again(deps, skill_id, owed);
        }
    }
}

/// Run an action with the heavy phase (credentials → subprocess → agent →
/// complete_run) detached on a `tokio::spawn` task. Returns immediately once
/// the run row is created so a cancelled HTTP request can't orphan the row.
///
/// Returns `Running` status with the new `run_id` for the happy path; early
/// exits (not_found / forbidden / condition-skipped / concurrency-skipped /
/// view-runtime) are unchanged from `run_skill`.
pub async fn run_skill_detached(
    deps: &RunnerDeps,
    skill_id: &str,
    trigger: &str,
    payload: Option<&serde_json::Value>,
) -> Result<SkillRunResult> {
    match prepare_run(deps, skill_id, trigger, false).await? {
        PrepareOutcome::Early(result) => Ok(result),
        PrepareOutcome::Ready { action, run_id, batch } => {
            let payload = payload.cloned();
            let deps_owned = deps.clone();
            let run_id_for_task = run_id.clone();
            let trigger_owned = trigger.to_string();
            tokio::spawn(async move {
                let _ = execute_prepared(deps_owned, action, run_id_for_task, trigger_owned, payload, batch)
                    .await;
            });
            Ok(SkillRunResult {
                run_id: Some(run_id),
                status: SkillRunStatus::Running,
                summary: String::new(),
                error: None,
            })
        }
    }
}

/// Steps 1–5 of the dispatch flow. Resolves the action, validates trigger and
/// runtime gates, evaluates the condition, checks the concurrency gate, and
/// creates the `running` run row. All early exits short-circuit here so the
/// caller can decide whether to await execution inline or detach it.
async fn prepare_run(
    deps: &RunnerDeps,
    skill_id: &str,
    trigger: &str,
    early: bool,
) -> Result<PrepareOutcome> {
    RunFile::sweep_once();

    // 1. Fetch action
    let action = match skills::get_skill(&deps.db, skill_id).await {
        Ok(a) if a.enabled => a,
        Ok(_) => {
            tracing::warn!(skill_id, "action is disabled, ignoring run request");
            return Ok(PrepareOutcome::Early(SkillRunResult::not_found()));
        }
        Err(e) => {
            tracing::warn!(skill_id, error = %e, "action not found");
            return Ok(PrepareOutcome::Early(SkillRunResult::not_found()));
        }
    };

    // 2. Triggers validation
    if !action.triggers.iter().any(|t| t == trigger) {
        tracing::warn!(
            skill_id,
            trigger,
            allowed = ?action.triggers,
            "trigger not allowed for this action"
        );
        return Ok(PrepareOutcome::Early(SkillRunResult::forbidden(format!(
            "trigger '{}' not in allowed list {:?}",
            trigger, action.triggers
        ))));
    }

    // 2a. View-only skills (no command, no agent — the old `view` runtime,
    // now derived from field presence) are pure-frontend renderers; never
    // invoked server-side. Skip silently so cron ticks don't churn the runs
    // table.
    let has_agent = action.agent.as_deref().is_some_and(|s| !s.trim().is_empty());
    let has_exec = has_agent
        || action.command.as_ref().is_some_and(|c| !c.is_empty())
        || action.run_sql.as_deref().is_some_and(|s| !s.trim().is_empty());
    if !has_exec {
        tracing::debug!(skill_id, "view-only skill — never invoked server-side");
        return Ok(PrepareOutcome::Early(SkillRunResult {
            run_id: None,
            status: SkillRunStatus::Skipped,
            summary: "This skill only shows a view, so the server has nothing to run.".to_string(),
            error: None,
        }));
    }

    // 2a'. A prompt needs a model. Until the owner connects AI (a
    // subscription, their own key or a ChatGPT plan), a run the owner did not
    // start waits silently: no run row, so a new server's Inbox does not open
    // on failures it cannot have avoided. A data trigger's rows stay
    // unclaimed and reach the first run after AI is connected. "Run now" and
    // a message still run and fail with the reason, because the owner asked.
    if has_agent
        && !matches!(trigger, "manual" | "message")
        && !crate::api::getting_started::ai_connected(&deps.db).await
    {
        tracing::debug!(skill_id, trigger, "AI is not connected; unattended prompt run waits");
        return Ok(PrepareOutcome::Early(SkillRunResult {
            run_id: None,
            status: SkillRunStatus::Skipped,
            summary: "AI is not connected yet".to_string(),
            error: None,
        }));
    }

    // 2b. Webhook invariant: a webhook action must resolve to an identity that
    // authorizes the post — a device_id (device ingest, keyed on the proven iroh
    // key) or a credential_id (OAuth/api). One or the other must be set.
    if trigger == "webhook" && action.credential_id.is_none() && action.device_id.is_none() {
        tracing::error!(
            skill_id,
            "webhook trigger on action with no device_id or credential_id — rejected"
        );
        return Ok(PrepareOutcome::Early(SkillRunResult::forbidden(
            "webhook trigger requires a device_id or credential_id".to_string(),
        )));
    }

    // 4. Concurrency gate — every skill is a singleton. Unlike a falsy
    // condition (silent by design: frequent polls would flood run history),
    // an overlap skip is rare and diagnostically important, so it records a
    // real `skipped` run row per the singleton doctrine.
    if skills::has_active_run(&deps.db, &action.id)
        .await
        .unwrap_or(false)
    {
        tracing::info!(skill_id, "previous run still active; skipping");
        // A start that names another skill's run is not repeated by a clock,
        // so it is kept and made again when the run going now ends.
        if trigger == "after" {
            START_AGAIN.lock().expect("start-again map").entry(action.id.clone()).or_default().after = true;
        }
        let run = skills::create_run(&deps.db, Some(&action.id), trigger).await?;
        skills::complete_run(
            &deps.db,
            &run.id,
            "skipped",
            0,
            None,
            Some("skipped — previous run still active"),
        )
        .await?;
        return Ok(PrepareOutcome::Early(SkillRunResult {
            run_id: Some(run.id),
            status: SkillRunStatus::Skipped,
            summary: STILL_RUNNING.to_string(),
            error: None,
        }));
    }

    // 4b. Limits that can be answered before spending anything: the rate caps
    // and the rolling daily spend ceiling. Deliberately after the concurrency
    // gate — an overlap skip is not an attempt, and must not eat a rate
    // budget. The refusal records a real run row, because "your skill did
    // not run, and here is exactly why" is the whole point of having a cap.
    let skill_limits = Limits::from_config(&action.config);
    match limits::check_pre_run(&deps.db, &action.id, &skill_limits, trigger).await {
        Ok(Some(refusal)) => {
            tracing::info!(skill_id, reason = refusal.message(), "run refused by limits");
            let run = skills::create_run(&deps.db, Some(&action.id), trigger).await?;
            skills::complete_run(
                &deps.db,
                &run.id,
                refusal.status(),
                0,
                None,
                Some(refusal.message()),
            )
            .await?;
            let status = match refusal {
                limits::Refusal::RateLimited(_) => SkillRunStatus::Skipped,
                limits::Refusal::OverDailyBudget(_) => SkillRunStatus::BudgetExceeded,
            };
            return Ok(PrepareOutcome::Early(SkillRunResult {
                run_id: Some(run.id),
                status,
                summary: refusal.message().to_string(),
                error: None,
            }));
        }
        Ok(None) => {}
        // A limits query that fails must not become a limit that blocks. The
        // caps are protective, not load-bearing: if we cannot read the ledger
        // we let the run through and say so, rather than silently freezing an
        // skill on a transient database error.
        Err(e) => {
            tracing::warn!(skill_id, error = %e, "limits check failed — allowing the run");
        }
    }

    // 4c. A data trigger's rows: any run of the skill takes the rows that
    // have come since its last one (`scheduler::watch`). A poll that finds
    // none, because another run took them, starts nothing.
    let batch = if early {
        crate::scheduler::watch::claim_early(&deps.db, &action).await?
    } else {
        crate::scheduler::watch::claim(&deps.db, &action).await?
    };
    // From here until the run's row holds the batch, an error would lose the
    // rows just taken, so it gives them back.
    async fn give_back_on(deps: &RunnerDeps, skill_id: &str, batch: Option<&Batch>, e: crate::error::Error) -> crate::error::Error {
        if let Some(b) = batch {
            if let Err(back) = crate::scheduler::watch::give_back(&deps.db, skill_id, b).await {
                tracing::error!(skill_id, error = %back, "could not give back rows a run took before it started");
            }
        }
        e
    }
    let nothing_new = match &batch {
        Some(b) if trigger == "data" => match b.is_empty(&deps.db).await {
            Ok(empty) => empty,
            Err(e) => return Err(give_back_on(deps, skill_id, batch.as_ref(), e).await),
        },
        _ => trigger == "data",
    };
    if nothing_new {
        return Ok(PrepareOutcome::Early(SkillRunResult {
            run_id: None,
            status: SkillRunStatus::Skipped,
            summary: "nothing new".to_string(),
            error: None,
        }));
    }

    // 5. Create run row, holding the batch.
    let run = match skills::create_run(&deps.db, Some(&action.id), trigger).await {
        Ok(run) => run,
        Err(e) => return Err(give_back_on(deps, skill_id, batch.as_ref(), e).await),
    };
    if let Some(b) = &batch {
        if let Err(e) = crate::scheduler::watch::keep_on_run(&deps.db, &run.id, b).await {
            // The run goes ahead: only a restart during it needs the batch.
            tracing::warn!(skill_id, error = %e, "could not keep a run's batch on its row");
        }
    }
    Ok(PrepareOutcome::Ready {
        action,
        run_id: run.id,
        batch,
    })
}

/// Whether a gate reads its data trigger's rows. Such a gate decides what
/// the prompt sees: a skill that filters transcripts for a few words must not
/// hand the model every new transcript along with the ones that matched.
fn gate_reads_new_rows(gate: Option<&str>) -> bool {
    gate.is_some_and(|sql| sql.to_ascii_lowercase().contains("new_rows"))
}

/// A data trigger's rows as the prompt reads them: `new_rows`, as a table.
async fn new_rows_for_prompt(db: &PgPool, batch: &Batch, schema: Option<&str>) -> Result<String> {
    if batch.names_nothing() {
        return Ok(batch.nothing());
    }
    let result = run_sql::run(db, &batch.listing_sql()?, Some(&batch.cte()?), None, schema).await?;
    Ok(if result.total > 0 { result.for_prompt_with(&batch.heading()) } else { batch.nothing() })
}

/// Steps 6–9 of the dispatch flow. Loads credentials, runs the subprocess
/// and/or agent phase, and persists the final run state. Errors are recorded
/// against the run row rather than propagated, so this function always returns
/// an `SkillRunResult` and is safe to detach.
async fn execute_prepared(
    deps: RunnerDeps,
    action: Skill,
    run_id: String,
    trigger: String,
    payload: Option<serde_json::Value>,
    batch: Option<Batch>,
) -> SkillRunResult {
    // Everything below — the subprocess's own stderr, the agent phase, the AI
    // calls it bills, the failure that lands on the run row — happens inside
    // this span, so `run_id` is on every line of it.
    //
    // `.instrument()` on the future, NOT `.entered()` in the body: the guard
    // `entered()` returns is not `Send`, and holding one across an `await`
    // makes the whole future non-`Send` — which this one may not be, because
    // `run_skill_detached` hands it to `tokio::spawn`. Instrumenting the
    // future instead attaches the span to it, so it follows the work into the
    // spawned task, which is the behavior we actually want here.
    let span = crate::observe::run_span(&run_id, &action.id);
    let (skill_id, taken) = (action.id.clone(), batch.clone());
    let said = said_aloud(&trigger, payload.as_ref());
    let result = execute_prepared_inner(deps.clone(), action, run_id, trigger, payload, batch)
        .instrument(span)
        .await;
    run_ended(&deps, &skill_id, taken.as_ref(), &result, said).await;
    result
}

/// The summary of a start skipped because the skill's last run is still
/// going. A caller that must not drop its start waits and tries again
/// (`tools::heard::tell`).
pub const STILL_RUNNING: &str = "previous run still active";

/// Whether a run was started by something said near the owner's phone and
/// passed on by `tools::heard::tell` or `tools::answers::answer`. Anyone
/// there may have said it, so such a run may only read and add rows to its
/// own tables: it runs no program and starts no other skill when it ends.
pub(crate) fn said_aloud(trigger: &str, payload: Option<&serde_json::Value>) -> bool {
    trigger == "message" && payload.and_then(|p| p.get("said")).and_then(|v| v.as_bool()) == Some(true)
}

/// Starts that found their skill running. Each skill starts again when its
/// run ends ([`run_ended`]). Kept in memory: after a restart the skill's own
/// schedule picks the work up.
static START_AGAIN: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Again>>> =
    std::sync::LazyLock::new(Default::default);

/// Add channels to what a skill owes, each once.
fn owe(skill_id: &str, channels: &[serde_json::Value]) {
    let mut again = START_AGAIN.lock().expect("start-again map");
    let owed = &mut again.entry(skill_id.to_string()).or_default().push_channels;
    for c in channels {
        if !owed.contains(c) {
            owed.push(c.clone());
        }
    }
}

/// What one skill owes when its run ends.
#[derive(Default, Debug)]
struct Again {
    /// An `after <skill>` start was skipped.
    after: bool,
    /// A start the owner asked for ([`run_asked`]) was skipped.
    asked: bool,
    /// Change signals that were skipped, merged ([`owe_signals`]).
    push_channels: Vec<serde_json::Value>,
}

/// Start what a skill owes. The signals go first, as a `webhook` run; an
/// owed `after` start that then finds it running is kept again.
fn start_again(deps: &RunnerDeps, skill_id: &str, owed: Again) {
    if !owed.push_channels.is_empty() {
        let (deps, id) = (deps.clone(), skill_id.to_string());
        let payload = serde_json::json!({ "push_channels": owed.push_channels });
        let run: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
            if let Err(e) = run_skill(&deps, &id, "webhook", Some(&payload)).await {
                tracing::warn!(skill_id = %id, error = %e, "the run owed to change signals failed to start");
            }
        });
        tokio::spawn(run);
    }
    if owed.after {
        start_run(deps.clone(), skill_id.to_string(), "after", false);
    }
    if owed.asked {
        start_run(deps.clone(), skill_id.to_string(), "manual", false);
    }
}

/// Start a skill because the owner asked for something it does, such as a
/// first article (`wiki_maintainer::request_first_article`). The work is
/// kept by the caller, so the run finds it. A run already going would make
/// this start a skipped run and the ask would wait for the schedule; instead
/// the skill starts again when that run ends.
///
/// Returns once the run has started or is owed. A skill that is off or does
/// not exist is an error the caller can show.
pub async fn run_asked(deps: &RunnerDeps, skill_id: &str) -> Result<()> {
    let result = run_skill_detached(deps, skill_id, "manual", None).await?;
    match result.status {
        SkillRunStatus::NotFound => Err(Error::NotFound(format!(
            "The {skill_id} skill is off or missing. Turn it on in Skills, then try again."
        ))),
        SkillRunStatus::Skipped if result.summary == STILL_RUNNING => {
            START_AGAIN.lock().expect("start-again map").entry(skill_id.to_string()).or_default().asked = true;
            // The run may have ended between the busy check and the line
            // above, and its end would then have found nothing to start.
            if !skills::has_active_run(&deps.db, skill_id).await? {
                let owed = START_AGAIN.lock().expect("start-again map").remove(skill_id);
                if let Some(owed) = owed {
                    start_again(deps, skill_id, owed);
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// What a run's end sets going. Nothing here changes the run's own result.
///
/// - A run that failed, or stopped on its spending limit, gives the rows its
///   data trigger took back, so they are tried again (`watch::give_back`).
/// - A run that succeeded with at least one record starts the skills that
///   name it in `after <skill>`, and lets data triggers take the rows it
///   wrote at once (`watch::poll_early`).
/// - A skill whose `after` start or change signal was skipped while this run
///   was going starts now.
///
/// `said` is a run started by speech ([`said_aloud`]). Its end starts no
/// other skill: what anyone near the phone said starts one run.
async fn run_ended(deps: &RunnerDeps, skill_id: &str, batch: Option<&Batch>, result: &SkillRunResult, said: bool) {
    let failed = matches!(result.status, SkillRunStatus::Failed | SkillRunStatus::BudgetExceeded);
    if let (true, Some(batch)) = (failed, batch) {
        match crate::scheduler::watch::give_back(&deps.db, skill_id, batch).await {
            Ok(0) => {}
            Ok(left) => {
                tracing::warn!(skill_id = skill_id, left, "rows left after the most attempts a data trigger makes");
                if let Some(run_id) = &result.run_id {
                    let note = format!(
                        " It gave up on {left} row{} after {} tries.",
                        if left == 1 { "" } else { "s" },
                        crate::scheduler::watch::MAX_ATTEMPTS
                    );
                    if let Err(e) = skills::append_run_error(&deps.db, run_id, &note).await {
                        tracing::warn!(skill_id = skill_id, error = %e, "could not note the rows a run gave up on");
                    }
                }
            }
            Err(e) => tracing::error!(skill_id = skill_id, error = %e, "could not give a failed run's rows back"),
        }
    }

    if result.status == SkillRunStatus::Success && !said {
        let records = match &result.run_id {
            Some(run_id) => skills::run_records(&deps.db, run_id).await,
            None => Ok(0),
        };
        match records {
            Ok(n) if n > 0 => {
                if let Err(e) = start_after(deps, skill_id).await {
                    tracing::warn!(skill_id = skill_id, error = %e, "could not start the skills that follow this one");
                }
                if let Err(e) = crate::scheduler::watch::poll_early(deps).await {
                    tracing::warn!(skill_id = skill_id, error = %e, "early data trigger poll failed");
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(skill_id = skill_id, error = %e, "could not read a finished run's records"),
        }
    }

    let owed = START_AGAIN.lock().expect("start-again map").remove(skill_id);
    if let Some(owed) = owed {
        start_again(deps, skill_id, owed);
    }
}

/// Start every skill whose `trigger` says `after <this skill>`. An account's
/// own row (`ios-ingest.<account>`) counts as its skill.
async fn start_after(deps: &RunnerDeps, skill_id: &str) -> Result<()> {
    let name = skill_id.split('.').next().unwrap_or(skill_id);
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM app_skills \
          WHERE enabled AND archived_at IS NULL AND triggers @> '[\"after\"]'::jsonb \
            AND config->'after' ? $1 AND id <> $2",
    )
    .bind(name)
    .bind(skill_id)
    .fetch_all(&deps.db)
    .await?;
    for id in ids {
        start_run(deps.clone(), id, "after", false);
    }
    Ok(())
}

/// Start a data trigger's run in its own task. `early` takes rows that have
/// not settled (`watch::claim_early`).
pub(crate) fn start_data_run(deps: RunnerDeps, skill_id: String, early: bool) {
    start_run(deps, skill_id, "data", early);
}

/// Start a run in its own task. The task's future is boxed with a named
/// type, because a run's end starts other runs and the compiler cannot work
/// out a future that contains itself.
fn start_run(deps: RunnerDeps, skill_id: String, trigger: &'static str, early: bool) {
    let run: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
        let outcome = match prepare_run(&deps, &skill_id, trigger, early).await {
            Ok(PrepareOutcome::Early(_)) => Ok(()),
            Ok(PrepareOutcome::Ready { action, run_id, batch }) => {
                execute_prepared(deps.clone(), action, run_id, trigger.to_string(), None, batch).await;
                Ok(())
            }
            Err(e) => Err(e),
        };
        if let Err(e) = outcome {
            tracing::error!(skill_id = %skill_id, trigger, error = %e, "a started run failed before it began");
        }
    });
    tokio::spawn(run);
}

async fn execute_prepared_inner(
    deps: RunnerDeps,
    action: Skill,
    run_id: String,
    trigger: String,
    payload: Option<serde_json::Value>,
    batch: Option<Batch>,
) -> SkillRunResult {
    let skill_id = action.id.clone();
    let said = said_aloud(&trigger, payload.as_ref());

    // What the person said, when this wake was a person saying something. The
    // exchange lives on the run — this plus `result_summary` IS the
    // conversation, which is why no separate thread object is minted.
    let message: Option<String> = (trigger == "message")
        .then(|| {
            payload
                .as_ref()
                .and_then(|p| p.get("message").or_else(|| p.get("text")))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .flatten();
    if let Some(text) = &message {
        if let Err(e) = skills::set_run_message(&deps.db, &run_id, text).await {
            tracing::warn!(skill_id, error = %e, "failed to record run message");
        }
    }
    // The recording a request said aloud was heard in, so a second try at the
    // run that heard it does not pass the same words on again
    // (`tools::heard::tell`).
    if let Some(source) = payload.as_ref().filter(|_| said).and_then(|p| p.get("source")).and_then(|v| v.as_str()) {
        if let Err(e) = sqlx::query("UPDATE app_skill_runs SET said_source = $2 WHERE id = $1").bind(&run_id).bind(source).execute(&deps.db).await {
            tracing::warn!(skill_id, error = %e, "failed to record where a spoken request was heard");
        }
    }

    // Helper: persist `error` status and return a Failed result. Logs and
    // swallows DB errors from `complete_run` since at this point we have
    // nowhere to propagate them — the caller may already be detached.
    async fn fail(
        deps: &RunnerDeps,
        run_id: &str,
        skill_id: &str,
        msg: String,
    ) -> SkillRunResult {
        if let Err(e) =
            skills::complete_run(&deps.db, run_id, "error", 0, Some(&msg), None).await
        {
            tracing::error!(skill_id, error = %e, "complete_run failed while recording error");
        }
        SkillRunResult {
            run_id: Some(run_id.to_string()),
            status: SkillRunStatus::Failed,
            summary: String::new(),
            error: Some(msg),
        }
    }

    // 5b. What a person set (`skill_templates::settings`). A required setting
    // with no value, or a key its program needs that is not set, skips the
    // run with a sentence that says what to set. Nothing has failed, and a
    // skipped run adds no Inbox item.
    let declared_settings = crate::skill_templates::declared_settings(&action.id);
    let settings = crate::skill_templates::settings::resolve(&declared_settings, action.config.get("settings"));
    for dropped in &settings.dropped {
        tracing::warn!(skill_id, dropped = %dropped, "a setting's value is not used");
    }
    match unready_with(&deps.db, &action, &settings).await {
        Ok(None) => {}
        Ok(Some(summary)) => {
            if let Err(e) = skills::complete_run(&deps.db, &run_id, "skipped", 0, None, Some(&summary)).await {
                tracing::error!(skill_id, error = %e, "complete_run failed after a skill that is not ready");
            }
            return SkillRunResult { run_id: Some(run_id), status: SkillRunStatus::Skipped, summary, error: None };
        }
        Err(e) => return fail(&deps, &run_id, &skill_id, e.to_string()).await,
    }

    // 6. Resolve credentials.
    let credentials = if let Some(cred_id) = &action.credential_id {
        match load_credentials(&deps.db, cred_id).await {
            Ok(c) => Some(c),
            Err(e) => {
                let msg = format!("failed to load credential {cred_id}: {e}");
                tracing::error!(skill_id, error = %msg, "credential load failed");
                return fail(&deps, &run_id, &skill_id, msg).await;
            }
        }
    } else {
        None
    };

    // A data trigger's rows, as `new_rows` for the SQL below and the
    // prompt, and as the payload code reads when nothing else sent one.
    let new_rows = match batch.as_ref().map(Batch::cte).transpose() {
        Ok(cte) => cte,
        Err(e) => return fail(&deps, &run_id, &skill_id, e.to_string()).await,
    };
    let payload = payload.or_else(|| batch.as_ref().map(Batch::payload));

    // 6b. The gate: read-only SQL before the program and the prompt. No rows
    // means nothing to do, so the run is skipped without starting either.
    // A message is the exception, for the reason a condition does not gate
    // one: what someone typed is the input, whatever the SQL found.
    let has_prompt = action.agent.as_ref().is_some_and(|s| !s.trim().is_empty());
    let has_command = action.command.as_ref().is_some_and(|c| !c.is_empty());
    let schema = skills::skill_schema_name(&action.id);
    let mut sql_context: Option<String> = None;
    let mut gate_rows: Option<serde_json::Value> = None;
    // The records the gate handed the run, when its rows name them in a
    // `source` column. The run's tools may only cite these.
    let mut run_sources: Option<Vec<String>> = None;
    // A program is not held to adding rows, so speech does not start one.
    if said && has_command {
        let msg = "This skill runs a program, and a request said aloud may only start a skill that reads and adds rows. Nothing ran.".to_string();
        return fail(&deps, &run_id, &skill_id, msg).await;
    }
    let settings_cte = crate::skill_templates::settings::gate_cte(&declared_settings, &settings.values);
    if let Some(sql) = action.run_sql.as_deref().filter(|s| !s.trim().is_empty()) {
        match run_sql::run(&deps.db, sql, new_rows.as_deref(), settings_cte.as_ref(), schema.as_deref()).await {
            Err(e) => {
                let msg = e.to_string();
                tracing::error!(skill_id, error = %msg, "gate failed");
                return fail(&deps, &run_id, &skill_id, msg).await;
            }
            Ok(result) if result.total == 0 && trigger != "message" => {
                let (status, summary, run_status) = if has_prompt || has_command {
                    ("skipped", "Its SQL returned no rows, so there was nothing to do.", SkillRunStatus::Skipped)
                } else {
                    ("success", "No rows.", SkillRunStatus::Success)
                };
                if let Err(e) = skills::complete_run(&deps.db, &run_id, status, 0, None, Some(summary)).await {
                    tracing::error!(skill_id, error = %e, "complete_run failed after an empty gate");
                }
                return SkillRunResult {
                    run_id: Some(run_id),
                    status: run_status,
                    summary: summary.to_string(),
                    error: None,
                };
            }
            Ok(result) if !has_prompt && !has_command => {
                let summary = format!("{} {}.", result.total, if result.total == 1 { "row" } else { "rows" });
                if let Err(e) = skills::complete_run(&deps.db, &run_id, "success", result.total, None, Some(&summary)).await {
                    tracing::error!(skill_id, error = %e, "complete_run failed after a gate");
                }
                maybe_archive_on_until(&deps.db, &action).await;
                return SkillRunResult { run_id: Some(run_id), status: SkillRunStatus::Success, summary, error: None };
            }
            Ok(result) => {
                if result.total > 0 {
                    sql_context = Some(result.for_prompt());
                    gate_rows = Some(result.for_program());
                    let named: Vec<String> =
                        result.rows.iter().filter_map(|r| r.get("source").and_then(|v| v.as_str()).map(str::to_string)).collect();
                    if !named.is_empty() {
                        run_sources = Some(named);
                    }
                }
            }
        }
    }

    // 6c. A data trigger hands its rows to the prompt as `new_rows`, before
    // whatever `run` returned, so a prompt that reads them has them even
    // when `run` only decided whether to wake it. A gate that reads
    // `new_rows` has already chosen which rows and columns the prompt sees.
    if let (Some(b), true) = (&batch, has_prompt && !gate_reads_new_rows(action.run_sql.as_deref())) {
        let rows = match new_rows_for_prompt(&deps.db, b, schema.as_deref()).await {
            Ok(rows) => rows,
            Err(e) => return fail(&deps, &run_id, &skill_id, e.to_string()).await,
        };
        sql_context = Some(match sql_context.take() {
            Some(from_run) => format!("{rows}\n\n{from_run}"),
            None => rows,
        });
    }

    // 7. Subprocess phase.
    let mut subprocess_summary: Option<String> = None;
    let mut subprocess_records: i64 = 0;
    if has_command {
        let command = action.command.clone().unwrap();
        match run_subprocess(
            &deps.db,
            &action,
            &command,
            credentials.clone(),
            payload.as_ref(),
            gate_rows.take(),
            &settings.values,
            &trigger,
            &run_id,
        )
        .await
        {
            Ok(outcome) => {
                subprocess_summary = Some(outcome.summary);
                subprocess_records = outcome.records;
            }
            Err(e) => {
                let msg = e.to_string();
                tracing::error!(skill_id, error = %msg, "subprocess phase failed");
                // A sign-in made through virtues-api can end where this
                // box cannot see it. Ask once, on a failure, so the
                // credential says so and the owner is asked to reconnect.
                if let Some(creds) = &credentials {
                    crate::api::vendor_api::mark_if_ended(&deps.db, creds).await;
                }
                return fail(&deps, &run_id, &skill_id, msg).await;
            }
        }
    }

    // 8. Agent phase.
    if let Some(prompt) = action.agent.as_ref().filter(|s| !s.trim().is_empty()) {
        let prompt = &crate::skill_templates::settings::fill(prompt, &settings.values);
        let joined: Option<String> = match (subprocess_summary.as_deref(), sql_context.as_deref()) {
            (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
            (a, b) => a.or(b).map(str::to_string),
        };
        let ctx = joined.as_deref();
        let passes = crate::agent::skill_runner::run_agent_loop(
            &deps.db,
            &deps.yjs,
            &action,
            prompt,
            ctx,
            &run_id,
            message.as_deref(),
            said,
            run_sources.clone(),
        )
        .await;
        match passes {
            Ok(agent_result) => {
                let steps = agent_result.steps as i64;
                let made_rows = match skills::run_made_rows(&deps.db, &run_id).await {
                    Ok(made) => made,
                    Err(e) => {
                        tracing::warn!(skill_id, error = %e, "could not read what the run wrote; it counts as having written something");
                        true
                    }
                };
                match agent_outcome(agent_result, subprocess_summary.clone(), made_rows, batch.is_some()) {
                    AgentOutcome::Quiet => {
                        if let Err(e) = skills::complete_run(&deps.db, &run_id, "skipped", steps, None, Some("Nothing to say.")).await {
                            tracing::error!(skill_id, error = %e, "complete_run failed after a quiet run");
                        }
                        return SkillRunResult {
                            run_id: Some(run_id),
                            status: SkillRunStatus::Skipped,
                            summary: "Nothing to say.".to_string(),
                            error: None,
                        };
                    }
                    AgentOutcome::Failed(msg) => {
                        if let Err(e) = skills::complete_run(
                            &deps.db,
                            &run_id,
                            "error",
                            steps,
                            Some(&msg),
                            None,
                        )
                        .await
                        {
                            tracing::error!(skill_id, error = %e, "complete_run failed while recording agent error");
                        }
                        return SkillRunResult {
                            run_id: Some(run_id),
                            status: SkillRunStatus::Failed,
                            summary: String::new(),
                            error: Some(msg),
                        };
                    }
                    AgentOutcome::BudgetExceeded { reason, reply } => {
                        // The model answers on the step a ceiling makes its last.
                        // That answer is the run's summary, with the reason beside
                        // it as the error, so a caller that needs the words
                        // (`tools::answers`) still has them.
                        let (summary, error) = match reply {
                            Some(reply) => (reply, Some(reason)),
                            None => (reason, None),
                        };
                        if let Err(e) = skills::complete_run(
                            &deps.db,
                            &run_id,
                            "budget_exceeded",
                            steps,
                            error.as_deref(),
                            Some(&summary),
                        )
                        .await
                        {
                            tracing::error!(skill_id, error = %e, "complete_run failed after budget stop");
                        }
                        return SkillRunResult {
                            run_id: Some(run_id),
                            status: SkillRunStatus::BudgetExceeded,
                            summary,
                            error,
                        };
                    }
                    AgentOutcome::Success(summary) => {
                        if let Err(e) = skills::complete_run(
                            &deps.db,
                            &run_id,
                            "success",
                            steps,
                            None,
                            Some(&summary),
                        )
                        .await
                        {
                            tracing::error!(skill_id, error = %e, "complete_run failed after agent success");
                        }
                        maybe_archive_on_until(&deps.db, &action).await;
                        return SkillRunResult {
                            run_id: Some(run_id),
                            status: SkillRunStatus::Success,
                            summary,
                            error: None,
                        };
                    }
                }
            }
            Err(e) => {
                let msg = e.to_string();
                tracing::error!(skill_id, error = %msg, "agent phase failed");
                return fail(&deps, &run_id, &skill_id, msg).await;
            }
        }
    }

    // 9. Complete run.
    let summary = subprocess_summary.unwrap_or_default();
    if let Err(e) =
        skills::complete_run(&deps.db, &run_id, "success", subprocess_records, None, Some(&summary)).await
    {
        tracing::error!(skill_id, error = %e, "complete_run failed at end of run");
    }
    maybe_archive_on_until(&deps.db, &action).await;
    SkillRunResult {
        run_id: Some(run_id),
        status: SkillRunStatus::Success,
        summary,
        error: None,
    }
}

/// How an agent pass is recorded on its run row.
#[derive(Debug, PartialEq)]
enum AgentOutcome {
    Failed(String),
    /// A ceiling stopped it: why, and what the model answered on its last
    /// step, when it answered.
    BudgetExceeded { reason: String, reply: Option<String> },
    Success(String),
    /// It ended with nothing to say and made nothing, so it is recorded as
    /// skipped and adds no Inbox item.
    Quiet,
}

/// Decide the run's status from what the agent loop reported. Only a clean
/// finish is `Success`, and only `Success` reaches `maybe_archive_on_until` —
/// so `until = "once"` never archives a skill whose one job did not run.
/// An error wins over a ceiling stop: it is the reason the work is missing.
/// A ceiling stop is partial by definition, so it is neither success nor
/// failure.
///
/// The step ceiling counts as a ceiling stop only for a run that was handed
/// a data trigger's rows (`rows_handed`): its stop gives the rows back, and
/// the next run reads the ones it did not reach. Any other run that used its
/// last step answered with what it had, which is its result.
fn agent_outcome(
    result: crate::agent::skill_runner::AgentLoopResult,
    subprocess_summary: Option<String>,
    made_rows: bool,
    rows_handed: bool,
) -> AgentOutcome {
    if let Some(msg) = result.error {
        return AgentOutcome::Failed(msg);
    }
    let reply = result.message.clone().filter(|m| !m.trim().is_empty());
    if let Some(reason) = result.budget_stopped {
        return AgentOutcome::BudgetExceeded { reason, reply };
    }
    if let (Some(reason), true) = (result.step_stopped.clone(), rows_handed) {
        return AgentOutcome::BudgetExceeded { reason, reply };
    }
    let said = result.message.filter(|m| !m.trim().is_empty()).or(subprocess_summary.filter(|s| !s.trim().is_empty()));
    match said {
        Some(summary) => AgentOutcome::Success(summary),
        None if result.pages_written > 0 || made_rows => AgentOutcome::Success(String::new()),
        None => AgentOutcome::Quiet,
    }
}

// ============================================================================
// Lifecycle
// ============================================================================

/// Post-success lifecycle check. `until` semantics: NULL/empty = forever;
/// the literal `once` = archive after this (first) success; anything else =
/// a SQL boolean, archive when it evaluates true. Evaluation reuses the
/// hardened `eval_until` path (read-only tx, timeout, local timezone).
/// Failures are logged, never fatal — a broken `until` must not fail a run
/// that already succeeded.
async fn maybe_archive_on_until(db: &PgPool, action: &Skill) {
    let Some(until) = action.until.as_deref().map(str::trim) else {
        return;
    };
    if until.is_empty() {
        return;
    }
    let done = if until.eq_ignore_ascii_case("once") {
        true
    } else {
        match eval_until(db, until).await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(skill_id = %action.id, error = %e, "until evaluation failed; not archiving");
                false
            }
        }
    };
    if done {
        tracing::info!(skill_id = %action.id, "lifecycle complete (until met); archiving");
        if let Err(e) = skills::archive_skill(db, &action.id).await {
            tracing::error!(skill_id = %action.id, error = %e, "archive_skill failed");
        }
    }
}

// ============================================================================
// Condition evaluation
// ============================================================================

/// Evaluate an `until` SQL expression (`every … until <date>` writes one).
/// Returns true if the expression is truthy, false otherwise (NULL is false).
///
/// The expression is LLM/user-authored, so it runs hardened: inside a
/// READ ONLY transaction (rolled back regardless), under a short
/// statement_timeout, with the session timezone set to the box's
/// home_timezone so clock-based gates like
/// `extract(hour from now()) < 6` mean the user's local time, not UTC.
/// The result is cast to boolean, so both boolean and integer expressions
/// evaluate correctly.
async fn eval_until(db: &PgPool, condition: &str) -> Result<bool> {
    let mut tx = db
        .begin()
        .await
        .map_err(|e| Error::Database(format!("condition tx begin failed: {e}")))?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("condition read-only set failed: {e}")))?;
    sqlx::query("SET LOCAL statement_timeout = '5s'")
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("condition timeout set failed: {e}")))?;
    crate::timezone::set_local_timezone(&mut *tx, None)
        .await
        .map_err(|e| Error::Database(format!("condition timezone set failed: {e}")))?;

    let sql = format!("SELECT (({}))::boolean AS result", condition);
    let result: Option<bool> = sqlx::query_scalar(&sql)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("condition sql failed: {e}")))?;
    tx.rollback().await.ok();
    Ok(result.unwrap_or(false))
}

// ============================================================================
// Credentials
// ============================================================================

/// Load a credential and hand the subprocess a fully-decrypted view.
///
/// The returned JSON shape matches the connectors charter: subprocess sees
/// plaintext `secrets` (shape per the connector manifest) plus identity and
/// metadata. The master encryption key never crosses the subprocess boundary.
///
/// ```json
/// {
///   "id": "cred_...",
///   "source_id": "ios",
///   "secrets": { "token": "<plaintext>" },
///   "metadata": { "device_id": "...", ... }
/// }
/// ```
async fn load_credentials(db: &PgPool, credential_id: &str) -> Result<serde_json::Value> {
    // Just-in-time refresh: if the access token is expired or about to expire,
    // call the proxy now so the subprocess always sees a valid token. No-op
    // for kinds without `expires_at` (api_key, self_issued_bearer, Plaid).
    // Errors here surface as a failed dispatch — better than handing the
    // subprocess a dead token and watching it 401.
    virtues_helpers::auth::ensure_fresh(db, credential_id)
        .await
        .map_err(|e| Error::Other(format!("credential refresh failed for {credential_id}: {e}")))?;

    // `metadata` is a JSONB column — decode it straight into a `Value`, not a
    // `String`. (Pre-Postgres it was a TEXT JSON string read via `from_str`;
    // the migration to JSONB made that decode fail with "Rust type String is
    // not compatible with SQL type JSONB", which silently broke every ingest.)
    // `secrets_ciphertext` stays TEXT (it's opaque ciphertext, not JSON).
    let row: Option<(String, String, serde_json::Value)> = sqlx::query_as(
        r#"SELECT key, secrets_ciphertext, metadata
             FROM credentials
            WHERE id = $1 AND kind = 'source' AND status = 'active'"#,
    )
    .bind(credential_id)
    .fetch_optional(db)
    .await
    .map_err(|e| Error::Database(format!("failed to load credential: {e}")))?;

    let Some((source_id, secrets_ciphertext, metadata_value)) = row else {
        return Err(Error::NotFound(format!(
            "credential not found or not active: {credential_id}"
        )));
    };

    let encryptor = crate::crypto::TokenEncryptor::from_env()?;
    let secrets_plaintext = encryptor.decrypt(&secrets_ciphertext).map_err(|e| {
        Error::Other(format!(
            "failed to decrypt credential {credential_id}: {e}"
        ))
    })?;
    let secrets: serde_json::Value = serde_json::from_str(&secrets_plaintext)
        .unwrap_or_else(|_| serde_json::json!({}));

    // Normalize JSON `null` (or a non-object) to `{}` so downstream always sees
    // an object, matching the prior `from_str(...).unwrap_or({})` behavior.
    let metadata = if metadata_value.is_object() {
        metadata_value
    } else {
        serde_json::json!({})
    };

    // A sign-in made through virtues-api holds no vendor token. Its skills
    // get this box's Virtues key and the address that stands in for the
    // vendor's hosts instead (`api::vendor_api`).
    let secrets = match crate::api::vendor_api::skill_secrets(db, &source_id, &metadata).await {
        Ok(Some(routed)) => routed,
        Ok(None) => secrets,
        Err(e) => return Err(Error::Other(format!("could not route credential {credential_id}: {e}"))),
    };

    Ok(serde_json::json!({
        "id": credential_id,
        "source_id": source_id,
        "secrets": secrets,
        "metadata": metadata,
    }))
}

// ============================================================================
// Subprocess phase
// ============================================================================

/// Per-skill subprocess ceiling: `config.limits.timeout_s`, falling back to
/// the global default. Skills with long legitimate runs declare their own —
/// e.g. embedding_index's initial-onboarding drain is hours of real work, so
/// its manifest carries `[config.limits] timeout_s = 7500` and its internal
/// 2-hour wall-clock limit exits cleanly rather than being SIGKILLed.
///
/// Parsing lives in [`limits::Limits`] with every other cap; this stays as the
/// call-site shorthand.
fn subprocess_timeout(action: &Skill) -> std::time::Duration {
    Limits::from_config(&action.config).subprocess_timeout()
}

/// What a successful subprocess phase produced: the one-line summary plus the
/// processed-record count (for `app_skill_runs.records_processed`).
struct SubprocessOutcome {
    summary: String,
    records: i64,
}

/// Environment every skill gets. Deliberately short: a skill receives its
/// config, its payload and its already-decrypted credentials on **stdin**, so
/// the environment is for reaching the box's own services, not for secrets.
/// Whether the box sets `name` in a skill's environment itself, so an
/// skill may not declare it as one of its `secrets`: the passthrough list,
/// the box key, and anything under the `VIRTUES_` prefix.
pub fn reserved_env_name(name: &str) -> bool {
    ENV_PASSTHROUGH.contains(&name) || name.starts_with("VIRTUES_")
}

const ENV_PASSTHROUGH: &[&str] = &[
    // Process basics. Without PATH a bare `python3` argv0 cannot resolve.
    "PATH",
    "HOME",
    "LANG",
    "LC_ALL",
    "TZ",
    "RUST_LOG",
    "RUST_BACKTRACE",
    // The box's own Postgres. `virtues_helpers::connect_from_env` reads these.
    "DATABASE_URL",
    "DATABASE_MAX_CONNECTIONS",
    // Where the box keeps its data, and the paths skills resolve against.
    //
    // STORAGE_PATH is the one `lake::lake_root()` actually reads. This list
    // used to carry VIRTUES_DATA_DIR and VIRTUES_LAKE_DIR instead — two names
    // that NOTHING in the system ever set — so every skill subprocess
    // resolved the lake by fallback while the server resolved it by config:
    // on a CI-built binary the fallback is the GitHub runner's absolute
    // CARGO_MANIFEST_DIR path, and on a box `/var/lib/virtues/lake` beside a
    // configured data-disk lake. Either way `lake::archive` died with EACCES,
    // every mac_ingest run 500'd, and the first box to exercise the lake from
    // a skill shipped zero bytes ever. lake.rs:95 warns about exactly this
    // divergence class — "one function is the fix" — and this allowlist had
    // reintroduced it at the process boundary.
    "STORAGE_PATH",
    "VIRTUES_SKILLS_DIR",
    "VIRTUES_SKILL_STATE_DIR",
    "VIRTUES_SKILLS_BIN_DIR",
    "VIRTUES_BIN",
    // Outbound service endpoints (no credentials in either).
    "VIRTUES_OAUTH_PROXY_URL",
    "VIRTUES_API_URL",
    "ENVIRONMENT",
];

/// Spawn shipped code, or unshipped code on a developer machine, directly:
/// `env_clear` plus exactly what we chose to pass. Code that did not ship
/// runs in the sandbox instead (`sandboxed`).
fn direct_command(program: &std::path::Path, args: &[String], env: &[(String, String)]) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.env_clear();
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd
}

/// A file a sandboxed run needs until it ends, such as its environment or its
/// credentials: mode 0600, in a folder only the box user can open and the
/// unit itself is denied, and removed when dropped.
///
/// Drop does not run when the server dies without unwinding (SIGKILL, the
/// OOM killer, power loss), so the first run in each server process also
/// removes whatever an earlier process left in the folder ([`Self::sweep_once`]).
pub(crate) struct RunFile {
    path: std::path::PathBuf,
}

impl RunFile {
    /// The folder every run file lives in. `crate::box_files` lists it, so
    /// `reset` removes it.
    pub(crate) fn dir() -> std::path::PathBuf {
        crate::paths::data_dir().join("skill-env")
    }

    /// Remove the run files an earlier server process left behind, once per
    /// process and before this process writes its first. Only the server runs
    /// skills, and every jailed run is its child, so at that point no file in
    /// the folder belongs to a run that is still starting.
    fn sweep_once() {
        static SWEPT: std::sync::Once = std::sync::Once::new();
        SWEPT.call_once(|| {
            let dir = Self::dir();
            let removed = remove_run_files_in(&dir);
            if removed > 0 {
                tracing::info!(
                    "removed {removed} skill run file(s) that an earlier server process left in {}",
                    dir.display()
                );
            }
        });
    }

    fn write(extension: &str, contents: &[u8]) -> Result<Self> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

        Self::sweep_once();
        let dir = Self::dir();
        let fail = |what: &str, e: std::io::Error| {
            Error::Other(format!("could not {what} a file for the skill's run in {}: {e}", dir.display()))
        };
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| fail("create a folder for", e))?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| fail("restrict the folder of", e))?;
        let path = dir.join(format!("{}.{extension}", uuid::Uuid::new_v4()));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| fail("create", e))?;
        // Owned from here, so a failed write still removes the file.
        let run_file = Self { path };
        file.write_all(contents).map_err(|e| fail("write", e))?;
        Ok(run_file)
    }
}

impl Drop for RunFile {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            tracing::warn!("could not remove skill run file {}: {e}", self.path.display());
        }
    }
}

/// Remove everything in `dir` and return how many entries went. A missing
/// folder means no run has written one yet, which is not an error.
fn remove_run_files_in(dir: &std::path::Path) -> usize {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return 0,
        Err(e) => {
            tracing::warn!("could not read {} to remove old skill run files: {e}", dir.display());
            return 0;
        }
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let gone = match entry.file_type() {
            Ok(t) if t.is_dir() => std::fs::remove_dir_all(&path),
            _ => std::fs::remove_file(&path),
        };
        match gone {
            Ok(()) => removed += 1,
            Err(e) => tracing::warn!("could not remove old skill run file {}: {e}", path.display()),
        }
    }
    removed
}

/// `KEY="value"` lines for `EnvironmentFile=`. Inside double quotes systemd
/// takes `\\` and `\"` as escapes and everything else literally, newlines
/// and `$` included (checked against systemd 255 on a box). HOME is left out:
/// the sandbox sets its own.
fn env_file_contents(env: &[(String, String)]) -> String {
    env.iter()
        .filter(|(k, _)| k != "HOME")
        .map(|(k, v)| format!("{k}=\"{}\"\n", v.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect()
}

pub(crate) fn which_systemd_run() -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join("systemd-run"))
            .find(|p| p.is_file())
    })
}

/// Whether this skill's code shipped with the box, decided by **where the
/// folder actually is** rather than by what its manifest claims. A manifest's
/// `owner` is attacker-controlled — a package can declare `owner = "system"` —
/// so it must not gate anything security-relevant. The filesystem cannot lie.
fn is_shipped_skill(skill_id: &str) -> bool {
    let Some(dir) = crate::skill_templates::dir_for_skill_id(skill_id) else {
        // Unknown to the catalog: treat as untrusted.
        return false;
    };
    let resolved = crate::skill_templates::resolve_skill_dir(&dir);
    let shipped = crate::skill_templates::shipped_root();
    match (resolved.canonicalize(), shipped.canonicalize()) {
        (Ok(r), Ok(s)) => r.starts_with(s),
        // If either path can't be resolved we cannot prove provenance, so we
        // don't grant on it.
        _ => false,
    }
}

/// Build the subprocess environment.
///
/// The spawn used to inherit the server's entire environment, which handed
/// every skill `VIRTUES_ENCRYPTION_KEY` — the master key for the whole
/// credential vault — and the unscoped `DATABASE_URL`. That made
/// `load_credentials`' promise ("the master encryption key never crosses the
/// subprocess boundary") true of the stdin payload and false in fact, and it
/// meant any imported package could decrypt every credential on the box.
///
/// `credential_refresh` genuinely needs the key: it re-encrypts rotated tokens
/// through `ensure_fresh`. So the key is granted, but only to code that shipped
/// with the box — never to an imported or authored package.
fn env_pairs(skill_id: &str, shipped: bool) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = ENV_PASSTHROUGH
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| ((*k).to_string(), v)))
        .collect();
    // Two conditions, both required: the skill must declare it needs the key,
    // and its code must have shipped with the box. The declaration keeps the
    // grant auditable from the manifest instead of implicit in provenance; the
    // provenance check keeps a package from simply declaring its way in.
    if shipped && crate::skill_templates::declares_vault_key_need(skill_id) {
        if let Ok(val) = std::env::var("VIRTUES_ENCRYPTION_KEY") {
            out.push(("VIRTUES_ENCRYPTION_KEY".to_string(), val));
        }
    }
    // The dev-only wallet override (`make dev` sets it; prod leaves it unset and
    // `BearerClient::ensure_bearer` reads the vault through the pool instead).
    // The Plaid syncs call virtues-api for every page of transactions, so
    // without this they fail on a dev box with "no virtues_api key" — env_clear
    // took it away and nothing else supplies it. Shipped-only: it spends the
    // user's wallet, and an imported package has no business presenting it.
    if shipped {
        if let Ok(val) = std::env::var("VIRTUES_API_KEY") {
            if !val.is_empty() {
                out.push(("VIRTUES_API_KEY".to_string(), val));
            }
        }
    }
    out
}

/// The owner's `env` secrets this skill declares, as environment variables.
/// [`unready`] skips a run whose key is not set before it starts; a key
/// removed in between fails the run here with the same sentence.
async fn declared_env_secrets(db: &PgPool, skill_id: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut missing = Vec::new();
    for name in crate::skill_templates::declared_secrets(skill_id) {
        match crate::secrets::get(db, crate::secrets::Kind::Env, &name)
            .await
            .map_err(|e| Error::Other(format!("reading {name}: {e:#}")))?
        {
            Some((value, _)) => out.push((name, value)),
            None => missing.push(name),
        }
    }
    if !missing.is_empty() {
        return Err(Error::Other(missing_secrets_sentence(&missing)));
    }
    Ok(out)
}

/// Why `skill` cannot run yet, as the sentence its skipped run records, or
/// `None` when it can: a required setting with no value, or, for a skill
/// with a program, a declared key that is not set. The data trigger asks
/// this before it takes rows, so rows wait for the skill to be ready.
pub(crate) async fn unready(db: &PgPool, skill: &Skill) -> Result<Option<String>> {
    let declared = crate::skill_templates::declared_settings(&skill.id);
    let settings = crate::skill_templates::settings::resolve(&declared, skill.config.get("settings"));
    unready_with(db, skill, &settings).await
}

async fn unready_with(
    db: &PgPool,
    skill: &Skill,
    settings: &crate::skill_templates::settings::Resolved,
) -> Result<Option<String>> {
    let mut why = Vec::new();
    if !settings.missing.is_empty() {
        why.push(crate::skill_templates::settings::missing_sentence(&settings.missing));
    }
    if skill.command.as_ref().is_some_and(|c| !c.is_empty()) {
        let mut missing = Vec::new();
        for name in crate::skill_templates::declared_secrets(&skill.id) {
            let set = crate::secrets::get(db, crate::secrets::Kind::Env, &name)
                .await
                .map_err(|e| Error::Other(format!("reading {name}: {e:#}")))?
                .is_some();
            if !set {
                missing.push(name);
            }
        }
        if !missing.is_empty() {
            why.push(missing_secrets_sentence(&missing));
        }
    }
    Ok((!why.is_empty()).then(|| why.join(" ")))
}

/// "Add OPENAI_API_KEY in Settings, under Keys." Names joined
/// as a person would list them.
fn missing_secrets_sentence(missing: &[String]) -> String {
    let names = match missing {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("Add {names} in Settings, under Keys.")
}

/// The `config` a subprocess receives: its saved state with the row's config
/// laid over it, so a sync gets its cursor back and a manifest change (a new
/// limit) still wins over a stale copy the code returned.
async fn input_config(db: &PgPool, action: &Skill) -> Result<serde_json::Value> {
    let state: serde_json::Value = sqlx::query_scalar("SELECT state FROM app_skills WHERE id = $1")
        .bind(&action.id)
        .fetch_one(db)
        .await
        .map_err(|e| Error::Database(format!("failed to read skill state: {e}")))?;
    Ok(merge_config(state, &action.config))
}

/// The skill's `websites:` from its config, when it lists any.
fn listed_websites(config: &serde_json::Value) -> Option<Vec<String>> {
    let list: Vec<String> = config
        .get("websites")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    (!list.is_empty()).then_some(list)
}

fn merge_config(state: serde_json::Value, config: &serde_json::Value) -> serde_json::Value {
    let mut merged = match state {
        serde_json::Value::Object(m) => m,
        _ => serde_json::Map::new(),
    };
    if let serde_json::Value::Object(cfg) = config {
        for (k, v) in cfg {
            merged.insert(k.clone(), v.clone());
        }
    }
    serde_json::Value::Object(merged)
}

async fn run_subprocess(
    db: &PgPool,
    action: &Skill,
    command: &[String],
    credentials: Option<serde_json::Value>,
    payload: Option<&serde_json::Value>,
    gate: Option<serde_json::Value>,
    settings: &serde_json::Map<String, serde_json::Value>,
    trigger: &str,
    run_id: &str,
) -> Result<SubprocessOutcome> {
    let argv0 = command
        .first()
        .ok_or_else(|| Error::Other("action command is empty".to_string()))?;
    let program = resolve_program(argv0);
    // A resolved workspace-binary path must exist; a bare interpreter name
    // (python3, node) is left for the OS to find on PATH at spawn time.
    if program.to_string_lossy().contains('/') && !program.exists() {
        return Err(Error::Other(format!(
            "action binary not found: {}",
            program.display()
        )));
    }
    // A bare name nothing resolved and nothing on PATH answers to. Left to
    // the OS, it fails inside the sandbox as `/usr/bin/env: 'x': No such
    // file or directory`, or as a broken pipe once the input is written,
    // neither of which says what is wrong (VIR-444).
    if !program.to_string_lossy().contains('/') && !on_path(argv0) {
        return Err(Error::Other(format!("Its program, {argv0}, is missing from your server")));
    }

    let shipped = is_shipped_skill(&action.id);
    let sandbox = sandboxed::placement(shipped)? == sandboxed::Placement::Sandbox;
    if sandbox {
        if let Some(why) = sandboxed::over_lake_limit(&action.id).await? {
            return Err(Error::Other(why));
        }
    }

    // A sandboxed run reads its credentials from a file only it can open,
    // so stdin carries none.
    let input = SkillInput {
        config: input_config(db, action).await?,
        credentials: if sandbox { None } else { credentials.clone() },
        payload: payload.cloned(),
        trigger: Some(trigger.to_string()),
        gate,
        settings: (!settings.is_empty()).then(|| serde_json::Value::Object(settings.clone())),
    };
    let stdin_bytes = serde_json::to_vec(&input)
        .map_err(|e| Error::Other(format!("failed to serialize action input: {e}")))?;

    let declared = declared_env_secrets(db, &action.id).await?;
    // The run's way out: any public host, through the box's proxy, which
    // records every request on the run. Dropping it stops the proxy and
    // removes the socket.
    let proxy = if sandbox { Some(sandboxed::start_proxy(run_id, crate::egress::Grant::new())?) } else { None };
    // A shipped program whose file names `websites` may ask the server's
    // browser for pages on them (`chromium::run_socket`).
    let browser = match listed_websites(&action.config) {
        Some(list) if shipped && crate::chromium::can_run() => Some(
            crate::chromium::run_socket::RunSocket::start(list, credentials.clone())
                .map_err(|e| Error::Other(format!("could not open the browser's socket for the run: {e}")))?,
        ),
        _ => None,
    };
    // `_run_files` live until the run ends; dropping them removes the files.
    let (mut cmd, _run_files) = if sandbox {
        let env = sandboxed::env(run_id, declared);
        sandboxed::command(
            &action.id,
            &program,
            &command[1..],
            subprocess_timeout(action),
            &env,
            credentials.as_ref(),
            proxy.as_ref().map(|p| p.path()),
        )?
    } else {
        let mut env = env_pairs(&action.id, shipped);
        if let Some(b) = &browser {
            env.push((crate::chromium::run_socket::ENV.to_string(), b.path().to_string_lossy().into_owned()));
        }
        // The run the subprocess's AI calls are recorded against, so this
        // skill's spend reaches its `max_llm_cost_per_day` (`limits.rs`).
        env.push((crate::virtues_api::client::SKILL_RUN_ENV.to_string(), run_id.to_string()));
        env.extend(declared);
        (direct_command(&program, &command[1..], &env), Vec::new())
    };

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| Error::Other(format!("failed to spawn action command: {e}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&stdin_bytes)
            .await
            .map_err(|e| Error::Other(format!("failed to write stdin: {e}")))?;
    }

    // Bound the wait so a hung action can't hold the per-action run lock (and thus
    // block every future webhook for this action) indefinitely. On timeout the
    // wait future is dropped; `kill_on_drop` then SIGKILLs the child, and the
    // caller records the run as `error`, freeing the lock.
    // When sandboxed, RuntimeMaxSec is the real enforcer and this is only a
    // backstop — equal values mean the tokio clock (which starts before
    // systemd-run has finished setting the unit up) always wins, and dropping
    // the future SIGKILLs the systemd-run *client*, not the unit, which PID 1
    // owns. The skill would keep running with its pipes closed while the
    // per-skill lock was already released. Same grace `code.rs` uses.
    let ceiling = if !sandbox {
        subprocess_timeout(action)
    } else {
        subprocess_timeout(action) + std::time::Duration::from_secs(10)
    };
    let output = match tokio::time::timeout(ceiling, child.wait_with_output()).await {
        Ok(res) => {
            res.map_err(|e| Error::Other(format!("failed to wait for action subprocess: {e}")))?
        }
        Err(_) => {
            return Err(Error::Other(format!(
                "action subprocess timed out after {}s",
                ceiling.as_secs()
            )));
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    // Whatever the run left in its lake folder, it is indexed, failed run or
    // not. An index that fails is logged and does not fail the run.
    if sandbox {
        if let Err(e) = sandboxed::index_lake_folder(db, &action.id).await {
            tracing::error!(skill_id = %action.id, error = %e, "could not index the skill's lake folder");
        }
    }
    let mut requests = Vec::new();
    if let Some(proxy) = proxy {
        requests.extend(proxy.finish(std::time::Duration::from_secs(2)).await);
    }
    if let Some(b) = browser {
        requests.extend(b.finish().await);
    }
    if !requests.is_empty() {
        if let Err(e) = sandboxed::record_requests(db, run_id, &requests).await {
            tracing::error!(skill_id = %action.id, error = %e, "could not record the run's network requests");
        }
    }

    if !output.status.success() {
        // Emit before returning. The error string goes to the run row, which
        // holds one field: on a crash that printed a backtrace, the row shows
        // a wall of text and the journal shows nothing. This is the case the
        // line-by-line emit exists for.
        if !stderr.trim().is_empty() {
            emit_subprocess_stderr(&action.id, &stderr);
        }
        return Err(Error::Other(if stderr.is_empty() {
            format!("subprocess exited with status {}", output.status)
        } else {
            stderr
        }));
    }

    let skill_output: SkillOutput = serde_json::from_str(&stdout).map_err(|e| {
        Error::Other(format!(
            "failed to parse subprocess stdout JSON: {e}. raw: {}",
            &stdout[..stdout.len().min(500)]
        ))
    })?;

    // What the code hands back is its state for the next run. It goes in
    // `state`, never `config`: reconcile replaces a shipped skill's config
    // with the manifest's, and a cursor kept there was wiped on every boot.
    sqlx::query("UPDATE app_skills SET state = $1, updated_at = now() WHERE id = $2")
        .bind(&skill_output.config)
        .bind(&action.id)
        .execute(db)
        .await
        .map_err(|e| Error::Database(format!("failed to save skill state: {e}")))?;

    // What it says it wrote, shown on the run as what it made.
    for (table, rows) in &skill_output.wrote {
        if let Err(e) = skills::record_rows_output(db, run_id, table, *rows).await {
            tracing::warn!(skill_id = %action.id, table, error = %e, "could not record what the run says it wrote");
        }
    }

    // Surface stderr even on a clean exit. An action can succeed (exit 0, valid
    // JSON) while warning on stderr — that channel used to be swallowed, which
    // is exactly how the transcription runaway stayed invisible. Log it, and
    // fold a short tail into the run summary so it shows in the Telemetry tab.
    let mut summary = skill_output.result;
    if !stderr.trim().is_empty() {
        emit_subprocess_stderr(&action.id, &stderr);
        let tail: String = stderr.trim().chars().rev().take(500).collect::<Vec<_>>()
            .into_iter().rev().collect();
        summary = format!("{summary}\n[stderr] {tail}");
    }

    Ok(SubprocessOutcome {
        summary,
        records: skill_output.records,
    })
}

/// Re-emit a subprocess's stderr into the box's own log, one line per line,
/// inside whatever run span is current — and, when the line is one of our own
/// structured records, as fields rather than as a sentence about fields.
///
/// # Why this parses instead of quoting
///
/// A skill is a subprocess, so anything it logs reaches the journal only by
/// passing through here. When this simply quoted the line, a skill's
/// `kind="collector.permission.granted"` arrived as TEXT inside the runner's
/// `message`, where `.kind` is null and no filter can find it. Skill events
/// were the one class of event this whole vocabulary could not query — which
/// is the thing it exists for. Verified on a real box on 2026-09-16: the
/// permission-change line was correct, readable, and unfindable.
///
/// There was a false choice underneath it. Skills emitted JSON, the runner
/// wrapped it in more JSON, and a reader had to parse `.message` twice; the
/// first fix made skills emit text, which fixed the reading and broke the
/// filtering. The answer is neither — skills emit structure and the runner
/// UNWRAPS it, so the fields become the box's own.
///
/// `kind` and the skill's level are hoisted, because those are what a reader
/// filters on. Everything else the skill attached is kept in `detail` as
/// compact JSON: the tracing macros need field names known at compile time,
/// so a skill's own vocabulary cannot become real fields here without a
/// registry nobody wants to maintain.
///
/// A line that is NOT one of our records — a panic, a backtrace, a C library
/// writing to stderr — is emitted verbatim at `warn`. It is still the most
/// important thing a skill ever prints.
///
/// Bounded: a runaway skill can print megabytes, and journald will rate-limit
/// the unit and drop *other* lines to make room. 200 lines is well past any
/// real diagnostic and far short of a flood.
fn emit_subprocess_stderr(skill_id: &str, stderr: &str) {
    const MAX_LINES: usize = 200;
    let source = format!("skill:{skill_id}");
    let mut lines = stderr.lines().filter(|l| !l.trim().is_empty());
    let mut shown = 0usize;
    for line in lines.by_ref().take(MAX_LINES) {
        match parse_skill_line(line) {
            Some(rec) => emit_skill_record(skill_id, &source, rec),
            // Not ours to interpret: a panic, a backtrace, a C library. Keep it
            // exactly as written.
            None => tracing::warn!(
                skill_id = %skill_id,
                source = %source,
                "skill stderr: {line}"
            ),
        }
        shown += 1;
    }
    let dropped = lines.count();
    if dropped > 0 {
        tracing::warn!(
            skill_id = %skill_id,
            source = %source,
            shown,
            dropped,
            "skill stderr truncated — the rest is in the run summary tail"
        );
    }
}

/// One of our structured records, taken apart.
struct SkillRecord {
    level: String,
    message: String,
    kind: String,
    /// Whatever else the skill attached, as compact JSON. Empty when there
    /// was nothing but the standard fields.
    detail: String,
}

/// Recognize a line as one of our own log records. Returns `None` for anything
/// else, which is the common and important case (panics).
fn parse_skill_line(line: &str) -> Option<SkillRecord> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let obj = v.as_object()?;
    // `level` + `message` is the shape our JSON formatter writes. Requiring
    // both keeps us from mangling a skill that happens to print a JSON
    // payload of its own.
    let level = obj.get("level")?.as_str()?.to_string();
    let message = obj.get("message")?.as_str().unwrap_or_default().to_string();
    let kind = obj
        .get("kind")
        .and_then(|k| k.as_str())
        .unwrap_or("skill.log")
        .to_string();

    // Everything the skill added beyond the standard envelope. `target` is
    // dropped: it names a module inside the subprocess, and the run span
    // already says which skill this is.
    let rest: serde_json::Map<String, serde_json::Value> = obj
        .iter()
        .filter(|(k, _)| {
            !matches!(
                k.as_str(),
                "level" | "message" | "kind" | "timestamp" | "target" | "span" | "spans"
            )
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let detail = if rest.is_empty() {
        String::new()
    } else {
        serde_json::Value::Object(rest).to_string()
    };

    Some(SkillRecord {
        level,
        message,
        kind,
        detail,
    })
}

/// Emit a parsed skill record as the box's own, at the skill's own level.
///
/// The level is the skill's, not a blanket `warn`. Re-labelling a skill's
/// INFO as a box WARN inflates every routine line into something that looks
/// like a problem, and it was doing exactly that for every skill on the box.
///
/// `source` is what keeps this honest in the other direction: these lines came
/// from a subprocess, and `cli/report_crash.rs` excludes them from the crash
/// beacon by that field. A skill's ERROR is a real error and belongs in the
/// journal at ERROR — but it is also the likeliest place for a filename or a
/// fragment of the user's own content to appear, and it is rarely why the
/// daemon died.
fn emit_skill_record(skill_id: &str, source: &str, rec: SkillRecord) {
    match rec.level.as_str() {
        "ERROR" => tracing::error!(
            skill_id = %skill_id, source = %source, kind = %rec.kind,
            detail = %rec.detail, "{}", rec.message
        ),
        "WARN" => tracing::warn!(
            skill_id = %skill_id, source = %source, kind = %rec.kind,
            detail = %rec.detail, "{}", rec.message
        ),
        "DEBUG" | "TRACE" => tracing::debug!(
            skill_id = %skill_id, source = %source, kind = %rec.kind,
            detail = %rec.detail, "{}", rec.message
        ),
        _ => tracing::info!(
            skill_id = %skill_id, source = %source, kind = %rec.kind,
            detail = %rec.detail, "{}", rec.message
        ),
    }
}

/// Default deployed location for skill programs, matching the installer's
/// `InstallConfig::skills_bin_dir` (`$INSTALL_PREFIX/libexec/virtues`), which
/// it also writes as `VIRTUES_SKILLS_BIN_DIR`.
const WELL_KNOWN_SKILLS_BIN_DIR: &str = "/usr/local/libexec/virtues";

/// Resolve a command's program (argv[0]) to something spawnable.
///
/// A bare name (no path separator) is first looked up as a Cargo-built action
/// binary — `$VIRTUES_SKILLS_BIN_DIR/<name>` in production, then the
/// well-known install dir, else `target/{release,debug}/<name>` walking up from
/// cwd. If no workspace binary matches (e.g. `python3`, `node`) the name is
/// returned verbatim so the OS resolves it on `PATH`. Explicit paths
/// (`./x`, `/usr/bin/x`) pass through.
/// Whether a bare program name is a file in one of `PATH`'s folders.
fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}

pub(crate) fn resolve_program(argv0: &str) -> PathBuf {
    if argv0.contains('/') {
        return PathBuf::from(argv0);
    }

    if let Ok(bin_dir) = std::env::var("VIRTUES_SKILLS_BIN_DIR") {
        let p = PathBuf::from(bin_dir).join(argv0);
        if p.exists() {
            return p;
        }
    }

    // Well-known install location (matches the installer's
    // `InstallConfig::skills_bin_dir`), so a deployed box still resolves
    // skill binaries even if VIRTUES_SKILLS_BIN_DIR didn't reach the process
    // environment. Dev builds fall through to the target/ walk below.
    let installed = PathBuf::from(WELL_KNOWN_SKILLS_BIN_DIR).join(argv0);
    if installed.exists() {
        return installed;
    }

    // Dev: look beside the running binary. Skill binaries are built into the
    // same profile directory as virtues-core itself, so this holds wherever
    // cargo puts them — and it has to, because the target dir is not `./target`
    // here: `.cargo/config.toml` redirects it to a shared cache so parallel
    // worktrees don't each cold-build 67GB. The `target/` walk below assumed the
    // default layout and silently missed, leaving a bare argv0 that the OS then
    // failed to find on PATH ("No such file or directory") every cron tick.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(argv0);
            if sibling.exists() {
                return sibling;
            }
        }
    }

    // Explicit override, and the conventional layout, for callers whose target
    // dir neither matches the running binary's nor is configured.
    let roots = std::env::var("CARGO_TARGET_DIR")
        .map(|d| vec![PathBuf::from(d)])
        .unwrap_or_default();
    for root in roots {
        for profile in ["release", "debug"] {
            let p = root.join(profile).join(argv0);
            if p.exists() {
                return p;
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            let release = ancestor.join("target").join("release").join(argv0);
            if release.exists() {
                return release;
            }
            let debug = ancestor.join("target").join("debug").join(argv0);
            if debug.exists() {
                return debug;
            }
        }
    }

    // Not a workspace binary — spawn via PATH (interpreters, system tools).
    PathBuf::from(argv0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn signals_that_find_a_skill_running_add_up_to_one_owed_run() {
        let id = "google-calendar-sync.cred_owed_test";
        START_AGAIN.lock().unwrap().entry(id.to_string()).or_default().after = true;
        owe(id, &[serde_json::json!("ch_1")]);
        owe(id, &[serde_json::json!("ch_1"), serde_json::json!("ch_2")]);
        let owed = START_AGAIN.lock().unwrap().remove(id).expect("owed");
        assert!(owed.after, "an owed after start is kept beside the signals");
        assert_eq!(owed.push_channels, vec![serde_json::json!("ch_1"), serde_json::json!("ch_2")]);

        assert_eq!(push_channels(Some(&serde_json::json!({ "push_channels": [] }))), None);
        assert_eq!(push_channels(Some(&serde_json::json!({}))), None);
        assert!(push_channels(Some(&serde_json::json!({ "push_channels": ["ch_1"] }))).is_some());
    }

    use super::ENV_PASSTHROUGH;
    use super::*;

    /// Quotes and backslashes are escaped, everything else is written as it
    /// is, and HOME is left for the sandbox to set.
    #[test]
    fn env_file_escapes_quotes_and_backslashes() {
        let env = vec![
            ("HOME".to_string(), "/home/virtues".to_string()),
            ("EXAMPLE_KEY".to_string(), r#"a "b" \c $d"#.to_string()),
            ("MULTI".to_string(), "one\ntwo".to_string()),
        ];
        assert_eq!(
            env_file_contents(&env),
            "EXAMPLE_KEY=\"a \\\"b\\\" \\\\c $d\"\nMULTI=\"one\ntwo\"\n"
        );
    }

    /// Files a killed server left behind are removed, folder and all, and a
    /// folder that was never made is not an error.
    #[test]
    fn the_sweep_removes_every_leftover_run_file() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("skill-env");
        assert_eq!(remove_run_files_in(&dir), 0);

        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.env"), "EXAMPLE_KEY=\"sk-example\"\n").unwrap();
        std::fs::write(dir.join("b.json"), r#"{"access_token":"example"}"#).unwrap();
        std::fs::create_dir(dir.join("stray")).unwrap();
        std::fs::write(dir.join("stray").join("c.env"), "").unwrap();

        assert_eq!(remove_run_files_in(&dir), 3);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert!(dir.is_dir(), "the folder itself stays for the next run");
    }

    /// A sync gets its cursor back, and a manifest value beats a stale copy
    /// the code returned last run.
    #[test]
    fn the_input_is_state_with_config_laid_over_it() {
        let state = serde_json::json!({ "cursor": "c-41", "limits": { "timeout_s": 60 } });
        let config = serde_json::json!({ "limits": { "timeout_s": 600 } });
        assert_eq!(
            merge_config(state, &config),
            serde_json::json!({ "cursor": "c-41", "limits": { "timeout_s": 600 } })
        );
        assert_eq!(merge_config(serde_json::Value::Null, &config), config);
    }

    #[test]
    fn a_missing_key_names_itself_and_where_to_add_it() {
        let one = ["OPENAI_API_KEY".to_string()];
        assert_eq!(missing_secrets_sentence(&one), "Add OPENAI_API_KEY in Settings, under Keys.");
        let three = ["A_KEY".to_string(), "B_KEY".to_string(), "C_KEY".to_string()];
        assert_eq!(
            missing_secrets_sentence(&three),
            "Add A_KEY, B_KEY and C_KEY in Settings, under Keys."
        );
    }

    #[test]
    fn the_box_names_are_reserved() {
        for name in ["PATH", "DATABASE_URL", "VIRTUES_ENCRYPTION_KEY", "VIRTUES_API_KEY", "VIRTUES_SKILL_RUN_ID"] {
            assert!(reserved_env_name(name), "{name} must be reserved");
        }
        assert!(!reserved_env_name("OPENAI_API_KEY"));
    }
    use crate::server::yjs::YjsState;

    /// A skill whose `run` SQL never finds a row, so every run but a
    /// message is skipped.
    async fn skill_that_finds_nothing(pool: &sqlx::PgPool, id: &str, triggers: &str) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, run_sql, triggers, enabled) \
             VALUES ($1, $1, 'user', 'Say hello.', 'select 1 where false', $2::jsonb, TRUE)",
        )
        .bind(id)
        .bind(triggers)
        .execute(pool)
        .await
        .expect("insert");
    }

    async fn run_count(pool: &sqlx::PgPool, id: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM app_skill_runs WHERE skill_id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// A `run` SQL that finds nothing records a skipped run and calls no
    /// model; one with no prompt after it reports its rows as the run.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn run_sql_with_no_rows_skips_the_prompt(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, run_sql, triggers, enabled) VALUES \
             ('quiet', 'Quiet', 'user', 'Say what happened.', 'select 1 where false', '[\"cron\",\"manual\"]', TRUE), \
             ('count', 'Count', 'user', NULL, 'select g from generate_series(1, 3) g', '[\"cron\",\"manual\"]', TRUE)",
        )
        .execute(&pool)
        .await
        .unwrap();

        // "manual": an unattended trigger would wait for AI to be connected,
        // which a test database never is, before the gate is reached.
        let quiet = run_skill(&deps, "quiet", "manual", None).await.unwrap();
        assert_eq!(quiet.status, SkillRunStatus::Skipped);
        let (status, summary): (String, Option<String>) =
            sqlx::query_as("SELECT status, result_summary FROM app_skill_runs WHERE skill_id = 'quiet'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(status, "skipped", "the skip is recorded, unlike a falsy condition");
        assert!(summary.unwrap().contains("no rows"));
        let calls: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM app_ai_calls c JOIN app_skill_runs r ON r.id = c.skill_run_id WHERE r.skill_id = 'quiet'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(calls, 0, "no model call");

        let count = run_skill(&deps, "count", "manual", None).await.unwrap();
        assert_eq!(count.status, SkillRunStatus::Success);
        assert_eq!(count.summary, "3 rows.");
    }

    /// A skill with a data trigger, two of its rows waiting: `id` has
    /// `run_sql` and `agent` as given.
    async fn watching_skill(pool: &sqlx::PgPool, id: &str, agent: Option<&str>, run_sql: Option<&str>) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, run_sql, triggers, watch, watched_through) \
             VALUES ($1, $1, 'user', $2, $3, '[\"manual\",\"data\"]', \
                     '{\"table\":\"data_calendar_event\",\"kind\":\"new\",\"minutes\":0,\"label\":\"calendar events\"}', \
                     now() - interval '10 minutes')",
        )
        .bind(id)
        .bind(agent)
        .bind(run_sql)
        .execute(pool)
        .await
        .unwrap();
        for (event, title) in [("ev_1", "Planning"), ("ev_2", "Review")] {
            sqlx::query(
                "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider, created_at) \
                 VALUES ($1 || $2, $3, now() + interval '1 day', now() + interval '1 day 1 hour', $1 || $2, 'stream_calendar', 'google', \
                         now() - interval '5 minutes')",
            )
            .bind(id)
            .bind(event)
            .bind(title)
            .execute(pool)
            .await
            .unwrap();
        }
        crate::server::skill_views::ensure_skill_db_grants(pool).await.unwrap();
    }

    /// A data trigger's run reads the rows waiting for it as `new_rows`, and
    /// takes them: the next poll-started run finds nothing and leaves no row.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_data_run_takes_the_rows_waiting_for_it_once(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        watching_skill(&pool, "watch", None, Some("select title from new_rows where title <> 'Review'")).await;

        let first = run_skill(&deps, "watch", "data", None).await.unwrap();
        assert_eq!((first.status, first.summary.as_str()), (SkillRunStatus::Success, "1 row."), "{:?}", first.error);
        let again = run_skill(&deps, "watch", "data", None).await.unwrap();
        assert_eq!((again.status, again.run_id), (SkillRunStatus::Skipped, None));
        assert_eq!(run_count(&pool, "watch").await, 1);
    }

    /// A required setting with no value keeps a skill from running, with a
    /// sentence that names it; a value lets it run.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_required_setting_with_no_value_is_not_ready(pool: sqlx::PgPool) {
        gate_skill(&pool, "trip-notes", "select 1", r#"["manual"]"#, "{}").await;
        let skill = skills::get_skill(&pool, "trip-notes").await.unwrap();
        let declared = crate::skill_templates::settings::parse("city (text), items (number, 3)").unwrap();

        let none = crate::skill_templates::settings::resolve(&declared, skill.config.get("settings"));
        let why = unready_with(&pool, &skill, &none).await.unwrap().expect("not ready");
        assert!(why.contains("`city`") && !why.contains("`items`"), "{why}");

        let set = crate::skill_templates::settings::resolve(&declared, Some(&serde_json::json!({ "city": "Elmridge" })));
        assert_eq!(unready_with(&pool, &skill, &set).await.unwrap(), None);
    }

    /// A skill with only a gate: its run ends with as many records as the
    /// gate returns rows.
    async fn gate_skill(pool: &sqlx::PgPool, id: &str, gate: &str, triggers: &str, config: &str) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, run_sql, triggers, config, enabled) \
             VALUES ($1, $1, 'user', $2, $3::jsonb, $4::jsonb, TRUE)",
        )
        .bind(id)
        .bind(gate)
        .bind(triggers)
        .bind(config)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Wait for the runs a finished run started in their own tasks.
    async fn runs_with(pool: &sqlx::PgPool, id: &str, trigger: &str, status: &str, at_least: i64) -> i64 {
        let count = || async {
            let runs = skills::query_runs(pool, Some(id), Some(status), 50).await.unwrap();
            runs.iter().filter(|r| r.trigger == trigger).count() as i64
        };
        for _ in 0..100 {
            if count().await >= at_least {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        count().await
    }

    /// `after <skill>`: a run that ends with a record starts the skill that
    /// names it, and a run that ends with none starts nothing.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_run_that_did_something_starts_the_skill_after_it(pool: sqlx::PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        gate_skill(&pool, "chain-first", "select 1", r#"["manual"]"#, "{}").await;
        gate_skill(&pool, "chain-idle", "select 1 where false", r#"["manual"]"#, "{}").await;
        gate_skill(&pool, "chain-second", "select 1", r#"["manual","after"]"#, r#"{"after":["chain-first"]}"#).await;
        gate_skill(&pool, "chain-never", "select 1", r#"["manual","after"]"#, r#"{"after":["chain-idle"]}"#).await;

        // An account's own row counts as its skill.
        gate_skill(&pool, "chain-first.acct_1", "select 1", r#"["manual"]"#, "{}").await;

        let first = run_skill(&deps, "chain-first", "manual", None).await.unwrap();
        assert_eq!(first.status, SkillRunStatus::Success, "{:?}", first.error);
        assert_eq!(runs_with(&pool, "chain-second", "after", "success", 1).await, 1);

        run_skill(&deps, "chain-first.acct_1", "manual", None).await.unwrap();
        assert_eq!(runs_with(&pool, "chain-second", "after", "success", 2).await, 2);

        run_skill(&deps, "chain-idle", "manual", None).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(run_count(&pool, "chain-never").await, 0);
    }

    /// An `after` start that finds the skill running is made again when that
    /// run ends.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_start_skipped_for_a_running_skill_is_made_when_the_run_ends(pool: sqlx::PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        gate_skill(&pool, "again-skill", "select 1", r#"["manual","after"]"#, r#"{"after":["again-source"]}"#).await;

        let going = skills::create_run(&pool, Some("again-skill"), "manual").await.unwrap();
        let skipped = prepare_run(&deps, "again-skill", "after", false).await.unwrap();
        assert!(matches!(skipped, PrepareOutcome::Early(SkillRunResult { status: SkillRunStatus::Skipped, .. })));
        assert_eq!(runs_with(&pool, "again-skill", "after", "success", 1).await, 0, "nothing starts while it runs");

        skills::complete_run(&pool, &going.id, "success", 0, None, Some("done")).await.unwrap();
        let ended = SkillRunResult { run_id: Some(going.id), status: SkillRunStatus::Success, summary: String::new(), error: None };
        run_ended(&deps, "again-skill", None, &ended, false).await;
        assert_eq!(runs_with(&pool, "again-skill", "after", "success", 1).await, 1);
    }

    /// When a run ends having written something, a data trigger takes the
    /// new rows at once, and a failed run gives them back for the next one.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn rows_are_taken_early_and_given_back_by_a_failed_run(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        watching_skill(&pool, "early-watch", None, Some("select title from new_rows")).await;
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('ev_fresh', 'Standup', now() + interval '1 day', now() + interval '1 day 1 hour', 'ev_fresh', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();

        crate::scheduler::watch::poll_early(&deps).await.unwrap();
        assert_eq!(runs_with(&pool, "early-watch", "data", "success", 1).await, 1);
        let summary = skills::last_run(&pool, "early-watch").await.unwrap().and_then(|r| r.result_summary);
        assert_eq!(summary.as_deref(), Some("3 rows."), "the two settled rows and the one written just now");
        let taken: i64 = sqlx::query_scalar("SELECT count(*) FROM app_skill_taken WHERE NOT is_waiting").fetch_one(&pool).await.unwrap();
        assert_eq!(taken, 3);

        // The ordinary poll finds nothing left to take.
        let again = run_skill(&deps, "early-watch", "data", None).await.unwrap();
        assert_eq!((again.status, again.run_id), (SkillRunStatus::Skipped, None));

        // A run that fails gives its rows back.
        let skill = skills::get_skill(&pool, "early-watch").await.unwrap();
        let batch = crate::scheduler::watch::Batch {
            with: vec!["ev_fresh".into()],
            ..crate::scheduler::watch::Batch::empty(skill.watch.clone().unwrap())
        };
        let failed = SkillRunResult { run_id: None, status: SkillRunStatus::Failed, summary: String::new(), error: None };
        run_ended(&deps, "early-watch", Some(&batch), &failed, false).await;
        let waiting: Vec<String> =
            sqlx::query_scalar("SELECT row_id FROM app_skill_taken WHERE is_waiting").fetch_all(&pool).await.unwrap();
        assert_eq!(waiting, ["ev_fresh"]);
    }

    /// A restart cuts a run off before it ends, so the run cannot give its
    /// rows back, and the watermark has already passed them. The run keeps
    /// its batch on its row, and on boot the rows go back and the run is
    /// marked interrupted. The next poll takes them again.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_restart_gives_back_the_rows_of_a_run_it_cut_off(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        watching_skill(&pool, "cut_off", None, Some("select title from new_rows")).await;
        let PrepareOutcome::Ready { run_id, .. } = prepare_run(&deps, "cut_off", "data", false).await.unwrap() else {
            panic!("the run should start with two rows");
        };
        // The server stops here, mid-run. On the next boot:
        assert_eq!(crate::scheduler::watch::give_back_interrupted(&pool).await.unwrap(), 1);
        skills::cleanup_stale_runs(&pool).await.unwrap();

        let mut waiting: Vec<String> = sqlx::query_scalar("SELECT row_id FROM app_skill_taken WHERE skill_id = 'cut_off' AND is_waiting")
            .fetch_all(&pool)
            .await
            .unwrap();
        waiting.sort();
        assert_eq!(waiting, ["cut_offev_1", "cut_offev_2"]);
        let status: String = sqlx::query_scalar("SELECT status FROM app_skill_runs WHERE id = $1").bind(&run_id).fetch_one(&pool).await.unwrap();
        assert_eq!(status, "error");

        // The next run reads them.
        let again = run_skill(&deps, "cut_off", "data", None).await.unwrap();
        assert_eq!(again.status, SkillRunStatus::Success);
        assert_eq!(again.summary, "2 rows.");
    }

    /// The prompt is handed the rows that woke it as `new_rows`, whether or
    /// not `run` returned them.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_prompt_reads_the_rows_that_woke_it(pool: sqlx::PgPool) {
        watching_skill(&pool, "said", Some("Say what is new."), Some("select 1")).await;
        let skill = skills::get_skill(&pool, "said").await.unwrap();
        let batch = crate::scheduler::watch::claim(&pool, &skill).await.unwrap().unwrap();
        let text = new_rows_for_prompt(&pool, &batch, None).await.unwrap();
        assert!(text.starts_with("new_rows, the rows new in data_calendar_event"), "{text}");
        assert!(text.contains("Planning") && text.contains("Review") && text.contains("2 rows."), "{text}");
        let none = crate::scheduler::watch::Batch { range: None, ..batch };
        assert!(new_rows_for_prompt(&pool, &none, None).await.unwrap().starts_with("new_rows is empty"));
    }

    /// When a poll's rows are gone by the time its run starts, the run
    /// leaves no row and calls no model.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_data_run_whose_rows_are_gone_starts_nothing(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        watching_skill(&pool, "gone", Some("Say what is new."), None).await;
        sqlx::query("DELETE FROM data_calendar_event").execute(&pool).await.unwrap();

        let r = run_skill(&deps, "gone", "data", None).await.unwrap();
        assert_eq!((r.status, r.run_id), (SkillRunStatus::Skipped, None));
        assert_eq!(run_count(&pool, "gone").await, 0);
        let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM app_ai_calls").fetch_one(&pool).await.unwrap();
        assert_eq!(calls, 0);
    }

    /// `run` SQL gates polls. Someone who just pressed send is not a poll, and
    /// a clock gate like `extract(hour from now()) < 8` would otherwise skip
    /// what they typed. Same shape as the catch-up × time-of-day trap, same
    /// answer as rate caps exempting "Run now".
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn run_sql_does_not_swallow_a_message(pool: sqlx::PgPool) {
        let deps = RunnerDeps {
            db: pool.clone(),
            yjs: YjsState::new(pool.clone()),
        };
        skill_that_finds_nothing(&pool, "m", r#"["cron","manual","message"]"#).await;

        // The cron wake is skipped.
        let cron = run_skill(&deps, "m", "cron", None).await.unwrap();
        assert_eq!(cron.status, SkillRunStatus::Skipped);

        // And so is "Run now". The SQL guards whether the scheduled work
        // should happen — AGENTS.md's own cooldown idiom is
        // `NOT EXISTS (a successful run today)` — so a button press that
        // bypassed it would double-write the day's entry.
        let manual = run_skill(&deps, "m", "manual", None).await.unwrap();
        assert_eq!(manual.status, SkillRunStatus::Skipped, "manual is not exempt");
        let before = run_count(&pool, "m").await;

        // The message is not.
        let payload = serde_json::json!({ "message": "I had eggs" });
        let msg = run_skill(&deps, "m", "message", Some(&payload))
            .await
            .unwrap();
        assert_ne!(msg.status, SkillRunStatus::Skipped, "the person was heard");
        assert_eq!(run_count(&pool, "m").await, before + 1);

        let said: Option<String> =
            sqlx::query_scalar("SELECT message FROM app_skill_runs WHERE skill_id = 'm' AND trigger = 'message'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(said.as_deref(), Some("I had eggs"), "the words are on the run");
    }

    /// Speech starts a run that may only read and add. A program is not
    /// held to that, so a run marked as said aloud fails before it starts.
    /// The program here would write a file if it ran.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn speech_does_not_start_a_program(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        let ran = std::env::temp_dir().join(format!("virtues-said-{}", uuid::Uuid::new_v4()));
        let command = serde_json::json!(["/bin/sh", "-c", format!("touch {}", ran.display())]).to_string();
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, command, triggers, config) VALUES \
               ('with_program', 'With a program', 'user', 'Log it.', $1, '[\"manual\",\"message\"]', '{}')",
        )
        .bind(&command)
        .execute(&pool)
        .await
        .unwrap();

        let said = serde_json::json!({ "message": "log two glasses of water", "said": true });
        let run = run_skill(&deps, "with_program", "message", Some(&said)).await.unwrap();
        assert_eq!(run.status, SkillRunStatus::Failed);
        assert!(run.error.as_deref().unwrap_or_default().contains("runs a program"), "{:?}", run.error);
        assert!(!ran.exists(), "the program ran");

        // It is not offered to the skill that hears requests.
        let can_listen = crate::tools::heard::listeners(&pool).await.unwrap();
        assert!(can_listen.is_empty(), "{can_listen:?}");
    }

    /// What marks a run as started by speech: a message with `said` true.
    /// A typed message, and any other trigger carrying the mark, are not.
    #[test]
    fn only_a_message_marked_as_said_is_a_run_started_by_speech() {
        let said = serde_json::json!({ "message": "log water", "said": true });
        let typed = serde_json::json!({ "message": "log water" });
        assert!(said_aloud("message", Some(&said)));
        assert!(!said_aloud("message", Some(&typed)));
        assert!(!said_aloud("message", None));
        assert!(!said_aloud("cron", Some(&said)));
    }

    /// A run started by speech starts no other skill when it ends, though it
    /// succeeded and wrote records. The same end from any other run does.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_run_started_by_speech_starts_no_skill_after_it(pool: sqlx::PgPool) {
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, run_sql, triggers, config) VALUES \
               ('water_log', 'Water log', 'user', NULL, '[\"manual\",\"message\"]', '{}'), \
               ('water_chart', 'Water chart', 'user', 'select 1', '[\"manual\",\"after\"]', '{\"after\":[\"water_log\"]}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let run = skills::create_run(&pool, Some("water_log"), "message").await.unwrap();
        skills::complete_run(&pool, &run.id, "success", 1, None, Some("Logged.")).await.unwrap();
        let ended = SkillRunResult { run_id: Some(run.id), status: SkillRunStatus::Success, summary: "Logged.".into(), error: None };

        run_ended(&deps, "water_log", None, &ended, true).await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(run_count(&pool, "water_chart").await, 0, "speech started a second skill");

        run_ended(&deps, "water_log", None, &ended, false).await;
        let mut started = 0;
        for _ in 0..100 {
            started = run_count(&pool, "water_chart").await;
            if started > 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(started, 1, "an ordinary run's end still starts what follows it");
    }

    /// A shipped skill's code state survives reconcile. Reconcile replaces a
    /// shipped skill's config with the manifest's, and while syncs kept
    /// their cursors in config, every boot reset every cursor.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_shipped_skills_state_survives_a_reconcile(pool: sqlx::PgPool) {
        crate::skill_templates::reconcile_templates(&pool).await.expect("reconcile");
        let set = sqlx::query(
            "UPDATE app_skills SET state = '{\"cursor\": \"c-41\"}'::jsonb \
             WHERE id = 'embedding-index' AND owner = 'system'",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(set.rows_affected(), 1, "the test needs a shipped code skill");

        crate::skill_templates::reconcile_templates(&pool).await.expect("reconcile");
        let (state, config): (serde_json::Value, serde_json::Value) =
            sqlx::query_as("SELECT state, config FROM app_skills WHERE id = 'embedding-index'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(state, serde_json::json!({ "cursor": "c-41" }));
        assert!(config.get("limits").is_some(), "config is still the manifest's: {config}");
    }

    /// The code's state comes back on the next run even after its config is
    /// replaced, which is what reconcile does to a shipped skill on boot.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_cursor_survives_its_config_being_replaced(pool: sqlx::PgPool) {
        let deps = RunnerDeps {
            db: pool.clone(),
            yjs: YjsState::new(pool.clone()),
        };
        let script = "import json,sys; c=json.load(sys.stdin)['config']; \
                      c['cursor']=c.get('cursor',0)+1; print(json.dumps({'result':'ok','config':c}))";
        // A shipped row, so the command runs directly on every platform
        // rather than in the Linux sandbox, which needs systemd.
        crate::skill_templates::reconcile_templates(&pool).await.expect("reconcile");
        let id = "embedding-index";
        let set = sqlx::query(
            "UPDATE app_skills SET command = $1::jsonb, triggers = '[\"manual\"]', enabled = TRUE WHERE id = $2",
        )
        .bind(serde_json::json!(["/usr/bin/python3", "-c", script]))
        .bind(id)
        .execute(&pool)
        .await
        .expect("update");
        assert_eq!(set.rows_affected(), 1);

        for _ in 0..2 {
            let run = run_skill(&deps, id, "manual", None).await.unwrap();
            assert_eq!(run.status, SkillRunStatus::Success, "{run:?}");
            sqlx::query("UPDATE app_skills SET config = '{\"limits\": {}}' WHERE id = $1")
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }
        let state: serde_json::Value =
            sqlx::query_scalar("SELECT state FROM app_skills WHERE id = 'embedding-index'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(state["cursor"], 2, "{state}");
    }

    /// A cursor left in `config` is laid over `state` on every run, so the
    /// sync restarts from it each time. Migration 0092 moves such keys into
    /// `state`, keeps the newer `state` value, and leaves manifest keys alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn migration_0092_moves_a_stale_cursor_out_of_config(pool: sqlx::PgPool) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, command, config, state) VALUES \
             ('sync-cred-x', 'Sync', 'system', '[\"x\"]', \
              '{\"limits\": {\"timeout_s\": 60}, \"last_sync_unix\": 1, \"newest_id\": \"a\"}', \
              '{\"last_sync_unix\": 2}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        // The migration as written names the table before migration 0128.
        let migration = include_str!("../../migrations/0092_move_applet_cursors_to_state.sql").replace("app_applets", "app_skills");
        sqlx::raw_sql(&migration)
            .execute(&pool)
            .await
            .unwrap();
        let (config, state): (serde_json::Value, serde_json::Value) =
            sqlx::query_as("SELECT config, state FROM app_skills WHERE id = 'sync-cred-x'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(config, serde_json::json!({ "limits": { "timeout_s": 60 } }));
        assert_eq!(state, serde_json::json!({ "last_sync_unix": 2, "newest_id": "a" }));
    }

    /// `message` still has to be granted like any other trigger.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_skill_that_does_not_take_messages_refuses_one(pool: sqlx::PgPool) {
        let deps = RunnerDeps {
            db: pool.clone(),
            yjs: YjsState::new(pool.clone()),
        };
        skill_that_finds_nothing(&pool, "n", r#"["cron"]"#).await;
        let payload = serde_json::json!({ "message": "hello" });
        let r = run_skill(&deps, "n", "message", Some(&payload))
            .await
            .unwrap();
        assert_eq!(r.status, SkillRunStatus::Forbidden);
    }

    fn loop_result(
        message: Option<&str>,
        budget_stopped: Option<&str>,
        error: Option<&str>,
    ) -> crate::agent::skill_runner::AgentLoopResult {
        crate::agent::skill_runner::AgentLoopResult {
            skill_id: "x".into(),
            steps: 0,
            message: message.map(str::to_string),
            cost_micros: 0,
            budget_stopped: budget_stopped.map(str::to_string),
            step_stopped: None,
            error: error.map(str::to_string),
            pages_written: 0,
        }
    }

    /// A run handed a data trigger's rows that runs out of steps gives them
    /// back, because it may not have reached them all. Any other run that
    /// used its last step answered with what it had.
    #[test]
    fn the_step_limit_stops_a_run_over_rows_and_no_other() {
        let at_limit = || crate::agent::skill_runner::AgentLoopResult {
            step_stopped: Some("stopped at the step limit after 6 steps".into()),
            ..loop_result(Some("Added: Water the ferns."), None, None)
        };
        assert_eq!(
            agent_outcome(at_limit(), None, true, true),
            AgentOutcome::BudgetExceeded {
                reason: "stopped at the step limit after 6 steps".into(),
                reply: Some("Added: Water the ferns.".into())
            }
        );
        assert_eq!(agent_outcome(at_limit(), None, true, false), AgentOutcome::Success("Added: Water the ferns.".into()));
    }

    /// A model stream that errors ends the loop quietly with zero steps. That
    /// must record `error`, not a clean empty `success` — which would also let
    /// `until = "once"` archive a skill that never did its one job.
    #[test]
    fn a_model_error_is_a_failed_run() {
        let r = loop_result(None, None, Some("no virtues_api key"));
        assert_eq!(
            agent_outcome(r, Some("subprocess said hi".into()), false, false),
            AgentOutcome::Failed("no virtues_api key".into())
        );

        // Partial text before the error does not rescue it.
        let r = loop_result(Some("half a"), None, Some("stream reset"));
        assert_eq!(agent_outcome(r, None, false, false), AgentOutcome::Failed("stream reset".into()));

        // Nor does a ceiling stop: the error is why the work is missing.
        let r = loop_result(None, Some("ceiling"), Some("upstream 500"));
        assert_eq!(agent_outcome(r, None, false, false), AgentOutcome::Failed("upstream 500".into()));
    }

    #[test]
    fn a_clean_finish_is_success_and_a_ceiling_is_neither() {
        assert_eq!(
            agent_outcome(loop_result(Some("done"), None, None), Some("sub".into()), false, false),
            AgentOutcome::Success("done".into())
        );
        assert_eq!(
            agent_outcome(loop_result(None, None, None), Some("sub".into()), false, false),
            AgentOutcome::Success("sub".into())
        );
        assert_eq!(
            agent_outcome(loop_result(Some("x"), Some("ceiling"), None), None, false, false),
            AgentOutcome::BudgetExceeded { reason: "ceiling".into(), reply: Some("x".into()) }
        );
        // Nothing said and nothing made is quiet; rows written are something.
        assert_eq!(agent_outcome(loop_result(Some("  "), None, None), None, false, false), AgentOutcome::Quiet);
        assert_eq!(agent_outcome(loop_result(None, None, None), None, true, false), AgentOutcome::Success(String::new()));
    }

    /// The vault master key must never be granted by the blanket passthrough.
    /// It is handed out in `apply_env` only to shipped code, and the tempting
    /// fix for "my skill can't decrypt" is to add it here — which would return
    /// every imported package's access to every credential on the box.
    #[test]
    fn passthrough_never_carries_the_vault_key() {
        assert!(
            !ENV_PASSTHROUGH.contains(&"VIRTUES_ENCRYPTION_KEY"),
            "VIRTUES_ENCRYPTION_KEY must stay provenance-gated in apply_env"
        );
    }
}

#[cfg(test)]
mod skill_stderr_tests {
    use super::*;

    #[test]
    fn a_structured_line_gives_up_its_kind() {
        // The shape of a line that was correct and unfindable: `kind` was
        // prose inside the runner's message.
        let line = r#"{"timestamp":"2026-01-01T12:00:00.000000Z","level":"INFO","message":"the Mac collector regained a permission","kind":"collector.permission.granted","source":"device:dev_example","grant":"full_disk_access","target":"mac_ingest"}"#;
        let rec = parse_skill_line(line).expect("one of ours");
        assert_eq!(rec.kind, "collector.permission.granted");
        assert_eq!(rec.level, "INFO");
        assert_eq!(rec.message, "the Mac collector regained a permission");
        // The skill's own fields survive, minus the envelope.
        assert!(rec.detail.contains("full_disk_access"));
        assert!(!rec.detail.contains("timestamp"), "envelope leaked: {}", rec.detail);
        assert!(!rec.detail.contains("mac_ingest"), "target leaked: {}", rec.detail);
    }

    #[test]
    fn a_line_without_kind_still_parses() {
        let line = r#"{"level":"WARN","message":"slow","target":"x"}"#;
        let rec = parse_skill_line(line).expect("one of ours");
        assert_eq!(rec.kind, "skill.log");
        assert_eq!(rec.detail, "", "nothing but the envelope means no detail");
    }

    #[test]
    fn a_panic_is_never_mangled() {
        // The most important thing a skill prints, and not JSON.
        assert!(parse_skill_line("thread 'main' panicked at src/main.rs:4:1:").is_none());
        assert!(parse_skill_line("   3: core::panicking::panic_fmt").is_none());
    }

    #[test]
    fn an_skills_own_json_payload_is_not_mistaken_for_a_log_record() {
        // A skill echoing data must not have it re-emitted as if we wrote
        // it. Requiring BOTH level and message is what prevents that.
        assert!(parse_skill_line(r#"{"records":[{"name":"someone"}]}"#).is_none());
        assert!(parse_skill_line(r#"{"level":"INFO"}"#).is_none());
        assert!(parse_skill_line(r#"[1,2,3]"#).is_none());
    }

    /// The semantic-resolution gate also passes when a single record arrived
    /// lately and there is a project that is not archived, so the skill's
    /// second step can file it. With no such project, or no record lately,
    /// it does not.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_gate_passes_for_a_new_record_only_with_an_open_project(pool: PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        let text = std::fs::read_to_string(crate::skill_templates::shipped_root().join("semantic-resolution/SKILL.md")).unwrap();
        let gate = crate::skill_templates::key_value(&text, "gate").expect("a gate");
        let passes = || async { run_sql::run(&pool, &gate, None, None, None).await.unwrap().total > 0 };

        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('ev_tile', 'Tile shop visit', now() + interval '2 days', now() + interval '2 days 1 hour', 'ev_tile', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(!passes().await, "a new record with no project starts nothing");

        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('nb_kitchen', 'Kitchen remodel')")
            .execute(&pool)
            .await
            .unwrap();
        assert!(passes().await, "a new record and a project");

        sqlx::query("UPDATE data_calendar_event SET created_at = now() - interval '2 hours'").execute(&pool).await.unwrap();
        assert!(!passes().await, "nothing arrived lately");
        sqlx::query("UPDATE data_calendar_event SET created_at = now()").execute(&pool).await.unwrap();
        sqlx::query("UPDATE app_projects SET archived_at = now()").execute(&pool).await.unwrap();
        assert!(!passes().await, "an archived project takes nothing");
    }

    /// The per-conversation gate, as it ships, starts a run exactly when the
    /// background pass has a conversation to read (`summaries::due_now`): one
    /// quiet for an hour and worth a call, never read or grown since a read
    /// three hours ago, not failed in the last day, and from the last two
    /// weeks unless it failed before. It runs on the reader login, so this
    /// also proves the login may read the three session tables. Every line is
    /// invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_conversation_gate_passes_exactly_when_a_conversation_is_due(pool: PgPool) {
        use crate::sessionize::{summaries, Kind};
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        let text = std::fs::read_to_string(crate::skill_templates::shipped_root().join("semantic-resolution/SKILL.md")).unwrap();
        let gate = crate::skill_templates::key_value(&text, "gate").expect("a gate");
        assert!(!gate_reads_new_rows(Some(&gate)), "a scheduled gate reads the tables themselves");

        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider) \
             VALUES ('ms_a', 'ms_a', now() - interval '3 hours', now() - interval '2 hours', 3, \
                     E'Nick: Can you send me the slides by Friday?\nYou: Sure\nNick: Thanks', false, 'imessage')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_email_session (id, conversation_id, subject, is_automated, started_at, ended_at, member_count, content, source_provider) \
             VALUES ('es_a', 'es_a', 'Draft', true, now() - interval '3 hours', now() - interval '2 hours', 2, \
                     'David Okafor: Could you review the draft before the meeting?', 'gmail')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_ai_chat_session (id, conversation_id, started_at, ended_at, member_count, content, source_provider) \
             VALUES ('cs_a', 'cs_a', now() - interval '3 hours', now() - interval '2 hours', 1, 'You: What is a good bread for toast?', 'claude')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let step = |change: &'static str, expected: bool, why: &'static str| {
            let pool = pool.clone();
            let gate = gate.clone();
            async move {
                if !change.is_empty() {
                    sqlx::query(change).execute(&pool).await.unwrap();
                }
                let passes = run_sql::run(&pool, &gate, None, None, None).await.unwrap().total > 0;
                let mut due = false;
                for kind in Kind::READ {
                    due |= !summaries::due_now(&pool, kind).await.unwrap().is_empty();
                }
                assert_eq!(passes, due, "the gate and the pass disagree: {why}");
                assert_eq!(passes, expected, "{why}");
            }
        };
        step("", false, "one voice, an automated thread and a one-sided chat").await;
        step("UPDATE data_message_session SET is_conversation = true", true, "a conversation quiet for two hours").await;
        step("UPDATE data_message_session SET summarized_at = now()", false, "read since its last turn").await;
        step("UPDATE data_message_session SET ended_at = now() - interval '90 minutes', summarized_at = now() - interval '4 hours'", true, "grew after a read four hours ago").await;
        step("UPDATE data_message_session SET summarized_at = now() - interval '2 hours'", false, "grew, but was read two hours ago").await;
        step("UPDATE data_message_session SET ended_at = now() - interval '20 minutes', summarized_at = NULL", false, "still going").await;
        step("UPDATE data_message_session SET started_at = now() - interval '21 days', ended_at = now() - interval '20 days'", false, "ended weeks ago").await;
        step("UPDATE data_message_session SET summary_tried_at = now() - interval '2 days'", true, "failed before, so due whatever its age").await;
        step("UPDATE data_message_session SET summary_tried_at = now() - interval '2 hours'", false, "failed in the last day").await;
        step("UPDATE data_email_session SET is_automated = false", true, "an email thread a person wrote").await;
        step("UPDATE data_email_session SET summarized_at = now()", false, "the thread is read").await;
        step("UPDATE data_ai_chat_session SET member_count = 2, content = E'You: What is a good bread for toast?\nClaude: Sourdough'", true, "a chat with an answer").await;
        step("UPDATE data_ai_chat_session SET summarized_at = now()", false, "the chat is read").await;
        step(
            "INSERT INTO data_audio_session (id, started_at, ended_at, speaker_mode, member_count, content, source_table, source_provider) \
             VALUES ('aud_a', now() - interval '3 hours', now() - interval '2 hours', 1, 3, 'A memo about the garden', 'stream_ios_microphone', 'ios')",
            false,
            "one voice is a memo",
        )
        .await;
        step("UPDATE data_audio_session SET speaker_mode = 2", true, "a recorded conversation between two people").await;
        step("UPDATE data_audio_session SET summarized_at = now()", false, "the recording is read").await;
    }

    /// The spoken requests gate, as it ships, keeps every phone transcript
    /// with a word in it, however short, because a request said alone in a
    /// quiet room is short. It hands the prompt the end of the recording
    /// before, the open projects and the open tasks added in the last hour. The prompt decides what counts, so
    /// ordinary talk passes the gate. It runs on the reader login, so this
    /// also proves the login may read transcripts, projects and tasks. Every
    /// line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_spoken_requests_gate_keeps_phone_speech(pool: PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        let text = std::fs::read_to_string(crate::skill_templates::shipped_root().join("spoken-requests/SKILL.md")).unwrap();
        let gate = crate::skill_templates::key_value(&text, "gate").expect("a gate");
        assert!(gate_reads_new_rows(Some(&gate)), "the prompt must see only the gate's rows");

        let said = [
            ("tr_a", 60, "stream_ios_microphone", "Okay so the lights are fine. Virtues, remind me to renew the parking permit on Friday."),
            ("tr_b", 40, "stream_ios_microphone", "We should leave by six if the traffic is bad."),
            ("tr_c", 25, "stream_ios_microphone", "Virtues, add oat milk."),
            ("tr_d", 15, "stream_ios_microphone", "Anyway, note to self, check the tire pressure. And don’t let me forget the"),
            ("tr_e", 10, "stream_ios_microphone", "charger. Okay."),
            ("tr_f", 5, "stream_fathom", "Remind me to send the deck after this call, please."),
            ("tr_g", 1, "stream_ios_microphone", " \n "),
            ("tr_h", 3, "stream_ios_microphone", "Remind me to book the ferry for Saturday. Okay, I'll add that."),
        ];
        for (id, minutes_ago, table, words) in said {
            sqlx::query(
                "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, now() - make_interval(mins => $3), $1, $4, 'ios')",
            )
            .bind(id)
            .bind(words)
            .bind(minutes_ago)
            .bind(table)
            .execute(&pool)
            .await
            .unwrap();
        }
        // A live voice session ran during h, and the assistant answered it there.
        sqlx::query("UPDATE data_communication_transcription SET metadata = '{\"voice\": true}' WHERE id = 'tr_h'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_projects (id, name, sort_order) VALUES ('proj_house', 'House', 0), ('proj_old', 'Old', 1)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE app_projects SET archived_at = now() WHERE id = 'proj_old'").execute(&pool).await.unwrap();
        let ctx = crate::tools::ToolContext::default();
        let made = crate::tools::tasks::create(&pool, &serde_json::json!({ "tasks": [{ "title": "Call the vet" }] }), &ctx).await;
        assert!(made.success, "{:?}", made.error);

        let new_rows = "WITH new_rows AS (SELECT * FROM data_communication_transcription) ";
        let r = run_sql::run(&pool, &gate, Some(new_rows), None, None).await.unwrap();
        let sources: Vec<&str> = r.rows.iter().filter_map(|row| row.get("source").and_then(|v| v.as_str())).collect();
        assert_eq!(
            sources,
            [
                "/record/communication_transcription/tr_a",
                "/record/communication_transcription/tr_b",
                "/record/communication_transcription/tr_c",
                "/record/communication_transcription/tr_d",
                "/record/communication_transcription/tr_e",
            ],
            "f is not from the phone, g is silence, and h was a conversation already answered"
        );
        let e = r.rows.iter().find(|row| row["source"] == "/record/communication_transcription/tr_e").unwrap();
        assert!(e["end_of_previous"].as_str().unwrap().ends_with("don’t let me forget the"), "{e:?}");
        assert_eq!(e["projects"], serde_json::json!([{ "route": "/project/proj_house", "name": "House" }]), "{e:?}");
        assert_eq!(e["tasks_last_hour"], serde_json::json!(["Call the vet"]), "{e:?}");
    }

    /// The transcription gate, as it ships, starts a run only while a
    /// recording has no transcript and either has not been given up on or
    /// has not yet had its file looked at for a missing index
    /// (`recheck_gave_up` in the skill). It runs on the reader login, so this
    /// also proves the login may read recordings.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_transcription_gate_passes_only_with_a_recording_to_read(pool: PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        let text =
            std::fs::read_to_string(crate::skill_templates::shipped_root().join("transcription-resolution/SKILL.md")).unwrap();
        let gate = crate::skill_templates::key_value(&text, "gate").expect("a gate");
        let passes = |pool: PgPool, gate: String| async move { run_sql::run(&pool, &gate, None, None, None).await.unwrap().total > 0 };
        assert!(!passes(pool.clone(), gate.clone()).await, "nothing recorded");

        sqlx::query(
            "INSERT INTO data_audio_recording (id, source_stream_id, started_at, source_table, source_provider) \
             VALUES ('rec_1', 'ios:mic:1', now(), 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(passes(pool.clone(), gate.clone()).await, "a recording with no transcript");

        sqlx::query("UPDATE data_audio_recording SET metadata = '{\"transcribe_attempts\": 4}'").execute(&pool).await.unwrap();
        assert!(passes(pool.clone(), gate.clone()).await, "given up on, and its file not yet looked at");

        sqlx::query("UPDATE data_audio_recording SET metadata = '{\"transcribe_attempts\": 4, \"moov_checked\": true}'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(!passes(pool.clone(), gate.clone()).await, "given up on");

        sqlx::query("UPDATE data_audio_recording SET metadata = '{}'").execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'An invented sentence.', now(), 'ios:mic:1', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(!passes(pool, gate).await, "transcribed");
    }

    #[test]
    fn a_gate_that_reads_new_rows_chooses_what_the_prompt_sees() {
        assert!(gate_reads_new_rows(Some("SELECT text FROM new_rows WHERE text ~* 'remind me'")));
        assert!(!gate_reads_new_rows(Some("SELECT 1")));
        assert!(!gate_reads_new_rows(None));
    }
}
