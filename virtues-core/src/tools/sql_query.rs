//! SQL Query tool implementation
//!
//! Provides read-only SQL access to user's personal data tables.

use serde::{Deserialize, Serialize};
use sqlx::{Column, Row, PgPool, TypeInfo};
use std::sync::Arc;

use super::executor::{ToolError, ToolResult};

// The catalog the model reads — descriptions, key columns, the visibility
// fence — lives in the registry now, because the `sql_query` tool description
// is generated from it there (see `virtues_registry::sql_catalog`). This file
// keeps the three consumers that run AFTER the model has written its query:
// `list_tables`, `get_schema`, and the failure explainer.
use virtues_registry::sql_catalog::get_table_metadata;

/// SQL query tool arguments (from LLM)
#[derive(Debug, Deserialize)]
pub struct SqlQueryArgs {
    /// Operation to perform: query, list_tables, get_schema. Some models
    /// send only `sql` or only `tables`; `operation()` reads the intent from
    /// those.
    #[serde(default)]
    pub operation: Option<String>,
    /// SQL query (for "query" operation)
    #[serde(default)]
    pub sql: Option<String>,
    /// Table names (for "get_schema" operation)
    #[serde(default)]
    pub tables: Option<Vec<String>>,
    /// Max rows to return (default 50, max 200; with save_as, max 10,000)
    #[serde(default)]
    pub limit: Option<u32>,
    /// Also keep the whole result as a CSV of this name in the chat's
    /// shell workspace
    #[serde(default)]
    pub save_as: Option<String>,
}

impl SqlQueryArgs {
    /// The operation the call asks for. A call without one is read by what it
    /// carries: `sql` is a query and `tables` is a schema lookup. Failing it
    /// instead made a model that leaves the field out fail every call the
    /// same way, and use up its failures for the turn.
    fn operation(&self) -> Result<&str, ToolError> {
        match self.operation.as_deref().map(str::trim).filter(|op| !op.is_empty()) {
            Some(op) => Ok(op),
            None if self.sql.is_some() => Ok("query"),
            None if self.tables.is_some() => Ok("get_schema"),
            None => Err(ToolError::InvalidParameters(
                "Set operation to 'query' (with sql), 'get_schema' (with tables) or 'list_tables'.".into(),
            )),
        }
    }
}

/// Rows a result may keep as a file. The file never enters the conversation,
/// so it is bounded by disk and the query's own time, not by tokens.
const MAX_SAVED_ROWS: u32 = 10_000;

/// Rows of a saved result the model is shown, as a check that it asked for
/// the right thing. The rest it reads in code.
const SAVED_PREVIEW_ROWS: usize = 20;

/// Column information
#[derive(Debug, Serialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
}

/// The columns of a public relation that the reader login may SELECT, in
/// table order. `query` runs as that login, while `get_schema` and the
/// failure explainer run on the server's own pool, so without the filter they
/// would name columns a query then cannot read, such as a chat message's tool
/// calls.
async fn readable_columns(pool: &sqlx::PgPool, table: &str) -> Result<Vec<ColumnInfo>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT column_name AS name, data_type AS \"type\", is_nullable AS nullable \
         FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name = $1 \
           AND has_column_privilege($2, format('public.%I', table_name), column_name, 'SELECT') \
         ORDER BY ordinal_position",
    )
    .bind(table)
    .bind(crate::database::restricted::Login::Reader.role())
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|row| ColumnInfo {
            name: row.get("name"),
            data_type: row.get("type"),
            is_nullable: row.get::<String, _>("nullable") == "YES",
        })
        .collect())
}

/// SQL Query tool
#[derive(Clone)]
pub struct SqlQueryTool {
    pool: Arc<PgPool>,
}

impl SqlQueryTool {
    pub fn new(pool: Arc<PgPool>) -> Self {
        Self { pool }
    }

