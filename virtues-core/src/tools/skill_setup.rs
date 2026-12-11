//! The `skill` tool's `setup` action: write a skill's file from the
//! file's own keys.
//!
//! The parameters are the `SKILL.md` keys with the same names (`prompt` is the
//! body, `tools` is `allowed-tools`, `tables` and `view` are files beside it),
//! so what the model sends is what the file says. A setup with a new name
//! writes `<state root>/user/<name>/`; one with a skill's existing name
//! changes only the keys it sends, in that skill's own file, or in a shipped
//! skill's override. The check runs before anything is written, and
//! reconcile then rebuilds the row from the file (agents/archive/
//! applet-shape.md, slice 8).
//!
//! A skill set up here starts on, with no step for the owner to approve
//! (decided 2026-10-06). What keeps an unattended one from running up a bill
//! is its limit: one with a prompt and no daily limit gets
//! [`DEFAULT_DAILY_LIMIT`], shown on its card.

use sqlx::PgPool;

use super::executor::{ToolError, ToolResult};
use crate::skill_templates::SetupTarget;
use crate::scheduler::skills;

const VIEW_MAX: usize = 48 * 1024;
const TABLES_MAX: usize = 16 * 1024;
const PROMPT_MAX: usize = 24 * 1024;

/// `{"check_only": true}` runs the check and creates nothing: the dry run an
/// author iterates against (`virtues skill check`), and the reason it needs no
/// "I allow" in chat.
pub(crate) fn wants_check_only(arguments: &serde_json::Value) -> bool {
    arguments.get("check_only").and_then(|v| v.as_bool()) == Some(true)
}

/// The daily limit a skill with a prompt gets when its file sets none. It
/// starts on and may run with nobody watching; this is what stops it running
/// up a bill overnight. The owner can raise or remove it like any limit.
pub(crate) const DEFAULT_DAILY_LIMIT: &str = "$1 per day";

/// Setup's parameters before 2026-10-28 and what replaced each, so a caller
/// that still sends one is told what to send instead.
const OLD_KEYS: &[(&str, &str)] = &[
    ("agent", "`prompt`"),
    ("instruction", "`prompt`"),
    ("schedule", "`trigger`, such as `every day at 07:00` or `cron 0 0 7 * * *`"),
    ("until", "`trigger`: `on 2026-11-02 at 09:00` for a one-off, or `every … until 2026-12-01`"),
    ("condition", "`gate`: `select 1 where (…)`"),
    ("run", "`gate`, the SQL alone: `select 1 where (…)`"),
    ("triggers", "`invoke`"),
    ("schema_sql", "`tables`, every CREATE TABLE it should have"),
    ("face_html", "`view`"),
    ("limits", "`limit`, such as `$1 per day`"),
    ("guide", "nothing: the tool's description is the whole guide"),
];

/// The keys a setup sends, read once for the check and the write.
pub(crate) struct Draft {
    name: String,
    /// The file's keys this setup sets, by their `SKILL.md` names, with
    /// `None` clearing one. Keys not sent are not here and do not change.
    keys: Vec<(&'static str, Option<String>)>,
    tables: Option<String>,
    view: Option<String>,
}

impl Draft {
    pub(crate) fn parse(arguments: &serde_json::Value) -> Result<Self, ToolError> {
        for (old, new) in OLD_KEYS {
            if arguments.get(*old).is_some() {
                return Err(ToolError::InvalidParameters(format!("`{old}` is gone; use {new}")));
            }
        }
        let name = req_str(arguments, "name")?.to_string();
        let text = |key: &str| -> Option<Option<String>> {
            let v = arguments.get(key)?;
            Some(v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from))
        };
        let list = |key: &str, sep: &str| -> Option<Option<String>> {
            let v = arguments.get(key)?;
            let items: Vec<String> = match v {
                serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str()).map(|x| x.trim().to_string()).collect(),
                serde_json::Value::String(s) => s.split([',', ' ']).map(|x| x.trim().to_string()).collect(),
                _ => Vec::new(),
            };
            let items: Vec<String> = items.into_iter().filter(|x| !x.is_empty()).collect();
            Some((!items.is_empty()).then(|| items.join(sep)))
        };
        // `settings` declares what a person can set. The values they pick
        // are kept beside the file and set with `edit`.
        if arguments.get("settings").is_some_and(|v| !(v.is_string() || v.is_null())) {
            return Err(ToolError::InvalidParameters(
                "`settings` is the list a skill declares, written as text, such as `items (number 1-10, 3), city (text)`. \
                 To set a skill's values, use `edit` with its id and `patch.settings`."
                    .into(),
            ));
        }
        let mut keys: Vec<(&'static str, Option<String>)> = Vec::new();
        for (param, key) in [("description", "description"), ("prompt", "prompt"), ("trigger", "trigger"), ("gate", "gate"), ("limit", "limit"), ("model", "model"), ("settings", "settings")] {
            if let Some(v) = text(param) {
                keys.push((key, v));
            }
        }
        if let Some(v) = list("invoke", ", ") {
            keys.push(("invoke", v));
        }
        if let Some(v) = list("tools", " ") {
            keys.push(("allowed-tools", v));
        }
        Ok(Self {
            name,
            keys,
            tables: text("tables").flatten(),
            view: text("view").flatten(),
        })
    }

