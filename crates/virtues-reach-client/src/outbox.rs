//! Durable local outbox for collector records.
//!
//! One SQLite table, **one row per record**, keyed on a deterministic
//! `source_stream_id`. This is the write-once delivery spine shared by every
//! collector on every platform: a native shim hands a record to [`enqueue`]
//! (synchronously — safe from a background OS callback), and an async drain
//! ([`claim_batch`] → POST → [`ack`]) ships it to the box.
//!
//! Durability by design:
//! - **Idempotent enqueue** — the PK is deterministic, so `INSERT OR IGNORE`
//!   collapses a record enqueued twice into one row (no local dupes).
//! - **Delete-only-on-ack** — a row is removed only after the box durably acks;
//!   a crash between POST and delete re-sends the *same* id → the box dedups on
//!   `source_stream_id` → no dupes, no loss (at-least-once + idempotent).
//! - **Crash recovery** — in-flight rows carry `claimed_at`; [`reset_stale`]
//!   clears it on launch so an interrupted drain is retried.
//!
//! Delivery order: [`due_streams`] lists streams by `drain_rank`, and
//! [`claim_batch`] hands out one stream's rows in the order they were queued.
//! A nacked batch waits out its backoff while the rows behind it go ahead, so
//! a retry is the one place a stream's order can change. [`STRICT_ORDER`] names
//! the one stream whose rows wait behind a retry instead.
//!
//! The whole old-app status machine (pending/uploading/failed/completed,
//! multi-tier cleanup) collapses to: a synced row is *deleted*; a failing row
//! is just `attempts>0` with a future `next_attempt_at`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection};
use serde_json::Value;
use uuid::Uuid;

/// Namespace for on-device stream-id derivation. Records without a natural id
/// (e.g. location fixes) get `UUIDv5(NS, device + stream + canonical-record)` —
/// distinct per sample (the record carries a sub-second timestamp) yet stable
/// across retries. We stamp it into the record's `id` so the box uses the same
/// value verbatim (its own hash fallback never has to run).
const NS: Uuid = Uuid::from_u128(0x1e5f9c72_3a41_4b8d_9f26_7c0a5e3d81b4);

static DB_PATH: OnceLock<PathBuf> = OnceLock::new();
/// Namespacing for derived ids + the platform ingest key. Re-settable (a
/// pre-pair init can be refreshed once the device id is known).
static DEVICE_ID: Mutex<String> = Mutex::new(String::new());
static INGEST_KEY: Mutex<String> = Mutex::new(String::new());

/// Backoff schedule (seconds) indexed by attempt count, capped at 5 min. The
/// first retry waits too (30s, not 0): with an unreachable box, an immediate
/// retry just burns a QUIC dial per drain tick — on cellular that keeps the
/// radio from ever idling while offline.
const BACKOFF_SECS: [i64; 6] = [30, 60, 120, 240, 300, 300];

/// The longest wait for [`STRICT_ORDER`]'s rows. A batch of pictures is about
/// 2 MB, and a server that keeps refusing one (its disk is full) would
/// otherwise be sent it every five minutes, on cellular too.
const PHOTO_BACKOFF_SECS: i64 = 3600;

/// Microphone enqueues are refused past this many bytes of queued microphone
/// payload. Another stream's backlog never counts against it.
/// ~1 GiB ≈ 3 days of continuous non-silent audio backlog against an
/// unreachable box. Back-pressure, never eviction: once the producer deletes
/// its .m4a on a 0 return, the row here is the ONLY copy of that recording, so
/// rows must never be dropped to make room — instead new enqueues are refused
/// and the producer keeps its source file (audio retries via its orphan sweep
/// with a logged 7-day age-out). Only the microphone stream is gated here: the
/// photos collector keeps its own queue to a few pictures, and every other
/// stream writes bytes-to-KB rows from re-readable sources.
const MIC_CAP_BYTES: i64 = 1024 * 1024 * 1024;

