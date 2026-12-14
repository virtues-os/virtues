//! Data triggers: a skill that starts on rows in a data table.
//!
//! `trigger: new data_x`, `30 minutes before data_x` and
//! `15 minutes after data_x ends` (agents/archive/applet-shape.md, slice 11).
//! Every row has a moment: when the box wrote it for `new`, its start minus
//! the minutes for `before`, its end plus the minutes for `after`. Once a
//! minute [`poll`] looks for rows whose moment came after the skill's
//! `watched_through` and starts a run. The run takes them by moving
//! `watched_through` forward ([`claim`]), so each row goes to one run, and
//! its SQL and prompt read them as `new_rows`.
//!
//! - Rows that were there when the trigger first appeared start no run: the
//!   first poll only sets `watched_through`.
//! - `new` counts only rows whose own time is within [`RECENT_DAYS`] of now,
//!   so a source's first backfill of years of history starts no run. That
//!   bound also keeps the poll on the time column's index.
//! - A row's `created_at` is when its transaction began, which can be some
//!   seconds before it commits. The cutoff trails the clock by [`SETTLE`] so
//!   such a row is not passed over.
//! - A skill does not wake on rows it writes itself: the reader refuses
//!   `new` on a table in the skill's own `writes`.
//! - `before` and `after … ends` may watch several tables the same way,
//!   such as message and email conversations an hour after each ends. Their
//!   rows come as one `new_rows` with four columns: `from_table`, `id`,
//!   `moment` and `row`, the whole row as JSON ([`Watch::also`]).
//! - While a run is going, or the skill is at its hourly limit, rows wait,
//!   and the next run takes all of them. A data trigger gets
//!   [`RUNS_PER_HOUR`] when its file sets no hourly limit.
//! - When a run anywhere ends having written something, [`poll_early`] lets a
//!   `new` trigger take rows at once, without the settle wait. Each row taken
//!   that way is remembered in `app_skill_taken`, so the ordinary poll leaves
//!   it out and still takes a row that committed late.
//! - A run that fails, or stops on its spending limit, gives its rows back
//!   ([`give_back`]). The next run takes them again, [`MAX_ATTEMPTS`] times
//!   at most.
//! - A run keeps its batch on its row while it goes (`app_skill_runs.batch`).
//!   A restart cuts a run off before it can give anything back, so on boot
//!   the server gives back the rows of every run still marked running
//!   ([`give_back_interrupted`]).

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::skill_runner::{limits, RunnerDeps};
use crate::error::{Error, Result};
use crate::scheduler::skills::{self, Skill};

/// How far the cutoff trails the clock, as SQL.
const SETTLE: &str = "interval '1 minute'";

/// How recent a row's own time must be for `new` to count it.
pub const RECENT_DAYS: i64 = 7;

/// The hourly limit a data trigger gets when its file sets none.
pub const RUNS_PER_HOUR: i64 = 6;

/// How many runs may take one row before it is left.
pub const MAX_ATTEMPTS: i32 = 3;

/// One data trigger, as the file says it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    /// A `data_*` table the registry knows.
    pub table: String,
    pub kind: WatchKind,
    /// The offset for `before` and `after_end`; 0 for `new`.
    #[serde(default)]
    pub minutes: i64,
    /// The table as a person says it, "calendar events", for the skill's
    /// page.
    #[serde(default)]
    pub label: String,
    /// More tables watched the same way, with the same offset. Only for
    /// `before` and `after … ends`: those keep no record of single rows, so
    /// one watermark serves every table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchKind {
    New,
    Before,
    AfterEnd,
}

/// The registry's entry for a `data_*` table.
pub fn data_table(table: &str) -> Option<virtues_registry::RecordType> {
    virtues_registry::registered_record_types()
        .into_iter()
        .find(|o| o.table_name == table && o.table_name.starts_with("data_"))
}

