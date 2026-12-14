//! Meet yourself: the wall the setup pass ends on, and the pass's compose
//! step that writes the parts of it code can't.
//!
//! The wall has two sides. "This week" is the pass's window: the day
//! pages, each night's sleep beside your usual range, the named places you
//! went, what's coming up on the calendar, the suggested projects. "Over the
//! years" is your longer history: favorite photos from any year, the people
//! you have messaged for years, the places your calendar goes back to, and
//! the findings, which compare years of nights.
//!
//! Most of it is read from existing tables when the page asks ([`wall`]).
//! The people and places over the years read years of rows, so the compose
//! step reads them once and keeps them ([`read_years`]). The day pages, the
//! findings and the suggested projects come from `setup_pass` itself. None
//! of it needs a model, so the wall stands even when the compose step is
//! skipped.
//!
//! The compose step ([`compose`]) is the pass's last step. It makes one
//! model call, with no tools and no loop, on the Standard slot, over a
//! capped digest of what the pass made: the written day pages, the
//! findings, and the suggested projects with their evidence. Each digest
//! line carries a handle (`d3`, `f1`, `s2`, `s2.e1`, `y1`), and the reply
//! cites handles only. It asks for these:
//!
//! - two sentences for the middle of the wall: what your life is about right
//!   now, citing the days, findings or projects, and what has run through it
//!   for years, citing the longer history (`y1`);
//! - the first read: a short piece about the week, two or three
//!   paragraphs, each citing the days or findings it rests on, saved as a
//!   page;
//! - a pull quote, one sentence copied from a day page;
//! - first tasks for each suggested project, each resting on one evidence
//!   line of that project, with no dates.
//!
//! Code checks every part before it is stored ([`check`]): a cited handle
//! must be in the digest, the quote must appear word for word in its day,
//! a task's evidence must be its own project's, and nothing may count or
//! rank what the person did. A part that fails is dropped.
//!
//! The step runs once. It starts nothing when the pass is at its spend
//! limit (`setup_pass::at_limit`), and its call is billed under [`FEATURE`],
//! which the pass's limit counts. One retry follows a failed or unreadable
//! reply, then the step ends as skipped and the wall stands without it.
//!
//! After it, the pass runs the `meet-yourself` skill once ([`discover`]):
//! an agent with `sql_query` and `semantic_search` that looks through the
//! records for up to four cards the rest of the wall does not show. It runs
//! only when the pass wrote at least [`MIN_DAYS_FOR_SKILL`] days and the
//! skill's own run limit still fits under the pass's limit, which counts the
//! skill's calls by their run id. Its cards pass the same checks: no count
//! or ranking, nothing the wall already shows, and every route a record
//! that exists. The run is marked ended however it ends, so the pass can
//! finish.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::error::Result;

/// The `app_ai_calls.feature` of the compose call.
pub const FEATURE: &str = "setup_meet";

/// The first read needs at least this many written days to rest on.
const MIN_DAYS_FOR_READ: usize = 3;
/// How much of each day page goes into the digest.
const DAY_CHARS: usize = 1500;
/// How many events, places, people and photos the wall shows.
const MAX_COMING_UP: usize = 3;
const MAX_PLACES: usize = 8;
const MAX_PEOPLE: usize = 6;
const MAX_PHOTOS: usize = 4;
/// How many first tasks one project may get.
const MAX_TASKS: usize = 3;
/// The first read's length, in words, all paragraphs together.
const MAX_READ_WORDS: usize = 260;
/// How much of the first read's opening paragraph its card shows.
const LEDE_CHARS: usize = 420;
/// How many people and places the "Over the years" side shows, and how
/// many favorite photos the compose call reads for it.
const MAX_LONG_PEOPLE: usize = 6;
const MAX_RETURN_PLACES: usize = 4;
const MAX_YEAR_PHOTOS: usize = 8;
/// Someone whose first message to you is at least this many years old, and
/// who wrote within [`RECENT_DAYS`], has been around.
const LONG_YEARS: i64 = 2;
const RECENT_DAYS: i64 = 90;
/// A calendar location used more often than this is routine (an office, a
/// standing meeting room), not a place you go back to.
const ROUTINE_EVENTS: usize = 80;
/// Your usual sleep is the middle half of the nights in the [`USUAL_DAYS`]
/// before the week, when there are at least [`USUAL_MIN_NIGHTS`].
const USUAL_DAYS: i64 = 90;
const USUAL_MIN_NIGHTS: usize = 30;
/// The week's sleep shows with at least this many nights in it.
const MIN_WINDOW_NIGHTS: usize = 5;

// ── What the page reads ─────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wall {
    pub coming_up: Vec<ComingUp>,
    pub places: Vec<Place>,
    pub people: Vec<Person>,
    pub photos: Vec<Photo>,
    pub sources: Vec<Source>,
    /// Each night of the week, beside your usual range.
    pub sleep: Option<SleepWeeks>,
    /// The week on your calendar, its timed events by day.
    pub week: Option<Vec<crate::api::setup_wall::WeekDay>>,
    /// The hours of the day you sent messages, each as a share of the
    /// busiest hour.
    pub hours: Option<Vec<f32>>,
    /// The people who wrote to you in the week, by name, each with their
    /// latest message.
    pub talked: Vec<crate::api::setup_wall::Person>,
    /// The week the reading draws: when each record happened, by day.
    pub reading: Vec<crate::api::setup_reading::Day>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComingUp {
    pub title: String,
    pub starts_at: DateTime<Utc>,
    pub all_day: bool,
    pub route: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub name: String,
    pub route: Option<String>,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    pub name: String,
    pub route: String,
}

/// A favorite photo, from any year.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Photo {
    /// What you wrote on it, or the photo pass's description, cut short.
    pub caption: Option<String>,
    /// The place you named where it was taken, if you named one there.
    pub place: Option<String>,
    /// "Nov 26" this year, the year alone before.
    pub when: String,
    pub src: String,
    pub route: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SleepWeeks {
    /// By the day you woke, oldest first.
    pub nights: Vec<SleepNight>,
    /// Null until there are enough nights before the week.
    pub usual: Option<UsualRange>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SleepNight {
    pub date: NaiveDate,
    pub hours: f64,
}

/// The middle half of your nights, in hours.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsualRange {
    pub low: f64,
    pub high: f64,
}

