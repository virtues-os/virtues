//! `use_skill`: the assistant loads a skill into the turn that calls it.
//!
//! The Agent Skills spec loads a skill in three stages: its name and
//! description up front, its body when it is used, and its other files when
//! the body asks for them. Chat lists the skills whose `invoke` includes
//! `assistant` in the tool's description ([`definition`]); a call with a name
//! returns that skill's prompt, which the model follows with the turn's own
//! tools; a call with `file` returns one file from its `references/` or
//! `assets/`. A skill's own turn or run, whose prompt is already loaded,
//! gets the tool for its files alone ([`own_files_definition`]).
//!
//! The prompt runs inside the calling turn's limits. A skill's `limit`,
//! `model` and `allowed-tools` shape the turns and runs it starts itself,
//! not a turn that loads it.

use super::executor::{ToolError, ToolResult};
use crate::skill_templates::UsableSkill;
use virtues_registry::tools::UsableEntry;

pub(crate) const TOOL: &str = "use_skill";

/// The largest file `use_skill` returns. A reference longer than this is
/// more than a turn should carry; split it into files the prompt names.
const MAX_FILE_BYTES: u64 = 64 * 1024;

fn entry(a: &UsableSkill) -> UsableEntry<'_> {
    UsableEntry { name: &a.name, description: &a.description, files: &a.files }
}

/// The tool for chat, listing every skill the assistant may load, or none
/// when there is no such skill.
pub(crate) fn definition() -> Option<serde_json::Value> {
    let skills = crate::skill_templates::assistant_skills();
    if skills.is_empty() {
        return None;
    }
    let entries: Vec<UsableEntry> = skills.iter().map(entry).collect();
    Some(super::llm_definition(virtues_registry::tools::use_skill_tool(&entries)))
}

/// The tool for a skill's own run, by its row id, when its folder has
/// files.
pub(crate) fn own_files_definition_for_id(skill_id: &str) -> Option<serde_json::Value> {
    let dir = crate::skill_templates::dir_for_skill_id(skill_id)?;
    own_files_definition(dir.rsplit('/').next()?)
}

/// The tool for a skill's own turn or run, when its folder has files.
pub(crate) fn own_files_definition(name: &str) -> Option<serde_json::Value> {
    let skill = crate::skill_templates::usable_skill_named(name)?;
    if skill.files.is_empty() {
        return None;
    }
    Some(super::llm_definition(virtues_registry::tools::skill_files_tool(&entry(&skill))))
}

/// `own` is the skill whose turn or run this is, which may read only its
/// own files; elsewhere (chat) only a skill offered to the assistant loads
/// or has its files read.
pub(crate) async fn execute(pool: &sqlx::PgPool, arguments: &serde_json::Value, own: Option<&str>) -> Result<ToolResult, ToolError> {
    let name = arguments
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or_else(|| ToolError::InvalidParameters("name is required".into()))?;
    let file = arguments.get("file").and_then(|v| v.as_str()).map(str::trim).filter(|f| !f.is_empty());
    if let Some(own) = own {
        if name != own || file.is_none() {
            return Err(ToolError::InvalidParameters(format!(
                "In {own}'s turn, use_skill reads only {own}'s own files, by name and file."
            )));
        }
    }
    let mut skill = crate::skill_templates::usable_skill_named(name)
        .ok_or_else(|| ToolError::InvalidParameters(format!("there is no skill named {name} with a prompt")))?;
    if own.is_none() && !skill.for_assistant {
        return Err(not_for_assistant(&skill));
    }
    match file {
        Some(file) => read_file(&skill, file),
        None => {
            if let Some(id) = skill.skill_id.as_deref() {
                skill.body = crate::skill_templates::fill_settings(pool, id, &skill.settings, &skill.body)
                    .await
                    .map_err(|e| ToolError::ExecutionFailed(format!("could not read the skill's settings: {e}")))?;
            }
            load(&skill)
        }
    }
}

