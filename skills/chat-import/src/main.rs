//! Chat import: one-time ingest of past AI chats into the AI-chat record type,
//! from a Claude or ChatGPT export, or from the chats Hermes Agent or
//! OpenClaw keep on the person's computer.
//!
//! Manual-trigger only (no cron). The `/api/chat-import/upload` route streams
//! the upload into its staging folder and starts this action with
//! `payload = { "file_path": "..." }`. The file's content says what it is:
//!
//!   - a zip: the export a site emails, or a zipped Hermes or OpenClaw
//!     folder. Every part of it that holds chats is read.
//!   - a JSON array: the conversations file from inside an export. Each
//!     conversation's shape says which site it came from. ChatGPT splits a
//!     large export into numbered files (`conversations-000.json`, ...).
//!   - a SQLite database: Hermes Agent's `state.db` or an OpenClaw agent's
//!     `openclaw-agent.sqlite` (`hermes.rs`, `openclaw.rs`), told apart by
//!     their tables. The Mac app uploads a snapshot of the live file.
//!   - JSONL: an older OpenClaw's transcripts, or a zstd-compressed one of
//!     its cold archives.
//!
//! Everything is read on a blocking thread and written in batches as it goes,
//! so memory stays flat however large the file is, and a file cut off partway
//! still keeps what came before the cut.
//!
//! Rows dedup on `source_stream_id`, so importing a fresher file later only
//! adds the new messages (`ON CONFLICT DO NOTHING`).

mod hermes;
mod openclaw;
mod sqlite;
mod transform;

use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::de::{Deserializer as _, SeqAccess, Visitor};
use serde_json::Value;
use virtues_helpers::conversations::{self, ConversationMsg};
use virtues_helpers::{connect_from_env, output_with_records, read_input};

/// Messages per write. Large enough that inserts stay efficient, small
/// enough that the parser never holds much in memory.
const BATCH: usize = 2_000;

/// The folders the upload route stages into (`server::api::imports`): under
/// the state root on a box, under the temp folder in a dev checkout.
const STAGING_FOLDERS: [&str; 2] = ["chat-import", "virtues-chat-import"];

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let input = read_input()?;
    let payload = input.payload.clone().unwrap_or_default();
    let file_path = PathBuf::from(
        payload
            .get("file_path")
            .and_then(|v| v.as_str())
            .context("chat_import: payload.file_path is required")?,
    );
    // This action removes the file it reads, so it reads only a staged
    // upload, never a path someone typed into a manual run.
    if !is_staged_upload(&file_path) {
        bail!("chat_import reads only files the upload route staged, not {}", file_path.display());
    }

    let pool = connect_from_env("virtues-action-chat_import").await?;
    let result = import(&file_path, &pool).await;
    // The upload is input, not a kept file: remove it however the import ends.
    if let Err(e) = std::fs::remove_file(&file_path) {
        tracing::warn!("chat_import: could not remove the upload {}: {e}", file_path.display());
    }
    let (tally, found) = result?;
    if tally.parsed == 0 {
        bail!("{}", found.nothing_in_it());
    }
    output_with_records(&tally.summary(), &input.config, tally.written as i64)?;
    Ok(())
}

/// What an upload turned out to hold, for the sentence when it has no chats.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Found {
    Export,
    Hermes,
    OpenClaw,
}

impl Found {
    fn nothing_in_it(self) -> &'static str {
        match self {
            Found::Export => {
                "This file has no chats in it. Use the zip that Claude or ChatGPT emails you, \
                 or the conversations.json inside it."
            }
            Found::Hermes => {
                "This Hermes Agent file has no chats in it. Group chats, scheduled runs and \
                 subagents are left out."
            }
            Found::OpenClaw => {
                "This OpenClaw file has no chats in it. Group chats, scheduled runs and \
                 subagents are left out."
            }
        }
    }
}