/// The streams the drain sends first, in order. The drain sends one stream
/// until it is empty, a batch fails or the drain's time budget runs out, and
/// only then starts the next, so each stream waits for every stream ahead of it.
///
/// Shares go first: each is one row a person just sent. Contacts and calendar
/// are small, so sending them early costs the rest little. Location and
/// microphone rows are the only copy of what they record, so they leave before
/// the streams a collector can read again. Photos come late because a first
/// pass can be large: a favorite carries a picture.
const DRAIN_FIRST: [&str; 7] = [
    "bookmark",
    "contacts",
    "eventkit",
    "location",
    "microphone",
    "financekit",
    "photos",
];

/// The stream whose rows never overtake each other. A photo can be favorited,
/// then removed, and the server applies the records in the order they arrive:
/// a removal that went ahead of a favorite still in backoff would be undone by
/// it. So a photo row waits for every photo row queued before it.
const STRICT_ORDER: &str = "photos";

/// The stream the drain sends last. A first health backfill is hundreds of
/// thousands of rows, and ahead of the others it would use every drain's time
/// budget until it ran dry. HealthKit can read every sample again, so waiting
/// costs nothing but time.
const DRAIN_LAST: &str = "healthkit";

/// A stream's place in the drain: [`DRAIN_FIRST`] in its order, then any
/// stream not listed there, then [`DRAIN_LAST`].
fn drain_rank(stream: &str) -> usize {
    if stream == DRAIN_LAST {
        return usize::MAX;
    }
    DRAIN_FIRST
        .iter()
        .position(|s| *s == stream)
        .unwrap_or(DRAIN_FIRST.len())
}

/// Marker error for [`MIC_CAP_BYTES`], so the FFI can surface back-pressure as
/// its own return code instead of folding it into the generic failure bucket.
#[derive(Debug)]
pub struct CapacityReached;

impl std::fmt::Display for CapacityReached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "outbox microphone cap reached — enqueue refused, producer keeps its file")
    }
}
impl std::error::Error for CapacityReached {}

/// A batch claimed for delivery: the ids to ack/nack, and the box-shaped records.
pub struct Claimed {
    pub ids: Vec<String>,
    pub records: Vec<Value>,
}

/// Per-stream queue health for the device screen.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxStats {
    pub queued: i64,
    pub failing: i64,
    /// Unix seconds of the oldest queued row, or 0 if empty.
    pub oldest: i64,
}

/// Open + migrate the outbox at `db_path`. Call once at launch, before any
/// enqueue. `device_id` namespaces derived ids; `ingest_key` is the platform's
/// ingest action name (`ios_ingest`).
pub fn init(db_path: impl AsRef<Path>, device_id: &str, ingest_key: &str) -> Result<()> {
    let path = db_path.as_ref().to_path_buf();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let conn = open(&path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS outbox (
            source_stream_id TEXT PRIMARY KEY,
            stream           TEXT NOT NULL,
            skill_key        TEXT NOT NULL,
            payload          TEXT NOT NULL,
            created_at       INTEGER NOT NULL,
            attempts         INTEGER NOT NULL DEFAULT 0,
            next_attempt_at  INTEGER NOT NULL DEFAULT 0,
            claimed_at       INTEGER
         );
         CREATE INDEX IF NOT EXISTS idx_outbox_due ON outbox(stream, next_attempt_at);
         CREATE INDEX IF NOT EXISTS idx_outbox_created ON outbox(stream, created_at);",
    )?;

    // Migrate a device that already has the column under an earlier name
    // (`action_key`, then `applet_key`). CREATE TABLE IF NOT EXISTS is a no-op
    // on those, so without this every INSERT below fails against it, on a
    // queue holding undelivered records, which is the worst place to get this
    // wrong.
    //
    // Checked rather than attempted-and-ignored: swallowing the error would
    // also swallow a genuinely broken database. SQLite has had RENAME COLUMN
    // since 3.25 (2018).
    for earlier in ["action_key", "applet_key"] {
        let has: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('outbox') WHERE name = ?1")?
            .exists([earlier])?;
        if has {
            conn.execute_batch(&format!("ALTER TABLE outbox RENAME COLUMN {earlier} TO skill_key;"))?;
            tracing::info!("outbox: migrated {earlier} to skill_key");
        }
    }
    let _ = DB_PATH.set(path);
    *DEVICE_ID.lock().unwrap() = device_id.to_string();
    *INGEST_KEY.lock().unwrap() = ingest_key.to_string();
    Ok(())
}

