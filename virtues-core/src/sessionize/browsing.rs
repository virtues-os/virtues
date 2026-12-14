//! Browsing: page visits → runs of browsing, written to `data_browsing_session`.
//!
//! A page visit is one row with no length. A person thinks in stretches: "what
//! I was reading on Tuesday evening". This cuts the visits into runs. A run
//! ends where no page was opened for the browsing gap ([`gap`]: 30 minutes,
//! `VIRTUES_BROWSING_GAP_MINUTES` to change it while it is measured), or where
//! another app held your attention for [`AWAY`] between two pages (the Mac's
//! app sessions). See `agents/plan/sessions-plan.md`, slice 8 (the project
//! owner, 2026-11-30: "30 min, then measure").
//!
//! No model reads browsing (the project owner, 2026-11-30: "No model"). A run
//! is named by its time and its most visited sites, and is searchable on the
//! server by its page titles. Ids are minted once and carried by overlap
//! (`super::carry`), so a link or a project item to a run survives a re-cut.


use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};

use super::carry::{carry, mint, overlaps};
use crate::error::Result;

/// The record type name of a run of browsing.
pub const RECORD_TYPE: &str = "browsing_session";

/// The browsing gap while nothing has measured a better one.
pub const DEFAULT_GAP: Duration = Duration::minutes(30);

/// Another app in front this long between two pages ends the run. A shorter
/// detour stays inside it: at five minutes, real browsing came out as runs a
/// few minutes long, one for every look at another window.
pub const AWAY: Duration = Duration::minutes(15);

/// How far before the earliest change a re-cut reaches, so a run that the
/// change touches is cut again whole.
const RECUT_SLACK: Duration = Duration::hours(6);

/// The most page lines one run's text keeps.
const CONTENT_LINES: usize = 300;

/// The most sites a run is named by.
const TOP_SITES: usize = 3;

/// The browsers' app ids: time in one of them is browsing, not time away.
const BROWSERS: &[&str] = &[
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    "com.google.Chrome",
    "com.google.Chrome.canary",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "org.mozilla.firefox",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.operasoftware.Opera",
    "com.vivaldi.Vivaldi",
    "com.kagi.kagimacOS",
];

/// This server's browsing gap.
pub fn gap() -> Duration {
    std::env::var("VIRTUES_BROWSING_GAP_MINUTES")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|m| *m > 0)
        .map(Duration::minutes)
        .unwrap_or(DEFAULT_GAP)
}

/// One page visit.
#[derive(Debug, Clone)]
pub struct Visit {
    pub id: String,
    pub at: DateTime<Utc>,
    pub domain: Option<String>,
    pub title: Option<String>,
    pub provider: String,
}

/// Why a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// No page for the browsing gap.
    Gap,
    /// Another app held your attention.
    App,
}

impl End {
    fn as_str(self) -> &'static str {
        match self {
            End::Gap => "gap",
            End::App => "app",
        }
    }
}

