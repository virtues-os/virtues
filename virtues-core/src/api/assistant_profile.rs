//! Assistant profile API
//!
//! This module provides functions for managing the user's AI assistant preferences.
//! The assistant profile is a singleton table containing AI/agent configuration.

use crate::error::{Error, Result};
use crate::storage::models::AssistantProfile;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// Deserialize a field that must distinguish three states:
///
///   key absent   → `None`         → leave the column alone
///   `null`       → `Some(None)`   → SET the column to NULL
///   `"model-id"` → `Some(Some(_))`→ SET the column to that value
///
/// Plain `Option<String>` cannot do this: serde folds both *absent* and *null*
/// into `None`, so `{"standard_model_id": null}` was silently a no-op and a pinned
/// slot could never be un-pinned. That is exactly what "Virtues default" needs
/// to write — see `ModelSettings.svelte`.
pub(crate) fn double_option<'de, D, T>(de: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Deserialize::deserialize(de).map(Some)
}

/// Request to update assistant profile
///
/// Every field is optional (absent = don't touch). The model slots are
/// *doubly* optional, because clearing a slot back to "Virtues default" means
/// writing NULL, and NULL has to be distinguishable from "not mentioned".
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateAssistantProfileRequest {
    pub assistant_name: Option<String>,
    pub default_agent_id: Option<String>,
    // Model slots. NULL here = "follow the Virtues default" (the cloud slot
    // map, then the compiled floor — see api::model_catalog).
    #[serde(deserialize_with = "double_option")]
    pub lite_model_id: Option<Option<String>>,
    /// `chat_model_id` is what a client from before the Standard/Deep rename
    /// sends for this slot. A phone's bundle outlives a box update, so its
    /// save has to keep landing.
    #[serde(deserialize_with = "double_option", alias = "chat_model_id")]
    pub standard_model_id: Option<Option<String>>,
    #[serde(deserialize_with = "double_option")]
    pub deep_model_id: Option<Option<String>>,
    #[serde(deserialize_with = "double_option")]
    pub image_model_id: Option<Option<String>>,
    pub enabled_tools: Option<serde_json::Value>,
    pub ui_preferences: Option<serde_json::Value>,
    /// The owner's notes on how to be spoken to. An empty or all-whitespace
    /// value clears them (stored as NULL); see `normalize_style_notes`.
    pub style_notes: Option<String>,
    /// Whether your server fills in how long a task takes when a task is
    /// made without a time (`tasks::estimate_duration`).
    pub is_estimating_task_time: Option<bool>,
    /// Whether your server makes suggestions at all
    /// (`suggestions::owner_is_suggesting`).
    pub is_suggesting: Option<bool>,
    /// The voice to speak in, one of `api::voice::VOICES` in any case;
    /// `null` goes back to the first.
    #[serde(deserialize_with = "double_option")]
    pub voice: Option<Option<String>>,
}

/// Longest the style notes may be, in characters. They ride in every chat's
/// system prompt, so they are a paragraph, not a document.
pub const STYLE_NOTES_MAX_CHARS: usize = 1_000;

/// Trim, clear on empty, and cap at `STYLE_NOTES_MAX_CHARS` on a char
/// boundary. The UI enforces the cap too; this is the one a direct API call
/// meets.
pub fn normalize_style_notes(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(STYLE_NOTES_MAX_CHARS).collect())
}

/// Get the assistant profile (singleton row)
///
/// This will always return a profile, as the migration creates an empty row by default.
pub async fn get_assistant_profile(db: &PgPool) -> Result<AssistantProfile> {
    let profile = sqlx::query_as::<_, AssistantProfile>(
        r#"
        SELECT *
        FROM app_assistant_profile
        LIMIT 1
        "#,
    )
    .fetch_one(db)
    .await
    .map_err(|e| Error::Database(format!("Failed to fetch assistant profile: {}", e)))?;

    Ok(profile)
}

