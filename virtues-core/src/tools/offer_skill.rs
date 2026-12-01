//! `offer_skill`: chat offers a skill the owner starts with `/name`.
//!
//! `use_skill` loads a skill into the calling turn, inside that turn's
//! limits. A skill whose `invoke` is `chat` alone, such as deep-research,
//! runs as a turn of its own with its own model, tools and ceilings, which
//! only the owner starts. This tool lets chat say a request fits one: the
//! call shows a card under the reply with one button, and the tap sends
//! `/name <request>` as the owner's next message, the same message typing it
//! would send. Nothing runs until then.
//!
//! The turn ends at the card (`agent::turn::needs_user`), as it does at a
//! `show` next step.

use super::executor::{ToolError, ToolResult};
use crate::api::chat_skills::{ADMIN_SKILL, CREATE_SKILL};
use crate::skill_templates::ChatSkill;
use virtues_registry::tools::OfferEntry;

pub(crate) const TOOL: &str = "offer_skill";

/// The longest `request` the button sends. A request is a sentence or a
/// paragraph; anything longer is the model writing the skill's work for it.
const MAX_REQUEST_CHARS: usize = 2_000;
const MAX_REASON_CHARS: usize = 300;

/// The skills chat may offer: those `/name` starts that chat cannot load
/// with `use_skill`. Not admin, which the owner picks on purpose, and not
/// new-skill, since chat writes a skill itself with the `skill` tool. A name
/// is the first skill that has it, the shipped one.
fn offerable() -> Vec<ChatSkill> {
    let loadable: std::collections::HashSet<String> =
        crate::skill_templates::assistant_skills().into_iter().map(|s| s.name).collect();
    let mut seen = std::collections::HashSet::new();
    crate::skill_templates::chat_skills()
        .into_iter()
        .filter(|s| seen.insert(s.name.clone()))
        .filter(|s| s.name != ADMIN_SKILL && s.name != CREATE_SKILL && !loadable.contains(&s.name))
        .collect()
}

/// The tool for chat, listing every skill it may offer, or none when there
/// is no such skill.
pub(crate) fn definition() -> Option<serde_json::Value> {
    let skills = offerable();
    if skills.is_empty() {
        return None;
    }
    let entries: Vec<OfferEntry> =
        skills.iter().map(|s| OfferEntry { name: &s.name, description: &s.description }).collect();
    Some(super::llm_definition(virtues_registry::tools::offer_skill_tool(&entries)))
}

pub(crate) async fn execute(pool: &sqlx::PgPool, arguments: &serde_json::Value) -> Result<ToolResult, ToolError> {
    let text = |k: &str| arguments.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty());
    let name = text("name").ok_or_else(|| ToolError::InvalidParameters("name is required".into()))?;
    let request = text("request").ok_or_else(|| {
        ToolError::InvalidParameters("request is required: what the skill should do, complete on its own".into())
    })?;
    let reason = text("reason")
        .ok_or_else(|| ToolError::InvalidParameters("reason is required: one sentence on why this needs the skill".into()))?;
    if request.chars().count() > MAX_REQUEST_CHARS {
        return Err(ToolError::InvalidParameters(format!(
            "request is longer than {MAX_REQUEST_CHARS} characters. Say what to do in a paragraph at most; the skill does the work."
        )));
    }
    let skill = offerable()
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| ToolError::InvalidParameters(format!("{name} is not a skill chat can offer")))?;
    // A skill turned off is out of the composer's `/` menu, so its `/name`
    // would reach the chat as plain text.
    let off = crate::api::chat_skills::off_skills(pool)
        .await
        .map_err(|e| ToolError::ExecutionFailed(format!("could not read which skills are off: {e}")))?;
    if off.contains(&skill.skill_id) {
        return Err(ToolError::InvalidParameters(format!(
            "{name} is turned off on its Skills page, so don't offer it. Answer with what you have."
        )));
    }
    Ok(ToolResult::success(offer(&skill, request, reason)))
}

/// The card: a question, why it comes up with what the run may take, and
/// the one button and the message it sends.
fn offer(skill: &ChatSkill, request: &str, reason: &str) -> serde_json::Value {
    let label = skill.name.replace('-', " ");
    let turn = crate::api::chat_skills::turn_named(&skill.name);
    let mut context: String = reason.chars().take(MAX_REASON_CHARS).collect();
    if let Some(t) = &turn {
        if !context.ends_with(['.', '?', '!']) {
            context.push('.');
        }
        context.push_str(&format!(
            " It can take up to {} minutes and spend up to {}.",
            t.max_minutes,
            dollars(t.max_cost_usd)
        ));
    }
    serde_json::json!({
        "kind": "offer",
        "skill": skill.name,
        "title": format!("Run {label} on this?"),
        "context": context,
        "button": format!("Start {label}"),
        "message": format!("/{} {request}", skill.name),
        // The agent loop ends the turn here (agent::turn::needs_user).
        "ends_turn": true,
        "note": "shown as a card under your reply with one button; nothing runs unless the owner taps it, \
                 and your turn ends here",
    })
}

/// `$10`, or `$2.50` when there are cents.
fn dollars(usd: f64) -> String {
    if usd.fract() == 0.0 {
        format!("${usd:.0}")
    } else {
        format!("${usd:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn research() -> ChatSkill {
        ChatSkill {
            name: "deep-research".into(),
            skill_id: "skill_deep_research".into(),
            description: "Investigates, then writes a cited report to a page.".into(),
            body: "Plan first.".into(),
            tools: None,
            max_cost_usd: Some(10.0),
            max_minutes: Some(25),
            deep: true,
            icon: None,
            shipped: true,
            files: vec![],
        }
    }

    #[test]
    fn the_button_sends_the_skill_and_the_request() {
        let o = offer(&research(), "Research how tide pools recover after storms", "This needs more sources than a reply checks");
        assert_eq!(o["message"], "/deep-research Research how tide pools recover after storms");
        assert_eq!(o["button"], "Start deep research");
        assert_eq!(o["title"], "Run deep research on this?");
        assert_eq!(o["ends_turn"], true);
        assert!(o["context"].as_str().unwrap().starts_with("This needs more sources than a reply checks."));
    }

    #[test]
    fn dollars_drop_zero_cents() {
        assert_eq!(dollars(10.0), "$10");
        assert_eq!(dollars(2.5), "$2.50");
    }

    /// The shipped catalog offers deep research and nothing chat can load
    /// itself, nor admin or new-skill.
    #[test]
    fn the_shipped_catalog_offers_deep_research_alone() {
        let names: Vec<String> = offerable().into_iter().filter(|s| s.shipped).map(|s| s.name).collect();
        assert_eq!(names, vec!["deep-research".to_string()]);
    }
}