/// Enqueue one record for `stream`. Idempotent: the same record enqueued twice
/// is one row. Synchronous and cheap — safe to call from a background OS
/// callback. `record` is the box-shaped record JSON; its `id` (if present) is
/// used as the dedup key, else one is derived and stamped in.
pub fn enqueue(stream: &str, record: Value) -> Result<()> {
    enqueue_deferred(stream, record, 0)
}

/// Like [`enqueue`], but the row only becomes due at the next wall-clock
/// multiple of `defer_secs` — so all records deferred with the same interval
/// batch onto ONE dial at the boundary instead of each earning its own at
/// staggered offsets. Used for low-urgency payloads (silent-chunk metadata)
/// that shouldn't wake the radio alone. `defer_secs = 0` means due now.
pub fn enqueue_deferred(stream: &str, mut record: Value, defer_secs: i64) -> Result<()> {
    let device = DEVICE_ID.lock().unwrap().clone();
    let skill_key = {
        let k = INGEST_KEY.lock().unwrap().clone();
        if k.is_empty() {
            "ios_ingest".to_string()
        } else {
            k
        }
    };

    let id = match record.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(id) => id.to_string(),
        None => {
            let canon = serde_json::to_string(&record).unwrap_or_default();
            let name = format!("{device}\u{1f}{stream}\u{1f}{canon}");
            let id = Uuid::new_v5(&NS, name.as_bytes()).to_string();
            record["id"] = Value::String(id.clone());
            id
        }
    };
    let payload = serde_json::to_string(&record)?;
    let due = if defer_secs > 0 {
        let n = now();
        n + defer_secs - (n % defer_secs) // align to the wall-clock grid
    } else {
        0
    };

    let conn = conn()?;
    if stream == "microphone" && payload.len() > 65_536 {
        // Metadata-only silent rows (~300B) are exempt: they cannot fill a
        // disk, and refusing them makes the producer's orphan sweep re-upload
        // silence as full audio while the timeline loses its coverage rows.
        // octet_length reads a row's header and never loads its payload.
        let live_bytes: i64 = conn.query_row(
            "SELECT COALESCE(SUM(octet_length(payload)), 0) FROM outbox WHERE stream = 'microphone'",
            [],
            |r| r.get(0),
        )?;
        if live_bytes > MIC_CAP_BYTES {
            return Err(anyhow::Error::new(CapacityReached));
        }
    }
    conn.execute(
        "INSERT OR IGNORE INTO outbox
           (source_stream_id, stream, skill_key, payload, created_at, attempts, next_attempt_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![id, stream, skill_key, payload, now(), due],
    )?;
    Ok(())
}

/// Streams that have rows due for delivery right now, in the order the drain
/// should send them (`drain_rank`, then by name).
pub fn due_streams() -> Result<Vec<String>> {
    let conn = conn()?;
    let now = now();
    let mut stmt = conn.prepare(
        "SELECT DISTINCT stream FROM outbox WHERE claimed_at IS NULL AND next_attempt_at <= ?1",
    )?;
    let rows = stmt.query_map(params![now], |r| r.get::<_, String>(0))?;
    let mut streams = rows.collect::<std::result::Result<Vec<_>, _>>()?;
    streams.sort_by(|a, b| (drain_rank(a), a).cmp(&(drain_rank(b), b)));
    Ok(streams)
}

