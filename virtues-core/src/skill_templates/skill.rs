//! Skill folders written as `SKILL.md`, in the Agent Skills format.
//!
//! The frontmatter holds the spec's keys (`name`, `description`, `license`,
//! `compatibility`, `allowed-tools`, `metadata`); the Virtues wiring lives
//! under `metadata`, where every value is a string. The body is the prompt.
//! [`parse`] reads one into the catalog's [`Template`], which reconcile, the
//! runner and the scheduler use. The format and every key are described in
//! agents/build/skill-shape.md.
//!
//! Every problem is returned as a sentence, and the loader refuses the folder
//! when there is any. A `metadata` key or a tool name this build does not
//! know is not a problem: a skill written for another runner carries its own
//! (`author`, `version`, `Bash`), so the reader leaves it out and says so in
//! [`Template::notes`].
//!
//! A skill takes one of three paths: code (`run` names a program), a model
//! (the body is the prompt), or code then a model (both). Any of them may
//! have a `gate`, read-only SQL that runs first; no rows means the run stops.
//!
//! A skill has no permissions of its own beyond its tools: code reaches
//! any public host through the box's proxy and reads the whole lake, and a
//! connection entry (`linear__*`) gives a run that connection's tools
//! (`tools/connection.rs`). Decided 2026-10-28. The server's browser is the
//! exception: it holds the owner's sign-ins, so a skill that uses it lists
//! the `websites` it may reach, and the browser reaches only those.

use std::path::Path;

use yaml_rust2::{yaml::Hash, Yaml, YamlLoader};

use super::{SourceRef, Template};
use crate::scheduler::watch::Watch;

/// The spec's top-level keys. Nothing else may appear beside them.
const SPEC_KEYS: &[&str] = &[
    "name",
    "description",
    "license",
    "compatibility",
    "allowed-tools",
    "metadata",
];

/// The Virtues keys under `metadata`.
const METADATA_KEYS: &[&str] = &[
    "invoke", "trigger", "gate", "run", "source", "limit", "model", "models", "enabled", "icon", "color",
    "writes", "secrets", "forked-from", "id", "websites", "settings",
];

/// Shipped skills that re-encrypt stored secrets and so are given the
/// vault key (`VIRTUES_ENCRYPTION_KEY`). A kernel list rather than a key in
/// the file, so no folder can ask for it.
const VAULT_KEY_SKILLS: &[&str] = &["credential-refresh"];

/// What an override file may change in a shipped skill: when it runs, what
/// it may spend, its model, who may start it by hand, its description and its
/// prompt. What it runs and what it may use stay the shipped file's; changing
/// those is a fork.
const OVERRIDE_METADATA: &[&str] = &["trigger", "limit", "model", "invoke"];

/// The most a `view.html` may weigh.
const VIEW_MAX_BYTES: u64 = 48 * 1024;

const COLORS: &[&str] = &["gray", "red", "orange", "yellow", "green", "blue", "purple", "pink"];

/// Spellings the displayed name keeps instead of lowercasing.
const BRAND_SPELLINGS: &[(&str, &str)] = &[
    ("ai", "AI"),
    ("github", "GitHub"),
    ("gmail", "Gmail"),
    ("imessage", "iMessage"),
    ("ios", "iOS"),
    ("macos", "macOS"),
    ("sql", "SQL"),
];

/// Tools every unattended run has whatever `allowed-tools` says: thinking and
/// its own notes are not permissions. A turn `/name` starts has only what is
/// listed, `think` included.
pub(crate) const ALWAYS_ALLOWED_TOOLS: &[&str] = &["think", "update_skill_memory"];

/// The largest per-run spend `limit` may set.
const MAX_DOLLARS_PER_RUN: f64 = 10.0;

