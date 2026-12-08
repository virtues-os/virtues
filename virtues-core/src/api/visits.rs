//! The visits log and its frecency read.
//!
//! `POST /api/visits` records that the owner opened something ⌘K can find by a
//! gesture of their own (migration 0031): a chat, page, project, skill, wiki
//! subject, day, bookmark, photo or record, or a setting or command chosen in
//! ⌘K. The client decides what counts
//! — a tab activated by a click, a row chosen from a panel or ⌘K, held for a
//! few seconds — and leaves out restores on reload and opens the assistant
//! made for them. This side only refuses a repeat within a minute, so a
//! twitchy client or two devices cannot turn one sitting into ten.
//!
//! `GET /api/visits/recent` gives each record's last visit, newest first, for
//! the sidebar's Recent. It returns only the kinds Recent lists, so a run of
//! days or people opened cannot push a chat's last visit off the list.
//!
//! `GET /api/visits/frecency` scores each record over
//! the last [`VISIT_RETENTION_DAYS`] the way Firefox's address bar does: a
//! visit this week counts in full and one from two months ago a third, so a
//! page hammered once in March cannot outrank the one opened every morning.
//! ⌘K uses it as a prior inside each result group, for every kind it lists.
//! No screen shows the number.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// Visits older than this are pruned by the sweeper and ignored by frecency.
pub const VISIT_RETENTION_DAYS: i64 = 90;

/// Two opens of one record inside this window are one visit.
const DEDUPE_WINDOW: &str = "1 minute";

/// What a visit can be of. The web client's `VisitKind` names the same set.
const KINDS: [&str; 14] = [
    "chat", "page", "project", "skill", "person", "place", "org", "object", "day", "bookmark", "photo", "record",
    "setting", "command",
];

/// The kinds the sidebar's Recent lists, and so the only ones `recent` returns.
const RECENT_KINDS: [&str; 4] = ["chat", "page", "project", "skill"];

/// How many records `recent` returns. The sidebar shows ten after it drops
/// pinned and deleted records, so this leaves room for both.
const RECENT_LIMIT: i64 = 60;

#[derive(Debug, Clone, Deserialize)]
pub struct RecordVisitRequest {
    pub kind: String,
    pub record_id: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Frecency {
    pub kind: String,
    pub record_id: String,
    pub score: i64,
}

/// Append a visit unless the same record was visited within the last minute.
pub async fn record_visit(pool: &PgPool, req: RecordVisitRequest) -> Result<()> {
    if !KINDS.contains(&req.kind.as_str()) {
        return Err(Error::InvalidInput(format!(
            "unknown visit kind '{}' ({})",
            req.kind,
            KINDS.join(" | ")
        )));
    }
    if req.record_id.trim().is_empty() {
        return Err(Error::InvalidInput("record_id is required".into()));
    }
    sqlx::query(&format!(
        "INSERT INTO app_visits (kind, record_id) \
         SELECT $1, $2 \
         WHERE NOT EXISTS ( \
             SELECT 1 FROM app_visits \
             WHERE kind = $1 AND record_id = $2 \
               AND occurred_at > now() - interval '{DEDUPE_WINDOW}')"
    ))
    .bind(&req.kind)
    .bind(&req.record_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to record visit: {e}")))?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RecentVisit {
    pub kind: String,
    pub record_id: String,
    pub last_visited_at: chrono::DateTime<chrono::Utc>,
}

/// Each visited record's latest visit, newest first.
pub async fn recent(pool: &PgPool) -> Result<Vec<RecentVisit>> {
    sqlx::query_as::<_, RecentVisit>(
        "SELECT kind, record_id, MAX(occurred_at) AS last_visited_at \
         FROM app_visits \
         WHERE kind = ANY($2) \
         GROUP BY kind, record_id \
         ORDER BY last_visited_at DESC \
         LIMIT $1",
    )
    .bind(RECENT_LIMIT)
    .bind(&RECENT_KINDS[..])
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read recent visits: {e}")))
}

/// Every visited record's frecency, highest first. Bucketed by age, summed:
/// under 4 days 100, under 14 days 70, under 31 days 50, else 30.
pub async fn frecency(pool: &PgPool) -> Result<Vec<Frecency>> {
    sqlx::query_as::<_, Frecency>(&format!(
        "SELECT kind, record_id, \
                SUM(CASE WHEN occurred_at > now() - interval '4 days'  THEN 100 \
                         WHEN occurred_at > now() - interval '14 days' THEN 70 \
                         WHEN occurred_at > now() - interval '31 days' THEN 50 \
                         ELSE 30 END)::bigint AS score \
         FROM app_visits \
         WHERE occurred_at > now() - make_interval(days => {VISIT_RETENTION_DAYS}) \
         GROUP BY kind, record_id \
         ORDER BY score DESC, MAX(occurred_at) DESC \
         LIMIT 2000"
    ))
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read frecency: {e}")))
}

/// Prune visits past the retention window. The sweeper's tick.
pub async fn prune(pool: &PgPool) -> Result<u64> {
    let n = sqlx::query(&format!(
        "DELETE FROM app_visits \
         WHERE occurred_at < now() - make_interval(days => {VISIT_RETENTION_DAYS})"
    ))
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to prune visits: {e}")))?
    .rows_affected();
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A visit is kept under its kind, and an unknown kind is refused.
    #[sqlx::test]
    async fn a_visit_is_kept_under_its_kind(pool: PgPool) {
        record_visit(&pool, RecordVisitRequest { kind: "skill".into(), record_id: "tea-log".into() }).await.unwrap();
        let kind: String = sqlx::query_scalar("SELECT kind FROM app_visits").fetch_one(&pool).await.unwrap();
        assert_eq!(kind, "skill");
        assert!(record_visit(&pool, RecordVisitRequest { kind: "folder".into(), record_id: "x".into() }).await.is_err());
    }

    /// Every kind ⌘K finds is scored, but Recent gets only the kinds it lists.
    #[sqlx::test]
    async fn recent_lists_only_its_kinds(pool: PgPool) {
        record_visit(&pool, RecordVisitRequest { kind: "person".into(), record_id: "person_nick".into() }).await.unwrap();
        record_visit(&pool, RecordVisitRequest { kind: "page".into(), record_id: "pg1".into() }).await.unwrap();
        let scored: Vec<String> = frecency(&pool).await.unwrap().into_iter().map(|f| f.kind).collect();
        assert_eq!(scored.len(), 2);
        assert!(scored.contains(&"person".to_string()));
        let recent: Vec<String> = recent(&pool).await.unwrap().into_iter().map(|r| r.kind).collect();
        assert_eq!(recent, vec!["page".to_string()]);
    }
}
