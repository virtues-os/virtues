//! The wiki maintainer's night: which articles are worth writing tonight.
//!
//! Once a night (agents/plan/wiki-maintainer-plan.md, section 3) the skill
//! gathers every article whose evidence moved since its last look, and every
//! project whose records moved, and shows them to the Lite slot one line
//! each: the kind, the title, the opening line and what moved. The judge's
//! picks wait in `app_wiki_queue`, at most [`NIGHT_CAP`] of them, and each run
//! of the night takes the top one. A candidate the judge leaves records its
//! look, so it comes back only when its evidence moves again.
//!
//! Nothing here writes prose. The writer is the skill's agent phase, which is
//! handed the queued subject with the judge's sentence as the reason it was
//! woken.

use std::collections::HashSet;
use std::future::Future;

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row};

use super::project_story;
use crate::error::{Error, Result};

/// The judge's system prompt.
pub const JUDGE_PROMPT: &str = include_str!("../../../prompts/wiki/judge.md");

/// The feature name the judge's model calls are counted under.
pub const FEATURE: &str = "wiki_judge";

/// At most this many articles are written in one night (owner, 2026-12-08).
/// Your requests do not count against it.
pub const NIGHT_CAP: usize = 10;

/// The slots of the night's cap that first articles get before revisions,
/// when the judge picked any.
pub const FIRST_SHARE: usize = 3;

/// The most lines one judge call reads. A longer night is judged in calls of
/// this many, and one more call ranks their picks into one queue.
const JUDGE_LINES: usize = 40;

/// The most lines of detail one candidate's digest shows.
const DIGEST_LINES: i64 = 8;

/// The longest a record's words run in a digest line.
const WORDS_MAX: usize = 160;

/// What recording a candidate's look stores, if the judge leaves it.
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Article { id: String, fingerprint: String },
    Project { fingerprint: String },
    /// A subject with no article, nominated by its bar or a trigger.
    /// `measure` is the bar's count, kept in `app_subject_looks`.
    Nominee { measure: i32 },
}

/// One article the judge is shown.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub subject_type: String,
    pub subject_id: String,
    pub title: String,
    /// The article's opening line as it stands. None when it has none yet.
    pub lede: Option<String>,
    /// What moved beneath it since it was last written, a few lines.
    pub digest: String,
    /// No article has been written for it yet.
    pub is_first: bool,
    pub look: Look,
}

/// One article the judge picked, and its sentence on what a write would
/// change. `index` is the candidate's place in the night's list.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub index: usize,
    pub why: String,
}

/// The top of the queue, as a run takes it.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Queued {
    pub subject_type: String,
    pub subject_id: String,
    pub is_first: bool,
    pub reason: String,
    /// A nominee's bar count, recorded as its look when it is handed over.
    pub look_measure: Option<i32>,
}

/// What one night's judging came to.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Judged {
    pub candidates: usize,
    pub picked: usize,
    pub queued: usize,
    /// Model calls made.
    pub calls: usize,
}

// ── Candidates ───────────────────────────────────────────────────────────────

/// Every article and project whose evidence moved since its last look.
///
/// An article is a candidate when its kind has a brief, its upkeep is on,
/// nobody edited it in the last six hours, nobody has asked for it (a request
/// is taken by its own path, not judged), and [`super::evidence_fingerprint`]
/// differs from the one stored. A project is a candidate when it is open, has
/// a record, its story is not switched off or being edited, and
/// [`project_story::fingerprint`] moved.
pub async fn candidates(pool: &PgPool) -> Result<Vec<Candidate>> {
    let kinds: Vec<&str> = crate::api::subjects::SUBJECTS
        .iter()
        .filter(|s| s.brief.is_some() && s.kind != "project")
        .map(|s| s.kind)
        .collect();
    let rows = sqlx::query(&format!(
        "SELECT a.id, a.subject_type, a.subject_id, a.page_id, a.machine_text, a.input_fingerprint, \
                a.last_written_at, coalesce(p.title, '') AS title, {lede} AS lede \
           FROM wiki_articles a JOIN app_pages p ON p.id = a.page_id \
          WHERE a.maintenance <> 'never' AND a.subject_type = ANY($1) \
            AND a.update_requested_at IS NULL AND p.deleted_at IS NULL \
            AND (a.last_human_edit_at IS NULL OR a.last_human_edit_at < now() - interval '6 hours') \
          ORDER BY a.subject_type, a.subject_id",
        lede = super::lede_sql("p.content")
    ))
    .bind(&kinds)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the articles for the night: {e}")))?;

    let mut out = Vec::new();
    for r in rows {
        let article = super::DueArticle {
            id: r.try_get("id")?,
            subject_type: r.try_get("subject_type")?,
            subject_id: r.try_get("subject_id")?,
            page_id: r.try_get("page_id")?,
            machine_text: r.try_get("machine_text")?,
            input_fingerprint: r.try_get("input_fingerprint")?,
        };
        let fingerprint = super::evidence_fingerprint(pool, &article).await?;
        if article.input_fingerprint.as_deref() == Some(fingerprint.as_str()) {
            continue;
        }
        let since: Option<DateTime<Utc>> = r.try_get("last_written_at")?;
        let is_first = article.machine_text.is_none();
        out.push(Candidate {
            digest: article_digest(pool, &article.subject_type, &article.subject_id, since).await?,
            subject_type: article.subject_type,
            subject_id: article.subject_id,
            title: r.try_get("title")?,
            // A page the record never wrote holds the owner's seeding text,
            // which is no article's opening line.
            lede: if is_first { None } else { r.try_get("lede")? },
            is_first,
            look: Look::Article { id: article.id, fingerprint },
        });
    }

    let projects: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT p.id, p.name, p.story_fingerprint FROM app_projects p \
          WHERE p.archived_at IS NULL AND p.deleted_at IS NULL \
            AND EXISTS (SELECT 1 FROM wiki_project_records r WHERE r.project_id = p.id) \
            AND NOT EXISTS (SELECT 1 FROM app_subject_looks l \
                             WHERE l.subject_type = 'project' AND l.subject_id = p.id AND l.removed_at IS NOT NULL) \
            AND NOT EXISTS (SELECT 1 FROM wiki_articles a \
                             WHERE a.subject_type = 'project' AND a.subject_id = p.id \
                               AND (a.maintenance = 'never' OR a.update_requested_at IS NOT NULL \
                                    OR a.last_human_edit_at > now() - interval '6 hours')) \
          ORDER BY p.id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the projects for the night: {e}")))?;
    for (id, name, seen) in projects {
        let fingerprint = project_story::fingerprint(pool, &id).await?;
        if seen.as_deref() == Some(fingerprint.as_str()) {
            continue;
        }
        let story = project_story::read(pool, &id).await?;
        out.push(Candidate {
            digest: project_digest(pool, &id, story.as_ref()).await?,
            subject_type: "project".into(),
            subject_id: id,
            title: name,
            lede: story.as_ref().and_then(|s| super::lede(&s.text)).map(str::to_string),
            is_first: story.is_none(),
            look: Look::Project { fingerprint },
        });
    }
    out.extend(nominees(pool).await?);
    Ok(out)
}

