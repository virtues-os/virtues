//! Tool execution dispatcher
//!
//! The ToolExecutor is responsible for routing tool calls to their implementations
//! and returning structured results.

use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;

use super::{PageEditorTool, SemanticSearchTool, SqlQueryTool, WebSearchTool};
use crate::server::yjs::YjsState;

/// Lifecycle status of a Deep Research subagent (worker), for the live panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentStatus {
    Thinking,
    Done,
    Failed,
}

/// Ceiling on a skill's notes. Generous for a scratchpad, small enough that
/// a runaway transcript is refused before it becomes the skill's context on
/// every future run.
const MEMORY_MAX_BYTES: usize = 8000;

impl SubagentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SubagentStatus::Thinking => "thinking",
            SubagentStatus::Done => "done",
            SubagentStatus::Failed => "failed",
        }
    }
}

/// A live update from a worker the turn started (Deep Research workers, the
/// browsing agent), streamed to the client via the `subagent_tx` side-channel
/// on [`ToolContext`].
#[derive(Debug, Clone)]
pub struct SubagentUpdate {
    /// Unique per-dispatch id, so multiple dispatch rounds in one turn don't collide in the panel.
    pub dispatch_id: u64,
    pub id: usize,
    pub title: String,
    pub model: String,
    pub status: SubagentStatus,
    pub tokens: u32,
    /// The browsing agent's call in flight, for the chat's status line. The
    /// client words it as it words that tool anywhere else.
    pub step: Option<WorkerStep>,
}

/// One tool call a worker is making, as the client's tool table reads it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct WorkerStep {
    pub tool: String,
    pub input: serde_json::Value,
}

/// Context provided to tools during execution
#[derive(Debug, Clone)]
pub struct ToolContext {
    /// Current page ID (for edit_page tool)
    pub page_id: Option<String>,
    /// User ID
    pub user_id: Option<String>,
    /// Project ID
    pub thread_id: Option<String>,
    /// How the project shapes retrieval: Weighted (Open chat) or Exclusive
    /// (Scoped/grounded chat). Meaningless without a thread_id.
    pub scope_mode: crate::search::ScopeMode,
    /// Chat ID (for permission checking)
    pub chat_id: Option<String>,
    /// Skill ID (set when running as an action — for action memory tool)
    pub skill_id: Option<String>,
    /// Side-channel for streaming Deep Research subagent status to the live panel.
    /// Set by the chat handler; `None` for headless/action runs.
    pub subagent_tx: Option<tokio::sync::mpsc::Sender<SubagentUpdate>>,
    /// Cancellation token for the turn, so long-running tools (Deep Research workers) can be
    /// stopped when the user cancels or disconnects.
    pub cancel_token: Option<tokio_util::sync::CancellationToken>,
    /// Shared per-turn budget of subagent workers, so a Deep Research turn can't fan out without
    /// bound across repeated dispatches. `None` = unbounded (non-chat callers).
    pub worker_budget: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    /// This turn belongs to a ghost chat: nothing about it is written down,
    /// including what the person allowed. `chat_id` is still set — a missing
    /// one reads as "headless, not gated" — so the gate holds and only the
    /// bookkeeping moves.
    pub temporary: bool,
    /// Where a ghost's grants live for as long as the ghost does.
    pub ghost_permissions: Option<crate::api::chat_permissions::GhostPermissions>,
    /// The turn runs the admin skill: the owner picked it in this chat. Nothing
    /// asks before it runs, and `sudo` runs at all. Set only by the chat
    /// handler — skill runs and subagents build their context without it.
    pub sudo: bool,
    /// The skill whose prompt this turn or run follows: a `/name` turn or
    /// a skill's run. `use_skill` then reads only that skill's files.
    pub own_skill: Option<String>,
    /// The skill run this call is part of, so what the run's `shell` reaches
    /// is recorded on it. `None` outside a skill run.
    pub skill_run_id: Option<String>,
    /// The IANA zone the owner's client is in, the one the prompt's clock is
    /// written in. SQL tools read dates in it. A skill run has the owner's
    /// home zone here. `None` (a worker) falls back to `home_timezone`.
    pub timezone: Option<String>,
    /// The run was started by something said near the owner's phone, which
    /// anyone there may have said. It may only add: `sql_write` takes an
    /// INSERT and nothing else (`tools::heard`).
    pub add_only: bool,
    /// The records a run's gate handed it, by their `source` column, when the
    /// gate gives one. A tool that names the record it made something from
    /// must name one of these (`ToolContext::from_this_run`), so a run cannot
    /// cite a record it was not given. `None` outside such a run.
    pub run_sources: Option<Vec<String>>,
    /// The chat turn the call is part of, made afresh for each turn by the
    /// chat handler. A page's read base made in a turn serves only that
    /// turn (`page_reads::serves_turn`). `None` outside a chat turn.
    pub turn: Option<String>,
    /// The call came from an agent the owner runs, present in its session: a
    /// CLI verb through the console door (`server/api/console.rs`), or a call
    /// to `/api/mcp` (`server/api/mcp.rs`). Set only by those two handlers,
    /// never from a tool's arguments, so the model cannot claim it.
    pub console: bool,
    /// The owner agreed in chat to a change that deletes or overwrites
    /// something in a connected service: the chat's `connection` call carried
    /// `confirmed`, and this is its worker. A connection tool that declares
    /// itself destructive runs only with it (`tools/connection.rs`).
    pub owner_confirmed: bool,
}

impl ToolContext {
    /// Whether `route`, a record a tool was told something came from, is
    /// one the run's gate handed it. Any record passes outside such a run.
    pub(crate) fn from_this_run(&self, route: &str) -> Result<(), String> {
        match &self.run_sources {
            Some(given) if !given.iter().any(|g| g == route) => Err(format!(
                "`{route}` is not one of the records this run was given. Pass the `source` of the row it came from."
            )),
            _ => Ok(()),
        }
    }

    /// The schema of the skill whose run or `/name` turn this is. Its SQL
    /// names the skill's own tables without it.
    pub fn skill_schema(&self) -> Option<String> {
        let id = match (&self.skill_id, &self.own_skill) {
            (Some(id), _) => id.clone(),
            (None, Some(name)) => crate::skill_templates::chat_skill_named(name)?.skill_id,
            (None, None) => return None,
        };
        crate::scheduler::skills::skill_schema_name(&id)
    }
}

impl Default for ToolContext {
    fn default() -> Self {
        Self {
            page_id: None,
            user_id: None,
            thread_id: None,
            scope_mode: crate::search::ScopeMode::default(),
            chat_id: None,
            skill_id: None,
            subagent_tx: None,
            cancel_token: None,
            worker_budget: None,
            temporary: false,
            ghost_permissions: None,
            sudo: false,
            own_skill: None,
            skill_run_id: None,
            timezone: None,
            add_only: false,
            run_sources: None,
            turn: None,
            console: false,
            owner_confirmed: false,
        }
    }
}