    fn sent(&self, key: &str) -> Option<&Option<String>> {
        self.keys.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }
}

/// Everything a setup will write, worked out and checked before anything is.
struct Plan {
    target: SetupTarget,
    /// What the skill's file reads as after this setup (for a shipped one,
    /// with its override laid on top).
    text: String,
    /// The shipped skill's override after this setup, `None` when it is
    /// back to what ships.
    override_text: Option<String>,
    existed: bool,
    /// The skill's name, which is its id.
    name: String,
    slug: String,
    /// The next migration of its tables, when `tables` adds anything.
    migration: Option<String>,
}

/// The check: every finding a setup has, each naming its fix, or the plan
/// that writes it. Runs before anything touches disk, and is the whole of
/// what `check_only` runs.
async fn plan(pool: &PgPool, draft: &Draft) -> Result<Plan, Vec<serde_json::Value>> {
    let mut findings: Vec<serde_json::Value> = Vec::new();
    let spec = spec_name(&draft.name);
    if spec.is_empty() {
        return Err(vec![finding("name", "the name has no letters or digits", Some("a few words, such as `Water log`"))]);
    }
    let slug = spec.replace('-', "_");
    let target = crate::skill_templates::setup_target(&spec);

    // The file before and after.
    let (existed, before, shipped_text) = match &target {
        SetupTarget::Own { folder, .. } => match std::fs::read_to_string(folder.join("SKILL.md")) {
            Ok(t) => (true, t, None),
            Err(_) => {
                let Some(Some(description)) = draft.sent("description") else {
                    return Err(vec![finding("description", "a new skill needs a description", Some("one sentence: what it does for the person, and when to use it"))]);
                };
                let md = crate::skill_templates::SkillMd { name: spec.clone(), description: description.clone(), ..Default::default() };
                (false, crate::skill_templates::render_skill_md(&md).map_err(|e| vec![finding("name", &e, None)])?, None)
            }
        },
        SetupTarget::Shipped { dir, .. } => {
            let (shipped, over) = crate::skill_templates::shipped_and_override(dir).map_err(|e| vec![finding("name", &e.to_string(), None)])?;
            let current = match &over {
                Some(o) => crate::skill_templates::overlay_checked(&shipped, o, &crate::skill_templates::shipped_root().join(dir), dir)
                    .map_err(|e| vec![finding("name", &e, None)])?
                    .0,
                None => shipped.clone(),
            };
            for (key, param) in [("gate", "gate"), ("allowed-tools", "tools"), ("settings", "settings")] {
                if draft.sent(key).is_some() {
                    findings.push(finding(
                        param,
                        &format!("`{spec}` is built in, so its `{param}` cannot change"),
                        Some(&format!("leave `{param}` out to change its prompt or trigger, or give your skill another name")),
                    ));
                }
            }
            if draft.tables.is_some() || draft.view.is_some() {
                findings.push(finding("tables", &format!("`{spec}` is built in, so its tables and view cannot change"), Some("give the skill a new name")));
            }
            (true, current, Some(shipped))
        }
    };
    let text = write_keys(&before, draft, existed, shipped_text.is_some()).map_err(|e| vec![finding("name", &e, None)])?;

    // Each key's own checks.
    let prompt = crate::skill_templates::key_value(&text, "prompt");
    let has_view = draft.view.is_some() || matches!(&target, SetupTarget::Own { folder, .. } if folder.join("view.html").is_file());
    if prompt.is_none() && !has_view && shipped_text.is_none() {
        findings.push(finding("prompt", "a skill needs a `prompt` (something to do) or a `view` (something to show)", None));
    }
    if prompt.as_deref().is_some_and(|p| p.len() > PROMPT_MAX) {
        findings.push(finding("prompt", "the prompt is over 24 KB", Some("say what to read, what to write and how long, in under 300 words")));
    }
    if let Some(p) = &prompt {
        findings.extend(check_prompt_tables(pool, p).await);
    }
    // A `{{name}}` with no setting would reach the model as written. The
    // reader only notes one, so a stale name in a shipped skill's override
    // cannot stop it loading; a setup that sends the prompt or the list
    // fixes it here instead.
    if draft.sent("prompt").is_some() || draft.sent("settings").is_some() {
        // absent-ok: a list that does not parse is the reader's finding below.
        let declared = crate::skill_templates::key_value(&text, "settings")
            .and_then(|s| crate::skill_templates::settings::parse(&s).ok())
            .unwrap_or_default();
        for name in prompt.as_deref().map(crate::skill_templates::settings::placeholders).unwrap_or_default() {
            if !declared.iter().any(|s| s.name == name) {
                findings.push(finding(
                    "prompt",
                    &format!("the prompt has `{{{{{name}}}}}`, and `{name}` is not one of the skill's settings"),
                    Some(&format!("add `{name}` to `settings`, such as `{name} (text)`, or write the value into the prompt")),
                ));
            }
        }
    }
    if draft.view.as_deref().is_some_and(|v| v.len() > VIEW_MAX) {
        findings.push(finding("view", "the view is over 48 KB", None));
    }
    if let Some(view) = &draft.view {
        use crate::tools::view_check::{awaits_outside_async, other_host, OtherHost};
        match other_host(view) {
            Some(OtherHost::Loads(host)) => findings.push(finding(
                "view",
                &format!("the view loads {host}, and a view cannot reach any other host"),
                Some("write its styles and scripts in the document, with no import or fetch from another host, and draw charts with inline SVG or canvas"),
            )),
            Some(OtherHost::Links(host)) => findings.push(finding(
                "view",
                &format!("the view links to {host}, and a link out opens inside the view's own frame, where most sites refuse to load"),
                Some("show the address as text, or open a page of the app with `virtues.open('/page/…')`"),
            )),
            None => {}
        }
        if awaits_outside_async(view) {
            findings.push(finding(
                "view",
                "the view's script uses `await` outside an async function, which stops the whole script and leaves the page empty",
                Some("make it `<script type=\"module\">`, where `await` works at the top"),
            ));
        }
        for file in ["virtues.css", "virtues.js"] {
            if view.contains(&format!("\"/{file}\"")) || view.contains(&format!("'/{file}'")) {
                findings.push(finding(
                    "view",
                    &format!("the view links /{file}, which is the box's root and not the view's folder"),
                    Some(&format!("link `{file}`, with no leading slash")),
                ));
            }
        }
    }
    if let Some(Some(gate)) = draft.sent("gate") {
        if gate.trim_start().to_ascii_lowercase().starts_with("sql ") {
            findings.push(finding("gate", "`gate` is the SQL alone", Some("leave out `sql`: `select 1 where (…)`")));
        } else {
            // A data trigger's rows are `new_rows`, empty here.
            let new_rows = crate::skill_templates::key_value(&text, "trigger")
                .and_then(|t| crate::skill_templates::watch_in(&t))
                .and_then(|watch| crate::scheduler::watch::Batch::empty(watch).cte().ok());
            if let Err(e) = explain_run_sql(pool, gate, new_rows.as_deref(), &format!("{}{slug}", crate::scheduler::skills::SKILL_SCHEMA_PREFIX)).await {
                let suggestion = did_you_mean(pool, &e).await;
                findings.push(finding("gate", &e, suggestion.as_deref()));
            }
        }
    }
    // A data trigger's rows are `new_rows`. A gate that reads the watched
    // table itself sees all of it, so once one row matches it is true on
    // every batch after.
    let watch = crate::skill_templates::key_value(&text, "trigger").and_then(|t| crate::skill_templates::watch_in(&t));
    if let (Some(watch), Some(gate)) = (watch, crate::skill_templates::key_value(&text, "gate")) {
        if reads_table_not_new_rows(&gate, &watch.table) {
            findings.push(finding(
                "gate",
                &format!("`gate` reads {} itself, so it sees every row and not only the new ones", watch.table),
                Some("read `new_rows`, the rows that woke it: `select … from new_rows where …`"),
            ));
        }
    }
    let mut migration = None;
    if let Some(tables) = &draft.tables {
        if tables.len() > TABLES_MAX {
            findings.push(finding("tables", "the tables are over 16 KB", None));
        } else {
            match crate::tools::skill_schema::delta(pool, tables, &slug).await {
                Err(e) => findings.push(finding("tables", &e, None)),
                Ok(None) => {}
                Ok(Some(ddl)) => match crate::tools::skill_schema::check(pool, &ddl, &slug).await {
                    Err(e) => findings.push(finding("tables", &e, None)),
                    Ok(()) => migration = Some(ddl),
                },
            }
        }
    }

    // The file as a whole loads, or the next reconcile would skip it.
    let (folder, dir, shipped) = match &target {
        SetupTarget::Own { folder, rel } => (folder.clone(), rel.clone(), false),
        SetupTarget::Shipped { folder, dir } => (folder.clone(), dir.clone(), true),
    };
    if let Err(problems) = crate::skill_templates::read_skill_md(&text, &folder, &dir, shipped) {
        findings.extend(problems.iter().map(|p| finding(key_named(p), p, None)));
    }
    // The checks above name each key a built-in skill cannot take. The
    // override's own refusal is for a key they miss, so it is the only
    // finding only when they found nothing.
    let override_text = match &shipped_text {
        Some(s) => match crate::skill_templates::override_between(s, &text) {
            Ok(o) => o,
            Err(_) if !findings.is_empty() => None,
            Err(e) => return Err(vec![finding(key_named(&e), &e, None)]),
        },
        None => None,
    };
    if !findings.is_empty() {
        return Err(findings);
    }
    Ok(Plan { target, text, override_text, existed, name: spec, slug, migration })
}

