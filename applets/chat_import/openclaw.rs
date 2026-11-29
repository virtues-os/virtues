//! OpenClaw keeps each agent's chats in one SQLite file,
//! `~/.openclaw/agents/<agentId>/agent/openclaw-agent.sqlite`
//! (`src/state/openclaw-agent-schema.sql` in openclaw/openclaw). Older
//! installs kept a `<sessionId>.jsonl` transcript per session beside a
//! `sessions.json` index in `~/.openclaw/agents/<agentId>/sessions/`.
//!
//! Both hold the same event stream: a `session` header naming the session,
//! then entries, of which `message` entries carry a user, assistant or
//! `toolResult` message. In the SQLite file each event is a row of
//! `transcript_events`, as JSON text or, from agent schema 23, a zstd frame.
//! A session idle for 30 days moves to cold storage: its events leave the
//! table for a zstd-compressed JSONL archive, a file in `sessions/cold/` or a
//! blob in `session_transcript_cold_archives` (and its `_chunks`). The Mac
//! app copies those files into the blobs before it uploads, so every archive
//! arrives inside the one file.
//!
//! What is kept: user and assistant text, with the channel envelope and the
//! metadata OpenClaw adds to an inbound message removed, as OpenClaw does
//! before showing it (`stripUserEnvelopeForDisplay`). Tool calls, tool
//! results, thinking, runtime context and heartbeat checks are dropped, as
//! are sessions no person talked in directly: group and channel chats, cron
//! and webhook runs, and subagents.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeZone, Utc};
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::Value;

use crate::sqlite;
use crate::transform::local_msg;
use crate::Batch;

pub const PROVIDER: &str = "openclaw";

/// OpenClaw compresses only events up to this size
/// (`MAX_COMPRESSED_EVENT_BYTES`), so a frame that expands past it is not one
/// of its events.
const MAX_EVENT_BYTES: usize = 4 * 1024 * 1024;

/// The marker OpenClaw appends to each inbound context header it adds to a
/// user message (`INBOUND_CONTEXT_MARKER`).
const CONTEXT_MARKER: &str = "⟦openclaw:ctx⟧";
/// A user message that is OpenClaw's own runtime context starts with this.
const RUNTIME_CONTEXT_BEGIN: &str = "<<<BEGIN_OPENCLAW_INTERNAL_CONTEXT>>>";
/// The replies that tell OpenClaw to send nothing.
const SILENT_REPLIES: [&str; 2] = ["HEARTBEAT_OK", "NO_REPLY"];
/// The channel labels an inbound envelope starts with (`ENVELOPE_CHANNELS`).
const ENVELOPE_CHANNELS: [&str; 12] = [
    "WebChat", "WhatsApp", "Telegram", "Signal", "Slack", "Discord", "Google Chat", "iMessage", "Teams",
    "Matrix", "Zalo", "Zalo Personal",
];

/// The sessions an import passes over, from the session tables or a legacy
/// `sessions.json`. A session neither one names is kept.
#[derive(Default)]
pub struct Sessions {
    skipped: HashSet<String>,
}

impl Sessions {
    fn skips(&self, id: &str) -> bool {
        self.skipped.contains(id)
    }

    /// Note the sessions a legacy `sessions.json` (`sessionKey -> entry`)
    /// says no person talked in directly.
    pub fn add_index(&mut self, index: &Value) {
        let Some(entries) = index.as_object() else { return };
        for (key, entry) in entries {
            let Some(id) = entry.get("sessionId").and_then(Value::as_str) else { continue };
            let field = |k: &str| entry.get(k).and_then(Value::as_str);
            if !is_direct(Some(key), field("chatType"), None, field("spawnedBy"), None, None) {
                self.skipped.insert(id.to_string());
            }
        }
    }
}

/// Whether this database has the table OpenClaw keeps transcripts in.
pub fn is_openclaw(conn: &Connection, tables: &HashSet<String>) -> Result<bool> {
    Ok(tables.contains("transcript_events")
        && sqlite::has_columns(conn, "transcript_events", &["session_id", "seq", "event_json"])?)
}