/// Media a tool wants the model to actually look at, rather than describe.
///
/// A tool result is a string, so until now a tool could tell the model that an
/// image existed but never hand it over — the multimodal path ran one way,
/// inward from the browser, and nothing on the server could construct a part.
/// An attachment is that missing direction: the agent loop turns it into the
/// same image content block a pasted screenshot produces, so a file the model
/// found is worth exactly as much as a file the user dropped in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolAttachment {
    /// IANA type — `image/png`, `application/pdf`. Decides how (and whether)
    /// the loop can attach it.
    pub media_type: String,
    /// A `data:` URL. Inline rather than a link because the provider fetches
    /// nothing from this box: it is on someone's desk behind a NAT, and a URL
    /// that only resolves on the LAN would silently arrive empty.
    pub data_url: String,
    /// Shown to the model alongside the media so it can name what it looked at.
    pub filename: String,
}

/// Ceiling on a single attached file, before base64 inflates it by 4/3.
///
/// Sized for what this is actually for — screenshots and photos, which land
/// well under it — rather than for the largest image a drive can hold. An
/// attachment stays in the conversation for every subsequent turn, so the cost
/// of one careless 40MB scan is paid again on every message that follows.
const MAX_ATTACHMENT_BYTES: i64 = 5 * 1024 * 1024;

/// Result from tool execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    /// Whether the tool executed successfully
    pub success: bool,
    /// The result data (tool-specific JSON)
    pub data: serde_json::Value,
    /// Optional error message
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Media for the model to see on the next turn. Empty for nearly every
    /// tool, and skipped when empty so no existing result JSON changes shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<ToolAttachment>,
}

impl ToolResult {
    /// Create a successful result
    pub fn success(data: serde_json::Value) -> Self {
        Self {
            success: true,
            data,
            error: None,
            attachments: Vec::new(),
        }
    }

    /// Create an error result
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            success: false,
            data: serde_json::Value::Null,
            error: Some(message.into()),
            attachments: Vec::new(),
        }
    }

    /// Attach media for the model to look at on the next turn.
    pub fn with_attachments(mut self, attachments: Vec<ToolAttachment>) -> Self {
        self.attachments = attachments;
        self
    }
}

/// Tool execution errors
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("Unknown tool: {0}")]
    UnknownTool(String),

    #[error("Invalid parameters: {0}")]
    InvalidParameters(String),

    #[error("Tool execution failed: {0}")]
    ExecutionFailed(String),

    #[error("Tool not enabled: {0}")]
    NotEnabled(String),

    #[error("Missing context: {0}")]
    MissingContext(String),
}

/// Tool executor - routes tool calls to implementations
#[derive(Clone)]
pub struct ToolExecutor {
    _pool: Arc<PgPool>,
    web_search: WebSearchTool,
    semantic_search: SemanticSearchTool,
    sql_query: SqlQueryTool,
    page_editor: PageEditorTool,
    yjs_state: Option<YjsState>,
}

/// Start the shell's Python packages building on a box that lacks them, so
/// they are ready before the first chat reaches for them. Not in a debug
/// build: a developer machine builds them on the first code run instead of
/// fetching 400 MB whenever the server starts.
fn warm_code_env() {
    if !cfg!(debug_assertions) {
        crate::api::code_env::ensure_env();
    }
}

impl ToolExecutor {
    /// Create a new tool executor. Tools that reach virtues-api (web_search)
    /// go through `BearerClient`, which sources the URL + bearer itself.
    pub fn new(pool: PgPool) -> Self {
        warm_code_env();
        Self::without_warmup(pool)
    }

    /// Create a new tool executor with YjsState for real-time page editing
    /// and action dispatch (required by the skill tool's run action).
    pub fn new_with_yjs(pool: PgPool, yjs_state: YjsState) -> Self {
        warm_code_env();
        let pool = Arc::new(pool);
        Self {
            web_search: WebSearchTool::new((*pool).clone()),
            semantic_search: SemanticSearchTool::new(pool.clone()),
            sql_query: SqlQueryTool::new(pool.clone()),
            page_editor: PageEditorTool::new(pool.clone(), Some(yjs_state.clone())),
            _pool: pool,
            yjs_state: Some(yjs_state),
        }
    }

    /// For a one-shot CLI verb: the same tools, without the shell's
    /// package build `new` starts. A `virtues query` that began a 400 MB fetch
    /// on a box missing them would be a surprising side effect of a read.
    pub fn without_warmup(pool: PgPool) -> Self {
        let pool = Arc::new(pool);
        Self {
            web_search: WebSearchTool::new((*pool).clone()),
            semantic_search: SemanticSearchTool::new(pool.clone()),
            sql_query: SqlQueryTool::new(pool.clone()),
            page_editor: PageEditorTool::new(pool.clone(), None),
            _pool: pool,
            yjs_state: None,
        }
    }

    /// Create from environment.
    pub fn from_env(pool: PgPool) -> Result<Self, ToolError> {
        Ok(Self::new(pool))
    }

