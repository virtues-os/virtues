//! Raw record viewer — fetch a single life-graph record by (record type, id).
//!
//! Every searchable record type is a raw `data_*` table, and a semantic-search hit
//! points at one row in it. This gives that row a viewable surface: the data
//! viewer opens `/record/<record_type>/<id>`, and citations link straight to it, so
//! "open the source" lands on the actual email / event / transaction — not just
//! the entity it's about. It also backs the Today/Day drill-down (click a row in
//! the day's record type table to see the record whole).
//!
//! Safety: the table name is never taken from the request. We resolve the
//! record type through the registry (`get_record_type`), which is a static allowlist,
//! and use its `table_name`. An unknown record type is a 404, not a query.

use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;

use crate::error::{Error, Result};

/// A single raw record plus the descriptor metadata a viewer needs to render it.
#[derive(Debug, Serialize)]
pub struct TypedRecord {
    /// Record type name (e.g. `communication_email`).
    // The wire name stays `ontology`: released apps and stored chats read it.
    #[serde(rename = "ontology")]
    pub record_type: String,
    /// The record's id within its table.
    pub record_id: String,
    /// Human-readable record type label (e.g. `Email`).
    pub display_name: String,
    /// Resolved table name (e.g. `data_communication_email`).
    pub table_name: String,
    /// The primary timestamp column, so the viewer can lead with it.
    pub timestamp_column: String,
    /// The full row as a JSON object (all columns).
    pub row: Value,
}

/// Fetch one record. `record_type` is validated against the registry; `record_id`
/// is bound as a parameter. Missing record type or row → `NotFound`.
///
/// `record_type` may be either the record type **name** (`calendar_event`, what
/// `semantic_search` cites) or the **table name** (`data_calendar_event`, what
/// the day/record_type data tables carry) — we accept both so every caller can link
/// with whatever it has on hand.
///
/// When a table is described by more than one record type — `app_pages` carries
/// both `app_page` and `wiki_article` since migration 0081 — a lookup by TABLE
/// name resolves to the first descriptor registered for it. The row returned is
/// identical either way (same table, same id); only `display_name` can be
/// wrong, so an article reached by table name reads as "Page Edits". Callers
/// that know which they hold should pass the record type NAME, which is exact.
/// `semantic_search` and `attach_record_refs` both do.
pub async fn get_record(pool: &PgPool, record_type: &str, record_id: &str) -> Result<TypedRecord> {
    let desc = virtues_registry::record_types::get_record_type(record_type)
        .or_else(|| {
            virtues_registry::record_types::registered_record_types()
                .into_iter()
                .find(|o| o.table_name == record_type)
        })
        .ok_or_else(|| Error::NotFound(format!("Unknown record type: {}", record_type)))?;

    // `table_name` is a compile-time constant from the registry, never user
    // input, so interpolating it here is injection-safe. The id is bound.
    let sql = format!(
        "SELECT to_jsonb(t) AS row FROM {} t WHERE t.id = $1",
        desc.table_name
    );
    let row: Value = sqlx::query_scalar(&sql)
        .bind(record_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to load record: {}", e)))?
        .ok_or_else(|| Error::NotFound(format!("Record not found: {}/{}", record_type, record_id)))?;

    Ok(TypedRecord {
        record_type: desc.name.to_string(),
        record_id: record_id.to_string(),
        display_name: desc.display_name.to_string(),
        table_name: desc.table_name.to_string(),
        timestamp_column: desc.timestamp_column.to_string(),
        row,
    })
}
