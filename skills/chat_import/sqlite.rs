//! Opening an uploaded SQLite file and reading its shape.
//!
//! The file is the person's own, but it arrives over the network, so it is
//! opened read-only with SQLite's defensive mode on and the schema untrusted:
//! a view or trigger in it cannot call anything with side effects.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::config::DbConfig;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};

/// The first 16 bytes of every SQLite database file.
pub const MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// Open `path` read-only. `immutable` says nothing else will touch the file,
/// so SQLite reads it as it is and writes no `-wal` or `-shm` beside it: true
/// for a staged upload, which is a snapshot. A copy taken out of a zip may
/// have its `-wal` beside it, which SQLite then applies.
pub fn open(path: &Path, immutable: bool) -> Result<Connection> {
    let mut uri = format!("file:{}?mode=ro", percent_encode(&path.to_string_lossy()));
    if immutable {
        uri.push_str("&immutable=1");
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&uri, flags)
        .context("This database could not be opened. It may be damaged; copy it again and retry.")?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    Ok(conn)
}

/// The names of the database's tables.
pub fn tables(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .context("This database could not be read. It may be damaged; copy it again and retry.")?;
    let names = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

/// The column names of `table`, empty when there is no such table.
pub fn columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let names = stmt.query_map([table], |r| r.get::<_, String>(0))?;
    Ok(names.collect::<rusqlite::Result<_>>()?)
}

/// Whether `table` has every column in `names`.
pub fn has_columns(conn: &Connection, table: &str, names: &[&str]) -> Result<bool> {
    let cols = columns(conn, table)?;
    Ok(names.iter().all(|n| cols.contains(*n)))
}

/// Column `i` as text. Agents store text in TEXT columns, but a column can
/// hold any type in SQLite, so a blob or number is read as text too.
pub fn text(row: &Row, i: usize) -> rusqlite::Result<Option<String>> {
    Ok(match row.get_ref(i)? {
        ValueRef::Null => None,
        ValueRef::Text(b) | ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
    })
}

/// A path as a URI path: every byte but the unreserved ones and `/` escaped,
/// so `?`, `#` and `%` in a folder name stay part of the name.
fn percent_encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_a_file_in_a_folder_with_awkward_characters_without_writing_beside_it() {
        let dir = std::env::temp_dir().join(format!("chat import test #{} 100%?", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.upload");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE sessions (id TEXT); INSERT INTO sessions VALUES ('a');")
                .unwrap();
        }
        let conn = open(&path, true).unwrap();
        assert!(tables(&conn).unwrap().contains("sessions"));
        assert!(columns(&conn, "sessions").unwrap().contains("id"));
        assert!(columns(&conn, "missing").unwrap().is_empty());
        assert!(conn.execute("INSERT INTO sessions VALUES ('b')", []).is_err());
        drop(conn);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["state.upload"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
