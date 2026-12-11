//! Hermes Agent (Nous Research) keeps its chats in one SQLite file per
//! profile: `~/.hermes/state.db`, and `~/.hermes/profiles/<name>/state.db` for
//! a named profile. The `sessions` table holds a row per session and
//! `messages` a row per message (`persistence/sqlite/_schema_ddl.py` in
//! NousResearch/hermes-agent).
//!
//! What is kept follows what Hermes itself shows in a transcript
//! (`tui_gateway/session_history.py`):
//!
//!   - user and assistant rows. Tool output and system prompts are dropped,
//!     as the ChatGPT parser drops tool output.
//!   - live rows and compaction archives. A rewind leaves the turns it undid
//!     as `active = 0, compacted = 0`, and those are dropped.
//!   - not rows marked `observed` (input the agent only overheard), `hidden`
//!     scaffolding, assistant rows with a `display_kind` (timeline notices),
//!     compaction summaries, or the `[System:` notes Hermes stores as user
//!     rows.
//!   - only sessions a person talked in: not subagent, cron or kanban runs,
//!     not a delegated child, and not a group chat.
//!
//! Columns arrived over many schema versions, so each filter applies only when
//! its column exists. A compression ends a session and continues it in a child
//! session, so a chain of those is one conversation, named by its first
//! session.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::types::ValueRef;
use rusqlite::Connection;

use crate::sqlite;
use crate::transform::local_msg;
use crate::Batch;

pub const PROVIDER: &str = "hermes";

/// The chat types Hermes treats as a direct message (`_DM_CHAT_TYPES` in
/// `gateway/slash_access.py`). Any other is a group, where other people's
/// messages also arrive as user rows.
const DIRECT_CHAT_TYPES: [&str; 4] = ["dm", "direct", "private", ""];

/// How a compaction summary begins, in current and older versions
/// (`SUMMARY_PREFIX` and `LEGACY_SUMMARY_PREFIX` in `session_rules/turns.py`).
const SUMMARY_PREFIXES: [&str; 2] = ["[CONTEXT COMPACTION", "[CONTEXT SUMMARY]:"];
/// A summary folded into the user's next message ends with this line, and the
/// message follows it.
const SUMMARY_END: &str = "--- END OF CONTEXT SUMMARY — respond to the message below, not the summary above ---";
/// A summary merged after earlier messages. Those messages are stored again
/// as their own rows, so the merged row adds nothing.
const MERGED_SUMMARY: &str = "[END OF PRIOR CONTEXT — COMPACTION SUMMARY BELOW]";

/// Whether this database has the tables and columns Hermes keeps chats in.
pub fn is_hermes(conn: &Connection, tables: &HashSet<String>) -> Result<bool> {
    Ok(tables.contains("sessions")
        && tables.contains("messages")
        && sqlite::has_columns(conn, "sessions", &["id", "source"])?
        && sqlite::has_columns(conn, "messages", &["id", "session_id", "role", "content", "timestamp"])?)
}