/// The file after `draft`'s keys, with a new skill's defaults written into
/// it so they are visible: started by the assistant, the background model for
/// an unattended prompt, and a daily limit on any skill with a prompt that
/// has none (a shipped skill keeps its own).
fn write_keys(before: &str, draft: &Draft, existed: bool, shipped: bool) -> Result<String, String> {
    let mut keys = draft.keys.clone();
    // A skill saved before `gate` keeps its SQL in `run: sql …`. A save
    // through setup moves it to `gate`, unless this save sets one.
    // TODO(2026-11-29): remove with the reader's `run: sql` (skill.rs).
    if !shipped {
        if let Some(sql) = crate::skill_templates::key_value(before, "run").and_then(|r| r.strip_prefix("sql ").map(str::to_string)) {
            keys.push(("run", None));
            if draft.sent("gate").is_none() {
                keys.push(("gate", Some(sql.trim().to_string())));
            }
        }
    }
    if !existed {
        if draft.sent("invoke").is_none() {
            keys.push(("invoke", Some("assistant".into())));
        }
        let prompt = draft.sent("prompt").cloned().flatten();
        let started_from_chat = draft.sent("invoke").cloned().flatten().is_some_and(|i| i.contains("chat"));
        if prompt.is_some() && draft.sent("model").is_none() && !started_from_chat {
            keys.push(("model", Some("lite".into())));
        }
    }
    let text = crate::skill_templates::with_keys(before, &keys)?;
    if shipped || crate::skill_templates::key_value(&text, "prompt").is_none() {
        return Ok(text);
    }
    let limit = crate::skill_templates::key_value(&text, "limit");
    if limit.as_deref().is_some_and(|l| l.split(',').any(|p| p.trim().starts_with('$') && p.contains("per day"))) {
        return Ok(text);
    }
    let with_daily = match limit {
        Some(l) => format!("{l}, {DEFAULT_DAILY_LIMIT}"),
        None => DEFAULT_DAILY_LIMIT.to_string(),
    };
    crate::skill_templates::with_keys(&text, &[("limit", Some(with_daily))])
}