/// Update the assistant profile
///
/// Only updates fields that are present in the request (not None).
/// Returns the updated profile.
pub async fn update_assistant_profile(
    db: &PgPool,
    request: UpdateAssistantProfileRequest,
) -> Result<AssistantProfile> {
    // The singleton ID (stored as TEXT)
    let profile_id = "00000000-0000-0000-0000-000000000001";

    // Stored as the voice's listed spelling, so every reader compares it as is.
    let mut request = request;
    if let Some(Some(voice)) = &request.voice {
        let listed = crate::api::voice::pick_voice(Some(voice)).map_err(Error::InvalidInput)?;
        request.voice = Some(Some(listed.to_string()));
    }

    // Build dynamic UPDATE query based on which fields are present
    let mut set_clauses = Vec::new();
    let mut param_idx = 1;

    // Helper macro to add SET clause
    macro_rules! add_field {
        ($field:expr, $name:literal) => {
            if $field.is_some() {
                set_clauses.push(format!("{} = ${}", $name, param_idx));
                param_idx += 1;
            }
        };
    }

    add_field!(request.assistant_name, "assistant_name");
    add_field!(request.default_agent_id, "default_agent_id");
    add_field!(request.lite_model_id, "lite_model_id");
    add_field!(request.standard_model_id, "standard_model_id");
    add_field!(request.deep_model_id, "deep_model_id");
    add_field!(request.image_model_id, "image_model_id");
    add_field!(request.enabled_tools, "enabled_tools");
    add_field!(request.ui_preferences, "ui_preferences");
    add_field!(request.style_notes, "style_notes");
    add_field!(request.is_estimating_task_time, "is_estimating_task_time");
    add_field!(request.is_suggesting, "is_suggesting");
    add_field!(request.voice, "voice");

    if set_clauses.is_empty() {
        // No updates requested, just return current profile
        return get_assistant_profile(db).await;
    }

    let query = format!(
        "UPDATE app_assistant_profile SET {}, updated_at = now() WHERE id = ${} RETURNING *",
        set_clauses.join(", "),
        param_idx
    );

    // Build query with bound parameters (only bind non-None values)
    let mut q = sqlx::query_as::<_, AssistantProfile>(&query);

    if let Some(v) = &request.assistant_name {
        q = q.bind(v);
    }
    if let Some(v) = &request.default_agent_id {
        q = q.bind(v);
    }
    // Double-option: the outer Some means "this field was mentioned"; the inner
    // Option is the value, and `None` binds as SQL NULL — which is how a slot
    // gets reset to the Virtues default.
    if let Some(v) = &request.lite_model_id {
        q = q.bind(v.as_deref());
    }
    if let Some(v) = &request.standard_model_id {
        q = q.bind(v.as_deref());
    }
    if let Some(v) = &request.deep_model_id {
        q = q.bind(v.as_deref());
    }
    if let Some(v) = &request.image_model_id {
        q = q.bind(v.as_deref());
    }
    if let Some(v) = &request.enabled_tools {
        q = q.bind(v);
    }
    if let Some(v) = &request.ui_preferences {
        q = q.bind(v);
    }
    if let Some(v) = &request.style_notes {
        q = q.bind(normalize_style_notes(v));
    }
    if let Some(v) = request.is_estimating_task_time {
        q = q.bind(v);
    }
    if let Some(v) = request.is_suggesting {
        q = q.bind(v);
    }
    if let Some(v) = &request.voice {
        q = q.bind(v.as_deref());
    }
    q = q.bind(profile_id);

    let updated_profile = q
        .fetch_one(db)
        .await
        .map_err(|e| Error::Database(format!("Failed to update assistant profile: {}", e)))?;

    Ok(updated_profile)
}

/// The assistant's name until the owner gives it one. The column default
/// matches it (migration 0181). Servers that talked to their assistant
/// before then may still call it "Virtues", the default it replaced.
pub const DEFAULT_ASSISTANT_NAME: &str = "Ada";

/// The assistant's name for system prompts: the one set, else
/// [`DEFAULT_ASSISTANT_NAME`].
pub async fn get_assistant_name(db: &PgPool) -> Result<String> {
    let profile = get_assistant_profile(db).await?;

    Ok(profile
        .assistant_name
        .unwrap_or_else(|| DEFAULT_ASSISTANT_NAME.to_string()))
}

/// Helper to get the lite/background model for cheap tasks (titles, summaries)
pub async fn get_background_model(db: &PgPool) -> Result<String> {
    let profile = get_assistant_profile(db).await?;

    Ok(profile
        .lite_model_id
        .unwrap_or_else(|| crate::api::model_catalog::model_for_slot(
            virtues_registry::models::ModelSlot::Lite
        )))
}