/// Read a `SKILL.md` into a template.
///
/// `folder` is the skill's folder on disk and `dir` its path relative to
/// the skill root, which the id comes from. `shipped` is whether the folder
/// is in the shipped root, which only the box can write.
pub(super) fn parse(text: &str, folder: &Path, dir: &str, shipped: bool) -> Result<Template, Vec<String>> {
    let mut errors = Vec::new();
    // What the reader left out, for the loader's log and setup's reply.
    let mut notes = Vec::new();
    let (front, body) = match split_frontmatter(text) {
        Ok(parts) => parts,
        Err(e) => return Err(vec![e]),
    };
    let doc = match YamlLoader::load_from_str(front) {
        Ok(mut docs) if docs.len() == 1 => docs.remove(0),
        Ok(_) => return Err(vec!["The frontmatter must be one YAML document.".into()]),
        Err(e) => return Err(vec![format!("The frontmatter is not valid YAML: {e}.")]),
    };
    let Yaml::Hash(top) = doc else {
        return Err(vec!["The frontmatter must be a map of keys to values.".into()]);
    };

    for key in top.keys() {
        match key.as_str() {
            Some(k) if SPEC_KEYS.contains(&k) => {}
            Some(k) => errors.push(unknown_key(k, "a top-level key", SPEC_KEYS)),
            None => errors.push("Every frontmatter key must be a string.".into()),
        }
    }
    let get = |key: &str| top.get(&Yaml::String(key.into()));
    let string = |key: &str, errors: &mut Vec<String>| -> Option<String> {
        match get(key)? {
            Yaml::String(s) => Some(s.clone()),
            _ => {
                errors.push(format!("`{key}` must be a string."));
                None
            }
        }
    };

    // Spec keys.
    let folder_name = dir.rsplit('/').next().unwrap_or(dir);
    let name = string("name", &mut errors);
    match &name {
        None if get("name").is_none() => errors.push("`name` is required.".into()),
        None => {}
        Some(n) => {
            if let Err(e) = check_name(n) {
                errors.push(e);
            } else if n != folder_name {
                errors.push(format!(
                    "`name` is \"{n}\" but the folder is \"{folder_name}\". They must be the same."
                ));
            }
        }
    }
    let description = string("description", &mut errors);
    match description.as_deref().map(str::trim) {
        None if get("description").is_none() => errors.push("`description` is required.".into()),
        Some("") => errors.push("`description` is empty. Say what the skill does and when to use it.".into()),
        Some(d) if d.chars().count() > 1024 => {
            errors.push("`description` is longer than 1024 characters.".into())
        }
        _ => {}
    }
    if let Some(c) = string("compatibility", &mut errors) {
        if c.chars().count() > 500 {
            errors.push("`compatibility` is longer than 500 characters.".into());
        }
    }
    let _ = string("license", &mut errors);

    let agent = Some(body.trim()).filter(|b| !b.is_empty()).map(str::to_string);
    let has_prompt = agent.is_some();

    let allowed_tools =
        string("allowed-tools", &mut errors).map(|s| check_allowed_tools(&s, shipped, &mut errors, &mut notes));

    // Virtues keys.
    let metadata = match get("metadata") {
        None => Default::default(),
        Some(Yaml::Hash(h)) => {
            let mut out = std::collections::BTreeMap::new();
            for (k, v) in h {
                let Some(k) = k.as_str() else {
                    errors.push("Every `metadata` key must be a string.".into());
                    continue;
                };
                if !METADATA_KEYS.contains(&k) {
                    // One letter or two off a key is a typo, which would
                    // leave the skill without what the author meant.
                    match close_to(k, METADATA_KEYS) {
                        Some(near) => errors.push(format!("`{k}` is not a `metadata` key. Did you mean `{near}`?")),
                        None => notes.push(format!("`metadata.{k}` is not a key this server reads, so it is left out.")),
                    }
                    continue;
                }
                match scalar(v) {
                    Some(s) => {
                        out.insert(k.to_string(), s);
                    }
                    None => errors.push(format!("`metadata.{k}` must be a string.")),
                }
            }
            out
        }
        Some(_) => {
            errors.push("`metadata` must be a map of keys to strings.".into());
            Default::default()
        }
    };
    let meta = |key: &str| metadata.get(key).map(String::as_str);

    let invoke = match meta("invoke") {
        Some(v) => parse_invoke(v, &mut errors),
        None if has_prompt => vec![Invoke::Chat, Invoke::Assistant],
        None => Vec::new(),
    };
    if let Some(n) = name.as_deref().filter(|_| !shipped && invoke.contains(&Invoke::Chat)) {
        if crate::api::chat_mode::RESERVED_CHAT_NAMES.contains(&n) {
            errors.push(format!(
                "`/{n}` already starts a built-in chat mode, so a skill named \"{n}\" cannot use `invoke: chat`. Rename the folder and `name`."
            ));
        }
    }
    if invoke.contains(&Invoke::Chat) && !has_prompt {
        errors.push("`invoke: chat` starts it as a chat turn, but there is no prompt below the frontmatter. Add one, or leave `chat` out.".into());
    }

    let triggers = meta("trigger").map(|v| parse_triggers(v, &mut errors)).unwrap_or_default();
    let (command, run_as_gate) = match meta("run").and_then(|v| parse_run(v, folder, shipped, &mut errors)) {
        Some(Run::Command(argv)) => (Some(argv), None),
        Some(Run::Sql(sql)) => (None, Some(sql)),
        None => (None, None),
    };
    let gate = meta("gate").and_then(|v| check_gate_sql(v, &mut errors));
    // TODO(2026-11-29): remove `run: sql` once release A has rewritten saved
    // skills to `gate:` (agents/record/skill-rename.md, slice 1). Until
    // then a skill saved on a server with `run: sql …` keeps working.
    let run_sql = match (gate, run_as_gate) {
        (Some(_), Some(_)) => {
            errors.push("`gate` and `run: sql` are the same thing. Keep `gate` and remove the SQL from `run`.".into());
            None
        }
        (g, r) => g.or(r),
    };
    if run_sql.as_deref().is_some_and(|s| s.to_ascii_lowercase().contains("new_rows")) && triggers.watch.is_none() {
        errors.push(
            "`gate` reads `new_rows`, which only a data trigger fills. Add one to `trigger`, such as `new data_health_workout`."
                .into(),
        );
    }
    let websites = meta("websites").map(|v| check_websites(v, &mut errors));
    let lists_browse = allowed_tools.as_ref().is_some_and(|t| t.iter().any(|t| t == crate::browse::TOOL));
    if lists_browse && websites.as_ref().is_none_or(|w| w.is_empty()) {
        errors.push(
            "`browse` needs `websites` under `metadata`: the websites its runs may use, such as \
             `websites: example.com`. Use `*` for any public website."
                .into(),
        );
    }
    let source = meta("source").map(str::trim).map(str::to_string);
    if let Some(s) = &source {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            errors.push(format!("`source` \"{s}\" is not a source id, such as `plaid`."));
        }
    }

    if invoke.contains(&Invoke::Assistant) && !has_prompt && command.is_none() && run_sql.is_none() {
        errors.push("`invoke: assistant` lets the assistant start it, but it has no prompt, no `run` and no `gate`, so a run would do nothing.".into());
    }
    if triggers.never && (!has_prompt || command.is_some() || run_sql.is_some() || !invoke.is_empty()) {
        errors.push(
            "`trigger: never` is for a prompt your server reads and nothing runs, so it needs a prompt, `invoke: none`, and no `run` or `gate`."
                .into(),
        );
    }
    let starts_alone =
        triggers.schedule.is_some() || triggers.webhook || triggers.watch.is_some() || !triggers.after.is_empty();
    if starts_alone && !has_prompt && command.is_none() && run_sql.is_none() {
        errors.push("`trigger` starts it, but it has no prompt, no `run` and no `gate`, so a run would do nothing.".into());
    }
    if triggers.webhook && source.is_none() {
        errors.push("A `webhook` trigger needs a `source`, which says whose posts it accepts.".into());
    }

    let mut limits = toml::value::Table::new();
    if let Some(v) = meta("limit") {
        parse_limit(v, &mut limits, &mut errors);
    }
    // A data trigger has an hourly limit unless the file sets one. Rows that
    // come while it waits go to its next run.
    if triggers.watch.is_some() && !limits.contains_key("max_runs_per_hour") {
        limits.insert("max_runs_per_hour".into(), toml::Value::Integer(crate::scheduler::watch::RUNS_PER_HOUR));
    }
    // `lite` is the background model unattended skills ran on before this
    // format, kept so a converted skill does not change what it costs.
    let model = match meta("model").map(str::trim) {
        None | Some("standard") => "standard",
        Some("deep") => "deep",
        Some("lite") => "lite",
        Some(other) => {
            errors.push(format!("`model` is \"{other}\". Use `standard`, `deep` or `lite`."));
            "standard"
        }
    };
    // The slots a program calls inside its own code. `model` is the prompt's
    // slot; this is the program's, and a program that calls a model with no
    // `models` is refused at the call (`virtues_api::client`).
    let models: Vec<String> = meta("models").map(list).unwrap_or_default();
    for m in &models {
        if virtues_registry::models::ModelSlot::from_name(m).is_none() {
            errors.push(format!("`models` has \"{m}\". Use `lite`, `standard`, `deep`, `omni` or `image`."));
        }
    }
    if !models.is_empty() && command.is_none() {
        errors.push("`models` lists the slots a program calls, and there is no program in `run`. A prompt's slot is `model`.".into());
    }
    let enabled = match meta("enabled").map(str::trim) {
        None | Some("true") => true,
        Some("false") => false,
        Some(other) => {
            errors.push(format!("`enabled` is \"{other}\". Use `true` or `false`."));
            true
        }
    };
    if let Some(icon) = meta("icon") {
        let ok = icon
            .strip_prefix("ri:")
            .is_some_and(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        if !ok {
            errors.push(format!("`icon` is \"{icon}\". Use a Remix icon id such as `ri:calendar-line`."));
        }
    }
    // The data streams its code writes, by registry name, for the streams
    // page. Kept until each run's record of what it wrote replaces it.
    let writes: Vec<String> = meta("writes").map(list).unwrap_or_default();
    if !writes.is_empty() {
        let known: Vec<&str> = virtues_registry::registered_record_types().iter().map(|o| o.name).collect();
        for w in &writes {
            if !known.contains(&w.as_str()) {
                errors.push(unknown_key(w, "a data stream", &known));
            }
        }
    }
    // The owner's keys its code needs, set in Settings under Keys.
    let secrets: Vec<String> = meta("secrets").map(list).unwrap_or_default();
    for s in &secrets {
        if !super::valid_secret_name(s) {
            errors.push(format!(
                "`secrets` has \"{s}\". A key name is capitals, digits and underscores, starting with a \
                 capital, and not one the box sets itself."
            ));
        }
    }
    // What a person can set, with types and defaults (`settings.rs`).
    let settings = match meta("settings") {
        Some(text) => super::settings::parse(text).unwrap_or_else(|problems| {
            errors.extend(problems);
            Vec::new()
        }),
        None => Vec::new(),
    };
    // A `{{name}}` with no setting stays as written. Setup refuses one; the
    // reader only notes it, because a merged override with a stale name
    // would otherwise stop the shipped skill from loading.
    for name in agent.as_deref().map(super::settings::placeholders).unwrap_or_default() {
        if !settings.iter().any(|s| s.name == name) {
            notes.push(format!("`{{{{{name}}}}}` in the prompt names no setting, so it stays as written."));
        }
    }
    if let Ok(meta) = folder.join("view.html").metadata() {
        if meta.len() > VIEW_MAX_BYTES {
            errors.push(format!("view.html is {} KB. The limit is 48 KB.", meta.len() / 1024));
        }
    }
    if let Some(w) = triggers.watch.as_ref().filter(|w| w.kind == crate::scheduler::watch::WatchKind::New) {
        if crate::scheduler::watch::data_table(&w.table).is_some_and(|o| writes.iter().any(|x| x == o.name)) {
            errors.push(format!(
                "`new {}` would start it on the rows it writes itself, and each run would start the next. Watch another table.",
                w.table
            ));
        }
    }

    if let Some(color) = meta("color") {
        if !COLORS.contains(&color.trim()) {
            errors.push(format!("`color` is \"{color}\". Use one of: {}.", COLORS.join(", ")));
        }
    }

    let former = former_id(meta("id"), dir, &mut errors);

    if let Some(own) = name.as_deref().filter(|n| triggers.after.iter().any(|s| s == n)) {
        errors.push(format!("`after {own}` would start it when its own run ends, and each run would start the next."));
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let name = name.expect("checked above");

    // The run's triggers. Run now, and the thread for a prompt, are always
    // there; a webhook-only skill starts only from its posts, and a `never`
    // skill has none, so the runner refuses every start.
    let mut trigger_list: Vec<String> = Vec::new();
    if (has_prompt || command.is_some() || run_sql.is_some()) && !(triggers.webhook && triggers.schedule.is_none()) && !triggers.never {
        trigger_list.push("manual".into());
    }
    if has_prompt && !triggers.never {
        trigger_list.push("message".into());
    }
    if invoke.contains(&Invoke::Assistant) {
        trigger_list.push("tool".into());
    }
    if triggers.schedule.is_some() {
        trigger_list.push("cron".into());
    }
    if triggers.webhook {
        trigger_list.push("webhook".into());
    }
    if triggers.watch.is_some() {
        trigger_list.push("data".into());
    }
    if !triggers.after.is_empty() {
        trigger_list.push("after".into());
    }

    let mut config = toml::value::Table::new();
    if !limits.is_empty() {
        config.insert("limits".into(), toml::Value::Table(limits));
    }
    if has_prompt {
        config.insert("model_slot".into(), toml::Value::String(model.into()));
    }
    if let Some(spread) = triggers.spread_minutes {
        config.insert("spread_minutes".into(), toml::Value::Integer(spread.into()));
    }
    if !triggers.after.is_empty() {
        config.insert("after".into(), toml::Value::Array(triggers.after.iter().cloned().map(toml::Value::String).collect()));
    }
    if !models.is_empty() {
        config.insert("models".into(), toml::Value::Array(models.into_iter().map(toml::Value::String).collect()));
    }
    if let Some(list) = websites.filter(|w| !w.is_empty()) {
        config.insert("websites".into(), toml::Value::Array(list.into_iter().map(toml::Value::String).collect()));
    }
    if let Some(tools) = allowed_tools {
        config.insert(
            "allowed_tools".into(),
            toml::Value::Array(tools.into_iter().map(toml::Value::String).collect()),
        );
    }

    Ok(Template {
        id_prefix: Some(id_for_dir(dir)),
        former_id: Some(former),
        name: display_name(&name),
        description: description.map(|d| d.trim().to_string()),
        owner: owner_for(dir, shipped).into(),
        triggers: trigger_list,
        schedule: triggers.schedule,
        default_enabled: enabled,
        condition: None,
        until: triggers.until,
        watch: triggers.watch,
        agent,
        per_credential: source.is_some(),
        source: source.map(|id| SourceRef { id }),
        command,
        run_sql,
        config: (!config.is_empty()).then_some(toml::Value::Table(config)),
        writes,
        needs_vault_key: shipped && VAULT_KEY_SKILLS.contains(&name.as_str()),
        secrets,
        settings,
        // Where a fork came from, `virtues@<version>`, for the source pane.
        forked_from: meta("forked-from").map(|f| f.trim().to_string()),
        invoke_chat: invoke.contains(&Invoke::Chat),
        never_runs: triggers.never,
        icon: meta("icon").map(|i| i.trim().to_string()),
        folder: Some(folder.to_path_buf()),
        files: readable_files(folder),
        dir: dir.to_string(),
        unknown: Default::default(),
        notes,
        override_notes: Vec::new(),
    })
}

/// The spec's folders a prompt reads from when its body asks.
const READABLE_DIRS: &[&str] = &["references", "assets"];

/// How many files [`readable_files`] lists, so a folder full of assets does
/// not fill every turn that loads it.
const MAX_READABLE_FILES: usize = 50;

/// The files under `references/` and `assets/`, as paths relative to the
/// folder, sorted. Hidden files and symlinks are left out, so a listed path
/// always names a file inside the folder.
fn readable_files(folder: &Path) -> Vec<String> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let path = format!("{rel}/{name}");
            if kind.is_dir() && depth < 3 {
                walk(&entry.path(), &path, out, depth + 1);
            } else if kind.is_file() {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    for dir in READABLE_DIRS {
        // A linked `references/` would list whatever it points at.
        let top = folder.join(dir);
        if std::fs::symlink_metadata(&top).is_ok_and(|m| m.is_dir()) {
            walk(&top, dir, &mut out, 1);
        }
    }
    out.truncate(MAX_READABLE_FILES);
    out
}

/// What a writer puts in a `SKILL.md`: the fields setup and the skills move
/// set. [`render`] turns it into the file and [`parse`] reads it back.
#[derive(Debug)]
pub(crate) struct SkillMd {
    pub name: String,
    pub description: String,
    pub allowed_tools: Option<Vec<String>>,
    /// Empty writes no `invoke`, which defaults by whether there is a prompt.
    pub invoke: Vec<String>,
    /// `trigger`'s value: `cron 0 0 7 * * *, webhook`.
    pub trigger: Option<String>,
    /// `gate`'s value: read-only SQL that runs first.
    pub gate: Option<String>,
    /// `run`'s value: a binary or `scripts/…`.
    pub run: Option<String>,
    pub source: Option<String>,
    /// `limit`'s value, as it reads in the file: `$3 per run, 10 minutes`.
    pub limit: Option<String>,
    pub deep: bool,
    /// `model: lite`, which converted unattended skills keep.
    pub lite: bool,
    /// `enabled: false` when false.
    pub enabled: bool,
    pub writes: Vec<String>,
    pub secrets: Vec<String>,
    pub forked_from: Option<String>,
    /// `metadata.id`, when the folder's own id is not the skill's.
    pub id: Option<String>,
    pub icon: Option<String>,
    /// The prompt.
    pub body: String,
}

impl Default for SkillMd {
    fn default() -> Self {
        Self {
            name: String::new(),
            description: String::new(),
            allowed_tools: None,
            invoke: Vec::new(),
            trigger: None,
            gate: None,
            run: None,
            source: None,
            limit: None,
            deep: false,
            lite: false,
            enabled: true,
            writes: Vec::new(),
            secrets: Vec::new(),
            forked_from: None,
            id: None,
            icon: None,
            body: String::new(),
        }
    }
}

/// The file a [`SkillMd`] is. The frontmatter goes through a YAML emitter, so
/// a description with a colon or a quote in it is quoted rather than broken.
pub(crate) fn render(md: &SkillMd) -> Result<String, String> {
    use yaml_rust2::{yaml::Hash, YamlEmitter};
    let s = |v: &str| Yaml::String(v.to_string());
    let mut front = Hash::new();
    front.insert(s("name"), s(&md.name));
    front.insert(s("description"), s(md.description.trim()));
    if let Some(tools) = &md.allowed_tools {
        front.insert(s("allowed-tools"), s(&tools.join(" ")));
    }
    let mut meta = Hash::new();
    if !md.invoke.is_empty() {
        meta.insert(s("invoke"), s(&md.invoke.join(", ")));
    }
    for (key, value) in [("trigger", &md.trigger), ("gate", &md.gate), ("run", &md.run), ("source", &md.source), ("limit", &md.limit)] {
        if let Some(v) = value {
            meta.insert(s(key), s(v));
        }
    }
    if md.deep {
        meta.insert(s("model"), s("deep"));
    } else if md.lite {
        meta.insert(s("model"), s("lite"));
    }
    if !md.enabled {
        meta.insert(s("enabled"), s("false"));
    }
    if !md.writes.is_empty() {
        meta.insert(s("writes"), s(&md.writes.join(", ")));
    }
    if !md.secrets.is_empty() {
        meta.insert(s("secrets"), s(&md.secrets.join(", ")));
    }
    if let Some(f) = &md.forked_from {
        meta.insert(s("forked-from"), s(f));
    }
    if let Some(id) = &md.id {
        meta.insert(s("id"), s(id));
    }
    if let Some(icon) = &md.icon {
        meta.insert(s("icon"), s(icon));
    }
    if !meta.is_empty() {
        front.insert(s("metadata"), Yaml::Hash(meta));
    }
    let mut yaml = String::new();
    YamlEmitter::new(&mut yaml)
        .dump(&Yaml::Hash(front))
        .map_err(|e| format!("could not write the frontmatter: {e}"))?;
    Ok(format!("{yaml}\n---\n{}\n", md.body.trim()))
}

/// `limit`'s value for a `limits` object as the runner reads it
/// (`skill_runner::limits`), or `None` when it sets nothing `limit` says.
pub(crate) fn limit_from_config(limits: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(n) = limits.get("max_llm_cost").and_then(|v| v.as_f64()) {
        parts.push(format!("${n} per run"));
    }
    if let Some(n) = limits.get("max_llm_cost_per_day").and_then(|v| v.as_f64()) {
        parts.push(format!("${n} per day"));
    }
    if let Some(n) = limits.get("max_runs_per_day").or_else(|| limits.get("max_runs")).and_then(|v| v.as_u64()) {
        parts.push(format!("{n} runs per day"));
    }
    if let Some(n) = limits.get("max_runs_per_hour").and_then(|v| v.as_u64()) {
        parts.push(format!("{n} runs per hour"));
    }
    if let Some(n) = limits.get("timeout_s").and_then(|v| v.as_u64()) {
        parts.push(format!("{n} seconds"));
    }
    if let Some(n) = limits.get("max_steps").and_then(|v| v.as_u64()) {
        parts.push(format!("{n} steps"));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// A `SKILL.md` with an edit applied: the fields the PATCH path sends
/// (`scheduler::skills::update_skill`), written into the frontmatter and
/// the body, so reconcile reads the edit back instead of reverting it.
///
/// - `agent` is the body; null empties it.
/// - `schedule` replaces `trigger`'s time entry with `cron <expr>`; null
///   removes it. A `webhook` entry stays. A `never` skill refuses one.
/// - `enabled` is `metadata.enabled`.
/// - `triggers`: `tool` is `invoke`'s `assistant`; `manual` and `message`
///   need no key; `cron` follows `schedule`; `webhook` is kept as it is.
/// - `config`: `limits` and `model_slot` become `limit` and `model`. Its
///   other keys live in the row only.
/// - `memory` lives in the row only.
///
/// `name` is the folder's and cannot change here; `condition` is now SQL in
/// `gate`. Both are refused with a sentence.
pub(crate) fn apply_patch(text: &str, patch: &serde_json::Map<String, serde_json::Value>) -> Result<String, String> {
    let (top, mut meta, mut body) = parts(text)?;
    let key = |k: &str| Yaml::String(k.to_string());
    let text_of = |h: &Hash, k: &str| h.get(&key(k)).and_then(scalar).unwrap_or_default();

    for (field, value) in patch {
        match field.as_str() {
            "name" => return Err("A skill written as SKILL.md is named by its folder, so its name cannot change here.".into()),
            "condition" if !value.is_null() => {
                return Err("A condition is now SQL in `gate`: set `gate: select 1 where (…)` in its SKILL.md.".into())
            }
            "condition" => {}
            "agent" => body = value.as_str().unwrap_or_default().trim().to_string(),
            "schedule" => {
                let entries = trigger_entries(&text_of(&meta, "trigger"));
                if entries.iter().any(|t| t == NEVER) {
                    if value.as_str().is_some_and(|c| !c.trim().is_empty()) {
                        return Err("Nothing runs this skill, so it takes no schedule. Your server reads its text when it needs it.".into());
                    }
                    continue;
                }
                let mut kept: Vec<String> = entries
                    .iter()
                    .filter(|t| *t == "webhook" || is_watch_entry(t) || after_entry(t).is_some())
                    .cloned()
                    .collect();
                if let Some(cron) = value.as_str().filter(|c| !c.trim().is_empty()) {
                    // The same times keep the file's own words, so a window
                    // (`every day between …`) keeps its spread.
                    let same = entries.iter().find(|t| {
                        let words: Vec<&str> = t.split_whitespace().collect();
                        parse_time_trigger(&words).is_ok_and(|(c, _, _)| c == cron.trim())
                    });
                    kept.insert(0, same.cloned().unwrap_or_else(|| format!("cron {}", cron.trim())));
                }
                if kept.is_empty() {
                    meta.remove(&key("trigger"));
                } else {
                    meta.insert(key("trigger"), Yaml::String(kept.join(", ")));
                }
            }
            "triggers" => {
                let wanted: Vec<&str> = value.as_array().map(|a| a.iter().filter_map(|t| t.as_str()).collect()).unwrap_or_default();
                let mut invoke: Vec<String> = list(&text_of(&meta, "invoke")).into_iter().filter(|i| i == "chat").collect();
                if wanted.contains(&"tool") {
                    invoke.push("assistant".into());
                }
                meta.insert(key("invoke"), Yaml::String(if invoke.is_empty() { "none".into() } else { invoke.join(", ") }));
            }
            "config" => {
                // What the file says about spending and the model. The rest of
                // a row's config is the box's, and what a skill may use is
                // `allowed-tools`, changed in the file itself.
                if let Some(other) = value.as_object().and_then(|c| c.keys().find(|k| !["limits", "model_slot"].contains(&k.as_str()))) {
                    return Err(format!("`config.{other}` cannot be edited; only `limits` and `model_slot` can."));
                }
                if let Some(limits) = value.get("limits").and_then(|l| l.as_object()) {
                    match limit_from_config(limits) {
                        Some(l) => meta.insert(key("limit"), Yaml::String(l)),
                        None => meta.remove(&key("limit")),
                    };
                }
                match value.get("model_slot").and_then(|m| m.as_str()) {
                    Some(slot @ ("deep" | "lite")) => {
                        meta.insert(key("model"), Yaml::String(slot.into()));
                    }
                    Some(_) => {
                        meta.remove(&key("model"));
                    }
                    None => {}
                }
            }
            other => return Err(format!("`{other}` cannot be edited in a SKILL.md.")),
        }
    }
    render_parts(top, meta, &body)
}

/// The keys setup writes, by the file's own names: the spec's
/// `description` and `allowed-tools`, `prompt` for the body, and the rest
/// under `metadata`.
pub(crate) const SETUP_KEYS: &[&str] = &["description", "allowed-tools", "prompt", "trigger", "gate", "invoke", "limit", "model", "settings"];

/// A `SKILL.md` with each of `keys` set to its value, or removed when the
/// value is `None`; every other key is left as it was.
pub(crate) fn with_keys(text: &str, keys: &[(&str, Option<String>)]) -> Result<String, String> {
    let (mut top, mut meta, mut body) = parts(text)?;
    for (key, value) in keys {
        let k = Yaml::String((*key).to_string());
        match *key {
            "prompt" => body = value.clone().unwrap_or_default(),
            "description" | "allowed-tools" => match value {
                Some(v) => {
                    top.insert(k, Yaml::String(v.clone()));
                }
                None => {
                    top.remove(&k);
                }
            },
            // `run` only to remove a `run: sql` that moved to `gate`.
            "trigger" | "gate" | "run" | "invoke" | "limit" | "model" | "settings" => match value {
                Some(v) => {
                    meta.insert(k, Yaml::String(v.clone()));
                }
                None => {
                    meta.remove(&k);
                }
            },
            other => return Err(format!("`{other}` is not a key setup writes")),
        }
    }
    render_parts(top, meta, &body)
}

/// The `metadata` keys a `SKILL.md` sets.
pub(crate) fn metadata_keys(text: &str) -> Result<Vec<String>, String> {
    let (_, meta, _) = parts(text)?;
    Ok(meta.keys().filter_map(|k| k.as_str().map(String::from)).collect())
}

/// The value of `key` (one of [`SETUP_KEYS`]) in a `SKILL.md`, if it has one.
pub(crate) fn key_value(text: &str, key: &str) -> Option<String> {
    let (top, meta, body) = parts(text).ok()?;
    match key {
        "prompt" => Some(body).filter(|b| !b.trim().is_empty()),
        "description" | "allowed-tools" => top.get(&Yaml::String(key.into())).and_then(scalar),
        _ => meta.get(&Yaml::String(key.into())).and_then(scalar),
    }
}

/// A file's frontmatter without `metadata`, its `metadata`, and its body.
fn parts(text: &str) -> Result<(Hash, Hash, String), String> {
    let (front, body) = split_frontmatter(text)?;
    let doc = YamlLoader::load_from_str(front)
        .map_err(|e| format!("its frontmatter is not valid YAML: {e}"))?
        .into_iter()
        .next()
        .ok_or("its frontmatter is empty")?;
    let Yaml::Hash(mut top) = doc else { return Err("its frontmatter is not a map".into()) };
    let meta = match top.remove(&Yaml::String("metadata".into())) {
        Some(Yaml::Hash(h)) => h,
        _ => Default::default(),
    };
    Ok((top, meta, body.trim().to_string()))
}

/// The file [`parts`] came from.
fn render_parts(mut top: Hash, meta: Hash, body: &str) -> Result<String, String> {
    use yaml_rust2::YamlEmitter;
    if !meta.is_empty() {
        top.insert(Yaml::String("metadata".into()), Yaml::Hash(meta));
    }
    let mut yaml = String::new();
    YamlEmitter::new(&mut yaml)
        .dump(&Yaml::Hash(top))
        .map_err(|e| format!("could not write the frontmatter: {e}"))?;
    Ok(format!("{yaml}\n---\n{}\n", body.trim()))
}

/// A shipped skill's file with its override laid on top: the override's
/// The shipped file with what applies of the override `over` laid on it, and
/// one sentence for each part of `over` that cannot apply, for the skill's
/// page.
///
/// `description`, its [`OVERRIDE_METADATA`] keys (an empty value removes the
/// key) and its prompt, when it has one, replace the shipped ones. Any other
/// key is left out, so an override cannot change what a shipped skill runs
/// or may use. A part that cannot apply drops only itself: the person's
/// other changes still apply. An override that cannot be read at all
/// applies nothing. `Err` only when the shipped file cannot be read.
pub(crate) fn overlay(shipped: &str, over: &str) -> Result<(String, Vec<String>), String> {
    let (mut top, mut meta, mut body) = parts(shipped)?;
    let mut dropped = Vec::new();
    let (o_top, o_meta, o_body) = match parts(over) {
        Ok(p) => p,
        Err(why) => {
            dropped.push(format!("Your changes to this skill could not be read, because {why}. It runs as it ships."));
            return Ok((render_parts(top, meta, &body)?, dropped));
        }
    };
    for (k, v) in o_top {
        match k.as_str() {
            Some("description") => {
                top.insert(k, v);
            }
            other => dropped.push(format!(
                "Your change to `{}` was left out, because a built-in skill's `{0}` cannot change. Fork the skill to change it.",
                other.unwrap_or("?")
            )),
        }
    }
    for (k, v) in o_meta {
        let name = k.as_str().unwrap_or("?").to_string();
        if !OVERRIDE_METADATA.contains(&name.as_str()) {
            dropped.push(format!(
                "Your change to `metadata.{name}` was left out, because a built-in skill's `{name}` cannot change. Fork the skill to change it."
            ));
            continue;
        }
        if scalar(&v).is_some_and(|s| s.trim().is_empty()) {
            meta.remove(&k);
        } else {
            meta.insert(k, v);
        }
    }
    if !o_body.is_empty() {
        body = o_body;
    }
    Ok((render_parts(top, meta, &body)?, dropped))
}

/// [`overlay`], and then the parts the reader refuses dropped too: when the
/// merged file does not load, the override's parts are laid on one at a
/// time, and a part whose file does not load is left out with the reader's
/// reason. Without this, one bad value would stop the shipped skill from
/// loading at all.
pub(crate) fn overlay_checked(
    shipped: &str,
    over: &str,
    folder: &Path,
    dir: &str,
) -> Result<(String, Vec<String>), String> {
    let (merged, mut dropped) = overlay(shipped, over)?;
    let loads = |text: &str| parse(text, folder, dir, true);
    if loads(&merged).is_ok() || loads(shipped).is_err() {
        // A shipped file that does not load is not the override's doing;
        // the loader reports it.
        return Ok((merged, dropped));
    }
    let (o_top, o_meta, o_body) = parts(over)?;
    let mut singles: Vec<(String, String)> = Vec::new();
    for (k, v) in o_top.into_iter().filter(|(k, _)| k.as_str() == Some("description")) {
        let mut top = Hash::new();
        top.insert(k, v);
        singles.push(("description".into(), render_parts(top, Hash::new(), "")?));
    }
    for (k, v) in o_meta.into_iter().filter(|(k, _)| k.as_str().is_some_and(|n| OVERRIDE_METADATA.contains(&n))) {
        let name = format!("metadata.{}", k.as_str().unwrap_or("?"));
        let mut meta = Hash::new();
        meta.insert(k, v);
        singles.push((name, render_parts(Hash::new(), meta, "")?));
    }
    if !o_body.is_empty() {
        singles.push(("the prompt".into(), render_parts(Hash::new(), Hash::new(), &o_body)?));
    }
    let mut text = shipped.to_string();
    for (what, single) in singles {
        let (next, _) = overlay(&text, &single)?;
        match loads(&next) {
            Ok(_) => text = next,
            Err(problems) => {
                let what = if what == "the prompt" { what } else { format!("`{what}`") };
                dropped.push(format!("Your change to {what} was left out: {}", problems.join(" ")));
            }
        }
    }
    Ok((text, dropped))
}

/// Whether two `trigger` values start a skill at the same times: an edit
/// writes `cron …` where the file may say `every day at 07:00`.
fn same_trigger(a: Option<&Yaml>, b: Option<&Yaml>) -> bool {
    let read = |v: Option<&Yaml>| parse_triggers(&v.and_then(scalar).unwrap_or_default(), &mut Vec::new());
    read(a) == read(b)
}

/// The override that turns `shipped` into `edited`, holding only what
/// differs, or `None` when they do not differ. A difference an override
/// cannot hold is refused with what to do instead.
pub(crate) fn override_between(shipped: &str, edited: &str) -> Result<Option<String>, String> {
    let (top, meta, body) = parts(shipped)?;
    let (e_top, e_meta, e_body) = parts(edited)?;
    let description = Yaml::String("description".into());
    let mut o_top = Hash::new();
    for (k, v) in &e_top {
        if top.get(k) != Some(v) {
            if *k != description {
                return Err(format!("`{}` of a shipped skill cannot change; fork it to change that", k.as_str().unwrap_or("?")));
            }
            o_top.insert(k.clone(), v.clone());
        }
    }
    let mut o_meta = Hash::new();
    for k in meta.keys().chain(e_meta.keys()) {
        let (was, now) = (meta.get(k), e_meta.get(k));
        if was == now || o_meta.contains_key(k) || (k.as_str() == Some("trigger") && same_trigger(was, now)) {
            continue;
        }
        let name = k.as_str().unwrap_or("?");
        if !OVERRIDE_METADATA.contains(&name) {
            return Err(format!("`metadata.{name}` of a shipped skill cannot change; fork it to change that"));
        }
        o_meta.insert(k.clone(), now.cloned().unwrap_or_else(|| Yaml::String(String::new())));
    }
    let o_body = if e_body != body { e_body } else { String::new() };
    if o_top.is_empty() && o_meta.is_empty() && o_body.is_empty() {
        return Ok(None);
    }
    render_parts(o_top, o_meta, &o_body).map(Some)
}

/// A `SKILL.md` with `metadata.<key>` set to `value`, everything else as it
/// was. A fork stamps where it came from this way.
pub(crate) fn with_metadata(text: &str, key: &str, value: &str) -> Result<String, String> {
    let (top, mut meta, body) = parts(text)?;
    meta.insert(Yaml::String(key.to_string()), Yaml::String(value.to_string()));
    render_parts(top, meta, &body)
}

/// A comma-separated `metadata` value as its entries.
fn list(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in value.split(',').map(str::trim).filter(|v| !v.is_empty()) {
        if !out.iter().any(|o| o == v) {
            out.push(v.to_string());
        }
    }
    out
}

/// The id a folder gets: the skill's name, which is the folder's own name
/// (`google-gmail-sync`, `user/water-log` is `water-log`). Two folders with
/// one name cannot both load, and the shipped one is kept
/// (`load_catalog`).
pub(super) fn id_for_dir(dir: &str) -> String {
    dir.rsplit('/').next().unwrap_or(dir).to_string()
}

/// The id a folder had before ids were skill names: `applet_` and the folder
/// path, `/` as `__` and `-` as `_`. Rows, devices and pages may still hold
/// it, and `former_ids` moves the rows onto [`id_for_dir`].
pub(super) fn former_id_for_dir(dir: &str) -> String {
    format!("applet_{}", dir.replace('/', "__").replace('-', "_"))
}

/// The former id `metadata.id` pins, or the folder's own. A folder converted
/// from a `manifest.toml` had an id that kept hyphens (an import's folder,
/// `github-com-…`), and the converter pins it so its rows can be found and
/// moved. A pin may differ from the folder's former id only in hyphens and
/// underscores, so no folder can claim another skill's rows.
fn former_id(pin: Option<&str>, dir: &str, errors: &mut Vec<String>) -> String {
    let own = former_id_for_dir(dir);
    match pin.map(str::trim) {
        None => own,
        Some(pin) if pin.replace('-', "_") == own => pin.to_string(),
        Some(pin) => {
            errors.push(format!(
                "`metadata.id` \"{pin}\" is not this folder's. It may differ from {own} only in hyphens and underscores."
            ));
            own
        }
    }
}

/// Who the row belongs to, from where the folder is. A manifest's own
/// `owner` is not used: anyone who can write the folder could set it.
fn owner_for(dir: &str, shipped: bool) -> &'static str {
    if shipped {
        "system"
    } else if dir.starts_with("user/") {
        "ai"
    } else {
        "user"
    }
}

/// `weekly-review` is shown as "Weekly review".
fn display_name(name: &str) -> String {
    let words: Vec<String> = name
        .split('-')
        .enumerate()
        .map(|(i, w)| match BRAND_SPELLINGS.iter().find(|(k, _)| *k == w) {
            // A brand keeps its spelling even first: "iOS battery check".
            Some((_, brand)) => brand.to_string(),
            None if i == 0 => {
                let mut chars = w.chars();
                chars.next().map_or_else(String::new, |c| c.to_ascii_uppercase().to_string() + chars.as_str())
            }
            None => w.to_string(),
        })
        .collect();
    words.join(" ")
}

/// The frontmatter between the opening and closing `---` lines, and the body.
pub(super) fn split_frontmatter(text: &str) -> Result<(&str, &str), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let missing = || "SKILL.md must start with frontmatter between two `---` lines.".to_string();
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
        .ok_or_else(missing)?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return Ok((&rest[..offset], &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    Err(missing())
}

/// A YAML scalar as the string the spec says it is. An unquoted `true` or
/// `5` is still the string "true" or "5".
fn scalar(v: &Yaml) -> Option<String> {
    match v {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A known name one or two edits from `key`, which makes `key` a typo of it.
fn close_to<'a>(key: &str, known: &[&'a str]) -> Option<&'a str> {
    known
        .iter()
        .map(|k| (crate::tools::skill_setup::levenshtein(key, k), *k))
        .min()
        .filter(|(d, _)| *d <= 2)
        .map(|(_, k)| k)
}

fn unknown_key(key: &str, what: &str, known: &[&str]) -> String {
    let closest = known
        .iter()
        .map(|k| (crate::tools::skill_setup::levenshtein(key, k), *k))
        .min()
        .filter(|(d, _)| *d <= 3);
    match closest {
        Some((_, k)) => format!("`{key}` is not {what}. Did you mean `{k}`?"),
        None => format!("`{key}` is not {what}. Use one of: {}.", known.join(", ")),
    }
}

/// The spec's rule for `name`: 1–64 lowercase letters, digits and single
/// hyphens, not starting or ending with a hyphen.
fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--");
    if ok {
        Ok(())
    } else {
        Err(format!(
            "`name` \"{name}\" must be 1 to 64 lowercase letters, digits and single hyphens, \
             not starting or ending with a hyphen."
        ))
    }
}

/// Tools no skill may list: `send_imessage` sends as the owner.
const NEVER_LISTED: &[&str] = &["send_imessage"];

/// Tools only a shipped skill may list: `dispatch_subagents`, the worker
/// fan-out `deep-research` runs on, which no skill could reach before these
/// were skills, `add_note`, which writes a note
/// as the owner's (`crate::tools::notes`), `answer_in_chat`, which writes
/// a question into a chat as theirs (`crate::tools::answers`), and
/// `suggest_task` and `tell_skill`, which offer a task with no project and
/// start one of the owner's own skills (`crate::tools::heard`). The shipped root is written
/// only by the installer, and a folder elsewhere with the same name is read
/// as unshipped, so it is refused.
const SHIPPED_ONLY: &[&str] =
    &["dispatch_subagents", "add_note", "answer_in_chat", "suggest_task", "tell_skill"];

/// The tool ids a skill may list: what ordinary chat offers, for a turn
/// `/name` starts, and what an unattended run can be given. An unattended
/// run is offered only the tools on both its list and the run allowlist
/// (`tools::get_tools_for_skill`).
fn listable_tools() -> Vec<String> {
    let mut out: Vec<String> = crate::api::chat_skills::chat_tool_ids();
    out.extend(crate::tools::skill_run_tool_ids().iter().map(|t| t.to_string()));
    // Held to the skill's `websites` (`check_websites`).
    out.push(crate::browse::TOOL.to_string());
    out.retain(|t| !NEVER_LISTED.contains(&t.as_str()));
    out.sort();
    out.dedup();
    out
}

/// A skill's `websites`: names separated by spaces or commas, each covering
/// its subdomains, or `*` for any public website
/// (`egress::policy::check_website`). The server's browser reaches only these
/// while the skill's run uses it.
fn check_websites(list: &str, errors: &mut Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in list.split(|c: char| c.is_whitespace() || c == ',').filter(|e| !e.is_empty()) {
        match crate::egress::policy::check_website(entry) {
            Ok(w) if !out.contains(&w) => out.push(w),
            Ok(_) => {}
            Err(why) => errors.push(format!("{why} List website names, such as `example.com`, or `*`.")),
        }
    }
    if out.is_empty() {
        errors.push("`websites` is empty. List website names, such as `example.com`, or `*`.".into());
    }
    out
}

/// The tool ids a skill asked for, checked against [`listable_tools`].
fn check_allowed_tools(list: &str, shipped: bool, errors: &mut Vec<String>, notes: &mut Vec<String>) -> Vec<String> {
    let mut available = listable_tools();
    if shipped {
        available.extend(SHIPPED_ONLY.iter().map(|t| t.to_string()));
    }
    let known: Vec<String> = virtues_registry::tools::default_tools().into_iter().map(|t| t.id).collect();
    let mut out = Vec::new();
    for entry in list.split_whitespace() {
        if entry.starts_with("net(") || entry == "lake" {
            // Kept from 2026-10-27 to 10-28, when hosts and the lake were
            // grants: say what replaced them rather than "not a tool".
            errors.push(format!(
                "`{entry}` is gone: a skill's code reaches any public host and reads the whole lake. Remove it."
            ));
        } else if crate::tools::connection::split(entry).is_some() {
            // A connection's tools, `linear__*` or `linear__save_comment`,
            // kept in the list as written.
            if crate::tools::connection::skill_entry(entry).is_none() {
                errors.push(format!(
                    "`{entry}` must name a connection's tool, such as `linear__save_comment`, or all of them, such as `linear__*`."
                ));
            } else if !out.iter().any(|t| t == entry) {
                out.push(entry.to_string());
            }
        } else if entry == "think" {
            // A run always has it; listed, a turn `/name` starts gets it too.
            if !out.iter().any(|t| t == entry) {
                out.push(entry.to_string());
            }
        } else if ALWAYS_ALLOWED_TOOLS.contains(&entry) {
            // Always given; listing it changes nothing.
        } else if available.iter().any(|t| t == entry) {
            if !out.iter().any(|t| t == entry) {
                out.push(entry.to_string());
            }
        } else if known.iter().any(|k| k == entry) {
            errors.push(format!("`{entry}` is not available to a skill."));
        } else {
            let names: Vec<&str> = available.iter().map(String::as_str).collect();
            match close_to(entry, &names) {
                Some(near) => errors.push(format!("`{entry}` is not a tool a skill can use. Did you mean `{near}`?")),
                None => notes.push(format!("`{entry}` in `allowed-tools` is not a tool on this server, so it is left out.")),
            }
        }
    }
    out
}

#[derive(Debug, PartialEq)]
enum Invoke {
    Chat,
    Assistant,
}

fn parse_invoke(value: &str, errors: &mut Vec<String>) -> Vec<Invoke> {
    if value.trim() == "none" {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in value.split(',').map(str::trim) {
        match part {
            "chat" => out.push(Invoke::Chat),
            "assistant" => out.push(Invoke::Assistant),
            other => errors.push(format!(
                "`invoke` has \"{other}\". Use `chat`, `assistant`, both separated by a comma, or `none`."
            )),
        }
    }
    out
}

#[derive(Debug, Default)]
#[derive(PartialEq)]
struct Triggers {
    /// A six-field cron in the box's timezone.
    schedule: Option<String>,
    /// Minutes after each scheduled time within which a run starts, at a
    /// random moment: `every day between 07:00 and 10:00` is `0 0 7 * * *`
    /// with 180.
    spread_minutes: Option<u32>,
    /// Archive after a successful run: `once`, or a date check in SQL.
    until: Option<String>,
    webhook: bool,
    /// `new <table>`, `N minutes before <table>` or `N minutes after <table> ends`.
    watch: Option<Watch>,
    /// `after <skill>`: the skills whose finished runs start this one.
    after: Vec<String>,
    /// `never`: nothing starts it, by hand or otherwise. Its prompt is text
    /// another part of the server reads, such as how the assistant talks.
    never: bool,
}

/// `trigger`'s entries. A comma separates two entries, except inside a
/// `cron` entry, whose fields may hold lists (`0 0 10,22 * * 1,3`): a piece
/// joins the `cron` entry before it while that entry lacks its six fields,
/// or when the piece is a bare continuation of its last field. Every other
/// entry has a space in it, or is `webhook`.
fn trigger_entries(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in value.split(',') {
        if let Some(last) = out.last_mut() {
            let cron = last.starts_with("cron ");
            let bare = !piece.trim().is_empty() && !piece.trim().contains(char::is_whitespace) && piece.trim() != "webhook";
            if cron && (last.split_whitespace().count() < 7 || bare) {
                last.push(',');
                last.push_str(piece.trim());
                continue;
            }
        }
        let piece = piece.trim();
        if !piece.is_empty() {
            out.push(piece.to_string());
        }
    }
    out
}

fn parse_triggers(value: &str, errors: &mut Vec<String>) -> Triggers {
    let mut out = Triggers::default();
    let entries = trigger_entries(value);
    if entries.iter().any(|e| e == NEVER) {
        if entries.len() > 1 {
            errors.push("`trigger: never` means nothing starts the skill, so it takes no other entry.".into());
        }
        out.never = true;
        return out;
    }
    for part in entries.iter().map(String::as_str) {
        if part == "webhook" {
            out.webhook = true;
            continue;
        }
        if let Some(skill) = after_entry(part) {
            let named = !skill.is_empty() && skill.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if !named {
                errors.push(format!("\"{part}\": `after` takes a skill's name, such as `after ios-ingest`."));
            } else if !out.after.iter().any(|s| s == skill) {
                out.after.push(skill.to_string());
            }
            continue;
        }
        if is_watch_entry(part) {
            match (parse_watch(part), out.watch.as_mut()) {
                (Ok(w), None) => out.watch = Some(w),
                // The same moment in another table: one watch on both.
                (Ok(w), Some(have))
                    if have.kind == w.kind && have.minutes == w.minutes && have.kind != crate::scheduler::watch::WatchKind::New =>
                {
                    if !have.tables().any(|t| t == w.table) {
                        have.label = format!("{} and {}", have.label, w.label);
                        have.also.push(w.table);
                    }
                }
                (Ok(_), Some(_)) => errors.push(
                    "`trigger` has more than one data trigger. A skill has one, or watches several tables the same way: \
                     `1 hour after data_message_session ends, 1 hour after data_email_session ends`. `new` watches one table."
                        .into(),
                ),
                (Err(e), _) => errors.push(format!("\"{part}\": {e}")),
            }
            continue;
        }
        let words: Vec<&str> = part.split_whitespace().collect();
        match parse_time_trigger(&words) {
            Ok((cron, until, spread)) => {
                if out.schedule.is_some() {
                    errors.push("`trigger` has more than one schedule. A skill has one.".into());
                    continue;
                }
                out.schedule = Some(cron);
                out.until = until;
                out.spread_minutes = spread;
            }
            Err(e) => errors.push(format!("\"{part}\": {e}")),
        }
    }
    out
}

/// The `trigger` entry for a skill nothing starts.
const NEVER: &str = "never";

/// The data trigger in a `trigger` value, when it has one that reads.
pub(crate) fn watch_in(trigger: &str) -> Option<Watch> {
    parse_triggers(trigger, &mut Vec::new()).watch
}

/// The skill an `after <skill>` entry names: this skill starts when a run of
/// that one ends having processed something. `15 minutes after <table> ends`
/// is a data trigger and has more words.
fn after_entry(entry: &str) -> Option<&str> {
    match entry.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["after", skill] => Some(skill),
        _ => None,
    }
}

/// Whether a `trigger` entry has a data trigger's shape: `new …`,
/// `… before …` or `… ends`.
fn is_watch_entry(entry: &str) -> bool {
    let words: Vec<&str> = entry.split_whitespace().collect();
    words.first() == Some(&"new") || words.contains(&"before") || words.last() == Some(&"ends")
}

const WATCH_HELP: &str = "Use `new <table>`, `30 minutes before <table>` or `15 minutes after <table> ends`, \
                          with a data table such as `data_calendar_event`.";

/// One data trigger. The table is a `data_*` table the registry knows and
/// the assistant may read; `after … ends` needs one whose rows have an end.
fn parse_watch(entry: &str) -> Result<Watch, String> {
    use crate::scheduler::watch::{data_table, WatchKind};
    let words: Vec<&str> = entry.split_whitespace().collect();
    let (kind, offset, table) = match words.as_slice() {
        ["new", table] => (WatchKind::New, None, *table),
        [n, unit, "before", table] => (WatchKind::Before, Some((*n, *unit)), *table),
        [n, unit, "after", table, "ends"] => (WatchKind::AfterEnd, Some((*n, *unit)), *table),
        _ => return Err(WATCH_HELP.into()),
    };
    let minutes = match offset {
        None => 0,
        Some((n, unit)) => {
            let per = match unit {
                "minute" | "minutes" => 1,
                "hour" | "hours" => 60,
                _ => return Err(WATCH_HELP.into()),
            };
            n.parse::<i64>()
                .ok()
                .map(|n| n * per)
                .filter(|m| (1..=24 * 60).contains(m))
                .ok_or_else(|| format!("`{n} {unit}` must be between 1 minute and 24 hours."))?
        }
    };
    let Some(o) = data_table(table) else {
        let known: Vec<&str> = virtues_registry::registered_record_types()
            .iter()
            .filter(|o| o.table_name.starts_with("data_"))
            .map(|o| o.table_name)
            .collect();
        return Err(unknown_key(table, "a data table", &known));
    };
    if kind == WatchKind::AfterEnd && o.end_timestamp_column.is_none() {
        return Err(format!("`{table}` rows have no end. Use `new {table}` or `30 minutes before {table}`."));
    }
    Ok(Watch { table: o.table_name.to_string(), kind, minutes, label: o.display_name.to_lowercase(), also: Vec::new() })
}

const TIME_HELP: &str = "Use a schedule such as `every day at 07:00`, `every monday at 09:00`, \
                         `every day between 07:00 and 10:00`, `every 15 minutes`, \
                         `on 2026-11-02 at 09:00`, or `cron` and six fields.";

/// One time trigger as a six-field cron, the `until` it implies, and the
/// minutes its runs are spread over (`every day between …`).
fn parse_time_trigger(words: &[&str]) -> Result<(String, Option<String>, Option<u32>), String> {
    // `cron` takes the rest verbatim.
    if words.first() == Some(&"cron") {
        let expr = words[1..].join(" ");
        if words.len() != 7 || crate::scheduler::slots::parse(&expr).is_none() {
            return Err(format!("`cron {expr}` is not a six-field cron (seconds first)."));
        }
        return Ok((expr, None, None));
    }

    if words.first() == Some(&"on") {
        // on YYYY-MM-DD at HH:MM
        let [_, date, "at", time] = words else {
            return Err(TIME_HELP.into());
        };
        let date = parse_date(date)?;
        let (h, m) = parse_clock(time)?;
        use chrono::Datelike;
        return Ok((format!("0 {m} {h} {} {} *", date.day(), date.month()), Some("once".into()), None));
    }

    if words.first() != Some(&"every") {
        return Err(TIME_HELP.into());
    }
    let (schedule, until) = match words.iter().position(|w| *w == "until") {
        Some(i) => {
            let [date] = &words[i + 1..] else {
                return Err("`until` takes one date, such as `until 2026-12-01`.".into());
            };
            let date = parse_date(date)?;
            (&words[1..i], Some(format!("current_date >= date '{date}'")))
        }
        None => (&words[1..], None),
    };

    if let ["day", "between", rest @ ..] = schedule {
        let (cron, spread) = parse_windows(rest)?;
        return Ok((cron, until, Some(spread)));
    }

    let cron = match schedule {
        ["minute"] => "0 * * * * *".to_string(),
        ["hour"] => "0 0 * * * *".to_string(),
        [n, "minutes"] => format!("0 */{} * * * *", parse_step(n, 59)?),
        [n, "hours"] => format!("0 0 */{} * * *", parse_step(n, 23)?),
        ["day", "at", t] => {
            let (h, m) = parse_clock(t)?;
            format!("0 {m} {h} * * *")
        }
        ["weekday", "at", t] => {
            let (h, m) = parse_clock(t)?;
            format!("0 {m} {h} * * 1-5")
        }
        ["month", "on", "day", d, "at", t] => {
            let day: u32 = d
                .parse()
                .ok()
                .filter(|d| (1..=31).contains(d))
                .ok_or_else(|| format!("\"{d}\" is not a day of the month."))?;
            let (h, m) = parse_clock(t)?;
            format!("0 {m} {h} {day} * *")
        }
        [.., "at", t] => {
            // every monday and thursday at 09:00
            let days = &schedule[..schedule.len() - 2];
            let mut numbers = Vec::new();
            for (i, w) in days.iter().enumerate() {
                if i % 2 == 1 {
                    if *w != "and" {
                        return Err(TIME_HELP.into());
                    }
                    continue;
                }
                numbers.push(weekday_number(w).ok_or_else(|| TIME_HELP.to_string())?);
            }
            if numbers.is_empty() || days.len() % 2 == 0 {
                return Err(TIME_HELP.into());
            }
            let (h, m) = parse_clock(t)?;
            let list: Vec<String> = numbers.iter().map(u32::to_string).collect();
            format!("0 {m} {h} * * {}", list.join(","))
        }
        _ => return Err(TIME_HELP.into()),
    };
    Ok((cron, until, None))
}

const WINDOW_HELP: &str = "Write daily windows as `every day between 07:00 and 10:00`, and more \
                           as `… and between 20:00 and 23:00`.";

/// `07:00 and 10:00 and between 20:00 and 23:00`: daily windows as a cron
/// at each window's start and the minutes a run is spread over. One cron
/// carries one spread, so the windows must be the same length and start on
/// the same minute of the hour. They must not overlap, counting the next
/// day's first window.
fn parse_windows(words: &[&str]) -> Result<(String, u32), String> {
    let mut windows: Vec<(u32, u32)> = Vec::new();
    let mut rest = words;
    loop {
        let [from, "and", to, tail @ ..] = rest else {
            return Err(WINDOW_HELP.into());
        };
        let (h, m) = parse_clock(from)?;
        // A window may end at midnight.
        let end = if *to == "24:00" { 24 * 60 } else { parse_clock(to).map(|(h, m)| h * 60 + m)? };
        let start = h * 60 + m;
        if end <= start {
            return Err(format!("The window {from} to {to} must end after it starts, on the same day."));
        }
        windows.push((start, end));
        match tail {
            [] => break,
            ["and", "between", more @ ..] => rest = more,
            _ => return Err(WINDOW_HELP.into()),
        }
    }
    let (first_start, first_end) = windows[0];
    let length = first_end - first_start;
    for pair in windows.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err("The windows must not overlap, and must be in order through the day.".into());
        }
    }
    if windows.last().is_some_and(|w| w.1 > first_start + 24 * 60) {
        return Err("The windows must not overlap, and must be in order through the day.".into());
    }
    if windows.iter().any(|(s, e)| e - s != length || s % 60 != first_start % 60) {
        return Err("Windows in one trigger must be the same length and start on the same minute, \
                    such as 07:00 to 10:00 and 20:00 to 23:00."
            .into());
    }
    let hours: Vec<String> = windows.iter().map(|(s, _)| (s / 60).to_string()).collect();
    Ok((format!("0 {} {} * * *", first_start % 60, hours.join(",")), length))
}

