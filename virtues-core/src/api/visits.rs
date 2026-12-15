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
//!
//! The picks log (migration 0168) is the other half: `POST /api/visits/picks`
//! records what the owner typed in ⌘K when they chose a row, and
//! `GET /api/visits/picks` scores each typed text and choice the same way, so
//! ⌘K can put first what you chose before for the same letters.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

/// Visits older than this are pruned by the sweeper and ignored by frecency.
pub const VISIT_RETENTION_DAYS: i64 = 90;

/// Two opens of one record inside this window are one visit.
const DEDUPE_WINDOW: &str = "1 minute";

/// The longest typed text a pick keeps. Past this it is a sentence, not a name.
const PICK_QUERY_MAX: usize = 64;

/// The age buckets frecency and picks both score by: under 4 days 100, under
/// 14 days 70, under 31 days 50, else 30.
const AGE_SCORE: &str = "CASE WHEN occurred_at > now() - interval '4 days'  THEN 100 \
                              WHEN occurred_at > now() - interval '14 days' THEN 70 \
                              WHEN occurred_at > now() - interval '31 days' THEN 50 \
                              ELSE 30 END";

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

fn check_target(kind: &str, record_id: &str) -> Result<()> {
    if !KINDS.contains(&kind) {
        return Err(Error::InvalidInput(format!("unknown visit kind '{kind}' ({})", KINDS.join(" | "))));
    }
    if record_id.trim().is_empty() {
        return Err(Error::InvalidInput("record_id is required".into()));
    }
    Ok(())
}

/// Append a visit unless the same record was visited within the last minute.
pub async fn record_visit(pool: &PgPool, req: RecordVisitRequest) -> Result<()> {
    check_target(&req.kind, &req.record_id)?;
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

/// Every visited record's frecency, highest first: each visit's
/// [`AGE_SCORE`], summed.
pub async fn frecency(pool: &PgPool) -> Result<Vec<Frecency>> {
    sqlx::query_as::<_, Frecency>(&format!(
        "SELECT kind, record_id, SUM({AGE_SCORE})::bigint AS score \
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

#[derive(Debug, Clone, Deserialize)]
pub struct RecordPickRequest {
    pub query: String,
    pub kind: String,
    pub record_id: String,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Pick {
    pub query: String,
    pub kind: String,
    pub record_id: String,
    pub score: i64,
}

/// The typed text as a pick keeps it: trimmed, lowercased, inner spaces
/// collapsed. None when nothing is left or it is too long to be a name.
fn pick_query(raw: &str) -> Option<String> {
    let q = raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    (!q.is_empty() && q.chars().count() <= PICK_QUERY_MAX).then_some(q)
}

/// Append a pick unless the same text and choice were picked within the last
/// minute. Text that is empty or longer than [`PICK_QUERY_MAX`] is skipped,
/// not refused, so ⌘K can report every choice without checking.
pub async fn record_pick(pool: &PgPool, req: RecordPickRequest) -> Result<()> {
    check_target(&req.kind, &req.record_id)?;
    let Some(query) = pick_query(&req.query) else { return Ok(()) };
    sqlx::query(&format!(
        "INSERT INTO app_search_picks (query, kind, record_id) \
         SELECT $1, $2, $3 \
         WHERE NOT EXISTS ( \
             SELECT 1 FROM app_search_picks \
             WHERE query = $1 AND kind = $2 AND record_id = $3 \
               AND occurred_at > now() - interval '{DEDUPE_WINDOW}')"
    ))
    .bind(&query)
    .bind(&req.kind)
    .bind(&req.record_id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to record pick: {e}")))?;
    Ok(())
}

/// Every typed text and choice, scored like frecency, highest first. ⌘K loads
/// these once a minute and matches them on the device as you type.
pub async fn picks(pool: &PgPool) -> Result<Vec<Pick>> {
    sqlx::query_as::<_, Pick>(&format!(
        "SELECT query, kind, record_id, SUM({AGE_SCORE})::bigint AS score \
         FROM app_search_picks \
         WHERE occurred_at > now() - make_interval(days => {VISIT_RETENTION_DAYS}) \
         GROUP BY query, kind, record_id \
         ORDER BY score DESC, MAX(occurred_at) DESC \
         LIMIT 2000"
    ))
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read picks: {e}")))
}

/// Prune visits and picks past the retention window. The sweeper's tick.
pub async fn prune(pool: &PgPool) -> Result<u64> {
    let mut n = 0;
    for table in ["app_visits", "app_search_picks"] {
        n += sqlx::query(&format!(
            "DELETE FROM {table} \
             WHERE occurred_at < now() - make_interval(days => {VISIT_RETENTION_DAYS})"
        ))
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to prune {table}: {e}")))?
        .rows_affected();
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A visit is kept under its kind, and an unknown kind is refused.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_visit_is_kept_under_its_kind(pool: PgPool) {
        record_visit(&pool, RecordVisitRequest { kind: "skill".into(), record_id: "tea-log".into() }).await.unwrap();
        let kind: String = sqlx::query_scalar("SELECT kind FROM app_visits").fetch_one(&pool).await.unwrap();
        assert_eq!(kind, "skill");
        assert!(record_visit(&pool, RecordVisitRequest { kind: "folder".into(), record_id: "x".into() }).await.is_err());
    }

    /// Every kind ⌘K finds is scored, but Recent gets only the kinds it lists.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn recent_lists_only_its_kinds(pool: PgPool) {
        record_visit(&pool, RecordVisitRequest { kind: "person".into(), record_id: "person_nick".into() }).await.unwrap();
        record_visit(&pool, RecordVisitRequest { kind: "page".into(), record_id: "pg1".into() }).await.unwrap();
        let scored: Vec<String> = frecency(&pool).await.unwrap().into_iter().map(|f| f.kind).collect();
        assert_eq!(scored.len(), 2);
        assert!(scored.contains(&"person".to_string()));
        let recent: Vec<String> = recent(&pool).await.unwrap().into_iter().map(|r| r.kind).collect();
        assert_eq!(recent, vec!["page".to_string()]);
    }

    fn pick(query: &str, kind: &str, id: &str) -> RecordPickRequest {
        RecordPickRequest { query: query.into(), kind: kind.into(), record_id: id.into() }
    }

    /// A pick keeps the typed text normalized, counts once a minute, and skips
    /// text that is empty or too long to be a name.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_pick_is_kept_by_its_text(pool: PgPool) {
        record_pick(&pool, pick("  Ma ", "person", "person_maya")).await.unwrap();
        record_pick(&pool, pick("ma", "person", "person_maya")).await.unwrap();
        record_pick(&pool, pick("", "person", "person_maya")).await.unwrap();
        record_pick(&pool, pick(&"x".repeat(65), "person", "person_maya")).await.unwrap();
        assert!(record_pick(&pool, pick("ma", "folder", "x")).await.is_err());
        let all = picks(&pool).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].query.as_str(), all[0].score), ("ma", 100));
    }
}
