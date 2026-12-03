//! The chats an AI agent keeps on this computer, copied for the chat import
//! (`skills/chat-import/src`, which reads them on the box).
//!
//! Hermes Agent keeps them in `~/.hermes/state.db`, and one more per named
//! profile in `~/.hermes/profiles/<name>/state.db`. OpenClaw keeps one file
//! per agent, `~/.openclaw/agents/<agentId>/agent/openclaw-agent.sqlite`.
//! Both are live SQLite databases in WAL mode, so a plain copy of the file
//! misses whatever still sits in its `-wal`. Instead the system's `sqlite3`
//! opens the database read-only and copies the tables the import reads into
//! a new file inside one read transaction. That is a consistent snapshot that
//! includes the `-wal`, and it never writes to the agent's file. Only the
//! columns the import reads are copied, so reasoning, navigation and preview
//! columns stay behind. Tool output (Hermes `tool` rows, OpenClaw
//! `toolResult` events) stays behind too: the import drops it, and it is most
//! of the bytes.
//!
//! OpenClaw moves a session idle for 30 days into a compressed archive file
//! in `sessions/cold/`. The snapshot carries each archive in its row's
//! `archive_blob`, where OpenClaw's own backups put it, so one file holds
//! every chat.
//!
//! The page asks which databases there are (`local_agent_stores`), then for
//! each one's snapshot (`local_agent_snapshot`), and uploads it through the
//! chat import. It names a database by its place in that list, never by a
//! path, so these commands read nothing but an agent's chats.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

/// Where macOS and most Linux systems keep the `sqlite3` shell.
const SQLITE3: &str = "/usr/bin/sqlite3";

/// The tables the chat import reads from a Hermes Agent database, and the
/// columns it reads from each (`skills/chat-import/src/hermes.rs`).
const HERMES_TABLES: &[(&str, &[&str])] = &[
    ("sessions", &["id", "source", "chat_type", "model_config", "parent_session_id", "started_at", "end_reason"]),
    (
        "messages",
        &["id", "session_id", "role", "content", "timestamp", "active", "compacted", "observed", "display_kind"],
    ),
];

/// The same for an OpenClaw agent database (`skills/chat-import/src/openclaw.rs`).
const OPENCLAW_TABLES: &[(&str, &[&str])] = &[
    (
        "session_windows",
        &[
            "session_id",
            "session_key",
            "chat_type",
            "session_scope",
            "spawned_by",
            "hook_external_content_source",
            "created_at",
        ],
    ),
    ("session_nodes", &["session_key", "created_via"]),
    ("transcript_events", &["session_id", "seq", "event_json", "event_zstd", "message_role"]),
    ("session_transcript_cold_archives", &["session_id", "archive_name", "archive_blob"]),
    ("session_transcript_cold_archive_chunks", &["session_id", "chunk_index", "archive_name", "archive_blob"]),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Hermes,
    OpenClaw,
}

impl Kind {
    fn parse(kind: &str) -> Result<Self, String> {
        match kind {
            "hermes" => Ok(Kind::Hermes),
            "openclaw" => Ok(Kind::OpenClaw),
            other => Err(format!("There is no import for {other}.")),
        }
    }
}

/// One agent database found on this computer.
struct Store {
    label: String,
    db: PathBuf,
    /// OpenClaw's folder of cold archives for this agent.
    cold: Option<PathBuf>,
}

/// What the page is told about a database it can import.
#[derive(Serialize)]
pub struct LocalStore {
    /// "Hermes Agent" or "Hermes Agent, profile coder"; "OpenClaw, agent main".
    pub label: String,
}

/// The agent databases of `kind` in the home folder, in a fixed order.
fn stores(kind: Kind) -> Vec<Store> {
    // Hermes keeps its home in %LOCALAPPDATA% on Windows, and no Windows has
    // the `sqlite3` shell these copies need; the page offers the file picker.
    if cfg!(windows) {
        return Vec::new();
    }
    let Some(home) = dirs::home_dir() else { return Vec::new() };
    stores_in(kind, &home)
}