// ── Nominees ─────────────────────────────────────────────────────────────────

/// A person counts toward the bar on a day they sent you something, got
/// something from you, were at an event with you, or were talked about.
const PERSON_DAYS: i64 = 8;

/// A named place counts on a day you were there.
const PLACE_DAYS: i64 = 3;

/// A shop or merchant counts in a month you paid it.
const MERCHANT_MONTHS: i64 = 3;

/// A year counts its days written up.
const YEAR_DAYS: i64 = 20;

/// A burst: conversations about a subject from this many sources in a week...
const BURST_WEEK: i64 = 3;

/// ...after fewer than this many in the ninety days before it.
const BURST_BEFORE: i64 = 13;

/// A trip: a named place at least this far from home.
const AWAY_KM: f64 = 100.0;

/// A subject a trigger brings back is shown again only this long after its
/// last look.
const LOOK_AGAIN_DAYS: i64 = 7;

/// A new source's first import fills the record with years of rows at once.
/// No subject is nominated until each source has had a good run this long
/// ago, so the first nights judge a settled record.
const SETTLE_DAYS: i64 = 2;

/// A source that never runs well stops holding the nominees back this long
/// after it was added.
const SETTLE_GIVE_UP_DAYS: i64 = 14;

#[derive(sqlx::FromRow)]
struct NomineeRow {
    subject_type: String,
    subject_id: String,
    title: String,
    measure: i32,
    /// Distinct sources that talked about it in the last week, when that is a burst.
    burst: i32,
    /// Days of the last month it was part of a trip far from home.
    away: i32,
    /// What an organization is to you, when it is more than a shop.
    relationship: Option<String>,
}

