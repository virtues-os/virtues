//! Rewriting skill files saved before the rename to skills.
//!
//! Migration 0128 renamed the tables (`app_applets` to `app_skills` and the
//! rest) and each skill's own schema (`applet_<name>` to `skill_<name>`), and
//! migration 0134 the columns `applet_id` and `applet_run_id`.
//! A skill saved on a server names them in its text: a `gate`, a prompt, a
//! view's queries, a table file. A skill may also name its own id from before
//! ids were names, such as a cooldown that reads its runs for
//! `'applet_user__workout_nudge'`, and its `allowed-tools` may list the tools
//! by their names before the rename (`applet`, `use_applet`,
//! `update_applet_memory`). This pass rewrites those names once in the
//! state root, keeping a copy of each file it changes under
//! [`COPIES_DIR`], so a person can see what changed and put a file back.
//!
//! A `SKILL.md` saved before `gate` existed may hold its gate in `run`, as
//! `run: sql …` or as a `.sql` file under `scripts/`. The reader takes SQL
//! only from `gate`, so the pass moves it there ([`gate_from_run`]) and
//! leaves the `.sql` file in the folder.
//!
//! A schema is matched only where SQL uses it as one: qualifying a table
//! (`applet_x.meals`), after `SCHEMA`, as a `search_path`, or compared with
//! `table_schema` or `nspname`. An id in prose is left alone. The pass is
//! idempotent, because the rewritten text no longer matches any rule, and it
//! runs before every reconcile, so a file restored from a backup taken before
//! the rename is rewritten the next time the server reconciles.
//!
//! A table file changed only by the rename keeps its applied version:
//! [`before_rename`] turns the text back, and `tools::skill_schema` accepts
//! the file when that gives the checksum it recorded.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// Where the copies of rewritten files go, under the state root. The catalog
/// skips folders whose names start with a dot.
pub const COPIES_DIR: &str = ".before-skill-rename";

/// Files larger than this are not a skill's text.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// The kinds of file a skill's text is in.
const TEXT_EXTENSIONS: &[&str] = &["md", "html", "sql", "js", "mjs", "py", "sh", "txt", "json"];

static TABLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bapp_applet(s|_runs|_run_outputs|_run_requests|_schema_migrations)\b").expect("static regex")
});
static COLUMNS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bapplet_(run_)?id\b").expect("static regex"));
static QUALIFIED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\bapplet_([a-z0-9_]+)\.([a-z_"])"#).expect("static regex"));
static AFTER_SCHEMA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(schema\s+(?:if\s+not\s+exists\s+)?)applet_([a-z0-9_]+)").expect("static regex")
});
static COMPARED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b((?:table_schema|nspname|schemaname)\s*=\s*')applet_([a-z0-9_]+)").expect("static regex")
});
static SEARCH_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(search_path\s*(?:=|to)\s*)applet_([a-z0-9_]+)").expect("static regex")
});

static ALLOWED_TOOLS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^(\s*allowed-tools:)(.*)$").expect("static regex"));
static OLD_TOOL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|\s)(applet|use_applet|update_applet_memory)(\s|$)").expect("static regex"));

static BACK_TABLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bapp_skill(s|_runs|_run_outputs|_run_requests|_schema_migrations)\b").expect("static regex")
});
static BACK_SCHEMA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bskill_([a-z0-9_]+)").expect("static regex"));

/// `text` with the old table and schema names replaced, and each skill's
/// former id, quoted, replaced by its id. `ids` pairs a former id with its id.
pub fn rename_in_text(text: &str, ids: &[(String, String)]) -> String {
    let mut out = text.to_string();
    // Ids first, while they are still whole: a shipped skill's former id is
    // also its old schema's name.
    for (former, id) in ids {
        for q in ['\'', '"'] {
            out = out.replace(&format!("{q}{former}{q}"), &format!("{q}{id}{q}"));
        }
    }
    let out = TABLES.replace_all(&out, "app_skill$1");
    // The columns migration 0134 renamed: applet_id and applet_run_id.
    let out = COLUMNS.replace_all(&out, "skill_${1}id");
    let out = QUALIFIED.replace_all(&out, "skill_$1.$2");
    let out = AFTER_SCHEMA.replace_all(&out, "${1}skill_$2");
    let out = COMPARED.replace_all(&out, "${1}skill_$2");
    let out = SEARCH_PATH.replace_all(&out, "${1}skill_$2");
    let out = ALLOWED_TOOLS.replace_all(&out, |c: &regex::Captures| format!("{}{}", &c[1], renamed_tools(&c[2])));
    out.into_owned()
}