fn stores_in(kind: Kind, home: &Path) -> Vec<Store> {
    let mut out = Vec::new();
    match kind {
        Kind::Hermes => {
            let root = home.join(".hermes");
            let main = root.join("state.db");
            if main.is_file() {
                out.push(Store { label: "Hermes Agent".into(), db: main, cold: None });
            }
            for name in subfolders(&root.join("profiles")) {
                let db = root.join("profiles").join(&name).join("state.db");
                if db.is_file() {
                    out.push(Store { label: format!("Hermes Agent, profile {name}"), db, cold: None });
                }
            }
        }
        Kind::OpenClaw => {
            let agents = home.join(".openclaw").join("agents");
            for id in subfolders(&agents) {
                let db = agents.join(&id).join("agent").join("openclaw-agent.sqlite");
                if db.is_file() {
                    let cold = agents.join(&id).join("sessions").join("cold");
                    out.push(Store { label: format!("OpenClaw, agent {id}"), db, cold: Some(cold) });
                }
            }
        }
    }
    out
}

/// The names of the folders in `dir`, sorted, skipping hidden ones.
fn subfolders(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    names
}

/// The agent databases of `kind` on this computer.
#[tauri::command]
pub fn local_agent_stores(kind: String) -> Result<Vec<LocalStore>, String> {
    let kind = Kind::parse(&kind)?;
    Ok(stores(kind).into_iter().map(|s| LocalStore { label: s.label }).collect())
}

/// A snapshot of the `index`th database `local_agent_stores` listed, as the
/// bytes of a SQLite file.
#[tauri::command]
pub async fn local_agent_snapshot(kind: String, index: usize) -> Result<tauri::ipc::Response, String> {
    let kind = Kind::parse(&kind)?;
    tauri::async_runtime::spawn_blocking(move || {
        let store = stores(kind)
            .into_iter()
            .nth(index)
            .ok_or_else(|| "These chats are no longer on this computer. Choose the file instead.".to_string())?;
        snapshot(kind, &store, Path::new(SQLITE3)).map(tauri::ipc::Response::new)
    })
    .await
    .map_err(|e| format!("Copying the chats stopped unexpectedly: {e}"))?
}

/// Copy the tables the import reads out of `store` into a new file and
/// return its bytes.
fn snapshot(kind: Kind, store: &Store, sqlite3: &Path) -> Result<Vec<u8>, String> {
    if !sqlite3.is_file() {
        return Err("This computer has no sqlite3, which copying the chats needs. Choose the file instead.".into());
    }
    let source = format!("file:{}?mode=ro", uri_path(&store.db));
    let columns = shape(sqlite3, &source, kind)?;
    let script = copy_script(kind, &columns, store.cold.as_deref())?;

    let out = TempFile::new();
    let script = script.replace("{out}", &format!("file:{}?mode=rwc", uri_path(&out.0)));
    run(sqlite3, &source, &script)?;
    std::fs::read(&out.0).map_err(|e| format!("The copy of the chats could not be read: {e}"))
}

fn tables_for(kind: Kind) -> &'static [(&'static str, &'static [&'static str])] {
    match kind {
        Kind::Hermes => HERMES_TABLES,
        Kind::OpenClaw => OPENCLAW_TABLES,
    }
}

/// Each `table.column` in the database, of the tables the import reads. The
/// listing names those tables so that it never opens another one, such as a
/// full-text index whose module this `sqlite3` lacks.
fn shape(sqlite3: &Path, source: &str, kind: Kind) -> Result<HashSet<String>, String> {
    let names: Vec<String> = tables_for(kind).iter().map(|(t, _)| sql_text(t)).collect();
    let listing = run(
        sqlite3,
        source,
        &format!(
            "SELECT m.name || '.' || p.name FROM sqlite_master m JOIN pragma_table_info(m.name) p \
       WHERE m.type = 'table' AND m.name IN ({});\n",
            names.join(", ")
        ),
    )?;
    Ok(listing.lines().map(str::to_string).collect())
}

