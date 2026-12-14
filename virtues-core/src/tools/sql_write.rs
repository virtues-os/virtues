//! `sql_write` — the scoped write path into skill-owned tables.
//!
//! Runs one statement logged in as the `virtues_skill_writer` PG role
//! (`database::restricted`), whose grants cover DML **inside `skill_*`
//! schemas only** (migration 0054 + the boot grants in `server::skill_views`).
//! Scope is enforced by Postgres, not by parsing
//! the SQL: a statement touching `data_*` / `app_*` / anything else fails
//! with a permission error at the database.
//!
//! A run started by something said aloud is the exception. The writer login
//! may write every skill's tables, so its statement is read here as well: it
//! must be a plain INSERT into a table of the run's own skill
//! ([`only_adds`], [`adds_to_own`]). Anything this cannot read is refused.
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
/// this is: its own tables need no schema in the statement. `add_only` is a
/// run started by something said aloud, which may add rows to its own
/// skill's tables and change none.
pub async fn execute(
    pool: &PgPool,
    arguments: serde_json::Value,
    timezone: Option<&str>,
    run_id: Option<&str>,
    schema: Option<&str>,
    add_only: bool,
) -> Result<ToolResult, ToolError> {
    let sql = arguments
        .get("sql")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ToolError::InvalidParameters("sql is required".into()))?;

    if sql.len() > SQL_MAX {
        return Ok(fail("statement too long (16KB max)"));
    }
    // Single statement only. A trailing semicolon is tolerated; interior ones
    // are rejected up front with a legible error (the extended protocol would
    // reject them anyway, less helpfully).
    if sql.trim_end_matches(';').contains(';') {
        return Ok(fail("one statement per call — split multiple statements into separate calls"));
    }

    if add_only && !only_adds(sql) {
        return Ok(fail(
            "this run was started by something said aloud, so it may only add rows: one INSERT, with no ON CONFLICT … DO UPDATE",
        ));
    }
    if add_only && !adds_to_own(sql, schema) {
        return Ok(fail(
            "this run was started by something said aloud, so it may only add rows to this skill's own tables: INSERT INTO <table> …, with no other skill's schema",
        ));
    }

    let owned_sql = sql.trim_end_matches(';').to_string();
    // RETURNING as a whole word (not the substring inside e.g. a string
    // literal "returning"). Word-boundary check on lowercased tokens.
    let lower = owned_sql.to_lowercase();
    let wants_rows = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| w == "returning");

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

    if wants_rows {
        match sqlx::query(&owned_sql).fetch_all(&mut *tx).await {
            Ok(rows) => {
                if let Err(e) = tx.commit().await {
                    return Ok(fail(&format!("commit failed: {e}")));
                }
                record(pool, run_id, schema, &owned_sql, rows.len() as i64).await;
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
            Err(e) => {
                tx.rollback().await.ok();
                Ok(fail(&e.to_string()))
            }
        }
    } else {
        match sqlx::query(&owned_sql).execute(&mut *tx).await {
            Ok(done) => {
                if let Err(e) = tx.commit().await {
                    return Ok(fail(&format!("commit failed: {e}")));
                }
                record(pool, run_id, schema, &owned_sql, done.rows_affected() as i64).await;
                Ok(ToolResult::success(serde_json::json!({
                    "rows_affected": done.rows_affected(),
                })))
            }
            Err(e) => {
                tx.rollback().await.ok();
                Ok(fail(&e.to_string()))
            }
        }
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

/// Whether a statement only adds rows: an INSERT that changes nothing that
/// is there. A statement that opens with `WITH` is refused, since what
/// follows it may be an UPDATE or a DELETE. Its words are read with quoted
/// values and comments taken out ([`code_only`]), so a value such as "update
/// my passport" is not taken for a command.
fn only_adds(sql: &str) -> bool {
    let Some(code) = code_only(sql) else { return false };
    let lower = code.to_lowercase();
    let mut words = lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|w| !w.is_empty());
    words.next() == Some("insert") && !words.any(|w| matches!(w, "update" | "delete" | "truncate"))
}

/// The statement with each quoted value, quoted name and comment replaced
/// by a space: `'…'` with `''` inside it, `E'…'` with backslashes, `"…"`,
/// `$tag$…$tag$`, `-- …` and `/* … */`. `None` when one of them is never
/// closed, which a statement that only adds has no reason to do.
fn code_only(sql: &str) -> Option<String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '\'' => {
                let escapes = i > 0 && matches!(chars[i - 1], 'e' | 'E');
                i += 1;
                loop {
                    match chars.get(i)? {
                        '\\' if escapes => i += 2,
                        '\'' if chars.get(i + 1) == Some(&'\'') => i += 2,
                        '\'' => break,
                        _ => i += 1,
                    }
                }
                out.push(' ');
            }
            '"' => {
                i += 1;
                loop {
                    match chars.get(i)? {
                        '"' if chars.get(i + 1) == Some(&'"') => i += 2,
                        '"' => break,
                        _ => i += 1,
                    }
                }
                out.push(' ');
            }
            '-' if next == Some('-') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                out.push(' ');
                continue;
            }
            '/' if next == Some('*') => {
                i += 2;
                while !(chars.get(i)? == &'*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 1;
                out.push(' ');
            }
            '$' => {
                // `$tag$` or `$$`; a `$1` parameter is left as it is.
                let tag_end = chars[i + 1..].iter().position(|&t| !(t.is_ascii_alphanumeric() || t == '_')).map(|p| i + 1 + p);
                match tag_end {
                    Some(end) if chars[end] == '$' && !chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()) => {
                        let tag: String = chars[i..=end].iter().collect();
                        let body: String = chars[end + 1..].iter().collect();
                        let close = body.find(&tag)?;
                        i = end + 1 + body[..close].chars().count() + tag.chars().count() - 1;
                        out.push(' ');
                    }
                    _ => out.push(c),
                }
            }
            _ => out.push(c),
        }
        i += 1;
    }
    Some(out)
}