    /// Execute SQL query tool
    /// `chat_id` is the saved chat a `save_as` result goes into, or None
    /// where there is none to keep it (a ghost chat, a skill run).
    /// `timezone` is the owner's zone the query's dates are read in; None
    /// means `home_timezone` (see `crate::timezone::set_local_timezone`).
    /// `schema` is the skill whose run or turn this is, whose own tables
    /// the query may name without it.
    pub async fn execute(
        &self,
        arguments: serde_json::Value,
        chat_id: Option<&str>,
        timezone: Option<&str>,
        schema: Option<&str>,
    ) -> Result<ToolResult, ToolError> {
        let args: SqlQueryArgs = serde_json::from_value(arguments)
            .map_err(|e| ToolError::InvalidParameters(format!("Invalid arguments: {}", e)))?;

        let operation = args.operation()?.to_owned();
        match operation.as_str() {
            "list_tables" => self.list_tables().await,
            "get_schema" => {
                let tables = args.tables.ok_or_else(|| {
                    ToolError::InvalidParameters("'tables' array is required for get_schema operation".into())
                })?;
                if tables.is_empty() {
                    return Err(ToolError::InvalidParameters("'tables' array cannot be empty".into()));
                }
                self.get_schema(&tables).await
            }
            "query" => {
                let sql = args.sql.ok_or_else(|| {
                    ToolError::InvalidParameters("'sql' is required for query operation".into())
                })?;
                // A blank save_as is no save_as: models that fill every field
                // the schema offers send '' or ' ' for one they do not want.
                let Some(name) = args.save_as.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    let limit = args.limit.unwrap_or(50).min(200);
                    return self.execute_query(&sql, limit, None, timezone, schema).await;
                };
                let name = saved_file_name(name)?;
                let chat_id = chat_id.ok_or_else(|| {
                    ToolError::InvalidParameters(
                        "save_as keeps a file for shell in a saved chat, and this \
                         conversation has none. Query without save_as."
                            .into(),
                    )
                })?;
                let ws = crate::api::code_env::Workspace::for_chat(chat_id)
                    .map_err(ToolError::ExecutionFailed)?;
                let limit = args.limit.unwrap_or(MAX_SAVED_ROWS).min(MAX_SAVED_ROWS);
                self.execute_query(&sql, limit, Some((&ws.dir.join(&name), &name)), timezone, schema).await
            }
            other => Err(ToolError::InvalidParameters(format!(
                "Unknown operation: '{other}'. Use: query, list_tables, get_schema"
            ))),
        }
    }

    /// List all queryable tables (data_*, wiki_*)
    async fn list_tables(&self) -> Result<ToolResult, ToolError> {
        // Every public relation; the catalog below decides which are shown.
        let rows = sqlx::query(
            r#"
            SELECT name FROM (
                SELECT tablename AS name FROM pg_tables
                WHERE schemaname = 'public'
                UNION ALL
                -- Views too: wiki_day_prose is where a day's text lives, and a
                -- relation the catalog instructs a JOIN on must be listable.
                SELECT viewname AS name FROM pg_views
                WHERE schemaname = 'public'
            ) rels
            ORDER BY
                CASE
                    WHEN name LIKE 'data_%' THEN 1
                    ELSE 2
                END,
                name
            "#,
        )
        .fetch_all(self.pool.as_ref())
        .await
        .map_err(|e| ToolError::ExecutionFailed(format!("Failed to list tables: {}", e)))?;

        let metadata = get_table_metadata();
        let mut tables = Vec::new();

        for row in rows {
            let table_name: String = row.get("name");

            // A table the catalog has no description for is NOT advertised.
            //
            // This is the fence that 0107 said already existed. It did not.
            // That migration kept `wiki_stories` and `wiki_years` in the schema
            // on the promise that they would stay "out of the SQL agent's
            // catalog" — but the catalog is this query, a `LIKE 'wiki_%'` over
            // `pg_tables`, so every empty table was advertised anyway, and
            // `get_schema` would happily describe it.
            //
            // The harm is the one 0107 named: an empty answer from a table that
            // is supposed to hold something is indistinguishable from an empty
            // life. The agent queries `wiki_stories`, finds nothing, and reports
            // nothing — as though it had looked and there was nothing there.
            //
            // Keying on the description makes the fence self-maintaining. A new
            // table is invisible until someone writes a line describing it, and
            // that is exactly the moment to decide whether the agent should see
            // it at all. No allowlist to forget to update.
            let Some(meta) = metadata.get(table_name.as_str()) else {
                continue;
            };

            // Row count — a FAILED count must never be advertised as an empty
            // table (the exact `.ok()`-on-a-fetch this file's own comment
            // warns about, forty lines up). Absent means "count unavailable",
            // and the model is told so rather than shown a plausible zero.
            let count_query = format!("SELECT COUNT(*) as cnt FROM \"{}\"", table_name);
            let row_count: Option<i64> = match sqlx::query(&count_query)
                .fetch_one(self.pool.as_ref())
                .await
            {
                Ok(r) => Some(r.get::<i64, _>("cnt")),
                Err(e) => {
                    tracing::warn!(table = %table_name, error = %e, "list_tables count failed");
                    None
                }
            };

            let description = meta.description;

            tables.push(serde_json::json!({
                "name": table_name,
                // null = the count failed; distinct from 0 on purpose.
                "row_count": row_count,
                "description": description,
            }));
        }

        Ok(ToolResult::success(serde_json::json!({
            "operation": "list_tables",
            "tables": tables,
            "count": tables.len(),
        })))
    }

    /// Get schema for one or more tables
    async fn get_schema(&self, tables: &[String]) -> Result<ToolResult, ToolError> {
        let metadata = get_table_metadata();
        let mut result_tables = serde_json::Map::new();

        for table in tables {
            // The catalog is the fence — the same one `list_tables` and
            // `explain_failure` apply. There used to be a `data_*`/`wiki_*`
            // prefix check in front of it, which refused `app_pages` while the
            // wiki_articles join hint sent the model straight there. A table
            // deliberately withheld from the catalog is still not described,
            // and a described table is one the agent will then query.
            if !metadata.contains_key(table.as_str()) {
                return Err(ToolError::InvalidParameters(format!(
                    "'{table}' is not in the queryable catalog. Call list_tables \
                     to see what is available."
                )));
            }

            // Prevent SQL injection by validating table name
            if !table.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(ToolError::InvalidParameters(format!(
                    "Invalid table name: '{}'",
                    table
                )));
            }

            let columns = readable_columns(self.pool.as_ref(), table)
                .await
                .map_err(|e| ToolError::ExecutionFailed(format!("Failed to get table info: {}", e)))?;

            if columns.is_empty() {
                return Err(ToolError::ExecutionFailed(format!(
                    "Table '{}' not found",
                    table
                )));
            }

            // A failed count is null, never a plausible zero, as in list_tables.
            let count_query = format!("SELECT COUNT(*) as cnt FROM \"{}\"", table);
            let row_count: Option<i64> = match sqlx::query(&count_query).fetch_one(self.pool.as_ref()).await {
                Ok(r) => Some(r.get::<i64, _>("cnt")),
                Err(e) => {
                    tracing::warn!(table = %table, error = %e, "get_schema count failed");
                    None
                }
            };

            // Get metadata if available
            let table_meta = metadata.get(table.as_str());
            let description = table_meta.map(|m| m.description).unwrap_or("");
            let key_columns: Vec<&str> = table_meta
                .map(|m| m.key_columns.to_vec())
                .unwrap_or_default();
            let join_hint = table_meta.and_then(|m| m.join_hint);

            let mut table_info = serde_json::json!({
                "description": description,
                "columns": columns,
                "row_count": row_count,
                "key_columns": key_columns,
            });

            if let Some(hint) = join_hint {
                table_info["join_hint"] = serde_json::json!(hint);
            }

            result_tables.insert(table.clone(), table_info);
        }

        Ok(ToolResult::success(serde_json::json!({
            "operation": "get_schema",
            "tables": result_tables,
        })))
    }

    /// Turn a failed query into something the next attempt can use.
    ///
    /// The model writes SQL against a schema it is only told the TABLES of, and
    /// then guesses the columns — from a week of one box's logs, eight of eleven
    /// tool failures were invented column names (`amount` where the schema says
    /// `amount_cents`, `body_text` and `content` for `body`, `pending` where the
    /// convention is an `is_` prefix). Our naming rules are the ones a model is
    /// least able to guess, because they are house rules, not English.
    ///
    /// What made that expensive was not the first wrong guess — it was that the
    /// error said only `column "amount" does not exist`, which is the same
    /// information the model already had. So it guessed again. Handing back the
    /// real column list turns a dead end into one round trip, and it is the
    /// standard move for tool-using SQL agents: let execution teach.
    ///
    /// Two things are recovered here that were being thrown away:
    ///
    /// - **Postgres's own `HINT`**, which for a near-miss is literally
    ///   `Perhaps you meant to reference the column "m.from_handle"`. We were
    ///   formatting only `{e}`, and `Display` for a sqlx database error drops it.
    /// - **The failing SQL**, which was never logged. The journal recorded that
    ///   a tool call failed and on which column, but not the statement — so the
    ///   one artifact needed to tell a model mistake from a schema bug was the
    ///   one thing absent.
    ///
    /// Only catalog tables are described, the same fence `get_schema` applies:
    /// a table deliberately withheld from the catalog must not be spelled out
    /// by an error message either.
    async fn explain_failure(&self, sql: &str, err: &sqlx::Error) -> String {
        let db_err = err.as_database_error();
        let code = db_err.and_then(|e| e.code()).unwrap_or_default().to_string();
        let message = db_err.map(|e| e.message().to_string()).unwrap_or_else(|| err.to_string());

        tracing::warn!(
            sqlstate = %code,
            error = %message,
            sql = %sql.chars().take(500).collect::<String>(),
            "sql_query failed"
        );

        let mut out = format!("Query failed: {message}");

        if let Some(hint) = db_err
            .and_then(|e| e.try_downcast_ref::<sqlx::postgres::PgDatabaseError>())
            .and_then(|pg| pg.hint())
        {
            out.push_str(&format!("\nHint: {hint}"));
        }

        // 57014 query_canceled: the 25s statement_timeout above. The columns
        // are right; the question is too wide. Say what narrows it.
        if code == "57014" {
            out.push_str(
                "\nThe query ran past 25 seconds and was stopped. Narrow it: a WHERE on a \
                 time range (occurred_at / started_at), fewer joins, or an aggregate \
                 instead of raw rows.",
            );
            return out;
        }

        // 42703 undefined_column, 42P01 undefined_table, 42702 ambiguous_column,
        // 42501 insufficient_privilege (a column the reader login cannot read,
        // such as a chat message's tool calls). For anything else (a type
        // error, a bad cast) the columns are not the thing in question and
        // listing them is noise.
        if !matches!(code.as_str(), "42703" | "42P01" | "42702" | "42501") {
            return out;
        }

        let lowered = sql.to_lowercase();
        let metadata = get_table_metadata();
        let mut tables: Vec<&str> = metadata
            .keys()
            .copied()
            .filter(|t| mentions_table(&lowered, t))
            .collect();
        tables.sort_unstable();
        // Three is enough to fix a join and short enough to stay readable; a
        // query touching more than that has a bigger problem than a typo.
        tables.truncate(3);
        if tables.is_empty() {
            out.push_str(
                "\nNo catalog table was recognized in this query. Call sql_query with operation='list_tables' to see what exists.",
            );
            return out;
        }

        for table in tables {
            // absent-ok: this is `explain_failure` — it runs only after a query
            // has ALREADY failed, and it returns a String, not a Result. If the
            // catalog lookup fails too, the honest outcome is the best
            // explanation we can still build, not a failure inside the
            // failure-explainer.
            let cols = readable_columns(self.pool.as_ref(), table).await.unwrap_or_default();
            if cols.is_empty() {
                continue;
            }
            let names: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
            out.push_str(&format!("\n{table} has: {}", names.join(", ")));
        }
        out.push_str("\nRewrite the query using these column names.");
        out
    }

    /// The query `show` draws, with the row limit its mark needs. `execute`
    /// clamps a model's limit to 200, and several marks draw more, so `show`
    /// comes in here instead. The read-only transaction, the role, the
    /// timeout and the byte budget are `execute_query`'s, as for any query.
    pub(crate) async fn query_for_show(
        &self,
        sql: &str,
        limit: u32,
        timezone: Option<&str>,
        schema: Option<&str>,
    ) -> Result<ToolResult, ToolError> {
        self.execute_query(sql, limit, None, timezone, schema).await
    }

    /// Execute a read-only SQL query.
    ///
    /// Read-only is enforced by Postgres itself (`SET TRANSACTION READ ONLY`),
    /// not by inspecting the query text. The keyword checks below are kept as a
    /// fast, legible rejection for obvious misuse — but they are a courtesy, not
    /// the boundary. A text blocklist cannot be the boundary: `SELECT ... INTO
    /// new_table FROM ...` writes, starts with `select`, and contains none of
    /// the forbidden tokens. This matters more here than in the human-facing
    /// Developer console (`api::developer::execute_sql`, which uses the same
    /// transaction guard) because `sql_query` is in SKILL_RUN_ALLOWED_TOOLS
    /// and SUBAGENT_TOOLS — it runs unattended, over content nobody reviewed,
    /// so the query text can be steered by ingested data.
    async fn execute_query(
        &self,
        sql: &str,
        limit: u32,
        save: Option<(&std::path::Path, &str)>,
        timezone: Option<&str>,
        schema: Option<&str>,
    ) -> Result<ToolResult, ToolError> {
        let sql_lower = sql.trim().to_lowercase();

        if !sql_lower.starts_with("select") && !sql_lower.starts_with("with") {
            return Err(ToolError::InvalidParameters(
                "Only SELECT queries are allowed".into(),
            ));
        }

        // Match whole tokens only — a substring check falsely rejects common
        // columns like `created_at` ("create") and `updated_at` ("update").
        // Splitting on non-alphanumeric chars (which includes `_`) tokenizes
        // `created_at` into ["created", "at"], so only a standalone
        // `create`/`update`/etc. statement keyword trips the guard.
        let forbidden = ["insert", "update", "delete", "drop", "create", "alter", "truncate"];
        if let Some(keyword) = sql_lower
            .split(|c: char| !c.is_alphanumeric())
            .find(|tok| forbidden.contains(tok))
        {
            return Err(ToolError::InvalidParameters(format!(
                "Query contains forbidden keyword: {}",
                keyword
            )));
        }

        // Validate query length
        if sql.len() > 5000 {
            return Err(ToolError::InvalidParameters(
                "Query too long (max 5000 characters)".into(),
            ));
        }

        // Apply limit if not already present.
        //
        // Word-boundaried, like `mentions_table` a few hundred lines down and
        // for the same reason: a bare `contains("limit")` also matched
        // `credit_limit` and `WITH limits AS (…)`, so those queries ran with no
        // ceiling at all. It is still only a floor — a model that writes its
        // own `LIMIT 100000` gets it, which is what the byte budget below is
        // for.
        let query = if mentions_table(&sql_lower, "limit") {
            sql.to_string()
        } else {
            format!("{} LIMIT {}", sql, limit)
        };

        // The owner's zone, so a model's `'2026-10-06'`, `::date` and
        // `to_char(…, 'HH12:MI AM')` mean their day and their clock, as the
        // prompt's clock does. Left at the server's UTC, a day's window slid
        // by the offset and a chart labelled a 6 AM point "11:00 AM". The
        // same zone puts the JSON's timestamptz values on their clock. Read on
        // the main pool, because the profile it falls back to is hidden from
        // the reader.
        let zone = crate::timezone::resolve_timezone(&*self.pool, timezone)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Query failed: {}", e)))?;

        // Logged in as the least-privileged role, not the server's.
        //
        // READ ONLY bounds writes, not reads. The server's role owns every
        // table, so a plain `SELECT` under it reads `credentials`: the
        // encrypted secrets of every source and the box's own keys. The doc
        // comment above says this tool "runs unattended, over content nobody
        // reviewed", so the query text is steerable by an email or a saved
        // page, and the model can hand the result to `web_search`, which is
        // also allowlisted.
        //
        // `virtues_view_reader` is default-deny, SELECT on `data_*`/`wiki_*`
        // only, and both reads fail closed with "permission denied". It is a
        // login of its own because a `SET ROLE` drop is undone by
        // `set_config('role', session_user, true)` inside the query
        // (`database::restricted`).
        let mut tx = crate::database::restricted::begin(&self.pool, crate::database::restricted::Login::Reader)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Query failed: {}", e)))?;

        // The actual boundary: Postgres refuses any write in this transaction,
        // whatever the text says. Mirrors `api::developer::execute_sql` and
        // `server::skill_views::run_view_query`.
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Query failed: {}", e)))?;

        crate::timezone::apply_timezone(&mut tx, &zone)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Query failed: {}", e)))?;

        // Postgres stops the statement itself. The executor's 30s tool
        // timeout only drops this future; without a statement_timeout the
        // query kept running on the box after the model had given up on
        // it, and a retry or a parallel call stacked another one. Views
        // and sql_write set 5s; this tool's questions are legitimately
        // heavier (a month of location points), so it gets most of the
        // 30s, and the error names the fix (see `explain_failure`).
        sqlx::query("SET LOCAL statement_timeout = '25s'")
            .execute(&mut *tx)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Query failed: {}", e)))?;
        crate::server::skill_views::set_skill_search_path(&mut tx, schema, true)
            .await
            .map_err(|e| ToolError::ExecutionFailed(format!("Query failed: {}", e)))?;

        let rows = match sqlx::query(&query).fetch_all(&mut *tx).await {
            Ok(rows) => rows,
            Err(e) => {
                // The transaction is aborted; let it go before we read the
                // catalog on a fresh connection to build the correction.
                drop(tx);
                return Err(ToolError::ExecutionFailed(self.explain_failure(&query, &e).await));
            }
        };

        // Read-only transaction: nothing to commit, and a rollback can't lose
        // work. Dropping would do this anyway; explicit for legibility.
        let _ = tx.rollback().await;

        // Convert rows to JSON
        let mut json_rows = convert_rows_to_json(&rows, Some(&zone));

        // The SELECT's own column order. Each row is a JSON object, whose keys
        // serialize sorted, so this is the only place the order survives; the
        // CLI prints its table in it.
        let columns: Vec<String> = rows
            .first()
            .map(|r| r.columns().iter().map(|c| c.name().to_string()).collect())
            .unwrap_or_default();

        // A saved result goes to disk whole and the model sees a preview.
        let mut saved = None;
        if let Some((path, name)) = save {
            write_csv(path, &columns, &json_rows).map_err(|e| {
                ToolError::ExecutionFailed(format!("Your server couldn't save {name}: {e}"))
            })?;
            saved = Some(serde_json::json!({
                "file": name,
                "rows": json_rows.len(),
                "columns": columns,
                "read_with": format!("pandas.read_csv('{name}') in python3, through shell"),
            }));
            json_rows.truncate(SAVED_PREVIEW_ROWS);
        }

        // Make the answer citable. The agent is told to cite a claim by linking
        // the `ref` a tool returned, and to cite nothing when a result has no
        // `ref` — so without this, every fact the model learned from SQL was
        // structurally uncitable, which is most of what it knows about the
        // owner's own data.
        attach_record_refs(&query, &mut json_rows);

        // A row cap is not a size cap. 200 rows of `data_communication_email`
        // measured 2.4 MB of body text on a real box — one tool call, which
        // then rides in the turn AND is replayed on every turn after it. Rows
        // are dropped from the end, and the model is told how many, so it can
        // ask a narrower question rather than believing it saw everything.
        let returned = json_rows.len();
        let mut budget = MAX_RESULT_BYTES;
        let mut kept = 0usize;
        for row in &json_rows {
            let size = row.to_string().len();
            if kept > 0 && size > budget {
                break;
            }
            budget = budget.saturating_sub(size);
            kept += 1;
        }
        json_rows.truncate(kept);

        let mut result = serde_json::json!({
            "operation": "query",
            "row_count": json_rows.len(),
            "columns": columns,
            "rows": json_rows,
        });
        if let Some(saved) = saved {
            result["saved"] = saved;
        }
        if kept < returned {
            result["truncated"] = serde_json::json!({
                "returned": returned,
                "shown": kept,
                "why": "the result was too large to carry. Aggregate (count, group by), filter by date or id, or select fewer columns, rather than asking for the rest",
            });
        }
        Ok(ToolResult::success(result))
    }
}