/// Hands parsed messages to the writer in batches of [`BATCH`].
pub(crate) struct Batch<'a> {
    sink: &'a mut dyn FnMut(Vec<ConversationMsg>) -> Result<()>,
    rows: Vec<ConversationMsg>,
    pushed: usize,
}

impl<'a> Batch<'a> {
    pub(crate) fn new(sink: &'a mut dyn FnMut(Vec<ConversationMsg>) -> Result<()>) -> Self {
        Self { sink, rows: Vec::new(), pushed: 0 }
    }

    pub(crate) fn push(&mut self, m: ConversationMsg) -> Result<()> {
        self.pushed += 1;
        self.rows.push(m);
        if self.rows.len() >= BATCH {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        if self.rows.is_empty() {
            return Ok(());
        }
        (self.sink)(std::mem::take(&mut self.rows))
    }

    /// Hand on what is left. A reader that failed partway still calls this,
    /// so what it read before the failure is kept.
    pub(crate) fn finish(mut self) -> Result<()> {
        self.flush()
    }
}

/// A file inside one of the upload route's staging folders, ending `.upload`,
/// and a regular file rather than a link.
fn is_staged_upload(path: &Path) -> bool {
    let in_staging = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .is_some_and(|n| STAGING_FOLDERS.contains(&n));
    let named = path.extension().is_some_and(|e| e == "upload");
    let regular = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file());
    in_staging && named && regular
}

/// What one import read and wrote, for its summary.
#[derive(Default)]
struct Tally {
    parsed: usize,
    written: usize,
    providers: BTreeSet<String>,
    first: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
}

impl Tally {
    fn add(&mut self, batch: &[ConversationMsg]) {
        self.parsed += batch.len();
        for m in batch {
            if !self.providers.contains(&m.provider) {
                self.providers.insert(m.provider.clone());
            }
            self.first = Some(self.first.map_or(m.timestamp, |t| t.min(m.timestamp)));
            self.last = Some(self.last.map_or(m.timestamp, |t| t.max(m.timestamp)));
        }
    }

    /// "Brought in your ChatGPT chats from March 2023 to November 2026." The
    /// span says what arrived; `records_processed` carries the count.
    fn summary(&self) -> String {
        let names: Vec<&str> = self.providers.iter().map(|p| display_name(p)).collect();
        let who = join_names(&names);
        let span = match (self.first, self.last) {
            (Some(a), Some(b)) if month(a) == month(b) => format!(" from {}", month(a)),
            (Some(a), Some(b)) => format!(" from {} to {}", month(a), month(b)),
            _ => String::new(),
        };
        if self.written == 0 {
            format!("Your {who} chats{span} were already here.")
        } else {
            format!("Brought in your {who} chats{span}.")
        }
    }
}

/// Parse on a blocking thread and write each batch as it arrives.
async fn import(path: &Path, pool: &sqlx::PgPool) -> Result<(Tally, Found)> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<ConversationMsg>>(2);
    let owned = path.to_path_buf();
    let parser = tokio::task::spawn_blocking(move || {
        read_export(&owned, &mut |batch| {
            tx.blocking_send(batch)
                .map_err(|_| anyhow::anyhow!("the import stopped writing"))
        })
    });

    let mut tally = Tally::default();
    while let Some(batch) = rx.recv().await {
        tally.add(&batch);
        tally.written += conversations::write_messages(pool, &batch).await?;
    }
    let found = parser.await.context("the export reader stopped unexpectedly")??;
    Ok((tally, found))
}

