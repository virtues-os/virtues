//! Virtues - Open Source Personal Data Ecosystem
//!
//! High-performance data pipeline for personal data collection, storage, and analysis.

pub mod skill_runner;
pub mod skill_templates;
pub mod agent;
pub mod api;
pub mod api_version;
pub mod cli;
pub mod client;
pub mod codename;
pub mod console_socket;
mod version_shape;
pub mod credentials;
pub mod crypto;
pub mod data_disk;
pub mod database;
pub mod dayline;
pub mod downloads;
pub mod door;
pub mod egress;
pub mod entity_resolution;
pub mod error;
pub mod extraction;
pub mod fetch;
pub mod geo;
pub mod http_client;
pub mod image_reading;
pub mod ids;
pub mod inference_report;
pub use virtues_helpers::install_manifest;
pub mod maps;
pub mod maintenance;
pub mod middleware;
pub mod bookmark_enrichment;
pub mod bookmark_facts;
pub mod bookmark_media;
pub mod browse;
pub mod browser;
pub use virtues_helpers::box_env;
pub mod box_files;
pub mod net_check;
// TODO(2026-12-02): migrate the core's callers of `crate::observe`,
// `crate::transcript`, `crate::box_env` and `crate::install_manifest` to
// `virtues_helpers::`, then drop these re-exports. Some of those files hold
// the projects rename's uncommitted edits.
pub use virtues_helpers::observe;
pub mod outbox;
pub mod paths;
pub mod peer_addr;
pub mod photo_enrichment;
pub mod relay;
pub mod sandbox;
pub mod scheduler;
pub mod search;
pub mod secrets;
pub mod seeding;
pub mod sessionize;
pub mod server;
pub mod service;
pub mod setup;
pub mod storage;
pub mod thread_pass;
pub mod timezone;
pub mod virtues_api;
pub mod tools;
pub use virtues_helpers::transcript;
pub mod types;

// Re-export main types
pub use client::{Virtues, VirtuesBuilder};
pub use error::{Error, Result};
pub use types::Timestamp;

// Re-export Scheduler
pub use scheduler::Scheduler;

// Re-export tools
pub use tools::{get_tool_definitions_for_llm, ToolContext, ToolError, ToolExecutor, ToolResult};

// Version information
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    /// VERSION is well-formed semver.
    ///
    /// This used to be `assert_eq!(VERSION, "0.1.0")` — a test that asserts the
    /// version is a particular old number, so it fails on every release and
    /// teaches whoever hits it to edit the literal without thinking. It sat at
    /// 0.1.0 through the whole v0.2.0 release for exactly that reason, and then
    /// went red the moment the crate was versioned for v0.3.0.
    ///
    /// What is actually worth protecting is the shape, because
    /// `GET /api/system/update` compares this string against the newest release
    /// tag to decide whether a box is behind. A malformed or empty version
    /// makes that comparison meaningless rather than merely wrong.
    #[test]
    fn version_is_semver() {
        assert!(!VERSION.is_empty(), "VERSION must not be empty");

        let parts: Vec<&str> = VERSION.split('-').next().unwrap().split('.').collect();
        assert_eq!(
            parts.len(),
            3,
            "VERSION must be major.minor.patch, got {VERSION:?}"
        );
        for p in parts {
            assert!(
                !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()),
                "VERSION component {p:?} is not numeric in {VERSION:?}"
            );
        }
    }
}