/// The spans other apps had focus, merged where they overlap, so they are
/// sorted by start and by end alike.
fn merge(away: &[(DateTime<Utc>, DateTime<Utc>)]) -> Vec<(DateTime<Utc>, DateTime<Utc>)> {
    let mut spans: Vec<_> = away.iter().copied().filter(|(s, e)| e > s).collect();
    spans.sort();
    let mut out: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::with_capacity(spans.len());
    for (s, e) in spans {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

/// How long other apps were in front between `a` and `b`. `merged` comes
/// from [`merge`], so the first span that could overlap is found by binary
/// search and only the spans that do are read.
fn away_between(merged: &[(DateTime<Utc>, DateTime<Utc>)], a: DateTime<Utc>, b: DateTime<Utc>) -> Duration {
    let from = merged.partition_point(|(_, e)| *e <= a);
    merged[from..]
        .iter()
        .take_while(|(s, _)| *s < b)
        .map(|(s, e)| (*e).min(b) - (*s).max(a))
        .fold(Duration::zero(), |sum, d| sum + d)
}

/// Cut time-ordered visits into runs, each with why the next one started
/// (None for the last).
pub fn cut(visits: &[Visit], away: &[(DateTime<Utc>, DateTime<Utc>)], gap: Duration) -> Vec<(std::ops::Range<usize>, Option<End>)> {
    let mut out = Vec::new();
    if visits.is_empty() {
        return out;
    }
    let away = merge(away);
    let mut start = 0;
    for i in 1..visits.len() {
        let (a, b) = (visits[i - 1].at, visits[i].at);
        let end = if b - a > gap {
            Some(End::Gap)
        } else if away_between(&away, a, b) >= AWAY {
            Some(End::App)
        } else {
            None
        };
        if let Some(end) = end {
            out.push((start..i, Some(end)));
            start = i;
        }
    }
    out.push((start..visits.len(), None));
    out
}

/// A run's most visited sites, most first, ties to the one seen first.
pub fn top_sites(visits: &[Visit]) -> Vec<String> {
    let mut counts: Vec<(String, usize, usize)> = Vec::new();
    for (i, v) in visits.iter().enumerate() {
        let Some(d) = v.domain.as_deref().map(|d| d.trim_start_matches("www.")).filter(|d| !d.is_empty()) else { continue };
        match counts.iter_mut().find(|(name, _, _)| name == d) {
            Some(c) => c.1 += 1,
            None => counts.push((d.to_string(), 1, i)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    counts.into_iter().take(TOP_SITES).map(|c| c.0).collect()
}

/// A run's text for search: one line per page, "title (site)", a page opened
/// again right after itself once.
pub fn content(visits: &[Visit]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for v in visits {
        let site = v.domain.as_deref().map(|d| d.trim_start_matches("www.")).filter(|d| !d.is_empty());
        let title = v.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
        let line = match (title, site) {
            (Some(t), Some(s)) => format!("{t} ({s})"),
            (Some(t), None) => t.to_string(),
            (None, Some(s)) => s.to_string(),
            (None, None) => continue,
        };
        if lines.last() != Some(&line) {
            lines.push(line);
        }
        if lines.len() >= CONTENT_LINES {
            break;
        }
    }
    lines.join("\n")
}

struct OldRun {
    id: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    member_count: i32,
    content: String,
    title: Option<String>,
    is_title_yours: bool,
    opened_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// Cut again every run from `from` on (everything when `None`).
pub async fn rebuild(pool: &PgPool, from: Option<DateTime<Utc>>) -> Result<usize> {
    // One re-cut at a time, and a rename or an opened mark lands before the
    // old runs are read or after the new ones are written.
    let mut tx = pool.begin().await?;
    super::carry::lock(&mut tx, RECORD_TYPE, "all").await?;
    let range_start: Option<DateTime<Utc>> = match from {
        None => None,
        Some(f) => {
            let reach = f - RECUT_SLACK;
            let earliest: Option<DateTime<Utc>> =
                sqlx::query_scalar("SELECT min(started_at) FROM data_browsing_session WHERE ended_at >= $1")
                    .bind(reach)
                    .fetch_one(&mut *tx)
                    .await?;
            Some(earliest.map_or(reach, |e| e.min(reach)))
        }
    };

    let mut visits = Vec::new();
    for r in sqlx::query(
        "SELECT id, occurred_at, domain, page_title, source_provider FROM data_activity_web_browsing \
         WHERE deleted_at_source IS NULL AND ($1::timestamptz IS NULL OR occurred_at >= $1) \
         ORDER BY occurred_at, id",
    )
    .bind(range_start)
    .fetch_all(&mut *tx)
    .await?
    {
        visits.push(Visit {
            id: r.try_get("id")?,
            at: r.try_get("occurred_at")?,
            domain: r.try_get("domain")?,
            title: r.try_get("page_title")?,
            provider: r.try_get("source_provider")?,
        });
    }
    let browsers: Vec<String> = BROWSERS.iter().map(|b| b.to_string()).collect();
    let away: Vec<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT started_at, COALESCE(ended_at, now()) FROM data_activity_app_session \
         WHERE deleted_at_source IS NULL AND NOT (COALESCE(app_bundle_id, '') = ANY($1)) \
           AND ($2::timestamptz IS NULL OR COALESCE(ended_at, now()) >= $2) \
         ORDER BY started_at",
    )
    .bind(&browsers)
    .bind(range_start)
    .fetch_all(&mut *tx)
    .await?;

    let mut old = Vec::new();
    for r in sqlx::query(
        "SELECT id, started_at, ended_at, member_count, content, title, is_title_yours, opened_at, created_at \
         FROM data_browsing_session WHERE ($1::timestamptz IS NULL OR started_at >= $1) ORDER BY started_at",
    )
    .bind(range_start)
    .fetch_all(&mut *tx)
    .await?
    {
        old.push(OldRun {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            member_count: r.try_get("member_count")?,
            content: r.try_get::<Option<String>, _>("content")?.unwrap_or_default(),
            title: r.try_get("title")?,
            is_title_yours: r.try_get("is_title_yours")?,
            opened_at: r.try_get("opened_at")?,
            created_at: r.try_get("created_at")?,
        });
    }
    let old_ids: Vec<String> = old.iter().map(|o| o.id.clone()).collect();
    let old_spans: Vec<_> = old.iter().map(|o| (o.started_at, o.ended_at)).collect();

    let gap = gap();
    let runs = cut(&visits, &away, gap);
    let times: Vec<DateTime<Utc>> = visits.iter().map(|v| v.at).collect();
    let pieces: Vec<std::ops::Range<usize>> = runs.iter().map(|(r, _)| r.clone()).collect();
    let shared = overlaps(&times, &pieces, &old_spans);
    let carried = carry(&shared);
    let now = Utc::now();

    sqlx::query("DELETE FROM data_browsing_session WHERE id = ANY($1)").bind(&old_ids).execute(&mut *tx).await?;
    let (mut kept_ids, mut lost_ids, mut new_ids) = (Vec::new(), Vec::new(), Vec::new());
    let mut written = 0;
    for (n, (range, end)) in runs.iter().enumerate() {
        let vs = &visits[range.clone()];
        let (first, last) = (&vs[0], &vs[vs.len() - 1]);
        let kept = carried[n].map(|o| &old[o]);
        let id = kept.map_or_else(|| mint("bsess", &first.at.to_rfc3339()), |o| o.id.clone());
        let text = content(vs);
        if kept.is_some() {
            kept_ids.push(id.clone());
            // A run that lost pages leaves search until it is embedded again
            // from the pages that are left. A run at the line cap is judged by
            // its count alone: a page added at its front pushes the last line
            // out of its text without losing anything.
            let capped = |t: &str| t.lines().count() >= CONTENT_LINES;
            if super::carry::lost_members(&shared[n], carried[n], |o| old[o].member_count)
                || kept.is_some_and(|o| !capped(&o.content) && !capped(&text) && super::carry::lost_words(&o.content, &text, false))
            {
                lost_ids.push(id.clone());
            }
        }
        let is_open = end.is_none() && now - last.at < gap;
        let closed_by = match end {
            Some(e) => Some(e.as_str()),
            None if !is_open => Some(End::Gap.as_str()),
            None => None,
        };
        // Only your own title is kept: nothing else writes one.
        let yours = kept.filter(|o| o.is_title_yours);
        sqlx::query(
            "INSERT INTO data_browsing_session \
               (id, started_at, ended_at, member_count, domains, content, title, is_title_yours, opened_at, \
                is_open, closed_by, source_provider, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, now())",
        )
        .bind(&id)
        .bind(first.at)
        .bind(last.at)
        .bind(vs.len() as i32)
        .bind(top_sites(vs))
        .bind(&text)
        .bind(yours.and_then(|o| o.title.clone()))
        .bind(yours.is_some())
        .bind(kept.and_then(|o| o.opened_at))
        .bind(is_open)
        .bind(closed_by)
        .bind(&first.provider)
        .bind(kept.map_or(now, |o| o.created_at))
        .execute(&mut *tx)
        .await?;
        new_ids.push(id);
        written += 1;
    }
    super::carry::settle(&mut tx, RECORD_TYPE, &old_ids, &kept_ids, &lost_ids, &new_ids, &shared).await?;
    tx.commit().await?;
    Ok(written)
}

/// Cut again what changed after `since`: new, edited or tombstoned visits,
/// app focus that changed, and the open run, which may now close. With
/// `since` None, a server with no runs is cut from the start, and one with
/// runs resumes from its newest write.
pub async fn run_pass(pool: &PgPool, since: Option<DateTime<Utc>>) -> Result<usize> {
    let since = match since {
        Some(s) => s,
        None => {
            let newest: Option<DateTime<Utc>> =
                sqlx::query_scalar("SELECT max(updated_at) FROM data_browsing_session").fetch_one(pool).await?;
            match newest {
                Some(t) => t - Duration::minutes(5),
                None => return rebuild(pool, None).await,
            }
        }
    };
    let changed: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT min(t) FROM ( \
           SELECT min(occurred_at) AS t FROM data_activity_web_browsing WHERE updated_at > $1 \
           UNION ALL SELECT min(started_at) FROM data_activity_app_session WHERE updated_at > $1 \
           UNION ALL SELECT min(started_at) FROM data_browsing_session WHERE is_open \
         ) c",
    )
    .bind(since)
    .fetch_one(pool)
    .await?;
    match changed {
        Some(from) => rebuild(pool, Some(from)).await,
        None => Ok(0),
    }
}

/// Cut again from the first run that holds fewer pages than it says: a page
/// deleted where no deletion re-cut it, or one whose re-cut failed. It reads
/// every run, so the `session-cut` skill runs it once a day; a deletion through
/// `api::deletions` re-cuts its runs at once.
pub async fn heal(pool: &PgPool) -> Result<usize> {
    let from: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT min(s.started_at) FROM data_browsing_session s \
         LEFT JOIN LATERAL (SELECT count(*) AS n FROM data_activity_web_browsing w \
                            WHERE w.deleted_at_source IS NULL \
                              AND w.occurred_at >= s.started_at AND w.occurred_at <= s.ended_at) c ON true \
         WHERE s.member_count <> c.n",
    )
    .fetch_one(pool)
    .await?;
    match from {
        Some(from) => rebuild(pool, Some(from)).await,
        None => Ok(0),
    }
}

/// Re-cut the runs a deletion of pages between `from` and `to` touched. When
/// it fails, those runs leave search and are opened, so the next pass cuts
/// them again.
pub async fn rebuild_span(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<()> {
    if let Err(e) = rebuild(pool, Some(from)).await {
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT id FROM data_browsing_session WHERE ended_at >= $1 AND started_at <= $2")
                .bind(from)
                .bind(to)
                .fetch_all(pool)
                .await?;
        super::carry::cut_again_later(pool, "data_browsing_session", RECORD_TYPE, &ids).await?;
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(min: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_772_560_800, 0).unwrap() + Duration::minutes(min)
    }

    fn visit(id: &str, min: i64, domain: &str, title: &str) -> Visit {
        Visit { id: id.into(), at: at(min), domain: Some(domain.into()), title: Some(title.into()), provider: "mac".into() }
    }

    #[test]
    fn a_long_gap_or_time_in_another_app_ends_a_run() {
        let vs = [
            visit("a", 0, "example.com", "One"),
            visit("b", 10, "example.com", "Two"),
            visit("c", 50, "example.org", "Three"),
            visit("d", 70, "example.org", "Four"),
        ];
        // Another app in front for 18 of the 20 minutes between c and d.
        let away = [(at(51), at(69))];
        let runs = cut(&vs, &away, DEFAULT_GAP);
        assert_eq!(runs, vec![(0..2, Some(End::Gap)), (2..3, Some(End::App)), (3..4, None)]);
        assert_eq!(cut(&vs, &[(at(51), at(59))], DEFAULT_GAP).len(), 2, "a short detour does not end it");
    }

    #[test]
    fn time_away_counts_overlapping_spans_once() {
        let merged = merge(&[(at(10), at(20)), (at(15), at(25)), (at(40), at(42))]);
        assert_eq!(merged, vec![(at(10), at(25)), (at(40), at(42))]);
        assert_eq!(away_between(&merged, at(12), at(41)), Duration::minutes(13) + Duration::minutes(1));
        assert_eq!(away_between(&merged, at(26), at(39)), Duration::zero());
    }

    #[test]
    fn a_run_is_named_by_its_most_visited_sites_and_reads_as_its_pages() {
        let vs = [
            visit("a", 0, "www.example.com", "Front page"),
            visit("b", 1, "example.org", "A long read"),
            visit("c", 2, "example.org", "A long read"),
            visit("d", 3, "example.org", "Another"),
            visit("e", 4, "example.net", "Weather"),
        ];
        assert_eq!(top_sites(&vs), vec!["example.org", "example.com", "example.net"]);
        assert_eq!(content(&vs), "Front page (example.com)\nA long read (example.org)\nAnother (example.org)\nWeather (example.net)");
    }

    async fn page(pool: &PgPool, id: &str, min: i64) {
        sqlx::query(
            "INSERT INTO data_activity_web_browsing (id, url, domain, page_title, occurred_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, 'https://example.org/' || $1, 'example.org', 'An invented page', $2, 'test:' || $1, 'test', 'mac')",
        )
        .bind(id)
        .bind(at(min))
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_deleted_behind_its_back_leaves_its_run_when_healed(pool: PgPool) {
        for (id, min) in [("a", 0), ("b", 5), ("c", 10)] {
            page(&pool, id, min).await;
        }
        rebuild(&pool, None).await.unwrap();
        sqlx::query("DELETE FROM data_activity_web_browsing WHERE id = 'b'").execute(&pool).await.unwrap();
        heal(&pool).await.unwrap();
        let count: i32 = sqlx::query_scalar("SELECT member_count FROM data_browsing_session").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 2);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn runs_keep_their_ids_and_your_title(pool: PgPool) {
        for (id, min) in [("a", 0), ("b", 5), ("c", 100)] {
            page(&pool, id, min).await;
        }
        rebuild(&pool, None).await.unwrap();
        let first: Vec<(String, i32, bool)> =
            sqlx::query_as("SELECT id, member_count, is_open FROM data_browsing_session ORDER BY started_at").fetch_all(&pool).await.unwrap();
        assert_eq!(first.iter().map(|r| r.1).collect::<Vec<_>>(), vec![2, 1]);
        assert!(!first[0].2 && !first[1].2, "both runs are long past, so closed");

        sqlx::query("UPDATE data_browsing_session SET title = 'Your title', is_title_yours = true WHERE id = $1")
            .bind(&first[0].0)
            .execute(&pool)
            .await
            .unwrap();
        page(&pool, "late", 7).await;
        rebuild(&pool, Some(at(7))).await.unwrap();
        let after: Vec<(String, i32, Option<String>)> =
            sqlx::query_as("SELECT id, member_count, title FROM data_browsing_session ORDER BY started_at").fetch_all(&pool).await.unwrap();
        assert_eq!(after[0], (first[0].0.clone(), 3, Some("Your title".into())));
        assert_eq!(after[1].0, first[1].0);
    }
}