/// Helper to get the Standard model (the default for conversations)
///
/// Pin, else the Virtues default — never the legacy default_model_id column.
/// That column held a SNAPSHOT of the registry default frozen at seed time, so
/// its `.or()` fallback kept serving a model Virtues had since moved off of,
/// wearing the costume of a user pin.
pub async fn get_standard_model(db: &PgPool) -> Result<String> {
    let profile = get_assistant_profile(db).await?;

    Ok(profile
        .standard_model_id
        .unwrap_or_else(|| crate::api::model_catalog::model_for_slot(
            virtues_registry::models::ModelSlot::Standard
        )))
}

/// Helper to get the Deep model (the modes that ask for the strong tier)
pub async fn get_deep_model(db: &PgPool) -> Result<String> {
    let profile = get_assistant_profile(db).await?;

    Ok(profile
        .deep_model_id
        .unwrap_or_else(|| crate::api::model_catalog::model_for_slot(
            virtues_registry::models::ModelSlot::Deep
        )))
}

/// Helper to get the image model (text-to-image generation)
pub async fn get_image_model(db: &PgPool) -> Result<String> {
    let profile = get_assistant_profile(db).await?;

    Ok(profile
        .image_model_id
        .unwrap_or_else(|| crate::api::model_catalog::model_for_slot(
            virtues_registry::models::ModelSlot::Image
        )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blank clears; anything else is trimmed and capped on a char boundary.
    #[test]
    fn style_notes_are_trimmed_cleared_and_capped() {
        assert_eq!(normalize_style_notes("   \n "), None);
        assert_eq!(normalize_style_notes("  Short answers.  ").as_deref(), Some("Short answers."));
        let long = "é".repeat(STYLE_NOTES_MAX_CHARS + 50);
        let capped = normalize_style_notes(&long).unwrap();
        assert_eq!(capped.chars().count(), STYLE_NOTES_MAX_CHARS);
    }

    /// The three states a slot field must be able to express. Collapsing any two
    /// of them breaks something: fold null into absent and a pinned slot can
    /// never be released (the "Virtues default" option silently does nothing);
    /// fold absent into null and every partial PUT wipes the slots it didn't
    /// mention.
    #[test]
    fn slot_distinguishes_absent_from_null_from_value() {
        // An older client still sends the retired `persona`; it is ignored.
        let absent: UpdateAssistantProfileRequest =
            serde_json::from_str(r#"{"persona":"casual"}"#).unwrap();
        assert_eq!(absent.standard_model_id, None, "absent = leave the column alone");

        let cleared: UpdateAssistantProfileRequest =
            serde_json::from_str(r#"{"standard_model_id":null}"#).unwrap();
        assert_eq!(
            cleared.standard_model_id,
            Some(None),
            "explicit null = SET NULL = follow the Virtues default"
        );

        let pinned: UpdateAssistantProfileRequest =
            serde_json::from_str(r#"{"standard_model_id":"anthropic/claude-opus-4.8"}"#).unwrap();
        assert_eq!(
            pinned.standard_model_id,
            Some(Some("anthropic/claude-opus-4.8".to_string())),
            "a value = pin it"
        );
    }

    /// Old clients still send the retired legacy columns
    /// (default_model_id/background_model_id, and coding_model_id from before
    /// the Standard/Deep rename) alongside their slot. Those keys must be
    /// silently ignored — not an error — or every stale SPA's model save
    /// starts failing on update. And their `chat_model_id` is the Standard
    /// slot, so it must still land there.
    #[test]
    fn retired_legacy_keys_from_old_clients_are_ignored() {
        let req: UpdateAssistantProfileRequest = serde_json::from_str(
            r#"{"chat_model_id":"x/z","default_model_id":null,"background_model_id":"x/y","coding_model_id":null}"#,
        )
        .unwrap();
        assert_eq!(req.standard_model_id, Some(Some("x/z".to_string())));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_new_server_calls_its_assistant_ada(pool: PgPool) {
        assert_eq!(get_assistant_name(&pool).await.unwrap(), DEFAULT_ASSISTANT_NAME);
        let (stored,): (Option<String>,) =
            sqlx::query_as("SELECT assistant_name FROM app_assistant_profile").fetch_one(&pool).await.unwrap();
        assert_eq!(stored.as_deref(), Some("Ada"), "the row holds the name, not just the fallback");
    }
}
