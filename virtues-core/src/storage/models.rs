//! Data models for stream object storage metadata

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::types::Timestamp;

/// Metadata for a stream data object stored on the local filesystem.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct StreamObject {
    pub id: String,
    pub source_id: String,
    pub stream_name: String,
    pub storage_key: String,
    pub record_count: i32,
    pub size_bytes: i64,
    pub min_timestamp: Option<chrono::DateTime<chrono::Utc>>,
    pub max_timestamp: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// Transform checkpoint tracking which objects have been processed
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct StreamTransformCheckpoint {
    pub id: String,
    pub source_id: String,
    pub stream_name: String,
    pub transform_name: String,
    pub last_processed_storage_key: Option<String>,
    pub last_processed_timestamp: Option<chrono::DateTime<chrono::Utc>>,
    pub last_processed_object_id: Option<String>,
    pub records_processed: i64,
    pub objects_processed: i64,
    pub last_run_at: chrono::DateTime<chrono::Utc>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// User profile - biographical metadata (singleton table)
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct UserProfile {
    pub id: String,
    // Identity
    pub full_name: Option<String>,
    pub preferred_name: Option<String>,
    /// `NaiveDate`, not `String` — the column is a Postgres `date`, and sqlx
    /// refuses TEXT↔DATE. As a String this decoded fine only while every row
    /// was NULL; the first saved birthday 500'd every `GET /profile` on the box.
    pub birth_date: Option<NaiveDate>,
    // Physical/Biometric (f64 / double precision)
    pub height_cm: Option<f64>,
    pub weight_kg: Option<f64>,
    pub ethnicity: Option<String>,
    // Work/Occupation
    pub occupation: Option<String>,
    pub employer: Option<String>,
    // Home place (FK to entities_place)
    pub home_place_id: Option<String>,
    /// The city they named as home in Setup, as they chose it. A name for the
    /// assistant, never a location: nothing anchors visits to it.
    pub home_city: Option<String>,
    /// Which `wiki_people` row is the owner (migration 0080). Soft reference,
    /// no FK — same shape as `home_place_id`. The profile owns the identity;
    /// this names the graph node relationships are anchored to.
    pub self_person_id: Option<String>,
    // Onboarding - single status field (deprecated, kept for compatibility)
    pub onboarding_status: String,
    // Server status - controls provisioning state (set by virtues-api hydration)
    pub server_status: String,
    // Preferences
    pub theme: Option<String>,
    /// Timezone of the box's physical home location (IANA). Stable anchor +
    /// fallback floor — NOT the owner's current location. See agents/record/timezone-model.md.
    pub home_timezone: Option<String>,
    /// The units the owner reads in: 'us' or 'metric' (`api::profile::Units`).
    pub units: String,
    /// How long audio recordings are kept, in days; None keeps them forever
    /// (`api::recordings`).
    pub keep_recordings_days: Option<i32>,
    /// What brings the owner to Virtues (Setup's Welcome question), as one
    /// of `api::profile::StartWith`'s ids; None when they have not said.
    pub start_with: Option<String>,
    /// Setup steps the owner skipped (step ids, `getting_started::STEP_IDS`).
    /// A skipped step is gone from Setup; the feature stays reachable where
    /// it permanently lives.
    pub getting_started_dismissed: Vec<String>,
    /// How the owner arranged the sidebar's doors. None is the shipped
    /// arrangement (migration 0058).
    pub sidebar_doors: Option<sqlx::types::Json<SidebarDoors>>,
    // Audit
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The sidebar's doors as the owner arranged them, by door id. The client
/// owns the set of doors: an id it no longer knows is skipped when read, and
/// a door missing from `order` takes its shipped place.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SidebarDoors {
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub hidden: Vec<String>,
}

/// Assistant profile - AI assistant preferences (singleton table)
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AssistantProfile {
    pub id: String,
    pub assistant_name: Option<String>,
    pub default_agent_id: Option<String>,
    // Purpose-based model slots. The legacy default_model_id/background_model_id
    // columns still exist in the schema (released binaries' FromRow needs them
    // for rollback) but are read by nothing: the seed once froze the
    // registry's then-current chat default into default_model_id, and the
    // .or() fallback then served that snapshot as if the person had pinned it
    // — grok-4.5 outliving its ZDR delisting by a week, breaking every
    // server-side model call routed through it. chat_model_id and
    // coding_model_id are kept and unread for the same reason (migration 0042),
    // as are persona and personas (retired in migration 0035).
    pub lite_model_id: Option<String>,
    pub standard_model_id: Option<String>,
    pub deep_model_id: Option<String>,
    pub image_model_id: Option<String>,
    pub enabled_tools: Option<serde_json::Value>,
    pub ui_preferences: Option<serde_json::Value>,
    /// Unread. The assistant reads every kind of record; the column stays
    /// until the owner decides to drop it.
    pub reading: serde_json::Value,
    /// How the owner wants to be spoken to, in their own words. Added beneath
    /// the assistant's character in the prompt, never in place of it.
    /// NULL = no notes. Migration 0035.
    pub style_notes: Option<String>,
    /// Whether the server fills in how long a task takes when one is made
    /// without a time (`crate::api::tasks::estimate_duration`).
    pub is_estimating_task_time: bool,
    /// Whether the server makes suggestions at all
    /// (`crate::api::suggestions::owner_is_suggesting`).
    pub is_suggesting: bool,
    /// The voice for live voice sessions and the spoken greetings, one of
    /// `crate::api::voice::VOICES`. NULL = the first. Migration 0177.
    pub voice: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Builder for stream-archive storage keys.
///
/// Keys look like:
/// `streams/{provider}/{source_id}/{stream_name}/date={YYYY-MM-DD}/records_{unix_timestamp}.jsonl`
pub struct StreamKeyBuilder {
    provider: String,
    source_id: String,
    stream_name: String,
    date: NaiveDate,
}

impl StreamKeyBuilder {
    pub fn new(
        provider: impl Into<String>,
        source_id: impl Into<String>,
        stream_name: impl Into<String>,
        date: NaiveDate,
    ) -> Self {
        Self {
            provider: provider.into(),
            source_id: source_id.into(),
            stream_name: stream_name.into(),
            date,
        }
    }

    /// Build a key with the current timestamp.
    pub fn build(&self) -> String {
        self.build_with_timestamp(chrono::Utc::now().timestamp())
    }

    /// Build a key with an explicit timestamp.
    pub fn build_with_timestamp(&self, timestamp: i64) -> String {
        format!(
            "streams/{}/{}/{}/date={}/records_{}.jsonl",
            self.provider,
            self.source_id,
            self.stream_name,
            self.date.format("%Y-%m-%d"),
            timestamp
        )
    }

    /// Prefix for listing every object for this source/stream/date.
    pub fn build_date_prefix(&self) -> String {
        format!(
            "streams/{}/{}/{}/date={}/",
            self.provider,
            self.source_id,
            self.stream_name,
            self.date.format("%Y-%m-%d")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_key_builder() {
        let source_id = "source_ios-healthkit";
        let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let builder = StreamKeyBuilder::new("ios", source_id, "healthkit", date);

        assert_eq!(
            builder.build_with_timestamp(1736899200),
            "streams/ios/source_ios-healthkit/healthkit/date=2025-01-15/records_1736899200.jsonl"
        );
        assert_eq!(
            builder.build_date_prefix(),
            "streams/ios/source_ios-healthkit/healthkit/date=2025-01-15/"
        );
    }
}