/// Whether an INSERT writes a table of the run's own skill: the name after
/// `INSERT INTO` has no schema, which the search path then resolves to the
/// skill's own, or has that schema and no other. A statement that does not
/// open with `INSERT INTO <name>` in plain words, such as one with a comment
/// between them, is refused, and so is a run with no skill.
fn adds_to_own(sql: &str, schema: Option<&str>) -> bool {
    /// A word at the front, any case, and what follows it.
    fn word<'a>(text: &'a str, want: &str) -> Option<&'a str> {
        let (head, rest) = text.split_at_checked(want.len())?;
        (head.eq_ignore_ascii_case(want) && rest.starts_with(char::is_whitespace)).then(|| rest.trim_start())
    }
    /// A name at the front, in double quotes or not, and what follows it.
    fn name(text: &str) -> Option<(&str, &str)> {
        let (quoted, text) = match text.strip_prefix('"') {
            Some(inside) => (true, inside),
            None => (false, text),
        };
        let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(text.len());
        let (found, rest) = text.split_at(end);
        let rest = if quoted { rest.strip_prefix('"')? } else { rest };
        (!found.is_empty()).then_some((found, rest))
    }

    let Some(own) = schema else { return false };
    let Some(after_into) = word(sql.trim_start(), "insert").and_then(|rest| word(rest, "into")) else { return false };
    let Some((first, rest)) = name(after_into) else { return false };
    match rest.trim_start().strip_prefix('.') {
        // `schema.table`: the schema is this skill's, and the name ends there.
        Some(after_dot) => match name(after_dot.trim_start()) {
            Some((_, rest)) => first == own && !rest.trim_start().starts_with('.'),
            None => false,
        },
        // `table`, which the search path resolves to this skill's schema.
        None => rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == '('),
    }
}

