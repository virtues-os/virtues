//! Runs of browsing as `/browsing/<id>` shows them: the pages in order, when,
//! the most visited sites, and the projects holding it. Cut by
//! `sessionize::browsing`; no model reads them. See
//! `agents/plan/sessions-plan.md`, slice 8.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::{PgPool, Row};

use crate::api::conversations::{fixed_label, in_projects, InProject, Neighbor};
use crate::error::{Error, Result};
use crate::sessionize::browsing::RECORD_TYPE;
use crate::sessionize::messages::zone_at;

/// The longest title you can give a run, in characters.
const TITLE_MAX: usize = 120;

#[derive(Debug, Serialize)]
pub struct Page {
    pub id: String,
    pub at: DateTime<Utc>,
    pub url: Option<String>,
    pub site: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Browsing {
    pub id: String,
    /// Your title, or "Browsing, Tuesday evening".
    pub label: String,
    pub title: Option<String>,
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    pub timezone: String,
    pub day: NaiveDate,
    pub is_open: bool,
    /// The most visited sites, most first.
    pub sites: Vec<String>,
    pub pages: Vec<Page>,
    pub earlier: Option<Neighbor>,
    pub later: Option<Neighbor>,
    #[serde(rename = "threads")]
    pub projects: Vec<InProject>,
}

/// What a run is called while you have not named it.
async fn label(pool: &PgPool, title: Option<&str>, at: DateTime<Utc>) -> Result<String> {
    Ok(match title {
        Some(t) => t.to_string(),
        None => format!("Browsing, {}", fixed_label(&at.with_timezone(&zone_at(pool, at).await?))),
    })
}

/// The id a run has now: `id`, or where a merge sent it.
async fn resolve<'e>(db: impl sqlx::PgExecutor<'e>, id: &str) -> Result<String> {
    let found: Option<String> = sqlx::query_scalar(
        "SELECT id FROM data_browsing_session WHERE id = $1 \
         UNION ALL \
         SELECT r.to_id FROM wiki_session_redirects r JOIN data_browsing_session s ON s.id = r.to_id \
         WHERE r.from_record_type = $2 AND r.from_id = $1 LIMIT 1",
    )
    .bind(id)
    .bind(RECORD_TYPE)
    .fetch_optional(db)
    .await?;
    found.ok_or_else(|| Error::NotFound("That browsing isn't on your server. Its pages may have been deleted.".into()))
}

async fn neighbor(pool: &PgPool, started_at: DateTime<Utc>, earlier: bool) -> Result<Option<Neighbor>> {
    let sql = if earlier {
        "SELECT id, title, started_at FROM data_browsing_session WHERE started_at < $1 ORDER BY started_at DESC LIMIT 1"
    } else {
        "SELECT id, title, started_at FROM data_browsing_session WHERE started_at > $1 ORDER BY started_at LIMIT 1"
    };
    let Some(r) = sqlx::query(sql).bind(started_at).fetch_optional(pool).await? else { return Ok(None) };
    let at: DateTime<Utc> = r.try_get("started_at")?;
    let title: Option<String> = r.try_get("title")?;
    Ok(Some(Neighbor { id: r.try_get("id")?, label: label(pool, title.as_deref(), at).await?, started_at: at }))
}

/// The lock a re-cut of browsing takes, so a write here lands before the
/// re-cut reads the runs or after it writes the new ones. One lock covers all
/// browsing, and a re-cut of a long stretch can hold it for a while, so a
/// page never waits long for it (`carry::Wait`). Returns the id the run has
/// now, and whether the lock is held. The id is looked up again after the
/// lock, since a re-cut that finished while this waited may have merged it.
async fn hold(tx: &mut sqlx::PgConnection, id: &str, wait: crate::sessionize::carry::Wait) -> Result<(String, bool)> {
    if !crate::sessionize::carry::lock_for_page(&mut *tx, RECORD_TYPE, "all", wait).await? {
        return Ok((id.to_string(), false));
    }
    Ok((resolve(&mut *tx, id).await?, true))
}