/// Every subject with no article that clears its bar, or that a burst or a
/// trip brings up (agents/plan/wiki-maintainer-plan.md, section 4). You are
/// never one: neither the person row your profile points at, nor a row with
/// your profile's name, since a contact card or a sender can carry it too.
///
/// A subject the judge has looked at before comes back only when its count
/// has doubled since, or when a trigger fires and its last look is a week
/// old. A subject whose article you deleted never comes back. Nothing is
/// nominated while a source is still on its first import.
pub async fn nominees(pool: &PgPool) -> Result<Vec<Candidate>> {
    if !imports_settled(pool).await? {
        return Ok(Vec::new());
    }
    let rows: Vec<NomineeRow> = sqlx::query_as(
        r#"
        WITH home AS (
            SELECT pl.latitude AS lat, pl.longitude AS lon
              FROM app_user_profile u JOIN wiki_places pl ON pl.id = u.home_place_id
             WHERE pl.latitude IS NOT NULL AND pl.longitude IS NOT NULL
             LIMIT 1),
        counts AS (
            SELECT entity_type, entity_id,
                   count(DISTINCT occurred_at::date)
                       FILTER (WHERE role IN ('sender', 'recipient', 'attendee', 'about')) AS days,
                   count(DISTINCT occurred_at::date) AS any_days,
                   count(DISTINCT occurred_at::date)
                       FILTER (WHERE source_table = 'data_location_visit') AS visit_days,
                   count(DISTINCT date_trunc('month', occurred_at))
                       FILTER (WHERE role = 'merchant') AS months
              FROM wiki_refs
             WHERE occurred_at > now() - interval '12 months'
             GROUP BY 1, 2),
        burst AS (
            SELECT entity_type, entity_id,
                   count(DISTINCT source_id) FILTER (WHERE occurred_at > now() - interval '7 days') AS week
              FROM wiki_refs
             WHERE role = 'about' AND occurred_at > now() - interval '97 days'
             GROUP BY 1, 2
            HAVING count(DISTINCT source_id) FILTER (WHERE occurred_at > now() - interval '7 days') >= $5
               AND count(DISTINCT source_id) FILTER (WHERE occurred_at <= now() - interval '7 days') < $6),
        far AS (
            SELECT pl.id
              FROM wiki_places pl, home h
             WHERE pl.is_named AND pl.latitude IS NOT NULL AND pl.longitude IS NOT NULL
               AND 2 * 6371 * asin(sqrt(
                     power(sin(radians(pl.latitude - h.lat) / 2), 2)
                   + cos(radians(h.lat)) * cos(radians(pl.latitude))
                     * power(sin(radians(pl.longitude - h.lon) / 2), 2))) > $7),
        trip_days AS (
            SELECT DISTINCT r.entity_id AS place_id, r.occurred_at::date AS day
              FROM wiki_refs r JOIN far ON far.id = r.entity_id
             WHERE r.entity_type = 'place' AND r.source_table = 'data_location_visit'
               AND r.occurred_at > now() - interval '30 days'),
        away AS (
            SELECT 'place'::text AS entity_type, place_id AS entity_id, count(*) AS days
              FROM trip_days GROUP BY place_id
            UNION ALL
            SELECT 'person', r.entity_id, count(DISTINCT r.occurred_at::date)
              FROM wiki_refs r
             WHERE r.entity_type = 'person' AND r.role IN ('attendee', 'about')
               AND r.occurred_at::date IN (SELECT day FROM trip_days)
             GROUP BY r.entity_id),
        entities AS (
            SELECT 'person'::text AS subject_type, p.id AS subject_id, p.name AS title,
                   coalesce(c.days, 0) AS measure, NULL::text AS relationship,
                   coalesce(c.days, 0) >= $1 AS clears
              FROM wiki_people p LEFT JOIN counts c ON c.entity_type = 'person' AND c.entity_id = p.id
             WHERE NOT EXISTS (
                     SELECT 1 FROM app_user_profile u
                      WHERE u.self_person_id = p.id
                         OR lower(btrim(p.name)) IN (lower(btrim(u.full_name)), lower(btrim(u.preferred_name))))
            UNION ALL
            SELECT 'place', pl.id, pl.name, coalesce(c.visit_days, 0), NULL,
                   coalesce(c.visit_days, 0) >= $2
              FROM wiki_places pl LEFT JOIN counts c ON c.entity_type = 'place' AND c.entity_id = pl.id
             WHERE pl.is_named
            UNION ALL
            SELECT 'organization', o.id, o.name,
                   CASE WHEN o.relationship_type IS DISTINCT FROM 'vendor'
                        THEN coalesce(c.any_days, 0) ELSE coalesce(c.months, 0) END,
                   CASE WHEN o.relationship_type IS DISTINCT FROM 'vendor' THEN o.relationship_type END,
                   o.relationship_type IS DISTINCT FROM 'vendor' OR coalesce(c.months, 0) >= $3
              FROM wiki_orgs o LEFT JOIN counts c ON c.entity_type = 'organization' AND c.entity_id = o.id
            UNION ALL
            SELECT 'year', 'year_' || y.year, coalesce(NULLIF(btrim(wy.title), ''), y.year::text),
                   y.days, NULL, y.days >= $4
              FROM (SELECT EXTRACT(YEAR FROM date)::int AS year, count(*) AS days
                      FROM wiki_days WHERE narrated_at IS NOT NULL GROUP BY 1) y
              LEFT JOIN wiki_years wy ON wy.id = 'year_' || y.year),
        found AS (
            SELECT e.*, coalesce(b.week, 0) AS burst, coalesce(a.days, 0) AS away
              FROM entities e
              LEFT JOIN burst b ON b.entity_type = e.subject_type AND b.entity_id = e.subject_id
              LEFT JOIN away a ON a.entity_type = e.subject_type AND a.entity_id = e.subject_id
             WHERE btrim(coalesce(e.title, '')) <> '')
        SELECT f.subject_type, f.subject_id, btrim(f.title) AS title, f.measure::int AS measure,
               f.burst::int AS burst, f.away::int AS away, f.relationship
          FROM found f
          LEFT JOIN app_subject_looks l ON l.subject_type = f.subject_type AND l.subject_id = f.subject_id
         WHERE (f.clears OR f.burst > 0 OR f.away > 0)
           AND NOT EXISTS (SELECT 1 FROM wiki_articles a
                            WHERE a.subject_type = f.subject_type AND a.subject_id = f.subject_id)
           AND (l.subject_id IS NULL
                OR (l.removed_at IS NULL
                    AND ((f.clears AND f.measure >= greatest(2 * l.measure, l.measure + 1))
                         OR ((f.burst > 0 OR f.away > 0)
                             AND l.looked_at < now() - make_interval(days => $8)))))
         ORDER BY f.subject_type, f.measure DESC, f.subject_id
        "#,
    )
    .bind(PERSON_DAYS)
    .bind(PLACE_DAYS)
    .bind(MERCHANT_MONTHS)
    .bind(YEAR_DAYS)
    .bind(BURST_WEEK)
    .bind(BURST_BEFORE)
    .bind(AWAY_KM)
    .bind(LOOK_AGAIN_DAYS as i32)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read the subjects worth a first article: {e}")))?;

    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let mut lines = Vec::new();
        let m = r.measure;
        match (r.subject_type.as_str(), r.relationship.as_deref()) {
            ("person", _) => {
                lines.push(format!("- in your messages, calendar or conversations on {m} days of the last twelve months"))
            }
            ("place", _) => lines.push(format!("- you were there on {m} days of the last twelve months")),
            ("organization", Some(rel)) => {
                lines.push(format!("- it is your {rel}, seen on {m} days of the last twelve months"))
            }
            ("organization", None) => lines.push(format!("- you paid it in {m} different months of the last twelve")),
            _ => {}
        }
        if r.burst > 0 {
            lines.push(format!("- talked about in {} conversations this week, more than in the three months before", r.burst));
        }
        if r.away > 0 {
            lines.push(format!("- part of a trip far from home on {} days of the last month", r.away));
        }
        lines.push(article_digest(pool, &r.subject_type, &r.subject_id, None).await?);
        out.push(Candidate {
            subject_type: r.subject_type,
            subject_id: r.subject_id,
            title: r.title,
            lede: None,
            digest: lines.join("\n"),
            is_first: true,
            look: Look::Nominee { measure: m },
        });
    }
    Ok(out)
}

/// Whether every source is past its first import: each enabled source has a
/// good run that started [`SETTLE_DAYS`] ago, or was added long enough ago
/// that it no longer counts.
pub async fn imports_settled(pool: &PgPool) -> Result<bool> {
    sqlx::query_scalar(
        "SELECT NOT EXISTS ( \
             SELECT 1 FROM app_skills s \
              WHERE s.enabled AND s.archived_at IS NULL AND s.credential_id IS NOT NULL \
                AND s.created_at > now() - make_interval(days => $2) \
                AND NOT EXISTS (SELECT 1 FROM app_skill_runs r \
                                 WHERE r.skill_id = s.id AND r.status = 'success' \
                                   AND r.started_at < now() - make_interval(days => $1)))",
    )
    .bind(SETTLE_DAYS as i32)
    .bind(SETTLE_GIVE_UP_DAYS as i32)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read whether the sources have settled: {e}")))
}

/// Remember that the judge looked at a subject with no article, and its count
/// then. A removal stays.
pub async fn record_look(pool: &PgPool, subject_type: &str, subject_id: &str, measure: i32) -> Result<()> {
    sqlx::query(
        "INSERT INTO app_subject_looks (subject_type, subject_id, measure) VALUES ($1, $2, $3) \
         ON CONFLICT (subject_type, subject_id) DO UPDATE SET measure = EXCLUDED.measure, looked_at = now()",
    )
    .bind(subject_type)
    .bind(subject_id)
    .bind(measure)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to record the look at {subject_type} {subject_id}: {e}")))?;
    Ok(())
}

