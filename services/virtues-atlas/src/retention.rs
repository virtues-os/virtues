//! How long atlas keeps its short-lived rows, and the hourly job that deletes
//! the ones that have outlived their use.
//!
//! Every table here holds an email address, an account id, a device's
//! endpoint id or a server's crash report, and each row is needed only for a
//! sign-in, a link or a rate limit that ends within a day. The migrations that
//! made them promise this job: `0006_diag_events.sql` (crash reports after 90
//! days), `0007_login_attempt.sql` and `0014_approve_attempt.sql` (a cleanup
//! sweep by expiry).
//!
//! Accounts, customers, subscriptions, box keys, top-ups, preorders and
//! claimed checkout sessions are not swept here. They last as long as the
//! account does.

use std::time::Duration;

use sqlx::PgPool;

/// How often the job runs.
const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);

/// Each table, and which of its rows have outlived their use.
///
/// - A login code, a login attempt and a link session expire in minutes. They
///   are kept a day past expiry, so a support question about a failed
///   sign-in can still be answered that day.
/// - Approve attempts feed a one-hour rate limit.
/// - A device link's longest use is the 25-hour redeem window (`link.rs`),
///   so a week covers it with room to spare. Deleting one also deletes its
///   login attempts (`ON DELETE CASCADE`).
/// - Nothing writes account sessions or approve attempts since the email
///   sign-in was removed. Their rules stay while the tables do.
///   TODO(2026-12-07): drop `account_session` and `approve_attempt` in a
///   migration once the rollback image no longer writes them.
/// - A crash report is kept 90 days, as migration 0006 says.
const RULES: [(&str, &str); 7] = [
    ("login_code", "expires_at < now() - interval '1 day'"),
    ("login_attempt", "expires_at < now() - interval '1 day'"),
    ("approve_attempt", "created_at < now() - interval '1 day'"),
    ("link_session", "expires_at < now() - interval '1 day'"),
    ("device_link", "created_at < now() - interval '7 days'"),
    ("account_session", "coalesce(revoked_at, expires_at) < now() - interval '30 days'"),
    ("diag_events", "received_at < now() - interval '90 days'"),
];

/// Delete every row [`RULES`] says has outlived its use. Returns how many
/// rows each table lost. Stops at the first failed delete.
pub async fn sweep(pool: &PgPool) -> Result<Vec<(&'static str, u64)>, sqlx::Error> {
    let mut deleted = Vec::with_capacity(RULES.len());
    for (table, expired) in RULES {
        let n = sqlx::query(&format!("DELETE FROM {table} WHERE {expired}"))
            .execute(pool)
            .await?
            .rows_affected();
        deleted.push((table, n));
    }
    Ok(deleted)
}

/// Run [`sweep`] now and then every hour, for as long as atlas runs.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(SWEEP_EVERY);
        loop {
            every.tick().await;
            match sweep(&pool).await {
                Ok(deleted) => {
                    let gone: Vec<String> =
                        deleted.iter().filter(|(_, n)| *n > 0).map(|(t, n)| format!("{t}={n}")).collect();
                    if !gone.is_empty() {
                        tracing::info!(deleted = %gone.join(" "), "retention sweep deleted expired rows");
                    }
                }
                Err(e) => tracing::warn!("retention sweep failed, trying again in an hour: {e:#}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Insert one row in every swept table, `age` in the past (a negative
    /// age is in the future), keyed by `tag`.
    async fn rows_aged(pool: &PgPool, tag: &str, age: &str) {
        let at = format!("now() - interval '{age}'");
        for sql in [
            format!("INSERT INTO login_code (code_hash, email, created_at, expires_at) VALUES (convert_to('{tag}', 'UTF8'), 'nick@example.com', {at}, {at})"),
            format!("INSERT INTO device_link (device_code_hash, user_code, created_at, expires_at) VALUES (convert_to('{tag}', 'UTF8'), '{tag}', {at}, {at})"),
            format!("INSERT INTO login_attempt (token_hash, email, customer_id, device_code_hash, created_at, expires_at) VALUES (convert_to('{tag}', 'UTF8'), 'nick@example.com', 'cus_example', convert_to('{tag}', 'UTF8'), {at}, {at})"),
            format!("INSERT INTO approve_attempt (email, created_at) VALUES ('{tag}@example.com', {at})"),
            format!("INSERT INTO link_session (code_hash, account_id, box_node_id, relay_url, created_at, expires_at) VALUES ('{tag}', 'acct_example', 'node', 'https://relay.example.com', {at}, {at})"),
            format!("INSERT INTO account_session (token_hash, email, created_at, expires_at) VALUES (convert_to('{tag}', 'UTF8'), 'nick@example.com', {at}, {at})"),
            format!("INSERT INTO diag_events (box_id, event_type, received_at) VALUES ('h:{tag}', 'crash', {at})"),
        ] {
            sqlx::query(&sql).execute(pool).await.unwrap();
        }
    }

    async fn count(pool: &PgPool, table: &str) -> i64 {
        sqlx::query_scalar(&format!("SELECT count(*) FROM {table}")).fetch_one(pool).await.unwrap()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn rows_past_their_retention_go_and_newer_rows_stay(pool: PgPool) {
        // Old enough for every rule, including the 90 days for crash reports.
        rows_aged(&pool, "old", "100 days").await;
        // Expired an hour ago: inside every rule's grace period.
        rows_aged(&pool, "recent", "1 hour").await;
        // Still live.
        rows_aged(&pool, "live", "-1 hour").await;

        let deleted = sweep(&pool).await.unwrap();

        for (table, _) in RULES {
            assert_eq!(count(&pool, table).await, 2, "{table} kept the wrong rows");
            let n = deleted.iter().find(|(t, _)| *t == table).unwrap().1;
            assert_eq!(n, 1, "{table} deleted {n}");
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn each_rule_keeps_rows_inside_its_window(pool: PgPool) {
        // Two days: past the one-day rules, inside the week, the 30 days and the 90.
        rows_aged(&pool, "twodays", "2 days").await;
        sweep(&pool).await.unwrap();
        assert_eq!(count(&pool, "login_code").await, 0);
        assert_eq!(count(&pool, "login_attempt").await, 0);
        assert_eq!(count(&pool, "approve_attempt").await, 0);
        assert_eq!(count(&pool, "link_session").await, 0);
        assert_eq!(count(&pool, "device_link").await, 1);
        assert_eq!(count(&pool, "account_session").await, 1);
        assert_eq!(count(&pool, "diag_events").await, 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_revoked_session_counts_from_its_revocation(pool: PgPool) {
        let insert = "INSERT INTO account_session (token_hash, email, expires_at, revoked_at) \
                      VALUES (convert_to($1, 'UTF8'), 'nick@example.com', now() + interval '100 days', now() - $2::interval)";
        sqlx::query(insert).bind("revoked-long-ago").bind("40 days").execute(&pool).await.unwrap();
        sqlx::query(insert).bind("revoked-lately").bind("1 day").execute(&pool).await.unwrap();
        sweep(&pool).await.unwrap();
        let left: Vec<String> =
            sqlx::query_scalar("SELECT convert_from(token_hash, 'UTF8') FROM account_session").fetch_all(&pool).await.unwrap();
        assert_eq!(left, ["revoked-lately"]);
    }
}