/// A `save_as` name made safe to be a file in the workspace: a plain name, no
/// directories, ending `.csv`.
fn saved_file_name(raw: &str) -> Result<String, ToolError> {
    let name = raw.trim();
    let plain = !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if !plain {
        return Err(ToolError::InvalidParameters(format!(
            "save_as must be a plain file name like 'sleep.csv' (letters, digits, . - _), not '{raw}'"
        )));
    }
    Ok(if name.to_ascii_lowercase().ends_with(".csv") { name.to_string() } else { format!("{name}.csv") })
}

/// Write rows as CSV. Mode 0666, because the sandbox's throwaway uid must be
/// able to replace the file as well as read it.
fn write_csv(
    path: &std::path::Path,
    columns: &[String],
    rows: &[serde_json::Value],
) -> std::io::Result<()> {
    fn cell(v: Option<&serde_json::Value>) -> String {
        let text = match v {
            None | Some(serde_json::Value::Null) => return String::new(),
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        };
        if text.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text
        }
    }
    let mut out = String::new();
    let header: Vec<String> = columns.iter().map(|c| cell(Some(&serde_json::Value::String(c.clone())))).collect();
    out.push_str(&header.join(","));
    out.push('\n');
    for row in rows {
        let line: Vec<String> = columns.iter().map(|c| cell(row.get(c))).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    std::fs::write(path, out)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))?;
    }
    Ok(())
}