/// A zstd frame's first four bytes: an OpenClaw cold archive.
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// Read every message in the file at `path`, handing them to `sink` in
/// batches, and say what the file held.
fn read_export(path: &Path, sink: &mut dyn FnMut(Vec<ConversationMsg>) -> Result<()>) -> Result<Found> {
    let mut file = File::open(path).with_context(|| format!("could not open {}", path.display()))?;
    let mut head = [0u8; 16];
    let n = read_head(&mut file, &mut head)?;
    file.seek(SeekFrom::Start(0))?;
    let head = &head[..n];

    if head.starts_with(b"PK\x03\x04") {
        return read_zip(file, sink);
    }
    if head == sqlite::MAGIC {
        let conn = sqlite::open(path, true)?;
        let mut out = Batch::new(sink);
        let found = read_database(&conn, &mut openclaw::Sessions::default(), &mut out);
        out.finish()?;
        return found?.context(
            "This database is not one Hermes Agent or OpenClaw keeps its chats in. \
             Choose state.db from Hermes Agent, or openclaw-agent.sqlite from OpenClaw.",
        );
    }
    if head.starts_with(&ZSTD_MAGIC) {
        let mut out = Batch::new(sink);
        let read = openclaw::read_cold_from(file, &openclaw::Sessions::default(), &mut out);
        out.finish()?;
        read?;
        return Ok(Found::OpenClaw);
    }

    let mut reader = BufReader::new(file);
    match first_byte(&mut reader)? {
        Some(b'[') => {
            stream_elements(reader, sink).context(
                "This file stops partway through. Download the export again and retry; \
                 the chats before the break were kept.",
            )?;
            Ok(Found::Export)
        }
        Some(b'{') => {
            let mut out = Batch::new(sink);
            let read = openclaw::read_jsonl(reader, "openclaw", &openclaw::Sessions::default(), &mut out);
            out.finish()?;
            read?;
            Ok(Found::OpenClaw)
        }
        _ => bail!(
            "This file is not a chat export. Use the zip that Claude or ChatGPT emails you, \
             or the file Hermes Agent or OpenClaw keeps its chats in."
        ),
    }
}

/// Fill `buf` from the start of `file`, as far as the file goes.
fn read_head(file: &mut File, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match file.read(&mut buf[n..])? {
            0 => break,
            read => n += read,
        }
    }
    Ok(n)
}

/// Read a Hermes Agent or OpenClaw database, or say it is neither.
fn read_database(conn: &rusqlite::Connection, sessions: &mut openclaw::Sessions, out: &mut Batch) -> Result<Option<Found>> {
    let tables = sqlite::tables(conn)?;
    // OpenClaw first: its transcript table is the one neither shares.
    if openclaw::is_openclaw(conn, &tables)? {
        openclaw::read_sqlite(conn, &tables, sessions, out)?;
        Ok(Some(Found::OpenClaw))
    } else if hermes::is_hermes(conn, &tables)? {
        hermes::read(conn, out)?;
        Ok(Some(Found::Hermes))
    } else {
        Ok(None)
    }
}

/// Read a zip: an export a site emails, or a zipped Hermes or OpenClaw
/// folder. Databases are read first, so the sessions they pass over are
/// passed over in the archives and transcripts beside them too.
fn read_zip(file: File, sink: &mut dyn FnMut(Vec<ConversationMsg>) -> Result<()>) -> Result<Found> {
    let mut archive = zip::ZipArchive::new(file).context(
        "This zip could not be opened. It may not have finished downloading. \
         Download it again and retry.",
    )?;
    // Finder adds a `__MACOSX` folder of file metadata to a zip it makes.
    let names: Vec<String> =
        archive.file_names().filter(|n| !n.starts_with("__MACOSX/")).map(str::to_string).collect();
    let mut found: Option<Found> = None;

    let mut out = Batch::new(sink);
    let local = read_zip_local(&mut archive, &names, &mut out, &mut found);
    out.finish()?;
    local?;

    let mut read_any = false;
    for name in names.iter().filter(|n| is_conversations_file(n)) {
        let entry = archive
            .by_name(name)
            .context("Part of this zip is damaged. Download the export again and retry.")?;
        let mut reader = BufReader::new(entry);
        // A split export carries an index file beside its numbered parts;
        // anything that is not a list of conversations is passed over.
        if first_byte(&mut reader)? != Some(b'[') {
            tracing::info!("chat_import: {name} is not a list of conversations; skipping it");
            continue;
        }
        stream_elements(reader, sink).context(
            "Part of this zip is damaged. Download the export again and retry; \
             the chats before the damage were kept.",
        )?;
        read_any = true;
    }
    if read_any {
        found.get_or_insert(Found::Export);
    }
    found.context(
        "This zip has no chats in it. Use the export zip that Claude or ChatGPT emails you, \
         or a zip of the folder Hermes Agent or OpenClaw keeps its chats in.",
    )
}

