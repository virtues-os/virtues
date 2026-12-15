//! A skill's `gate`: the deterministic stage between its trigger and its
//! program or prompt.
//!
//! It runs read-only on the reader login, the one view SQL uses
//! (`server::skill_views::reader_transaction`), so it reads what a view can read
//! and writes nothing. Its rows go to the prompt as a table in the run's
//! context, first [`MAX_ROWS`] of them and the total. No rows means there is
//! nothing to do: with a prompt after it the run is recorded as skipped and
//! no model is called. A program after it gets the rows as `gate` in its
//! input. The design is in agents/build/skill-shape.md, rule 1.

use crate::error::{Error, Result};

/// The most rows handed to the prompt. It can query for more with
/// `sql_query`.
pub(super) const MAX_ROWS: usize = 200;

/// How long the SQL may take.
const TIMEOUT: &str = "10s";

/// What the SQL returned.
#[derive(Debug)]
pub(super) struct SqlResult {
    pub columns: Vec<String>,
    /// The first [`MAX_ROWS`], as `convert_rows_to_json` writes them.
    pub rows: Vec<serde_json::Value>,
    pub total: i64,
}

/// Run `sql`, with `with` in front of it when given: a data trigger's
/// `WITH new_rows AS (…) ` (`scheduler::watch::Batch::cte`). `settings` is
/// the skill's one-row `settings` table and the values its parameters bind
/// (`skill_templates::settings::gate_cte`). `schema` is the skill's, whose
/// own tables the SQL names without it.
pub(super) async fn run(
    pool: &sqlx::PgPool,
    sql: &str,
    with: Option<&str>,
    settings: Option<&(String, Vec<String>)>,
    schema: Option<&str>,
) -> Result<SqlResult> {
    use sqlx::{Column, Row};
    let fail = |e: String| Error::Other(format!("its SQL failed: {e}"));
    let mut ctes: Vec<&str> = Vec::new();
    if let Some((cte, _)) = settings {
        ctes.push(cte);
    }
    if let Some(with) = with {
        let with = with.trim();
        ctes.push(with.strip_prefix("WITH ").ok_or_else(|| Error::Other(format!("a data trigger's rows were not a WITH: {with}")))?);
    }
    let with = if ctes.is_empty() { String::new() } else { format!("WITH {} ", ctes.join(", ")) };
    let binds: &[String] = match settings {
        Some((_, b)) => b,
        None => &[],
    };
    let (mut tx, zone) = crate::server::skill_views::reader_transaction(pool, TIMEOUT, schema).await.map_err(fail)?;
    let count_sql = format!("{with}SELECT count(*) FROM ({sql}) q");
    let mut count = sqlx::query_scalar::<_, i64>(&count_sql);
    for b in binds {
        count = count.bind(b);
    }
    let total: i64 = count.fetch_one(&mut *tx).await.map_err(|e| fail(e.to_string()))?;
    let rows = if total == 0 {
        Vec::new()
    } else {
        let rows_sql = format!("{with}SELECT * FROM ({sql}) q LIMIT {MAX_ROWS}");
        let mut query = sqlx::query(&rows_sql);
        for b in binds {
            query = query.bind(b);
        }
        query.fetch_all(&mut *tx).await.map_err(|e| fail(e.to_string()))?
    };
    tx.rollback().await.ok();
    let columns = rows
        .first()
        .map(|r| r.columns().iter().map(|c| c.name().to_string()).collect())
        // absent-ok: no rows came back, so there are no column names to list.
        .unwrap_or_default();
    let rows = crate::tools::sql_query::convert_rows_to_json(&rows, Some(&zone));
    Ok(SqlResult { columns, rows, total })
}

impl SqlResult {
    /// The rows as the prompt reads them: a markdown table in the SELECT's
    /// column order, then how many there were.
    /// The rows as a program reads them in its input's `gate`.
    pub fn for_program(&self) -> serde_json::Value {
        serde_json::json!({ "columns": self.columns, "rows": self.rows, "total": self.total })
    }

    pub fn for_prompt(&self) -> String {
        self.for_prompt_with("Your run's SQL returned these rows:")
    }

    /// [`Self::for_prompt`] under another heading.
    pub fn for_prompt_with(&self, heading: &str) -> String {
        let cell = |v: Option<&serde_json::Value>| match v {
            None | Some(serde_json::Value::Null) => String::new(),
            Some(serde_json::Value::String(s)) => s.replace('|', "\\|").replace('\n', " "),
            Some(other) => other.to_string(),
        };
        let mut out = format!("{heading}\n\n| {} |\n|", self.columns.join(" | "));
        out.push_str(&" --- |".repeat(self.columns.len()));
        out.push('\n');
        for row in &self.rows {
            let cells: Vec<String> = self.columns.iter().map(|c| cell(row.get(c))).collect();
            out.push_str(&format!("| {} |\n", cells.join(" | ")));
        }
        if self.total as usize > self.rows.len() {
            out.push_str(&format!(
                "\nThese are the first {} of {} rows. Query for more with sql_query if you need them.",
                self.rows.len(),
                self.total
            ));
        } else {
            out.push_str(&format!("\n{} {}.", self.total, if self.total == 1 { "row" } else { "rows" }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_reads_the_rows_in_order_with_the_total() {
        let r = SqlResult {
            columns: vec!["day".into(), "bpm".into()],
            rows: vec![serde_json::json!({ "bpm": 121, "day": "Mon | early" })],
            total: 250,
        };
        let text = r.for_prompt();
        assert!(text.contains("| day | bpm |"), "{text}");
        assert!(text.contains("| Mon \\| early | 121 |"), "{text}");
        assert!(text.contains("first 1 of 250 rows"), "{text}");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn it_returns_rows_and_counts_them(pool: sqlx::PgPool) {
        let r = run(&pool, "select g as n from generate_series(1, 250) g", None, None, None).await.unwrap();
        assert_eq!(r.total, 250);
        assert_eq!(r.rows.len(), MAX_ROWS);
        assert_eq!(r.columns, ["n"]);
        let none = run(&pool, "select 1 where false", None, None, None).await.unwrap();
        assert_eq!(none.total, 0);
        assert!(run(&pool, "select * from no_such_table", None, None, None).await.unwrap_err().to_string().contains("its SQL failed"));
        let with = run(&pool, "select n from new_rows where n > 1", Some("WITH new_rows AS (SELECT 1 AS n UNION ALL SELECT 2) "), None, None).await.unwrap();
        assert_eq!(with.total, 1);
    }

    /// A gate reads the skill's settings as a one-row table beside
    /// `new_rows`, with each value bound, so text with a quote in it is
    /// read as text.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_gate_reads_its_settings_beside_new_rows(pool: sqlx::PgPool) {
        let declared = crate::skill_templates::settings::parse("most (number 1-10, 2), word (text)").unwrap();
        let values = crate::skill_templates::settings::resolve(&declared, Some(&serde_json::json!({ "word": "it's; select 1" }))).values;
        let settings = crate::skill_templates::settings::gate_cte(&declared, &values);
        let r = run(
            &pool,
            "select n, s.word from new_rows, settings s where n <= s.most",
            Some("WITH new_rows AS (SELECT g AS n FROM generate_series(1, 5) g) "),
            settings.as_ref(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(r.total, 2);
        assert_eq!(r.rows[0]["word"], serde_json::json!("it's; select 1"));
    }
}