    /// Tools that require an explicit "I allow" from the user before running, because they
    /// destroy something or take a real-world / outbound action. Everything else runs freely
    /// (reversible, local). The free/gated split is the whole permission model.
    const PERMISSION_REQUIRED: &'static [&'static str] = &[
        // Every skill action but the reads (list, get): run and delete run,
        // or stop running, something on a schedule of its own; setup writes
        // a skill to disk and runs its schema DDL; edit rewrites one that
        // exists, including its prompt and its schedule. Gating run and not
        // these meant the model could not run the daily digest without being
        // asked, but could rewrite what the digest says and set it to fire
        // hourly, silently.
        "skill",
        // Deletes rows, in the person's own record.
        "sql_write",
        // Real money, per call.
        "generate_image",
        // Only a delete: creating and changing an event can be undone with
        // this same tool, and a deleted event cannot be brought back.
        "calendar_event",
    ];

    /// If `tool_name` is gated and the user hasn't granted it for this chat, return a
    /// `permission_needed` result (the frontend then shows an inline allow/deny prompt and
    /// regenerates on approval). Returns `None` when the tool may run.
    async fn check_tool_permission(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        context: &ToolContext,
    ) -> Result<Option<ToolResult>, ToolError> {
        if !Self::PERMISSION_REQUIRED.contains(&tool_name) {
            return Ok(None);
        }
        let skill_action = (tool_name == "skill")
            .then(|| super::skill_management::action(arguments))
            .flatten();
        // Listing and reading skills change nothing.
        if tool_name == "skill" && super::skill_management::is_read(arguments) {
            return Ok(None);
        }
        if tool_name == super::google::CALENDAR_TOOL && !super::google::is_delete(arguments) {
            return Ok(None);
        }
        // A dry run writes nothing: `check_only` validates and creates nothing.
        if skill_action == Some("setup") && super::skill_setup::wants_check_only(arguments) {
            return Ok(None);
        }
        // Sudo is the owner's bypass: these run, and a delete in SQL or the
        // shell asks for itself (`sudo_gate`). Deleting a skill and
        // spending money still ask.
        if context.sudo
            && context.skill_id.is_none()
            && skill_action != Some("delete")
            && tool_name != "generate_image"
        {
            return Ok(None);
        }
        // Only interactive chat is gated. Autonomous skill runs set `skill_id` (and may carry a
        // linked `chat_id`) but have no user present to approve, so they must run ungated.
        if context.skill_id.is_some() {
            return Ok(None);
        }
        // Headless calls with no chat aren't gated either.
        let Some(chat_id) = context.chat_id.as_deref() else {
            return Ok(None);
        };
        // What is being asked for. Some gated tools name an existing skill in
        // `id`; the rest act with no target of their own — `sql_write` deletes
        // rows, `generate_image` spends money, skill setup writes a new one
        // to disk — and for those the tool itself is what the person grants.
        // Keying only on `id` meant a tool without one returned "not gated",
        // which is the quiet way a gate stops being a gate.
        let (entity_id, entity_type, title, verb) =
            match arguments.get("id").and_then(|v| v.as_str()) {
                Some(skill_id) => {
                    let title = crate::scheduler::skills::get_skill(self._pool.as_ref(), skill_id)
                        .await
                        .map(|a| a.name)
                        .unwrap_or_else(|_| "this skill".to_string());
                    let verb = match skill_action {
                        Some("delete") => "delete",
                        Some("edit") => "change",
                        _ => "run",
                    };
                    (skill_id.to_string(), "action", title, verb)
                }
                None => {
                    let (title, verb) = match tool_name {
                        "sql_write" => ("your records".to_string(), "write to"),
                        "generate_image" => ("an image".to_string(), "generate"),
                        "calendar_event" => ("an event on your calendar".to_string(), "delete"),
                        // Setup names the skill it writes, new or changed.
                        "skill" => (
                            arguments
                                .get("name")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|n| !n.is_empty())
                                .unwrap_or("a new skill")
                                .to_string(),
                            "set up",
                        ),
                        other => (other.to_string(), "run"),
                    };
                    (tool_name.to_string(), "tool", title, verb)
                }
            };

        if self.granted(context, chat_id, &entity_id).await {
            return Ok(None);
        }

        Ok(Some(ToolResult::success(serde_json::json!({
            "permission_needed": true,
            "entity_id": entity_id,
            "entity_type": entity_type,
            "entity_title": title,
            "message": format!("AI wants to {verb} \"{title}\""),
        }))))
    }

    /// Whether the person has allowed `entity_id` in this chat.
    async fn granted(&self, context: &ToolContext, chat_id: &str, entity_id: &str) -> bool {
        if context.temporary {
            context.ghost_permissions.as_ref().is_some_and(|g| g.has(chat_id, entity_id))
        } else {
            // A failed lookup reads as "not allowed": the call asks again.
            crate::api::chat_permissions::has_permission(self._pool.as_ref(), chat_id, entity_id)
                .await
                .unwrap_or(false)
        }
    }

    /// Whether the owner has allowed this exact sudo command (`sudo_gate`).
    async fn sudo_granted(&self, context: &ToolContext, kind: &str, command: &str) -> bool {
        match context.chat_id.as_deref() {
            Some(chat_id) => {
                self.granted(context, chat_id, &super::sudo_gate::grant_id(kind, command)).await
            }
            None => false,
        }
    }

    /// Execute a tool by name with given arguments
    pub async fn execute(
        &self,
        tool_name: &str,
        arguments: serde_json::Value,
        context: &ToolContext,
    ) -> Result<ToolResult, ToolError> {
        tracing::info!(tool = tool_name, "Executing tool");

        // A tool the owner turned off in Settings (api::capabilities). Chat
        // does not offer it; this refuses it for a model that names it anyway,
        // in skill runs and subagents too. The owner's own CLI and MCP agents
        // (`context.console`) are not the assistant, so the switches leave them be.
        if !context.console {
            let off = crate::api::capabilities::off_capability(&self._pool, tool_name, &arguments)
                .await
                .map_err(|e| ToolError::ExecutionFailed(e.to_string()))?;
            if let Some(capability) = off {
                return Err(ToolError::NotEnabled(crate::api::capabilities::refusal(capability)));
            }
        }

        // Tool-based write permissions: destructive/outbound tools require an explicit
        // "I allow" from the user before they run (see PERMISSION_REQUIRED).
        if let Some(prompt) = self.check_tool_permission(tool_name, &arguments, context).await? {
            return Ok(prompt);
        }

        match tool_name {
            "think" => {
                // No-op: the thought is captured in the tool call arguments.
                // Return minimal acknowledgment to avoid doubling token cost.
                Ok(ToolResult::success(serde_json::json!({ "acknowledged": true })))
            }
            // The narrative interview's close (interview mode's only tool):
            // document + chapters from the transcript. The frontend watches
            // this tool's output for document_page_id, opens the page beside
            // the chat, and retires the composer — the interview is over.
            "write_it_up" => {
                // The claim the interviewer makes about where the interview
                // stands; the finisher's close gate holds it to that claim
                // and refuses a premature close with the sentence to act on.
                let req: crate::api::narrative_draft::CloseRequest =
                    serde_json::from_value(arguments).map_err(|e| {
                        ToolError::InvalidParameters(format!("write_it_up arguments: {e}"))
                    })?;
                match crate::api::narrative_draft::finalize_interview(&self._pool, &req).await {
                    Ok(outcome) => Ok(ToolResult::success(
                        serde_json::to_value(outcome).unwrap_or_default(),
                    )),
                    // A refused close is not a failure of the tool: the
                    // interview simply goes on. Its message tells the
                    // interviewer what to say next.
                    Err(crate::error::Error::InvalidInput(why)) => {
                        Err(ToolError::InvalidParameters(why))
                    }
                    Err(e) => Err(ToolError::ExecutionFailed(format!(
                        "write it up failed: {e}"
                    ))),
                }
            }
            // Getting started's tools: markers, never writes (the client's
            // cards write). `skip_step` is the one exception and it lands in
            // the same stored list the door uses.
            "skip_step" => self.execute_skip_step(arguments).await,
            "record_introductions" => self.execute_record_introductions(arguments).await,
            "web_search" => self.web_search.execute(arguments).await,
            "semantic_search" => {
                self.semantic_search
                    .execute(
                        arguments,
                        context.thread_id.as_deref(),
                        context.scope_mode,
                        context.timezone.as_deref(),
                    )
                    .await
            }
            // Sudo: the database tools run any statement on any table, as the
            // app's own role. `list_tables` / `get_schema` stay as they are.
            "sql_query" | "sql_write"
                if context.sudo
                    && context.skill_id.is_none()
                    && arguments.get("operation").and_then(|v| v.as_str()).unwrap_or("query")
                        == "query" =>
            {
                let sql = super::sql_sudo::statement(&arguments)?;
                if super::sudo_gate::sql_destroys(&sql) && !self.sudo_granted(context, "sql", &sql).await {
                    return Ok(super::sudo_gate::ask("sql", &sql));
                }
                super::sql_sudo::execute(&self._pool, &sql, context.timezone.as_deref()).await
            }
            "sql_query" => {
                // A saved chat can keep a result as a file for shell.
                let chat_id = context.chat_id.as_deref().filter(|_| !context.temporary);
                let schema = context.skill_schema();
                self.sql_query.execute(arguments, chat_id, context.timezone.as_deref(), schema.as_deref()).await
            }
            "sql_write" => {
                let schema = context.skill_schema();
                super::sql_write::execute(
                    &self._pool,
                    arguments,
                    context.timezone.as_deref(),
                    context.skill_run_id.as_deref(),
                    schema.as_deref(),
                    context.add_only,
                )
                .await
            }
            // The tool lists already keep it out of every other mode; this is
            // the second lock, for a model that names a tool it was not given.
            "sudo" if context.sudo && context.skill_id.is_none() => {
                use super::sudo_gate;
                let command =
                    arguments.get("command").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                if sudo_gate::shell_destroys(&command) && !self.sudo_granted(context, "sudo", &command).await {
                    return Ok(sudo_gate::ask("sudo", &command));
                }
                super::sudo_shell::execute(arguments).await
            }
            "sudo" => Err(ToolError::ExecutionFailed(
                "sudo runs only in the admin skill, which the owner picks with /admin in the chat".into(),
            )),
            "read_asset" => self.execute_read_asset(arguments).await,
            "show" => {
                let schema = context.skill_schema();
                super::show::execute(&self.sql_query, arguments, context.timezone.as_deref(), schema.as_deref()).await
            }
            // The chat's browsing task, run by its own loop, whose steps come
            // back through this executor as the `browser_*` calls below.
            crate::browse::TOOL => Ok(crate::browse::run_tool(&self._pool, &arguments, context).await),
            super::send_imessage::TOOL => Ok(super::send_imessage::run(&self._pool, &arguments, context).await),
            // Proposes a deletion of ingested records; the owner allows it on the chat's card.
            super::delete_data::TOOL => Ok(super::delete_data::run(&self._pool, &arguments, context).await),
            // A connected service, through a worker with only its tools; and
            // those tools, which only that worker calls.
            super::connection::TOOL => Ok(super::connection::run_tool(&self._pool, &arguments, context).await),
            name if super::connection::split(name).is_some() => {
                Ok(super::connection::call_tool(&self._pool, name, arguments, context).await)
            }
            super::google::ARCHIVE_TOOL => Ok(super::google::archive(&self._pool, &arguments, context).await),
            super::google::LABEL_TOOL => Ok(super::google::label(&self._pool, &arguments, context).await),
            super::google::DRAFT_TOOL => Ok(super::google::draft(&self._pool, &arguments, context).await),
            super::google::CALENDAR_TOOL => Ok(super::google::calendar_event(&self._pool, &arguments, context).await),
            super::tasks::CREATE_TOOL => Ok(super::tasks::create(&self._pool, &arguments, context).await),
            super::tasks::UPDATE_TOOL => Ok(super::tasks::update(&self._pool, &arguments, context).await),
            super::answers::ANSWER_TOOL => {
                Ok(super::answers::answer(&self._pool, self.yjs_state.as_ref(), &arguments, context).await)
            }
            super::heard::SUGGEST_TOOL => Ok(super::heard::suggest(&self._pool, &arguments, context).await),
            super::heard::TELL_TOOL => {
                Ok(super::heard::tell(&self._pool, self.yjs_state.as_ref(), &arguments, context).await)
            }
            super::notes::ADD_TOOL => Ok(super::notes::add(&self._pool, &self.page_editor, &arguments, context).await),
            super::thread_pass::STATUS_TOOL => Ok(super::thread_pass::set_status(&self._pool, &arguments, context).await),
            super::thread_pass::SUGGEST_TOOL => Ok(super::thread_pass::suggest(&self._pool, &arguments, context).await),
            name if crate::browser::TOOLS.contains(&name) => {
                Ok(crate::browser::run_tool(name, arguments).await)
            }
            "shell" => self.execute_shell(arguments, context).await,
            // Deep Research fan-out: spawn read-only research workers in parallel.
            // Only a shipped skill's own turn that lists it may, as with
            // `sudo`: the turn loop refuses a tool it did not offer, and this
            // holds even if a list offers it by mistake.
            "dispatch_subagents" => {
                let allowed = context.skill_id.is_none()
                    && context.own_skill.as_deref().and_then(crate::skill_templates::chat_skill_named).is_some_and(
                        |a| a.shipped && a.tools.as_ref().is_some_and(|t| t.iter().any(|t| t == "dispatch_subagents")),
                    );
                if !allowed {
                    return Err(ToolError::InvalidParameters(
                        "dispatch_subagents runs only in a deep research turn".into(),
                    ));
                }
                crate::agent::subagent::dispatch(self._pool.clone(), arguments, context).await
            }
            // Page editing tools - all routed to PageEditorTool
            "create_page" => self.page_editor.create_page(arguments).await,
            "get_page_content" => self.page_editor.get_page_content(arguments, context).await,
            "edit_page" => self.page_editor.edit_page(arguments, context).await,
            // The wiki editor's write door. Deliberately NOT edit_page: the
            // agent hands back a whole article and the server works out the
            // edit, so history keeps a small diff and the owner's own
            // sentences are protected by a check the agent cannot skip.
            "revise_article" => {
                let yjs = self.yjs_state.as_ref().ok_or_else(|| {
                    ToolError::ExecutionFailed(
                        "revise_article needs the live document layer; it runs in an \
                         skill's agent phase, not in a subprocess"
                            .to_string(),
                    )
                })?;
                let arg = |k: &str| -> Result<String, ToolError> {
                    arguments
                        .get(k)
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .ok_or_else(|| {
                            ToolError::ExecutionFailed(format!("revise_article needs {k}"))
                        })
                };
                let (st, sid, article, summary) = (
                    arg("subject_type")?,
                    arg("subject_id")?,
                    arg("article")?,
                    arg("summary")?,
                );
                match crate::api::wiki_editor::revise_article(
                    &self._pool, yjs, &st, &sid, &article, &summary,
                )
                .await
                {
                    Ok(revision) if revision.saved => Ok(ToolResult::success(serde_json::json!({
                        "applied": true,
                        "saved": true,
                        "page_id": revision.page_id,
                        "change": revision.change,
                    }))),
                    // Made, and versioned: only the save is pending. Sending
                    // the same revision again would be a second edit.
                    Ok(revision) => Ok(ToolResult::success(serde_json::json!({
                        "applied": true,
                        "saved": false,
                        "page_id": revision.page_id,
                        "change": revision.change,
                        "note": "the revision is on the page, but the server couldn't save it yet \
                                 and saves it again on its own; do not send it again",
                    }))),
                    // A refusal is not an error to raise at the person: it is a
                    // sentence for the agent to act on in this same turn.
                    Err(e) => Ok(ToolResult::success(serde_json::json!({
                        "applied": false,
                        "refused": e.to_string(),
                    }))),
                }
            }
            // Skills: list / get / setup / edit / run / delete, by `action`
            "skill" => {
                super::skill_management::execute(&self._pool, self.yjs_state.as_ref(), arguments, context).await
            }
            super::use_skill::TOOL => super::use_skill::execute(&arguments, context.own_skill.as_deref()),
            super::offer_skill::TOOL => super::offer_skill::execute(&self._pool, &arguments).await,
            // Skill memory (persistent scratchpad for actions across runs)
            "update_skill_memory" => self.execute_update_skill_memory(arguments, context).await,
            // Dayline event CRUD (used by hourly/EOD actions)
            // Project item fetch (for attached project context lens)
            "get_project_item" => self.execute_get_project_item(arguments).await,
            // Text-to-image generation (rendered inline to the user)
            "generate_image" => self.execute_generate_image(arguments).await,
            _ => Err(ToolError::UnknownTool(tool_name.to_string())),
        }
    }

    /// Generate an image from a text prompt via the gateway image model, returned
    /// as a base64 data URL the chat renders inline (and persists/reloads as-is).
    async fn execute_generate_image(
        &self,
        arguments: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let prompt = arguments
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ToolError::InvalidParameters("prompt is required".into()))?;

        let png = crate::api::image_gen::generate_image_via_gateway(
            &self._pool,
            prompt,
            "generate_image",
            crate::virtues_api::client::Purpose::User,
        )
        .await
        .map_err(|e| ToolError::ExecutionFailed(format!("Image generation failed: {e}")))?;

        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png);

        Ok(ToolResult::success(serde_json::json!({
            "url": format!("data:image/png;base64,{b64}"),
            "prompt": prompt,
        })))
    }

    /// Run a model-written command in the sandbox (api/code.rs), in the
    /// chat's workspace when it has one (api/code_env.rs). From a skill's
    /// run it also sees the skill's folder, and reaches the hosts its file
    /// asks for that the owner allowed, with each request recorded on the run.
    async fn execute_shell(
        &self,
        arguments: serde_json::Value,
        context: &ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let command = arguments
            .get("command")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidParameters("command is required".into()))?;

        let timeout = arguments
            .get("timeout")
            .and_then(|v| v.as_u64())
            .unwrap_or(60) as u32;

        crate::api::code_env::ensure_env();
        // A ghost chat writes nothing down, so it gets a throwaway workspace
        // like a headless run.
        let ws = match (&context.chat_id, context.temporary) {
            (Some(id), false) => crate::api::code_env::Workspace::for_chat(id),
            _ => crate::api::code_env::Workspace::temporary(),
        }
        .map_err(ToolError::ExecutionFailed)?;

        // The shell is offline wherever it runs, in chat and in a skill's
        // run alike. A skill's own folder is mounted for its `scripts/`.
        let mut request = crate::api::code::ShellRequest { command: command.to_string(), timeout, ..Default::default() };
        if let Some(skill_id) = context.skill_id.as_deref() {
            request.folder = crate::skill_templates::dir_for_skill_id(skill_id)
                .map(|d| crate::skill_templates::resolve_skill_dir(&d))
                .filter(|p| p.is_dir());
        }
        let response = crate::api::code::run_shell(request, &ws).await;

        // The chat shows a saved chat's images from its workspace; the model
        // gets their paths, never bytes.
        let images: Vec<serde_json::Value> = response
            .images
            .iter()
            .map(|path| match &ws.chat_id {
                Some(id) => serde_json::json!({ "path": path, "url": format!("/api/chats/{id}/files/{path}") }),
                None => serde_json::json!({ "path": path }),
            })
            .collect();

        let mut data = serde_json::json!({
            "stdout": response.stdout,
            "stderr": response.stderr,
            "exit_code": response.exit_code,
            "timed_out": response.timed_out,
            "truncated": response.truncated,
            "execution_time_ms": response.execution_time_ms,
        });
        if !images.is_empty() {
            data["images"] = serde_json::Value::Array(images);
            data["note"] = serde_json::json!(if ws.chat_id.is_some() {
                "These images are shown to the owner with your reply. Refer to them; do not link them."
            } else {
                "Images are shown only in a saved chat; describe the result in text."
            });
        }
        if !response.packages_ready {
            data["packages"] = serde_json::json!(
                "not installed yet on this server: standard library only for this call"
            );
        }

        // A failed run is a failed tool call carrying the whole result, so the
        // model gets the traceback to fix its command from and the chat can show it.
        Ok(ToolResult {
            success: response.success,
            data,
            error: response.error,
            attachments: Vec::new(),
        })
    }

    /// Hand a stored file to the model to look at.
    ///
    /// The point of this tool is the attachment, not the JSON: for an image
    /// the data is what answers the question, and a caption written from the
    /// filename would be a guess dressed as a reading. So a file we cannot
    /// attach returns a plain refusal with a reason, never a description.
    async fn execute_read_asset(
        &self,
        arguments: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        use base64::Engine;

        let raw = arguments
            .get("file_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if raw.is_empty() {
            return Err(ToolError::InvalidParameters("file_id is required".into()));
        }
        // Ref URLs are how files are named everywhere else in the prompt, so
        // accept one rather than making the model remember which surface it is
        // talking to. Parse via THE ref parser (it strips ?page=N viewer
        // params a stored route carries); the local rsplit this replaces kept
        // the query string, so `/drive/file_abc?page=3` — the exact form the
        // project block hands the model — refused a file that exists. Bare
        // ids pass through, minus any params the model copied along.
        let file_id = crate::api::refs::split_ref(raw)
            .map(|(_, id)| id)
            .unwrap_or(raw)
            .split(['?', '#'])
            .next()
            .unwrap_or(raw);

        let storage = crate::storage::Storage::file(
            crate::storage::lake::lake_root()
                .to_string_lossy()
                .into_owned(),
        )
        .map_err(|e| ToolError::ExecutionFailed(format!("Storage unavailable: {e}")))?;
        let config = crate::api::DriveConfig::new(std::sync::Arc::new(storage));

        let (file, bytes) =
            match crate::api::drive::download_file(&self._pool, &config, file_id).await {
                Ok(v) => v,
                Err(e) => {
                    return Ok(ToolResult::success(serde_json::json!({
                        "shown": false,
                        "file_id": file_id,
                        "reason": format!("Could not read that file: {e}"),
                    })))
                }
            };

        let mime = file.mime_type.clone().unwrap_or_default();
        if !mime.starts_with("image/") {
            return Ok(ToolResult::success(serde_json::json!({
                "shown": false,
                "file_id": file_id,
                "filename": file.filename,
                "mime_type": mime,
                "reason": "Only images can be looked at directly today. For a document, \
                           its extracted text is what semantic_search indexes.",
            })));
        }

        // Base64 inflates by 4/3, and this rides in the context window of every
        // subsequent turn of the conversation — not just the next one. A cap
        // that refuses loudly beats one that quietly poisons a long chat.
        if bytes.len() as i64 > MAX_ATTACHMENT_BYTES {
            return Ok(ToolResult::success(serde_json::json!({
                "shown": false,
                "file_id": file_id,
                "filename": file.filename,
                "size_bytes": bytes.len(),
                "reason": format!(
                    "That image is {:.1}MB, over the {:.0}MB limit for looking at a file directly.",
                    bytes.len() as f64 / 1_048_576.0,
                    MAX_ATTACHMENT_BYTES as f64 / 1_048_576.0
                ),
            })));
        }

        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let attachment = ToolAttachment {
            media_type: mime.clone(),
            data_url: format!("data:{mime};base64,{encoded}"),
            filename: file.filename.clone(),
        };

        Ok(
            ToolResult::success(serde_json::json!({
                "shown": true,
                "file_id": file_id,
                "filename": file.filename,
                "mime_type": mime,
                "size_bytes": bytes.len(),
                "note": "The image follows this result. Describe what you actually see in it.",
            }))
            .with_attachments(vec![attachment]),
        )
    }

    /// Update an action's persistent memory (markdown scratchpad across runs).
    /// Only works when called from an action context (chat_id must map to an action).
    async fn execute_update_skill_memory(
        &self,
        arguments: serde_json::Value,
        context: &ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let content = arguments
            .get("content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidParameters("content is required".into()))?;

        let skill_id = context.skill_id.as_deref()
            .ok_or_else(|| ToolError::ExecutionFailed("No action context — this tool can only be used by actions".into()))?;

        // Refuse rather than mutilate.
        //
        // This used to slice the first 8000 chars and save them without a
        // word. Two things were wrong with that. Notes are usually written
        // oldest-first, so keeping the HEAD threw away exactly the newest
        // thing the skill had just learned — and it did so silently, so the
        // skill's next run read a scratchpad that looked complete and was
        // not. Refusing leaves the previous memory intact: stale, but whole
        // and coherent, and the model is in a loop that can retry shorter.
        if content.len() > MEMORY_MAX_BYTES {
            return Ok(ToolResult::success(serde_json::json!({
                "saved": false,
                "error": format!(
                    "memory is {} bytes; the ceiling is {MEMORY_MAX_BYTES}. Nothing was saved and \
                     your previous notes are unchanged.",
                    content.len()
                ),
                "hint": "these notes are for your own next run, not a transcript — keep what \
                         changes future behaviour and drop the narration, then call again",
            })));
        }

        crate::scheduler::skills::update_memory(&self._pool, &skill_id, content)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Failed to update action memory: {}", e)))?;

        Ok(ToolResult::success(serde_json::json!({
            "saved": true,
            "length": content.len()
        })))
    }

    /// Open one step's card. A done step has no card to open, and the

    /// Skip a step on the person's ask. `connect_ai` is the door's alone.
    async fn execute_skip_step(&self, arguments: serde_json::Value) -> Result<ToolResult, ToolError> {
        let step = arguments
            .get("step")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidParameters("step is required".into()))?
            .to_string();
        let skipped = arguments.get("skipped").and_then(|v| v.as_bool()).unwrap_or(true);
        if step == "connect_ai" {
            return Err(ToolError::InvalidParameters(
                "connect_ai cannot be skipped from the conversation; the door in the corner is the person's own exit".into(),
            ));
        }
        crate::api::getting_started::set_skipped(&self._pool, &step, skipped)
            .await
            .map_err(|e| match e {
                crate::error::Error::InvalidInput(why) => ToolError::InvalidParameters(why),
                e => ToolError::ExecutionFailed(format!("skip step: {e}")),
            })?;
        let state = crate::api::getting_started::compute(&self._pool)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("getting-started state: {e}")))?;
        Ok(ToolResult::success(serde_json::json!({
            "step": step,
            "skipped": skipped,
            "graduated": state.graduated,
            "state": state.render_prompt_block(),
        })))
    }

    /// Write the introductions down. Validates the shapes it can (a date, a
    /// time zone name), writes the profile, and returns what it wrote as a
    /// receipt for the card. There is no confirm button: in a room whose
    /// whole premise is one composer, a button asking "is this right?" makes
    /// the person stop and wonder whether to type or to click. A correction
    /// is a reply, and this tool called a second time.
    async fn execute_record_introductions(&self, arguments: serde_json::Value) -> Result<ToolResult, ToolError> {
        let field = |k: &str| {
            arguments
                .get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        /* Take the date AS WRITTEN. Demanding YYYY-MM-DD from a model sitting
         * behind a conversation cost a real birth date: someone typed
         * "October 3 1984" and the model, facing a tool that rejects the WHOLE
         * call on a bad format, quietly dropped the field instead — so the
         * write looked clean, the step closed on four of five, and the one
         * value the lifeline is drawn against was never recorded. A format
         * requirement belongs on this side of the wire, not on the model's.
         */
        let birth_date = field("birth_date").and_then(|d| Self::parse_birth_date(&d));
        let home_timezone = field("home_timezone");
        if let Some(tz) = &home_timezone {
            if tz.parse::<chrono_tz::Tz>().is_err() {
                return Err(ToolError::InvalidParameters(format!(
                    "home_timezone must be an IANA name (e.g. Europe/Berlin), got {tz}"
                )));
            }
        }
        let full_name = field("full_name");
        let preferred_name = field("preferred_name");
        let assistant_name = field("assistant_name");
        let home_place = field("home_place");
        let fields = serde_json::json!({
            "full_name": full_name,
            "preferred_name": preferred_name,
            "assistant_name": assistant_name,
            "home_place": home_place,
            "home_timezone": home_timezone,
            "birth_date": birth_date,
        });
        if fields.as_object().is_some_and(|o| o.values().all(|v| v.is_null())) {
            return Err(ToolError::InvalidParameters(
                "nothing to record; ask for at least one of the five".into(),
            ));
        }

        // COALESCE per column, so calling this again to fix one thing cannot
        // blank the four the person did not repeat.
        sqlx::query(
            "UPDATE app_user_profile SET \
               full_name = COALESCE($1, full_name), \
               preferred_name = COALESCE($2, preferred_name), \
               birth_date = COALESCE($3::date, birth_date), \
               home_timezone = COALESCE($4, home_timezone), \
               updated_at = now() \
             WHERE id = '00000000-0000-0000-0000-000000000001'",
        )
        .bind(&full_name)
        .bind(&preferred_name)
        .bind(&birth_date)
        .bind(&home_timezone)
        .execute(self._pool.as_ref())
        .await
        .map_err(|e| ToolError::ExecutionFailed(format!("record introductions: {e}")))?;

        if let Some(name) = &assistant_name {
            sqlx::query(
                "UPDATE app_assistant_profile SET assistant_name = $1, updated_at = now() \
                 WHERE id = '00000000-0000-0000-0000-000000000001'",
            )
            .bind(name)
            .execute(self._pool.as_ref())
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("record assistant name: {e}")))?;
        }

        /* What is STILL MISSING, named, so a partial write cannot look like a
         * complete one. Two of five landed once and nobody noticed, because
         * the tool answered the same way either way. */
        let missing: Vec<&str> = [
            ("their full name", full_name.is_none()),
            ("what to call them", preferred_name.is_none()),
            ("their birth date", birth_date.is_none()),
            ("the city they live in", home_timezone.is_none()),
        ]
        .into_iter()
        .filter_map(|(label, absent)| absent.then_some(label))
        .collect();

        let message = if missing.is_empty() {
            "Written down and shown under your turn. Say nothing further about it; if they correct anything, call this again with only what changed.".to_string()
        } else {
            format!(
                "Written down and shown under your turn, but STILL MISSING: {}. Ask for what is missing in one short question — this step is not finished without it, and the birth date in particular is what their whole record is laid out against.",
                missing.join(", ")
            )
        };

        Ok(ToolResult::success(serde_json::json!({
            "card": "introductions",
            "fields": fields,
            "missing": missing,
            "message": message
        })))
    }

    

    /// A birth date the way a person writes one. ISO first (what a careful
    /// model sends), then the ordinary spellings; a two-digit year is refused
    /// rather than guessed, because 1984 and 2084 are both readings of "84".
    fn parse_birth_date(raw: &str) -> Option<chrono::NaiveDate> {
        let cleaned = raw.trim().replace(',', " ");
        let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        const FORMATS: &[&str] = &[
            "%Y-%m-%d", "%Y/%m/%d", "%d %B %Y", "%d %b %Y", "%B %d %Y", "%b %d %Y",
            "%m/%d/%Y", "%d-%m-%Y",
        ];
        let parsed = FORMATS
            .iter()
            .find_map(|f| chrono::NaiveDate::parse_from_str(&cleaned, f).ok())
            // "3rd October 1984" and friends: drop the ordinal suffix and retry.
            .or_else(|| {
                let no_ordinal = regex::Regex::new(r"(?i)(\d{1,2})(st|nd|rd|th)\b")
                    .ok()?
                    .replace_all(&cleaned, "$1")
                    .to_string();
                FORMATS
                    .iter()
                    .find_map(|f| chrono::NaiveDate::parse_from_str(&no_ordinal, f).ok())
            })?;
        /* A living person's birth year. `%Y` reads "84" as the year 84 without
         * complaint, so "10/3/84" parsed clean and would have drawn a lifeline
         * two thousand years long. Refused rather than guessed: 1984 and 2084
         * are both readings, a missing date gets asked for again, and a wrong
         * one silently mis-draws everything. */
        let year = chrono::Datelike::year(&parsed);
        let this_year = chrono::Datelike::year(&chrono::Utc::now().date_naive());
        (1900..=this_year).contains(&year).then_some(parsed)
    }

    /// Fetch the full content of a project-referenced entity (page, chat, person, etc.)
    async fn execute_get_project_item(
        &self,
        arguments: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let item_url = arguments
            .get("item_url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidParameters("item_url is required".into()))?;

        let pool = self._pool.as_ref();

        if let Some(page_id) = item_url.strip_prefix("/page/") {
            match crate::api::get_page(pool, page_id).await {
                Ok(page) => Ok(ToolResult::success(serde_json::json!({
                    "type": "page",
                    "id": page.id,
                    "title": page.title,
                    "content": page.content,
                    "tags": page.tags,
                    "updated_at": page.updated_at,
                }))),
                Err(e) => Ok(ToolResult::error(format!("Failed to fetch page: {}", e))),
            }
        } else if let Some(chat_id) = item_url.strip_prefix("/chat/") {
            match crate::api::get_chat(pool, chat_id.to_string()).await {
                Ok(chat_detail) => {
                    let messages: Vec<serde_json::Value> = chat_detail.messages
                        .iter()
                        .rev()
                        .take(20)
                        .rev()
                        .map(|m| serde_json::json!({ "role": m.role, "content": m.content }))
                        .collect();
                    Ok(ToolResult::success(serde_json::json!({
                        "type": "chat",
                        "id": chat_detail.conversation.conversation_id,
                        "title": chat_detail.conversation.title,
                        "recent_messages": messages,
                    })))
                }
                Err(e) => Ok(ToolResult::error(format!("Failed to fetch chat: {}", e))),
            }
        } else if let Some(person_id) = item_url.strip_prefix("/person/") {
            match crate::api::get_person(pool, person_id.to_string()).await {
                Ok(person) => Ok(ToolResult::success(serde_json::json!({
                    "type": "person",
                    "id": person.id,
                    "name": person.name,
                    "content": person.content,
                }))),
                Err(e) => Ok(ToolResult::error(format!("Failed to fetch person: {}", e))),
            }
        } else if let Some(place_id) = item_url.strip_prefix("/place/") {
            match crate::api::get_wiki_place(pool, place_id.to_string()).await {
                Ok(place) => Ok(ToolResult::success(serde_json::json!({
                    "type": "place",
                    "id": place.id,
                    "name": place.name,
                    "content": place.content,
                    "address": place.address,
                }))),
                Err(e) => Ok(ToolResult::error(format!("Failed to fetch place: {}", e))),
            }
        } else if let Some(org_id) = item_url.strip_prefix("/org/") {
            match crate::api::get_organization(pool, org_id.to_string()).await {
                Ok(org) => Ok(ToolResult::success(serde_json::json!({
                    "type": "organization",
                    "id": org.id,
                    "name": org.name,
                    "content": org.content,
                }))),
                Err(e) => Ok(ToolResult::error(format!("Failed to fetch organization: {}", e))),
            }
        } else if let Some(thread_id) = item_url
            .strip_prefix("/thread/")
        {
            match crate::api::threads::get_thread(pool, thread_id).await {
                Ok(detail) => {
                    let members: Vec<&str> =
                        detail.items.iter().map(|i| i.url.as_str()).collect();
                    // The target with its span ("April 18, 2027", "the week
                    // of April 12, 2027"), as the chat's thread context words it.
                    let target = match (detail.thread.target_on, detail.thread.target_span.as_deref()) {
                        (Some(on), Some(span)) => Some(crate::api::threads::target_words(on, span)),
                        _ => None,
                    };
                    Ok(ToolResult::success(serde_json::json!({
                        "type": "thread",
                        "id": detail.thread.id,
                        "name": detail.thread.name,
                        "brief": detail.thread.instructions,
                        "target": target,
                        "members": members,
                    })))
                }
                Err(e) => Ok(ToolResult::error(format!("Failed to fetch project: {}", e))),
            }
        } else if item_url.starts_with("http://") || item_url.starts_with("https://") {
            // External URL — content lives outside Virtues. Return guidance to use web tools.
            Ok(ToolResult::success(serde_json::json!({
                "type": "external_url",
                "url": item_url,
                "note": "This is an external URL. Use the web_search tool or visit the URL directly to fetch its content."
            })))
        } else {
            Ok(ToolResult::error(format!(
                "Unsupported item URL type: {}. Supported: /page/, /chat/, /thread/, /person/, /place/, /org/, or https://",
                item_url
            )))
        }
    }

}