/// What moved beneath an article since `since`, its last edition. Each kind
/// rests on something different (`evidence_fingerprint`), so each is
/// described from that.
async fn article_digest(pool: &PgPool, kind: &str, id: &str, since: Option<DateTime<Utc>>) -> Result<String> {
    let written = since.is_some();
    // absent-ok: an article never written has seen nothing yet.
    let since = since.unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
    let mut lines: Vec<String> = Vec::new();
    match kind {
        "year" => {
            let year: i32 = id
                .strip_prefix("year_")
                .and_then(|y| y.parse().ok())
                .ok_or_else(|| Error::InvalidInput(format!("not a year id: {id}")))?;
            let total: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM wiki_days WHERE EXTRACT(YEAR FROM date) = $1 AND narrated_at > $2",
            )
            .bind(year)
            .bind(since)
            .fetch_one(pool)
            .await?;
            if total > 0 {
                lines.push(format!("{total} days newly written up. The latest:"));
                let days: Vec<(chrono::NaiveDate, Option<String>)> = sqlx::query_as(&format!(
                    "SELECT d.date, {lede} FROM wiki_days d LEFT JOIN wiki_day_prose dp ON dp.day_id = d.id \
                      WHERE EXTRACT(YEAR FROM d.date) = $1 AND d.narrated_at > $2 \
                      ORDER BY d.date DESC LIMIT $3",
                    lede = super::lede_sql("dp.prose")
                ))
                .bind(year)
                .bind(since)
                .bind(DIGEST_LINES)
                .fetch_all(pool)
                .await?;
                for (date, lede) in days.into_iter().rev() {
                    // absent-ok: a day written up with no prose yet has no opening line.
                    lines.push(format!("- {date}: {}", clip(lede.as_deref().unwrap_or("(no opening line)"))));
                }
            }
        }
        "chapter" => {
            let years: Vec<(i32, i64)> = sqlx::query_as(
                "SELECT EXTRACT(YEAR FROM d.date)::int, count(*) FROM wiki_days d \
                   JOIN wiki_chapters c ON c.id = $1 \
                  WHERE d.date >= c.started_at AND (c.ended_at IS NULL OR d.date < c.ended_at) \
                    AND d.narrated_at > $2 \
                  GROUP BY 1 ORDER BY 1",
            )
            .bind(id)
            .bind(since)
            .fetch_all(pool)
            .await?;
            for (year, n) in years {
                lines.push(format!("- {year}: {n} days newly written up"));
            }
        }
        _ => {
            let roles: Vec<(Option<String>, String, i64)> = sqlx::query_as(
                "SELECT role, source_table, count(*) FROM wiki_refs \
                  WHERE entity_id = $1 AND created_at > $2 GROUP BY 1, 2 ORDER BY 3 DESC LIMIT $3",
            )
            .bind(id)
            .bind(since)
            .bind(DIGEST_LINES)
            .fetch_all(pool)
            .await?;
            for (role, table, n) in roles {
                let what = table.trim_start_matches("data_").replace('_', " ");
                lines.push(match role.filter(|r| !r.is_empty()) {
                    Some(role) => format!("- {n} new {what} records, as {role}"),
                    None => format!("- {n} new {what} records"),
                });
            }
            let reasons: Vec<String> = sqlx::query_scalar(
                "SELECT reason FROM wiki_refs \
                  WHERE entity_id = $1 AND created_at > $2 AND role = 'about' AND reason IS NOT NULL \
                  ORDER BY occurred_at DESC NULLS LAST LIMIT $3",
            )
            .bind(id)
            .bind(since)
            .bind(DIGEST_LINES)
            .fetch_all(pool)
            .await?;
            for reason in reasons {
                lines.push(format!("- a conversation about it: {}", clip(&reason)));
            }
        }
    }

    let notes: Vec<String> = sqlx::query_scalar(
        "SELECT body FROM wiki_notes \
          WHERE subject_type = $1 AND subject_id = $2 AND resolution = 'accepted' AND resolved_at > $3 \
          ORDER BY resolved_at LIMIT $4",
    )
    .bind(kind)
    .bind(id)
    .bind(since)
    .bind(DIGEST_LINES)
    .fetch_all(pool)
    .await?;
    for note in notes {
        lines.push(format!("- a note the owner accepted: {}", clip(&note)));
    }

    // Fields you filled in before the first article are its material, not a change.
    if let Some(s) = crate::api::subjects::by_kind(kind).filter(|s| written && s.authored_fields) {
        let table = s.table.expect("a subject with authored fields has a table");
        let edited: Option<DateTime<Utc>> =
            sqlx::query_scalar::<_, Option<DateTime<Utc>>>(&format!("SELECT updated_at FROM {table} WHERE id = $1"))
                .bind(id)
                .fetch_optional(pool)
                .await?
                .flatten();
        if edited.is_some_and(|t| t > since) {
            lines.push("- the owner changed its own fields, such as its name or their sentence about it".into());
        }
    }

    if lines.is_empty() {
        lines.push("- something beneath it changed, with nothing new to show".into());
    }
    Ok(lines.join("\n"))
}

/// What moved in a project: on a first story, how many records it has and
/// the latest of them; on a revision, the records that came in since its
/// last look, one line each.
async fn project_digest(pool: &PgPool, id: &str, story: Option<&project_story::Story>) -> Result<String> {
    let Some((project, gathered)) = project_story::gather(pool, id).await? else {
        return Ok(String::new());
    };
    let mut lines = Vec::new();
    if let Some(goal) = project.goal.as_deref() {
        lines.push(format!("- goal: {}", clip(goal)));
    }
    let shown: Vec<project_story::StoryRecord> = match story {
        None => {
            lines.push(format!("- {} records filed. The latest:", gathered.len()));
            gathered.into_iter().map(|g| g.record).collect()
        }
        Some(story) => {
            let since = project_story::looked_since(pool, id, story).await?;
            let day = project_story::today(pool).await?;
            match project_story::revision_list(&story.text, gathered, since, day) {
                Some(list) => list.records.into_iter().skip(list.first_new).collect(),
                None => {
                    lines.push("- no new records; its goal or its list of records changed".into());
                    Vec::new()
                }
            }
        }
    };
    let skip = shown.len().saturating_sub(DIGEST_LINES as usize);
    for r in shown.into_iter().skip(skip) {
        let who = if r.who.trim().is_empty() { String::new() } else { format!(" · {}", r.who.trim()) };
        lines.push(format!("- {} · {}{who}: {}", r.date, r.kind, clip(&r.words)));
    }
    Ok(lines.join("\n"))
}