/// Read every kept message in an agent's database, including the cold
/// archives it carries. Adds the sessions it passes over to `sessions`, so an
/// archive or transcript read later from the same upload is judged the same
/// way.
pub fn read_sqlite(conn: &Connection, tables: &HashSet<String>, sessions: &mut Sessions, out: &mut Batch) -> Result<()> {
    if tables.contains("session_windows") {
        note_windows(conn, tables, sessions)?;
    }
    let cols = sqlite::columns(conn, "transcript_events")?;
    let compressed = if cols.contains("event_zstd") { "te.event_zstd" } else { "NULL" };
    let only_messages = if cols.contains("message_role") {
        "WHERE te.message_role IS NULL OR te.message_role IN ('user', 'assistant')"
    } else {
        ""
    };
    // Oldest window first, so a fork's copy of its parent's messages lands
    // after the parent's own.
    let (join, order) = if tables.contains("session_windows")
        && sqlite::columns(conn, "session_windows")?.contains("created_at")
    {
        (
            "LEFT JOIN session_windows w ON w.session_id = te.session_id",
            "w.created_at, te.session_id, te.seq",
        )
    } else {
        ("", "te.session_id, te.seq")
    };
    let sql = format!(
        "SELECT te.session_id, te.event_json, {compressed} FROM transcript_events te {join} \
         {only_messages} ORDER BY {order}"
    );
    let mut stmt = conn.prepare(&sql).context("The chats in this OpenClaw file could not be read. Copy the file again and retry.")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(session) = sqlite::text(row, 0)? else { continue };
        if sessions.skips(&session) {
            continue;
        }
        let event = match sqlite::text(row, 1)? {
            Some(json) => serde_json::from_str::<Value>(&json).ok(),
            None => match row.get_ref(2)? {
                ValueRef::Blob(frame) => decode_event(frame),
                // Neither: the event is in a cold archive.
                _ => None,
            },
        };
        if let Some(m) = event.as_ref().and_then(|e| message(&session, e)) {
            out.push(m)?;
        }
    }

    for table in ["session_transcript_cold_archives", "session_transcript_cold_archive_chunks"] {
        if !tables.contains(table) || !sqlite::columns(conn, table)?.contains("archive_blob") {
            continue;
        }
        let mut stmt = conn.prepare(&format!("SELECT archive_blob FROM {table} WHERE archive_blob IS NOT NULL"))?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            if let ValueRef::Blob(blob) = row.get_ref(0)? {
                read_cold(blob, sessions, out)?;
            }
        }
    }
    Ok(())
}

/// Note the sessions the session tables say no person talked in directly.
fn note_windows(conn: &Connection, tables: &HashSet<String>, sessions: &mut Sessions) -> Result<()> {
    let w = sqlite::columns(conn, "session_windows")?;
    let col = |name: &str| if w.contains(name) { format!("w.{name}") } else { "NULL".to_string() };
    let nodes = tables.contains("session_nodes") && sqlite::columns(conn, "session_nodes")?.contains("created_via");
    let (created_via, join) = if nodes && w.contains("session_key") {
        ("n.created_via", "LEFT JOIN session_nodes n ON n.session_key = w.session_key")
    } else {
        ("NULL", "")
    };
    let sql = format!(
        "SELECT w.session_id, {}, {}, {}, {}, {}, {created_via} FROM session_windows w {join}",
        col("session_key"),
        col("chat_type"),
        col("session_scope"),
        col("spawned_by"),
        col("hook_external_content_source"),
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(id) = sqlite::text(row, 0)? else { continue };
        let f: Vec<Option<String>> = (1..=6).map(|i| sqlite::text(row, i)).collect::<rusqlite::Result<_>>()?;
        if !is_direct(f[0].as_deref(), f[1].as_deref(), f[2].as_deref(), f[3].as_deref(), f[4].as_deref(), f[5].as_deref()) {
            sessions.skipped.insert(id);
        }
    }
    Ok(())
}

