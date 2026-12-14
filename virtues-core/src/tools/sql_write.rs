//! `sql_write` — the scoped write path into skill-owned tables.
//!
//! Runs one statement logged in as the `virtues_skill_writer` PG role
//! (`database::restricted`), whose grants cover DML **inside `skill_*`
//! schemas only** (migration 0054 + the boot grants in `server::skill_views`).
//! Scope is enforced by Postgres, not by parsing
//! the SQL: a statement touching `data_*` / `app_*` / anything else fails
//! with a permission error at the database.
//!
//! One statement per call, over the extended protocol — a smuggled
//! multi-statement string is a protocol error, not an escape.

use sqlx::PgPool;

use super::executor::{ToolError, ToolResult};

const SQL_MAX: usize = 16 * 1024;
const RETURN_ROWS_MAX: usize = 500;

/// `timezone` is the owner's; it only puts returned times on their clock.
/// `run_id` is the skill run the write is part of, which records the rows it
/// wrote so the run can show them. `schema` is the skill whose turn or run
/// this is: its own tables need no schema in the statement.
pub async fn execute(
    pool: &PgPool,
    arguments: serde_json::Value,
    timezone: Option<&str>,
    run_id: Option<&str>,
    schema: Option<&str>,
) -> Result<ToolResult, ToolError> {
    let sql = arguments
        .get("sql")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ToolError::InvalidParameters("sql is required".into()))?;

    let owned_sql = match one_statement(sql) {
        Ok(sql) => sql,
        Err(why) => return Ok(fail(why)),
    };

    let mut tx = match crate::database::restricted::begin(pool, crate::database::restricted::Login::Writer).await {
        Ok(tx) => tx,
        Err(e) => return Ok(fail(&format!("begin failed: {e}"))),
    };
    // `public` is never on the search path, so an unqualified name cannot
    // fall through to it even on PG versions where PUBLIC holds
    // create-in-public. With no skill to write for, every name is
    // qualified; a skill's own schema alone lets its tables go without.
    for setup in ["SET LOCAL statement_timeout = '5s'", "SET LOCAL search_path = ''"] {
        if let Err(e) = sqlx::query(setup).execute(&mut *tx).await {
            return Ok(fail(&format!("setup failed: {e}")));
        }
    }
    if let Err(e) = crate::server::skill_views::set_skill_search_path(&mut tx, schema, false).await {
        return Ok(fail(&format!("setup failed: {e}")));
    }

    let written = match write_one(&mut tx, &owned_sql).await {
        Ok(written) => written,
        Err(e) => {
            tx.rollback().await.ok();
            return Ok(fail(&e.to_string()));
        }
    };
    if let Err(e) = tx.commit().await {
        return Ok(fail(&format!("commit failed: {e}")));
    }
    record(pool, run_id, schema, &owned_sql, written.affected as i64).await;
    let Some(rows) = written.rows else {
        return Ok(ToolResult::success(serde_json::json!({ "rows_affected": written.affected })));
    };
    let capped = rows.len().min(RETURN_ROWS_MAX);
    // The write has committed; a failed zone lookup only leaves the
    // returned times in UTC, marked `+00:00`.
    let zone = crate::timezone::resolve_timezone(pool, timezone)
        .await
        .inspect_err(|e| tracing::warn!(error = %e, "sql_write: zone lookup failed; times stay UTC"))
        .ok();
    let json_rows = super::sql_query::convert_rows_to_json(&rows[..capped], zone.as_deref());
    Ok(ToolResult::success(serde_json::json!({
        "rows": json_rows,
        "row_count": rows.len(),
    })))
}

/// `sql`, trimmed and without a trailing semicolon, when it is one statement
/// of at most 16 KB, or why not. Interior semicolons are refused here with a
/// sentence; the extended protocol would refuse them anyway, less helpfully.
/// A view's `virtues.write` checks its SQL the same way.
pub(crate) fn one_statement(sql: &str) -> Result<String, &'static str> {
    let sql = sql.trim();
    if sql.len() > SQL_MAX {
        return Err("statement too long (16KB max)");
    }
    let sql = sql.trim_end_matches(';').trim_end();
    if sql.contains(';') {
        return Err("one statement per call — split multiple statements into separate calls");
    }
    Ok(sql.to_string())
}