impl Watch {
    /// Every table it watches, the first one first.
    pub fn tables(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.table.as_str()).chain(self.also.iter().map(String::as_str))
    }

    /// The first table, and the time column its moment is read from.
    fn columns(&self) -> Result<(&'static str, &'static str)> {
        self.columns_of(&self.table)
    }

    /// A watched table, and the time column its moment is read from: the end
    /// for `after_end`, the table's own time otherwise.
    fn columns_of(&self, table: &str) -> Result<(&'static str, &'static str)> {
        let o = data_table(table).ok_or_else(|| Error::Other(format!("`{table}` is not a data table")))?;
        let time = match self.kind {
            WatchKind::AfterEnd => o
                .end_timestamp_column
                .ok_or_else(|| Error::Other(format!("`{table}` has no end time")))?,
            _ => o.timestamp_column,
        };
        Ok((o.table_name, time))
    }

    /// The rows of the first table whose moment is after `after` and at or
    /// before `through`, both SQL expressions.
    #[cfg(test)]
    fn rows_sql(&self, after: &str, through: &str) -> Result<String> {
        self.rows_sql_of(&self.table, after, through)
    }

    /// [`Self::rows_sql`] for one watched table. Each range is written on
    /// the table's own time column where it can be, which is what that
    /// column's index serves.
    fn rows_sql_of(&self, table: &str, after: &str, through: &str) -> Result<String> {
        let table = self.columns_of(table)?.0;
        Ok(format!("SELECT * FROM {table} WHERE {}", self.range_sql_of(table, after, through)?))
    }

    /// The condition the first table's rows are selected by.
    fn range_sql(&self, after: &str, through: &str) -> Result<String> {
        self.range_sql_of(&self.table, after, through)
    }

    /// The condition one watched table's rows are selected by.
    fn range_sql_of(&self, table: &str, after: &str, through: &str) -> Result<String> {
        let time = self.columns_of(table)?.1;
        let m = self.minutes;
        let range = match self.kind {
            WatchKind::New => format!(
                "created_at > {after} AND created_at <= {through} \
                 AND {time} >= {through} - interval '{RECENT_DAYS} days'"
            ),
            WatchKind::Before => format!(
                "{time} > {after} + interval '{m} minutes' AND {time} <= {through} + interval '{m} minutes'"
            ),
            WatchKind::AfterEnd => format!(
                "{time} > {after} - interval '{m} minutes' AND {time} <= {through} - interval '{m} minutes'"
            ),
        };
        Ok(range)
    }
}

/// The rows one run takes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Batch {
    pub watch: Watch,
    /// The moments it covers: after the first, through the second. None
    /// when nothing had come since the last run, and for an early take.
    pub range: Option<(DateTime<Utc>, DateTime<Utc>)>,
    /// Rows inside the range that an early take already handed to a run.
    pub without: Vec<String>,
    /// Rows taken by id: taken early, or given back by a run that failed.
    pub with: Vec<String>,
}

/// Ids as a SQL list. They go into the text of a query the gate runs, which
/// takes no parameters.
fn id_list(ids: &[String]) -> String {
    ids.iter().map(|id| format!("'{}'", id.replace('\'', "''"))).collect::<Vec<_>>().join(", ")
}

fn literal(t: DateTime<Utc>) -> String {
    format!("timestamptz '{}'", t.to_rfc3339_opts(SecondsFormat::Micros, true))
}

impl Batch {
    /// A batch with no rows, for a trigger that has nothing to hand over.
    pub fn empty(watch: Watch) -> Self {
        Self { watch, range: None, without: Vec::new(), with: Vec::new() }
    }

    /// Whether it names no rows at all, without asking the database.
    pub fn names_nothing(&self) -> bool {
        self.range.is_none() && self.with.is_empty()
    }

    /// `WITH new_rows AS (…)`, put in front of the run's SQL. One table's
    /// rows come as they are. Several tables' rows come as `from_table`,
    /// `id`, `moment` and `row`, the whole row as JSON, because their columns
    /// differ.
    pub fn cte(&self) -> Result<String> {
        if !self.watch.also.is_empty() {
            return self.cte_of_several();
        }
        let table = self.watch.columns()?.0;
        let mut rows = match self.range {
            Some((after, through)) => {
                let range = self.watch.range_sql(&literal(after), &literal(through))?;
                if self.without.is_empty() {
                    range
                } else {
                    format!("({range}) AND id NOT IN ({})", id_list(&self.without))
                }
            }
            None => "false".to_string(),
        };
        if !self.with.is_empty() {
            rows = format!("({rows}) OR id IN ({})", id_list(&self.with));
        }
        Ok(format!("WITH new_rows AS (SELECT * FROM {table} WHERE {rows}) "))
    }