/// Whether a person talked in this session directly, judged as OpenClaw's
/// `classifySessionKind` judges it: not a cron job, webhook, subagent or
/// memory-dreaming run (a key `agent:<id>:cron:<job>` and so on), not a
/// group, channel or room, not a session another one spawned, and not mail
/// or a webhook's content fed in.
fn is_direct(
    key: Option<&str>,
    chat_type: Option<&str>,
    scope: Option<&str>,
    spawned_by: Option<&str>,
    hook_source: Option<&str>,
    created_via: Option<&str>,
) -> bool {
    let key = key.unwrap_or("").trim().to_lowercase();
    // The part of `agent:<id>:<rest>` after the agent.
    let rest = match key.strip_prefix("agent:").and_then(|k| k.split_once(':')) {
        Some((_, rest)) => rest,
        None => key.as_str(),
    };
    let run = ["cron:", "hook:", "subagent:", "dreaming-narrative-"];
    !(run.iter().any(|p| key.starts_with(p) || rest.starts_with(p))
        || key.contains(":group:")
        || key.contains(":channel:")
        || chat_type.is_some_and(|t| matches!(t, "group" | "channel" | "room"))
        || scope.is_some_and(|s| matches!(s, "group" | "channel"))
        || spawned_by.is_some_and(|s| !s.is_empty())
        || hook_source.is_some()
        || created_via.is_some_and(|c| matches!(c, "spawn" | "cron" | "plugin" | "internal")))
}

/// Read a legacy transcript, or several written one after another: each
/// `session` header line starts the next session. `fallback` names the
/// session until a header does.
pub fn read_jsonl<R: BufRead>(reader: R, fallback: &str, sessions: &Sessions, out: &mut Batch) -> Result<()> {
    let mut session = fallback.to_string();
    for line in reader.split(b'\n') {
        let line = line?;
        // A line that is not JSON is passed over, as the other parsers pass
        // over a message they cannot read.
        let Ok(event) = serde_json::from_slice::<Value>(&line) else { continue };
        if event.get("type").and_then(Value::as_str) == Some("session") {
            if let Some(id) = event.get("id").and_then(Value::as_str) {
                session = id.to_string();
            }
            continue;
        }
        if sessions.skips(&session) {
            continue;
        }
        if let Some(m) = message(&session, &event) {
            out.push(m)?;
        }
    }
    Ok(())
}

