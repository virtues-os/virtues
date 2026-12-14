//! Auth-table sweeper.
//!
//! Every 10 minutes the daemon prunes auth tables that would otherwise grow
//! unbounded:
//!
//!   - `app_pair_token` rows past `expires_at + 1m grace` get deleted. The
//!     1-minute grace covers the consume re-claim window the auth model
//!     promises (a user whose network died mid-consume retries with the
//!     same token; the row is still around for that retry).
//!
//!   - `app_auth_event` rows older than 90 days are deleted. The archive
//!     table that used to receive them had no reader anywhere — full auth
//!     history with no query path is retention risk, not history — and was
//!     dropped 2026-08-28.
//!
//!   - Chats, pages and projects in the trash past `TRASH_RETENTION_DAYS`
//!     are purged through `api::trash::purge_expired`, which is the same
//!     hard delete the Recently deleted room's "Delete forever" performs —
//!     index rows and membership sweep included. Drive files past the same
//!     30 days are purged through `api::drive::purge_old_trash`, blobs and
//!     all.
//!
//!   - `app_visits` and `app_search_picks` rows past `VISIT_RETENTION_DAYS`
//!     are pruned; frecency and picks never read further back than that.
//!
//!   - Audio past the owner's Keep recordings choice is deleted once it is
//!     transcribed (`api::recordings::delete_expired_audio`); off by default.
//!
//!   - A source sync's runs that changed nothing are deleted after
//!     `QUIET_RUN_RETENTION_DAYS` ([`prune_quiet_runs`]). A sync runs every
//!     15 minutes per account, so most of its runs are these.
//!
//! No job queue, no worker pool, no PID file — one tokio task spawned by
//! `server::run`. Stops when the daemon stops.

use std::time::Duration;

use sqlx::PgPool;
use tokio::time::{interval, MissedTickBehavior};

const TICK: Duration = Duration::from_secs(600); // 10 minutes
const PAIR_TOKEN_GRACE: &str = "1 minute";
const EVENT_RETENTION_DAYS: i64 = 90;
/// How long a per-minute telemetry sample is worth keeping.
///
/// The sampler writes one row a minute, forever — 525,600 rows a year — while
/// the System page only ever reads recent windows. Nobody will look at a CPU
/// reading from three years ago, but the box will carry it, on an SBC, on the
/// same disk as the owner's record.
///
/// 30 days is well past any window the UI offers and still bounds the table at
/// ~43k rows. This is derived telemetry about the machine, not anything the
/// owner recorded, so deleting it loses nothing of theirs.
const TELEMETRY_RETENTION_DAYS: i64 = 30;
/// How long a source sync's run that wrote nothing is kept. A week shows
/// whether a sync has been running; failed runs and runs that wrote records
/// are kept.
const QUIET_RUN_RETENTION_DAYS: i64 = 7;
/// The most quiet runs one tick deletes, so the first tick on a server with
/// a long history stays short.
const QUIET_RUN_BATCH: i64 = 5_000;

/// Spawn the sweeper as a background tokio task. Logs cleanup counts at
/// info level when work was done; silent on no-op ticks. Errors are logged
/// and the loop continues — a transient DB error shouldn't take the
/// daemon down with it.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        // `MissedTickBehavior::Skip` so a long-running iteration (e.g. a
        // big archive batch) doesn't queue catch-up ticks. The sweeper is
        // idempotent — skipping a tick is fine.
        let mut tick = interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        // Burn the immediate first tick — interval fires once at start.
        // We don't want the very first work to land before the server is
        // accepting traffic.
        tick.tick().await;
        loop {
            tick.tick().await;
            match run_once(&pool).await {
                Ok(Counts { pair_tokens: 0, archived: 0, telemetry: 0, trash: 0, files: 0, visits: 0 }) => {
                    // quiet
                }
                Ok(c) => tracing::info!(
                    pair_tokens = c.pair_tokens,
                    archived = c.archived,
                    telemetry = c.telemetry,
                    trash = c.trash,
                    files = c.files,
                    visits = c.visits,
                    "sweeper: cleaned"
                ),
                Err(e) => tracing::warn!("sweeper tick failed: {e:#}"),
            }
        }
    });
}

#[derive(Debug, Default)]
struct Counts {
    pair_tokens: u64,
    archived: u64,
    telemetry: u64,
    trash: u64,
    files: u64,
    visits: u64,
}

