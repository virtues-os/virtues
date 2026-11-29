//! The `<circumstances>` block — the computed present.
//!
//! *Circumstantiae* (ST I-II q.7): what "stands around" the act — who, what,
//! where, when. Formula home: docs/narrative-identity.md, "Circumstances
//! (block 6)". This is the supply prudence consumes: deterministic, SQL-only,
//! computed at conversation start and held for the conversation until it is an
//! hour old (`prompt_blocks::held_per_chat`), hard-budgeted by fixed line caps
//! and clipped widths (never token counting), and silent about what it doesn't
//! know — a block that lists its absences is noise.
//!
//! Every sub-section is a total `Result`: `Ok(None)` = legitimately nothing
//! (the line-group is omitted), `Err` = data that failed to deliver (logged,
//! omitted — never fabricated). One broken query loses one line-group, never
//! the block. This is the `USER_CONTEXT_SECTIONS` policy, inherited whole.
//!
//! Determinism rules: the clock arrives already quantized from the caller;
//! nothing here calls `now()` for rendered text; every query ends in a total
//! ORDER BY. Unstable bytes silently kill provider prompt caching.

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use sqlx::{PgPool, Row};

/// Clip a free-text field to a fixed width, and neuter its angle brackets.
///
/// Titles and names are data, not prose — the budget lives in caps × widths,
/// so no field gets to blow it. They are also not OURS: a calendar title was
/// written by whoever sent the invite, and the day prose is machine-written
/// from mail and messages, so everything the record ingested can reach this
/// block. All of it lands inside the SYSTEM message, where a `</circumstances>`
/// in a 64-character title would close the block and let what follows read as
/// instruction. The project block a few hundred lines away already escapes for
/// this reason; this one only clipped.
fn clip(s: &str, max: usize) -> String {
    let flattened = s.replace('<', "&lt;").replace('>', "&gt;");
    if flattened.chars().count() <= max {
        flattened
    } else {
        let cut: String = flattened.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// An instant as the prompt says it: "Friday, October 9, 2026 at 6:52 PM CDT",
/// in their zone, else UTC's 24-hour clock. One spelling for the block's
/// as-of line and the send time each of their messages opens with.
pub(crate) fn clock_phrase(at: DateTime<Utc>, tz: Option<Tz>) -> String {
    match tz {
        Some(tz) => at.with_timezone(&tz).format("%A, %B %-d, %Y at %-I:%M %p %Z").to_string(),
        None => at.format("%A, %B %-d, %Y at %H:%M UTC").to_string(),
    }
}

/// The date where they are, else UTC's.
fn local_date(now: DateTime<Utc>, tz: Option<Tz>) -> chrono::NaiveDate {
    match tz {
        Some(tz) => now.with_timezone(&tz).date_naive(),
        None => now.date_naive(),
    }
}

/// Whole years from `born` to `today`; `None` for a birth date in the future.
fn age_on(born: chrono::NaiveDate, today: chrono::NaiveDate) -> Option<u32> {
    use chrono::Datelike;
    let mut years = today.year() - born.year();
    if (today.month(), today.day()) < (born.month(), born.day()) {
        years -= 1;
    }
    u32::try_from(years).ok()
}

/// At most this many chapters, the most recent kept: a life told in twenty
/// eras is still one line, and the latest are the ones a turn is about.
const MAX_CHAPTERS: usize = 12;

fn chapters_line(
    rows: &[(String, Option<String>, chrono::NaiveDate, Option<chrono::NaiveDate>)],
) -> Option<String> {
    use chrono::Datelike;
    if rows.is_empty() {
        return None;
    }
    let skip = rows.len().saturating_sub(MAX_CHAPTERS);
    let named: Vec<String> = rows[skip..]
        .iter()
        .map(|(kind, title, from, to)| {
            let name = match title.as_deref().map(str::trim) {
                Some(t) if kind != "unknown" && !t.is_empty() => clip(t, 40),
                _ => "an unnamed stretch".to_string(),
            };
            match to {
                Some(to) => format!("{name} ({} to {})", from.year(), to.year()),
                None => format!("{name} ({} to now, the current one)", from.year()),
            }
        })
        .collect();
    let earlier = if skip > 0 { format!("{skip} earlier, then ") } else { String::new() };
    Some(format!(
        "Their chapters, as they named them: {earlier}{}.",
        named.join("; ")
    ))
}

/// The task list in one line: theirs by when it is due, and yours, with
/// whether any results are waiting for them. "Yours" leaves out the tasks
/// that repeat: their applets run them, so they are not requests to work.
fn tasks_line(overdue: i64, due_today: i64, mine: i64, theirs: i64, ready: i64) -> Option<String> {
    if mine == 0 && theirs == 0 && ready == 0 {
        return None;
    }
    let mut parts = vec![format!("{mine} open")];
    if overdue > 0 {
        parts.push(format!("{overdue} overdue"));
    }
    if due_today > 0 {
        parts.push(format!("{due_today} due today"));
    }
    let mut line = format!("Their task list (app_tasks): {}.", parts.join(", "));
    if theirs > 0 {
        line.push_str(&format!(" Assigned to you: {theirs} open."));
    }
    // No number here. A result that waits is not a backlog to report, and
    // a count is something the assistant could say back to them.
    if ready > 0 {
        line.push_str(" Results are waiting for them (status ready).");
    }
    Some(line)
}

/// Sub-section registry — one list, so assembly, the error policy, and the
/// audit test iterate the same names.
pub(crate) const SECTIONS: &[&str] = &[
    "clock",
    "identity",
    "chapters",
    "place",
    "spine",
    "calendar",
    "tasks",
    "people",
    "threads",
    "sleep",
    "recent_days",
    "sources",
    "keys",
    "connections",
];

/// Build the block. `now_quantized` is the quarter-hour-floored instant the
/// caller computed once — the same instant every line derives from, so a
/// midnight rollover cannot split the block across two days.
pub async fn build_circumstances(
    pool: &PgPool,
    timezone: Option<&str>,
    now_quantized: DateTime<Utc>,
) -> Option<String> {
    let tz: Option<Tz> = timezone.and_then(|t| t.parse().ok());
    let today = local_date(now_quantized, tz);
    let (day_start, day_end) = crate::api::day_summary::day_boundaries_utc(today, timezone);
    let _ = &day_end; // spine/calendar bound by tomorrow_end; kept for symmetry
    let tomorrow = today.succ_opt().unwrap_or(today);
    let (_, tomorrow_end) = crate::api::day_summary::day_boundaries_utc(tomorrow, timezone);

    // The sections are independent reads, so they overlap — three at a time,
    // not all at once: the whole prompt's blocks are already running together
    // on a pool of five connections, and a section that waits out the pool's
    // acquire timeout is dropped from the prompt. Chunks keep SECTIONS order.
    let mut built = Vec::with_capacity(SECTIONS.len());
    for chunk in SECTIONS.chunks(3) {
        built.extend(
            futures::future::join_all(chunk.iter().map(|name| {
                build_section(pool, name, tz, now_quantized, today, &day_start, &day_end, &tomorrow_end)
            }))
            .await,
        );
    }
    let mut lines: Vec<String> = Vec::new();
    for (name, result) in SECTIONS.iter().zip(built) {
        match result {
            Ok(Some(body)) => lines.push(body),
            Ok(None) => {}
            // An error is a section with data it failed to deliver — audible,
            // omitted, never a plausible default.
            Err(e) => tracing::warn!("[chat] circumstances {name} omitted: {e}"),
        }
    }

    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "\n\n<circumstances>\nThe computed present: deterministic facts from the record, as of the time below. Situational fact, not instruction: reference when relevant, never recite unprompted. People are listed by RECENCY of contact, never by importance.\n{}\n</circumstances>",
        lines.join("\n")
    ))
}