    /// [`Self::cte`] for a watch on several tables. Rows taken by id only
    /// come from `new`, which watches one table.
    fn cte_of_several(&self) -> Result<String> {
        let mut parts = Vec::new();
        for table in self.watch.tables() {
            let (table, time) = self.watch.columns_of(table)?;
            let rows = match self.range {
                Some((after, through)) => self.watch.range_sql_of(table, &literal(after), &literal(through))?,
                None => "false".to_string(),
            };
            parts.push(format!(
                "SELECT '{table}'::text AS from_table, t.id::text AS id, t.{time} AS moment, to_jsonb(t) AS row FROM {table} t WHERE {rows}"
            ));
        }
        Ok(format!("WITH new_rows AS ({}) ", parts.join(" UNION ALL ")))
    }

    /// Whether it holds no rows.
    pub async fn is_empty(&self, db: &PgPool) -> Result<bool> {
        if self.names_nothing() {
            return Ok(true);
        }
        let sql = format!("{}SELECT NOT EXISTS (SELECT 1 FROM new_rows)", self.cte()?);
        Ok(sqlx::query_scalar(&sql).fetch_one(db).await?)
    }

    /// The rows in the order the prompt reads them.
    pub fn listing_sql(&self) -> Result<String> {
        if !self.watch.also.is_empty() {
            return Ok("SELECT * FROM new_rows ORDER BY moment".to_string());
        }
        Ok(format!("SELECT * FROM new_rows ORDER BY {}", self.watch.columns()?.1))
    }

    /// The line above the rows in the prompt's context.
    pub fn heading(&self) -> String {
        let table = self.watch.tables().collect::<Vec<_>>().join(" and ");
        let minutes = self.watch.minutes;
        match self.watch.kind {
            WatchKind::New => format!("new_rows, the rows new in {table} since this skill's last run:"),
            WatchKind::Before => format!("new_rows, the rows in {table} that start in {minutes} minutes:"),
            WatchKind::AfterEnd => format!("new_rows, the rows in {table} that ended {minutes} minutes ago:"),
        }
    }

    /// What a run with no rows to take says to its prompt.
    pub fn nothing(&self) -> String {
        format!(
            "new_rows is empty: no rows in {} have come up since this skill's last run.",
            self.watch.tables().collect::<Vec<_>>().join(" or ")
        )
    }

    /// The payload code receives on stdin.
    pub fn payload(&self) -> serde_json::Value {
        serde_json::json!({
            "table": self.watch.table,
            "tables": self.watch.tables().collect::<Vec<_>>(),
            "after": self.range.map(|r| r.0),
            "through": self.range.map(|r| r.1),
        })
    }
}

/// Take the rows that have come since the skill's last run, by moving its
/// `watched_through` to the cutoff. Only one caller can move it from the
/// value it read, so two runs never take the same rows. A trigger that has
/// never been polled starts here with nothing to take.
pub async fn claim(db: &PgPool, skill: &Skill) -> Result<Option<Batch>> {
    let Some(watch) = skill.watch.clone() else {
        return Ok(None);
    };
    let moved: Option<DateTime<Utc>> = sqlx::query_scalar(&format!(
        "UPDATE app_skills SET watched_through = now() - {SETTLE} \
         WHERE id = $1 AND watched_through IS NOT DISTINCT FROM $2 \
           AND (watched_through IS NULL OR watched_through < now() - {SETTLE}) \
         RETURNING watched_through"
    ))
    .bind(&skill.id)
    .bind(skill.watched_through)
    .fetch_optional(db)
    .await?;
    let range: Option<(DateTime<Utc>, DateTime<Utc>)> = match (skill.watched_through, moved) {
        (Some(after), Some(through)) => Some((after.into(), through)),
        _ => None,
    };
    let with = retake(db, &skill.id).await?;
    let without = match range {
        Some((after, _)) => {
            sqlx::query_scalar(
                "SELECT row_id FROM app_skill_taken WHERE skill_id = $1 AND NOT is_waiting AND row_created_at > $2",
            )
            .bind(&skill.id)
            .bind(after)
            .fetch_all(db)
            .await?
        }
        None => Vec::new(),
    };
    Ok(Some(Batch { watch, range, without, with }))
}