/// Read one cold archive: zstd-compressed JSONL whose first line is a
/// `header` naming the session and whose `event` lines each carry an event's
/// JSON (`sessionColdRecordSchema`). A damaged archive keeps what came before
/// the damage.
pub fn read_cold(bytes: &[u8], sessions: &Sessions, out: &mut Batch) -> Result<()> {
    let decoder = match zstd::stream::read::Decoder::new(bytes) {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("chat_import: an OpenClaw cold archive could not be opened: {e}");
            return Ok(());
        }
    };
    let mut session: Option<String> = None;
    for line in BufReader::new(decoder).split(b'\n') {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("chat_import: an OpenClaw cold archive stops partway: {e}");
                break;
            }
        };
        let Ok(record) = serde_json::from_slice::<Value>(&line) else { continue };
        match record.get("kind").and_then(Value::as_str) {
            Some("header") => session = record.get("sessionId").and_then(Value::as_str).map(str::to_string),
            Some("event") => {
                let Some(id) = session.as_deref().filter(|s| !sessions.skips(s)) else { continue };
                let Some(json) = record.get("row").and_then(|r| r.get("event_json")).and_then(Value::as_str) else {
                    continue;
                };
                let Ok(event) = serde_json::from_str::<Value>(json) else { continue };
                if let Some(m) = message(id, &event) {
                    out.push(m)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Read a zstd file: a cold archive, or a zip's `.jsonl.zst` entry.
pub fn read_cold_from<R: Read>(mut reader: R, sessions: &Sessions, out: &mut Batch) -> Result<()> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    read_cold(&bytes, sessions, out)
}

fn decode_event(frame: &[u8]) -> Option<Value> {
    match zstd::bulk::decompress(frame, MAX_EVENT_BYTES) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(e) => {
            tracing::warn!("chat_import: an OpenClaw transcript event could not be decoded: {e}");
            None
        }
    }
}

/// A `message` event as a row, when it is something a person or the agent
/// said in the chat.
fn message(session: &str, event: &Value) -> Option<virtues_helpers::conversations::ConversationMsg> {
    if event.get("type").and_then(Value::as_str) != Some("message") {
        return None;
    }
    let m = event.get("message")?;
    let role = m.get("role").and_then(Value::as_str)?;
    if !matches!(role, "user" | "assistant") {
        return None;
    }
    // Host-made context projected as a user turn, and operator instructions.
    if role == "user"
        && (m.get("synthetic") == Some(&Value::Bool(true))
            || m.get("runtimeContext").is_some()
            || m.get("runtimeContextCarrier") == Some(&Value::Bool(true))
            || m.get("operatorMessage").is_some())
    {
        return None;
    }
    let raw = text_parts(m.get("content"))?;
    let text = if role == "user" {
        if raw.starts_with(RUNTIME_CONTEXT_BEGIN) || raw.contains("reply HEARTBEAT_OK") {
            return None;
        }
        user_text(&raw)
    } else {
        raw.clone()
    };
    let trimmed = text.trim();
    if trimmed.is_empty() || (role == "assistant" && SILENT_REPLIES.contains(&trimmed)) {
        return None;
    }
    let timestamp = millis(m.get("timestamp")).or_else(|| iso(event.get("timestamp")))?;
    Some(local_msg(PROVIDER, session, role, &raw, text, timestamp))
}

/// The text of a message's content: a string, or the `text` parts of a list.
/// Images, thinking and tool calls have no text and are left out.
fn text_parts(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => Some(
            parts
                .iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

fn millis(v: Option<&Value>) -> Option<DateTime<Utc>> {
    let ms = v?.as_f64().filter(|n| n.is_finite() && *n > 0.0)?;
    Utc.timestamp_millis_opt(ms.round() as i64).single()
}

fn iso(v: Option<&Value>) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v?.as_str()?).ok().map(|t| t.with_timezone(&Utc))
}

/// A user message as OpenClaw shows it: without the inbound context blocks,
/// the leading timestamp, the channel envelope or `[message_id: ...]` lines
/// it adds when a message arrives.
fn user_text(raw: &str) -> String {
    let text = strip_timestamp(raw);
    let text = if text.contains(CONTEXT_MARKER) { strip_context_blocks(text) } else { text.to_string() };
    let text = strip_timestamp(text.trim_matches(|c| c == '\n' || c == '\r')).to_string();
    let text = strip_envelope(&text);
    text.lines()
        .filter(|l| !is_message_id_line(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Remove each inbound context block: a header line ending in the marker,
/// with the fenced JSON under it. `Context: <marker>` starts a block that runs
/// to the end.
fn strip_context_blocks(text: &str) -> String {
    let mut kept = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if t == format!("Context: {CONTEXT_MARKER}") {
            break;
        }
        if t.len() > CONTEXT_MARKER.len() && t.ends_with(CONTEXT_MARKER) {
            let mut rest = lines.clone();
            if rest.next().map(str::trim) == Some("```json") {
                // Skip through the closing fence.
                lines = rest;
                for inner in lines.by_ref() {
                    if inner.trim() == "```" {
                        break;
                    }
                }
            }
            continue;
        }
        kept.push(line);
    }
    kept.join("\n")
}

/// `[Mon 2026-01-05 10:00 PST] ` at the start, as OpenClaw prefixes a
/// message with when it arrived.
fn strip_timestamp(text: &str) -> &str {
    let b = text.as_bytes();
    let ok = b.len() > 22
        && b[0] == b'['
        && b[1..4].iter().all(u8::is_ascii_alphabetic)
        && b[4] == b' '
        && date_time_at(b, 5, b' ');
    if !ok {
        return text;
    }
    match text[21..].find(']') {
        Some(end) => text[21 + end + 1..].trim_start_matches(' '),
        None => text,
    }
}

/// A leading `[Telegram Nick ...]` or `[... 2026-01-05 10:00 ...]` envelope
/// (`stripEnvelope`). Other bracketed text is the person's own and stays.
fn strip_envelope(text: &str) -> String {
    let Some(rest) = text.strip_prefix('[') else { return text.to_string() };
    let Some(end) = rest.find(']') else { return text.to_string() };
    let header = &rest[..end];
    if header.is_empty() {
        return text.to_string();
    }
    let b = header.as_bytes();
    let dated = (0..b.len()).any(|i| {
        (date_time_at(b, i, b'T') && b.get(i + 16) == Some(&b'Z') && !is_word(b.get(i + 17)))
            || (date_time_at(b, i, b' ') && !is_word(b.get(i + 16)))
    });
    if dated || ENVELOPE_CHANNELS.iter().any(|c| header.starts_with(&format!("{c} "))) {
        rest[end + 1..].trim_start().to_string()
    } else {
        text.to_string()
    }
}

/// `YYYY-MM-DD<sep>HH:MM` starting at `i`.
fn date_time_at(b: &[u8], i: usize, sep: u8) -> bool {
    let pattern = b"0000-00-00?00:00";
    b.len() >= i + pattern.len()
        && pattern.iter().enumerate().all(|(k, p)| {
            let c = b[i + k];
            match p {
                b'0' => c.is_ascii_digit(),
                b'?' => c == sep,
                other => c == *other,
            }
        })
}

fn is_word(c: Option<&u8>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// A line that is only `[message_id: <id>]`.
fn is_message_id_line(line: &str) -> bool {
    let Some(inner) = line.trim().strip_suffix(']') else { return false };
    match (inner.get(..12), inner.get(12..)) {
        (Some(head), Some(id)) => {
            head.eq_ignore_ascii_case("[message_id:") && !id.trim().is_empty() && !id.contains(']')
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use virtues_helpers::conversations::ConversationMsg;

    fn event(id: &str, message: Value) -> String {
        json!({ "type": "message", "id": id, "parentId": null, "timestamp": "2026-03-01T09:00:00.000Z", "message": message })
            .to_string()
    }

    fn user(text: &str, ms: i64) -> Value {
        json!({ "role": "user", "content": [{ "type": "text", "text": text }], "timestamp": ms })
    }

    fn assistant(text: &str, ms: i64) -> Value {
        json!({ "role": "assistant", "content": [
            { "type": "thinking", "thinking": "hidden" },
            { "type": "text", "text": text },
            { "type": "toolCall", "id": "c1", "name": "read", "arguments": {} }
        ], "api": "x", "provider": "x", "model": "x", "usage": {}, "stopReason": "stop", "timestamp": ms })
    }

    fn header(id: &str) -> String {
        json!({ "type": "session", "id": id, "timestamp": "2026-03-01T09:00:00.000Z", "cwd": "/" }).to_string()
    }

    fn collect(f: impl FnOnce(&mut Batch) -> Result<()>) -> Vec<ConversationMsg> {
        let mut rows = Vec::new();
        let mut sink = |batch: Vec<ConversationMsg>| {
            rows.extend(batch);
            Ok(())
        };
        let mut out = Batch::new(&mut sink);
        f(&mut out).unwrap();
        out.finish().unwrap();
        rows
    }

    fn cold_archive(session: &str, events: &[String]) -> Vec<u8> {
        let mut lines = vec![json!({ "kind": "header", "version": 1, "sessionId": session, "generation": "g1" }).to_string()];
        for (seq, e) in events.iter().enumerate() {
            lines.push(json!({ "kind": "event", "row": { "seq": seq, "event_json": e, "created_at": 1 } }).to_string());
        }
        lines.push(json!({ "kind": "fts", "row": { "text": "x", "message_id": null, "role": null, "timestamp": null } }).to_string());
        zstd::bulk::compress(lines.join("\n").as_bytes(), 1).unwrap()
    }

    /// An agent database with the current tables, holding invented chats: a
    /// direct session with plain and compressed events, a group session, a
    /// cron run, and a cold session whose archive is embedded.
    fn fixture() -> (Connection, HashSet<String>) {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE session_nodes (session_key TEXT PRIMARY KEY, created_via TEXT);
             CREATE TABLE session_windows (session_id TEXT PRIMARY KEY, session_key TEXT, chat_type TEXT,
                 session_scope TEXT, spawned_by TEXT, hook_external_content_source TEXT, created_at INTEGER);
             CREATE TABLE transcript_events (session_id TEXT, seq INTEGER, event_json TEXT, created_at INTEGER,
                 event_zstd BLOB, event_utf8_bytes INTEGER, message_role TEXT);
             CREATE TABLE session_transcript_cold_archives (session_id TEXT, archive_name TEXT, storage TEXT, archive_blob BLOB);
             INSERT INTO session_nodes VALUES ('agent:main:main', 'channel'), ('cron:daily', 'cron');
             INSERT INTO session_windows VALUES
                 ('direct', 'agent:main:main', 'direct', 'conversation', NULL, NULL, 2),
                 ('group', 'agent:main:telegram:group:1', 'group', 'group', NULL, NULL, 3),
                 ('cron', 'cron:daily', NULL, 'conversation', NULL, NULL, 4),
                 ('cold', 'agent:main:main', 'direct', 'conversation', NULL, NULL, 1);",
        )
        .unwrap();
        let insert = |session: &str, seq: i64, json: &str, role: Option<&str>, compress: bool| {
            let (text, blob): (Option<&str>, Option<Vec<u8>>) = if compress {
                (None, Some(zstd::bulk::compress(json.as_bytes(), 1).unwrap()))
            } else {
                (Some(json), None)
            };
            conn.execute(
                "INSERT INTO transcript_events VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6)",
                rusqlite::params![session, seq, text, blob, json.len() as i64, role],
            )
            .unwrap();
        };
        insert("direct", 0, &header("direct"), None, false);
        insert(
            "direct",
            1,
            &event(
                "e1",
                user(
                    "Conversation info ⟦openclaw:ctx⟧\n```json\n{\"sender\":\"+15125550142\"}\n```\n[Telegram Nick 2026-03-01 09:00 CST] Remind me to water the basil",
                    1_772_355_600_000,
                ),
            ),
            Some("user"),
            false,
        );
        insert("direct", 2, &event("e2", assistant("I will remind you at six.", 1_772_355_601_000)), Some("assistant"), true);
        insert(
            "direct",
            3,
            &event("e3", json!({ "role": "toolResult", "toolCallId": "c1", "toolName": "read", "content": [{ "type": "text", "text": "file body" }], "isError": false, "timestamp": 1_772_355_602_000_i64 })),
            Some("toolResult"),
            false,
        );
        insert("direct", 4, &event("e4", json!({ "role": "user", "synthetic": true, "content": "Host context", "timestamp": 1_772_355_603_000_i64 })), Some("user"), false);
        insert("direct", 5, &event("e5", assistant("HEARTBEAT_OK", 1_772_355_604_000)), Some("assistant"), false);
        // A rewrite re-appended the first message under a new id.
        insert(
            "direct",
            6,
            &event(
                "e6",
                user(
                    "Conversation info ⟦openclaw:ctx⟧\n```json\n{\"sender\":\"+15125550142\"}\n```\n[Telegram Nick 2026-03-01 09:00 CST] Remind me to water the basil",
                    1_772_355_600_000,
                ),
            ),
            Some("user"),
            false,
        );
        insert("group", 1, &event("g1", user("David Okafor: hello all", 1_772_355_700_000)), Some("user"), false);
        insert("cron", 1, &event("c1", user("Send the morning brief", 1_772_355_800_000)), Some("user"), false);
        // The cold session's events left the table; only its archive holds them.
        conn.execute(
            "INSERT INTO transcript_events VALUES ('cold', 1, NULL, 0, NULL, 120, 'user')",
            [],
        )
        .unwrap();
        let archive = cold_archive(
            "cold",
            &[header("cold"), event("k1", user("What did I plant last spring?", 1_740_000_000_000))],
        );
        conn.execute(
            "INSERT INTO session_transcript_cold_archives VALUES ('cold', 'abc.jsonl.zst', 'sqlite', ?1)",
            [archive],
        )
        .unwrap();
        let tables = sqlite::tables(&conn).unwrap();
        (conn, tables)
    }

    #[test]
    fn reads_plain_compressed_and_cold_events_from_direct_sessions() {
        let (conn, tables) = fixture();
        assert!(is_openclaw(&conn, &tables).unwrap());
        let rows = collect(|out| read_sqlite(&conn, &tables, &mut Sessions::default(), out));
        let said: Vec<(&str, &str, &str)> =
            rows.iter().map(|r| (r.conversation_id.as_str(), r.role.as_str(), r.content.as_str())).collect();
        assert_eq!(
            said,
            [
                ("direct", "user", "Remind me to water the basil"),
                ("direct", "assistant", "I will remind you at six."),
                ("direct", "user", "Remind me to water the basil"),
                ("cold", "user", "What did I plant last spring?"),
            ]
        );
        // The re-appended copy is the same message.
        assert_eq!(rows[0].stream_id, rows[2].stream_id);
        assert_eq!(rows[0].provider, "openclaw");
        assert_eq!(rows[1].timestamp.timestamp_millis(), 1_772_355_601_000);
    }

    #[test]
    fn a_legacy_transcript_reads_each_session_and_honors_the_index() {
        let jsonl = [
            header("a"),
            event("1", user("Plan a picnic", 1_700_000_000_000)),
            event("2", assistant("Bring a blanket.", 1_700_000_001_000)),
            "not json".to_string(),
            header("b"),
            event("3", user("Group chatter", 1_700_000_002_000)),
            header("c"),
            event("4", user("Send the morning brief", 1_700_000_003_000)),
            header("d"),
            event("5", user("Summarize the thread", 1_700_000_004_000)),
        ]
        .join("\n");
        let mut sessions = Sessions::default();
        sessions.add_index(&json!({
            "agent:main:main": { "sessionId": "a", "chatType": "direct" },
            "agent:main:discord:channel:9": { "sessionId": "b" },
            "agent:main:cron:daily": { "sessionId": "c" },
            "agent:main:subagent:1f2e": { "sessionId": "d" }
        }));
        let rows = collect(|out| read_jsonl(jsonl.as_bytes(), "unnamed", &sessions, out));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].conversation_id, "a");
        assert_eq!(rows[1].content, "Bring a blanket.");
    }

    #[test]
    fn a_damaged_cold_archive_keeps_nothing_and_does_not_fail() {
        let rows = collect(|out| read_cold(b"not zstd", &Sessions::default(), out));
        assert!(rows.is_empty());
    }

    #[test]
    fn envelopes_and_timestamps_come_off_and_the_persons_brackets_stay() {
        assert_eq!(user_text("[Signal +15125550142 2026-02-01T08:30Z] hi"), "hi");
        assert_eq!(user_text("[Mon 2026-02-02 08:30 CST] good morning"), "good morning");
        assert_eq!(user_text("[todo] buy milk"), "[todo] buy milk");
        assert_eq!(user_text("Call the vet\n[message_id: 991]"), "Call the vet");
        assert_eq!(user_text(&format!("Context: {CONTEXT_MARKER}\nall of this is context")), "");
    }
}