/// Attach a citable `/record/{record type}/{id}` to each row, matching the `ref`
/// that `semantic_search` already returns — the frontend renders that route as
/// a click-through to the record itself.
///
/// Deliberately conservative: only for a JOIN-free query naming exactly ONE
/// registered record type table, on rows that actually carry an `id`. An
/// aggregate has no record to point at, and in a join the `id` column may
/// belong to either side — `SELECT d.id FROM wiki_events e JOIN wiki_days d`
/// would otherwise be labelled a wiki_event. Resolving that needs real alias
/// analysis, and a confident link to the wrong record is worse than no link:
/// the agent prompt tells the model to skip results without a `ref`, so
/// silence degrades to "uncited", never to "miscited".
fn attach_record_refs(query: &str, rows: &mut [serde_json::Value]) {
    use virtues_registry::record_types::registered_record_types;

    let lowered = query.to_lowercase();
    if mentions_table(&lowered, "join") {
        return;
    }
    // Ambiguity is about TABLES, not record types.
    //
    // Two record types can share one table — `app_page` and `wiki_article` both
    // sit on `app_pages`, split by `kind` (migration 0081) so the record's own
    // prose stays out of the day view. They point at the same rows, so a query
    // naming that table is not ambiguous about WHICH ROW to cite; only about
    // which label to hang on it.
    //
    // Counting record types instead of tables turned the split into a silent
    // regression: every SQL-tool result touching `app_pages` would lose its
    // `ref`, and because the agent prompt tells the model to skip uncited
    // results, they would quietly vanish from answers rather than error.
    let mut matched_table: Option<&'static str> = None;
    let mut matched: Option<&'static str> = None;
    for ont in registered_record_types() {
        if !mentions_table(&lowered, ont.table_name) {
            continue;
        }
        match matched_table {
            // A genuinely different table — that is real ambiguity.
            Some(t) if t != ont.table_name => return,
            // Same table, second record type: keep the first. `get_record`
            // resolves a bare table name the same way, so the ref still opens.
            Some(_) => continue,
            None => {
                matched_table = Some(ont.table_name);
                matched = Some(ont.name);
            }
        }
    }
    let Some(record_type) = matched else { return };

    for row in rows.iter_mut() {
        let Some(obj) = row.as_object_mut() else { continue };
        // Never shadow a real column the query happened to select.
        if obj.contains_key("ref") {
            continue;
        }
        let Some(id) = obj.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let route = format!("/record/{record_type}/{id}");
        obj.insert("ref".to_string(), serde_json::Value::String(route));
    }
}