/// Streams with rows the drain is sending, should have sent by now, or will
/// send again after a send that failed. A row held back on purpose
/// (`enqueue_deferred`) is none of those until its time comes. The upload's
/// stream report sends this, so the server does not read "nothing arrived"
/// while the rows are still on the phone.
pub fn waiting_streams() -> Result<Vec<String>> {
    let conn = conn()?;
    let mut stmt = conn.prepare(
        "SELECT DISTINCT stream FROM outbox
         WHERE next_attempt_at <= ?1 OR attempts > 0 OR claimed_at IS NOT NULL
         ORDER BY stream",
    )?;
    let rows = stmt.query_map(params![now()], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// The `skill_key` (ingest binary name) for a stream's queued rows.
pub fn skill_key_for(stream: &str) -> Result<Option<String>> {
    let conn = conn()?;
    let key: Option<String> = conn
        .query_row(
            "SELECT skill_key FROM outbox WHERE stream = ?1 LIMIT 1",
            params![stream],
            |r| r.get(0),
        )
        .ok();
    Ok(key)
}

/// Claim up to `max_rows` / `max_bytes` due rows for `stream`, marking them
/// in-flight. Returns their ids + records. Always yields at least one row if any
/// is due (even if a single row exceeds `max_bytes`).
///
/// Rows leave in the order they were queued, which the health collector relies
/// on: it queues sleep first and heart rate last. That order is the rowid.
/// SQLite gives a new row one more than the largest rowid in the table, so it
/// never goes backward the way `created_at` can when the clock is set back, and
/// it breaks the ties `created_at` has within one second. A VACUUM can
/// renumber rowids, and none runs on this file.
pub fn claim_batch(stream: &str, max_bytes: usize, max_rows: usize) -> Result<Claimed> {
    let conn = conn()?;
    let now = now();
    // Everything before the first row of a strict stream that is in flight or
    // waiting out a backoff; every row of any other stream.
    let before: i64 = if stream == STRICT_ORDER {
        conn.query_row(
            "SELECT COALESCE(MIN(rowid), 9223372036854775807) FROM outbox
             WHERE stream = ?1 AND (claimed_at IS NOT NULL OR next_attempt_at > ?2)",
            params![stream, now],
            |r| r.get(0),
        )?
    } else {
        i64::MAX
    };
    let mut stmt = conn.prepare(
        "SELECT source_stream_id, payload FROM outbox
         WHERE stream = ?1 AND claimed_at IS NULL AND next_attempt_at <= ?2 AND rowid < ?4
         ORDER BY rowid LIMIT ?3",
    )?;

    // Rows are read one at a time and the read stops at the byte limit, so a
    // queue of large rows (audio, pictures) never loads more than one batch.
    let mut ids = Vec::new();
    let mut records = Vec::new();
    let mut unreadable = Vec::new();
    let mut bytes = 0usize;
    let mut rows = stmt.query(params![stream, now, max_rows as i64, before])?;
    while let Some(row) = rows.next()? {
        let payload: String = row.get(1)?;
        if !ids.is_empty() && bytes + payload.len() > max_bytes {
            break;
        }
        let id: String = row.get(0)?;
        match serde_json::from_str::<Value>(&payload) {
            Ok(v) => {
                bytes += payload.len();
                records.push(v);
                ids.push(id);
            }
            Err(_) => unreadable.push(id),
        }
    }
    drop(rows);
    drop(stmt);
    // A row that no longer parses can never be sent. Drop it so it doesn't
    // wedge the queue forever.
    for id in unreadable {
        conn.execute("DELETE FROM outbox WHERE source_stream_id = ?1", params![id])?;
    }

    if !ids.is_empty() {
        let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!("UPDATE outbox SET claimed_at = ? WHERE source_stream_id IN ({placeholders})");
        let mut p: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(now)];
        for id in &ids {
            p.push(Box::new(id.clone()));
        }
        let refs: Vec<&dyn rusqlite::ToSql> = p.iter().map(|b| b.as_ref()).collect();
        conn.execute(&sql, refs.as_slice())?;
    }
    Ok(Claimed { ids, records })
}

/// Durably delivered — remove the rows.
pub fn ack(ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let conn = conn()?;
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("DELETE FROM outbox WHERE source_stream_id IN ({placeholders})");
    let refs: Vec<&dyn rusqlite::ToSql> = ids.iter().map(|i| i as &dyn rusqlite::ToSql).collect();
    conn.execute(&sql, refs.as_slice())?;
    Ok(())
}

/// Delivery failed — bump attempts, set the backoff gate, release the claim.
pub fn nack(ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let conn = conn()?;
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    // attempts+1, next_attempt_at = now + backoff(min(attempts,5)) + jitter.
    let sql = format!(
        "UPDATE outbox
         SET attempts = attempts + 1,
             claimed_at = NULL,
             next_attempt_at = ?1 + CASE
                WHEN attempts >= 5 AND stream = '{STRICT_ORDER}' THEN {PHOTO_BACKOFF_SECS}
                WHEN attempts >= 5 THEN {b5}
                WHEN attempts = 4 THEN {b4}
                WHEN attempts = 3 THEN {b3}
                WHEN attempts = 2 THEN {b2}
                WHEN attempts = 1 THEN {b1}
                ELSE {b0} END
         WHERE source_stream_id IN ({placeholders})",
        b0 = BACKOFF_SECS[0], b1 = BACKOFF_SECS[1], b2 = BACKOFF_SECS[2],
        b3 = BACKOFF_SECS[3], b4 = BACKOFF_SECS[4], b5 = BACKOFF_SECS[5],
    );
    // Small jitter so many rows don't all wake together.
    let base = now() + (rand::random::<f64>() * 10.0) as i64;
    let mut p: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(base)];
    for id in ids {
        p.push(Box::new(id.clone()));
    }
    let refs: Vec<&dyn rusqlite::ToSql> = p.iter().map(|b| b.as_ref()).collect();
    conn.execute(&sql, refs.as_slice())?;
    Ok(())
}