/// Whether a gate names `table` and not `new_rows`, by whole identifiers.
fn reads_table_not_new_rows(gate: &str, table: &str) -> bool {
    let lower = gate.to_ascii_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).collect();
    words.contains(&table) && !words.contains(&"new_rows")
}

/// The key a reader's sentence is about, by the first one it names, so the
/// finding points at the parameter to fix.
fn key_named(problem: &str) -> &'static str {
    let named = |k: &str| problem.contains(&format!("`{k}")) || problem.contains(&format!("`metadata.{k}"));
    for (key, param) in [("settings", "settings"), ("trigger", "trigger"), ("gate", "gate"), ("invoke", "invoke"), ("limit", "limit"), ("model", "model"), ("allowed-tools", "tools"), ("description", "description"), ("name", "name")] {
        if named(key) {
            return param;
        }
    }
    "prompt"
}

/// Execute the skill tool's setup action.
pub async fn execute(pool: &PgPool, arguments: serde_json::Value) -> Result<ToolResult, ToolError> {
    let draft = Draft::parse(&arguments)?;
    let checked = plan(pool, &draft).await;
    if wants_check_only(&arguments) {
        let findings = checked.err().unwrap_or_default();
        return Ok(ToolResult::success(serde_json::json!({
            "status": if findings.is_empty() { "ok" } else { "check_failed" },
            "findings": findings,
        })));
    }
    let plan = match checked {
        Ok(p) => p,
        Err(findings) => {
            return Ok(ToolResult::success(serde_json::json!({
                "status": "check_failed",
                "findings": findings,
                "hint": "fix each finding and call setup again; nothing was written",
            })))
        }
    };

    // ---- Write ------------------------------------------------------------
    // The DDL is not applied here. Reconcile's replay pass is the one apply
    // path, so a folder that arrives any other way (a restored backup) gets
    // the same tables by the same code; the check above ran the migration
    // in a transaction and rolled it back.
    let write = |e: crate::error::Error| ToolError::ExecutionFailed(e.to_string());
    let mut schema_version: Option<i32> = None;
    let (folder_label, shipped) = match &plan.target {
        SetupTarget::Own { rel, folder } => {
            std::fs::create_dir_all(folder).map_err(|e| ToolError::ExecutionFailed(format!("could not create {}: {e}", folder.display())))?;
            if let Some(html) = &draft.view {
                std::fs::write(folder.join("view.html"), html)
                    .map_err(|e| ToolError::ExecutionFailed(format!("could not write the view: {e}")))?;
            }
            if let Some(ddl) = &plan.migration {
                use crate::tools::skill_schema as schema;
                let already = schema::applied(pool, &plan.name).await.map_err(ToolError::ExecutionFailed)?;
                let on_disk = schema::versions_on_disk(folder).iter().map(|(v, _, _)| *v).max().unwrap_or(0);
                let version = match schema::classify(ddl, &already) {
                    schema::Submission::AlreadyApplied { version } | schema::Submission::NewVersion { version } => version.max(on_disk + 1),
                };
                let tables_dir = folder.join(schema::TABLES_DIR);
                std::fs::create_dir_all(&tables_dir)
                    .map_err(|e| ToolError::ExecutionFailed(format!("could not create tables/: {e}")))?;
                std::fs::write(tables_dir.join(format!("{version:04}_schema.sql")), ddl)
                    .map_err(|e| ToolError::ExecutionFailed(format!("could not write the tables: {e}")))?;
                schema_version = Some(version);
            }
            crate::skill_templates::write_skill_md(folder, &plan.text).map_err(write)?;
            (rel.clone(), false)
        }
        SetupTarget::Shipped { dir, .. } => {
            let _reconcile = crate::skill_templates::reconcile_lock().lock().await;
            crate::skill_templates::set_override(dir, plan.override_text.as_deref()).map_err(write)?;
            (format!("{dir} (your changes to the built-in skill)"), true)
        }
    };
    crate::skill_templates::reload_and_reconcile(pool)
        .await
        .map_err(|e| ToolError::ExecutionFailed(format!("reconcile failed: {e}")))?;

    let (folder, dir) = match &plan.target {
        SetupTarget::Own { folder, rel } => (folder.clone(), rel.clone()),
        SetupTarget::Shipped { folder, dir } => (folder.clone(), dir.clone()),
    };
    let (skill_id, schedule, until, chat_started, left_out) = crate::skill_templates::read_skill_md(&plan.text, &folder, &dir, shipped)
        .map_err(|p| ToolError::ExecutionFailed(p.join(" ")))?;

    // Reconcile ran the new migration in its replay pass. Confirm it landed
    // rather than trusting that it did: an apply that quietly did nothing
    // must never be reported as success.
    if let Some(version) = schema_version {
        let landed = crate::tools::skill_schema::applied(pool, &skill_id)
            .await
            .unwrap_or_default()
            .iter()
            .any(|a| a.version == version);
        if !landed {
            return Ok(ToolResult::success(serde_json::json!({
                "status": "error",
                "error": format!("the skill was saved but its tables (version {version}) did not apply; the box's log has the error"),
            })));
        }
        let _ = crate::server::faces::ensure_skill_db_grants(pool).await;
    }

    // Setting a skill up again re-arms one that finished. Reconcile never
    // un-archives (that would resurrect one-shots on every boot).
    if plan.existed {
        let _ = skills::unarchive_skill(pool, &skill_id).await;
    }
    // The skill is saved by now, so a failed read back does not fail the
    // setup. It is logged, and the card says on, which is how setup leaves a
    // new skill.
    let made = match skills::get_skill(pool, &skill_id).await {
        Ok(a) => Some(a),
        Err(e) => {
            tracing::error!(skill_id, error = %e, "could not read the skill back after setup");
            None
        }
    };
    let enabled = made.as_ref().map(|a| a.enabled).unwrap_or(true);
    // absent-ok: the check above refused a list that does not parse.
    let declared = crate::skill_templates::key_value(&plan.text, "settings")
        .and_then(|s| crate::skill_templates::settings::parse(&s).ok())
        .unwrap_or_default();
    let settings = (!declared.is_empty()).then(|| {
        crate::skill_templates::settings::describe(&declared, made.as_ref().and_then(|a| a.config.get("settings"))).0
    });

    // ---- What the card shows -----------------------------------------------
    let has_prompt = crate::skill_templates::key_value(&plan.text, "prompt").is_some();
    let has_tables = plan.migration.is_some() || folder.join(crate::tools::skill_schema::TABLES_DIR).is_dir();
    let mut capabilities = vec!["reads your records".to_string()];
    if has_tables {
        capabilities.push(format!("keeps its own tables in {}{}", crate::scheduler::skills::SKILL_SCHEMA_PREFIX, plan.slug));
    }
    let has_view = draft.view.is_some() || folder.join("view.html").is_file();
    if has_view {
        capabilities.push("has a view".into());
    }
    // Only a skill with a prompt spends anything. The per-run figure is a
    // slot constant, not a measurement, which is why the card calls it an
    // estimate.
    let est_cost_per_day = schedule.as_deref().map(estimate_runs_per_day).filter(|_| has_prompt).map(|r| r * 0.01);
    let spec = spec_name(&draft.name);

    Ok(ToolResult::success(serde_json::json!({
        "status": if plan.existed { "updated" } else { "created" },
        "skill_id": skill_id,
        "name": draft.name,
        "folder": folder_label,
        "tables_schema": has_tables.then(|| format!("{}{}", crate::scheduler::skills::SKILL_SCHEMA_PREFIX, plan.slug)),
        "enabled": enabled,
        "description": crate::skill_templates::key_value(&plan.text, "description"),
        "schedule": schedule,
        "lifecycle": until.as_deref().map(|u| if u.eq_ignore_ascii_case("once") { "once" } else { "until" }).unwrap_or("forever"),
        "capabilities": capabilities,
        "has_view": has_view,
        "estimated_cost_per_day": est_cost_per_day,
        "run_it_with": chat_started.then(|| format!("/{spec}")),
        "left_out": (!left_out.is_empty()).then_some(left_out),
        "settings": settings,
        "skill_md": plan.text,
    })))
}