/// The `sqlite3` script that copies what the import reads into `{out}`.
fn copy_script(kind: Kind, columns: &HashSet<String>, cold: Option<&Path>) -> Result<String, String> {
    let has = |table: &str, column: &str| columns.contains(&format!("{table}.{column}"));
    match kind {
        Kind::Hermes if !(has("sessions", "id") && has("messages", "role")) => {
            return Err("This is not a Hermes Agent database. Choose the file instead.".into());
        }
        Kind::OpenClaw if !has("transcript_events", "event_json") => {
            return Err("This is not an OpenClaw database. Choose the file instead.".into());
        }
        _ => {}
    }
    let mut copy = Vec::new();
    let mut after = Vec::new();
    for (table, wanted) in tables_for(kind) {
        let kept: Vec<String> = wanted.iter().filter(|c| has(table, c)).map(|c| format!("\"{c}\"")).collect();
        if kept.is_empty() {
            continue;
        }
        let only = match *table {
            "messages" => " WHERE role IN ('user', 'assistant')",
            "transcript_events" if has(table, "message_role") => {
                " WHERE message_role IS NULL OR message_role IN ('user', 'assistant')"
            }
            _ => "",
        };
        copy.push(format!("CREATE TABLE out.{table} AS SELECT {} FROM main.{table}{only};", kept.join(", ")));
        if let (Some(dir), true) =
            (cold, table.contains("cold_archive") && has(table, "archive_name") && has(table, "archive_blob"))
        {
            // OpenClaw refuses an archive name with a slash in it; so does this.
            after.push(format!(
                "UPDATE out.{table} SET archive_blob = readfile({} || archive_name) \
         WHERE archive_blob IS NULL AND instr(archive_name, '/') = 0 AND archive_name NOT IN ('.', '..');",
                sql_text(&format!("{}/", dir.display())),
            ));
        }
    }
    Ok(format!(
        ".bail on\n.timeout 5000\nATTACH '{{out}}' AS out;\nBEGIN;\n{}\nCOMMIT;\n{}\n",
        copy.join("\n"),
        after.join("\n"),
    ))
}