/// Make every unclaimed row due now — an explicit user "Sync now" bypasses
/// both retry backoff and deferred (silent-chunk) gates. Safe: the box dedups
/// on source_stream_id, so an early resend is harmless.
pub fn clear_backoff() -> Result<()> {
    let conn = conn()?;
    conn.execute(
        "UPDATE outbox SET next_attempt_at = 0 WHERE claimed_at IS NULL",
        [],
    )?;
    Ok(())
}

/// Release any in-flight claims — call once at launch so a drain interrupted by
/// a crash/termination is retried rather than stranded.
pub fn reset_stale() -> Result<()> {
    let conn = conn()?;
    conn.execute("UPDATE outbox SET claimed_at = NULL WHERE claimed_at IS NOT NULL", [])?;
    Ok(())
}

/// Queue health for a stream (device screen).
pub fn stats(stream: &str) -> Result<OutboxStats> {
    let conn = conn()?;
    let (queued, failing, oldest): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*),
                COALESCE(SUM(CASE WHEN attempts > 0 THEN 1 ELSE 0 END), 0),
                COALESCE(MIN(created_at), 0)
         FROM outbox WHERE stream = ?1",
        params![stream],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(OutboxStats { queued, failing, oldest })
}

/// Queue health for every stream that has rows, in one query (the iOS
/// widget's snapshot). A stream with nothing queued is absent.
pub fn stats_all() -> Result<Vec<(String, OutboxStats)>> {
    let conn = conn()?;
    let mut stmt = conn.prepare(
        "SELECT stream,
                COUNT(*),
                COALESCE(SUM(CASE WHEN attempts > 0 THEN 1 ELSE 0 END), 0),
                COALESCE(MIN(created_at), 0)
         FROM outbox GROUP BY stream",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            OutboxStats { queued: r.get(1)?, failing: r.get(2)?, oldest: r.get(3)? },
        ))
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// The most recent `n` records for a stream (newest first) — device-screen log.
pub fn recent(stream: &str, n: usize) -> Result<Vec<Value>> {
    let conn = conn()?;
    let mut stmt = conn.prepare(
        "SELECT payload FROM outbox WHERE stream = ?1 ORDER BY created_at DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![stream, n as i64], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        if let Ok(v) = serde_json::from_str::<Value>(&row?) {
            out.push(v);
        }
    }
    Ok(out)
}

// ─── internals ───────────────────────────────────────────────────────────────

fn conn() -> Result<Connection> {
    let path = DB_PATH
        .get()
        .ok_or_else(|| anyhow!("outbox not initialized — call outbox::init() at launch"))?;
    open(path)
}

fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    // WAL + busy timeout so the sync enqueue and the async drain coexist.
    conn.pragma_update(None, "journal_mode", "WAL").ok();
    conn.pragma_update(None, "busy_timeout", 5000).ok();
    Ok(conn)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The DB path is process-global and set once, so every test shares one
    /// file. A test holds this guard for its whole run: it starts from an empty
    /// outbox, and the file is removed when the guard drops.
    struct TestDb {
        dir: PathBuf,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for TestDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn test_db() -> TestDb {
        static LOCK: Mutex<()> = Mutex::new(());
        // A failed test poisons the lock. The next test still gets a fresh file.
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("outbox-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        init(dir.join("outbox.sqlite"), "device-test", "ios_ingest").unwrap();
        TestDb { dir, _lock: lock }
    }

    /// Claim and ack one stream until it is empty, as the drain does, and
    /// return the ids in the order they left.
    fn drain_ids(stream: &str, batch_rows: usize) -> Vec<String> {
        let mut sent = Vec::new();
        loop {
            let batch = claim_batch(stream, 1 << 20, batch_rows).unwrap();
            if batch.ids.is_empty() {
                return sent;
            }
            ack(&batch.ids).unwrap();
            sent.extend(batch.ids);
        }
    }

    /// `stats_all` must agree with per-stream `stats`, count a nacked row as
    /// failing, and drop a stream once its rows are acked.
    #[test]
    fn stats_all_matches_per_stream_stats() {
        let _db = test_db();

        enqueue("location", json!({"id": "l1"})).unwrap();
        enqueue("location", json!({"id": "l2"})).unwrap();
        enqueue("healthkit", json!({"id": "h1"})).unwrap();
        let claimed = claim_batch("healthkit", 1 << 20, 10).unwrap();
        nack(&claimed.ids).unwrap();

        let all: std::collections::BTreeMap<_, _> = stats_all().unwrap().into_iter().collect();
        assert_eq!(all.len(), 2);
        assert_eq!(all["location"].queued, 2);
        assert_eq!(all["location"].failing, 0);
        assert_eq!(all["healthkit"].queued, 1);
        assert_eq!(all["healthkit"].failing, 1);
        assert_eq!(all["location"].oldest, stats("location").unwrap().oldest);

        let loc = claim_batch("location", 1 << 20, 10).unwrap();
        ack(&loc.ids).unwrap();
        let all: std::collections::BTreeMap<_, _> = stats_all().unwrap().into_iter().collect();
        assert!(!all.contains_key("location"));
    }

    /// Health queued before everything else still drains last. A stream the
    /// list does not name drains after the listed ones and before health.
    #[test]
    fn due_streams_puts_health_last() {
        let _db = test_db();
        for (stream, id) in [
            ("healthkit", "hr-1"),
            ("unlisted", "u-1"),
            ("photos", "photo-1"),
            ("financekit", "txn-1"),
            ("microphone", "chunk-1"),
            ("location", "fix-1"),
            ("eventkit", "event-1"),
            ("contacts", "contact-1"),
            ("bookmark", "share-1"),
        ] {
            enqueue(stream, json!({ "id": id })).unwrap();
        }

        assert_eq!(
            due_streams().unwrap(),
            [
                "bookmark",
                "contacts",
                "eventkit",
                "location",
                "microphone",
                "financekit",
                "photos",
                "unlisted",
                "healthkit",
            ]
        );
    }

    /// A stream in backoff drops out of the order until it is due again, and
    /// takes its place back once it is.
    #[test]
    fn waiting_streams_are_due_in_flight_or_retrying_and_never_deferred() {
        let _db = test_db();
        enqueue("location", json!({"id": "fix-1"})).unwrap();
        enqueue("microphone", json!({"id": "chunk-1"})).unwrap();
        enqueue("contacts", json!({"id": "contact-1"})).unwrap();
        enqueue_deferred("healthkit", json!({"id": "quiet-1"}), 1800).unwrap();
        // In flight, and then waiting out the backoff of a send that failed.
        let sending = claim_batch("microphone", 1 << 20, 10).unwrap();
        assert_eq!(waiting_streams().unwrap(), ["contacts", "location", "microphone"]);
        nack(&sending.ids).unwrap();
        assert!(!due_streams().unwrap().contains(&"microphone".to_string()));
        assert_eq!(waiting_streams().unwrap(), ["contacts", "location", "microphone"]);
        // Delivered.
        for stream in ["location", "contacts"] {
            ack(&claim_batch(stream, 1 << 20, 10).unwrap().ids).unwrap();
        }
        assert_eq!(waiting_streams().unwrap(), ["microphone"]);
    }

    #[test]
    fn due_streams_skips_a_stream_in_backoff() {
        let _db = test_db();
        enqueue("healthkit", json!({"id": "sleep-1"})).unwrap();
        enqueue("contacts", json!({"id": "contact-1"})).unwrap();
        let claimed = claim_batch("contacts", 1 << 20, 10).unwrap();
        nack(&claimed.ids).unwrap();

        assert_eq!(due_streams().unwrap(), ["healthkit"]);
        clear_backoff().unwrap();
        assert_eq!(due_streams().unwrap(), ["contacts", "healthkit"]);
    }

    /// Rows leave in the order they were queued: across batches, within one
    /// second, whatever their ids sort as, and when the clock was set back
    /// partway through. Queuing a row again keeps its first place.
    #[test]
    fn claim_batch_keeps_queue_order() {
        let _db = test_db();
        // Ids that sort against the queue order, as the health collector
        // queues them: sleep, then steps, then heart rate.
        let queued = [
            "z-sleep-1",
            "y-sleep-2",
            "m-steps-1",
            "l-steps-2",
            "b-hr-1",
            "a-hr-2",
        ];
        for id in queued {
            enqueue("healthkit", json!({ "id": id })).unwrap();
        }
        enqueue("healthkit", json!({ "id": "z-sleep-1" })).unwrap();
        // The clock went back an hour before the heart rate rows were queued.
        conn()
            .unwrap()
            .execute(
                "UPDATE outbox SET created_at = created_at - 3600 WHERE source_stream_id LIKE '%-hr-%'",
                [],
            )
            .unwrap();

        assert_eq!(drain_ids("healthkit", 2), queued);
    }

    /// A nacked batch waits out its backoff while the rows behind it go
    /// ahead. Once it is due again it leads, and nothing is lost.
    #[test]
    fn a_nacked_batch_leads_again_once_due() {
        let _db = test_db();
        for id in ["sleep-1", "sleep-2", "steps-1", "hr-1"] {
            enqueue("healthkit", json!({ "id": id })).unwrap();
        }
        let first = claim_batch("healthkit", 1 << 20, 2).unwrap();
        assert_eq!(first.ids, ["sleep-1", "sleep-2"]);
        nack(&first.ids).unwrap();

        assert_eq!(drain_ids("healthkit", 1), ["steps-1", "hr-1"]);
        clear_backoff().unwrap();
        assert_eq!(drain_ids("healthkit", 10), ["sleep-1", "sleep-2"]);
        assert_eq!(stats("healthkit").unwrap().queued, 0);
    }

    /// Photo rows never overtake one another: while an earlier one is in
    /// flight or in backoff, nothing behind it is handed out.
    #[test]
    fn photos_wait_for_the_rows_queued_before_them() {
        let _db = test_db();
        for id in ["p1#favorite", "p1#removed", "p2#favorite"] {
            enqueue("photos", json!({ "id": id })).unwrap();
        }
        let first = claim_batch("photos", 1 << 20, 1).unwrap();
        assert_eq!(first.ids, ["p1#favorite"]);
        assert!(claim_batch("photos", 1 << 20, 10).unwrap().ids.is_empty(), "in flight");

        nack(&first.ids).unwrap();
        assert!(claim_batch("photos", 1 << 20, 10).unwrap().ids.is_empty(), "in backoff");

        clear_backoff().unwrap();
        assert_eq!(drain_ids("photos", 2), ["p1#favorite", "p1#removed", "p2#favorite"]);
    }

    /// The byte limit bounds a batch, and one row over it still leaves.
    #[test]
    fn claim_batch_stops_at_the_byte_limit() {
        let _db = test_db();
        for id in ["a", "b", "c"] {
            enqueue("photos", json!({ "id": id, "image_data": "x".repeat(1000) })).unwrap();
        }
        assert_eq!(claim_batch("photos", 2100, 10).unwrap().ids, ["a", "b"]);
        reset_stale().unwrap();
        assert_eq!(claim_batch("photos", 10, 10).unwrap().ids, ["a"]);
    }
}