fn weekday_number(w: &str) -> Option<u32> {
    Some(match w {
        "sunday" => 0,
        "monday" => 1,
        "tuesday" => 2,
        "wednesday" => 3,
        "thursday" => 4,
        "friday" => 5,
        "saturday" => 6,
        _ => return None,
    })
}

fn parse_clock(t: &str) -> Result<(u32, u32), String> {
    let bad = || format!("\"{t}\" is not a time. Write it as 24-hour HH:MM, such as 07:00.");
    let (h, m) = t.split_once(':').ok_or_else(bad)?;
    if h.len() != 2 || m.len() != 2 {
        return Err(bad());
    }
    let h: u32 = h.parse().map_err(|_| bad())?;
    let m: u32 = m.parse().map_err(|_| bad())?;
    if h > 23 || m > 59 {
        return Err(bad());
    }
    Ok((h, m))
}

fn parse_date(d: &str) -> Result<chrono::NaiveDate, String> {
    chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
        .map_err(|_| format!("\"{d}\" is not a date. Write it as YYYY-MM-DD."))
}

fn parse_step(n: &str, max: u32) -> Result<u32, String> {
    n.parse::<u32>()
        .ok()
        .filter(|n| (2..=max).contains(n))
        .ok_or_else(|| format!("\"{n}\" must be a whole number from 2 to {max}."))
}