impl std::fmt::Debug for ToolExecutor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Deliberately opaque: a hand-maintained tool list here was stale by
        // eight tools and had no caller but this line — a second source of
        // truth for something the registry already owns, waiting to be
        // believed.
        f.debug_struct("ToolExecutor").finish_non_exhaustive()
    }
}

/// Live checks for read_asset against a dev box's real drive. Ignored by
/// default — CI has neither the database nor the object store.
///   cargo test -p virtues --lib tools::executor::live_read_asset -- --ignored --nocapture
#[cfg(test)]
mod live_read_asset {
    use super::*;

    async fn executor() -> ToolExecutor {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://virtues:virtues@localhost:5432/virtues".to_string());
        ToolExecutor::new(PgPool::connect(&url).await.expect("dev database"))
    }

    /// Walks every image in the drive rather than trusting the first one.
    ///
    /// A drive row can outlive its bytes — this dev checkout has a
    /// content-addressed `.media/` row whose blob was never copied here — and
    /// a test that picked one file would report the resulting refusal as a
    /// failure of the tool. The refusal is the tool working. What must be
    /// proven is that a file WITH bytes comes back as something to look at.
    #[tokio::test]
    #[ignore]
    async fn an_unextracted_screenshot_comes_back_as_something_to_look_at() {
        let ex = executor().await;
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM app_drive_files
             WHERE mime_type LIKE 'image/%' AND deleted_at IS NULL AND is_folder = FALSE
             ORDER BY size_bytes ASC",
        )
        .fetch_all(ex._pool.as_ref())
        .await
        .expect("query");
        if ids.is_empty() {
            println!("no images in this drive; nothing to check");
            return;
        }