/// Take the rows a failed run gave back, counting one more attempt on each.
async fn retake(db: &PgPool, skill_id: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "UPDATE app_skill_taken SET is_waiting = false, attempts = attempts + 1, updated_at = now() \
         WHERE skill_id = $1 AND is_waiting RETURNING row_id",
    )
    .bind(skill_id)
    .fetch_all(db)
    .await?)
}

/// Take a `new` trigger's rows as soon as they are written, without the
/// settle wait and without moving `watched_through`. Each row is remembered,
/// so [`claim`] leaves it out when the ordinary poll reaches it. A row that
/// was written earlier and commits after this is not seen here; the ordinary
/// poll takes it. Any other kind of trigger is claimed as usual.
pub async fn claim_early(db: &PgPool, skill: &Skill) -> Result<Option<Batch>> {
    let Some(watch) = skill.watch.clone().filter(|w| w.kind == WatchKind::New) else {
        return claim(db, skill).await;
    };
    let Some(after) = skill.watched_through else {
        return Ok(Some(Batch::empty(watch)));
    };
    let after: DateTime<Utc> = after.into();
    let (table, time) = watch.columns()?;
    let mut with: Vec<String> = sqlx::query_scalar(&format!(
        "INSERT INTO app_skill_taken (skill_id, row_id, row_created_at) \
         SELECT $1, id, created_at FROM {table} \
          WHERE created_at > $2 AND created_at <= now() \
            AND {time} >= now() - interval '{RECENT_DAYS} days' \
         ON CONFLICT (skill_id, row_id) DO NOTHING \
         RETURNING row_id"
    ))
    .bind(&skill.id)
    .bind(after)
    .fetch_all(db)
    .await?;
    with.extend(retake(db, &skill.id).await?);
    Ok(Some(Batch { watch, range: None, without: Vec::new(), with }))
}

/// Give a failed run's rows back, so the next run takes them again. A row
/// that [`MAX_ATTEMPTS`] runs have taken is left. Returns how many were left.
/// Only a `new` trigger gives rows back: a `before` or `after … ends` row is
/// about a moment that has passed by the time a second run would read it.
pub async fn give_back(db: &PgPool, skill_id: &str, batch: &Batch) -> Result<i64> {
    if batch.watch.kind != WatchKind::New || batch.names_nothing() {
        return Ok(0);
    }
    let cte = batch.cte()?;
    sqlx::query(&format!(
        "{cte}INSERT INTO app_skill_taken (skill_id, row_id, row_created_at, is_waiting) \
         SELECT $1, id, created_at, true FROM new_rows \
         ON CONFLICT (skill_id, row_id) DO UPDATE \
            SET is_waiting = app_skill_taken.attempts < {MAX_ATTEMPTS}, updated_at = now()"
    ))
    .bind(skill_id)
    .execute(db)
    .await?;
    Ok(sqlx::query_scalar(&format!(
        "{cte}SELECT count(*) FROM app_skill_taken k JOIN new_rows n ON n.id = k.row_id \
         WHERE k.skill_id = $1 AND NOT k.is_waiting AND k.attempts >= {MAX_ATTEMPTS}"
    ))
    .bind(skill_id)
    .fetch_one(db)
    .await?)
}

/// Keep a run's batch on its row, so a restart that cuts the run off can
/// give the rows back ([`give_back_interrupted`]). A batch that names no rows
/// is not kept.
pub async fn keep_on_run(db: &PgPool, run_id: &str, batch: &Batch) -> Result<()> {
    if batch.names_nothing() {
        return Ok(());
    }
    sqlx::query("UPDATE app_skill_runs SET batch = $2 WHERE id = $1")
        .bind(run_id)
        .bind(serde_json::to_value(batch).map_err(|e| Error::Other(e.to_string()))?)
        .execute(db)
        .await?;
    Ok(())
}