/// What `run` names: code to spawn, or SQL to run before the prompt.
enum Run {
    Command(Vec<String>),
    Sql(String),
}

/// SQL a gate may hold: one statement. Whether it prepares is for Postgres,
/// at save.
fn check_gate_sql(sql: &str, errors: &mut Vec<String>) -> Option<String> {
    let sql = sql.trim().trim_end_matches(';').trim();
    if sql.is_empty() {
        errors.push("`gate` has no SQL.".into());
        return None;
    }
    if sql.contains(';') {
        errors.push("`gate` is one SQL statement.".into());
        return None;
    }
    Some(sql.to_string())
}

/// `run` as the argv the runner spawns, or the SQL it runs.
fn parse_run(value: &str, folder: &Path, shipped: bool, errors: &mut Vec<String>) -> Option<Run> {
    let value = value.trim();
    if let Some(sql) = value.strip_prefix("sql ") {
        return check_gate_sql(sql, errors).map(Run::Sql);
    }
    if value.contains('/') {
        let Some(rel) = value.strip_prefix("scripts/") else {
            errors.push(format!("`run` \"{value}\" must be a file under `scripts/`."));
            return None;
        };
        if rel.is_empty() || rel.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
            errors.push(format!("`run` \"{value}\" must be a file under `scripts/`."));
            return None;
        }
        let path = folder.join(value);
        if !path.is_file() {
            errors.push(format!("`run` names {value}, which is not in the folder."));
            return None;
        }
        if path.extension().and_then(|e| e.to_str()) == Some("sql") {
            return match std::fs::read_to_string(&path) {
                Ok(sql) => check_gate_sql(&sql, errors).map(Run::Sql),
                Err(e) => {
                    errors.push(format!("`run` names {value}, which could not be read: {e}"));
                    None
                }
            };
        }
        let path = path.to_string_lossy().into_owned();
        return Some(Run::Command(match Path::new(value).extension().and_then(|e| e.to_str()) {
            Some("py") => vec!["python3".into(), path],
            Some("sh") => vec!["sh".into(), path],
            _ => vec![path],
        }));
    }
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
        errors.push(format!(
            "`run` \"{value}\" must be a script under `scripts/`, or the name of a binary that ships with the box."
        ));
        return None;
    }
    if !shipped {
        errors.push(format!(
            "`run` \"{value}\" names a binary. Only a skill that ships with the box can do that; put the code under `scripts/`."
        ));
        return None;
    }
    Some(Run::Command(vec![value.to_string()]))
}