// ============================================================================
// Check helpers
// ============================================================================

fn req_str<'a>(args: &'a serde_json::Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ToolError::InvalidParameters(format!("{key} is required")))
}

/// The spec name a draft's name becomes: lowercase words joined by hyphens,
/// which is also its folder. "Morning note" is `morning-note`.
fn spec_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(64).collect::<String>().trim_end_matches('-').to_string()
}

fn finding(field: &str, error: &str, suggestion: Option<&str>) -> serde_json::Value {
    serde_json::json!({ "field": field, "error": error, "suggestion": suggestion })
}

/// Check every `data_*` / `wiki_*` table a prompt names against the live
/// catalog, with a did-you-mean for near misses.
///
/// Deliberately narrow. It checks TABLE NAMES, which are tokens, and nothing
/// about the prose around them — a prompt can still ask for something
/// impossible in fluent English. But a typo in a table name is the common
/// case and the one that produces a run that looks fine and does nothing.
async fn check_prompt_tables(pool: &PgPool, prompt: &str) -> Vec<serde_json::Value> {
    let mut named: Vec<String> = Vec::new();
    for token in prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if (token.starts_with("data_") || token.starts_with("wiki_"))
            && token.len() > 5
            && !named.iter().any(|n| n == token)
        {
            named.push(token.to_string());
        }
    }
    if named.is_empty() {
        return Vec::new();
    }

    let known: Vec<String> = match sqlx::query_scalar(
        "SELECT table_name FROM information_schema.tables \
          WHERE table_schema = 'public' \
            AND (table_name LIKE 'data\\_%' OR table_name LIKE 'wiki\\_%')",
    )
    .fetch_all(pool)
    .await
    {
        Ok(k) => k,
        // If the catalog cannot be read, say nothing rather than invent
        // findings — a check that fires on its own failure is worse than none.
        Err(_) => return Vec::new(),
    };

    named
        .into_iter()
        .filter(|t| !known.contains(t))
        .map(|missing| {
            let suggestion = known
                .iter()
                .map(|k| (levenshtein(&missing, k), k))
                .min_by_key(|(d, _)| *d)
                .filter(|(d, _)| *d <= 3)
                .map(|(_, k)| format!("did you mean `{k}`?"));
            finding(
                "prompt",
                &format!("the prompt names `{missing}`, which is not a table on this box"),
                suggestion.as_deref(),
            )
        })
        .collect()
}