/// Give back the rows of every run a restart cut off: the runs still marked
/// running when the server starts, before they are marked interrupted. Each
/// row counts the attempt it was in, as a failed run's rows do. Returns how
/// many runs gave rows back.
pub async fn give_back_interrupted(db: &PgPool) -> Result<u64> {
    let cut_off: Vec<(String, String, serde_json::Value)> = sqlx::query_as(
        "SELECT id, skill_id, batch FROM app_skill_runs \
          WHERE status = 'running' AND batch IS NOT NULL AND skill_id IS NOT NULL",
    )
    .fetch_all(db)
    .await?;
    let mut gave = 0;
    for (run_id, skill_id, batch) in cut_off {
        let batch: Batch = match serde_json::from_value(batch) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(run_id = %run_id, error = %e, "a cut-off run's batch could not be read; its rows are not given back");
                continue;
            }
        };
        match give_back(db, &skill_id, &batch).await {
            Ok(left) => {
                gave += 1;
                if left > 0 {
                    tracing::warn!(run_id = %run_id, skill_id = %skill_id, left, "rows left after the most attempts a data trigger makes");
                }
            }
            Err(e) => tracing::error!(run_id = %run_id, skill_id = %skill_id, error = %e, "could not give back a cut-off run's rows"),
        }
    }
    Ok(gave)
}

/// Forget the remembered rows `watched_through` has passed, for a skill with
/// no run going. A row in a run that is still going keeps its count of
/// attempts until the run ends.
async fn forget_passed(db: &PgPool, skill: &Skill) -> Result<()> {
    if skills::has_active_run(db, &skill.id).await? {
        return Ok(());
    }
    let through: Option<DateTime<Utc>> = skill.watched_through.map(Into::into);
    sqlx::query(
        "DELETE FROM app_skill_taken \
          WHERE skill_id = $1 AND NOT is_waiting AND ($2::timestamptz IS NULL OR row_created_at <= $2)",
    )
    .bind(&skill.id)
    .bind(through)
    .execute(db)
    .await?;
    Ok(())
}

/// Start a run for every skill whose data trigger has rows waiting. Called
/// once a minute by the scheduler.
pub async fn poll(deps: &RunnerDeps) -> Result<()> {
    start_due(deps, false).await
}

/// Start a run for every `new` trigger with rows written since its last run,
/// settled or not. Called when a run ends having written something, so a
/// skill that waits on another's rows starts without the settle minute.
pub async fn poll_early(deps: &RunnerDeps) -> Result<()> {
    start_due(deps, true).await
}

async fn start_due(deps: &RunnerDeps, early: bool) -> Result<()> {
    let rows = sqlx::query(
        "SELECT * FROM app_skills \
         WHERE enabled AND archived_at IS NULL AND watch IS NOT NULL AND triggers @> '[\"data\"]'::jsonb",
    )
    .fetch_all(&deps.db)
    .await?;
    for row in rows {
        let skill = match skills::skill_from_row(&row) {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!(error = %e, "could not read a skill with a data trigger");
                continue;
            }
        };
        if !early {
            if let Err(e) = forget_passed(&deps.db, &skill).await {
                tracing::warn!(skill_id = %skill.id, error = %e, "could not forget rows a data trigger has passed");
            }
        }
        let is_due = if early { early_due(&deps.db, &skill).await } else { due(&deps.db, &skill).await };
        match is_due {
            Ok(false) => {}
            Ok(true) => crate::skill_runner::start_data_run(deps.clone(), skill.id.clone(), early),
            Err(e) => tracing::warn!(skill_id = %skill.id, error = %e, "data trigger check failed"),
        }
    }
    Ok(())
}

/// Whether to start a run now: rows are waiting, no run is going, and its
/// limits let one start. A trigger polled for the first time only starts
/// watching.
async fn due(db: &PgPool, skill: &Skill) -> Result<bool> {
    let Some(watch) = &skill.watch else {
        return Ok(false);
    };
    let Some(after) = skill.watched_through else {
        sqlx::query(&format!(
            "UPDATE app_skills SET watched_through = now() - {SETTLE} WHERE id = $1 AND watched_through IS NULL"
        ))
        .bind(&skill.id)
        .execute(db)
        .await?;
        return Ok(false);
    };
    let mut any = Vec::new();
    for table in watch.tables() {
        let rows = watch.rows_sql_of(table, &literal(after.into()), &format!("now() - {SETTLE}"))?;
        any.push(format!("EXISTS ({rows} AND {NOT_TAKEN})"));
    }
    let waiting: bool = sqlx::query_scalar(&format!("SELECT {} OR {GIVEN_BACK}", any.join(" OR ")))
        .bind(&skill.id)
        .fetch_one(db)
        .await?;
    may_start(db, skill, waiting).await
}