/// The table an INSERT, UPDATE or DELETE writes: the name after `INSERT
/// INTO`, `UPDATE` or `DELETE FROM`.
fn target_table(sql: &str) -> Option<String> {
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
    fn a_run_that_may_only_add_takes_an_insert_and_nothing_else() {
        assert!(only_adds("INSERT INTO drinks (ml) VALUES (250)"));
        assert!(only_adds("  insert into skill_water.drinks (ml) values (250) returning id;"));
        assert!(only_adds("INSERT INTO drinks (ml) VALUES (250) ON CONFLICT DO NOTHING"));
        assert!(!only_adds("INSERT INTO drinks (ml) VALUES (250) ON CONFLICT (day) DO UPDATE SET ml = 0"));
        assert!(!only_adds("UPDATE drinks SET ml = 0"));
        assert!(!only_adds("DELETE FROM drinks"));
        assert!(!only_adds("WITH gone AS (DELETE FROM drinks RETURNING *) INSERT INTO drinks SELECT * FROM gone"));
    }

    /// The words inside a value are what was said, and say nothing about
    /// what the statement does.
    #[test]
    fn a_value_that_says_update_is_still_an_insert() {
        assert!(only_adds("INSERT INTO errands (what) VALUES ('update my passport')"));
        assert!(only_adds("INSERT INTO errands (what) VALUES ('don''t delete the photos')"));
        assert!(only_adds("INSERT INTO errands (what) VALUES (E'truncate \\' the list')"));
        assert!(only_adds("INSERT INTO errands (what) VALUES ($$update the plan$$)"));
        assert!(only_adds("INSERT INTO errands (\"update\") VALUES ($1)"));
        assert!(only_adds("INSERT INTO errands (what) VALUES ('a') -- then update it"));
        assert!(!only_adds("INSERT INTO errands (what) VALUES ('a') ON CONFLICT (what) DO UPDATE SET what = 'b'"));
        assert!(!only_adds("INSERT INTO errands (what) VALUES ('never closed"), "a value that never closes is refused");
        assert!(!only_adds("INSERT INTO errands (what) VALUES ($x$open"));
    }

    /// The writer login may write every skill's tables, so a run that anyone
    /// near the phone could have started is held to its own.
    #[test]
    fn a_run_that_may_only_add_writes_its_own_skills_tables() {
        let own = Some("skill_water");
        assert!(adds_to_own("INSERT INTO drinks (ml) VALUES (250)", own));
        assert!(adds_to_own("insert into skill_water.drinks(ml) values (250)", own));
        assert!(adds_to_own("  INSERT INTO \"skill_water\" . \"drinks\" (ml) VALUES (250)", own));
        assert!(adds_to_own("INSERT INTO drinks SELECT ml FROM skill_budget.spending", own), "reading another skill is a read");
        assert!(!adds_to_own("INSERT INTO skill_budget.spending (cents) VALUES (1)", own));
        assert!(!adds_to_own("INSERT INTO \"skill_budget\".spending (cents) VALUES (1)", own));
        assert!(!adds_to_own("INSERT INTO SKILL_WATER.drinks (ml) VALUES (250)", own), "a name it cannot match exactly is refused");
        assert!(!adds_to_own("INSERT /* x */ INTO skill_budget.spending (cents) VALUES (1)", own));
        assert!(!adds_to_own("INSERT INTO skill_budget .spending (cents) VALUES (1)", own), "a space before the dot is still a schema");
        assert!(!adds_to_own("INSERT INTO skill_water.skill_budget.spending (cents) VALUES (1)", own));
        assert!(!adds_to_own("INSERT INTO \"skill_budget\"\"\".spending (cents) VALUES (1)", own));
        assert!(!adds_to_own("INSERTINTO drinks (ml) VALUES (250)", own));
        assert!(!adds_to_own("INSERT INTO drinks (ml) VALUES (250)", None), "a run with no skill has no tables of its own");
    }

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
            async move { execute(&pool, args, None, None, schema, false).await.unwrap().data }
        };
        assert_eq!(write("INSERT INTO drinks (ml) VALUES (250)", Some("skill_water")).await["rows_affected"], 1);
        assert_eq!(write("INSERT INTO drinks (ml) VALUES (250)", None).await["status"], "error");
        assert_eq!(write("DELETE FROM data_calendar_event", Some("skill_water")).await["status"], "error");
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM skill_water.drinks").fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1);
    }

    /// The whole path for a run started by speech: it adds to its own
    /// skill's table, and another skill's table is refused before the
    /// database is asked, though the writer login could write it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_run_started_by_speech_cannot_add_to_another_skills_table(pool: PgPool) {
        for sql in [
            "CREATE SCHEMA skill_water",
            "CREATE TABLE skill_water.drinks (ml integer)",
            "CREATE SCHEMA skill_budget",
            "CREATE TABLE skill_budget.spending (cents integer)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.unwrap();
        crate::database::restricted::ensure_logins(&pool).await;
        let write = |sql: &str, add_only: bool| {
            let pool = pool.clone();
            let args = serde_json::json!({ "sql": sql });
            async move { execute(&pool, args, None, None, Some("skill_water"), add_only).await.unwrap().data }
        };
        assert_eq!(write("INSERT INTO drinks (ml) VALUES (250)", true).await["rows_affected"], 1);
        let refused = write("INSERT INTO skill_budget.spending (cents) VALUES (1)", true).await;
        assert_eq!(refused["status"], "error");
        assert!(refused["error"].as_str().unwrap().contains("own tables"), "{refused}");
        assert_eq!(write("UPDATE drinks SET ml = 0", true).await["status"], "error");
        let spent: i64 = sqlx::query_scalar("SELECT count(*) FROM skill_budget.spending").fetch_one(&pool).await.unwrap();
        assert_eq!(spent, 0);
        // The same statement from a run nobody spoke into existence is the
        // login's to allow, which is why the check above is needed.
        assert_eq!(write("INSERT INTO skill_budget.spending (cents) VALUES (1)", false).await["rows_affected"], 1);
    }
}