/// Run `script` against `source` with no `~/.sqliterc` and return what it printed.
fn run(sqlite3: &Path, source: &str, script: &str) -> Result<String, String> {
    let mut child = Command::new(sqlite3)
        .args(["-init", "/dev/null", "-batch", "-bail", "-noheader", "-list", source])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("sqlite3 could not start: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(script.as_bytes()).map_err(|e| format!("sqlite3 stopped early: {e}"))?;
    }
    let output = child.wait_with_output().map_err(|e| format!("sqlite3 stopped early: {e}"))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(format!("The chats could not be copied. Try again, or choose the file instead. ({})", said.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A path as a SQLite URI path: every byte but the unreserved ones and `/`
/// escaped, so a space, `?`, `#` or `'` in a folder name stays in the name.
fn uri_path(path: &Path) -> String {
    let mut out = String::new();
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A SQL string literal.
fn sql_text(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// A snapshot file in the temp folder, removed when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        Self(std::env::temp_dir().join(format!("virtues-agent-chats-{}-{nanos}.db", std::process::id())))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("db-journal"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(db: &Path, sql: &str) -> String {
        run(Path::new(SQLITE3), &db.to_string_lossy(), sql).unwrap()
    }

    #[test]
    fn a_snapshot_holds_the_cold_archives_but_not_tool_output() {
        if !Path::new(SQLITE3).is_file() {
            return;
        }
        let home = std::env::temp_dir().join(format!("virtues agents test {}", std::process::id()));
        let agent = home.join(".openclaw/agents/main");
        std::fs::create_dir_all(agent.join("agent")).unwrap();
        std::fs::create_dir_all(agent.join("sessions/cold")).unwrap();
        std::fs::write(agent.join("sessions/cold/abc.jsonl.zst"), b"archive bytes").unwrap();
        let db = agent.join("agent/openclaw-agent.sqlite");
        sh(
      &db,
      "PRAGMA journal_mode = WAL;
       CREATE TABLE session_windows (session_id TEXT, chat_type TEXT);
       CREATE TABLE transcript_events (session_id TEXT, seq INTEGER, event_json TEXT, message_role TEXT, navigation_json TEXT);
       CREATE TABLE session_transcript_cold_archives (session_id TEXT, archive_name TEXT, archive_blob BLOB);
       INSERT INTO session_windows VALUES ('s', 'direct');
       INSERT INTO transcript_events VALUES ('s', 1, '{\"type\":\"message\"}', 'user', '{}'), ('s', 2, '{}', 'toolResult', '{}');
       INSERT INTO session_transcript_cold_archives VALUES ('old', 'abc.jsonl.zst', NULL);",
    );

        let found = stores_in(Kind::OpenClaw, &home);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "OpenClaw, agent main");
        let bytes = snapshot(Kind::OpenClaw, &found[0], Path::new(SQLITE3)).unwrap();
        let copy = home.join("copy.db");
        std::fs::write(&copy, bytes).unwrap();
        assert_eq!(sh(&copy, "SELECT seq FROM transcript_events;").trim(), "1");
        // Columns the import does not read stay behind.
        assert_eq!(
            sh(&copy, "SELECT count(*) FROM pragma_table_info('transcript_events') WHERE name = 'navigation_json';")
                .trim(),
            "0"
        );
        assert_eq!(sh(&copy, "SELECT length(archive_blob) FROM session_transcript_cold_archives;").trim(), "13");
        // The agent's own file is untouched.
        assert_eq!(sh(&db, "SELECT count(*) FROM transcript_events;").trim(), "2");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_hermes_snapshot_keeps_the_chat_rows_and_skips_the_search_index() {
        if !Path::new(SQLITE3).is_file() {
            return;
        }
        let home = std::env::temp_dir().join(format!("virtues hermes test {}", std::process::id()));
        std::fs::create_dir_all(home.join(".hermes/profiles/coder")).unwrap();
        for db in [home.join(".hermes/state.db"), home.join(".hermes/profiles/coder/state.db")] {
            sh(
        &db,
        "PRAGMA journal_mode = WAL;
         CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT NOT NULL, started_at REAL NOT NULL, system_prompt TEXT);
         CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL, reasoning TEXT);
         CREATE VIRTUAL TABLE messages_fts USING fts5(content);
         INSERT INTO sessions VALUES ('s', 'cli', 1700000000, 'You are Hermes.');
         INSERT INTO messages VALUES (1, 's', 'user', 'Plan a picnic', 1700000000, NULL),
           (2, 's', 'tool', '{}', 1700000001, NULL), (3, 's', 'assistant', 'Bring a blanket.', 1700000002, 'thinking');",
      );
        }
        let found = stores_in(Kind::Hermes, &home);
        let labels: Vec<_> = found.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Hermes Agent", "Hermes Agent, profile coder"]);
        let copy = home.join("copy.db");
        std::fs::write(&copy, snapshot(Kind::Hermes, &found[1], Path::new(SQLITE3)).unwrap()).unwrap();
        assert_eq!(sh(&copy, "SELECT group_concat(role) FROM messages;").trim(), "user,assistant");
        assert_eq!(sh(&copy, "SELECT count(*) FROM sqlite_master WHERE name LIKE 'messages_fts%';").trim(), "0");
        assert_eq!(
            sh(&copy, "SELECT count(*) FROM pragma_table_info('messages') WHERE name = 'reasoning';").trim(),
            "0"
        );
        assert_eq!(
            sh(&copy, "SELECT count(*) FROM pragma_table_info('sessions') WHERE name = 'system_prompt';").trim(),
            "0"
        );
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_database_of_the_wrong_kind_is_refused() {
        let columns: HashSet<String> = ["photos.id".to_string()].into();
        assert!(copy_script(Kind::Hermes, &columns, None).is_err());
        assert!(copy_script(Kind::OpenClaw, &columns, None).is_err());
        assert!(Kind::parse("other").is_err());
    }
}