fn not_for_assistant(skill: &UsableSkill) -> ToolError {
    ToolError::InvalidParameters(format!(
        "{} is not one the assistant loads. The owner starts it with /{} in the composer, or it runs on its own.",
        skill.name, skill.name
    ))
}

/// The second stage: the skill's prompt, for the model to follow now.
fn load(skill: &UsableSkill) -> Result<ToolResult, ToolError> {
    if !skill.for_assistant {
        return Err(not_for_assistant(skill));
    }
    let mut next = "Follow these instructions now, in this turn, with the tools you have. Read a listed file with use_skill and its path only when the instructions need it.".to_string();
    if let Some(schema) = &skill.schema {
        next.push_str(&format!(" Its own tables are in schema {schema}: name them {schema}.<table> in this turn."));
    }
    Ok(ToolResult::success(serde_json::json!({
        "skill": skill.name,
        "instructions": skill.body,
        "files": skill.files,
        "next": next,
    })))
}

/// The third stage: one of the skill's listed files, as text. Only a path
/// the reader listed is read, so nothing outside the folder can be named.
fn read_file(skill: &UsableSkill, file: &str) -> Result<ToolResult, ToolError> {
    if !skill.files.iter().any(|f| f == file) {
        let listed = if skill.files.is_empty() { "none".to_string() } else { skill.files.join(", ") };
        return Err(ToolError::InvalidParameters(format!(
            "{} has no file {file}. Its files: {listed}.",
            skill.name
        )));
    }
    let path = skill.folder.join(file);
    // The listing skipped links, but a file can be swapped for one after the
    // catalog loaded: what is read must still be a file inside the folder.
    let inside = match (std::fs::canonicalize(&path), std::fs::canonicalize(&skill.folder)) {
        (Ok(p), Ok(root)) => p.starts_with(root) && std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()),
        _ => false,
    };
    if !inside {
        return Err(ToolError::ExecutionFailed(format!("{file} is not a file inside {}'s folder", skill.name)));
    }
    let size = std::fs::metadata(&path)
        .map_err(|e| ToolError::ExecutionFailed(format!("{file} could not be read: {e}")))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(ToolError::ExecutionFailed(format!(
            "{file} is {size} bytes, more than the {MAX_FILE_BYTES} a turn reads. Answer without it, or ask the owner to split it."
        )));
    }
    let bytes = std::fs::read(&path).map_err(|e| ToolError::ExecutionFailed(format!("{file} could not be read: {e}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| ToolError::ExecutionFailed(format!("{file} is not text, so it cannot be read into the turn")))?;
    Ok(ToolResult::success(serde_json::json!({
        "skill": skill.name,
        "file": file,
        "text": text,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn water(folder: &std::path::Path, for_assistant: bool) -> UsableSkill {
        std::fs::create_dir_all(folder.join("references")).unwrap();
        std::fs::write(folder.join("references/units.md"), "One glass is 250 ml.").unwrap();
        std::fs::write(folder.join("SKILL.md"), "---\nname: water\n---\nsecret").unwrap();
        UsableSkill {
            name: "water".into(),
            description: "Tracks glasses of water. Use when someone says they drank water.".into(),
            body: "Log what they drank in the drinks table.".into(),
            files: vec!["references/units.md".into()],
            folder: folder.to_path_buf(),
            for_assistant,
            schema: Some("water".into()),
            skill_id: None,
            settings: Vec::new(),
        }
    }

    #[test]
    fn loading_returns_the_prompt_and_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let r = load(&water(dir.path(), true)).unwrap();
        assert!(r.success);
        assert_eq!(r.data["instructions"], "Log what they drank in the drinks table.");
        assert_eq!(r.data["files"][0], "references/units.md");
        assert!(r.data["next"].as_str().unwrap().contains("water.<table>"), "{}", r.data["next"]);

        let e = load(&water(dir.path(), false)).unwrap_err().to_string();
        assert!(e.contains("/water"), "{e}");
    }

    /// Only a listed path is read, so `..`, an absolute path or the folder's
    /// own SKILL.md cannot be named.
    #[test]
    fn a_file_is_read_only_when_listed() {
        let dir = tempfile::tempdir().unwrap();
        let a = water(dir.path(), true);
        let r = read_file(&a, "references/units.md").unwrap();
        assert_eq!(r.data["text"], "One glass is 250 ml.");
        for bad in ["SKILL.md", "../SKILL.md", "/etc/hosts", "references/../SKILL.md"] {
            let e = read_file(&a, bad).unwrap_err().to_string();
            assert!(e.contains("has no file"), "{bad}: {e}");
        }
    }

    #[test]
    fn a_large_or_binary_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = water(dir.path(), true);
        std::fs::write(dir.path().join("references/big.md"), vec![b'a'; MAX_FILE_BYTES as usize + 1]).unwrap();
        std::fs::write(dir.path().join("references/pic.png"), [0xff, 0xd8, 0xff, 0x00]).unwrap();
        a.files.extend(["references/big.md".into(), "references/pic.png".into()]);
        assert!(read_file(&a, "references/big.md").unwrap_err().to_string().contains("more than"));
        assert!(read_file(&a, "references/pic.png").unwrap_err().to_string().contains("not text"));
    }

    /// Chat's tool names each skill with its description and files; an
    /// skill's own turn gets a tool that only reads its files.
    #[test]
    fn the_definitions_list_names_descriptions_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let a = water(dir.path(), true);
        let chat = super::super::llm_definition(virtues_registry::tools::use_skill_tool(&[entry(&a)]));
        let text = chat["function"]["description"].as_str().unwrap();
        assert!(text.contains("- water: Tracks glasses of water."), "{text}");
        assert!(!text.contains("references/units.md"), "loading lists the files: {text}");
        assert_eq!(chat["function"]["parameters"]["properties"]["name"]["enum"][0], "water");
        assert_eq!(chat["function"]["name"], TOOL);

        let own = super::super::llm_definition(virtues_registry::tools::skill_files_tool(&entry(&a)));
        let text = own["function"]["description"].as_str().unwrap();
        assert!(text.contains("Files: references/units.md."), "{text}");
        assert_eq!(own["function"]["parameters"]["required"], serde_json::json!(["name", "file"]));
        assert_eq!(own["function"]["parameters"]["properties"]["file"]["enum"][0], "references/units.md");
    }

    /// The four shipped chat skills are also the assistant's, so chat on
    /// any box lists them, and so are new-skill, which holds the guide the
    /// skill tool's setup sends chat to, and about-virtues, which chat's
    /// prompt tells it to load when asked about the app; deep research and
    /// the code skills are not. A loaded prompt has its settings filled in.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn chat_lists_the_shipped_skills_the_assistant_may_load(pool: sqlx::PgPool) {
        let def = definition().expect("shipped skills are loadable");
        let names = def["function"]["parameters"]["properties"]["name"]["enum"].as_array().unwrap().clone();
        for name in ["meeting-prep", "morning-brief", "trip-planner", "weekly-review", "new-skill", "about-virtues"] {
            assert!(names.contains(&serde_json::json!(name)), "{name} is not listed: {names:?}");
            let r = execute(&pool, &serde_json::json!({ "name": name }), None).await.unwrap();
            let instructions = r.data["instructions"].as_str().unwrap();
            assert!(!instructions.is_empty(), "{name}");
            // new-skill shows `{{items}}` as an example; the briefs have
            // settings of their own.
            if name != "new-skill" {
                assert!(!instructions.contains("{{"), "{name} has a setting left unfilled");
            }
        }
        for name in ["deep-research", "wiki-maintainer", "day-summary-eod"] {
            assert!(!names.contains(&serde_json::json!(name)), "{name} is listed");
        }
        // A skill's own turn reads its own files and nothing of another's.
        let e = execute(&pool, &serde_json::json!({ "name": "meeting-prep" }), Some("weekly-review")).await.unwrap_err().to_string();
        assert!(e.contains("only weekly-review's own files"), "{e}");
    }
}