/// One line of words, cut at [`WORDS_MAX`] characters.
fn clip(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(WORDS_MAX) {
        Some((at, _)) => format!("{}…", &one[..at]),
        None => one,
    }
}

// ── The judge ────────────────────────────────────────────────────────────────

/// The judge's list: one numbered entry per candidate, from 1.
pub fn judge_lines(candidates: &[&Candidate]) -> String {
    let mut t = String::new();
    for (i, c) in candidates.iter().enumerate() {
        let first = if c.is_first { " · FIRST" } else { "" };
        t.push_str(&format!("{}. {} · {}{first}\n", i + 1, c.subject_type, c.title.trim()));
        match c.lede.as_deref().filter(|l| !l.trim().is_empty()) {
            Some(lede) => t.push_str(&format!("   Opening line: {}\n", clip(lede))),
            None => t.push_str("   Opening line: none yet\n"),
        }
        t.push_str("   What moved:\n");
        for line in c.digest.lines() {
            t.push_str(&format!("   {line}\n"));
        }
        t.push('\n');
    }
    t
}

/// The picks in a judge's reply, numbered from 1 over `lines` lines. A
/// number out of range or picked twice is dropped; a reply with no JSON
/// object is an error.
pub fn read_picks(reply: &str, lines: usize) -> Result<Vec<(usize, String)>> {
    #[derive(serde::Deserialize)]
    struct Reply {
        #[serde(default)]
        picks: Vec<Entry>,
    }
    #[derive(serde::Deserialize)]
    struct Entry {
        n: usize,
        #[serde(default)]
        why: String,
    }
    let (Some(open), Some(close)) = (reply.find('{'), reply.rfind('}')) else {
        return Err(Error::Other(format!("the judge's reply holds no JSON: {}", clip(reply))));
    };
    let parsed: Reply = serde_json::from_str(&reply[open..=close])
        .map_err(|e| Error::Other(format!("the judge's reply is not the JSON asked for: {e}")))?;
    let mut seen = HashSet::new();
    Ok(parsed
        .picks
        .into_iter()
        .filter(|p| (1..=lines).contains(&p.n) && seen.insert(p.n))
        .map(|p| (p.n, p.why.trim().to_string()))
        .collect())
}

/// Ask the judge about every candidate, in calls of [`JUDGE_LINES`], and
/// return its picks most worth writing first. When the night took more than
/// one call, one more call puts the picks of all of them in one order, since
/// orders from separate calls cannot be compared. `ask` sends a user prompt
/// under [`JUDGE_PROMPT`] and returns the reply.
pub async fn judge<F, Fut>(candidates: &[Candidate], mut ask: F) -> Result<(Vec<Pick>, usize)>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Result<String>>,
{
    let mut picks: Vec<Pick> = Vec::new();
    let mut calls = 0;
    let all: Vec<&Candidate> = candidates.iter().collect();
    let chunks: Vec<&[&Candidate]> = all.chunks(JUDGE_LINES).collect();
    for (k, chunk) in chunks.iter().enumerate() {
        let reply = ask(judge_lines(chunk)).await?;
        calls += 1;
        for (n, why) in read_picks(&reply, chunk.len())? {
            picks.push(Pick { index: k * JUDGE_LINES + n - 1, why });
        }
    }
    if chunks.len() > 1 && picks.len() > 1 {
        let picked: Vec<&Candidate> = picks.iter().map(|p| &candidates[p.index]).collect();
        let prompt = format!(
            "Every article below was already picked tonight, from several lists. Put them all \
             in one order, most worth writing first, and keep each one.\n\n{}",
            judge_lines(&picked)
        );
        let reply = ask(prompt).await?;
        calls += 1;
        let order = read_picks(&reply, picks.len())?;
        let mut ranked: Vec<Pick> = Vec::with_capacity(picks.len());
        let mut placed = HashSet::new();
        for (n, why) in order {
            let p = &picks[n - 1];
            placed.insert(n - 1);
            ranked.push(Pick { index: p.index, why: if why.is_empty() { p.why.clone() } else { why } });
        }
        // A pick the ranking left out keeps its place after the ranked ones.
        ranked.extend(picks.iter().enumerate().filter(|(i, _)| !placed.contains(i)).map(|(_, p)| p.clone()));
        picks = ranked;
    }
    Ok((picks, calls))
}

/// The picks the night's cap keeps, in the judge's order: up to
/// [`FIRST_SHARE`] first articles, then revisions, then more first articles
/// in any slots revisions leave, [`NIGHT_CAP`] in all.
pub fn fill_queue(picks: &[Pick], is_first: impl Fn(usize) -> bool) -> Vec<Pick> {
    let firsts: Vec<usize> = picks.iter().enumerate().filter(|(_, p)| is_first(p.index)).map(|(i, _)| i).collect();
    let revisions: Vec<usize> = picks.iter().enumerate().filter(|(_, p)| !is_first(p.index)).map(|(i, _)| i).collect();
    let mut kept: Vec<usize> = firsts.iter().take(FIRST_SHARE).copied().collect();
    kept.extend(revisions.iter().take(NIGHT_CAP - kept.len()));
    let room = NIGHT_CAP.saturating_sub(kept.len());
    kept.extend(firsts.iter().skip(FIRST_SHARE).take(room));
    kept.sort_unstable();
    kept.into_iter().map(|i| picks[i].clone()).collect()
}