/// Read every kept message, oldest session first.
pub fn read(conn: &Connection, out: &mut Batch) -> Result<()> {
    let s_cols = sqlite::columns(conn, "sessions")?;
    let m_cols = sqlite::columns(conn, "messages")?;
    let roots = conversation_roots(conn)?;

    let mut session_where = vec!["COALESCE(s.source, '') NOT IN ('subagent', 'cron', 'kanban')".to_string()];
    if s_cols.contains("chat_type") {
        let direct = DIRECT_CHAT_TYPES.map(|t| format!("'{t}'")).join(", ");
        session_where.push(format!("(s.chat_type IS NULL OR lower(trim(s.chat_type)) IN ({direct}))"));
    }
    if s_cols.contains("model_config") {
        // A delegated child is tagged in its model_config (schema v16).
        session_where.push(
            "(s.model_config IS NULL OR NOT json_valid(s.model_config) \
              OR json_extract(s.model_config, '$._delegate_from') IS NULL)"
                .to_string(),
        );
    }
    let mut row_where = vec!["m.role IN ('user', 'assistant')".to_string()];
    if m_cols.contains("active") && m_cols.contains("compacted") {
        row_where.push("NOT (COALESCE(m.active, 1) = 0 AND COALESCE(m.compacted, 0) = 0)".to_string());
    }
    if m_cols.contains("observed") {
        row_where.push("COALESCE(m.observed, 0) = 0".to_string());
    }
    let display_kind = if m_cols.contains("display_kind") { "m.display_kind" } else { "NULL" };
    let order = if s_cols.contains("started_at") { "s.started_at, s.id, m.id" } else { "s.id, m.id" };

    let sql = format!(
        "SELECT m.session_id, m.role, m.content, m.timestamp, {display_kind} \
           FROM messages m JOIN sessions s ON s.id = m.session_id \
          WHERE {} AND {} \
          ORDER BY {order}",
        session_where.join(" AND "),
        row_where.join(" AND "),
    );
    let mut stmt = conn.prepare(&sql).context("The chats in this Hermes Agent file could not be read. Copy the file again and retry.")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session_id) = sqlite::text(row, 0)? else { continue };
        let Some(role) = sqlite::text(row, 1)? else { continue };
        let Some(raw) = sqlite::text(row, 2)? else { continue };
        let kind = sqlite::text(row, 4)?;
        let Some(text) = said(&role, &raw, kind.as_deref()) else { continue };
        // A time stored as anything but a number is no time, and the row is
        // skipped like a row with none: a guessed time would land it on the
        // wrong day.
        let secs = match row.get_ref(3)? {
            ValueRef::Real(f) => Some(f),
            ValueRef::Integer(n) => Some(n as f64),
            _ => None,
        };
        let Some(timestamp) = seconds(secs) else { continue };
        let conversation = roots.get(&session_id).map_or(session_id.as_str(), String::as_str);
        out.push(local_msg(PROVIDER, conversation, &role, &raw, text, timestamp))?;
    }
    Ok(())
}

/// Each session's conversation: the first session of its chain of
/// compression children (a child whose parent ended with `compression`).
fn conversation_roots(conn: &Connection) -> Result<HashMap<String, String>> {
    let cols = sqlite::columns(conn, "sessions")?;
    if !(cols.contains("parent_session_id") && cols.contains("end_reason")) {
        return Ok(HashMap::new());
    }
    let mut stmt = conn.prepare("SELECT id, parent_session_id, end_reason FROM sessions")?;
    let mut rows = stmt.query([])?;
    let mut parent: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    while let Some(row) = rows.next()? {
        if let Some(id) = sqlite::text(row, 0)? {
            parent.insert(id, (sqlite::text(row, 1)?, sqlite::text(row, 2)?));
        }
    }
    let ended_by_compression =
        |id: &str| parent.get(id).is_some_and(|(_, reason)| reason.as_deref() == Some("compression"));
    let mut roots = HashMap::new();
    for id in parent.keys() {
        let mut root = id.clone();
        let mut seen = HashSet::from([root.clone()]);
        while let Some(up) = parent.get(&root).and_then(|(p, _)| p.clone()) {
            if !ended_by_compression(&up) || !seen.insert(up.clone()) {
                break;
            }
            root = up;
        }
        if root != *id {
            roots.insert(id.clone(), root);
        }
    }
    Ok(roots)
}

/// The text of a row as the person saw it, or `None` when the row is not
/// something a person or the agent said in the chat.
fn said(role: &str, raw: &str, display_kind: Option<&str>) -> Option<String> {
    match display_kind.filter(|k| !k.is_empty()) {
        Some("hidden") => return None,
        Some(_) if role == "assistant" => return None,
        _ => {}
    }
    let text = content_text(raw);
    if text.contains(MERGED_SUMMARY) {
        return None;
    }
    let trimmed = text.trim_start();
    let text = if SUMMARY_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
        let (_, after) = text.split_once(SUMMARY_END)?;
        after.trim().to_string()
    } else {
        text
    };
    let trimmed = text.trim_start();
    if role == "user" && (trimmed.starts_with("[System:") || trimmed.starts_with("[System note:")) {
        return None;
    }
    (!text.trim().is_empty()).then_some(text)
}

