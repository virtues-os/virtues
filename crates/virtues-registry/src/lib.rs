//! Definitions compiled into the code and shared by virtues-core, the skills
//! and virtues-api. None of it is stored in the database; callers read the
//! constants directly.
//!
//! - `models`: the model slots and the default model for each. Which models
//!   exist, and what they cost, comes from the gateway.
//! - `tools`: the chat's built-in tools, such as `web_search`,
//!   `semantic_search` and `sql_query`.
//! - `ontologies`: the `data_*` table schemas.
//! - `sql_catalog`: the description of those tables that the model reads.
//! - `chart_marks`: the marks `show` can draw and the purposes they serve.
//! - `assistant`: the assistant profile's defaults.
//!
//! The source catalog is not here. It is `skills/sources.toml`, which the
//! server reads at startup together with the skill folders
//! (`skill_templates` in virtues-core).

pub mod assistant;
pub mod chart_marks;
pub mod models;
pub mod ontologies;
pub mod sql_catalog;
pub mod tools;

// Re-export main types for convenience
pub use assistant::{assistant_profile_defaults, AssistantProfileDefaults, DEFAULT_THEME};
pub use models::{default_model_for_slot, required_model_ids, ModelSlot, ReasoningFacts};
pub use ontologies::{registered_ontologies, EmbeddingConfig, OntologyDescriptor};
pub use sql_catalog::{get_table_metadata, TableMetadata};
pub use tools::{default_tools, ToolConfig};