/// Whole-word search for a table name, so `wiki_days` doesn't match inside a
/// longer identifier and a name inside a string literal doesn't count either.
fn mentions_table(lowered_query: &str, table: &str) -> bool {
    lowered_query
        .match_indices(table)
        .any(|(idx, _)| {
            let before_ok = idx == 0
                || !lowered_query[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
            let after = idx + table.len();
            let after_ok = after >= lowered_query.len()
                || !lowered_query[after..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_');
            before_ok && after_ok
        })
}

/// How much of one query's result may ride into the conversation.
///
/// Every byte here is paid for on every later step of the turn that asked, and
/// again when the result is replayed. 64 KiB is about 16k tokens: room for a
/// real answer, well under the executor's 96 KiB byte clip. Stopping here drops
/// whole rows and names the count. A byte clip past it would cut a row in half
/// and say nothing about how many rows existed.
///
/// Was 256 KiB until 2026-09-25. A real box sent one 130 KB result through
/// five steps of one turn, then replayed it into the rest of that chat.
pub(crate) const MAX_RESULT_BYTES: usize = 64 * 1024;

/// Convert Postgres rows to JSON array. `timestamptz` values are written on
/// the owner's clock in `zone` (see [`crate::timezone::owner_rfc3339`]).
pub fn convert_rows_to_json(rows: &[sqlx::postgres::PgRow], zone: Option<&str>) -> Vec<serde_json::Value> {
    let mut json_rows = Vec::new();

    for row in rows {
        let mut obj = serde_json::Map::new();

        for (i, col) in row.columns().iter().enumerate() {
            let col_name = col.name();

            let value: serde_json::Value = 
                // Try NULL first
                if let Ok(opt_val) = row.try_get::<Option<String>, _>(i) {
                    match opt_val {
                        Some(v) => serde_json::Value::String(v),
                        None => serde_json::Value::Null,
                    }
                }
                // Integer types
                else if let Ok(v) = row.try_get::<i64, _>(i) {
                    serde_json::Value::Number(v.into())
                } else if let Ok(v) = row.try_get::<i32, _>(i) {
                    serde_json::Value::Number(v.into())
                } else if let Ok(v) = row.try_get::<i16, _>(i) {
                    serde_json::Value::Number(v.into())
                }
                // Float types
                else if let Ok(v) = row.try_get::<f64, _>(i) {
                    serde_json::json!(v)
                } else if let Ok(v) = row.try_get::<f32, _>(i) {
                    serde_json::json!(v)
                }
                // Boolean
                else if let Ok(v) = row.try_get::<bool, _>(i) {
                    serde_json::Value::Bool(v)
                }
                // Date/time types → strings (RFC3339 for tz-aware)
                else if let Ok(v) = row.try_get::<sqlx::types::chrono::DateTime<sqlx::types::chrono::Utc>, _>(i) {
                    serde_json::Value::String(crate::timezone::owner_rfc3339(v, zone))
                } else if let Ok(v) = row.try_get::<sqlx::types::chrono::DateTime<sqlx::types::chrono::FixedOffset>, _>(i) {
                    serde_json::Value::String(crate::timezone::owner_rfc3339(v.to_utc(), zone))
                } else if let Ok(v) = row.try_get::<sqlx::types::chrono::NaiveDateTime, _>(i) {
                    serde_json::Value::String(v.format("%Y-%m-%d %H:%M:%S%.f").to_string())
                } else if let Ok(v) = row.try_get::<sqlx::types::chrono::NaiveDate, _>(i) {
                    serde_json::Value::String(v.format("%Y-%m-%d").to_string())
                } else if let Ok(v) = row.try_get::<sqlx::types::chrono::NaiveTime, _>(i) {
                    serde_json::Value::String(v.format("%H:%M:%S%.f").to_string())
                }
                // Interval → readable string (PgInterval has no Display)
                else if let Ok(v) = row.try_get::<sqlx::postgres::types::PgInterval, _>(i) {
                    let secs = v.microseconds / 1_000_000;
                    let micros = (v.microseconds % 1_000_000).abs();
                    serde_json::Value::String(format!(
                        "{} months {} days {}.{:06} seconds",
                        v.months, v.days, secs, micros
                    ))
                }
                // Numeric/decimal → string (preserves precision)
                else if let Ok(v) = row.try_get::<sqlx::types::Decimal, _>(i) {
                    serde_json::Value::String(v.to_string())
                }
                // JSON
                else if let Ok(v) = row.try_get::<serde_json::Value, _>(i) {
                    v
                }
                // UUID
                else if let Ok(v) = row.try_get::<sqlx::types::Uuid, _>(i) {
                    serde_json::Value::String(v.to_string())
                }
                // Fallback — log so unhandled types surface instead of silently masking
                else {
                    let type_info = col.type_info().name();
                    tracing::warn!(
                        "SQL tool: column '{}' with Postgres type '{}' has no decoder — emitting placeholder",
                        col_name, type_info
                    );
                    serde_json::Value::String(format!("<{}>", type_info))
                };

            obj.insert(col_name.to_string(), value);
        }

        json_rows.push(serde_json::Value::Object(obj));
    }

    json_rows
}

impl std::fmt::Debug for SqlQueryTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqlQueryTool").finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some models send only `sql` or only `tables`. Those calls are read by
    /// what they carry, and a call with neither is told what to send.
    #[test]
    fn a_call_without_operation_is_read_by_what_it_carries() {
        let op = |v: serde_json::Value| {
            serde_json::from_value::<SqlQueryArgs>(v).unwrap().operation().map(str::to_owned)
        };
        assert_eq!(op(serde_json::json!({ "sql": "SELECT 1" })).unwrap(), "query");
        assert_eq!(op(serde_json::json!({ "tables": ["app_tasks"] })).unwrap(), "get_schema");
        assert_eq!(op(serde_json::json!({ "operation": " ", "sql": "SELECT 1" })).unwrap(), "query");
        assert_eq!(op(serde_json::json!({ "operation": "list_tables" })).unwrap(), "list_tables");
        let err = op(serde_json::json!({})).unwrap_err().to_string();
        assert!(err.contains("'query'"), "{err}");
    }

    fn rows(ids: &[&str]) -> Vec<serde_json::Value> {
        ids.iter()
            .map(|id| serde_json::json!({ "id": id, "body": "hi" }))
            .collect()
    }

    /// The repo has TWO hand-maintained lists of what the model can see:
    /// `registered_record_types()` (drives search, lifeline, day sources) and
    /// this file's `get_table_metadata()` (the SQL catalog the model reads at
    /// runtime). They were maintained independently and disagreed in both
    /// directions — `data_activity_listening` was a registry citizen the SQL
    /// tool had never heard of, while five catalog tables were invisible to
    /// the registry. Every divergence is now a named decision, in the mold of
    /// `entities.rs::every_data_table_participates_or_is_exempted`.
    #[test]
    fn registry_and_sql_catalog_agree_or_divergence_is_named() {
        use std::collections::BTreeSet;

        /// In the registry, deliberately NOT in the SQL catalog. Reason required.
        const REGISTRY_ONLY: &[(&str, &str)] = &[
            (
                "data_browsing_session",
                "a rollup of data_activity_web_browsing that no model reads (migration 0137); \
                 the visits themselves are cataloged, so SQL reaches the same pages",
            ),
            (
                "data_health_cycle_log",
                "GAP: collected, no catalog description yet, so list_tables does not name it",
            ),
            (
                "data_health_symptom",
                "GAP: collected, no catalog description yet, so list_tables does not name it",
            ),
            (
                "data_health_wrist_temperature",
                "GAP: collected, no catalog description yet, so list_tables does not name it",
            ),
        ];
        /// In the SQL catalog, deliberately NOT in the registry. Reason required.
        const CATALOG_ONLY: &[(&str, &str)] = &[
            (
                "data_audio_recording",
                "the audio blob itself — indexed via its transcription; \
                 cataloged so the agent can count/join recordings",
            ),
            (
                "data_financial_asset",
                "GAP: collected, no lane/measure; cataloged so SQL can reach it",
            ),
            (
                "data_financial_liability",
                "GAP: collected, no lane/measure; cataloged so SQL can reach it",
            ),
            (
                "data_health_active_energy",
                "GAP: collected, no lane/measure; cataloged so SQL can reach it",
            ),
            (
                "data_health_distance",
                "GAP: collected, no lane/measure; cataloged so SQL can reach it",
            ),
        ];

        let registry: BTreeSet<&str> = virtues_registry::record_types::registered_record_types()
            .iter()
            .map(|d| d.table_name)
            .filter(|t| t.starts_with("data_"))
            .collect();
        let catalog: BTreeSet<&str> = get_table_metadata()
            .keys()
            .copied()
            .filter(|t| t.starts_with("data_"))
            .collect();

        let mut unexplained: Vec<String> = Vec::new();
        for t in registry.difference(&catalog) {
            if !REGISTRY_ONLY.iter().any(|(name, _)| name == t) {
                unexplained.push(format!(
                    "{t}: in the registry but not the SQL catalog — add a \
                     get_table_metadata entry or a named REGISTRY_ONLY reason"
                ));
            }
        }
        for t in catalog.difference(&registry) {
            if !CATALOG_ONLY.iter().any(|(name, _)| name == t) {
                unexplained.push(format!(
                    "{t}: in the SQL catalog but not the registry — add a \
                     descriptor or a named CATALOG_ONLY reason"
                ));
            }
        }
        // Stale allowlist entries are drift too: an explanation for a
        // divergence that no longer exists reads as if it still does.
        for (t, _) in REGISTRY_ONLY {
            if !registry.contains(t) || catalog.contains(t) {
                unexplained.push(format!("stale REGISTRY_ONLY entry: {t}"));
            }
        }
        for (t, _) in CATALOG_ONLY {
            if !catalog.contains(t) || registry.contains(t) {
                unexplained.push(format!("stale CATALOG_ONLY entry: {t}"));
            }
        }
        assert!(
            unexplained.is_empty(),
            "the two model-facing table lists disagree without explanation:\n  {}",
            unexplained.join("\n  ")
        );
    }

    /// And a THIRD list: the prose catalog inside the tool's own
    /// `llm_description`, which is what the model actually reads before it
    /// writes SQL. The test above keeps `registered_record_types()` and
    /// `get_table_metadata()` honest with each other; nothing kept either
    /// honest with the paragraph the model is given.
    ///
    /// It had drifted, and the drift was not cosmetic. The description listed
    /// `entity_references`, a table that does not exist under that name (it is
    /// `wiki_refs`), and left its NARRATIVE section as a heading with nothing
    /// under it. A model reading that list will write `FROM entity_references`
    /// and get an error for a name it was handed — which is not the model
    /// hallucinating, it is us.
    ///
    /// Checks names, not columns: a prose list of every column would drift
    /// faster than the table list did, which is what `get_schema` is for.
    #[test]
    fn every_table_named_in_the_sql_tool_description_exists_in_the_catalog() {
        let desc = virtues_registry::tools::default_tools()
            .into_iter()
            .find(|t| t.id == "sql_query")
            .expect("sql_query tool must be registered")
            .llm_description;

        let catalog = get_table_metadata();
        let mut unknown: Vec<String> = Vec::new();

        // The three real table namespaces. `entity_` is deliberately NOT one of
        // them — that it looked like one is exactly how `entity_references`
        // survived in this text; the junction table is `wiki_refs`, and
        // `entity_id`/`entity_type` are its COLUMNS. Tokenized the way Postgres
        // reads an identifier, so `data_*` (a gloss, not a name) and
        // `wiki_people/places` (one name plus shorthand) don't match as tables.
        for word in desc.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            let is_table_shaped = ["data_", "wiki_", "narrative_"]
                .iter()
                .any(|p| word.starts_with(p) && word.len() > p.len());
            if is_table_shaped && !catalog.contains_key(word) && !unknown.iter().any(|u| u == word) {
                unknown.push(word.to_string());
            }
        }

        assert!(
            unknown.is_empty(),
            "sql_query's llm_description names tables the catalog does not have, \
             so the model is being taught to write queries that cannot run:\n  {}",
            unknown.join("\n  ")
        );
    }

    /// The column list the model reads in the tool description is rendered
    /// from `key_columns`, so a column that drifts from the schema is a column
    /// the model is TAUGHT to write. `last_edited_by` sat in wiki_days' entry
    /// after migration 0025 dropped it, and every query that used it failed.
    /// The description test above checks table names and says in its own
    /// comment that it does not check columns; this is that check, against
    /// the migrated schema rather than another list.
    ///
    /// Requires a live Postgres: `#[sqlx::test]` provisions a scratch DB and
    /// applies migrations. `information_schema.columns` covers views too, which
    /// matters for wiki_day_prose.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn every_key_column_in_the_catalog_exists(pool: sqlx::PgPool) {
        let mut missing: Vec<String> = Vec::new();
        for (table, meta) in get_table_metadata() {
            let cols: Vec<String> = sqlx::query_scalar(
                "SELECT column_name FROM information_schema.columns \
                 WHERE table_schema = 'public' AND table_name = $1",
            )
            .bind(table)
            .fetch_all(&pool)
            .await
            .expect("information_schema is readable");
            if cols.is_empty() {
                missing.push(format!("{table}: no such relation"));
                continue;
            }
            for col in meta.key_columns {
                if !cols.iter().any(|c| c == col) {
                    missing.push(format!("{table}.{col}"));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "the catalog names columns the schema does not have, so the model is \
             being taught to write them:\n  {}",
            missing.join("\n  ")
        );
    }

    /// `get_schema` and the failure explainer must not name a column the
    /// reader login cannot read, or the model writes a query that is refused.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn readable_columns_leave_out_what_the_reader_cannot_read(pool: sqlx::PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.expect("grant sweep");
        let names: Vec<String> = readable_columns(&pool, "app_chat_messages")
            .await
            .expect("column lookup")
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert!(names.iter().any(|n| n == "content"), "{names:?}");
        for hidden in ["tool_calls", "reasoning", "parts"] {
            assert!(!names.iter().any(|n| n == hidden), "{hidden} is listed: {names:?}");
        }
    }

    /// `query` runs as the reader login, so a cataloged table or key column
    /// that login cannot SELECT is one the model is shown and then refused.
    /// `app_task_links` was cataloged without a grant this way. The grants
    /// are the ones the server makes at boot.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_reader_login_can_read_every_cataloged_key_column(pool: sqlx::PgPool) {
        crate::server::skill_views::ensure_skill_db_grants(&pool).await.expect("grant sweep");
        let reader = crate::database::restricted::Login::Reader.role();
        let mut refused: Vec<String> = Vec::new();
        for (table, meta) in get_table_metadata() {
            for col in meta.key_columns {
                let check = sqlx::query_scalar::<_, bool>("SELECT has_column_privilege($1, $2, $3, 'SELECT')")
                    .bind(reader)
                    .bind(format!("public.{table}"))
                    .bind(*col)
                    .fetch_one(&pool)
                    .await;
                let allowed = match check {
                    Ok(allowed) => allowed,
                    Err(e) => panic!("privilege check on {table}.{col} failed: {e}"),
                };
                if !allowed {
                    refused.push(format!("{table}.{col}"));
                }
            }
        }
        refused.sort();
        assert!(
            refused.is_empty(),
            "the catalog shows the model columns the reader login cannot read; \
             grant them in server/skill_views.rs or drop them from the catalog:\n  {}",
            refused.join("\n  ")
        );
    }

    fn ref_of(row: &serde_json::Value) -> Option<&str> {
        row.get("ref").and_then(|v| v.as_str())
    }

    #[test]
    fn single_table_query_gets_citable_refs() {
        let mut r = rows(&["msg_1", "msg_2"]);
        attach_record_refs(
            "SELECT id, body FROM data_communication_message LIMIT 2",
            &mut r,
        );
        assert_eq!(ref_of(&r[0]), Some("/record/communication_message/msg_1"));
        assert_eq!(ref_of(&r[1]), Some("/record/communication_message/msg_2"));
    }

    /// In a join the `id` column may belong to either side, so citing it would
    /// be a confident link to possibly the wrong record.
    #[test]
    fn joined_query_gets_no_refs() {
        let mut r = rows(&["x_1"]);
        attach_record_refs(
            "SELECT d.id FROM wiki_events e JOIN wiki_days d ON d.id = e.day_id",
            &mut r,
        );
        assert_eq!(ref_of(&r[0]), None);
    }

    /// Two record types on two DIFFERENT tables, named without a join (a union, a
    /// subquery), is just as ambiguous as a join.
    ///
    /// Renamed from `two_record_types_get_no_refs`: since migration 0081 two
    /// record types can describe one table, and that case must still cite. The
    /// old name now reads as asserting the opposite of what the code does.
    #[test]
    fn two_tables_get_no_refs() {
        let mut r = rows(&["x_1"]);
        attach_record_refs(
            "SELECT id FROM data_calendar_event UNION ALL SELECT id FROM data_communication_email",
            &mut r,
        );
        assert_eq!(ref_of(&r[0]), None);
    }

    /// An aggregate row is not a record.
    #[test]
    fn rows_without_an_id_get_no_refs() {
        let mut r = vec![serde_json::json!({ "count": 12 })];
        attach_record_refs("SELECT count(*) FROM data_calendar_event", &mut r);
        assert_eq!(ref_of(&r[0]), None);
    }

    #[test]
    fn a_selected_ref_column_is_never_shadowed() {
        let mut r = vec![serde_json::json!({ "id": "m1", "ref": "mine" })];
        attach_record_refs("SELECT id, ref FROM data_communication_message", &mut r);
        assert_eq!(ref_of(&r[0]), Some("mine"));
    }

    /// Two record types over one table must not read as ambiguity.
    ///
    /// `app_page` and `wiki_article` both sit on `app_pages` (migration 0081).
    /// Before this was distinguished from real ambiguity, the split silently
    /// stripped the `ref` from every SQL-tool row touching that table — and
    /// since the agent prompt says to skip uncited results, they disappeared
    /// from answers instead of erroring.
    #[test]
    fn two_record_types_on_one_table_still_cite() {
        let mut r = rows(&["page_abc"]);
        attach_record_refs("SELECT id, title FROM app_pages LIMIT 5", &mut r);
        let got = r[0].get("ref").and_then(|v| v.as_str());
        assert!(
            got.is_some_and(|s| s.contains("page_abc")),
            "a query naming one table should still cite, even when two \
             record_types describe it; got {got:?}"
        );
    }

    // Was missing its #[test] attribute since it was written — it compiled,
    // the compiler warned "never used", and it never once ran.
    #[test]
    fn table_names_match_on_word_boundaries() {
        assert!(mentions_table("select * from wiki_events", "wiki_events"));
        assert!(!mentions_table("select * from wiki_events_backup", "wiki_events"));
        assert!(!mentions_table("select * from my_wiki_events", "wiki_events"));
    }

    /// The boundary is Postgres, not the keyword blocklist.
    ///
    /// `SELECT ... INTO t ...` is the case that proves it: it creates and
    /// populates a table, starts with `select`, and contains none of the
    /// forbidden tokens — so the text checks pass it through. Only the
    /// `SET TRANSACTION READ ONLY` guard stops it. If someone ever "simplifies"
    /// that transaction away and leans on the blocklist alone, this fails.
    ///
    /// Requires a live Postgres: `#[sqlx::test]` provisions a scratch DB and
    /// applies migrations automatically. Set DATABASE_URL when running.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn select_into_cannot_write_despite_passing_the_keyword_check(pool: sqlx::PgPool) {
        let sql = "SELECT 1 AS n INTO smuggled_table";

        // Precondition: the text checks do NOT catch this.
        let lowered = sql.to_lowercase();
        assert!(lowered.starts_with("select"), "guard assumes SELECT prefix");
        let forbidden = ["insert", "update", "delete", "drop", "create", "alter", "truncate"];
        assert!(
            !lowered
                .split(|c: char| !c.is_alphanumeric())
                .any(|tok| forbidden.contains(&tok)),
            "SELECT INTO must slip the blocklist — that's the point of this test",
        );

        let tool = SqlQueryTool::new(Arc::new(pool.clone()));
        let result = tool.execute_query(sql, 100, None, None, None).await;

        assert!(
            result.is_err(),
            "SELECT INTO must be rejected by the read-only transaction",
        );

        // And it must not have written: the table must not exist.
        let exists: Option<bool> = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM information_schema.tables \
             WHERE table_name = 'smuggled_table')",
        )
        .fetch_one(&pool)
        .await
        .expect("existence check");
        assert_eq!(
            exists,
            Some(false),
            "read-only transaction must leave no table behind",
        );
    }

    /// A time of day comes back as its value, so a chart that reads one can
    /// draw it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_time_column_decodes_to_its_value(pool: sqlx::PgPool) {
        let tool = SqlQueryTool::new(Arc::new(pool));
        let shown = tool
            .query_for_show("SELECT TIME '08:35:00' AS t", 10, None, None)
            .await
            .expect("the query runs");
        assert_eq!(shown.data["rows"][0]["t"], "08:35:00");
    }

    /// show's door takes the limit its mark needs; a model's own query is
    /// still clamped to 200.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn show_reads_past_the_200_row_clamp_and_a_model_query_does_not(pool: sqlx::PgPool) {
        let tool = SqlQueryTool::new(Arc::new(pool));
        let sql = "SELECT g AS n FROM generate_series(1, 300) g";
        let shown = tool.query_for_show(sql, 301, None, None).await.expect("show's query runs");
        assert_eq!(shown.data["rows"].as_array().map(Vec::len), Some(300));
        let asked = tool
            .execute(serde_json::json!({ "operation": "query", "sql": sql, "limit": 301 }), None, None, None)
            .await
            .expect("a model's query runs");
        assert_eq!(asked.data["rows"].as_array().map(Vec::len), Some(200));
    }

    /// An ordinary SELECT still works — the guard rejects writes, not reads.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn plain_select_still_succeeds(pool: sqlx::PgPool) {
        let tool = SqlQueryTool::new(Arc::new(pool));
        let result = tool.execute_query("SELECT 1 AS n", 10, None, None, None).await;
        assert!(result.is_ok(), "a plain SELECT must still run: {result:?}");
    }

    /// An empty or whitespace save_as runs the query as if it were absent,
    /// even with no chat to keep a file in. A real name still needs a chat.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_blank_save_as_is_no_save_as(pool: sqlx::PgPool) {
        let tool = SqlQueryTool::new(Arc::new(pool));
        let query = |save_as: &str| {
            serde_json::json!({ "operation": "query", "sql": "SELECT 1 AS n", "save_as": save_as })
        };
        for blank in ["", " ", "\t\n"] {
            let result = tool.execute(query(blank), None, None, None).await;
            assert!(result.is_ok(), "save_as {blank:?} must run the query: {result:?}");
        }
        let result = tool.execute(query("sleep.csv"), None, None, None).await;
        assert!(matches!(result, Err(ToolError::InvalidParameters(_))), "{result:?}");
    }

    /// A query's dates are the owner's: a bare day literal starts at their
    /// midnight and `to_char` labels their clock. A zone Postgres does not
    /// know falls back to `home_timezone`, then to UTC, rather than aborting
    /// the query.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn dates_are_read_in_the_owners_zone(pool: sqlx::PgPool) {
        let tool = SqlQueryTool::new(Arc::new(pool.clone()));
        let sql = "SELECT current_setting('TimeZone') AS tz, \
                   to_char('2026-10-07 11:00:00+00'::timestamptz, 'HH24:MI') AS label, \
                   '2026-10-07'::timestamptz = '2026-10-07 05:00:00+00' AS local_midnight, \
                   '2026-10-14 03:12:00+00'::timestamptz AS sent_at";
        let run = |tz: Option<&'static str>| {
            let tool = &tool;
            async move {
                let out = tool.execute_query(sql, 10, None, tz, None).await.expect("query runs");
                out.data["rows"][0].clone()
            }
        };

        let row = run(Some("America/Chicago")).await;
        assert_eq!(row["tz"], "America/Chicago");
        assert_eq!(row["label"], "06:00", "an 11:00 UTC point is 6 AM in Chicago");
        assert_eq!(row["local_midnight"], true, "a bare day starts at the owner's midnight");
        assert_eq!(
            row["sent_at"], "2026-10-13T22:12:00-05:00",
            "a timestamptz comes back on the owner's clock, not as 03:12 UTC"
        );

        // No zone known anywhere: UTC.
        assert_eq!(run(Some("Not/AZone")).await["tz"], "UTC");
        assert_eq!(run(None).await["tz"], "UTC");
        assert_eq!(run(None).await["sent_at"], "2026-10-14T03:12:00+00:00");

        // An unknown or absent client zone falls back to the home zone.
        sqlx::query("UPDATE app_user_profile SET home_timezone = 'Europe/Berlin'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(run(Some("Not/AZone")).await["tz"], "Europe/Berlin");
        assert_eq!(run(None).await["tz"], "Europe/Berlin");
        // And the client's zone, when it is one, wins over home.
        assert_eq!(run(Some("America/Chicago")).await["tz"], "America/Chicago");
    }

    #[test]
    fn a_saved_name_is_a_plain_csv_in_the_workspace() {
        assert_eq!(saved_file_name("sleep").unwrap(), "sleep.csv");
        assert_eq!(saved_file_name("Sleep_2026.CSV").unwrap(), "Sleep_2026.CSV");
        assert!(saved_file_name("../x.csv").is_err());
        assert!(saved_file_name("a/b.csv").is_err());
        assert!(saved_file_name(".hidden").is_err());
    }

    #[test]
    fn csv_quotes_what_would_break_a_cell() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.csv");
        let rows = vec![serde_json::json!({"a": "x, \"y\"", "b": 2, "c": null})];
        write_csv(&path, &["a".into(), "b".into(), "c".into()], &rows).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a,b,c\n\"x, \"\"y\"\"\",2,\n");
    }
}