/// The "Over the years" side's people and places, read once by the compose
/// step and kept on its row.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Years {
    #[serde(default)]
    pub people: Vec<LongPerson>,
    #[serde(default)]
    pub places: Vec<ReturnPlace>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LongPerson {
    pub name: String,
    pub route: String,
    /// The year of their first message to you.
    pub since: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnPlace {
    pub name: String,
    /// "summers since 2021", "2022 and 2025", "since 2020".
    pub when: String,
}

/// How far a source has arrived. `progress` is null: the server can tell
/// that rows are still landing, not how many are left.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Source {
    pub id: &'static str,
    pub label: &'static str,
    pub state: &'static str,
    pub progress: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Compose {
    /// `waiting` until the pass reaches this step (and on a server whose
    /// pass ran before it existed), then `running`, `done` or `skipped`.
    pub state: String,
    /// Your life right now, in one sentence.
    pub now_line: Option<String>,
    /// The records that sentence rests on.
    pub now_receipts: Vec<crate::api::setup_wall::Receipt>,
    /// What has run through it for years, in one sentence.
    pub always_line: Option<String>,
    pub first_read: Option<FirstRead>,
    pub quote: Option<Quote>,
    /// First tasks by suggestion id, for open suggestions only.
    pub tasks: BTreeMap<String, Vec<TaskProposal>>,
    pub discoveries: Vec<Discovery>,
    pub years: Years,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FirstRead {
    pub title: String,
    pub route: String,
    pub lede: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Quote {
    pub text: String,
    pub route: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskProposal {
    pub id: String,
    pub title: String,
    pub from_route: String,
    pub from_label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Discovery {
    pub id: String,
    pub title: String,
    pub line: String,
    pub routes: Vec<String>,
}

/// The wall's cards from existing tables, for the pass whose week
/// begin at `since`. `tz` is the home zone days are read in.
/// The most records shown under the sentence about now.
const MAX_RECEIPTS: usize = 3;

/// The pass's window, in days (`setup_pass::DAYS`).
const WEEK_DAYS: i64 = 7;

pub async fn wall(pool: &PgPool, since: DateTime<Utc>, tz: Tz) -> Result<Wall> {
    let now = Utc::now();
    Ok(Wall {
        coming_up: coming_up(pool, now).await?,
        places: places(pool, since, now).await?,
        people: people(pool).await?,
        photos: photos(pool, now, tz).await?,
        sources: sources(pool).await?,
        sleep: sleep_weeks(pool, since, now, tz).await?,
        week: crate::api::setup_wall::week(pool, since, WEEK_DAYS, tz).await?,
        hours: crate::api::setup_wall::hours(pool, since, tz).await?,
        talked: crate::api::setup_wall::talked(pool, since, tz).await?,
        reading: crate::api::setup_reading::week(pool, since, WEEK_DAYS, tz).await?,
    })
}

async fn coming_up(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<ComingUp>> {
    let mut events: Vec<_> = crate::api::timeline::calendar_between(pool, now, now + chrono::Duration::days(7))
        .await?
        .into_iter()
        .filter(|e| e.is_kept() && e.started_at >= now)
        .collect();
    events.sort_by_key(|e| e.started_at);
    Ok(events
        .into_iter()
        .take(MAX_COMING_UP)
        .map(|e| ComingUp {
            route: format!("/record/calendar_event/{}", e.id),
            title: e.title,
            starts_at: e.started_at,
            all_day: e.is_all_day,
        })
        .collect())
}

/// Named places you were at since the pass began, newest visit first, each
/// once.
async fn places(pool: &PgPool, since: DateTime<Utc>, now: DateTime<Utc>) -> Result<Vec<Place>> {
    let mut stays = crate::api::timeline::stays_between(pool, since, now).await?;
    stays.sort_by_key(|s| std::cmp::Reverse(s.started_at));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for s in stays {
        let (Some(id), Some(name)) = (s.place_id, s.place_name) else { continue };
        if !s.place_is_named || !seen.insert(id.clone()) {
            continue;
        }
        out.push(Place { name, route: Some(format!("/place/{id}")), lat: s.latitude, lon: s.longitude });
        if out.len() >= MAX_PLACES {
            break;
        }
    }
    Ok(out)
}

/// The people the pass's written day pages link, by name. Unranked: in name
/// order, never by how often they appear.
async fn people(pool: &PgPool) -> Result<Vec<Person>> {
    let ids: HashSet<String> = day_pages(pool)
        .await?
        .iter()
        .flat_map(|d| crate::api::projects::extract_entity_urls(&d.content))
        .filter_map(|url| url.strip_prefix("/person/").map(str::to_string))
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = ids.into_iter().collect();
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM wiki_people WHERE id = ANY($1) ORDER BY name LIMIT $2")
            .bind(&ids)
            .bind(MAX_PEOPLE as i64)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().map(|(id, name)| Person { name, route: format!("/person/{id}") }).collect())
}

/// Favorite photos from any year, newest first, each with what you wrote on
/// it or the photo pass's description, and the place you named where it
/// was taken. A photo with neither still shows, by its date.
async fn photos(pool: &PgPool, now: DateTime<Utc>, tz: Tz) -> Result<Vec<Photo>> {
    let rows: Vec<(String, String, DateTime<Utc>, Option<f64>, Option<f64>, Option<String>)> = sqlx::query_as(
        "SELECT id, asset_id, occurred_at, latitude, longitude, \
           COALESCE(NULLIF(TRIM(note), ''), NULLIF(TRIM(extraction->>'description'), '')) \
         FROM data_content_photo \
         WHERE is_favorite AND deleted_at_source IS NULL AND asset_id IS NOT NULL \
         ORDER BY occurred_at DESC LIMIT $1",
    )
    .bind(MAX_PHOTOS as i64)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, asset, at, lat, lon, caption) in rows {
        let place = match (lat, lon) {
            (Some(lat), Some(lon)) => crate::api::photos::place_near(pool, lat, lon).await?.map(|p| p.name),
            _ => None,
        };
        out.push(Photo {
            caption: caption.as_deref().and_then(short_caption),
            place,
            when: photo_when(at.with_timezone(&tz).date_naive(), now.with_timezone(&tz).date_naive()),
            src: format!("/api/drive/files/{asset}/download?disposition=inline"),
            route: format!("/photo/{id}"),
        });
    }
    Ok(out)
}

/// "Nov 26" for a photo from this year, the year alone for an older one.
fn photo_when(day: NaiveDate, today: NaiveDate) -> String {
    if day.year() == today.year() { day.format("%b %-d").to_string() } else { day.year().to_string() }
}

/// Each night of the week from `since`, by the day you woke, and your
/// usual range from the nights before. None with fewer than
/// [`MIN_WINDOW_NIGHTS`] nights in the week.
async fn sleep_weeks(pool: &PgPool, since: DateTime<Utc>, now: DateTime<Utc>, tz: Tz) -> Result<Option<SleepWeeks>> {
    use crate::dayline::sleep;
    let from = since - chrono::Duration::days(USUAL_DAYS);
    let nights = sleep::full_night_per_day(sleep::nights_ending_between(pool, from, now).await?, tz);
    let start = since.with_timezone(&tz).date_naive();
    let today = now.with_timezone(&tz).date_naive();
    let hours = |n: &sleep::Night| n.asleep_minutes as f64 / 60.0;
    let window: Vec<SleepNight> =
        nights.range(start..today).map(|(d, n)| SleepNight { date: *d, hours: round1(hours(n)) }).collect();
    if window.len() < MIN_WINDOW_NIGHTS {
        return Ok(None);
    }
    let before: Vec<f64> = nights.range(..start).map(|(_, n)| hours(n)).collect();
    Ok(Some(SleepWeeks { nights: window, usual: usual_range(before) }))
}

/// The middle half of `hours`, when there are enough of them.
fn usual_range(mut hours: Vec<f64>) -> Option<UsualRange> {
    if hours.len() < USUAL_MIN_NIGHTS {
        return None;
    }
    hours.sort_by(f64::total_cmp);
    let at = |q: f64| hours[((hours.len() - 1) as f64 * q).round() as usize];
    Some(UsualRange { low: round1(at(0.25)), high: round1(at(0.75)) })
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

// ── Over the years ──────────────────────────────────────────────────────────

/// The "Over the years" side's people and places. Both read years of rows,
/// so the compose step reads them once and keeps them.
pub(crate) async fn read_years(pool: &PgPool, now: DateTime<Utc>, tz: Tz) -> Result<Years> {
    Ok(Years { people: long_people(pool, now).await?, places: return_places(pool, now, tz).await? })
}

/// People whose first message to you is at least [`LONG_YEARS`] old and
/// who wrote within [`RECENT_DAYS`]: the longest-running first, up to
/// [`MAX_LONG_PEOPLE`], then shown in name order with the year it started.
/// Never by how much you talk.
async fn long_people(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<LongPerson>> {
    let rows: Vec<(String, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT p.id, p.name, min(m.occurred_at) \
         FROM wiki_people p \
         CROSS JOIN LATERAL jsonb_array_elements_text(p.handles) AS h(handle) \
         JOIN data_communication_message m ON m.from_handle = h.handle \
         WHERE m.deleted_at_source IS NULL AND NOT m.is_group_message \
           AND p.id IS DISTINCT FROM (SELECT self_person_id FROM app_user_profile LIMIT 1) \
         GROUP BY p.id, p.name \
         HAVING min(m.occurred_at) <= $1 AND max(m.occurred_at) >= $2 \
         ORDER BY min(m.occurred_at) LIMIT $3",
    )
    .bind(now - chrono::Duration::days(365 * LONG_YEARS))
    .bind(now - chrono::Duration::days(RECENT_DAYS))
    .bind(MAX_LONG_PEOPLE as i64)
    .fetch_all(pool)
    .await?;
    let mut out: Vec<LongPerson> = rows
        .into_iter()
        .map(|(id, name, first)| LongPerson { name, route: format!("/person/{id}"), since: first.year() })
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    Ok(out)
}

/// Calendar locations you went back to in at least two different years,
/// newest first.
async fn return_places(pool: &PgPool, now: DateTime<Utc>, tz: Tz) -> Result<Vec<ReturnPlace>> {
    let rows: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT location_name, started_at FROM data_calendar_event \
         WHERE location_name IS NOT NULL AND TRIM(location_name) <> '' AND started_at < $1 \
           AND deleted_at_source IS NULL \
           AND status IS DISTINCT FROM 'cancelled' AND response_status IS DISTINCT FROM 'declined' \
         ORDER BY started_at",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    Ok(group_return_places(rows.into_iter().map(|(name, at)| (name, at.with_timezone(&tz).date_naive())).collect()))
}

/// Group calendar locations (oldest first) by place name, keep the ones
/// that span two years or more and are not routine, and say when in words.
fn group_return_places(rows: Vec<(String, NaiveDate)>) -> Vec<ReturnPlace> {
    let mut groups: BTreeMap<String, (String, Vec<NaiveDate>)> = BTreeMap::new();
    for (raw, day) in rows {
        let Some(name) = place_name(&raw) else { continue };
        let group = groups.entry(name.to_lowercase()).or_insert_with(|| (name.clone(), Vec::new()));
        // The newest spelling wins.
        group.0 = name;
        group.1.push(day);
    }
    let mut out: Vec<(NaiveDate, ReturnPlace)> = groups
        .into_values()
        .filter(|(_, days)| days.len() <= ROUTINE_EVENTS)
        .filter_map(|(name, days)| Some((*days.last()?, ReturnPlace { when: return_when(&days)?, name })))
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().take(MAX_RETURN_PLACES).map(|(_, p)| p).collect()
}

/// A calendar location as a place name: its part before the address. None
/// for a call link, a phone line or a bare street address.
fn place_name(raw: &str) -> Option<String> {
    const NOT_A_PLACE: [&str; 9] =
        ["http", "zoom", "meet.google", "teams.microsoft", "microsoft teams", "webex", "facetime", "phone call", "conference call"];
    let lower = raw.to_lowercase();
    if NOT_A_PLACE.iter().any(|w| lower.contains(w)) {
        return None;
    }
    let first = raw.split([',', '\n']).next()?.trim();
    let starts_with_digit = first.chars().next().is_some_and(|c| c.is_ascii_digit());
    (!first.is_empty() && !starts_with_digit && first.chars().count() <= 40).then(|| first.to_string())
}

/// When you went back, in words: "summers since 2021", "2022 and 2025",
/// "since 2020". None unless the days fall in two years or more.
fn return_when(days: &[NaiveDate]) -> Option<String> {
    let years: std::collections::BTreeSet<i32> = days.iter().map(|d| d.year()).collect();
    let (first, last) = (*years.first()?, *years.last()?);
    if years.len() < 2 {
        return None;
    }
    let all_in = |months: &[u32]| days.iter().all(|d| months.contains(&d.month()));
    Some(if all_in(&[6, 7, 8]) {
        format!("summers since {first}")
    } else if all_in(&[12, 1, 2]) {
        format!("winters since {first}")
    } else if years.len() == 2 {
        format!("{first} and {last}")
    } else {
        format!("since {first}")
    })
}

/// Favorite photos from any year for the compose call: the year and what
/// you wrote on it or the photo pass's description.
async fn year_photos(pool: &PgPool) -> Result<Vec<(i32, String)>> {
    let rows: Vec<(DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT occurred_at, COALESCE(NULLIF(TRIM(note), ''), TRIM(extraction->>'description')) \
         FROM data_content_photo \
         WHERE is_favorite AND deleted_at_source IS NULL \
           AND COALESCE(NULLIF(TRIM(note), ''), NULLIF(TRIM(extraction->>'description'), '')) IS NOT NULL \
         ORDER BY occurred_at DESC LIMIT $1",
    )
    .bind(MAX_YEAR_PHOTOS as i64)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().filter_map(|(at, caption)| Some((at.year(), short_caption(&caption)?))).collect())
}

/// A caption's first sentence, cut at a word near 70 characters.
fn short_caption(text: &str) -> Option<String> {
    let first = text.split(['.', '\n']).next().unwrap_or("").trim();
    if first.is_empty() {
        return None;
    }
    if first.chars().count() <= 70 {
        return Some(first.to_string());
    }
    let cut: String = first.chars().take(70).collect();
    Some(cut.rsplit_once(' ').map(|(head, _)| head).unwrap_or(&cut).to_string())
}

/// Each source the wall's rings show, from the streams that feed it.
const SOURCES: &[(&str, &str, &[&str])] = &[
    ("messages", "Messages", &["communication_message"]),
    ("calendar", "Calendar", &["calendar_event"]),
    ("health", "Health", &["health_sleep", "health_heart_rate", "health_steps", "health_workout"]),
    ("places", "Places", &["location_visit", "location_point"]),
    ("browser", "Safari", &["activity_web_browsing"]),
    ("mail", "Mail", &["communication_email"]),
    ("photos", "Photos", &["content_photo"]),
];

/// Rows that landed this recently mean a source is still arriving.
const ARRIVING_SECS: i64 = 120;

async fn sources(pool: &PgPool) -> Result<Vec<Source>> {
    let db = crate::database::Database::from_pool(pool.clone());
    let health = crate::api::stream_health::stream_health(&db).await?;
    let now = Utc::now();
    let mut out = Vec::new();
    for (id, label, streams) in SOURCES {
        let mine: Vec<_> = health.iter().filter(|h| streams.contains(&h.name.as_str()) && h.connected).collect();
        if mine.is_empty() {
            continue;
        }
        let arriving = mine.iter().any(|h| {
            h.total == 0 || h.last_ingest.is_some_and(|t| (now - t).num_seconds() < ARRIVING_SECS)
        });
        out.push(Source { id, label, state: if arriving { "reading" } else { "read" }, progress: None });
    }
    Ok(out)
}

/// What the compose step stored, for the page.
pub async fn composed(pool: &PgPool) -> Result<Compose> {
    type Row = (
        String,
        Option<String>,
        Option<String>,
        Option<NaiveDate>,
        Option<String>,
        Option<String>,
        sqlx::types::Json<Years>,
        sqlx::types::Json<Vec<crate::api::setup_wall::Receipt>>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT state, first_read_page_id, quote_text, quote_day, now_line, always_line, years, now_receipts \
         FROM app_setup_meet WHERE id = 'meet'",
    )
    .fetch_optional(pool)
    .await?;
    let Some((state, page_id, quote_text, quote_day, now_line, always_line, years, now_receipts)) = row else {
        // A pass begun before this step has no row. Its own state is done,
        // so the page shows the wall without waiting on this one.
        return Ok(Compose {
            state: "waiting".into(),
            now_line: None,
            now_receipts: Vec::new(),
            always_line: None,
            first_read: None,
            quote: None,
            tasks: BTreeMap::new(),
            discoveries: Vec::new(),
            years: Years::default(),
        });
    };
    let first_read = match page_id {
        Some(id) => sqlx::query_as::<_, (String, String)>(
            "SELECT title, content FROM app_pages WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(&id)
        .fetch_optional(pool)
        .await?
        .map(|(title, content)| FirstRead { title, route: format!("/page/{id}"), lede: lede(&content) }),
        None => None,
    };
    let quote = match (quote_text, quote_day) {
        (Some(text), Some(day)) => Some(Quote {
            text,
            route: format!("/day/day_{}", day.format("%Y-%m-%d")),
            label: format!("From your {} page", day.weekday_name()),
        }),
        _ => None,
    };
    let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT p.suggestion_id, p.id, p.title, p.from_route, p.from_label FROM app_setup_task_proposals p \
         JOIN app_project_suggestions s ON s.id = p.suggestion_id \
         WHERE s.status = 'open' ORDER BY p.suggestion_id, p.position",
    )
    .fetch_all(pool)
    .await?;
    let mut tasks: BTreeMap<String, Vec<TaskProposal>> = BTreeMap::new();
    for (suggestion, id, title, from_route, from_label) in rows {
        tasks.entry(suggestion).or_default().push(TaskProposal { id, title, from_route, from_label });
    }
    let discoveries = sqlx::query_as::<_, (String, String, String, Vec<String>)>(
        "SELECT id, title, line, routes FROM app_setup_discoveries ORDER BY position",
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(id, title, line, routes)| Discovery { id, title, line, routes })
    .collect();
    Ok(Compose { state, now_line, now_receipts: now_receipts.0, always_line, first_read, quote, tasks, discoveries, years: years.0 })
}

/// A page's first paragraph as plain text, for the card under the title,
/// cut at a word near [`LEDE_CHARS`].
fn lede(content: &str) -> String {
    let text = crate::api::day_memory::plain(crate::api::day_memory::abstract_of(content));
    let text = text.trim();
    if text.chars().count() <= LEDE_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(LEDE_CHARS).collect();
    format!("{}…", cut.rsplit_once(' ').map(|(head, _)| head).unwrap_or(&cut))
}

trait WeekdayName {
    fn weekday_name(&self) -> &'static str;
}

impl WeekdayName for NaiveDate {
    fn weekday_name(&self) -> &'static str {
        match self.weekday() {
            chrono::Weekday::Mon => "Monday",
            chrono::Weekday::Tue => "Tuesday",
            chrono::Weekday::Wed => "Wednesday",
            chrono::Weekday::Thu => "Thursday",
            chrono::Weekday::Fri => "Friday",
            chrono::Weekday::Sat => "Saturday",
            chrono::Weekday::Sun => "Sunday",
        }
    }
}

// ── The pass's rows ─────────────────────────────────────────────────────────

/// A new pass starts this step over: waiting, with nothing stored.
pub async fn reset(tx: &mut sqlx::PgConnection) -> Result<()> {
    sqlx::query("DELETE FROM app_setup_task_proposals").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM app_setup_discoveries").execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO app_setup_meet (id, state) VALUES ('meet', 'waiting') \
         ON CONFLICT (id) DO UPDATE SET state = 'waiting', outcome = NULL, first_read_page_id = NULL, \
           quote_text = NULL, quote_day = NULL, now_line = NULL, always_line = NULL, years = '{}', now_receipts = '[]', \
           started_at = now(), ended_at = NULL, discoveries_started_at = NULL, discoveries_ended_at = NULL",
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

async fn state(pool: &PgPool) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT state FROM app_setup_meet WHERE id = 'meet'").fetch_optional(pool).await?)
}

async fn end(pool: &PgPool, state: &str, outcome: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE app_setup_meet SET state = $1, outcome = $2, ended_at = now() WHERE id = 'meet'")
        .bind(state)
        .bind(outcome)
        .execute(pool)
        .await?;
    Ok(())
}

// ── The compose step ────────────────────────────────────────────────────────

/// A written day of the pass, with its page.
#[derive(Debug, Clone)]
struct DayPage {
    date: NaiveDate,
    title: String,
    content: String,
}

async fn day_pages(pool: &PgPool) -> Result<Vec<DayPage>> {
    let rows: Vec<(NaiveDate, String, String)> = sqlx::query_as(
        "SELECT d.date, p.title, p.content FROM app_setup_pass_days d \
         JOIN wiki_days w ON w.date = d.date \
         JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = w.id \
         JOIN app_pages p ON p.id = a.page_id AND p.deleted_at IS NULL \
         WHERE TRIM(p.content) <> '' ORDER BY d.date",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(date, title, content)| DayPage { date, title, content }).collect())
}

/// What the compose call reads, with the handle each line carries.
struct Input {
    days: Vec<DayPage>,
    findings: Vec<String>,
    projects: Vec<Project>,
    years: Years,
    /// Favorite photos from any year: the year and its caption.
    photos: Vec<(i32, String)>,
}

struct Project {
    id: String,
    name: String,
    brief: String,
    /// Evidence lines with a route: (text, route).
    evidence: Vec<(String, String)>,
}

impl Input {
    fn digest(&self) -> String {
        let mut out = String::from("<days>\n");
        for (i, d) in self.days.iter().enumerate() {
            let text: String = crate::api::day_memory::plain(&d.content).chars().take(DAY_CHARS).collect();
            out.push_str(&format!("[d{}] {} ({}). {}\n{}\n\n", i + 1, d.date, d.date.weekday_name(), d.title, text));
        }
        out.push_str("</days>\n<findings>\n");
        for (i, f) in self.findings.iter().enumerate() {
            out.push_str(&format!("[f{}] {}\n", i + 1, f));
        }
        out.push_str("</findings>\n<projects>\n");
        for (i, t) in self.projects.iter().enumerate() {
            out.push_str(&format!("[s{}] {}: {}\n", i + 1, t.name, t.brief));
            for (j, (text, _)) in t.evidence.iter().enumerate() {
                out.push_str(&format!("  [s{}.e{}] {}\n", i + 1, j + 1, text));
            }
        }
        out.push_str("</projects>\n<years>\n");
        for (i, line) in self.year_lines().iter().enumerate() {
            out.push_str(&format!("[y{}] {}\n", i + 1, line));
        }
        out.push_str("</years>\n");
        out
    }

    /// The longer history, one line each: people, then places, then photos.
    fn year_lines(&self) -> Vec<String> {
        let people = self.years.people.iter().map(|p| format!("{}: messages since {}", p.name, p.since));
        let places = self.years.places.iter().map(|p| format!("{}: on your calendar, {}", p.name, p.when));
        let photos = self.photos.iter().map(|(year, caption)| format!("A favorite photo from {year}: {caption}"));
        people.chain(places).chain(photos).collect()
    }
}

async fn gather(pool: &PgPool, tz: Tz, years: Years) -> Result<Input> {
    let days = day_pages(pool).await?;
    let findings = crate::api::findings::setup_findings(pool, tz).await?.into_iter().map(|f| f.sentence).collect();
    let projects = crate::api::project_suggestions::list_open(pool)
        .await?
        .into_iter()
        .map(|s| Project {
            id: s.id,
            name: s.name,
            brief: s.brief,
            evidence: s.evidence.into_iter().filter_map(|e| Some((e.text, e.route?))).collect(),
        })
        .collect();
    let photos = year_photos(pool).await?;
    Ok(Input { days, findings, projects, years, photos })
}

/// The pass's last step: read the longer history, then write the two
/// sentences, the first read, the quote and the first tasks, once. A pass
/// from before this step has no row, and nothing runs.
pub async fn compose(pool: &PgPool, tz: Tz) -> Result<()> {
    match state(pool).await?.as_deref() {
        Some("waiting") | Some("running") => {}
        _ => return Ok(()),
    }
    // Read in code, so the "Over the years" side stands whatever the call
    // below does.
    let years = read_years(pool, Utc::now(), tz).await?;
    sqlx::query("UPDATE app_setup_meet SET years = $1 WHERE id = 'meet'")
        .bind(sqlx::types::Json(&years))
        .execute(pool)
        .await?;
    if crate::api::setup_pass::at_limit(pool).await? {
        return end(pool, "skipped", Some("setup_limit")).await;
    }
    sqlx::query("UPDATE app_setup_meet SET state = 'running' WHERE id = 'meet'").execute(pool).await?;

    let input = gather(pool, tz, years).await?;
    if input.days.len() < MIN_DAYS_FOR_READ && input.projects.is_empty() {
        tracing::info!(days = input.days.len(), "setup meet: too little to compose from - no model call");
        return end(pool, "skipped", Some("thin")).await;
    }
    let digest = input.digest();
    let mut reply = None;
    for attempt in 1..=2 {
        match crate::virtues_api::completion::system_completion(
            pool,
            ModelSlot::Standard,
            FEATURE,
            SYSTEM_PROMPT,
            &digest,
            crate::virtues_api::request::Thinking::Low,
            0.4,
        )
        .await
        {
            Ok(raw) => match parse_reply(&raw) {
                Some(r) => {
                    reply = Some(r);
                    break;
                }
                None => tracing::warn!(attempt, "setup meet: the reply was not the JSON asked for"),
            },
            Err(e) => tracing::warn!(attempt, error = %e, "setup meet: the compose call failed"),
        }
    }
    let Some(reply) = reply else {
        return end(pool, "skipped", Some("failed")).await;
    };
    let checked = check(reply, &input);
    store(pool, &input, checked).await?;
    tracing::info!("setup meet: composed");
    Ok(())
}

const SYSTEM_PROMPT: &str = r#"You read what one person's server made in its first pass over their last week, with a little of their longer history, and write a few small things for the page that closes their setup, called Meet yourself.

Each line in the digest starts with a handle in brackets: days [d1], findings [f1], suggested projects [s1], each project's evidence [s1.e1], and the longer history [y1]. Cite by handle only, and only handles that are in the digest. Never describe anything the cited lines do not show.

1. now: one sentence that starts "Right now you're" and says what this person's life is about this week, with the specific things in it: what they are in the middle of, where their days went. 30 words at most. Cite what it rests on, preferring a project's evidence lines ([s1.e2]) over whole days, since the page shows each cited record beside the sentence.
2. always: one sentence that starts "For years:" and names the people, places or habits that run through the [y] lines. 25 words at most. Cite the [y] lines it rests on. Return null if there are no [y] lines or nothing clear runs through them.
3. first_read: what this week was like, written to the person as "you". A title of four to ten words, sentence case, with no period. Then two or three short paragraphs, 220 words at most in all. Each paragraph cites the days or findings it rests on. Be plain, warm and specific, and do not flatter. If the digest has fewer than three days, return null for first_read.
4. quote: one sentence copied exactly, character for character, from one day's text: a vivid, ordinary moment, never a judgment of the person. Give the day's handle and the sentence. Return null if none fits.
5. tasks: for each project, up to three first steps the person could take next, each resting on one evidence line of that same project. A title of two to eight words that starts with a verb, sentence case, with no period. No dates, deadlines or reminders. Leave a project without tasks when nothing is clear.

Never count or rank anything the person did: no "three times", "most days", "every night" or "more than ever". Leave out health conditions, intimacy, grief, family conflict, money trouble and habits someone might be trying to change, even if a day mentions them. No em dashes and no emoji.

Reply with JSON only, in this shape:
{"now":{"text":"Right now you're ...","cite":["d2","s1"]},"always":{"text":"For years: ...","cite":["y1","y3"]},"first_read":{"title":"...","paragraphs":[{"text":"...","cite":["d2","f1"]}]},"quote":{"day":"d3","text":"..."},"tasks":[{"project":"s1","title":"...","from":"s1.e2"}]}"#;

#[derive(Debug, Default, Deserialize)]
struct Reply {
    #[serde(default)]
    now: Option<LineReply>,
    #[serde(default)]
    always: Option<LineReply>,
    #[serde(default)]
    first_read: Option<ReadReply>,
    #[serde(default)]
    quote: Option<QuoteReply>,
    #[serde(default)]
    tasks: Vec<TaskReply>,
}

#[derive(Debug, Deserialize)]
struct LineReply {
    #[serde(default)]
    text: String,
    #[serde(default)]
    cite: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct ReadReply {
    #[serde(default)]
    title: String,
    #[serde(default)]
    paragraphs: Vec<ParagraphReply>,
}

#[derive(Debug, Deserialize)]
struct ParagraphReply {
    #[serde(default)]
    text: String,
    #[serde(default)]
    cite: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct QuoteReply {
    #[serde(default)]
    day: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
struct TaskReply {
    #[serde(default)]
    project: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    from: String,
}

/// The JSON object in a reply, fences and all around it.
fn parse_reply(raw: &str) -> Option<Reply> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str(raw.get(s..=e)?).ok()
}

/// What passed the checks, ready to store.
#[derive(Debug, Default, PartialEq)]
struct Checked {
    /// The sentence about now, and the one about the years.
    now_line: Option<String>,
    /// The records the sentence about now cites, in order.
    now_receipts: Vec<crate::api::setup_wall::Receipt>,
    always_line: Option<String>,
    /// Title, and paragraphs with the day indexes each cites.
    read: Option<(String, Vec<(String, Vec<usize>)>)>,
    /// The day index and the sentence.
    quote: Option<(usize, String)>,
    /// Project index, title, evidence index.
    tasks: Vec<(usize, String, usize)>,
}

/// A handle's text without its brackets: `[d3]` and `d3` alike.
fn handle(v: &Value) -> Option<String> {
    v.as_str().map(|s| s.trim().trim_matches(['[', ']']).to_string())
}

/// A UI string the model wrote, with its spaces folded and em dashes made
/// hyphens.
fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").replace(" — ", " - ").replace('—', "-")
}

/// A line that counts or ranks what the person did.
fn counts(text: &str) -> bool {
    static COUNTS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b(\d+|one|two|three|four|five|six|seven|eight|nine|ten|dozens? of|several) (times|messages|emails|texts|calls|people|places|visits|nights|workouts|runs)\b|\b(once|twice|every (day|night|morning|week)|most days|more than ever)\b",
        )
        .expect("static regex")
    });
    COUNTS.is_match(text)
}

fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Keep each part of the reply every check passes. A cited handle must be
/// one the digest showed; the quote must be in its day's text word for
/// word; a task must rest on its own project's evidence.
fn check(reply: Reply, input: &Input) -> Checked {
    let day_of = |h: &str| h.strip_prefix('d').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=input.days.len()).contains(n)).map(|n| n - 1);
    let finding_ok = |h: &str| h.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| (1..=input.findings.len()).contains(&n));

    let mut out = Checked::default();

    let project_ok = |h: &str| h.strip_prefix('s').and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| (1..=input.projects.len()).contains(&n));
    let year_count = input.year_lines().len();
    let year_ok = |h: &str| h.strip_prefix('y').and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| (1..=year_count).contains(&n));
    let evidence_of = |h: &str| -> Option<(usize, usize)> {
        let (t, e) = h.strip_prefix('s')?.split_once(".e")?;
        let (t, e) = (t.parse::<usize>().ok()?.checked_sub(1)?, e.parse::<usize>().ok()?.checked_sub(1)?);
        (t < input.projects.len() && e < input.projects[t].evidence.len()).then_some((t, e))
    };
    if let Some(line) = reply.now {
        let cited: Vec<String> = line.cite.iter().filter_map(handle).collect();
        out.now_line = checked_line(line, "Right now", 30, &|h| {
            day_of(h).is_some() || finding_ok(h) || project_ok(h) || evidence_of(h).is_some()
        });
        if out.now_line.is_some() {
            out.now_receipts = now_receipts(&cited, input, &day_of, &evidence_of);
        }
    }
    out.always_line = reply.always.and_then(|l| checked_line(l, "For years", 25, &year_ok));

    if input.days.len() >= MIN_DAYS_FOR_READ {
        if let Some(read) = reply.first_read {
            let title = tidy(&read.title).trim_end_matches('.').to_string();
            let mut paragraphs = Vec::new();
            let mut words = 0;
            // A paragraph that fails a check is dropped and the next one
            // tried, up to three kept.
            for p in read.paragraphs {
                if paragraphs.len() == 3 {
                    break;
                }
                let text = tidy(&p.text);
                let cited: Vec<String> = p.cite.iter().filter_map(handle).collect();
                let days: Vec<usize> = cited.iter().filter_map(|h| day_of(h)).collect();
                let rests = !days.is_empty() || cited.iter().any(|h| finding_ok(h));
                let all_known = cited.iter().all(|h| day_of(h).is_some() || finding_ok(h));
                if text.is_empty() || !rests || !all_known || counts(&text) || words + word_count(&text) > MAX_READ_WORDS {
                    continue;
                }
                words += word_count(&text);
                paragraphs.push((text, days));
            }
            let title_words = word_count(&title);
            if !paragraphs.is_empty() && (3..=12).contains(&title_words) && !counts(&title) {
                out.read = Some((title, paragraphs));
            }
        }
    }

    if let Some(q) = reply.quote {
        let text = tidy(&q.text);
        let day = day_of(q.day.trim().trim_matches(['[', ']']));
        if let Some(d) = day {
            let page = tidy(&crate::api::day_memory::plain(&input.days[d].content));
            let len = text.chars().count();
            if (20..=220).contains(&len) && page.contains(&text) && !counts(&text) {
                out.quote = Some((d, text));
            }
        }
    }

    let mut per_project: HashMap<usize, Vec<String>> = HashMap::new();
    for t in reply.tasks {
        let Some(project) = t
            .project
            .trim()
            .trim_matches(['[', ']'])
            .strip_prefix('s')
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|n| (1..=input.projects.len()).contains(n))
            .map(|n| n - 1)
        else {
            continue;
        };
        let from = t.from.trim().trim_matches(['[', ']']);
        let Some(evidence) = from
            .strip_prefix(&format!("s{}.e", project + 1))
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|n| (1..=input.projects[project].evidence.len()).contains(n))
            .map(|n| n - 1)
        else {
            continue;
        };
        let title = tidy(&t.title).trim_end_matches('.').to_string();
        let words = word_count(&title);
        let kept = per_project.entry(project).or_default();
        if !(2..=8).contains(&words) || title.chars().count() > 70 || counts(&title) || kept.len() >= MAX_TASKS {
            continue;
        }
        if kept.iter().any(|k| k.eq_ignore_ascii_case(&title)) {
            continue;
        }
        kept.push(title.clone());
        out.tasks.push((project, title, evidence));
    }
    out
}