/// A row no run of this skill has in hand. `$1` is the skill's id.
const NOT_TAKEN: &str = "id NOT IN (SELECT row_id FROM app_skill_taken WHERE skill_id = $1 AND NOT is_waiting)";
/// Whether a failed run gave this skill rows back. `$1` is the skill's id.
const GIVEN_BACK: &str = "EXISTS (SELECT 1 FROM app_skill_taken WHERE skill_id = $1 AND is_waiting)";

/// Rows are waiting, no run is going, and the skill's limits let one start.
async fn may_start(db: &PgPool, skill: &Skill, waiting: bool) -> Result<bool> {
    if !waiting || skills::has_active_run(db, &skill.id).await? {
        return Ok(false);
    }
    // A skill missing a required setting or a key would skip the run and
    // use up the rows, so they wait until it is ready.
    if crate::skill_runner::unready(db, skill).await?.is_some() {
        return Ok(false);
    }
    let caps = limits::Limits::from_config(&skill.config);
    Ok(limits::check_pre_run(db, &skill.id, &caps, "data").await?.is_none())
}

/// [`due`] for an early take: a `new` trigger with rows written since its
/// last run, whether or not they have settled.
async fn early_due(db: &PgPool, skill: &Skill) -> Result<bool> {
    let Some(watch) = skill.watch.as_ref().filter(|w| w.kind == WatchKind::New) else {
        return Ok(false);
    };
    let Some(after) = skill.watched_through else {
        return Ok(false);
    };
    let after: DateTime<Utc> = after.into();
    let (table, time) = watch.columns()?;
    let waiting: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM {table} \
                         WHERE created_at > $2 AND created_at <= now() \
                           AND {time} >= now() - interval '{RECENT_DAYS} days' AND {NOT_TAKEN}) \
             OR {GIVEN_BACK}"
    ))
    .bind(&skill.id)
    .bind(after)
    .fetch_one(db)
    .await?;
    may_start(db, skill, waiting).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(kind: WatchKind, minutes: i64) -> Watch {
        Watch { table: "data_calendar_event".into(), kind, minutes, label: "calendar events".into(), also: Vec::new() }
    }

    #[test]
    fn each_kind_reads_its_own_moment() {
        let new = watch(WatchKind::New, 0).rows_sql("A", "B").unwrap();
        assert!(new.contains("created_at > A AND created_at <= B"), "{new}");
        assert!(new.contains("started_at >= B - interval '7 days'"), "{new}");
        let before = watch(WatchKind::Before, 30).rows_sql("A", "B").unwrap();
        assert!(before.contains("started_at > A + interval '30 minutes'"), "{before}");
        let after = watch(WatchKind::AfterEnd, 15).rows_sql("A", "B").unwrap();
        assert!(after.contains("ended_at <= B - interval '15 minutes'"), "{after}");
    }

    #[test]
    fn an_empty_batch_selects_no_rows_of_the_right_shape() {
        let b = Batch::empty(watch(WatchKind::New, 0));
        assert_eq!(b.cte().unwrap(), "WITH new_rows AS (SELECT * FROM data_calendar_event WHERE false) ");
        assert!(b.nothing().contains("data_calendar_event"));
    }

    async fn skill(pool: &PgPool, kind: &str) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, run_sql, triggers, watch) \
             VALUES ('w', 'Watcher', 'user', 'select * from new_rows', '[\"manual\",\"data\"]', $1::jsonb)",
        )
        .bind(format!(r#"{{"table":"data_calendar_event","kind":"{kind}","minutes":30,"label":"calendar events"}}"#))
        .execute(pool)
        .await
        .unwrap();
    }

    async fn event(pool: &PgPool, id: &str, starts_in_minutes: i64, written_minutes_ago: i64) {
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider, created_at) \
             VALUES ($1, 'Planning', now() + make_interval(mins => $2::int), now() + make_interval(mins => $2::int + 60), \
                     $1, 'stream_calendar', 'google', now() - make_interval(mins => $3::int))",
        )
        .bind(id)
        .bind(starts_in_minutes)
        .bind(written_minutes_ago)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn set_watched_through(pool: &PgPool, minutes_ago: i64) {
        sqlx::query("UPDATE app_skills SET watched_through = now() - make_interval(mins => $1::int) WHERE id = 'w'")
            .bind(minutes_ago)
            .execute(pool)
            .await
            .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn new_rows_wait_until_a_run_takes_them_once(pool: PgPool) {
        skill(&pool, "new").await;
        event(&pool, "ev_old", 600, 60).await;
        let get = || skills::get_skill(&pool, "w");

        // The first poll only starts watching: the row already there counts
        // for nothing.
        assert!(!due(&pool, &get().await.unwrap()).await.unwrap());
        assert!(get().await.unwrap().watched_through.is_some());
        assert!(!due(&pool, &get().await.unwrap()).await.unwrap());

        // A row written since is waiting, once it has settled.
        set_watched_through(&pool, 10).await;
        event(&pool, "ev_new", 600, 5).await;
        event(&pool, "ev_unsettled", 600, 0).await;
        assert!(due(&pool, &get().await.unwrap()).await.unwrap());

        // A run takes it, and a second claim from the same reading takes
        // nothing.
        let read = get().await.unwrap();
        let batch = claim(&pool, &read).await.unwrap().unwrap();
        assert!(batch.range.is_some());
        let ids: Vec<String> = sqlx::query_scalar(&format!("{}SELECT id FROM new_rows ORDER BY id", batch.cte().unwrap()))
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(ids, ["ev_new"]);
        assert!(claim(&pool, &read).await.unwrap().unwrap().range.is_none());
        assert!(!due(&pool, &get().await.unwrap()).await.unwrap());
    }

    async fn ids(pool: &PgPool, batch: &Batch) -> Vec<String> {
        sqlx::query_scalar(&format!("{}SELECT id FROM new_rows ORDER BY id", batch.cte().unwrap()))
            .fetch_all(pool)
            .await
            .unwrap()
    }

    /// An early take hands over a row written seconds ago, and the ordinary
    /// poll that reaches it later leaves it out. A row written before the
    /// early take that only shows up afterwards, as a late commit does, is
    /// still taken by the ordinary poll.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_row_taken_early_is_not_handed_over_twice(pool: PgPool) {
        skill(&pool, "new").await;
        set_watched_through(&pool, 10).await;
        event(&pool, "ev_fresh", 600, 0).await;
        let get = || skills::get_skill(&pool, "w");

        assert!(!due(&pool, &get().await.unwrap()).await.unwrap(), "not settled yet");
        assert!(early_due(&pool, &get().await.unwrap()).await.unwrap());
        let early = claim_early(&pool, &get().await.unwrap()).await.unwrap().unwrap();
        assert_eq!(ids(&pool, &early).await, ["ev_fresh"]);
        assert!(!early_due(&pool, &get().await.unwrap()).await.unwrap(), "taken");

        // Two minutes on, the row has settled, and a second row with an
        // earlier time has appeared.
        sqlx::query("UPDATE data_calendar_event SET created_at = created_at - interval '2 minutes'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE app_skill_taken SET row_created_at = row_created_at - interval '2 minutes'").execute(&pool).await.unwrap();
        event(&pool, "ev_late", 600, 3).await;
        assert!(due(&pool, &get().await.unwrap()).await.unwrap());
        let settled = claim(&pool, &get().await.unwrap()).await.unwrap().unwrap();
        assert_eq!(ids(&pool, &settled).await, ["ev_late"]);

        // Once the ordinary poll has passed it, the row is forgotten.
        forget_passed(&pool, &get().await.unwrap()).await.unwrap();
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM app_skill_taken").fetch_one(&pool).await.unwrap();
        assert_eq!(left, 0);
    }

    /// A failed run's rows go to the next run, three runs at most.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_failed_run_gives_its_rows_back_three_times_at_most(pool: PgPool) {
        skill(&pool, "new").await;
        set_watched_through(&pool, 10).await;
        event(&pool, "ev_new", 600, 5).await;
        let get = || skills::get_skill(&pool, "w");

        let first = claim(&pool, &get().await.unwrap()).await.unwrap().unwrap();
        assert_eq!(ids(&pool, &first).await, ["ev_new"]);
        assert_eq!(give_back(&pool, "w", &first).await.unwrap(), 0);
        assert!(due(&pool, &get().await.unwrap()).await.unwrap(), "a row is waiting again");

        let second = claim(&pool, &get().await.unwrap()).await.unwrap().unwrap();
        assert_eq!(ids(&pool, &second).await, ["ev_new"]);
        assert_eq!(give_back(&pool, "w", &second).await.unwrap(), 0);

        let third = claim(&pool, &get().await.unwrap()).await.unwrap().unwrap();
        assert_eq!(ids(&pool, &third).await, ["ev_new"]);
        assert_eq!(give_back(&pool, "w", &third).await.unwrap(), 1, "left after the third try");
        assert!(!due(&pool, &get().await.unwrap()).await.unwrap());
        assert!(claim(&pool, &get().await.unwrap()).await.unwrap().unwrap().is_empty(&pool).await.unwrap());
    }

    /// A `before` trigger's rows are about a moment, so a failed run keeps them.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_a_new_trigger_gives_rows_back(pool: PgPool) {
        skill(&pool, "before").await;
        set_watched_through(&pool, 10).await;
        event(&pool, "ev_soon", 25, 600).await;
        let read = skills::get_skill(&pool, "w").await.unwrap();
        let batch = claim(&pool, &read).await.unwrap().unwrap();
        assert_eq!(give_back(&pool, "w", &batch).await.unwrap(), 0);
        let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM app_skill_taken").fetch_one(&pool).await.unwrap();
        assert_eq!(kept, 0);
        assert!(!early_due(&pool, &read).await.unwrap(), "and it never takes rows early");
    }

    #[test]
    fn ids_in_a_batch_are_quoted() {
        let b = Batch { watch: watch(WatchKind::New, 0), range: None, without: Vec::new(), with: vec!["a".into(), "o'b".into()] };
        assert_eq!(b.cte().unwrap(), "WITH new_rows AS (SELECT * FROM data_calendar_event WHERE (false) OR id IN ('a', 'o''b')) ");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn new_passes_over_a_backfill_of_old_history(pool: PgPool) {
        skill(&pool, "new").await;
        set_watched_through(&pool, 10).await;
        // Written just now, about a meeting a month ago.
        event(&pool, "ev_backfill", -30 * 24 * 60, 5).await;
        assert!(!due(&pool, &skills::get_skill(&pool, "w").await.unwrap()).await.unwrap());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn before_wakes_when_the_start_comes_into_range(pool: PgPool) {
        skill(&pool, "before").await;
        set_watched_through(&pool, 10).await;
        // Starts in 25 minutes: 30 minutes before it was 5 minutes ago.
        event(&pool, "ev_soon", 25, 600).await;
        // Starts in two hours: not yet.
        event(&pool, "ev_later", 120, 600).await;
        let read = skills::get_skill(&pool, "w").await.unwrap();
        assert!(due(&pool, &read).await.unwrap());
        let batch = claim(&pool, &read).await.unwrap().unwrap();
        let ids: Vec<String> = sqlx::query_scalar(&format!("{}SELECT id FROM new_rows", batch.cte().unwrap()))
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(ids, ["ev_soon"]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_running_skill_or_one_at_its_limit_lets_rows_wait(pool: PgPool) {
        skill(&pool, "new").await;
        set_watched_through(&pool, 10).await;
        event(&pool, "ev_new", 600, 5).await;
        sqlx::query("UPDATE app_skills SET config = '{\"limits\": {\"max_runs_per_hour\": 1}}' WHERE id = 'w'")
            .execute(&pool)
            .await
            .unwrap();
        let run = skills::create_run(&pool, Some("w"), "data").await.unwrap();
        let read = skills::get_skill(&pool, "w").await.unwrap();
        assert!(!due(&pool, &read).await.unwrap(), "a run is going");
        skills::complete_run(&pool, &run.id, "success", 1, None, Some("1 row.")).await.unwrap();
        assert!(!due(&pool, &read).await.unwrap(), "one run this hour is its limit");
    }
}