/// One run, whole. Opening it marks it opened, unless a re-cut holds the
/// runs; the next open sets the mark.
pub async fn get_browsing(pool: &PgPool, id: &str) -> Result<Browsing> {
    let mut tx = pool.begin().await?;
    let (held_id, held) = hold(&mut tx, id, crate::sessionize::carry::Wait::Not).await?;
    let id = if held {
        sqlx::query("UPDATE data_browsing_session SET opened_at = COALESCE(opened_at, now()) WHERE id = $1")
            .bind(&held_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        held_id
    } else {
        drop(tx);
        resolve(pool, id).await?
    };
    let row = sqlx::query("SELECT started_at, ended_at, title, is_open, domains FROM data_browsing_session WHERE id = $1")
    .bind(&id)
    .fetch_one(pool)
    .await?;
    let started_at: DateTime<Utc> = row.try_get("started_at")?;
    let ended_at: DateTime<Utc> = row.try_get("ended_at")?;
    let title: Option<String> = row.try_get("title")?;
    let tz = zone_at(pool, started_at).await?;

    let mut pages = Vec::new();
    for r in sqlx::query(
        "SELECT id, occurred_at, url, domain, page_title FROM data_activity_web_browsing \
         WHERE deleted_at_source IS NULL AND occurred_at >= $1 AND occurred_at <= $2 ORDER BY occurred_at, id",
    )
    .bind(started_at)
    .bind(ended_at)
    .fetch_all(pool)
    .await?
    {
        pages.push(Page {
            id: r.try_get("id")?,
            at: r.try_get("occurred_at")?,
            url: r.try_get("url")?,
            site: r.try_get::<Option<String>, _>("domain")?.map(|d| d.trim_start_matches("www.").to_string()),
            title: r.try_get("page_title")?,
        });
    }

    Ok(Browsing {
        label: label(pool, title.as_deref(), started_at).await?,
        title,
        started_at,
        ended_at,
        timezone: tz.name().to_string(),
        day: started_at.with_timezone(&tz).date_naive(),
        is_open: row.try_get("is_open")?,
        sites: row.try_get("domains")?,
        pages,
        earlier: neighbor(pool, started_at, true).await?,
        later: neighbor(pool, started_at, false).await?,
        projects: in_projects(pool, &format!("/browsing/{id}")).await?,
        id,
    })
}

/// Name a run, or with `None` give it back to its label.
pub async fn rename(pool: &PgPool, id: &str, title: Option<&str>) -> Result<Browsing> {
    let title = title.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty());
    if title.as_ref().is_some_and(|t| t.chars().count() > TITLE_MAX) {
        return Err(Error::InvalidInput(format!("A title can be up to {TITLE_MAX} characters.")));
    }
    let mut tx = pool.begin().await?;
    let (id, held) = hold(&mut tx, id, crate::sessionize::carry::Wait::Briefly).await?;
    if !held {
        return Err(Error::InvalidInput(
            "Your server is regrouping your browsing right now. Try renaming it again in a moment.".into(),
        ));
    }
    sqlx::query("UPDATE data_browsing_session SET title = $2, is_title_yours = $3 WHERE id = $1")
        .bind(&id)
        .bind(&title)
        .bind(title.is_some())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    get_browsing(pool, &id).await
}

/// What each of these runs is called. An id a merge sent elsewhere is named
/// by where it went.
pub async fn labels(pool: &PgPool, ids: &[String]) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query(
        "SELECT asked.id, s.title, s.started_at FROM unnest($1::text[]) AS asked(id) \
         LEFT JOIN wiki_session_redirects r ON r.from_record_type = $2 AND r.from_id = asked.id \
         JOIN data_browsing_session s ON s.id = COALESCE(r.to_id, asked.id)",
    )
    .bind(ids)
    .bind(RECORD_TYPE)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let title: Option<String> = r.try_get("title")?;
        out.push((r.try_get("id")?, label(pool, title.as_deref(), r.try_get("started_at")?).await?));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_run_opens_with_its_pages_and_takes_your_title(pool: PgPool) {
        for (id, at, title) in [("p1", "2026-03-03T19:00:00Z", "Front page"), ("p2", "2026-03-03T19:04:00Z", "A long read")] {
            sqlx::query(
                "INSERT INTO data_activity_web_browsing (id, url, domain, page_title, occurred_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, 'https://www.example.org/' || $1, 'www.example.org', $2, $3::timestamptz, 'test:' || $1, 'test', 'mac')",
            )
            .bind(id)
            .bind(title)
            .bind(at)
            .execute(&pool)
            .await
            .unwrap();
        }
        crate::sessionize::browsing::rebuild(&pool, None).await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM data_browsing_session").fetch_one(&pool).await.unwrap();

        let b = get_browsing(&pool, &id).await.unwrap();
        assert_eq!(b.label, "Browsing, Tuesday evening");
        assert_eq!(b.sites, vec!["example.org"]);
        assert_eq!(b.pages.iter().map(|p| p.title.as_deref().unwrap()).collect::<Vec<_>>(), vec!["Front page", "A long read"]);
        assert_eq!(labels(&pool, &[id.clone()]).await.unwrap(), vec![(id.clone(), "Browsing, Tuesday evening".to_string())]);

        assert_eq!(rename(&pool, &id, Some("Reading about flats")).await.unwrap().label, "Reading about flats");
        assert_eq!(rename(&pool, &id, None).await.unwrap().label, "Browsing, Tuesday evening");
    }
}