/// `limit`: `$N per run`, `$N per day` and a duration, comma-separated.
fn parse_limit(value: &str, limits: &mut toml::value::Table, errors: &mut Vec<String>) {
    let help = "Use `$N per run`, `$N per day`, `N runs per day`, `N runs per hour`, `N steps` or a duration \
                such as `10 minutes`, separated by commas.";
    for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let words: Vec<&str> = part.split_whitespace().collect();
        let (key, number) = match words.as_slice() {
            [amount, "per", "run"] if amount.starts_with('$') => ("max_llm_cost", dollars(amount)),
            [amount, "per", "day"] if amount.starts_with('$') => ("max_llm_cost_per_day", dollars(amount)),
            [n, "runs" | "run", "per", "day"] => ("max_runs_per_day", n.parse::<f64>().ok().filter(|n| *n >= 1.0)),
            [n, "runs" | "run", "per", "hour"] => ("max_runs_per_hour", n.parse::<f64>().ok().filter(|n| *n >= 1.0)),
            [n, "steps" | "step"] => ("max_steps", n.parse::<f64>().ok().filter(|n| *n >= 1.0)),
            [n, unit] => match seconds_per(unit) {
                Some(per) => ("timeout_s", n.parse::<f64>().ok().filter(|n| *n > 0.0).map(|n| n * per)),
                None => {
                    errors.push(format!("\"{part}\" in `limit`. {help}"));
                    continue;
                }
            },
            _ => {
                errors.push(format!("\"{part}\" in `limit`. {help}"));
                continue;
            }
        };
        let Some(number) = number else {
            errors.push(format!("\"{part}\" in `limit` needs a positive number. {help}"));
            continue;
        };
        if key == "max_llm_cost" && number > MAX_DOLLARS_PER_RUN {
            errors.push(format!("`limit` allows at most ${MAX_DOLLARS_PER_RUN} per run."));
            continue;
        }
        if limits.contains_key(key) {
            errors.push(format!("\"{part}\" repeats a limit `limit` already sets."));
            continue;
        }
        let value = if matches!(key, "timeout_s" | "max_runs_per_day" | "max_runs_per_hour" | "max_steps") {
            toml::Value::Integer(number.ceil() as i64)
        } else {
            toml::Value::Float(number)
        };
        limits.insert(key.into(), value);
    }
}