/// Plan a gate as the reader login, with the skill's schema on its path,
/// which is how it runs, so a table the reader cannot see fails here rather
/// than on every run.
async fn explain_run_sql(pool: &PgPool, sql: &str, with: Option<&str>, schema: &str) -> Result<(), String> {
    let (mut tx, _zone) = crate::server::faces::reader_transaction(pool, "5s", Some(schema)).await?;
    let with = with.unwrap_or_default();
    let res = sqlx::query(&format!("EXPLAIN {with}SELECT * FROM ({sql}) q")).fetch_all(&mut *tx).await;
    tx.rollback().await.ok();
    res.map(|_| ()).map_err(|e| e.to_string())
}

/// Did-you-mean for unknown relation/column errors, against the live catalog.
async fn did_you_mean(pool: &PgPool, error: &str) -> Option<String> {
    let needle = error
        .split('"')
        .nth(1)
        .filter(|s| !s.is_empty())?
        .to_lowercase();
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT table_name FROM information_schema.tables \
         WHERE table_schema = 'public' AND (table_name LIKE 'data\\_%' OR table_name LIKE 'wiki\\_%') \
         UNION \
         SELECT column_name FROM information_schema.columns \
         WHERE table_schema = 'public' AND (table_name LIKE 'data\\_%' OR table_name LIKE 'wiki\\_%')",
    )
    .fetch_all(pool)
    .await
    .ok()?;

    let mut best: Option<(usize, &String)> = None;
    for n in &names {
        let d = levenshtein(&needle, &n.to_lowercase());
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, n));
        }
    }
    best.filter(|(d, _)| *d <= 3)
        .map(|(_, n)| format!("did you mean \"{n}\"?"))
}

pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Crude runs/day estimate from a 6-field cron, for the cost line.
fn estimate_runs_per_day(cron: &str) -> f64 {
    let f: Vec<&str> = cron.split_whitespace().collect();
    let (min, hour, dow) = match f.len() {
        6 => (f[1], f[2], f[5]),
        5 => (f[0], f[1], f[4]),
        _ => return 1.0,
    };
    let per_day = if let Some(n) = min.strip_prefix("*/").and_then(|n| n.parse::<f64>().ok()).filter(|n| *n > 0.0) {
        1440.0 / n
    } else if min == "*" {
        1440.0
    } else if let Some(n) = hour.strip_prefix("*/").and_then(|n| n.parse::<f64>().ok()).filter(|n| *n > 0.0) {
        24.0 / n
    } else if hour == "*" {
        24.0
    } else {
        1.0
    };
    if dow != "*" && per_day <= 1.0 {
        per_day / 7.0 * dow.split(',').count() as f64
    } else {
        per_day
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn draft(args: serde_json::Value) -> Draft {
        Draft::parse(&args).unwrap()
    }

    /// A caller that still sends an old parameter is told the new one.
    #[test]
    fn an_old_parameter_names_its_replacement() {
        for (old, new) in [("agent", "prompt"), ("schedule", "trigger"), ("schema_sql", "tables"), ("face_html", "view"), ("limits", "limit")] {
            let args = serde_json::json!({ "name": "Water log", old: "x" });
            let Err(ToolError::InvalidParameters(e)) = Draft::parse(&args) else { panic!("{old} was accepted") };
            assert!(e.contains(new), "{old}: {e}");
        }
    }

    /// The keys go into the file by the file's own names, and a new skill's
    /// defaults are written where the owner can see them.
    #[test]
    fn a_new_skill_is_its_keys_and_visible_defaults() {
        let d = draft(serde_json::json!({
            "name": "Water log",
            "description": "Counts the glasses of water you drink. Use when someone says they drank water.",
            "prompt": "Log what they drank in skill_water_log.drinks.",
            "trigger": "every day at 21:00",
            "tools": ["sql_query", "sql_write"],
        }));
        let before = crate::skill_templates::render_skill_md(&crate::skill_templates::SkillMd {
            name: "water-log".into(),
            description: "Counts the glasses of water you drink. Use when someone says they drank water.".into(),
            ..Default::default()
        })
        .unwrap();
        let text = write_keys(&before, &d, false, false).unwrap();
        let read = |k: &str| crate::skill_templates::key_value(&text, k);
        assert_eq!(read("trigger").as_deref(), Some("every day at 21:00"));
        assert_eq!(read("allowed-tools").as_deref(), Some("sql_query sql_write"));
        assert_eq!(read("invoke").as_deref(), Some("assistant"));
        assert_eq!(read("model").as_deref(), Some("lite"));
        assert_eq!(read("limit").as_deref(), Some(DEFAULT_DAILY_LIMIT));
        assert_eq!(read("prompt").as_deref(), Some("Log what they drank in skill_water_log.drinks."));

        // An update changes only what it sends, and a limit with a daily cap
        // keeps it.
        let d = draft(serde_json::json!({ "name": "Water log", "limit": "$0.25 per run, $2 per day" }));
        let again = write_keys(&text, &d, true, false).unwrap();
        assert_eq!(crate::skill_templates::key_value(&again, "limit").as_deref(), Some("$0.25 per run, $2 per day"));
        assert_eq!(crate::skill_templates::key_value(&again, "trigger").as_deref(), Some("every day at 21:00"));
        let d = draft(serde_json::json!({ "name": "Water log", "limit": "$0.25 per run" }));
        let capped = write_keys(&text, &d, true, false).unwrap();
        assert_eq!(crate::skill_templates::key_value(&capped, "limit").as_deref(), Some("$0.25 per run, $1 per day"));
    }

    #[test]
    fn a_reader_sentence_points_at_its_parameter() {
        assert_eq!(key_named("`trigger` \"every fortnight\" is not a time."), "trigger");
        assert_eq!(key_named("`allowed-tools` lists `nope`, which is not a tool."), "tools");
        assert_eq!(key_named("Something else entirely."), "prompt");
    }

    /// A gate that reads `new_rows` plans when the trigger has a data
    /// trigger to fill it, and is a finding when it has none.
    #[sqlx::test]
    async fn run_sql_reads_new_rows_only_with_a_data_trigger(pool: PgPool) {
        crate::server::faces::ensure_skill_db_grants(&pool).await.unwrap();
        let sql = "select title from new_rows where title ilike '%review%'";
        let watch = crate::skill_templates::watch_in("every day at 07:00, new data_calendar_event").expect("a data trigger");
        let cte = crate::scheduler::watch::Batch::empty(watch).cte().unwrap();
        assert_eq!(explain_run_sql(&pool, sql, Some(&cte), "skill_reviews").await, Ok(()));
        let e = explain_run_sql(&pool, sql, None, "skill_reviews").await.unwrap_err();
        assert!(e.contains("new_rows"), "{e}");
    }

    #[test]
    fn a_gate_that_reads_the_watched_table_instead_of_new_rows() {
        let t = "data_health_heart_rate";
        assert!(reads_table_not_new_rows("SELECT bpm FROM data_health_heart_rate WHERE bpm > 120", t));
        assert!(reads_table_not_new_rows("select 1 from public.data_health_heart_rate", t));
        assert!(!reads_table_not_new_rows("select bpm from new_rows where bpm > 120", t));
        // Comparing the new rows with the table's history is fine.
        assert!(!reads_table_not_new_rows(
            "select n.bpm from new_rows n where n.bpm > (select avg(bpm) * 1.5 from data_health_heart_rate)",
            t
        ));
        assert!(!reads_table_not_new_rows("select 1 from data_health_heart_rate_daily", t));
    }

    /// Setup says so when a data-triggered gate reads the watched table.
    #[sqlx::test]
    async fn setup_finds_a_gate_that_skips_new_rows(pool: PgPool) {
        crate::server::faces::ensure_skill_db_grants(&pool).await.unwrap();
        let draft = |gate: &str| {
            Draft::parse(&serde_json::json!({
                "name": "Heart alert", "description": "Tells you when your heart rate runs high.",
                "trigger": "new data_health_heart_rate", "gate": gate, "prompt": "Say when it was high.",
            }))
            .unwrap()
        };
        let found = |f: &Vec<serde_json::Value>| f.iter().any(|f| f["field"] == "gate" && f["error"].as_str().unwrap().contains("itself"));
        let bad = plan(&pool, &draft("select bpm from data_health_heart_rate where bpm > 120")).await.err().expect("refused");
        assert!(found(&bad), "{bad:?}");
        let good = plan(&pool, &draft("select bpm from new_rows where bpm > 120")).await.err().unwrap_or_default();
        assert!(!found(&good), "{good:?}");
    }

    /// Setup declares a skill's settings as text. A `{{name}}` in the
    /// prompt with no setting is a finding on the prompt, and values sent to
    /// setup are pointed at `edit`.
    #[sqlx::test]
    async fn setup_declares_settings_and_checks_the_prompts_names(pool: PgPool) {
        let draft = |settings: Option<&str>| {
            let mut args = serde_json::json!({
                "name": "Trip notes", "description": "Lists things to do in a town.",
                "prompt": "List {{items}} things to do in {{town}}.",
            });
            if let Some(s) = settings {
                args["settings"] = serde_json::json!(s);
            }
            Draft::parse(&args).unwrap()
        };
        let names = |f: &Vec<serde_json::Value>| -> Vec<String> {
            f.iter().filter(|f| f["field"] == "prompt").map(|f| f["error"].as_str().unwrap().to_string()).collect()
        };
        let none = plan(&pool, &draft(None)).await.err().expect("refused");
        assert_eq!(names(&none).len(), 2, "{none:?}");
        let half = plan(&pool, &draft(Some("items (number 1-10, 3)"))).await.err().expect("refused");
        assert_eq!(names(&half), vec!["the prompt has `{{town}}`, and `town` is not one of the skill's settings"]);
        let whole = plan(&pool, &draft(Some("items (number 1-10, 3), town (text)"))).await.expect("planned");
        assert_eq!(crate::skill_templates::key_value(&whole.text, "settings").as_deref(), Some("items (number 1-10, 3), town (text)"));

        let bad = plan(&pool, &draft(Some("items (number 10-1)"))).await.err().expect("refused");
        assert!(bad.iter().any(|f| f["field"] == "settings"), "{bad:?}");

        let values = Draft::parse(&serde_json::json!({ "name": "Trip notes", "settings": { "items": 4 } }));
        assert!(matches!(values, Err(ToolError::InvalidParameters(m)) if m.contains("`edit`")));
    }

    /// A skill saved with `run: sql …` before `gate` existed has it moved to
    /// `gate` on its next save through setup.
    #[test]
    fn a_save_moves_run_sql_to_gate() {
        let before = "---\nname: water\ndescription: Reminds you to drink water.\nmetadata:\n  trigger: every day at 12:00\n  run: sql select 1\n---\nRemind me.\n";
        let draft = Draft::parse(&serde_json::json!({ "name": "water", "limit": "$1 per day" })).unwrap();
        let after = write_keys(before, &draft, true, false).unwrap();
        assert_eq!(crate::skill_templates::key_value(&after, "gate").as_deref(), Some("select 1"));
        assert_eq!(crate::skill_templates::key_value(&after, "run"), None);
    }

    /// A built-in skill's name with `tools` is refused for `tools`, by the
    /// parameter's name, with what to do instead, and nothing else.
    #[sqlx::test]
    async fn a_built_in_skills_tools_are_refused_by_their_parameter(pool: PgPool) {
        let draft = Draft::parse(&serde_json::json!({
            "name": "Weekly review", "prompt": "Review my week.", "trigger": "every sunday at 19:00", "tools": ["sql_query"],
        }))
        .unwrap();
        let findings = plan(&pool, &draft).await.err().expect("refused");
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0]["field"], "tools");
        assert!(findings[0]["suggestion"].as_str().unwrap().contains("another name"), "{findings:?}");
    }

    /// A view that links its runtime from the box's root is a finding.
    #[sqlx::test]
    async fn a_view_links_its_runtime_without_a_leading_slash(pool: PgPool) {
        let draft = Draft::parse(&serde_json::json!({
            "name": "Water log", "description": "Counts your water.",
            "view": "<link rel=\"stylesheet\" href=\"/virtues.css\"><script src=\"virtues.js\"></script>",
        }))
        .unwrap();
        let findings = plan(&pool, &draft).await.err().expect("refused");
        assert!(findings.iter().any(|f| f["field"] == "view" && f["error"].as_str().unwrap().contains("/virtues.css")), "{findings:?}");
        assert!(!findings.iter().any(|f| f["error"].as_str().unwrap().contains("/virtues.js")), "{findings:?}");
    }

    /// A typo in a table name is the failure the authoring contract calls out
    /// as unmachine-checkable, and it is a token, so it is checkable after
    /// all. This is the exact example the plan gives.
    #[sqlx::test]
    async fn a_prompt_naming_a_table_that_does_not_exist_is_a_finding(pool: PgPool) {
        let out = check_prompt_tables(
            &pool,
            "Read yesterday from data_helth_sleep and summarise it.",
        )
        .await;
        assert_eq!(out.len(), 1, "the typo must be caught");
        let f = &out[0];
        assert!(f["error"].as_str().unwrap().contains("data_helth_sleep"));
        assert!(
            f["suggestion"].as_str().unwrap().contains("data_health_sleep"),
            "and it must say what was meant: {f:?}"
        );
    }

    /// Real tables, and prose that merely rhymes with one, must stay silent —
    /// a check that cries wolf gets ignored, which is worse than no check.
    #[sqlx::test]
    async fn real_tables_and_ordinary_prose_produce_nothing(pool: PgPool) {
        let out = check_prompt_tables(
            &pool,
            "Look at data_health_heart_rate and data_calendar_event. \
             Mention the data pipeline and wiki pages if useful.",
        )
        .await;
        assert!(out.is_empty(), "unexpected findings: {out:?}");
    }
}