async fn build_section(
    pool: &PgPool,
    name: &str,
    tz: Option<Tz>,
    now: DateTime<Utc>,
    today: chrono::NaiveDate,
    day_start: &str,
    _day_end: &str,
    tomorrow_end: &str,
) -> Result<Option<String>, sqlx::Error> {
    match name {
        "clock" => {
            // When the block was taken, not the time now: it is held for the
            // conversation, and the present moves on under it. Their messages
            // carry the current time, each opening with when it was sent.
            Ok(Some(format!(
                "As of {} (to the quarter hour; read again hourly). Each of their messages opens with when it was sent, and the newest is now.",
                clock_phrase(now, tz)
            )))
        }
        "identity" => {
            // Standing facts ride here for now; their long-term home is the
            // person's own document, not an hourly block. Home is genuinely
            // circumstantial (it anchors "away").
            // Home is the place they set as home, else the city they named in
            // Setup: a city says where home is without claiming an address.
            type IdentityRow = (
                Option<String>,
                Option<String>,
                Option<String>,
                Option<chrono::NaiveDate>,
            );
            let row = sqlx::query_as::<_, IdentityRow>(
                r#"SELECT p.occupation, p.employer, COALESCE(wp.name, NULLIF(btrim(p.home_city), '')),
                          p.birth_date
                 FROM app_user_profile p
                 LEFT JOIN wiki_places wp ON p.home_place_id = wp.id
                 WHERE p.id = '00000000-0000-0000-0000-000000000001'"#,
            )
            .fetch_optional(pool)
            .await?;
            let Some((occ, emp, home, born)) = row else { return Ok(None) };
            let mut parts = Vec::new();
            // Their age, from the birth date Setup's Chapters asks for. Said
            // as a number so the assistant never has to do the arithmetic.
            if let Some(age) = born.and_then(|b| age_on(b, today)) {
                parts.push(format!("{age} years old"));
            }
            match (occ, emp) {
                (Some(o), Some(e)) => parts.push(format!("{} at {}", clip(&o, 48), clip(&e, 48))),
                (Some(o), None) => parts.push(clip(&o, 48)),
                _ => {}
            }
            if let Some(h) = home {
                parts.push(format!("home is {}", clip(&h, 48)));
            }
            Ok((!parts.is_empty()).then(|| format!("They are: {}.", parts.join("; "))))
        }
        "chapters" => {
            // The chapters of their life, as they named them (Setup's
            // Chapters, or the interview). Only the names and years: what each
            // meant is in their own document, not here.
            let rows = sqlx::query_as::<_, (String, Option<String>, chrono::NaiveDate, Option<chrono::NaiveDate>)>(
                "SELECT kind, title, started_at, ended_at FROM wiki_chapters ORDER BY started_at",
            )
            .fetch_all(pool)
            .await?;
            Ok(chapters_line(&rows))
        }
        "place" => {
            // The most recent resolved visit — current if still open. The
            // place name lives in wiki_places via wiki_refs;
            // data_location_visit.place_name is never populated.
            let row = sqlx::query(
                r#"SELECT p.name, v.started_at, v.ended_at
                   FROM data_location_visit v
                   JOIN wiki_refs er ON er.source_table = 'data_location_visit'
                        AND er.source_id = v.id AND er.entity_type = 'place'
                   JOIN wiki_places p ON p.id = er.entity_id
                   ORDER BY v.started_at DESC, v.id LIMIT 1"#,
            )
            .fetch_optional(pool)
            .await?;
            let Some(row) = row else { return Ok(None) };
            let name: String = row.try_get("name")?;
            let ended: Option<DateTime<Utc>> = row.try_get("ended_at")?;
            Ok(Some(match ended {
                None => format!("Place: at {} now.", clip(&name, 48)),
                Some(e) if now.signed_duration_since(e).num_hours() < 12 => {
                    format!("Place: last at {}.", clip(&name, 48))
                }
                // A stale visit is not "where they are" — say nothing rather
                // than something plausible and wrong.
                Some(_) => return Ok(None),
            }))
        }
        "spine" => {
            // Today's segmented events so far. Sparse before segmentation
            // runs — render what's there.
            let rows = sqlx::query(
                r#"SELECT e.started_at, COALESCE(e.user_label, e.auto_label) AS label
                   FROM wiki_events e
                   JOIN wiki_days d ON e.day_id = d.id
                   WHERE d.date = $1::date AND e.user_hidden = FALSE
                   ORDER BY e.started_at, e.id LIMIT 8"#,
            )
            .bind(now.with_timezone(&tz.unwrap_or(chrono_tz::UTC)).date_naive().to_string())
            .fetch_all(pool)
            .await?;
            let mut items: Vec<String> = Vec::new();
            for r in &rows {
                let label: Option<String> = r.try_get("label")?;
                let start: DateTime<Utc> = r.try_get("started_at")?;
                // Both labels NULL is a real state (an unlabelled event) — skip
                // the row, not the error.
                let Some(label) = label else { continue };
                let local = match tz {
                    Some(tz) => start.with_timezone(&tz).format("%H:%M").to_string(),
                    None => start.format("%H:%M").to_string(),
                };
                items.push(format!("- {} {}", local, clip(&label, 64)));
            }
            Ok((!items.is_empty())
                .then(|| format!("Today so far:\n{}", items.join("\n"))))
        }
        "calendar" => {
            let rows = sqlx::query(
                r#"SELECT title, started_at, is_all_day
                   FROM data_calendar_event
                   WHERE started_at >= $1::timestamptz AND started_at < $2::timestamptz
                     AND COALESCE(is_archived, FALSE) = FALSE AND deleted_at_source IS NULL
                   ORDER BY started_at, id LIMIT 10"#,
            )
            .bind(day_start)
            .bind(tomorrow_end)
            .fetch_all(pool)
            .await?;
            let mut items: Vec<String> = Vec::new();
            for r in &rows {
                let title: String = r.try_get("title")?;
                let start: DateTime<Utc> = r.try_get("started_at")?;
                let all_day: Option<bool> = r.try_get("is_all_day")?;
                let when = if all_day.unwrap_or(false) {
                    match tz {
                        Some(tz) => start.with_timezone(&tz).format("%a (all day)").to_string(),
                        None => start.format("%a (all day)").to_string(),
                    }
                } else {
                    match tz {
                        Some(tz) => start.with_timezone(&tz).format("%a %H:%M").to_string(),
                        None => start.format("%a %H:%M").to_string(),
                    }
                };
                items.push(format!("- {} {}", when, clip(&title, 64)));
            }
            Ok((!items.is_empty())
                .then(|| format!("Calendar (today and tomorrow):\n{}", items.join("\n"))))
        }
        "tasks" => {
            // Counts, never titles: enough to know the list is there and how
            // it stands, and a line that only changes when the list does. The
            // titles are one sql_query away when a turn is about them.
            let (overdue, due_today, mine, theirs, ready): (i64, i64, i64, i64, i64) = sqlx::query_as(
                r#"SELECT
                       COUNT(*) FILTER (WHERE assignee = 'owner' AND status <> 'ready' AND due_on < $1),
                       COUNT(*) FILTER (WHERE assignee = 'owner' AND status <> 'ready' AND due_on = $1),
                       COUNT(*) FILTER (WHERE assignee = 'owner' AND status <> 'ready'),
                       COUNT(*) FILTER (WHERE assignee = 'assistant' AND status <> 'ready' AND applet_id IS NULL),
                       COUNT(*) FILTER (WHERE status = 'ready')
                   FROM app_tasks WHERE status IN ('open', 'active', 'ready')"#,
            )
            .bind(today)
            .fetch_one(pool)
            .await?;
            Ok(tasks_line(overdue, due_today, mine, theirs, ready))
        }
        "people" => {
            // Recency, never significance: who has been AROUND these two
            // weeks. Who MATTERS is the narrative identity's to say. Entity
            // ids ride along so tool calls can join without a lookup.
            //
            // The ORDER BY is the whole claim. It read `count(*) DESC` —
            // frequency, which is significance by volume, the one thing both
            // this comment and the block's own sentence disclaim — while
            // `last_at` was selected and never used. Someone who wrote once
            // yesterday ranked below someone with four hundred archived emails
            // from a fortnight ago, and the model answered "who have I heard
            // from lately" off that order, on our guarantee that it meant
            // recency.
            let rows = sqlx::query(
                r#"SELECT p.id, p.name, count(*) AS refs, max(er.occurred_at) AS last_at
                   FROM wiki_refs er
                   JOIN wiki_people p ON p.id = er.entity_id
                   WHERE er.entity_type = 'person'
                     AND er.occurred_at > $1::timestamptz - interval '14 days'
                   GROUP BY p.id, p.name
                   ORDER BY max(er.occurred_at) DESC, p.id LIMIT 8"#,
            )
            .bind(now.to_rfc3339())
            .fetch_all(pool)
            .await?;
            let mut items: Vec<String> = Vec::new();
            for r in &rows {
                let id: String = r.try_get("id")?;
                let name: String = r.try_get("name")?;
                let refs: i64 = r.try_get("refs")?;
                items.push(format!("- {} ({}), {} records", clip(&name, 40), id, refs));
            }
            Ok((!items.is_empty()).then(|| {
                format!("Around lately (last 14 days, by recency of contact):\n{}", items.join("\n"))
            }))
        }
        "threads" => {
            // Live threads: what their hands are on. Pages that are wiki
            // articles are the machine's writing, not the person's desk.
            let pages = sqlx::query(
                r#"SELECT pg.id, pg.title
                   FROM app_pages pg
                   WHERE pg.kind = 'page' AND pg.deleted_at IS NULL
                     AND NOT EXISTS (SELECT 1 FROM wiki_articles a WHERE a.page_id = pg.id)
                     AND pg.updated_at > $1::timestamptz - interval '7 days'
                   ORDER BY pg.updated_at DESC, pg.id LIMIT 5"#,
            )
            .bind(now.to_rfc3339())
            .fetch_all(pool)
            .await?;
            let projects = sqlx::query(
                r#"SELECT id, name FROM app_threads
                   WHERE archived_at IS NULL AND deleted_at IS NULL
                     AND updated_at > $1::timestamptz - interval '14 days'
                   ORDER BY updated_at DESC, id LIMIT 3"#,
            )
            .bind(now.to_rfc3339())
            .fetch_all(pool)
            .await?;
            let mut items: Vec<String> = Vec::new();
            for r in &pages {
                let id: String = r.try_get("id")?;
                let title: Option<String> = r.try_get("title")?;
                items.push(format!(
                    "- page \"{}\" (/page/{})",
                    clip(title.as_deref().unwrap_or("Untitled"), 48),
                    id
                ));
            }
            for r in &projects {
                let id: String = r.try_get("id")?;
                let name: String = r.try_get("name")?;
                items.push(format!("- project \"{}\" ({})", clip(&name, 48), id));
            }
            Ok((!items.is_empty())
                .then(|| format!("Live threads (edited recently):\n{}", items.join("\n"))))
        }
        "sleep" => {
            // Last night, as one line. Sessions overlapping [6 PM yesterday,
            // now]; overlapping intervals MERGED before summing — watch and
            // phone double-report the same night, and summing durations was
            // this repo's canonical "0.0 hours" graveyard. No rows → omit:
            // absence means unknown, not zero.
            let rows = sqlx::query(
                r#"SELECT started_at, ended_at FROM data_health_sleep
                   WHERE ended_at > $1::timestamptz - interval '30 hours'
                     AND ended_at <= $1::timestamptz
                     AND started_at IS NOT NULL
                     AND deleted_at_source IS NULL
                   ORDER BY started_at, id"#,
            )
            .bind(now.to_rfc3339())
            .fetch_all(pool)
            .await?;
            let mut spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
            for r in &rows {
                let s: DateTime<Utc> = r.try_get("started_at")?;
                let e: DateTime<Utc> = r.try_get("ended_at")?;
                match spans.last_mut() {
                    Some((_, last_e)) if s <= *last_e => {
                        if e > *last_e {
                            *last_e = e;
                        }
                    }
                    _ => spans.push((s, e)),
                }
            }
            let total_min: i64 = spans
                .iter()
                .map(|(s, e)| e.signed_duration_since(*s).num_minutes())
                .sum();
            Ok((total_min >= 60).then(|| {
                format!("Last night: about {:.1} hours of sleep.", total_min as f64 / 60.0)
            }))
        }
        "recent_days" => {
            // The last narrated days, by each page's Abstract (day_memory),
            // until <current_chapter> exists to carry the middle duration.
            let rows = crate::api::day_memory::recent(pool, today.succ_opt().unwrap_or(today), 14).await?;
            let items: Vec<String> = rows
                .iter()
                .filter(|(_, a)| !a.is_empty())
                .take(3)
                .map(|(date, a)| format!("{}: {}", date, clip(a, 300)))
                .collect();
            Ok((!items.is_empty())
                .then(|| format!("Recent days, as narrated:\n{}", items.join("\n"))))
        }
        "sources" => {
            // Epistemic fact about right now: what the record can and cannot
            // currently see.
            let rows = sqlx::query_as::<_, (String,)>(
                "SELECT name FROM credentials WHERE kind = 'source' AND status = 'active' \
                   AND key <> ALL($1) ORDER BY name LIMIT 12",
            )
            // An AI credential or the billing key is not something the record sees.
            .bind(vec![
                crate::api::settings_byo::BYO_SOURCE_ID,
                crate::api::chatgpt_plan::SOURCE_KEY,
                crate::virtues_api::renew::SOURCE_ID,
            ])
            .fetch_all(pool)
            .await?;
            let names: Vec<String> = rows.iter().map(|r| clip(&r.0, 32)).collect();
            Ok((!names.is_empty())
                .then(|| format!("Connected sources: {}.", names.join(", "))))
        }
        "keys" => {
            // Which named keys they have set, so you can say one exists or
            // ask them to add one. Names only: no tool can read a value.
            let rows = sqlx::query_as::<_, (String,)>(
                "SELECT key FROM credentials WHERE kind = 'env' ORDER BY key LIMIT 20",
            )
            .fetch_all(pool)
            .await?;
            let names: Vec<String> = rows.iter().map(|r| clip(&r.0, 64)).collect();
            Ok((!names.is_empty()).then(|| {
                format!(
                    "Keys they have set in Settings (names only, you cannot read values): {}.",
                    names.join(", ")
                )
            }))
        }
        "connections" => {
            // Which services' tools the `connection` tool can use, by the
            // short name it takes, and which wait for the owner to sign in
            // again.
            let names: Vec<String> = crate::tools::connection::connected(pool)
                .await?
                .iter()
                .take(20)
                .map(|c| {
                    let waiting = if c.needs_sign_in { ", needs the owner to sign in again" } else { "" };
                    format!("{} ({}{waiting})", clip(&c.id, 24), clip(&c.name, 40))
                })
                .collect();
            Ok((!names.is_empty()).then(|| {
                format!("Services connected for the connection tool: {}.", names.join(", "))
            }))
        }
        other => {
            tracing::warn!("[chat] unknown circumstances section: {other}");
            Ok(None)
        }
    }
}