/// What one write did: the rows it changed, and the rows it returned when it
/// has a `RETURNING` clause.
pub(crate) struct Written {
    pub affected: u64,
    pub rows: Option<Vec<sqlx::postgres::PgRow>>,
}

/// Run one checked statement ([`one_statement`]) in `tx`. RETURNING is found
/// as a whole word, so the word inside a string literal does not count.
pub(crate) async fn write_one(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    sql: &str,
) -> Result<Written, sqlx::Error> {
    let lower = sql.to_lowercase();
    let wants_rows = lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|w| w == "returning");
    if wants_rows {
        let rows = sqlx::query(sql).fetch_all(&mut **tx).await?;
        Ok(Written { affected: rows.len() as u64, rows: Some(rows) })
    } else {
        let done = sqlx::query(sql).execute(&mut **tx).await?;
        Ok(Written { affected: done.rows_affected(), rows: None })
    }
}

/// Record on the run the rows a committed write touched, by the table's
/// qualified name however the statement wrote it. A record that fails is
/// logged: the write itself has happened.
async fn record(pool: &PgPool, run_id: Option<&str>, schema: Option<&str>, sql: &str, rows: i64) {
    let (Some(run_id), Some(table)) = (run_id, target_table(sql)) else { return };
    let table = match schema {
        Some(s) if !table.contains('.') => format!("{s}.{table}"),
        _ => table,
    };
    if let Err(e) = crate::scheduler::skills::record_rows_output(pool, run_id, &table, rows).await {
        tracing::warn!(run_id, table, error = %e, "could not record the rows a run wrote");
    }
}

/// The table an INSERT, UPDATE or DELETE writes: the name after `INSERT
/// INTO`, `UPDATE` or `DELETE FROM`.
pub(crate) fn target_table(sql: &str) -> Option<String> {
    let words: Vec<String> = sql.split_whitespace().map(|w| w.to_lowercase()).collect();
    let after = match words.first()?.as_str() {
        "insert" | "delete" => 2,
        "update" => 1,
        _ => return None,
    };
    let name = words.get(after)?;
    let name = name.split(['(', ',']).next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn fail(msg: &str) -> ToolResult {
    ToolResult::success(serde_json::json!({
        "status": "error",
        "error": msg,
        "hint": "sql_write can only touch tables in skill_* schemas (create them with the skill tool's setup action, tables)",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_a_write_names() {
        assert_eq!(target_table("INSERT INTO skill_water.drinks (ml) VALUES (250)").as_deref(), Some("skill_water.drinks"));
        assert_eq!(target_table("insert into skill_water.drinks(ml) values (1)").as_deref(), Some("skill_water.drinks"));
        assert_eq!(target_table("UPDATE skill_water.drinks SET ml = 1").as_deref(), Some("skill_water.drinks"));
        assert_eq!(target_table("DELETE FROM skill_water.drinks WHERE true").as_deref(), Some("skill_water.drinks"));
        assert_eq!(target_table("WITH x AS (SELECT 1) INSERT INTO t VALUES (1)"), None);
    }

    /// A skill's own write names its table without the schema, and
    /// `public` is still out of reach.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_skills_write_names_its_own_tables_without_the_schema(pool: PgPool) {
        sqlx::query("CREATE SCHEMA skill_water").execute(&pool).await.unwrap();
        sqlx::query("CREATE TABLE skill_water.drinks (ml integer)").execute(&pool).await.unwrap();
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        crate::database::restricted::ensure_logins(&pool).await;
        let write = |sql: &str, schema: Option<&'static str>| {
            let pool = pool.clone();
            let args = serde_json::json!({ "sql": sql });
            async move { execute(&pool, args, None, None, schema).await.unwrap().data }
        };
        assert_eq!(write("INSERT INTO drinks (ml) VALUES (250)", Some("skill_water")).await["rows_affected"], 1);
        assert_eq!(write("INSERT INTO drinks (ml) VALUES (250)", None).await["status"], "error");
        assert_eq!(write("DELETE FROM data_calendar_event", Some("skill_water")).await["status"], "error");
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM skill_water.drinks").fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1);
    }
}