        let mut refused: Vec<String> = Vec::new();
        for id in &ids {
            // A ref URL, the form the model reads in the project block — the
            // bare-id path is the same call with the prefix stripped.
            let out = ex
                .execute_read_asset(serde_json::json!({ "file_id": format!("/drive/{id}") }))
                .await
                .expect("tool ran");

            if out.data["shown"] != true {
                refused.push(format!("{id}: {}", out.data["reason"]));
                continue;
            }

            assert_eq!(out.attachments.len(), 1, "expected one attachment");
            let att = &out.attachments[0];
            assert!(att.media_type.starts_with("image/"), "{}", att.media_type);
            assert!(
                att.data_url
                    .starts_with(&format!("data:{};base64,", att.media_type)),
                "malformed data url prefix"
            );
            // Real bytes, not an empty envelope that would reach the model as
            // a blank image and be described as one.
            let b64 = att.data_url.split_once(";base64,").unwrap().1;
            assert!(b64.len() > 1000, "suspiciously small payload: {}", b64.len());
            println!(
                "attached {} ({}, {} base64 chars)",
                att.filename,
                att.media_type,
                b64.len()
            );
            return;
        }

        panic!(
            "no image in the drive could be shown; every one refused:\n  {}",
            refused.join("\n  ")
        );
    }

    #[tokio::test]
    #[ignore]
    async fn a_missing_file_refuses_with_a_reason_and_never_a_description() {
        let ex = executor().await;
        let out = ex
            .execute_read_asset(serde_json::json!({ "file_id": "file_does_not_exist" }))
            .await
            .expect("tool ran");
        assert!(out.data["shown"] == false);
        assert!(out.data["reason"].is_string(), "a refusal must say why");
        assert!(out.attachments.is_empty());
        println!("refusal: {}", out.data["reason"]);
    }
}