/// A row's content is plain text, or for a message with images a JSON list
/// of parts, of which the text parts are kept.
fn content_text(raw: &str) -> String {
    if raw.trim_start().starts_with('[') {
        if let Ok(serde_json::Value::Array(parts)) = serde_json::from_str::<serde_json::Value>(raw) {
            let texts: Vec<&str> = parts
                .iter()
                .filter(|p| {
                    p.get("type")
                        .and_then(|t| t.as_str())
                        .is_some_and(|t| t == "text" || t == "input_text")
                })
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect();
            if parts.iter().all(|p| p.get("type").is_some()) {
                return texts.join("\n");
            }
        }
    }
    raw.to_string()
}

/// Hermes stores times as epoch seconds (`time.time()`).
fn seconds(value: Option<f64>) -> Option<DateTime<Utc>> {
    let secs = value.filter(|s| s.is_finite() && *s > 0.0)?;
    Utc.timestamp_micros((secs * 1_000_000.0).round() as i64).single()
}

#[cfg(test)]
mod tests {
    use super::*;
    use virtues_helpers::conversations::ConversationMsg;

    /// A Hermes database with the current columns, holding invented chats.
    fn fixture() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT NOT NULL, chat_type TEXT,
                 model_config TEXT, parent_session_id TEXT, started_at REAL NOT NULL,
                 end_reason TEXT, title TEXT);
             CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL,
                 role TEXT NOT NULL, content TEXT, timestamp REAL NOT NULL, observed INTEGER DEFAULT 0,
                 _compressed_summary INTEGER NOT NULL DEFAULT 0, active INTEGER NOT NULL DEFAULT 1,
                 compacted INTEGER NOT NULL DEFAULT 0, display_kind TEXT);
             INSERT INTO sessions VALUES
                 ('s1', 'cli', NULL, NULL, NULL, 1700000000.0, 'compression', 'Garden plans'),
                 ('s2', 'cli', NULL, NULL, 's1', 1700000100.0, NULL, NULL),
                 ('cron1', 'cron', NULL, NULL, NULL, 1700000200.0, NULL, NULL),
                 ('grp', 'telegram', 'group', NULL, NULL, 1700000300.0, NULL, NULL),
                 ('dm', 'telegram', 'dm', NULL, NULL, 1700000400.0, NULL, NULL),
                 ('kid', 'cli', NULL, '{\"_delegate_from\":\"s1\"}', 's1', 1700000500.0, NULL, NULL);
             INSERT INTO messages (session_id, role, content, timestamp, active, compacted, observed, display_kind) VALUES
                 ('s1', 'system', 'You are Hermes.', 1700000000.5, 1, 0, 0, NULL),
                 ('s1', 'user', 'Which tomatoes grow best in shade?', 1700000001.25, 0, 1, 0, NULL),
                 ('s1', 'assistant', 'Cherry tomatoes cope best.', 1700000002.0, 0, 1, 0, NULL),
                 ('s1', 'tool', '{\"ok\":true}', 1700000003.0, 0, 1, 0, NULL),
                 ('s1', 'user', 'Never mind that.', 1700000004.0, 0, 0, 0, NULL),
                 ('s2', 'user', '[CONTEXT COMPACTION — REFERENCE ONLY] Earlier turns were compacted. Summary.', 1700000100.0, 1, 0, 0, NULL),
                 ('s2', 'user', 'Which tomatoes grow best in shade?', 1700000001.25, 1, 0, 0, NULL),
                 ('s2', 'user', '[System: Switched model.]', 1700000101.0, 1, 0, 0, NULL),
                 ('s2', 'assistant', 'Model changed', 1700000102.0, 1, 0, 0, 'model_switch'),
                 ('s2', 'user', 'goal control', 1700000103.0, 1, 0, 0, 'hidden'),
                 ('s2', 'user', '[{\"type\":\"text\",\"text\":\"What is in this photo?\"},{\"type\":\"image_url\",\"image_url\":{\"url\":\"x\"}}]', 1700000104.0, 1, 0, 0, NULL),
                 ('cron1', 'user', 'Send the morning brief', 1700000200.0, 1, 0, 0, NULL),
                 ('grp', 'user', 'Nick: hello everyone', 1700000300.0, 1, 0, 0, NULL),
                 ('dm', 'user', 'Book a table for two', 1700000400.0, 1, 0, 0, NULL),
                 ('dm', 'user', 'David Okafor says hi', 1700000401.0, 1, 0, 1, NULL),
                 ('kid', 'user', 'Research the soil pH', 1700000500.0, 1, 0, 0, NULL);",
        )
        .unwrap();
        conn
    }

    fn collect(conn: &Connection) -> Vec<ConversationMsg> {
        let mut rows = Vec::new();
        let mut sink = |batch: Vec<ConversationMsg>| {
            rows.extend(batch);
            Ok(())
        };
        let mut out = Batch::new(&mut sink);
        read(conn, &mut out).unwrap();
        out.finish().unwrap();
        rows
    }

    #[test]
    fn keeps_what_the_person_saw_and_drops_the_rest() {
        let rows = collect(&fixture());
        let said: Vec<(&str, &str, &str)> = rows
            .iter()
            .map(|r| (r.conversation_id.as_str(), r.role.as_str(), r.content.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("s1", "user", "Which tomatoes grow best in shade?"),
                ("s1", "assistant", "Cherry tomatoes cope best."),
                // The compression child carries the same message again, and it
                // belongs to the first session's conversation.
                ("s1", "user", "Which tomatoes grow best in shade?"),
                ("s1", "user", "What is in this photo?"),
                ("dm", "user", "Book a table for two"),
            ]
        );
        assert_eq!(rows[0].provider, "hermes");
        assert_eq!(rows[0].timestamp.timestamp_micros(), 1_700_000_001_250_000);
    }

    #[test]
    fn a_copied_message_keeps_one_stream_id() {
        let rows = collect(&fixture());
        assert_eq!(rows[0].stream_id, rows[2].stream_id);
        assert_ne!(rows[0].stream_id, rows[1].stream_id);
        assert!(rows[0].stream_id.starts_with("chatimport:hermes:local:"), "{}", rows[0].stream_id);
    }

    #[test]
    fn an_older_schema_without_the_newer_columns_still_reads() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT NOT NULL, started_at REAL NOT NULL);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL);
             INSERT INTO sessions VALUES ('a', 'cli', 1690000000);
             INSERT INTO messages VALUES (1, 'a', 'user', 'Plan a picnic', 1690000000),
                                         (2, 'a', 'assistant', 'Bring a blanket.', 1690000001.5);",
        )
        .unwrap();
        let rows = collect(&conn);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].content, "Bring a blanket.");
    }

    #[test]
    fn a_summary_folded_into_a_message_keeps_the_message() {
        let raw = format!("[CONTEXT SUMMARY]: we talked about tomatoes\n{SUMMARY_END}\n\nAnd basil?");
        assert_eq!(said("user", &raw, None).as_deref(), Some("And basil?"));
        assert_eq!(said("user", "[CONTEXT SUMMARY]: only a summary", None), None);
        let merged = format!("[PRIOR CONTEXT — for reference only; not a new message]\nhi\n{MERGED_SUMMARY}\n[CONTEXT COMPACTION]");
        assert_eq!(said("user", &merged, None), None);
        assert_eq!(said("user", "Kept", Some("content_refused")).as_deref(), Some("Kept"));
    }
}