/// A tool list with the tools' names before the rename replaced.
fn renamed_tools(list: &str) -> String {
    // Twice, because a match takes the space after a name and so hides a
    // second old name right behind it.
    let once = OLD_TOOL.replace_all(list, |c: &regex::Captures| format!("{}{}{}", &c[1], new_tool(&c[2]), &c[3]));
    OLD_TOOL
        .replace_all(&once, |c: &regex::Captures| format!("{}{}{}", &c[1], new_tool(&c[2]), &c[3]))
        .into_owned()
}

fn new_tool(old: &str) -> &'static str {
    match old {
        "applet" => "skill",
        "use_applet" => "use_skill",
        _ => "update_skill_memory",
    }
}

/// `text` with the new table names and every `skill_` word turned back, for
/// comparing a rewritten table file with the checksum recorded before the
/// rename. It is exact for a file whose only change was the rename and that
/// used no `skill_` word of its own.
pub fn before_rename(text: &str) -> String {
    let out = BACK_TABLES.replace_all(text, "app_applet$1");
    BACK_SCHEMA.replace_all(&out, "applet_$1").into_owned()
}

/// Rewrite every skill's text under `root`, the state root. Returns how many
/// files changed. A file that cannot be read, copied or written is logged and
/// left as it is.
pub fn rewrite_state_root(root: &Path) -> usize {
    let folders = skill_folders(root);
    let ids: Vec<(String, String)> = folders
        .iter()
        .map(|dir| (super::skill::former_id_for_dir(dir), super::skill::id_for_dir(dir)))
        .filter(|(former, id)| former != id)
        .collect();
    let mut changed = 0;
    for dir in &folders {
        for file in text_files(&root.join(dir)) {
            match rewrite_file(root, &file, &ids) {
                Ok(true) => changed += 1,
                Ok(false) => {}
                Err(e) => tracing::warn!(file = %file.display(), error = %e, "could not rewrite a skill file for the rename"),
            }
        }
    }
    if changed > 0 {
        tracing::info!(changed, copies = %root.join(COPIES_DIR).display(), "rewrote skill files saved before the rename to skills");
    }
    changed
}

/// The folders under `root` that hold a skill, as paths relative to it: one
/// level down, or two inside a namespace folder such as `user/` or
/// `overrides/`. Dot folders are skipped.
fn skill_folders(root: &Path) -> Vec<String> {
    let is_skill = |p: &Path| p.join("SKILL.md").is_file() || p.join("manifest.toml").is_file();
    let mut out = Vec::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !entry.path().is_dir() {
            continue;
        }
        if is_skill(&entry.path()) {
            out.push(name);
            continue;
        }
        for inner in std::fs::read_dir(entry.path()).into_iter().flatten().flatten() {
            let inner_name = inner.file_name().to_string_lossy().into_owned();
            if !inner_name.starts_with('.') && is_skill(&inner.path()) {
                out.push(format!("{name}/{inner_name}"));
            }
        }
    }
    out.sort();
    out
}

/// The text files in a skill folder, at any depth, skipping dot entries.
fn text_files(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file()
                && meta.len() <= MAX_BYTES
                && path.extension().and_then(|e| e.to_str()).is_some_and(|e| TEXT_EXTENSIONS.contains(&e))
            {
                out.push(path);
            }
        }
    }
    out
}