async fn run_once(pool: &PgPool) -> Result<Counts, sqlx::Error> {
    let pair_tokens = sqlx::query(&format!(
        "DELETE FROM app_pair_token \
         WHERE expires_at < now() - interval '{PAIR_TOKEN_GRACE}'"
    ))
    .execute(pool)
    .await?
    .rows_affected();

    let archived = sqlx::query(
        "DELETE FROM app_auth_event \
         WHERE occurred_at < now() - make_interval(days => $1::int)",
    )
    .bind(EVENT_RETENTION_DAYS as i32)
    .execute(pool)
    .await?
    .rows_affected();

    // Roll the 24h auto-top-up failure window. The breaker is "3 failures
    // in 24h"; if the most recent failure or breaker-trip is more than 24h
    // old, the counter resets. The user's `auto_topup_enabled` setting is
    // left as-is — if the breaker tripped it off, the user has to flip it
    // back on themselves (forces a deliberate "I've fixed my card" action).
    let _ = sqlx::query(
        "UPDATE app_user_profile \
         SET auto_topup_failures_24h = 0 \
         WHERE id = '00000000-0000-0000-0000-000000000001' \
           AND auto_topup_failures_24h > 0 \
           AND (auto_topup_disabled_at IS NULL \
                OR auto_topup_disabled_at < now() - interval '24 hours')",
    )
    .execute(pool)
    .await?;

    let telemetry = sqlx::query(&format!(
        "DELETE FROM app_system_samples \
         WHERE sampled_at < now() - make_interval(days => {TELEMETRY_RETENTION_DAYS})"
    ))
    .execute(pool)
    .await?
    .rows_affected();

    // Its own error type and its own log line: a failed purge must not take
    // the auth sweep down with it, and must not pass as "0 purged" either.
    let trash = match crate::api::trash::purge_expired(pool).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!("sweeper: trash purge failed: {e:#}");
            0
        }
    };

    let files = match purge_drive_trash(pool).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!("sweeper: drive trash purge failed: {e:#}");
            0
        }
    };

    let visits = match crate::api::visits::prune(pool).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!("sweeper: visits prune failed: {e:#}");
            0
        }
    };

    let audio = match crate::api::recordings::delete_expired_audio(pool).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!("sweeper: deleting expired audio failed: {e:#}");
            0
        }
    };
    if audio > 0 {
        tracing::info!(recordings = audio, "sweeper: deleted audio past Keep recordings");
    }

    match prune_quiet_runs(pool).await {
        Ok(0) => {}
        Ok(n) => tracing::info!(runs = n, "sweeper: deleted quiet sync runs"),
        Err(e) => tracing::warn!("sweeper: deleting quiet sync runs failed: {e:#}"),
    }

    Ok(Counts {
        pair_tokens,
        archived,
        telemetry,
        trash,
        files,
        visits,
    })
}

/// Delete a source sync's runs older than a week that changed nothing: a
/// scheduled or signalled run that succeeded with no records and made no
/// output, or one skipped because the previous run was still going. Only
/// skills tied to a source sign-in count, so a skill someone wrote keeps
/// its whole history.
async fn prune_quiet_runs(pool: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "DELETE FROM app_skill_runs WHERE id IN ( \
           SELECT r.id FROM app_skill_runs r JOIN app_skills a ON a.id = r.skill_id \
            WHERE a.credential_id IS NOT NULL \
              AND r.created_at < now() - make_interval(days => $1::int) \
              AND r.trigger IN ('cron', 'webhook') \
              AND (r.status = 'skipped' \
                   OR (r.status = 'success' AND COALESCE(r.records_processed, 0) = 0 \
                       AND NOT EXISTS (SELECT 1 FROM app_skill_run_outputs o WHERE o.run_id = r.id))) \
            LIMIT $2)",
    )
    .bind(QUIET_RUN_RETENTION_DAYS as i32)
    .bind(QUIET_RUN_BATCH)
    .execute(pool)
    .await?
    .rows_affected())
}

/// Drive files past their 30 days in Recently deleted, purged from the
/// database and the storage they live in.
async fn purge_drive_trash(pool: &PgPool) -> crate::Result<u64> {
    let storage = crate::storage::lake::storage_from_env()?;
    let config = crate::api::DriveConfig::new(std::sync::Arc::new(storage));
    crate::api::drive::purge_old_trash(pool, &config).await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(pool: &PgPool, id: &str, skill: &str, trigger: &str, status: &str, records: i64, days_ago: i32) {
        sqlx::query(
            "INSERT INTO app_skill_runs (id, skill_id, trigger, status, records_processed, started_at, created_at) \
             VALUES ($1, $2, $3, $4, $5, now() - make_interval(days => $6), now() - make_interval(days => $6))",
        )
        .bind(id)
        .bind(skill)
        .bind(trigger)
        .bind(status)
        .bind(records)
        .bind(days_ago)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_old_quiet_runs_of_a_source_sync_are_deleted(pool: PgPool) {
        sqlx::query("INSERT INTO credentials (id, key, name, status, secrets_ciphertext) VALUES ('cred_g', 'google', 'Google', 'active', 'x')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, command, triggers, credential_id) VALUES \
             ('sync', 'Mail sync', 'user', '[\"google_gmail_sync\"]', '[\"cron\"]', 'cred_g'), \
             ('mine', 'Water log', 'user', '[\"water\"]', '[\"cron\"]', NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        run(&pool, "quiet_old", "sync", "cron", "success", 0, 8).await;
        run(&pool, "skipped_old", "sync", "cron", "skipped", 0, 8).await;
        run(&pool, "signal_old", "sync", "webhook", "success", 0, 8).await;
        run(&pool, "wrote_old", "sync", "cron", "success", 3, 8).await;
        run(&pool, "failed_old", "sync", "cron", "error", 0, 8).await;
        run(&pool, "manual_old", "sync", "manual", "success", 0, 8).await;
        run(&pool, "quiet_new", "sync", "cron", "success", 0, 2).await;
        run(&pool, "mine_old", "mine", "cron", "success", 0, 8).await;

        assert_eq!(prune_quiet_runs(&pool).await.unwrap(), 3);
        let mut left: Vec<String> = sqlx::query_scalar("SELECT id FROM app_skill_runs").fetch_all(&pool).await.unwrap();
        left.sort();
        assert_eq!(left, ["failed_old", "manual_old", "mine_old", "quiet_new", "wrote_old"]);
    }
}
