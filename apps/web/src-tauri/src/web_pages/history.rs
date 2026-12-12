//! The web pages' history: each visit a page finishes, written to a small
//! SQLite file in the app's data folder. The collector that ships in the Mac
//! app reads it as one more browser (`BrowserMonitor`, `browser = "virtues"`)
//! and sends it to the server with the other browsers' history, so a page
//! read here shows in the day and in search like one read in Safari.
//!
//! A dev profile's file is under its own folder (`ui_data_dir`), which the
//! collector does not read, so test browsing never reaches a real server.
//!
//! WebKit often finishes a page before it has a title, so a visit with no
//! title waits up to `TITLE_WAIT` for the page's title before it is written.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection};
use serde_json::Value;

const TITLE_WAIT: Duration = Duration::from_secs(3);

/// The file's name in the app's data folder. The collector names it too.
pub const FILE_NAME: &str = "browser-history.sqlite";

struct Visit {
    url: String,
    /// Unix seconds.
    at: f64,
}

struct History {
    conn: Mutex<Connection>,
    /// Visits waiting for their page's title, by page id.
    waiting: Mutex<HashMap<String, Visit>>,
}

static HISTORY: OnceLock<History> = OnceLock::new();

/// Open the history file in the app's data folder, on the first command.
/// History is off, with a line on stderr, if it cannot be opened.
pub fn open_once(app: &tauri::AppHandle) {
    static TRIED: std::sync::Once = std::sync::Once::new();
    TRIED.call_once(|| match virtues_lib::ui_data_dir(app) {
        Some(dir) => {
            if let Err(e) = open(&dir) {
                eprintln!("[web_history] history is off: {e}");
            }
        }
        None => eprintln!("[web_history] history is off: no data folder"),
    });
}

/// Open (or make) the history file in `dir`.
fn open(dir: &Path) -> rusqlite::Result<()> {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("[web_history] cannot make {}: {e}", dir.display());
    }
    let conn = Connection::open(dir.join(FILE_NAME))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS visits (
             id INTEGER PRIMARY KEY,
             url TEXT NOT NULL,
             title TEXT,
             visit_time REAL NOT NULL
         );
         CREATE INDEX IF NOT EXISTS visits_time ON visits (visit_time);",
    )?;
    let _ = HISTORY.set(History { conn: Mutex::new(conn), waiting: Mutex::new(HashMap::new()) });
    Ok(())
}

/// Note a core event: a `visit`, or a `page` whose title a waiting visit needs.
pub fn on_event(event: &Value) {
    let Some(h) = HISTORY.get() else { return };
    let text = |k: &str| event.get(k).and_then(Value::as_str).unwrap_or("");
    let id = text("id").to_string();
    match text("type") {
        "visit" => {
            let url = text("url");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return;
            }
            let at = event.get("at").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
            let visit = Visit { url: url.to_string(), at };
            // A visit still waiting is written now, without a title.
            if let Some(prev) = h.waiting.lock().unwrap().remove(&id) {
                h.write(&prev, None);
            }
            let title = text("title");
            if !title.is_empty() {
                h.write(&visit, Some(title));
                return;
            }
            h.waiting.lock().unwrap().insert(id.clone(), visit);
            std::thread::spawn(move || {
                std::thread::sleep(TITLE_WAIT);
                let Some(h) = HISTORY.get() else { return };
                // Only this visit: a newer one for the page waits on its own.
                let mut waiting = h.waiting.lock().unwrap();
                if waiting.get(&id).is_some_and(|v| v.at == at) {
                    let v = waiting.remove(&id).expect("checked above");
                    drop(waiting);
                    h.write(&v, None);
                }
            });
        }
        "page" => {
            let title = text("title");
            if title.is_empty() {
                return;
            }
            let mut waiting = h.waiting.lock().unwrap();
            if waiting.get(&id).is_some_and(|v| v.url == text("url")) {
                let v = waiting.remove(&id).expect("checked above");
                drop(waiting);
                h.write(&v, Some(title));
            }
        }
        _ => {}
    }
}

/// The pages visited, newest first, one row for each address at its latest
/// visit. `query` matches the address or the title.
pub fn list(query: &str, limit: u32) -> rusqlite::Result<Value> {
    let Some(h) = HISTORY.get() else { return Ok(Value::Array(vec![])) };
    let conn = h.conn.lock().unwrap();
    let pattern = format!("%{}%", query.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let mut stmt = conn.prepare(
        "SELECT url, title, max(visit_time) AS at FROM visits \
         WHERE url LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\' \
         GROUP BY url ORDER BY at DESC LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![pattern, limit], |r| {
            Ok(serde_json::json!({
                "url": r.get::<_, String>(0)?,
                "title": r.get::<_, Option<String>>(1)?,
                "at": r.get::<_, f64>(2)? * 1000.0,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

/// Delete the visits from `since` (unix ms) on, or all of them, and any
/// still waiting for a title. Returns how many went.
pub fn clear(since_ms: Option<f64>) -> rusqlite::Result<usize> {
    let Some(h) = HISTORY.get() else { return Ok(0) };
    h.waiting.lock().unwrap().clear();
    let conn = h.conn.lock().unwrap();
    let since = since_ms.map_or(f64::MIN, |ms| ms / 1000.0);
    conn.execute("DELETE FROM visits WHERE visit_time >= ?1", params![since])
}

impl History {
    fn write(&self, v: &Visit, title: Option<&str>) {
        let conn = self.conn.lock().unwrap();
        if let Err(e) = conn.execute(
            "INSERT INTO visits (url, title, visit_time) VALUES (?1, ?2, ?3)",
            params![v.url, title, v.at],
        ) {
            eprintln!("[web_history] visit not written: {e}");
        }
    }
}