/// A `SKILL.md`'s text with a gate written in `run` moved to `gate`: the SQL
/// after `run: sql`, or the text of the `.sql` file `run` names in `folder`.
/// `None` when `run` holds no SQL or its file cannot be read, and when the
/// file already has a `gate`, since only its author can say which to keep.
fn gate_from_run(text: &str, folder: &Path) -> Option<String> {
    let run = super::key_value(text, "run")?;
    let run = run.trim();
    let sql = match run.strip_prefix("sql ") {
        Some(sql) => sql.to_string(),
        None if run.starts_with("scripts/") && run.ends_with(".sql") && !run.contains("..") => {
            std::fs::read_to_string(folder.join(run)).ok()?
        }
        None => return None,
    };
    if super::key_value(text, "gate").is_some() {
        return None;
    }
    super::with_keys(text, &[("run", None), ("gate", Some(sql.trim().to_string()))]).ok()
}

/// Rewrite one file when the rename changes it, keeping the first copy of it
/// under [`COPIES_DIR`]. Whether it changed.
fn rewrite_file(root: &Path, file: &Path, ids: &[(String, String)]) -> std::io::Result<bool> {
    let Ok(text) = std::fs::read_to_string(file) else {
        // Not UTF-8: not text this pass knows how to read.
        return Ok(false);
    };
    // The gate moves first, so the rename below also reaches SQL that came
    // from a `.sql` file the pass has not rewritten yet.
    let moved = match (file.file_name(), file.parent()) {
        (Some(name), Some(folder)) if name == "SKILL.md" => gate_from_run(&text, folder),
        _ => None,
    };
    let renamed = rename_in_text(moved.as_deref().unwrap_or(&text), ids);
    if renamed == text {
        return Ok(false);
    }
    let rel = file.strip_prefix(root).map_err(|e| std::io::Error::other(e.to_string()))?;
    let copy = root.join(COPIES_DIR).join(rel);
    if !copy.exists() {
        if let Some(parent) = copy.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(file, &copy)?;
    }
    let tmp = file.with_extension("skill-rename.tmp");
    std::fs::write(&tmp, &renamed)?;
    std::fs::rename(&tmp, file)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> Vec<(String, String)> {
        vec![("applet_user__tea_log".into(), "tea-log".into())]
    }

    #[test]
    fn tables_schemas_and_its_own_id_are_renamed_and_prose_is_not() {
        let gate = "select 1 from applet_tea_log.cups c where not exists (select 1 from app_applet_runs r \
                    where r.applet_id = 'applet_user__tea_log' and r.status = 'success')";
        assert_eq!(
            rename_in_text(gate, &ids()),
            "select 1 from skill_tea_log.cups c where not exists (select 1 from app_skill_runs r \
             where r.skill_id = 'tea-log' and r.status = 'success')"
        );
        let ddl = "CREATE SCHEMA IF NOT EXISTS applet_tea_log;\nCREATE TABLE IF NOT EXISTS applet_tea_log.cups (id int);";
        assert_eq!(
            rename_in_text(ddl, &[]),
            "CREATE SCHEMA IF NOT EXISTS skill_tea_log;\nCREATE TABLE IF NOT EXISTS skill_tea_log.cups (id int);"
        );
        assert_eq!(
            rename_in_text("select * from information_schema.tables where table_schema = 'applet_tea_log'", &[]),
            "select * from information_schema.tables where table_schema = 'skill_tea_log'"
        );
        assert_eq!(rename_in_text("SET search_path = applet_tea_log", &[]), "SET search_path = skill_tea_log");
        assert_eq!(rename_in_text("select * from app_applets, app_applet_schema_migrations", &[]), "select * from app_skills, app_skill_schema_migrations");
        assert_eq!(
            rename_in_text("allowed-tools: sql_query applet use_applet update_applet_memory\nThe applet tool is named in prose.", &[]),
            "allowed-tools: sql_query skill use_skill update_skill_memory\nThe applet tool is named in prose."
        );
        // An id in prose, a sentence ending on one, and a longer word stay.
        let prose = "This replaced applet_user__tea_log. See app_applets_old and applet_tea_log here.";
        assert_eq!(rename_in_text(prose, &[]), prose);
        // A second pass changes nothing.
        let once = rename_in_text(gate, &ids());
        assert_eq!(rename_in_text(&once, &ids()), once);
    }

    #[test]
    fn a_table_file_turns_back_to_its_text_before_the_rename() {
        let before = "CREATE SCHEMA IF NOT EXISTS applet_tea_log;\nCREATE TABLE applet_tea_log.cups (id int);\n";
        assert_eq!(before_rename(&rename_in_text(before, &[])), before);
    }

    #[test]
    fn the_state_root_is_rewritten_once_with_a_copy_of_each_file_changed() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("user/tea-log");
        std::fs::create_dir_all(folder.join("tables")).unwrap();
        let skill = "---\nname: tea-log\ndescription: Shows the tea you drink.\nmetadata:\n  gate: select 1 from applet_tea_log.cups\n---\nCount the cups.\n";
        std::fs::write(folder.join("SKILL.md"), skill).unwrap();
        std::fs::write(folder.join("tables/0001_schema.sql"), "CREATE SCHEMA IF NOT EXISTS applet_tea_log;").unwrap();
        std::fs::write(folder.join("view.html"), "<p>No SQL here.</p>").unwrap();

        assert_eq!(rewrite_state_root(root.path()), 2);
        assert!(std::fs::read_to_string(folder.join("SKILL.md")).unwrap().contains("skill_tea_log.cups"));
        assert_eq!(
            std::fs::read_to_string(root.path().join(COPIES_DIR).join("user/tea-log/SKILL.md")).unwrap(),
            skill,
            "the copy is the file as it was"
        );
        assert!(!root.path().join(COPIES_DIR).join("user/tea-log/view.html").exists(), "an unchanged file has no copy");
        assert_eq!(rewrite_state_root(root.path()), 0, "a second pass changes nothing");
        assert!(skill_folders(root.path()).iter().all(|d| !d.starts_with('.')), "the copies are not read as skills");
    }

    /// A gate written in `run`, inline or as a `.sql` file, moves to `gate`
    /// and the reader takes the result. A file that already has a `gate` is
    /// left for its author.
    #[test]
    fn a_gate_written_in_run_moves_to_gate() {
        let root = tempfile::tempdir().unwrap();
        let write = |dir: &str, skill: &str| {
            let folder = root.path().join(dir);
            std::fs::create_dir_all(folder.join("scripts")).unwrap();
            std::fs::write(folder.join("SKILL.md"), skill).unwrap();
            folder
        };
        let inline = write(
            "user/tea-reminder",
            "---\nname: tea-reminder\ndescription: Reminds you to drink tea.\nmetadata:\n  trigger: every day at 15:00\n  run: sql select 1 where not exists (select 1 from applet_tea_log.cups)\n---\nRemind me.\n",
        );
        let in_file = write(
            "user/high-readings",
            "---\nname: high-readings\ndescription: Names high heart rate readings.\nmetadata:\n  trigger: every hour\n  run: scripts/high.sql\n---\nSay which.\n",
        );
        std::fs::write(in_file.join("scripts/high.sql"), "select bpm from data_health_heart_rate\nwhere bpm > 100;\n").unwrap();
        let both = "---\nname: both\ndescription: Has both.\nmetadata:\n  trigger: every hour\n  gate: select 1\n  run: sql select 2\n---\nDo it.\n";
        let both_folder = write("user/both", both);

        assert_eq!(rewrite_state_root(root.path()), 2);
        let gate_of = |folder: &Path| {
            let text = std::fs::read_to_string(folder.join("SKILL.md")).unwrap();
            assert_eq!(crate::skill_templates::key_value(&text, "run"), None, "{text}");
            let dir = format!("user/{}", folder.file_name().unwrap().to_str().unwrap());
            assert!(crate::skill_templates::read_skill_md(&text, folder, &dir, false).is_ok(), "the reader takes {text}");
            crate::skill_templates::key_value(&text, "gate")
        };
        assert_eq!(gate_of(&inline).as_deref(), Some("select 1 where not exists (select 1 from skill_tea_log.cups)"));
        assert_eq!(gate_of(&in_file).as_deref(), Some("select bpm from data_health_heart_rate\nwhere bpm > 100;"));
        assert!(in_file.join("scripts/high.sql").is_file(), "the .sql file stays");
        assert_eq!(std::fs::read_to_string(both_folder.join("SKILL.md")).unwrap(), both);
        assert_eq!(rewrite_state_root(root.path()), 0, "a second pass changes nothing");
    }
}