/// The Hermes and OpenClaw parts of a zip: databases (with the `-wal` beside
/// each), a legacy `sessions.json` index, cold archives and transcripts.
fn read_zip_local(
    archive: &mut zip::ZipArchive<File>,
    names: &[String],
    out: &mut Batch,
    found: &mut Option<Found>,
) -> Result<()> {
    let damaged = "Part of this zip is damaged. Copy the folder again and retry.";
    let mut sessions = openclaw::Sessions::default();

    let databases: Vec<&String> = names.iter().filter(|n| is_database_name(n)).collect();
    if !databases.is_empty() {
        let scratch = Scratch::new()?;
        for name in databases {
            let db = scratch.0.join("store.db");
            let wal = scratch.0.join("store.db-wal");
            extract(archive, name, &db).context(damaged)?;
            let wal_name = format!("{name}-wal");
            if names.contains(&wal_name) {
                extract(archive, &wal_name, &wal).context(damaged)?;
            }
            let mut head = [0u8; 16];
            if read_head(&mut File::open(&db)?, &mut head)? == head.len() && head == *sqlite::MAGIC {
                let conn = sqlite::open(&db, false)?;
                match read_database(&conn, &mut sessions, out)? {
                    Some(f) => {
                        found.get_or_insert(f);
                    }
                    None => tracing::info!("chat_import: {name} holds no agent's chats; skipping it"),
                }
            }
            for leftover in ["store.db", "store.db-wal", "store.db-shm"] {
                let _ = std::fs::remove_file(scratch.0.join(leftover));
            }
        }
    }

    for name in names.iter().filter(|n| base_name(n) == "sessions.json") {
        let entry = archive.by_name(name).context(damaged)?;
        match serde_json::from_reader::<_, serde_json::Value>(BufReader::new(entry)) {
            Ok(index) => sessions.add_index(&index),
            Err(e) => tracing::info!("chat_import: {name} is not a sessions index ({e}); skipping it"),
        }
    }

    for name in names {
        let base = base_name(name);
        // A deleted session's archive, or one a reset set aside, is not
        // part of any chat the person kept.
        if base.contains(".deleted.") || base.contains(".reset.") {
            continue;
        }
        let before = out.pushed;
        if base.ends_with(".jsonl.zst") {
            let entry = archive.by_name(name).context(damaged)?;
            openclaw::read_cold_from(entry, &sessions, out)?;
        } else if base.ends_with(".jsonl") {
            let entry = archive.by_name(name).context(damaged)?;
            let fallback = base.trim_end_matches(".jsonl").to_string();
            openclaw::read_jsonl(BufReader::new(entry), &fallback, &sessions, out)?;
        }
        if out.pushed > before {
            found.get_or_insert(Found::OpenClaw);
        }
    }
    Ok(())
}

/// A file in a zip that may be an agent's database.
fn is_database_name(name: &str) -> bool {
    let base = base_name(name);
    [".db", ".sqlite", ".sqlite3"].iter().any(|ext| base.ends_with(ext))
}

fn base_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// Copy one zip entry to `to`, readable only by this user.
fn extract(archive: &mut zip::ZipArchive<File>, name: &str, to: &Path) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut entry = archive.by_name(name)?;
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(to)?;
    std::io::copy(&mut entry, &mut file)?;
    Ok(())
}