/// One of the two sentences, kept when it starts as asked, is short, counts
/// nothing, and cites only handles `known` accepts (at least one).
fn checked_line(line: LineReply, starts: &str, max_words: usize, known: &dyn Fn(&str) -> bool) -> Option<String> {
    let text = tidy(&line.text);
    let cited: Vec<String> = line.cite.iter().filter_map(handle).collect();
    let words = word_count(&text);
    let ok = text.starts_with(starts)
        && (6..=max_words).contains(&words)
        && text.chars().count() <= 220
        && !counts(&text)
        && !cited.is_empty()
        && cited.iter().all(|h| known(h));
    ok.then_some(text)
}

/// The first read as a page: its paragraphs, each followed by links to the
/// days it rests on.
fn page_content(paragraphs: &[(String, Vec<usize>)], days: &[DayPage]) -> String {
    paragraphs
        .iter()
        .map(|(text, cited)| {
            let mut seen = HashSet::new();
            let links: Vec<String> = cited
                .iter()
                .filter(|d| seen.insert(**d))
                .map(|d| {
                    let day = &days[*d];
                    format!("[{}](/day/day_{})", day.date.weekday_name(), day.date.format("%Y-%m-%d"))
                })
                .collect();
            if links.is_empty() { text.clone() } else { format!("{text} ({})", links.join(", ")) }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The records a sentence's citations name, at most [`MAX_RECEIPTS`], each
/// once: a day page for a day, a project's evidence for a project (its first
/// line) or for one of its lines. A finding has no record of its own and
/// shows as its own card.
fn now_receipts(
    cited: &[String],
    input: &Input,
    day_of: &dyn Fn(&str) -> Option<usize>,
    evidence_of: &dyn Fn(&str) -> Option<(usize, usize)>,
) -> Vec<crate::api::setup_wall::Receipt> {
    let mut out: Vec<crate::api::setup_wall::Receipt> = Vec::new();
    for h in cited {
        let receipt = if let Some(d) = day_of(h) {
            let day = &input.days[d];
            Some(crate::api::setup_wall::Receipt {
                label: format!("Day page · {}", day.date.weekday_name()),
                text: String::new(),
                route: format!("/day/day_{}", day.date.format("%Y-%m-%d")),
            })
        } else {
            evidence_of(h)
                .or_else(|| {
                    let t = h.strip_prefix('s')?.parse::<usize>().ok()?.checked_sub(1)?;
                    (t < input.projects.len() && !input.projects[t].evidence.is_empty()).then_some((t, 0))
                })
                .map(|(t, e)| {
                    let (text, route) = &input.projects[t].evidence[e];
                    crate::api::setup_wall::receipt_for(route, text)
                })
        };
        if let Some(r) = receipt {
            if !out.iter().any(|o| o.route == r.route) {
                out.push(r);
            }
        }
        if out.len() == MAX_RECEIPTS {
            break;
        }
    }
    out
}

/// An evidence line as a task's "from" label, cut at a word near 60
/// characters.
fn from_label(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= 60 {
        return text.to_string();
    }
    let cut: String = text.chars().take(60).collect();
    cut.rsplit_once(' ').map(|(head, _)| head).unwrap_or(&cut).to_string()
}

async fn store(pool: &PgPool, input: &Input, checked: Checked) -> Result<()> {
    let page_id = match &checked.read {
        Some((title, paragraphs)) => {
            let page = crate::api::pages::create_page(
                pool,
                crate::api::pages::CreatePageRequest {
                    title: title.clone(),
                    content: page_content(paragraphs, &input.days),
                    project_id: None,
                    icon: None,
                    icon_color: None,
                    cover_url: None,
                    tags: None,
                    format: None,
                },
            )
            .await?;
            Some(page.id)
        }
        None => None,
    };
    let (quote_text, quote_day) = match &checked.quote {
        Some((d, text)) => (Some(text.clone()), Some(input.days[*d].date)),
        None => (None, None),
    };
    let mut tx = pool.begin().await?;
    for (position, (project, title, evidence)) in checked.tasks.iter().enumerate() {
        let t = &input.projects[*project];
        let (text, route) = &t.evidence[*evidence];
        let id = crate::ids::generate_id("stask", &[&t.id, title, &position.to_string()]);
        sqlx::query(
            "INSERT INTO app_setup_task_proposals (id, suggestion_id, title, from_route, from_label, position) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(&t.id)
        .bind(title)
        .bind(route)
        .bind(from_label(text))
        .bind(position as i32)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE app_setup_meet SET state = 'done', outcome = NULL, first_read_page_id = $1, quote_text = $2, \
           quote_day = $3, now_line = $4, always_line = $5, now_receipts = $6, ended_at = now() WHERE id = 'meet'",
    )
    .bind(page_id)
    .bind(quote_text)
    .bind(quote_day)
    .bind(&checked.now_line)
    .bind(&checked.always_line)
    .bind(sqlx::types::Json(&checked.now_receipts))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Saying yes to a suggestion from Meet yourself: make the first tasks the
/// person kept, in the new project. The proposals are used up, so a second
/// yes makes no second set.
pub async fn accept_tasks(pool: &PgPool, suggestion_id: &str, project_id: &str, task_ids: &[String]) -> Result<usize> {
    if task_ids.is_empty() {
        return Ok(0);
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT title, from_route FROM app_setup_task_proposals \
         WHERE suggestion_id = $1 AND id = ANY($2) ORDER BY position",
    )
    .bind(suggestion_id)
    .bind(task_ids)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let tasks = rows
        .into_iter()
        .map(|(title, from_route)| crate::api::tasks::NewTask {
            title,
            project_id: Some(project_id.to_string()),
            source_url: Some(from_route),
            ..Default::default()
        })
        .collect();
    let made = crate::api::tasks::create_tasks(
        pool,
        tasks,
        crate::api::tasks::Origin::Owner,
        &crate::api::tasks::Writer::owner(),
    )
    .await?;
    sqlx::query("DELETE FROM app_setup_task_proposals WHERE suggestion_id = $1")
        .bind(suggestion_id)
        .execute(pool)
        .await?;
    Ok(made.len())
}

// ── The skill's discoveries ─────────────────────────────────────────────────

/// The shipped `meet-yourself` skill (`skills/meet-yourself/SKILL.md`).
pub const SKILL_ID: &str = "meet-yourself";
/// The skill runs only when the pass wrote at least this many days.
const MIN_DAYS_FOR_SKILL: usize = 5;
/// The skill's limit per run, as its SKILL.md sets it. The pass starts the
/// skill only with this much left under its own limit.
const SKILL_RUN_MICROS: i64 = 400_000;
const MAX_DISCOVERIES: usize = 4;
const MAX_ROUTES: usize = 4;

/// A card the skill found, before its routes are checked.
#[derive(Debug, Clone, PartialEq)]
struct Card {
    title: String,
    line: String,
    routes: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct CardsReply {
    #[serde(default)]
    cards: Vec<CardReply>,
}

#[derive(Debug, Deserialize)]
struct CardReply {
    #[serde(default)]
    title: String,
    #[serde(default)]
    line: String,
    #[serde(default)]
    routes: Vec<Value>,
}

/// After the compose step: run the skill once, check its cards and store
/// the ones that pass. However the run ends, it is marked ended, so the
/// pass can finish. A failed run leaves the wall as the compose step made
/// it.
pub async fn discover(pool: &PgPool, tz: Tz) -> Result<()> {
    let row: Option<(String, Option<DateTime<Utc>>, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT state, discoveries_started_at, discoveries_ended_at FROM app_setup_meet WHERE id = 'meet'",
    )
    .fetch_optional(pool)
    .await?;
    match row {
        Some((state, None, _)) if state == "done" => {}
        // A run that a restart cut off stored nothing, and is not run again.
        Some((_, Some(_), None)) => return end_discoveries(pool).await,
        _ => return Ok(()),
    }
    let input = gather(pool, tz, Years::default()).await?;
    if input.days.len() < MIN_DAYS_FOR_SKILL {
        tracing::info!(days = input.days.len(), "setup meet: too few days for the skill");
        return Ok(());
    }
    if !crate::api::setup_pass::has_room(pool, SKILL_RUN_MICROS).await? {
        tracing::info!("setup meet: no room under the pass's limit for the skill");
        return Ok(());
    }
    sqlx::query("UPDATE app_setup_meet SET discoveries_started_at = now() WHERE id = 'meet'").execute(pool).await?;
    let stored = match run_skill(pool, &input).await {
        Ok(cards) => store_discoveries(pool, &cards).await,
        Err(e) => Err(e),
    };
    end_discoveries(pool).await?;
    stored
}

async fn end_discoveries(pool: &PgPool) -> Result<()> {
    sqlx::query("UPDATE app_setup_meet SET discoveries_ended_at = now() WHERE id = 'meet'").execute(pool).await?;
    Ok(())
}

async fn run_skill(pool: &PgPool, input: &Input) -> Result<Vec<Card>> {
    let first_read: Option<String> = sqlx::query_scalar(
        "SELECT p.title FROM app_setup_meet m JOIN app_pages p ON p.id = m.first_read_page_id \
         WHERE m.id = 'meet' AND p.deleted_at IS NULL",
    )
    .fetch_optional(pool)
    .await?;
    let deps = crate::skill_runner::RunnerDeps { db: pool.clone(), yjs: crate::server::yjs::YjsState::new(pool.clone()) };
    let payload = serde_json::json!({ "message": skill_brief(input, first_read.as_deref()) });
    let result = crate::skill_runner::run_skill(&deps, SKILL_ID, "message", Some(&payload)).await?;
    if result.status != crate::skill_runner::SkillRunStatus::Success {
        tracing::warn!(status = ?result.status, error = ?result.error, "setup meet: the skill did not finish");
        return Ok(Vec::new());
    }
    let Some(reply) = parse_cards(&result.summary) else {
        tracing::warn!("setup meet: the skill's last message was not the JSON asked for");
        return Ok(Vec::new());
    };
    let mut taken: HashSet<String> = input.projects.iter().map(|t| t.name.to_lowercase()).collect();
    taken.extend(input.days.iter().map(|d| d.title.to_lowercase()));
    taken.extend(first_read.iter().map(|t| t.to_lowercase()));
    let cards = shape_cards(reply, &taken);
    keep_real_routes(pool, cards).await
}

/// What the page already shows, so the skill repeats none of it.
fn skill_brief(input: &Input, first_read: Option<&str>) -> String {
    let (from, to) = match (input.days.first(), input.days.last()) {
        (Some(a), Some(b)) => (a.date, b.date),
        _ => return String::new(),
    };
    let mut out = format!("The week: {from} to {to}.\n\nThe page already shows:\n<days>\n");
    for d in &input.days {
        out.push_str(&format!("- {} ({}): {}\n", d.date, d.date.weekday_name(), d.title));
    }
    out.push_str("</days>\n<findings>\n");
    for f in &input.findings {
        out.push_str(&format!("- {f}\n"));
    }
    out.push_str("</findings>\n<projects>\n");
    for t in &input.projects {
        out.push_str(&format!("- {}: {}\n", t.name, t.brief));
    }
    out.push_str("</projects>\n");
    if let Some(title) = first_read {
        out.push_str(&format!("<first_read>{title}</first_read>\n"));
    }
    out
}

/// The JSON object in the skill's last message.
fn parse_cards(raw: &str) -> Option<CardsReply> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str(raw.get(s..=e)?).ok()
}

/// The cards every check passes, before their routes are looked up: a
/// short title the page doesn't already show, one plain sentence, no count
/// or ranking, and at least one record route.
fn shape_cards(reply: CardsReply, taken: &HashSet<String>) -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    for c in reply.cards {
        if out.len() == MAX_DISCOVERIES {
            break;
        }
        let title = tidy(&c.title).trim_end_matches('.').to_string();
        let line = tidy(&c.line);
        let title_words = word_count(&title);
        let line_words = word_count(&line);
        if !(2..=10).contains(&title_words) || title.chars().count() > 80 {
            continue;
        }
        if !(3..=32).contains(&line_words) || line.chars().count() > 240 {
            continue;
        }
        if counts(&title) || counts(&line) || taken.contains(&title.to_lowercase()) {
            continue;
        }
        if out.iter().any(|k| k.title.eq_ignore_ascii_case(&title)) {
            continue;
        }
        let mut routes: Vec<String> = Vec::new();
        for r in c.routes.iter().filter_map(Value::as_str) {
            let r = r.trim();
            if crate::api::record_refs::record_table(r).is_some() && r.starts_with("/record/") && !routes.iter().any(|k| k == r) {
                routes.push(r.to_string());
            }
        }
        routes.truncate(MAX_ROUTES);
        if routes.is_empty() {
            continue;
        }
        out.push(Card { title, line, routes });
    }
    out
}

/// Each card with only the routes whose record exists. A card left with
/// none is dropped.
async fn keep_real_routes(pool: &PgPool, cards: Vec<Card>) -> Result<Vec<Card>> {
    let records: Vec<(String, String)> =
        cards.iter().flat_map(|c| c.routes.iter().filter_map(|r| crate::api::record_refs::record_table(r))).collect();
    let found = crate::api::record_refs::record_facts(pool, &records).await?;
    Ok(cards
        .into_iter()
        .filter_map(|mut c| {
            c.routes.retain(|r| crate::api::record_refs::record_table(r).is_some_and(|k| found.contains_key(&k)));
            (!c.routes.is_empty()).then_some(c)
        })
        .collect())
}

async fn store_discoveries(pool: &PgPool, cards: &[Card]) -> Result<()> {
    let mut tx = pool.begin().await?;
    for (position, c) in cards.iter().enumerate() {
        let id = crate::ids::generate_id("sdisc", &[&c.title, &position.to_string()]);
        sqlx::query(
            "INSERT INTO app_setup_discoveries (id, title, line, routes, position) VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(&c.title)
        .bind(&c.line)
        .bind(&c.routes)
        .bind(position as i32)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    tracing::info!(cards = cards.len(), "setup meet: the skill's cards are stored");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Input {
        let day = |d: &str, title: &str, content: &str| DayPage {
            date: NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap(),
            title: title.into(),
            content: content.into(),
        };
        Input {
            days: vec![
                day("2030-03-01", "A slow Friday", "You walked the river path before nine. The light on the water was the best part of the day."),
                day("2030-03-02", "The market", "You went to the Saturday market with Nick and bought too many lemons."),
                day("2030-03-03", "Packing", "Boxes all afternoon, then pizza with David Okafor."),
            ],
            findings: vec!["You sleep longer after an early walk.".into()],
            projects: vec![Project {
                id: "tsug_move".into(),
                name: "Moving house".into(),
                brief: "Boxes and a lease.".into(),
                evidence: vec![
                    ("Mar 1, to Nick: can you help with the couch?".into(), "/record/communication_message/m1".into()),
                    ("Lease draft from the landlord".into(), "/record/communication_email/e1".into()),
                ],
            }],
            years: Years {
                people: vec![LongPerson { name: "Nick".into(), route: "/person/person_n".into(), since: 2014 }],
                places: vec![ReturnPlace { name: "Café Rosa".into(), when: "since 2021".into() }],
            },
            photos: vec![(2026, "A canoe on a still lake at dawn".into())],
        }
    }

    fn reply(json: &str) -> Reply {
        parse_reply(json).expect("valid reply")
    }

    #[test]
    fn the_digest_gives_every_line_a_handle() {
        let d = input().digest();
        assert!(d.contains("[d1] 2030-03-01 (Friday). A slow Friday"));
        assert!(d.contains("[f1] You sleep longer after an early walk."));
        assert!(d.contains("[s1] Moving house: Boxes and a lease."));
        assert!(d.contains("  [s1.e2] Lease draft from the landlord"));
    }

    #[test]
    fn checks_keep_only_what_rests_on_the_digest() {
        let r = reply(
            r#"```json
{"first_read":{"title":"A week of walks and boxes","paragraphs":[
  {"text":"You started your days on the river path.","cite":["d1","f1"]},
  {"text":"Invented paragraph.","cite":["d9"]},
  {"text":"You texted Nick five times about the couch.","cite":["d2"]},
  {"text":"The weekend went to the market and to packing.","cite":["[d2]","d3"]}
]},
"quote":{"day":"d1","text":"The light on the water was the best part of the day."},
"tasks":[
  {"project":"s1","title":"Ask Nick about the couch","from":"s1.e1"},
  {"project":"s1","title":"Sign the lease","from":"s1.e2"},
  {"project":"s1","title":"Rent a van","from":"s2.e1"},
  {"project":"s9","title":"Do something","from":"s9.e1"},
  {"project":"s1","title":"Go","from":"s1.e1"}
]}
```"#,
        );
        let c = check(r, &input());
        let (title, paragraphs) = c.read.expect("a first read");
        assert_eq!(title, "A week of walks and boxes");
        let texts: Vec<&str> = paragraphs.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(texts, ["You started your days on the river path.", "The weekend went to the market and to packing."]);
        assert_eq!(paragraphs[1].1, [1, 2]);
        assert_eq!(c.quote, Some((0, "The light on the water was the best part of the day.".into())));
        let tasks: Vec<&str> = c.tasks.iter().map(|(_, t, _)| t.as_str()).collect();
        assert_eq!(tasks, ["Ask Nick about the couch", "Sign the lease"], "other projects' evidence, unknown projects and one-word titles are dropped");
    }

    #[test]
    fn a_quote_must_be_in_its_day_word_for_word() {
        let r = reply(r#"{"quote":{"day":"d1","text":"The light on the water was the very best part."}}"#);
        assert_eq!(check(r, &input()).quote, None);
    }

    #[test]
    fn too_few_days_write_no_first_read() {
        let mut few = input();
        few.days.truncate(2);
        let r = reply(r#"{"first_read":{"title":"A week of walks and boxes","paragraphs":[{"text":"You walked.","cite":["d1"]}]}}"#);
        assert_eq!(check(r, &few).read, None);
    }

    #[test]
    fn counting_is_caught() {
        assert!(counts("You texted Nick five times."));
        assert!(counts("You ran 3 runs this week."));
        assert!(counts("You walked every morning."));
        assert!(!counts("You walked the river path before nine."));
        assert!(!counts("A week of walks and boxes"));
    }

    #[test]
    fn the_page_links_the_days_each_paragraph_rests_on() {
        let days = input().days;
        let content = page_content(&[("You walked.".into(), vec![0, 0]), ("You packed.".into(), vec![])], &days);
        assert_eq!(content, "You walked. ([Friday](/day/day_2030-03-01))\n\nYou packed.");
    }

    #[test]
    fn captions_and_labels_are_cut_at_a_word() {
        assert_eq!(short_caption("Friends at a long table by candlelight. A second sentence.").as_deref(), Some("Friends at a long table by candlelight"));
        assert_eq!(short_caption("   "), None);
        let long = "A very long evidence line that goes on and on past the sixty character mark for sure";
        let label = from_label(long);
        assert!(label.chars().count() <= 60 && long.starts_with(&label) && !label.ends_with(' '));
    }

    #[test]
    fn the_skill_cards_keep_only_what_passes() {
        let reply = parse_cards(
            r#"Here is what I found.
{"cards":[
  {"title":"Back to the corner bakery","line":"You went back to the bakery on Elm Street on both weekends.","routes":["/record/location_visit/v1","/record/location_visit/v1","/record/location_visit/v2"]},
  {"title":"Moving house","line":"You spent the weekend packing boxes for the move.","routes":["/record/calendar_event/c1"]},
  {"title":"Calls with David","line":"You called David Okafor five times this week.","routes":["/record/communication_message/m1"]},
  {"title":"A first swim of the year","line":"You swam at the lake for the first time this spring.","routes":["/day/day_2030-03-02"]},
  {"title":"back to the corner bakery","line":"You went back to the bakery again on Sunday morning.","routes":["/record/location_visit/v3"]},
  {"title":"Seed orders","line":"You ordered tomato and basil seeds for the garden.","routes":["/record/communication_email/e9"]}
]}"#,
        )
        .expect("the JSON in the last message");
        let taken: HashSet<String> = ["moving house".to_string()].into();
        let cards = shape_cards(reply, &taken);
        let titles: Vec<&str> = cards.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Back to the corner bakery", "Seed orders"], "what the page shows, counts, day routes and repeats are dropped");
        assert_eq!(cards[0].routes, ["/record/location_visit/v1", "/record/location_visit/v2"]);
    }

    #[test]
    fn the_brief_lists_what_the_page_shows() {
        let brief = skill_brief(&input(), Some("A week of walks and boxes"));
        assert!(brief.starts_with("The week: 2030-03-01 to 2030-03-03."));
        assert!(brief.contains("- 2030-03-01 (Friday): A slow Friday"));
        assert!(brief.contains("- You sleep longer after an early walk."));
        assert!(brief.contains("- Moving house: Boxes and a lease."));
        assert!(brief.contains("<first_read>A week of walks and boxes</first_read>"));
        assert!(!brief.contains("Lease draft"), "evidence lines stay out");
    }

    async fn meet_row(pool: &PgPool, state: &str, started: bool) {
        sqlx::query(
            "INSERT INTO app_setup_meet (id, state, discoveries_started_at) \
             VALUES ('meet', $1, CASE WHEN $2 THEN now() END)",
        )
        .bind(state)
        .bind(started)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn discoveries_times(pool: &PgPool) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
        sqlx::query_as("SELECT discoveries_started_at, discoveries_ended_at FROM app_setup_meet WHERE id = 'meet'")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[test]
    fn the_digest_has_the_longer_history_as_y_lines() {
        let d = input().digest();
        assert!(d.contains("[y1] Nick: messages since 2014"));
        assert!(d.contains("[y2] Café Rosa: on your calendar, since 2021"));
        assert!(d.contains("[y3] A favorite photo from 2026: A canoe on a still lake at dawn"));
    }

    #[test]
    fn the_two_sentences_start_as_asked_and_cite_their_own_side() {
        let r = reply(
            r#"{"now":{"text":"Right now you're packing boxes and walking the river path before work.","cite":["d1","s1"]},
                "always":{"text":"For years: messages with Nick and dinners at Café Rosa.","cite":["y1","y2"]}}"#,
        );
        let c = check(r, &input());
        assert_eq!(c.now_line.as_deref(), Some("Right now you're packing boxes and walking the river path before work."));
        assert_eq!(c.always_line.as_deref(), Some("For years: messages with Nick and dinners at Café Rosa."));

        let bad = reply(
            r#"{"now":{"text":"Right now you're texting Nick five times a day about the couch.","cite":["d1"]},
                "always":{"text":"For years: messages with Nick and dinners at Café Rosa.","cite":["d1"]}}"#,
        );
        let c = check(bad, &input());
        assert_eq!(c.now_line, None, "a count is dropped");
        assert_eq!(c.always_line, None, "the years sentence must rest on the longer history");

        let unasked = reply(r#"{"now":{"text":"You are packing boxes and walking the river path.","cite":["d1"]}}"#);
        assert_eq!(check(unasked, &input()).now_line, None, "it starts as asked");
    }

    #[test]
    fn the_sentence_about_now_carries_the_records_it_cites() {
        let r = reply(
            r#"{"now":{"text":"Right now you're packing boxes and walking the river path before work.","cite":["s1.e2","d1","s1.e2","s1"]}}"#,
        );
        let c = check(r, &input());
        let routes: Vec<&str> = c.now_receipts.iter().map(|r| r.route.as_str()).collect();
        assert_eq!(
            routes,
            ["/record/communication_email/e1", "/day/day_2030-03-01", "/record/communication_message/m1"],
            "evidence, then the day, each once, then the project's first line"
        );
        assert_eq!(c.now_receipts[0].label, "Mail");
        assert_eq!(c.now_receipts[1].label, "Day page · Friday");

        let unknown = reply(r#"{"now":{"text":"Right now you're packing boxes and walking the river path before work.","cite":["s1.e9"]}}"#);
        let c = check(unknown, &input());
        assert_eq!(c.now_line, None, "an evidence line the digest did not show is not a citation");
        assert!(c.now_receipts.is_empty());
    }

    #[test]
    fn a_place_you_go_back_to_is_said_in_words() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(return_when(&[d("2021-07-04"), d("2023-08-10"), d("2025-06-20")]).as_deref(), Some("summers since 2021"));
        assert_eq!(return_when(&[d("2022-04-01"), d("2025-10-03")]).as_deref(), Some("2022 and 2025"));
        assert_eq!(return_when(&[d("2020-03-01"), d("2022-09-01"), d("2024-11-01")]).as_deref(), Some("since 2020"));
        assert_eq!(return_when(&[d("2025-03-01"), d("2025-09-01")]), None, "one year is not going back");

        assert_eq!(place_name("Café Rosa, 12 Elm Street, Austin").as_deref(), Some("Café Rosa"));
        assert_eq!(place_name("https://example.com/call/abc"), None);
        assert_eq!(place_name("Zoom Meeting"), None);
        assert_eq!(place_name("12 Elm Street"), None, "a bare address names no place");

        let rows = vec![
            ("Café Rosa, 12 Elm Street".to_string(), d("2021-02-01")),
            ("Lake House".to_string(), d("2022-07-01")),
            ("café rosa".to_string(), d("2024-05-01")),
            ("Lake House".to_string(), d("2024-08-01")),
            ("Dentist".to_string(), d("2025-01-01")),
        ];
        let places = group_return_places(rows);
        assert_eq!(
            places,
            vec![
                ReturnPlace { name: "Lake House".into(), when: "summers since 2022".into() },
                ReturnPlace { name: "café rosa".into(), when: "2021 and 2024".into() },
            ],
            "newest first, the newest spelling, and a place seen once is left out"
        );
    }

    #[test]
    fn your_usual_sleep_is_the_middle_half() {
        assert_eq!(usual_range(vec![7.0; USUAL_MIN_NIGHTS - 1]), None);
        let hours: Vec<f64> = (0..40).map(|i| 6.0 + i as f64 * 0.05).collect();
        assert_eq!(usual_range(hours), Some(UsualRange { low: 6.5, high: 7.5 }));
        let today = NaiveDate::parse_from_str("2030-03-10", "%Y-%m-%d").unwrap();
        assert_eq!(photo_when(NaiveDate::parse_from_str("2030-01-05", "%Y-%m-%d").unwrap(), today), "Jan 5");
        assert_eq!(photo_when(NaiveDate::parse_from_str("2027-06-01", "%Y-%m-%d").unwrap(), today), "2027");
    }

    /// Someone who first wrote years ago and wrote lately has been around;
    /// someone new, someone gone quiet and you yourself have not. Shown in
    /// name order with the year it started.
    #[sqlx::test(migrations = "./migrations")]
    async fn people_who_have_been_around(pool: PgPool) {
        sqlx::query(
            "INSERT INTO wiki_people (id, name, handles) VALUES \
               ('per_nick', 'Nick', '[\"+15125550101\"]'), \
               ('per_david', 'David Okafor', '[\"+15125550102\"]'), \
               ('per_new', 'Sam', '[\"+15125550103\"]'), \
               ('per_quiet', 'Ana', '[\"+15125550104\"]'), \
               ('per_me', 'Me', '[\"+15125550100\"]')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE app_user_profile SET self_person_id = 'per_me'").execute(&pool).await.unwrap();
        let now = Utc::now();
        let ago = |days: i64| now - chrono::Duration::days(days);
        let messages = [
            ("m1", "+15125550101", ago(365 * 6)),
            ("m2", "+15125550101", ago(10)),
            ("m3", "+15125550102", ago(365 * 3)),
            ("m4", "+15125550102", ago(30)),
            ("m5", "+15125550103", ago(100)),
            ("m6", "+15125550103", ago(5)),
            ("m7", "+15125550104", ago(365 * 5)),
            ("m8", "+15125550104", ago(400)),
            ("m9", "+15125550100", ago(365 * 4)),
            ("m10", "+15125550100", ago(1)),
        ];
        for (id, handle, at) in messages {
            sqlx::query(
                "INSERT INTO data_communication_message \
                   (id, message_id, channel, body, from_identifier, from_handle, occurred_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $1, 'imessage', 'See you soon', $2, $2, $3, 'stream_' || $1, 'imessage', 'mac')",
            )
            .bind(id)
            .bind(handle)
            .bind(at)
            .execute(&pool)
            .await
            .unwrap();
        }
        let people = long_people(&pool, now).await.unwrap();
        let names: Vec<(&str, i32)> = people.iter().map(|p| (p.name.as_str(), p.since)).collect();
        assert_eq!(names, [("David Okafor", ago(365 * 3).year()), ("Nick", ago(365 * 6).year())]);
        assert_eq!(people[1].route, "/person/per_nick");
    }

    /// With too few written days the skill never starts, so nothing is
    /// left open and no run is made.
    #[sqlx::test(migrations = "./migrations")]
    async fn too_few_days_start_no_skill(pool: PgPool) {
        meet_row(&pool, "done", false).await;
        discover(&pool, chrono_tz::UTC).await.unwrap();
        assert_eq!(discoveries_times(&pool).await, (None, None));
        let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM app_skill_runs WHERE skill_id = $1")
            .bind(SKILL_ID)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(runs, 0);
    }

    /// A run a restart cut off is ended, not run again, so the pass can
    /// finish.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_skill_run_cut_off_by_a_restart_ends(pool: PgPool) {
        meet_row(&pool, "done", true).await;
        discover(&pool, chrono_tz::UTC).await.unwrap();
        let (started, ended) = discoveries_times(&pool).await;
        assert!(started.is_some() && ended.is_some());
        discover(&pool, chrono_tz::UTC).await.unwrap();
        assert_eq!(discoveries_times(&pool).await, (started, ended), "it runs once");
    }

    /// A compose step that was skipped starts no skill.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_skipped_compose_starts_no_skill(pool: PgPool) {
        meet_row(&pool, "skipped", false).await;
        discover(&pool, chrono_tz::UTC).await.unwrap();
        assert_eq!(discoveries_times(&pool).await, (None, None));
    }
}