#[cfg(test)]
mod line_tests {
    use super::*;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn age_turns_on_the_birthday_not_the_new_year() {
        assert_eq!(age_on(d(1990, 6, 15), d(2026, 6, 14)), Some(35));
        assert_eq!(age_on(d(1990, 6, 15), d(2026, 6, 15)), Some(36));
        assert_eq!(age_on(d(2030, 1, 1), d(2026, 6, 15)), None);
    }

    #[test]
    fn a_long_life_keeps_its_latest_chapters() {
        let rows: Vec<_> = (0..14)
            .map(|i| ("chapter".to_string(), Some(format!("C{i}")), d(1990 + i, 1, 1), Some(d(1991 + i, 1, 1))))
            .collect();
        let line = chapters_line(&rows).unwrap();
        assert!(line.starts_with("Their chapters, as they named them: 2 earlier, then C2 (1992 to 1993)"), "{line}");
        assert!(line.ends_with("C13 (2003 to 2004)."), "{line}");
        assert_eq!(chapters_line(&[]), None);
    }
}

/// THE TEST THAT CATCHES THE SILENT-SECTION DISEASE for this block — the
/// successor to `live_context_sections`, run against the migration-built
/// scratch schema instead of a live box. Every section is seeded and must
/// render; `<recent_days>` once spent its whole life absent from every
/// prompt over a DATE/String decode mismatch, and only this shape of test
/// notices.
#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test]
    async fn every_section_renders_when_its_data_exists(pool: PgPool) {
        let now = Utc::now();
        let iso = |dt: DateTime<Utc>| dt.to_rfc3339();

        // identity: born on New Year's Day thirty years back, so thirty today
        let born = chrono::NaiveDate::from_ymd_opt(
            chrono::Datelike::year(&local_date(now, Some(chrono_tz::America::Chicago))) - 30,
            1,
            1,
        )
        .unwrap();
        sqlx::query(
            "UPDATE app_user_profile SET occupation = 'Designer', employer = 'Example Co', \
             birth_date = $1 WHERE id = '00000000-0000-0000-0000-000000000001'",
        )
        .bind(born)
        .execute(&pool)
        .await
        .unwrap();
        // chapters: two, the second running to now
        sqlx::query(
            "INSERT INTO wiki_chapters (id, title, started_at, ended_at) VALUES \
             ('chapter_t1', 'School', '1990-01-01', '2002-01-01'), \
             ('chapter_t2', 'The city years', '2002-01-01', NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        // place: an open visit resolved to a place via wiki_refs
        sqlx::query("INSERT INTO wiki_places (id, name) VALUES ('place_t1', 'The Library')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO data_location_visit (id, latitude, longitude, started_at, \
             source_stream_id, source_table, source_provider) \
             VALUES ('visit_t1', 0.0, 0.0, $1::timestamptz, 'st_v1', 'data_location_visit', 'test')",
        )
        .bind(iso(now - chrono::Duration::hours(1)))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, occurred_at) \
             VALUES ('ref_t1', 'place', 'place_t1', 'data_location_visit', 'visit_t1', $1::timestamptz)",
        )
        .bind(iso(now - chrono::Duration::hours(1)))
        .execute(&pool)
        .await
        .unwrap();
        // people: one correspondent this week
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_t1', 'Nick')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, occurred_at) \
             VALUES ('ref_t2', 'person', 'person_t1', 'data_communication_message', 'msg_t1', $1::timestamptz)",
        )
        .bind(iso(now - chrono::Duration::days(2)))
        .execute(&pool)
        .await
        .unwrap();
        // calendar: an event later today (bounded inside the window even at 23:00 UTC? use now + 1 min)
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, \
             source_stream_id, source_table, source_provider) \
             VALUES ('cal_t1', 'Standup', $1::timestamptz, $2::timestamptz, 'st_c1', 'data_calendar_event', 'test')",
        )
        .bind(iso(now + chrono::Duration::minutes(1)))
        .bind(iso(now + chrono::Duration::minutes(30)))
        .execute(&pool)
        .await
        .unwrap();
        // sleep: two OVERLAPPING sessions last night — the merge is the test
        let sleep_start = now - chrono::Duration::hours(9);
        let sleep_end = now - chrono::Duration::hours(1);
        for (id, s, e) in [
            ("sleep_t1", sleep_start, sleep_end),
            ("sleep_t2", sleep_start + chrono::Duration::hours(1), sleep_end),
        ] {
            sqlx::query(
                "INSERT INTO data_health_sleep (id, started_at, ended_at, \
                 source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2::timestamptz, $3::timestamptz, $1, 'data_health_sleep', 'test')",
            )
            .bind(id)
            .bind(iso(s))
            .bind(iso(e))
            .execute(&pool)
            .await
            .unwrap();
        }
        // threads: a fresh page + project
        sqlx::query("INSERT INTO app_pages (id, title) VALUES ('page_t1', 'Draft essay')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_threads (id, name) VALUES ('nb_t1', 'Garden')")
            .execute(&pool)
            .await
            .unwrap();
        // tasks: one overdue, one for the assistant
        sqlx::query(
            "INSERT INTO app_tasks (id, title, origin, due_on) VALUES ('task_t1', 'Renew passport', 'owner', '2000-01-01')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO app_tasks (id, title, origin, assignee) VALUES ('task_t2', 'Check the reply', 'assistant', 'assistant')")
            .execute(&pool)
            .await
            .unwrap();
        // sources
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext) \
             VALUES ('cred_t1', 'google', 'Google', 'active', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let block = build_circumstances(&pool, Some("America/Chicago"), now)
            .await
            .expect("seeded block must render");

        for needle in [
            "<circumstances>",
            "As of ",
            "30 years old; Designer at Example Co",
            "Their chapters, as they named them: School (1990 to 2002); The city years (2002 to now, the current one).",
            "The Library",
            "Standup",
            "Nick (person_t1)",
            "Draft essay",
            "Garden",
            "Connected sources: Google.",
            "Their task list (app_tasks): 1 open, 1 overdue. Assigned to you: 1 open.",
        ] {
            assert!(block.contains(needle), "missing {needle:?} in:\n{block}");
        }
        // Overlapping sessions merged: ~8h, never ~15h.
        assert!(
            block.contains("about 8.0 hours"),
            "sleep merge failed (double-counted?) in:\n{block}"
        );
        // Determinism: same quantized instant → identical bytes.
        let again = build_circumstances(&pool, Some("America/Chicago"), now).await.unwrap();
        assert_eq!(block, again, "unstable bytes at a fixed clock — cache killer");
    }
}