/// A private folder for databases taken out of a zip, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let dir = std::env::temp_dir().join(format!("virtues-chat-import-scratch-{}", uuid::Uuid::new_v4()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `conversations.json`, or a numbered part of it (`conversations-000.json`),
/// in any folder of the zip.
fn is_conversations_file(name: &str) -> bool {
    let base = base_name(name);
    base.starts_with("conversations") && base.ends_with(".json")
}

/// The next non-blank byte, without consuming it.
fn first_byte<R: Read>(reader: &mut BufReader<R>) -> Result<Option<u8>> {
    loop {
        let buf = reader.fill_buf()?;
        let Some(&first) = buf.first() else {
            return Ok(None);
        };
        let blank = buf.iter().take_while(|b| b.is_ascii_whitespace()).count();
        if blank == 0 {
            return Ok(Some(first));
        }
        reader.consume(blank);
    }
}

/// Walk a top-level JSON array one element at a time, parsing each into
/// messages and handing them on in batches, so the whole document never sits
/// in memory as one value.
fn stream_elements<R: Read>(
    reader: R,
    sink: &mut dyn FnMut(Vec<ConversationMsg>) -> Result<()>,
) -> Result<()> {
    struct Each<'a> {
        sink: &'a mut dyn FnMut(Vec<ConversationMsg>) -> Result<()>,
        failed: &'a mut Option<anyhow::Error>,
    }
    impl<'de> Visitor<'de> for Each<'_> {
        type Value = ();
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a list of conversations")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            let mut batch = Vec::new();
            let mut flush = |batch: &mut Vec<ConversationMsg>| -> Result<(), A::Error> {
                if batch.is_empty() {
                    return Ok(());
                }
                if let Err(e) = (self.sink)(std::mem::take(batch)) {
                    *self.failed = Some(e);
                    return Err(serde::de::Error::custom("the import stopped writing"));
                }
                Ok(())
            };
            loop {
                // A bad element ends the walk, but what came before it is
                // handed on first.
                match seq.next_element::<Value>() {
                    Ok(Some(element)) => {
                        batch.extend(transform::parse_element(&element));
                        if batch.len() >= BATCH {
                            flush(&mut batch)?;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        flush(&mut batch)?;
                        return Err(e);
                    }
                }
            }
            flush(&mut batch)
        }
    }
    let mut failed = None;
    let mut de = serde_json::Deserializer::from_reader(reader);
    let walked = de.deserialize_seq(Each { sink, failed: &mut failed });
    if let Some(e) = failed {
        return Err(e);
    }
    walked?;
    de.end()?;
    Ok(())
}

fn month(t: DateTime<Utc>) -> String {
    t.format("%B %Y").to_string()
}

fn display_name(provider: &str) -> &str {
    match provider {
        "chatgpt" => "ChatGPT",
        "claude" => "Claude",
        hermes::PROVIDER => "Hermes Agent",
        openclaw::PROVIDER => "OpenClaw",
        other => other,
    }
}

fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn chatgpt_json() -> String {
        serde_json::json!([{
            "id": "c-1",
            "current_node": "u1",
            "mapping": { "u1": { "parent": null, "message": {
                "id": "u1", "author": { "role": "user" }, "create_time": 1_700_000_000,
                "content": { "content_type": "text", "parts": ["What should I cook tonight?"] } } } }
        }])
        .to_string()
    }

    fn temp_path(name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("chat_import_test_{unique}_{name}"))
    }

    fn collect(path: &Path) -> Result<Vec<ConversationMsg>> {
        let mut out = Vec::new();
        read_export(path, &mut |batch| {
            out.extend(batch);
            Ok(())
        })?;
        Ok(out)
    }

    fn zip_with(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn reads_a_bare_json_export() {
        let path = temp_path("bare.json");
        std::fs::write(&path, format!("\n  {}", chatgpt_json())).unwrap();
        let rows = collect(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].provider, "chatgpt");
    }

    #[test]
    fn reads_conversations_json_inside_a_zip() {
        let path = temp_path("export.zip");
        let json = chatgpt_json();
        zip_with(&path, &[("chat.html", b"<html></html>"), ("export/conversations.json", json.as_bytes())]);
        let rows = collect(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].content, "What should I cook tonight?");
    }

    #[test]
    fn a_split_export_reads_every_part_and_passes_over_its_index() {
        let path = temp_path("split.zip");
        let part = chatgpt_json();
        let other = part.replace("c-1", "c-2");
        zip_with(
            &path,
            &[
                ("conversations-index.json", br#"{"parts":["conversations-000.json"]}"#),
                ("conversations-000.json", part.as_bytes()),
                ("conversations-001.json", other.as_bytes()),
            ],
        );
        let rows = collect(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_zip_without_chats_fails_with_a_reason() {
        let path = temp_path("other.zip");
        zip_with(&path, &[("notes.txt", b"hello")]);
        let err = collect(&path).unwrap_err().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(err.contains("has no chats"), "{err}");
    }

    /// A Hermes database in WAL mode whose last message is still only in the
    /// `-wal`, as a live one often is: the main file and the `-wal` bytes.
    fn hermes_with_wal() -> (Vec<u8>, Vec<u8>) {
        let dir = std::env::temp_dir().join(format!("chat_import_test_wal_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("state.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT NOT NULL, started_at REAL NOT NULL);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, session_id TEXT, role TEXT, content TEXT, timestamp REAL);
             INSERT INTO sessions VALUES ('s', 'cli', 1700000000);
             INSERT INTO messages VALUES (1, 's', 'user', 'Plan a picnic', 1700000000);
             PRAGMA wal_checkpoint(TRUNCATE);
             PRAGMA wal_autocheckpoint = 0;
             INSERT INTO messages VALUES (2, 's', 'assistant', 'Bring a blanket.', 1700000001);",
        )
        .unwrap();
        let main = std::fs::read(&db).unwrap();
        let wal = std::fs::read(dir.join("state.db-wal")).unwrap();
        drop(conn);
        std::fs::remove_dir_all(&dir).unwrap();
        (main, wal)
    }

    #[test]
    fn reads_a_bare_hermes_database() {
        let (main, _) = hermes_with_wal();
        let path = temp_path("state.upload");
        std::fs::write(&path, main).unwrap();
        let mut rows = Vec::new();
        let found = read_export(&path, &mut |b| {
            rows.extend(b);
            Ok(())
        })
        .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(found, Found::Hermes);
        // The main file alone has only what was checkpointed into it.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].content, "Plan a picnic");
    }

    #[test]
    fn a_zipped_hermes_folder_reads_its_wal_too() {
        let (main, wal) = hermes_with_wal();
        let path = temp_path("hermes.zip");
        zip_with(
            &path,
            &[
                (".hermes/state.db", &main),
                (".hermes/state.db-wal", &wal),
                ("__MACOSX/.hermes/._state.db", b"\x00\x05\x16\x07 resource fork"),
                (".hermes/logs/agent.log", b"started"),
            ],
        );
        let rows = collect(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let said: Vec<_> = rows.iter().map(|r| r.content.as_str()).collect();
        assert_eq!(said, ["Plan a picnic", "Bring a blanket."]);
    }

    #[test]
    fn a_zipped_legacy_openclaw_folder_honors_its_index() {
        let header = |id: &str| serde_json::json!({ "type": "session", "id": id, "timestamp": "2026-01-01T10:00:00Z", "cwd": "/" }).to_string();
        let said = |text: &str, ms: i64| {
            serde_json::json!({ "type": "message", "id": "e1", "parentId": null, "timestamp": "2026-01-01T10:00:00Z",
                "message": { "role": "user", "content": text, "timestamp": ms } })
            .to_string()
        };
        let direct = format!("{}\n{}\n", header("a1"), said("Find me a recipe for dal", 1_767_261_600_000));
        let group = format!("{}\n{}\n", header("b2"), said("Nick: who is bringing snacks", 1_767_261_700_000));
        let index = serde_json::json!({
            "agent:main:main": { "sessionId": "a1", "chatType": "direct" },
            "agent:main:telegram:group:7": { "sessionId": "b2", "chatType": "group" }
        })
        .to_string();
        let path = temp_path("openclaw.zip");
        zip_with(
            &path,
            &[
                ("sessions/sessions.json", index.as_bytes()),
                ("sessions/a1.jsonl", direct.as_bytes()),
                ("sessions/b2.jsonl", group.as_bytes()),
                ("sessions/a1.jsonl.deleted.2026-01-02", direct.as_bytes()),
            ],
        );
        let mut rows = Vec::new();
        let found = read_export(&path, &mut |b| {
            rows.extend(b);
            Ok(())
        })
        .unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(found, Found::OpenClaw);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].content, "Find me a recipe for dal");
        assert_eq!(rows[0].conversation_id, "a1");
    }

    #[test]
    fn an_unknown_file_and_a_database_of_something_else_say_why() {
        let path = temp_path("notes.upload");
        std::fs::write(&path, "just some notes").unwrap();
        let err = collect(&path).unwrap_err().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(err.contains("not a chat export"), "{err}");

        let path = temp_path("other.upload");
        rusqlite::Connection::open(&path).unwrap().execute_batch("CREATE TABLE photos (id INTEGER);").unwrap();
        let err = collect(&path).unwrap_err().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(err.contains("not one Hermes Agent or OpenClaw keeps"), "{err}");
    }

    #[test]
    fn a_file_cut_off_partway_keeps_what_came_before() {
        let path = temp_path("cut.json");
        let two = serde_json::json!([
            serde_json::from_str::<Value>(&chatgpt_json()).unwrap()[0].clone(),
            serde_json::from_str::<Value>(&chatgpt_json().replace("c-1", "c-2")).unwrap()[0].clone()
        ])
        .to_string();
        let cut = &two[..two.len() - 40];
        std::fs::write(&path, cut).unwrap();
        let mut kept = Vec::new();
        let err = read_export(&path, &mut |batch| {
            kept.extend(batch);
            Ok(())
        })
        .unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(kept.len(), 1, "{err:#}");
        assert!(err.to_string().contains("stops partway"), "{err}");
    }

    #[test]
    fn only_a_staged_upload_is_read() {
        let dir = std::env::temp_dir().join(format!("virtues-chat-import-test-{}", std::process::id()));
        let staging = dir.join("virtues-chat-import");
        std::fs::create_dir_all(&staging).unwrap();
        let staged = staging.join("1.upload");
        std::fs::write(&staged, "[]").unwrap();
        let elsewhere = dir.join("notes.upload");
        std::fs::write(&elsewhere, "[]").unwrap();
        assert!(is_staged_upload(&staged));
        assert!(!is_staged_upload(&elsewhere));
        assert!(!is_staged_upload(&staging.join("missing.upload")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn summary_names_the_sites_and_the_span() {
        let mut tally = Tally::default();
        let mut rows = Vec::new();
        stream_elements(chatgpt_json().as_bytes(), &mut |b| {
            rows.extend(b);
            Ok(())
        })
        .unwrap();
        tally.add(&rows);
        tally.written = 1;
        assert_eq!(tally.summary(), "Brought in your ChatGPT chats from November 2023.");
        let mut later = rows.clone();
        later[0].provider = "claude".into();
        later[0].timestamp += chrono::Duration::days(400);
        tally.add(&later);
        tally.written = 0;
        assert_eq!(
            tally.summary(),
            "Your ChatGPT and Claude chats from November 2023 to December 2024 were already here."
        );
        let mut agent = rows.clone();
        agent[0].provider = hermes::PROVIDER.into();
        tally.add(&agent);
        tally.written = 1;
        assert!(tally.summary().starts_with("Brought in your ChatGPT, Claude and Hermes Agent chats"));
    }
}