/// Judge the night: gather the candidates, ask the judge, and replace the
/// queue with what the cap keeps. Every candidate the judge left records its
/// look. A pick the cap had no room for records nothing, so it is judged
/// again the next night.
pub async fn judge_night<F, Fut>(pool: &PgPool, ask: F) -> Result<Judged>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = Result<String>>,
{
    let candidates = candidates(pool).await?;
    let (picks, calls) = judge(&candidates, ask).await?;
    let kept = fill_queue(&picks, |i| candidates[i].is_first);

    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM app_wiki_queue").execute(&mut *tx).await?;
    for (rank, p) in kept.iter().enumerate() {
        let c = &candidates[p.index];
        sqlx::query(
            "INSERT INTO app_wiki_queue (subject_type, subject_id, is_first, reason, rank, look_measure) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&c.subject_type)
        .bind(&c.subject_id)
        .bind(c.is_first)
        .bind(&p.why)
        .bind(rank as i32)
        .bind(match c.look {
            Look::Nominee { measure } => Some(measure),
            _ => None,
        })
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    let picked: HashSet<usize> = picks.iter().map(|p| p.index).collect();
    for (i, c) in candidates.iter().enumerate() {
        if picked.contains(&i) {
            continue;
        }
        match &c.look {
            Look::Article { id, fingerprint } => super::record_pass(pool, id, fingerprint, None).await?,
            Look::Project { fingerprint } => project_story::mark_checked(pool, &c.subject_id, fingerprint).await?,
            Look::Nominee { measure } => record_look(pool, &c.subject_type, &c.subject_id, *measure).await?,
        }
    }
    Ok(Judged { candidates: candidates.len(), picked: picks.len(), queued: kept.len(), calls })
}

/// Ask the Lite slot, as the night's judge.
pub async fn ask_lite(pool: &PgPool, prompt: String) -> Result<String> {
    crate::virtues_api::completion::system_completion(
        pool,
        virtues_registry::models::ModelSlot::Lite,
        FEATURE,
        JUDGE_PROMPT,
        &prompt,
        crate::virtues_api::request::Thinking::Default,
        0.0,
    )
    .await
}

/// Take the top of the queue, removing it.
pub async fn take_queued(pool: &PgPool) -> Result<Option<Queued>> {
    Ok(sqlx::query_as::<_, Queued>(
        "DELETE FROM app_wiki_queue \
          WHERE (subject_type, subject_id) = ( \
                SELECT subject_type, subject_id FROM app_wiki_queue \
                 ORDER BY rank, judged_at LIMIT 1 FOR UPDATE SKIP LOCKED) \
          RETURNING subject_type, subject_id, is_first, reason, look_measure",
    )
    .fetch_optional(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(index: usize) -> Pick {
        Pick { index, why: format!("why {index}") }
    }

    #[test]
    fn a_reply_is_read_into_picks() {
        let reply = "Here you go:\n{\"picks\": [{\"n\": 2, \"why\": \"a new step\"}, {\"n\": 9}, {\"n\": 2}, {\"n\": 1, \"why\": \" moved \"}]}";
        assert_eq!(read_picks(reply, 3).unwrap(), vec![(2, "a new step".to_string()), (1, "moved".to_string())]);
        assert_eq!(read_picks("{\"picks\": []}", 3).unwrap(), vec![]);
        assert!(read_picks("I would pick the second one.", 3).is_err());
    }

    #[test]
    fn the_cap_keeps_three_first_articles_then_revisions() {
        // Fourteen picks: indexes 0..6 are first articles, 6..14 revisions.
        let picks: Vec<Pick> = (0..14).map(pick).collect();
        let kept: Vec<usize> = fill_queue(&picks, |i| i < 6).iter().map(|p| p.index).collect();
        assert_eq!(kept, vec![0, 1, 2, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn first_articles_take_the_slots_revisions_leave() {
        let picks: Vec<Pick> = (0..14).map(pick).collect();
        let kept: Vec<usize> = fill_queue(&picks, |i| i != 4).iter().map(|p| p.index).collect();
        assert_eq!(kept.len(), NIGHT_CAP);
        assert!(kept.contains(&4), "the one revision is kept");
        let all_first: Vec<usize> = fill_queue(&picks, |_| true).iter().map(|p| p.index).collect();
        assert_eq!(all_first, (0..10).collect::<Vec<_>>(), "a new server writes ten first articles");
    }

    fn candidate(kind: &str, id: &str, first: bool) -> Candidate {
        Candidate {
            subject_type: kind.into(),
            subject_id: id.into(),
            title: id.into(),
            lede: None,
            digest: "- 2 new message records".into(),
            is_first: first,
            look: Look::Project { fingerprint: String::new() },
        }
    }

    /// A long night is judged in calls of forty, and the picks of all of them
    /// are put in one order by one more call.
    #[tokio::test]
    async fn a_long_night_is_judged_in_parts_and_ranked_once() {
        let all: Vec<Candidate> = (0..85).map(|i| candidate("person", &format!("person_{i}"), false)).collect();
        let mut prompts: Vec<String> = Vec::new();
        let (picks, calls) = judge(&all, |prompt| {
            prompts.push(prompt.clone());
            async move {
                Ok(if prompt.starts_with("Every article below was already picked") {
                    // Rank the third pick first and leave out the second.
                    r#"{"picks": [{"n": 3, "why": "ranked"}, {"n": 1}]}"#.to_string()
                } else {
                    r#"{"picks": [{"n": 1, "why": "first of its part"}]}"#.to_string()
                })
            }
        })
        .await
        .unwrap();
        assert_eq!(calls, 4, "three parts and one ranking");
        assert_eq!(prompts[0].matches("\n   What moved:").count(), 40);
        assert_eq!(prompts[2].matches("\n   What moved:").count(), 5);
        let order: Vec<usize> = picks.iter().map(|p| p.index).collect();
        assert_eq!(order, vec![80, 0, 40], "the ranking's order, then what it left out");
        assert_eq!(picks[0].why, "ranked");
        assert_eq!(picks[1].why, "first of its part", "a ranking with no sentence keeps the first one");
    }

    #[tokio::test]
    async fn a_quiet_night_makes_no_call() {
        let (picks, calls) = judge(&[], |_| async { panic!("no call on a quiet night") }).await.unwrap();
        assert!(picks.is_empty());
        assert_eq!(calls, 0);
    }

    /// A project named `name` with one invented event filed in it. Returns its id.
    async fn project_with_a_record(pool: &PgPool, name: &str) -> String {
        use crate::api::{project_records, projects};
        let p = projects::create_project(
            pool,
            projects::CreateProjectRequest { name: name.into(), icon: None, accent_color: None, main_subject_url: None, goal: None },
        )
        .await
        .unwrap();
        let ev = format!("ev_{}", p.id);
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, 'Kickoff with Lakeside', '2027-02-12T17:30:00Z', '2027-02-12T18:30:00Z', $1, 'stream_calendar', 'google')",
        )
        .bind(&ev)
        .execute(pool)
        .await
        .unwrap();
        project_records::file_by_model(pool, &p.id, &format!("/record/calendar_event/{ev}"), "The kickoff.").await.unwrap();
        p.id
    }

    /// The judge's picks are queued in its order, and what it left records
    /// its look, so it is not judged again until it moves.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_night_queues_the_picks_and_records_the_rest(pool: PgPool) {
        let kept = project_with_a_record(&pool, "Kept").await;
        project_with_a_record(&pool, "Left").await;

        let judged = judge_night(&pool, |prompt| async move {
            let n = prompt.lines().find(|l| l.ends_with("· Kept · FIRST")).and_then(|l| l.split('.').next()).unwrap().to_string();
            Ok(format!(r#"{{"picks": [{{"n": {n}, "why": "the kickoff happened"}}]}}"#))
        })
        .await
        .unwrap();
        assert_eq!(judged, Judged { candidates: 2, picked: 1, queued: 1, calls: 1 });

        let top = take_queued(&pool).await.unwrap().unwrap();
        assert_eq!(top.subject_id, kept);
        assert!(top.is_first);
        assert_eq!(top.reason, "the kickoff happened");
        assert!(take_queued(&pool).await.unwrap().is_none());

        let again = judge_night(&pool, |_| async { Ok(r#"{"picks": []}"#.to_string()) }).await.unwrap();
        assert_eq!(again.candidates, 1, "the project the judge left is not judged again");
    }

    /// `days` refs to a subject, one a day going back from `from_days_ago`.
    async fn refs(pool: &PgPool, kind: &str, id: &str, table: &str, role: &str, from_days_ago: i64, days: i64) {
        for d in 0..days {
            sqlx::query(
                "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at) \
                 VALUES ($1, $2, $3, $4, $1, NULLIF($5, ''), now() - make_interval(days => $6))",
            )
            .bind(format!("ref_{id}_{role}_{}", from_days_ago + d))
            .bind(kind)
            .bind(id)
            .bind(table)
            .bind(role)
            .bind((from_days_ago + d) as i32)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    async fn nominated(pool: &PgPool) -> Vec<String> {
        let mut ids: Vec<String> = nominees(pool).await.unwrap().into_iter().map(|c| c.subject_id).collect();
        ids.sort();
        ids
    }

    async fn exec(pool: &PgPool, sql: &str) {
        sqlx::query(sql).execute(pool).await.unwrap();
    }

    /// Each kind is nominated by its own bar, and a subject below it is not.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn each_kind_is_nominated_by_its_bar(pool: PgPool) {
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick'), ('person_david', 'David Okafor'), ('person_blank', ' '), \
                     ('person_me', 'Nora Quill'), ('person_me_too', 'nora quill ')").await;
        exec(&pool, "UPDATE app_user_profile SET self_person_id = 'person_me', full_name = 'Nora Quill'").await;
        refs(&pool, "person", "person_me", "data_communication_email", "sender", 1, 30).await;
        refs(&pool, "person", "person_me_too", "data_communication_email", "sender", 1, 30).await;
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 1, 8).await;
        refs(&pool, "person", "person_david", "data_communication_email", "sender", 1, 7).await;
        refs(&pool, "person", "person_blank", "data_communication_email", "sender", 1, 30).await;
        exec(&pool, "INSERT INTO wiki_places (id, name, is_named) VALUES ('place_lake', 'Lakeside', true), ('place_cafe', 'Cafe', true), ('place_raw', 'A stop', false)").await;
        refs(&pool, "place", "place_lake", "data_location_visit", "", 1, 3).await;
        refs(&pool, "place", "place_cafe", "data_location_visit", "", 1, 2).await;
        refs(&pool, "place", "place_raw", "data_location_visit", "", 1, 30).await;
        exec(&pool, "INSERT INTO wiki_orgs (id, name, relationship_type) VALUES ('org_bakery', 'Bakery', 'vendor'), ('org_kiosk', 'Kiosk', 'vendor'), ('org_lab', 'The Lab', 'employer')").await;
        refs(&pool, "organization", "org_bakery", "data_financial_transaction", "merchant", 1, 1).await;
        refs(&pool, "organization", "org_bakery", "data_financial_transaction", "merchant", 40, 1).await;
        refs(&pool, "organization", "org_bakery", "data_financial_transaction", "merchant", 80, 1).await;
        refs(&pool, "organization", "org_kiosk", "data_financial_transaction", "merchant", 1, 20).await;
        for (year, days) in [(2027, 20), (2028, 19)] {
            for d in 0..days {
                sqlx::query("INSERT INTO wiki_days (id, date, narrated_at) VALUES ($1, $2, now())")
                    .bind(format!("day_{year}_{d}"))
                    .bind(chrono::NaiveDate::from_ymd_opt(year, 1, 1).unwrap() + chrono::Duration::days(d))
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        }

        assert_eq!(nominated(&pool).await, ["org_bakery", "org_lab", "person_nick", "place_lake", "year_2027"]);
        let all = nominees(&pool).await.unwrap();
        let nick = all.iter().find(|c| c.subject_id == "person_nick").unwrap();
        assert_eq!((nick.title.as_str(), nick.is_first, &nick.look), ("Nick", true, &Look::Nominee { measure: 8 }));
        assert!(nick.digest.contains("on 8 days of the last twelve months"), "{}", nick.digest);

        // A subject with an article is a revision's business, not a nominee.
        crate::api::wiki_articles::create_article(&pool, "person", "person_nick", "Nick", "Nick is a friend.").await.unwrap();
        assert!(!nominated(&pool).await.contains(&"person_nick".to_string()));
    }

    /// A subject the judge left comes back only when its count doubles.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_subject_left_comes_back_when_its_count_doubles(pool: PgPool) {
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')").await;
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 1, 8).await;
        judge_night(&pool, |_| async { Ok(r#"{"picks": []}"#.to_string()) }).await.unwrap();
        assert!(nominated(&pool).await.is_empty(), "the look is recorded");

        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 9, 7).await;
        assert!(nominated(&pool).await.is_empty(), "15 days is not double 8");
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 16, 1).await;
        assert_eq!(nominated(&pool).await, ["person_nick"]);
    }

    /// A burst of conversations brings up a subject below its bar, and brings
    /// a subject the judge left back after a week.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_burst_brings_a_subject_up_and_back_after_a_week(pool: PgPool) {
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick'), ('person_david', 'David Okafor')").await;
        refs(&pool, "person", "person_nick", "data_message_session", "about", 1, 3).await;
        // David is talked about all the time, so three this week is no burst.
        refs(&pool, "person", "person_david", "data_message_session", "about", 1, 2).await;
        refs(&pool, "person", "person_david", "data_message_session", "about", 10, 13).await;
        let all = nominees(&pool).await.unwrap();
        assert_eq!(all.iter().map(|c| c.subject_id.as_str()).collect::<Vec<_>>(), ["person_david", "person_nick"]);
        // David clears the person bar on his own; only Nick is a burst.
        let nick = all.iter().find(|c| c.subject_id == "person_nick").unwrap();
        assert!(nick.digest.contains("talked about in 3 conversations this week"), "{}", nick.digest);
        assert!(!all[0].digest.contains("this week"), "{}", all[0].digest);

        record_look(&pool, "person", "person_nick", 3).await.unwrap();
        record_look(&pool, "person", "person_david", 15).await.unwrap();
        assert!(nominated(&pool).await.is_empty());
        exec(&pool, "UPDATE app_subject_looks SET looked_at = now() - interval '8 days'").await;
        assert_eq!(nominated(&pool).await, ["person_nick"], "the burst brings Nick back; David's count has not doubled");
    }

    /// A named place far from home that you were at this month is a trip,
    /// and so is the person who was with you there.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_trip_brings_up_the_place_and_who_was_there(pool: PgPool) {
        exec(&pool, "INSERT INTO wiki_places (id, name, is_named, latitude, longitude) VALUES \
                     ('place_home', 'Home', true, 0, 0), ('place_far', 'Lakeside', true, 0, 2), ('place_near', 'Cafe', true, 0, 0.1)").await;
        exec(&pool, "UPDATE app_user_profile SET home_place_id = 'place_home'").await;
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')").await;
        refs(&pool, "place", "place_far", "data_location_visit", "", 2, 1).await;
        refs(&pool, "place", "place_near", "data_location_visit", "", 2, 1).await;
        refs(&pool, "person", "person_nick", "data_calendar_event", "attendee", 2, 1).await;

        assert_eq!(nominated(&pool).await, ["person_nick", "place_far"]);
    }

    /// A subject whose article you deleted is never nominated again, until
    /// you ask for its article.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_deleted_article_is_not_nominated_again_until_asked(pool: PgPool) {
        use crate::api::{wiki_articles, wiki_maintainer};
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')").await;
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 1, 30).await;
        wiki_articles::create_article(&pool, "person", "person_nick", "Nick", "Nick is a friend.").await.unwrap();
        wiki_articles::delete_article(&pool, "person", "person_nick").await.unwrap();
        assert!(nominated(&pool).await.is_empty());
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 31, 200).await;
        assert!(nominated(&pool).await.is_empty(), "no count brings a removed subject back");

        wiki_maintainer::request_first_article(&pool, "person", "person_nick").await.unwrap();
        assert_eq!(nominated(&pool).await, ["person_nick"]);
    }

    /// Nothing is nominated while a new source is on its first import.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn nothing_is_nominated_during_a_first_import(pool: PgPool) {
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')").await;
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 1, 8).await;
        exec(&pool, "INSERT INTO credentials (id, key, name, status, secrets_ciphertext) VALUES \
                     ('cred_mail', 'mail', 'Mail', 'active', ''), ('cred_cal', 'cal', 'Calendar', 'active', '')").await;
        exec(&pool, "INSERT INTO app_skills (id, name, credential_id) VALUES ('skill_mail', 'Mail', 'cred_mail')").await;
        assert!(nominated(&pool).await.is_empty());

        exec(&pool, "INSERT INTO app_skill_runs (id, skill_id, status, started_at) VALUES ('run_1', 'skill_mail', 'success', now() - interval '1 day')").await;
        assert!(nominated(&pool).await.is_empty(), "a run from yesterday is still the first import");
        exec(&pool, "UPDATE app_skill_runs SET started_at = now() - interval '3 days'").await;
        assert_eq!(nominated(&pool).await, ["person_nick"]);

        // A source that never runs well stops holding the night back.
        exec(&pool, "INSERT INTO app_skills (id, name, credential_id, created_at) VALUES ('skill_cal', 'Calendar', 'cred_cal', now() - interval '15 days')").await;
        assert_eq!(nominated(&pool).await, ["person_nick"]);
    }

    /// A nominee the judge picks waits in the queue with its count, and its
    /// look is not recorded until a run takes it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_picked_nominee_is_queued_with_its_count(pool: PgPool) {
        exec(&pool, "INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')").await;
        refs(&pool, "person", "person_nick", "data_communication_email", "sender", 1, 8).await;
        judge_night(&pool, |_| async { Ok(r#"{"picks": [{"n": 1, "why": "a close friend"}]}"#.to_string()) }).await.unwrap();
        let looks: i64 = sqlx::query_scalar("SELECT count(*) FROM app_subject_looks").fetch_one(&pool).await.unwrap();
        assert_eq!(looks, 0);
        let top = take_queued(&pool).await.unwrap().unwrap();
        assert_eq!((top.subject_id.as_str(), top.is_first, top.look_measure), ("person_nick", true, Some(8)));
    }

    /// One night's judging against a database, through the real Lite slot,
    /// without writing anything: it prints each candidate the judge saw, what
    /// it picked, and what the cap would queue. It queues nothing and records
    /// no look. Ignored by default because it spends money:
    ///
    ///   DATABASE_URL=postgres://… VIRTUES_API_KEY=… cargo test -p virtues --lib score_the_judge -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn score_the_judge() {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL for a database whose Lite slot works");
        let pool = PgPool::connect(&url).await.expect("the database");
        let all = candidates(&pool).await.expect("candidates");
        let firsts = all.iter().filter(|c| c.is_first).count();
        println!("{} candidates, {firsts} of them first articles", all.len());
        let started = std::time::Instant::now();
        let (picks, calls) = judge(&all, |prompt| {
            let pool = pool.clone();
            async move { ask_lite(&pool, prompt).await }
        })
        .await
        .expect("the judge");
        println!("{calls} calls in {:.1}s", started.elapsed().as_secs_f32());
        for p in &picks {
            let c = &all[p.index];
            println!("PICK {} {}{}: {}", c.subject_type, c.subject_id, if c.is_first { " (first)" } else { "" }, p.why);
        }
        let kept = fill_queue(&picks, |i| all[i].is_first);
        println!("{} picked, {} would be queued", picks.len(), kept.len());
    }
}