#[cfg(test)]
mod birth_date_tests {
    use super::ToolExecutor;
    use chrono::NaiveDate;

    /// A date arrives the way a person types it. Demanding ISO from the model
    /// lost one: "October 3 1984" was dropped rather than risk a rejected call.
    #[test]
    fn a_birth_date_is_read_the_way_people_write_one() {
        let oct3 = NaiveDate::from_ymd_opt(1984, 10, 3).unwrap();
        for written in [
            "1984-10-03",
            "October 3 1984",
            "October 3, 1984",
            "3 October 1984",
            "3rd October 1984",
            "Oct 3 1984",
            "10/03/1984",
            "1984/10/03",
            "  October 3   1984 ",
        ] {
            assert_eq!(
                ToolExecutor::parse_birth_date(written),
                Some(oct3),
                "could not read {written:?}"
            );
        }
    }

    /// Refused rather than guessed: "84" is 1984 or 2084 and nothing in the
    /// string says which. A missing date is asked for again; a wrong one is
    /// not, and it silently mis-draws the whole lifeline.
    #[test]
    fn an_ambiguous_year_is_refused() {
        for written in ["10/3/84", "October 3 84", "sometime in the eighties", ""] {
            assert_eq!(ToolExecutor::parse_birth_date(written), None, "accepted {written:?}");
        }
    }
}