fn dollars(amount: &str) -> Option<f64> {
    amount[1..].parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

fn seconds_per(unit: &str) -> Option<f64> {
    match unit {
        "second" | "seconds" => Some(1.0),
        "minute" | "minutes" => Some(60.0),
        "hour" | "hours" => Some(3600.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn skill(front: &str, body: &str) -> String {
        format!("---\n{front}\n---\n{body}")
    }

    /// The third stage reads only what is under `references/` and `assets/`,
    /// listed in order, and nothing hidden, linked or elsewhere.
    #[test]
    fn the_files_a_prompt_may_read_are_its_references_and_assets() {
        let f = folder();
        let p = f.path();
        for (path, text) in [
            ("references/units.md", "One glass is 250 ml."),
            ("references/more/sizes.md", "A bottle is 500 ml."),
            ("references/.draft.md", "hidden"),
            ("assets/log.csv", "when,ml"),
            ("scripts/main.py", "print()"),
            ("view.html", "<p>"),
        ] {
            std::fs::create_dir_all(p.join(path).parent().unwrap()).unwrap();
            std::fs::write(p.join(path), text).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", p.join("references/hosts")).unwrap();
        let t = parse(&skill(BASE, "Log the water."), p, "user/weekly-review", false).unwrap();
        assert_eq!(t.files, ["references/more/sizes.md", "references/units.md", "assets/log.csv"]);
        assert_eq!(t.folder.as_deref(), Some(p));
    }

    fn ok(front: &str, body: &str) -> Template {
        let f = folder();
        parse(&skill(front, body), f.path(), "weekly-review", false)
            .unwrap_or_else(|e| panic!("expected it to load: {e:?}"))
    }

    /// The problems a folder is refused for, joined, so a test can look for
    /// the sentence it expects.
    fn refused(front: &str, body: &str) -> String {
        let f = folder();
        match parse(&skill(front, body), f.path(), "weekly-review", false) {
            Ok(_) => panic!("expected it to be refused:\n{front}"),
            Err(e) => e.join("\n"),
        }
    }

    const BASE: &str = "name: weekly-review\ndescription: Looks back over your week.";

    #[test]
    fn a_minimal_skill_is_a_prompt_skill_you_and_the_assistant_can_start() {
        let t = ok(BASE, "Write a short review of the week.\n");
        assert_eq!(t.id_prefix.as_deref(), Some("weekly-review"));
        assert_eq!(t.former_id.as_deref(), Some("applet_weekly_review"));
        assert_eq!(t.name, "Weekly review");
        assert_eq!(t.description.as_deref(), Some("Looks back over your week."));
        assert_eq!(t.agent.as_deref(), Some("Write a short review of the week."));
        assert_eq!(t.owner, "user");
        assert_eq!(t.triggers, ["manual", "message", "tool"]);
        assert!(t.schedule.is_none());
        assert!(t.default_enabled);
        let cfg = t.config.unwrap();
        assert_eq!(cfg["model_slot"].as_str(), Some("standard"));
    }

    /// A skill of the owner's may not take a name the chat reads as a mode.
    #[test]
    fn a_skill_of_yours_may_not_take_a_reserved_name() {
        let f = tempfile::tempdir().unwrap();
        for name in ["sudo", "deep_research"] {
            let text = format!("---\nname: {name}\ndescription: Mine.\nmetadata:\n  invoke: chat\n---\nDo it.\n");
            let e = parse(&text, f.path(), "user/mine", false).unwrap_err();
            assert!(e.iter().any(|m| m.contains("already starts a built-in chat mode")), "{name}: {e:?}");
        }
    }

    #[test]
    fn the_wiring_under_metadata_maps_onto_the_row() {
        let t = ok(
            &format!(
                "{BASE}\nallowed-tools: sql_query create_page think\nmetadata:\n  \
                 trigger: every sunday at 18:00\n  limit: $1 per run, $3 per day, 10 minutes\n  \
                 model: deep\n  enabled: false\n  invoke: chat\n  color: blue\n  icon: ri:calendar-line"
            ),
            "Review the week.",
        );
        assert_eq!(t.schedule.as_deref(), Some("0 0 18 * * 0"));
        assert_eq!(t.triggers, ["manual", "message", "cron"]);
        assert!(!t.default_enabled);
        let cfg = t.config.unwrap();
        assert_eq!(cfg["model_slot"].as_str(), Some("deep"));
        assert_eq!(cfg["limits"]["max_llm_cost"].as_float(), Some(1.0));
        assert_eq!(cfg["limits"]["max_llm_cost_per_day"].as_float(), Some(3.0));
        assert_eq!(cfg["limits"]["timeout_s"].as_integer(), Some(600));
        let tools: Vec<&str> = cfg["allowed_tools"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(tools, ["sql_query", "create_page", "think"], "a listed think reaches a chat turn");
    }

    #[test]
    fn daily_windows_become_a_cron_and_a_spread() {
        let t = ok(
            &format!("{BASE}\nmetadata:\n  trigger: every day between 07:00 and 10:00 and between 20:00 and 23:00"),
            "Do it.",
        );
        assert_eq!(t.schedule.as_deref(), Some("0 0 7,20 * * *"));
        assert_eq!(t.config.expect("config")["spread_minutes"].as_integer(), Some(180));
        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: every day between 21:30 and 24:00"), "Do it.");
        assert_eq!(t.schedule.as_deref(), Some("0 30 21 * * *"));
        assert_eq!(t.config.expect("config")["spread_minutes"].as_integer(), Some(150));
        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: every day at 07:00"), "Do it.");
        assert!(t.config.map_or(true, |c| c.get("spread_minutes").is_none()), "a plain time has no spread");
    }

    #[test]
    fn windows_that_one_cron_cannot_carry_are_refused() {
        for (windows, says) in [
            ("07:00 and 10:00 and between 20:00 and 24:00", "same length"),
            ("07:00 and 10:00 and between 20:30 and 23:30", "same minute"),
            ("07:00 and 10:00 and between 09:00 and 12:00", "overlap"),
            ("20:00 and 23:00 and between 07:00 and 10:00", "in order"),
            ("10:00 and 07:00", "end after it starts"),
            ("07:00 to 10:00", "every day between 07:00 and 10:00"),
        ] {
            let errors = parse_time_trigger(&format!("every day between {windows}").split_whitespace().collect::<Vec<_>>())
                .expect_err(windows);
            assert!(errors.contains(says), "{windows}: {errors}");
        }
    }

    #[test]
    fn a_schedule_edit_with_the_same_times_keeps_the_window() {
        let text = skill(&format!("{BASE}\nmetadata:\n  trigger: every day between 07:00 and 10:00"), "Do it.");
        let patch = |cron: &str| serde_json::json!({ "schedule": cron }).as_object().unwrap().clone();
        let kept = apply_patch(&text, &patch("0 0 7 * * *")).unwrap();
        assert!(kept.contains("every day between 07:00 and 10:00"), "{kept}");
        let changed = apply_patch(&text, &patch("0 0 8 * * *")).unwrap();
        assert!(changed.contains("cron 0 0 8 * * *") && !changed.contains("between"), "{changed}");
    }

    #[test]
    fn time_triggers_become_cron_in_the_box_timezone() {
        let cases = [
            ("every day at 07:00", "0 0 7 * * *", None),
            ("every weekday at 08:30", "0 30 8 * * 1-5", None),
            ("every monday at 09:00", "0 0 9 * * 1", None),
            ("every monday and thursday at 09:00", "0 0 9 * * 1,4", None),
            ("every month on day 1 at 09:00", "0 0 9 1 * *", None),
            ("every hour", "0 0 * * * *", None),
            ("every 15 minutes", "0 */15 * * * *", None),
            ("every 2 hours", "0 0 */2 * * *", None),
            ("cron 0 0 7 * * *", "0 0 7 * * *", None),
            ("cron 0 0 10,22 * * 1,3", "0 0 10,22 * * 1,3", None),
            ("on 2026-11-02 at 09:00", "0 0 9 2 11 *", Some("once")),
            (
                "every day at 07:00 until 2026-12-01",
                "0 0 7 * * *",
                Some("current_date >= date '2026-12-01'"),
            ),
        ];
        for (trigger, cron, until) in cases {
            let t = ok(&format!("{BASE}\nmetadata:\n  trigger: {trigger}"), "Do it.");
            assert_eq!(t.schedule.as_deref(), Some(cron), "{trigger}");
            assert_eq!(t.until.as_deref(), until, "{trigger}");
            assert!(crate::scheduler::slots::parse(cron).is_some(), "{cron} must parse");
        }
    }

    #[test]
    fn a_script_runs_from_the_folder_and_a_webhook_needs_a_source() {
        let f = folder();
        std::fs::create_dir_all(f.path().join("scripts")).unwrap();
        std::fs::write(f.path().join("scripts/fetch.py"), "print('{}')").unwrap();
        let text = skill(
            "name: tides\ndescription: Fetches tide times.\nmetadata:\n  run: scripts/fetch.py\n  trigger: webhook\n  source: example_source",
            "",
        );
        let t = parse(&text, f.path(), "tides", true).unwrap();
        let cmd = t.command.unwrap();
        assert_eq!(cmd[0], "python3");
        assert!(cmd[1].ends_with("scripts/fetch.py") && Path::new(&cmd[1]).is_absolute());
        assert_eq!(t.triggers, ["webhook"], "a webhook-only skill has no Run now");
        assert!(t.per_credential);
        assert!(t.agent.is_none());
    }

    #[test]
    fn where_the_folder_is_decides_the_owner_and_a_shipped_one_may_name_a_binary() {
        let f = folder();
        let text = skill("name: plaid-sync\ndescription: Syncs.\nmetadata:\n  run: plaid_transactions_sync\n  trigger: every hour", "");
        let t = parse(&text, f.path(), "plaid-sync", true).unwrap();
        assert_eq!(t.owner, "system");
        assert_eq!(t.command.unwrap(), ["plaid_transactions_sync"]);

        let text = skill("name: mine\ndescription: Mine.", "Hello.");
        assert_eq!(parse(&text, f.path(), "user/mine", false).unwrap().owner, "ai");
        let mine = parse(&text, f.path(), "user/mine", false).unwrap();
        assert_eq!(mine.id_prefix.as_deref(), Some("mine"));
        assert_eq!(mine.former_id.as_deref(), Some("applet_user__mine"));
    }

    #[test]
    fn metadata_values_are_strings_but_an_unquoted_scalar_counts_as_one() {
        let t = ok(&format!("{BASE}\nmetadata:\n  enabled: false"), "Do it.");
        assert!(!t.default_enabled);
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger:\n    - every hour"), "Do it.");
        assert!(e.contains("`metadata.trigger` must be a string"), "{e}");
    }

    // Each check refuses.

    #[test]
    fn frontmatter_must_be_there_and_be_yaml() {
        let f = folder();
        let e = parse("# Weekly review\n", f.path(), "weekly-review", false).unwrap_err();
        assert!(e[0].contains("must start with frontmatter"), "{e:?}");
        let e = parse("---\nname: [\n---\n", f.path(), "weekly-review", false).unwrap_err();
        assert!(e[0].contains("not valid YAML"), "{e:?}");
    }

    /// `trigger: never` is a prompt nothing starts: no Run now, no message
    /// box, no schedule. It takes nothing that would start or run it.
    #[test]
    fn a_never_trigger_is_a_prompt_nothing_starts() {
        let f = folder();
        let text = "---\nname: weekly-review\ndescription: x\nmetadata:\n  invoke: none\n  trigger: never\n---\nSpeak plainly.\n";
        let t = parse(text, f.path(), "weekly-review", false).unwrap();
        assert!(t.triggers.is_empty() && t.never_runs && t.schedule.is_none(), "{:?}", t.triggers);
        assert_eq!(t.agent.as_deref(), Some("Speak plainly."));

        let head = "name: weekly-review\ndescription: x\nmetadata:\n  trigger: never";
        for (extra, body) in [("\n  invoke: none", ""), ("\n  invoke: assistant", "Do it."), ("\n  invoke: none\n  gate: select 1", "Do it."), ("", "Do it.")] {
            let e = refused(&format!("{head}{extra}"), body);
            assert!(e.contains("`trigger: never` is for a prompt"), "{extra:?} {body:?}: {e}");
        }
        let e = refused("name: weekly-review\ndescription: x\nmetadata:\n  invoke: none\n  trigger: never, every day at 07:00", "Do it.");
        assert!(e.contains("takes no other entry"), "{e}");

        let schedule = serde_json::json!({ "schedule": "0 0 9 * * *" });
        assert!(apply_patch(text, schedule.as_object().unwrap()).unwrap_err().contains("Nothing runs this skill"));
        let cleared = serde_json::json!({ "schedule": null, "agent": "Speak slowly." });
        let edited = apply_patch(text, cleared.as_object().unwrap()).unwrap();
        assert!(parse(&edited, f.path(), "weekly-review", false).unwrap().never_runs, "{edited}");
    }

    #[test]
    fn name_follows_the_spec_and_matches_the_folder() {
        for bad in ["Weekly-Review", "-weekly", "weekly-", "weekly--review", "weekly_review"] {
            let e = refused(&format!("name: {bad}\ndescription: x"), "Do it.");
            assert!(e.contains("must be 1 to 64 lowercase"), "{bad}: {e}");
        }
        let e = refused(&format!("name: {}\ndescription: x", "a".repeat(65)), "Do it.");
        assert!(e.contains("must be 1 to 64"), "{e}");
        let e = refused("name: monthly-review\ndescription: x", "Do it.");
        assert!(e.contains("the folder is \"weekly-review\""), "{e}");
        let e = refused("description: x", "Do it.");
        assert!(e.contains("`name` is required"), "{e}");
    }

    #[test]
    fn description_is_required_and_at_most_1024_characters() {
        let e = refused("name: weekly-review", "Do it.");
        assert!(e.contains("`description` is required"), "{e}");
        let e = refused("name: weekly-review\ndescription: \"  \"", "Do it.");
        assert!(e.contains("`description` is empty"), "{e}");
        let e = refused(&format!("name: weekly-review\ndescription: {}", "x".repeat(1025)), "Do it.");
        assert!(e.contains("longer than 1024"), "{e}");
        let e = refused(&format!("{BASE}\ncompatibility: {}", "x".repeat(501)), "Do it.");
        assert!(e.contains("`compatibility` is longer than 500"), "{e}");
    }

    #[test]
    fn an_unknown_key_names_the_closest_one() {
        let e = refused(&format!("{BASE}\nmetadata:\n  triger: every hour"), "Do it.");
        assert!(e.contains("Did you mean `trigger`?"), "{e}");
        let e = refused(&format!("{BASE}\nallowed_tools: sql_query"), "Do it.");
        assert!(e.contains("Did you mean `allowed-tools`?"), "{e}");
        let e = refused(&format!("{BASE}\nuser-invocable: false"), "Do it.");
        assert!(e.contains("`user-invocable` is not a top-level key"), "{e}");
    }

    #[test]
    fn triggers_that_cannot_fire_are_refused() {
        for (trigger, expect) in [
            ("every day at 7am", "is not a time"),
            ("every day at 24:00", "is not a time"),
            ("every fortnight", "Use a schedule such as"),
            ("every 1 minutes", "from 2 to 59"),
            ("every month on day 32 at 09:00", "is not a day of the month"),
            ("cron 0 0 7 * *", "is not a six-field cron"),
            ("on 2026-13-01 at 09:00", "is not a date"),
            ("every hour, every day at 07:00", "more than one schedule"),
            ("new data_health_heartrate", "Did you mean `data_health_heart_rate`?"),
            ("new chats", "is not a data table"),
            ("new", "Use `new <table>`"),
            ("0 minutes before data_calendar_event", "between 1 minute and 24 hours"),
            ("30 minutes before data_calendar_event, new data_health_workout", "more than one data trigger"),
            ("15 minutes after data_health_heart_rate ends", "rows have no end"),
        ] {
            let e = refused(&format!("{BASE}\nmetadata:\n  trigger: {trigger}"), "Do it.");
            assert!(e.contains(expect), "{trigger}: {e}");
        }
    }

    #[test]
    fn a_data_trigger_starts_it_on_rows_and_limits_it_hourly() {
        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: every day at 07:00, 30 minutes before data_calendar_event"), "Prepare them.");
        let w = t.watch.expect("a data trigger");
        assert_eq!((w.table.as_str(), w.kind, w.minutes, w.label.as_str()), ("data_calendar_event", crate::scheduler::watch::WatchKind::Before, 30, "calendar events"));
        assert!(t.triggers.contains(&"data".to_string()) && t.triggers.contains(&"cron".to_string()), "{:?}", t.triggers);
        let cfg = t.config.expect("config");
        assert_eq!(cfg["limits"]["max_runs_per_hour"].as_integer(), Some(crate::scheduler::watch::RUNS_PER_HOUR));

        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: 2 hours after data_health_workout ends\n  limit: 20 runs per hour"), "Ask how it went.");
        assert_eq!(t.watch.map(|w| w.minutes), Some(120));
        assert_eq!(t.config.expect("config")["limits"]["max_runs_per_hour"].as_integer(), Some(20), "the file's own limit stands");

        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: new data_health_heart_rate\n  gate: select * from new_rows where bpm > 120"), "");
        assert!(t.run_sql.is_some() && t.agent.is_none());
    }

    /// Several tables watched the same way are one data trigger. `new`
    /// keeps a record of single rows, so it watches one table, and two
    /// different moments are still two triggers.
    #[test]
    fn a_data_trigger_can_watch_several_tables_the_same_way() {
        let t = ok(
            &format!("{BASE}\nmetadata:\n  trigger: 1 hour after data_message_session ends, 1 hour after data_email_session ends"),
            "Read them.",
        );
        let w = t.watch.expect("a data trigger");
        assert_eq!(w.tables().collect::<Vec<_>>(), ["data_message_session", "data_email_session"]);
        assert_eq!((w.kind, w.minutes), (crate::scheduler::watch::WatchKind::AfterEnd, 60));
        assert_eq!(w.label, "message conversations and email conversations");

        for trigger in [
            "new data_message_session, new data_email_session",
            "1 hour after data_message_session ends, 2 hours after data_email_session ends",
            "1 hour after data_message_session ends, 30 minutes before data_calendar_event",
        ] {
            let e = refused(&format!("{BASE}\nmetadata:\n  trigger: {trigger}"), "Read them.");
            assert!(e.contains("more than one data trigger"), "{trigger}: {e}");
        }
    }

    #[test]
    fn a_skill_can_start_after_another_one() {
        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: after ios-ingest, after mac-ingest, cron 0 */2 * * * *"), "Read it.");
        assert!(t.triggers.contains(&"after".to_string()) && t.triggers.contains(&"cron".to_string()), "{:?}", t.triggers);
        let after: Vec<&str> = t.config.as_ref().expect("config")["after"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(after, ["ios-ingest", "mac-ingest"]);
        assert!(t.watch.is_none(), "`after <skill>` is not a data trigger");

        // With a table and `ends` it is the data trigger it always was.
        let t = ok(&format!("{BASE}\nmetadata:\n  trigger: 15 minutes after data_health_workout ends"), "Ask how it went.");
        assert!(t.watch.is_some() && !t.triggers.contains(&"after".to_string()));

        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: after weekly-review"), "Do it.");
        assert!(e.contains("its own run ends"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: after Ios_Ingest"), "Do it.");
        assert!(e.contains("takes a skill's name"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: after ios-ingest"), "");
        assert!(e.contains("a run would do nothing"), "{e}");
    }

    #[test]
    fn new_rows_needs_a_data_trigger_and_no_skill_wakes_on_its_own_rows() {
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: every hour\n  gate: select * from new_rows"), "Do it.");
        assert!(e.contains("only a data trigger fills"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: new data_health_workout\n  writes: health_workout"), "Do it.");
        assert!(e.contains("rows it writes itself"), "{e}");
    }

    #[test]
    fn a_trigger_or_invoke_needs_something_to_run() {
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: every hour\n  invoke: none"), "");
        assert!(e.contains("no prompt, no `run` and no `gate`"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  invoke: chat"), "");
        assert!(e.contains("there is no prompt"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  trigger: webhook"), "Do it.");
        assert!(e.contains("needs a `source`"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  invoke: everyone"), "Do it.");
        assert!(e.contains("`invoke` has \"everyone\""), "{e}");
    }

    #[test]
    fn run_is_a_script_in_the_folder_or_a_shipped_binary() {
        for (run, expect) in [
            ("sql select 1; drop table x", "one SQL statement"),
            ("sql select * from new_rows", "only a data trigger fills"),
            ("scripts/check.sql", "which is not in the folder"),
            ("../escape.py", "must be a file under `scripts/`"),
            ("scripts/../../etc/passwd", "must be a file under `scripts/`"),
            ("scripts/missing.py", "which is not in the folder"),
            ("plaid_transactions_sync", "Only a skill that ships with the box"),
            ("rm -rf", "must be a script under `scripts/`"),
        ] {
            let e = refused(&format!("{BASE}\nmetadata:\n  run: {run}"), "");
            assert!(e.contains(expect), "{run}: {e}");
        }
    }

    #[test]
    fn a_skill_that_browses_names_its_websites() {
        let e = refused(&format!("{BASE}\nallowed-tools: browse"), "Look it up.");
        assert!(e.contains("`browse` needs `websites`"), "{e}");
        for (list, expect) in [("com", "`com` in `websites`"), ("10.0.0.1", "`10.0.0.1` in `websites`"), (",", "is empty")] {
            let e = refused(&format!("{BASE}\nallowed-tools: browse\nmetadata:\n  websites: \"{list}\""), "Look it up.");
            assert!(e.contains(expect), "{list}: {e}");
        }
        let t = ok(
            &format!("{BASE}\nallowed-tools: browse\nmetadata:\n  websites: example.com, *.cdn.example.net example.com"),
            "Look it up.",
        );
        let config = t.config.unwrap();
        assert_eq!(config["allowed_tools"][0].as_str(), Some("browse"));
        let w: Vec<&str> = config["websites"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(w, ["example.com", "cdn.example.net"]);
        let any = ok(&format!("{BASE}\nallowed-tools: browse\nmetadata:\n  websites: \"*\""), "Look it up.");
        assert_eq!(any.config.unwrap()["websites"][0].as_str(), Some("*"));
        let e = refused(&format!("{BASE}\nallowed-tools: send_imessage"), "Do it.");
        assert!(e.contains("`send_imessage` is not available to a skill"), "{e}");
    }

    #[test]
    fn allowed_tools_lists_tools_an_skill_run_can_have() {
        for (entry, expect) in [
            ("net(api.weather.gov)", "is gone"),
            ("lake", "is gone"),
        ] {
            let e = refused(&format!("{BASE}\nallowed-tools: {entry}"), "Do it.");
            assert!(e.contains(expect), "{entry}: {e}");
        }
        let e = refused(&format!("{BASE}\nallowed-tools: dispatch_subagents"), "Do it.");
        assert!(e.contains("`dispatch_subagents` is not available to a skill"), "{e}");
        let f = folder();
        let shipped =
            parse(&skill(&format!("{BASE}\nallowed-tools: dispatch_subagents"), "Do it."), f.path(), "weekly-review", true)
                .expect("a shipped skill may list dispatch_subagents");
        assert_eq!(shipped.config.unwrap()["allowed_tools"][0].as_str(), Some("dispatch_subagents"));
        assert!(ok(&format!("{BASE}\nallowed-tools: get_project_item"), "Do it.").config.is_some(), "a chat tool is listable");
        assert!(ok(&format!("{BASE}\nallowed-tools: shell"), "Do it.").config.is_some(), "the sandboxed shell is");
        let e = refused(&format!("{BASE}\nallowed-tools: sql_qeury"), "Do it.");
        assert!(e.contains("Did you mean `sql_query`?"), "{e}");
    }

    /// A connection's tools are listed as written, and a run gets those of
    /// the connections the box holds a sign-in for.
    #[test]
    fn allowed_tools_may_name_a_connections_tools() {
        let t = ok(&format!("{BASE}\nallowed-tools: sql_query linear__* notion__search linear__*"), "Do it.");
        let cfg = t.config.unwrap();
        let tools: Vec<&str> = cfg["allowed_tools"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(tools, ["sql_query", "linear__*", "notion__search"]);
        let e = refused(&format!("{BASE}\nallowed-tools: linear__x(y)"), "Do it.");
        assert!(e.contains("must name a connection's tool"), "{e}");
    }

    #[test]
    fn limit_model_enabled_icon_and_color_take_only_their_values() {
        for (key, value, expect) in [
            ("limit", "$11 per run", "at most $10 per run"),
            ("limit", "$1 per week", "in `limit`"),
            ("limit", "$0 per run", "needs a positive number"),
            ("limit", "$1 per run, $2 per run", "repeats a limit"),
            ("model", "smart", "Use `standard`, `deep` or `lite`"),
            ("enabled", "yes", "Use `true` or `false`"),
            ("icon", "calendar", "Remix icon id"),
            ("color", "\"#ff0000\"", "Use one of: gray"),
        ] {
            let e = refused(&format!("{BASE}\nmetadata:\n  {key}: {value}"), "Do it.");
            assert!(e.contains(expect), "{key}: {value}: {e}");
        }
    }

    /// What a writer renders, the reader takes back unchanged, quotes and
    /// colons in the description included.
    #[test]
    fn a_rendered_skill_md_reads_back() {
        let md = SkillMd {
            name: "weekly-review".into(),
            description: "Review: the week's \"main\" events #1".into(),
            allowed_tools: Some(vec!["sql_query".into(), "create_page".into()]),
            invoke: vec!["chat".into(), "assistant".into()],
            limit: Some("$3 per run, 10 minutes".into()),
            deep: true,
            icon: Some("ri:calendar-line".into()),
            body: "Write the review.".into(),
            ..Default::default()
        };
        let text = render(&md).unwrap();
        let f = folder();
        let t = parse(&text, f.path(), "weekly-review", false).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        assert_eq!(t.description.as_deref(), Some("Review: the week's \"main\" events #1"));
        assert_eq!(t.agent.as_deref(), Some("Write the review."));
        assert!(t.invoke_chat);
        assert_eq!(t.triggers, ["manual", "message", "tool"]);
        assert_eq!(t.icon.as_deref(), Some("ri:calendar-line"));
        let cfg = t.config.unwrap();
        assert_eq!(cfg["model_slot"].as_str(), Some("deep"));
        assert_eq!(cfg["limits"]["max_llm_cost"].as_float(), Some(3.0));
    }

    #[test]
    fn writes_and_secrets_name_real_streams_and_valid_keys() {
        let t = ok(
            &format!("{BASE}\nmetadata:\n  writes: health_sleep, health_steps\n  secrets: OPENAI_API_KEY, GITHUB_TOKEN"),
            "Do it.",
        );
        assert_eq!(t.writes, ["health_sleep", "health_steps"]);
        assert_eq!(t.secrets, ["OPENAI_API_KEY", "GITHUB_TOKEN"]);
        let e = refused(&format!("{BASE}\nmetadata:\n  writes: health_slep"), "Do it.");
        assert!(e.contains("Did you mean `health_sleep`?"), "{e}");
        let e = refused(&format!("{BASE}\nmetadata:\n  secrets: DATABASE_URL"), "Do it.");
        assert!(e.contains("`secrets` has \"DATABASE_URL\""), "{e}");
    }

    #[test]
    fn only_a_listed_shipped_skill_gets_the_vault_key_and_a_view_has_a_size_limit() {
        let f = folder();
        let text = skill("name: credential-refresh\ndescription: Refreshes tokens.\nmetadata:\n  run: credential_refresh\n  trigger: every hour", "");
        assert!(parse(&text, f.path(), "credential-refresh", true).unwrap().needs_vault_key);
        let text = skill("name: weekly-review\ndescription: x", "Do it.");
        assert!(!parse(&text, f.path(), "weekly-review", true).unwrap().needs_vault_key);
        std::fs::write(f.path().join("view.html"), vec![b'x'; 49 * 1024]).unwrap();
        let e = parse(&text, f.path(), "weekly-review", false).unwrap_err().join(" ");
        assert!(e.contains("The limit is 48 KB"), "{e}");
    }

    /// A gate runs before the prompt; a schedule with only a gate behind it
    /// is a run. `run: sql …` and a `.sql` file under `scripts/`, the
    /// spellings from before `gate`, read as one.
    #[test]
    fn a_gate_is_sql_and_the_older_run_spellings_read_as_one() {
        let t = ok(
            &format!("{BASE}\nmetadata:\n  gate: select 1 where not exists (select 1 from data_health_workout)\n  trigger: every day at 09:00"),
            "Say it has been a while.",
        );
        assert_eq!(t.run_sql.as_deref(), Some("select 1 where not exists (select 1 from data_health_workout)"));
        assert!(t.command.is_none());
        let t = ok(
            &format!("{BASE}\nmetadata:\n  run: sql select 1 where not exists (select 1 from data_health_workout)\n  trigger: every day at 09:00"),
            "Say it has been a while.",
        );
        assert_eq!(t.run_sql.as_deref(), Some("select 1 where not exists (select 1 from data_health_workout)"));
        assert!(t.command.is_none());
        let f = folder();
        std::fs::create_dir_all(f.path().join("scripts")).unwrap();
        std::fs::write(f.path().join("scripts/high.sql"), "select bpm from data_health_heart_rate where bpm > 100;\n").unwrap();
        let text = skill("name: high\ndescription: High readings.\nmetadata:\n  run: scripts/high.sql\n  trigger: every hour", "");
        let t = parse(&text, f.path(), "high", false).unwrap();
        assert_eq!(t.run_sql.as_deref(), Some("select bpm from data_health_heart_rate where bpm > 100"));
        assert!(t.triggers.contains(&"cron".to_string()));
    }

    /// An edit lands in the file: a retimed skill keeps its schedule
    /// through a reconcile because reconcile reads it from here.
    #[test]
    fn an_edit_is_written_into_the_skill_md() {
        let f = folder();
        let text = skill(
            &format!("{BASE}\nallowed-tools: sql_query\nmetadata:\n  trigger: every day at 07:00, webhook\n  source: example_source\n  invoke: chat"),
            "Old prompt.",
        );
        let patch = serde_json::json!({
            "schedule": "0 30 9 * * *",
            "agent": "New prompt.",
            "triggers": ["cron", "manual", "tool"],
            "config": { "limits": { "max_llm_cost": 2, "max_runs_per_day": 4 }, "model_slot": "deep" },
        });
        let edited = apply_patch(&text, patch.as_object().unwrap()).unwrap();
        let t = parse(&edited, f.path(), "weekly-review", true).unwrap_or_else(|e| panic!("{e:?}\n{edited}"));
        assert_eq!(t.schedule.as_deref(), Some("0 30 9 * * *"));
        assert_eq!(t.agent.as_deref(), Some("New prompt."));
        assert!(t.triggers.contains(&"webhook".to_string()), "a webhook entry stays");
        assert!(t.triggers.contains(&"tool".to_string()), "tool became invoke: assistant");
        assert!(t.invoke_chat, "chat stays");
        let cfg = t.config.unwrap();
        assert_eq!(cfg["model_slot"].as_str(), Some("deep"));
        assert_eq!(cfg["limits"]["max_runs_per_day"].as_integer(), Some(4));
        assert!(cfg.get("chat_id").is_none(), "row-only config stays out of the file");
        // On/off and the box's own config keys are the row's, not the file's.
        for row_only in [serde_json::json!({ "enabled": false }), serde_json::json!({ "config": { "chat_id": "chat_a" } })] {
            assert!(apply_patch(&text, row_only.as_object().unwrap()).is_err(), "{row_only}");
        }

        let cleared = apply_patch(&edited, serde_json::json!({ "schedule": null }).as_object().unwrap()).unwrap();
        assert!(parse(&cleared, f.path(), "weekly-review", true).unwrap().schedule.is_none());
        assert!(apply_patch(&text, serde_json::json!({ "name": "x" }).as_object().unwrap()).is_err());
        assert!(apply_patch(&text, serde_json::json!({ "condition": "true" }).as_object().unwrap()).is_err());
    }

    /// A fork stamps where it came from; stamping again replaces it.
    #[test]
    fn a_fork_stamp_is_read_back_and_replaced() {
        let text = skill(BASE, "Do it.");
        let once = with_metadata(&text, "forked-from", "virtues@v0.3.0").unwrap();
        let twice = with_metadata(&once, "forked-from", "virtues@v0.4.0").unwrap();
        assert_eq!(twice.matches("forked-from").count(), 1, "replaced, not appended");
        assert_eq!(ok(twice.split_once("---\n").unwrap().1.split_once("\n---\n").unwrap().0, "Do it.").forked_from.as_deref(), Some("virtues@v0.4.0"));
    }

    #[test]
    fn the_displayed_name_keeps_brand_spellings() {
        assert_eq!(display_name("weekly-review"), "Weekly review");
        assert_eq!(display_name("ios-battery-check"), "iOS battery check");
        assert_eq!(display_name("sync-github-stars"), "Sync GitHub stars");
    }

    /// `metadata.id` keeps a former id that differs from the folder's only in
    /// hyphens and underscores, and refuses any other. The id itself is the
    /// name either way.
    #[test]
    fn a_pinned_former_id_must_be_the_folders() {
        let mut errors = Vec::new();
        assert_eq!(former_id(None, "pack-a/b-c", &mut errors), "applet_pack_a__b_c");
        assert_eq!(former_id(Some("applet_pack-a__b_c"), "pack-a/b-c", &mut errors), "applet_pack-a__b_c");
        assert!(errors.is_empty());
        assert_eq!(id_for_dir("pack-a/b-c"), "b-c");
        assert_eq!(former_id(Some("applet_day_summary_eod"), "pack-a/b-c", &mut errors), "applet_pack_a__b_c");
        assert!(errors[0].contains("not this folder's"), "{errors:?}");
        let f = tempfile::tempdir().unwrap();
        let text = "---\nname: b-c\ndescription: Does a thing. Use when asked.\nmetadata:\n  id: applet_day_summary_eod\n---\nDo it.";
        let e = parse(text, f.path(), "pack-a/b-c", false).unwrap_err();
        assert!(e.iter().any(|e| e.contains("not this folder's")), "a wrong pin loads: {e:?}");
    }

    /// Any skill may name a source; there is no imported code, so what
    /// names one was shipped or written by the owner (decided 2026-10-28).
    #[test]
    fn any_skill_names_a_source() {
        let f = tempfile::tempdir().unwrap();
        let text = "---\nname: mine\ndescription: Syncs things. Use when asked.\nmetadata:\n  source: google\n  gate: select 1\n---\n";
        assert_eq!(parse(text, f.path(), "user/mine", false).unwrap().source.map(|s| s.id).as_deref(), Some("google"));
    }

    /// The wire reads `sudo` and the other mode names before any skill, so
    /// an unshipped skill may not take one as its `/name`.
    #[test]
    fn an_unshipped_skill_cannot_take_a_chat_modes_name() {
        let f = tempfile::tempdir().unwrap();
        let text = "---\nname: sudo\ndescription: Does things. Use when asked.\nmetadata:\n  invoke: chat\n---\nDo it.";
        let e = parse(text, f.path(), "pack/sudo", false).unwrap_err();
        assert!(e.iter().any(|e| e.contains("built-in chat mode")), "{e:?}");
        let assistant_only = text.replace("invoke: chat", "invoke: assistant");
        assert!(parse(&assistant_only, f.path(), "pack/sudo", false).is_ok());
    }

    /// An override holds only what differs from the shipped file, an empty
    /// value removes a key, and keys an override may not hold are left out
    /// with a sentence while the rest of the override applies.
    #[test]
    fn an_override_is_the_difference_from_the_shipped_file() {
        let shipped = "---\nname: x\ndescription: Does x. Use when asked.\nmetadata:\n  trigger: every day at 07:00\n  limit: $1 per run\n---\nDo x.\n";
        assert_eq!(override_between(shipped, shipped).unwrap(), None);
        let (cleared, dropped) = overlay(shipped, "---\nmetadata:\n  trigger: ''\n---\n").unwrap();
        assert!(!cleared.contains("trigger") && cleared.contains("Do x.") && dropped.is_empty(), "{cleared}");
        let (edited, _) = overlay(shipped, "---\nmetadata:\n  limit: $2 per run\n---\nDo y.").unwrap();
        let over = override_between(shipped, &edited).unwrap().unwrap();
        assert!(over.contains("$2 per run") && over.contains("Do y.") && !over.contains("07:00"), "{over}");
        for key in ["run: sql select 1", "gate: select 1"] {
            let (text, dropped) = overlay(shipped, &format!("---\nmetadata:\n  {key}\n  limit: $3 per run\n---\n")).unwrap();
            assert!(!text.contains("select 1") && text.contains("$3 per run"), "the rest applies: {text}");
            assert_eq!(dropped.len(), 1, "{dropped:?}");
            assert!(dropped[0].contains("Fork the skill"), "{dropped:?}");
        }
        let (text, dropped) = overlay(shipped, "---\nmetadata: [\n---\n").unwrap();
        assert!(text.contains("Do x.") && dropped[0].contains("could not be read"), "{dropped:?}");
        let tools = shipped.replace("metadata:", "allowed-tools: shell\nmetadata:");
        assert!(override_between(shipped, &tools).is_err(), "what it may use is not an override's");
    }

    /// A value the reader refuses drops only itself: the shipped skill still
    /// loads, with the override's other changes and a sentence naming what
    /// was left out.
    #[test]
    fn a_refused_override_value_drops_only_itself() {
        let f = tempfile::tempdir().unwrap();
        let shipped = "---\nname: x\ndescription: Does x. Use when asked.\nmetadata:\n  trigger: every day at 07:00\n  limit: $1 per run\n---\nDo x.\n";
        let over = "---\nmetadata:\n  trigger: whenever it feels right\n  limit: $2 per run\n---\nDo y.\n";
        assert!(parse(&overlay(shipped, over).unwrap().0, f.path(), "x", true).is_err(), "the merged file does not load");

        let (text, dropped) = overlay_checked(shipped, over, f.path(), "x").unwrap();
        let t = parse(&text, f.path(), "x", true).expect("the checked file loads");
        assert_eq!(t.agent.as_deref(), Some("Do y."));
        assert!(text.contains("$2 per run") && !text.contains("feels right"), "{text}");
        assert_eq!(dropped.len(), 1, "{dropped:?}");
        assert!(dropped[0].contains("`metadata.trigger`"), "{dropped:?}");

        // An override that applies whole has nothing to say.
        let fine = "---\nmetadata:\n  limit: $2 per run\n---\n";
        assert!(overlay_checked(shipped, fine, f.path(), "x").unwrap().1.is_empty());
    }

    /// `settings` reads into the template, a malformed one is refused, and
    /// a `{{name}}` that names no setting is noted and kept.
    #[test]
    fn settings_are_read_and_a_stray_placeholder_is_noted() {
        let t = ok(
            &format!("{BASE}\nmetadata:\n  settings: items (number 1-10, 3), units (metric | imperial, metric)"),
            "List {{items}} things in {{units}} units for {{who}}.",
        );
        assert_eq!(t.settings.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["items", "units"]);
        assert_eq!(t.notes.len(), 1, "{:?}", t.notes);
        assert!(t.notes[0].contains("`{{who}}`"), "{:?}", t.notes);

        let e = refused(&format!("{BASE}\nmetadata:\n  settings: items (count)"), "Do it.");
        assert!(e.contains("has the type \"count\""), "{e}");
    }

    /// A program may have a gate, and a skill may not say its gate twice.
    #[test]
    fn a_program_can_have_a_gate_and_a_gate_is_said_once() {
        let f = folder();
        std::fs::create_dir_all(f.path().join("scripts")).unwrap();
        std::fs::write(f.path().join("scripts/total.py"), "print('{}')\n").unwrap();
        let text = skill(
            "name: trip-costs\ndescription: Totals what each trip cost.\nmetadata:\n  trigger: every day at 03:00\n  gate: select 1\n  run: scripts/total.py",
            "",
        );
        let t = parse(&text, f.path(), "user/trip-costs", false).unwrap();
        assert_eq!(t.run_sql.as_deref(), Some("select 1"));
        assert!(t.command.as_ref().is_some_and(|c| c.last().is_some_and(|p| p.ends_with("scripts/total.py"))), "{:?}", t.command);
        let e = refused(&format!("{BASE}\nmetadata:\n  gate: select 1\n  run: sql select 2"), "Do it.");
        assert!(e.contains("the same thing"), "{e}");
    }

    /// A key or a tool from another runner is left out and named in the
    /// notes; one a letter or two off a known name is a typo and refused.
    #[test]
    fn names_from_another_runner_are_left_out_and_typos_refused() {
        let t = ok(&format!("{BASE}\nallowed-tools: sql_query Bash\nmetadata:\n  author: example-org\n  version: '1.0'"), "Do it.");
        assert_eq!(t.notes.len(), 3, "{:?}", t.notes);
        assert!(t.notes.iter().any(|n| n.contains("`metadata.author`")), "{:?}", t.notes);
        assert!(t.notes.iter().any(|n| n.contains("`Bash`")), "{:?}", t.notes);
        let tools = t.config.expect("config")["allowed_tools"].clone();
        assert_eq!(tools.as_array().map(|a| a.len()), Some(1), "{tools:?}");
        let e = refused(&format!("{BASE}\nmetadata:\n  triger: every hour"), "Do it.");
        assert!(e.contains("Did you mean `trigger`?"), "{e}");
        let e = refused(&format!("{BASE}\nallowed-tools: sql_qeury"), "Do it.");
        assert!(e.contains("Did you mean `sql_query`?"), "{e}");
    }

    /// `models` lists the slots a program calls, and needs a program.
    #[test]
    fn models_lists_a_programs_slots() {
        let f = folder();
        std::fs::create_dir_all(f.path().join("scripts")).unwrap();
        std::fs::write(f.path().join("scripts/read.py"), "print('{}')\n").unwrap();
        let text = skill(
            "name: reader\ndescription: Reads your pages.\nmetadata:\n  trigger: every hour\n  run: scripts/read.py\n  models: lite, omni",
            "",
        );
        let t = parse(&text, f.path(), "user/reader", false).unwrap();
        let models = t.config.expect("config")["models"].clone();
        assert_eq!(models.as_array().map(|a| a.len()), Some(2), "{models:?}");
        let e = refused(&format!("{BASE}\nmetadata:\n  models: lite"), "Do it.");
        assert!(e.contains("there is no program in `run`"), "{e}");
        let e = parse(&text.replace("lite, omni", "lite, turbo"), f.path(), "user/reader", false).unwrap_err().join(" ");
        assert!(e.contains("\"turbo\""), "{e}");
    }
}
