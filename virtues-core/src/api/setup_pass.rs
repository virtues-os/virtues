//! The setup pass, and the Meet yourself step it fills.
//!
//! Setup ends with Connections and then Meet yourself. The page calls
//! `POST /api/setup/pass` as the person leaves Connections and again at Meet
//! yourself, and the server refuses it until AI is connected. The first call
//! it takes starts this pass, which runs once:
//!
//! 1. It waits a few minutes at most for the last 30 days to stop arriving,
//!    because devices paired a moment ago are still sending them.
//! 2. It matches people across contacts, calendar and mail from 90 days back
//!    to 30 ahead. The entity-resolution skill looks back only 30 hours.
//! 3. It asks for project suggestions once
//!    ([`crate::api::project_suggestions::generate_setup_suggestions`]).
//! 4. It writes each of the last 7 finished days, oldest first, so each
//!    page can read the ones before it. A day goes through the nightly
//!    chain: its timeline is cut and scored
//!    ([`crate::api::day_summary::cut_day`], [`crate::dayline::rescore_day`]),
//!    then its page is written
//!    ([`crate::api::day_summary::write_day_page`]). A written page ends the
//!    catch-up queue's interest in the day, so the timeline is cut here or
//!    not at all. A step that finds too little in a day makes no model
//!    call, and a day that already has a page keeps it.
//! 5. It composes Meet yourself ([`crate::api::setup_meet::compose`]): one
//!    model call for the first read, a pull quote and first tasks for each
//!    suggested project.
//! 6. It runs the `meet-yourself` skill once
//!    ([`crate::api::setup_meet::discover`]), when there are enough written
//!    days and room under the limit, for a few cards the rest of the page
//!    does not show.
//!
//! The search index needs nothing from the pass: the indexer already does
//! the last 30 days first.
//!
//! Where the pass is lives in rows: `app_user_profile.setup_pass_started_at`
//! and `setup_pass_suggested_at`, and one `app_setup_pass_days` row per day,
//! made when the pass starts. Every step can run twice without doing its
//! work twice, so a pass stopped by a restart carries on at the next start
//! ([`resume`]).
//!
//! `GET /api/setup/meet` reads those rows, the day pages, the findings
//! ([`crate::api::findings::setup_findings`]) and the open suggestions. Its
//! only counts are of the records the reading draws (`wall.reading`). It holds
//! no streak and no tally of a habit, because a person in recovery reads the
//! same page.
//!
//! Its AI calls are billed like any other background call on the AI the
//! person connected, under the features each step records.
//!
//! On the wallet the pass spends at most [`SPEND_LIMIT_MICROS`]. Before it
//! starts each unit of AI work (each try at the suggestions, each day) it
//! reads what its own calls have cost ([`spent`]), and once that reaches the
//! limit it starts nothing more. A unit already running finishes, so the
//! pass can end a little over the limit. Each day it did not start is
//! `skipped` with the outcome [`LIMIT_OUTCOME`], and suggestions that have
//! not run are skipped. Calls on the person's own key or ChatGPT plan cost
//! the wallet nothing and never count.
//!
//! The pass leaves those days unstamped: `narrated_at` stays NULL and no
//! attempt is counted, so the hourly day writer (`skills/day-summary-eod/src`)
//! offers them as it offers any day it missed. It writes one day an hour,
//! oldest first, takes any day before yesterday at any hour, and writes
//! yesterday at the maintenance hour. Its catch-up takes only a day it can
//! cut ([`crate::api::day_summary::DayShape::is_enough`]: three things done,
//! one of them with a start and an end, such as a calendar event or a visit)
//! that falls on or after [`crate::api::day_summary::catchup_floor`]. The
//! pass's days do, unless the first device that collects was paired after
//! the pass began. A day with only messages in it stays without a page until
//! someone asks for it. The pages the hourly writer writes are billed as
//! nightly pages, outside this limit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::{
    extract::State,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgPool;

use crate::api::day_summary::{NarrateOutcome, SaveOutcome};
use crate::api::findings::Finding;
use crate::api::project_suggestions::Suggestion;
use crate::error::{Error, Result};
use crate::server::AppState;

/// The finished days the pass writes, ending yesterday.
const DAYS: i64 = 7;
/// The window people are matched over, around now.
const PEOPLE_BACK_DAYS: i64 = 90;
const PEOPLE_AHEAD_DAYS: i64 = 30;
/// The window the suggestions read, which the pass lets settle first.
const SUGGESTION_DAYS: i64 = 30;
/// Rows dated in a window are still arriving when one landed this recently.
const QUIET: Duration = Duration::from_secs(90);
/// How often a settling window is looked at again.
const SETTLE_POLL: Duration = Duration::from_secs(15);
/// The most one run of the pass waits for data, across every window.
const SETTLE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// A day another writer holds is tried this many more times, this far apart.
const BUSY_TRIES: u32 = 3;
const BUSY_WAIT: Duration = Duration::from_secs(30);
/// A step that fails is tried again after this long.
const RETRY_WAIT: Duration = Duration::from_secs(60);
/// Project suggestions are asked for at most this many times.
const SUGGEST_TRIES: u32 = 3;
/// After this many days in a row fail, the rest are left to the nightly
/// writer: the failure is the AI route's, not the day's.
const FAILURES_IN_A_ROW: u32 = 3;
/// How long after boot an unfinished pass resumes, so the model catalog and
/// the scheduler are up first.
const RESUME_DELAY: Duration = Duration::from_secs(60);
/// How long one read of the findings is kept. The page asks every few
/// seconds while the pass runs, and the findings read up to three years of
/// nights and messages, which change little in a few minutes.
const FINDINGS_FRESH: Duration = Duration::from_secs(5 * 60);
/// The most the pass's own calls spend from the wallet: 10 USD, in
/// micros-USD like `app_ai_calls.cost_micros`.
const SPEND_LIMIT_MICROS: i64 = 10_000_000;
/// A day's `outcome` when the spend limit stopped the pass before it.
const LIMIT_OUTCOME: &str = "setup_limit";
/// A day's `outcome` when the wallet was empty: the pass stopped there, and
/// the hourly day writer writes the rest once the wallet is topped up.
const WALLET_OUTCOME: &str = "wallet_empty";
/// The most wallet calls the pass makes, whatever they cost. The spend limit
/// adds up what the gateway reports, and a call it reports no cost for adds
/// nothing, so this bounds a pass the costs can't see. Seven days take four
/// or five calls each, and the suggestions, Meet yourself and the people a
/// few more.
const CALL_LIMIT: i64 = 120;
/// The feature `day_summary::call_virtues_api` records for cutting a day's
/// timeline.
const CUT_FEATURE: &str = "day_summary";

// ── What the page reads ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PassState {
    NotStarted,
    Running,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pass {
    pub state: PassState,
    pub started_at: Option<DateTime<Utc>>,
    /// The spend limit stopped the pass before some of its days, and the
    /// hourly day writer is left to write them.
    pub stopped_at_limit: bool,
    /// The wallet was empty, so the pass stopped before some of its days,
    /// and the hourly day writer writes them once it is topped up. A server
    /// older than this sends no field, which reads as false.
    pub stopped_for_wallet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DayState {
    Waiting,
    Writing,
    Written,
}

/// One of the pass's days. A day the pass left without a page is not
/// listed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Day {
    pub date: NaiveDate,
    pub state: DayState,
    pub title: Option<String>,
    /// The page's Abstract, its first paragraph, as plain text.
    pub r#abstract: Option<String>,
    pub route: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestions {
    pub ordinary: Vec<Suggestion>,
    /// Always empty: suggestions are one list. Released apps read this
    /// field, so it stays until they don't.
    pub sensitive: Vec<Suggestion>,
}

/// `GET /api/setup/meet`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Meet {
    pub pass: Pass,
    /// Newest first.
    pub days: Vec<Day>,
    pub findings: Vec<Finding>,
    pub suggestions: Suggestions,
    /// The wall's cards read from existing tables (`api::setup_meet`).
    pub wall: crate::api::setup_meet::Wall,
    /// What the compose step wrote: the first read, the quote, first tasks
    /// and the skill's discoveries.
    pub compose: crate::api::setup_meet::Compose,
}

/// Where the pass is. It is done once the suggestions were asked for, no
/// day is left to write, and the compose step and the skill's discoveries
/// have ended (`app_setup_meet`). A pass from before the compose step has
/// no such row, and reads as done without it.
pub async fn pass(pool: &PgPool) -> Result<Pass> {
    type Row = (Option<DateTime<Utc>>, bool, bool, bool, bool, bool);
    let (started_at, suggested, open_days, open_meet, stopped_at_limit, stopped_for_wallet): Row = sqlx::query_as(
        "SELECT setup_pass_started_at, setup_pass_suggested_at IS NOT NULL, \
                EXISTS (SELECT 1 FROM app_setup_pass_days WHERE state IN ('waiting', 'writing')), \
                EXISTS (SELECT 1 FROM app_setup_meet WHERE state IN ('waiting', 'running') \
                          OR (discoveries_started_at IS NOT NULL AND discoveries_ended_at IS NULL)), \
                EXISTS (SELECT 1 FROM app_setup_pass_days WHERE outcome = $1), \
                EXISTS (SELECT 1 FROM app_setup_pass_days WHERE outcome = $2) \
         FROM app_user_profile LIMIT 1",
    )
    .bind(LIMIT_OUTCOME)
    .bind(WALLET_OUTCOME)
    .fetch_one(pool)
    .await?;
    let state = match started_at {
        None => PassState::NotStarted,
        Some(_) if suggested && !open_days && !open_meet => PassState::Done,
        Some(_) => PassState::Running,
    };
    Ok(Pass { state, started_at, stopped_at_limit, stopped_for_wallet })
}

/// The pass's days, newest first. A day with a page is written, whoever
/// wrote it. A day without one is waiting or writing while the pass has it
/// ahead, and left out once the pass is past it.
async fn days(pool: &PgPool) -> Result<Vec<Day>> {
    let rows: Vec<(NaiveDate, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT d.date, d.state, p.title, NULLIF(TRIM(p.content), '') \
         FROM app_setup_pass_days d \
         LEFT JOIN wiki_days w ON w.date = d.date \
         LEFT JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = w.id \
         LEFT JOIN app_pages p ON p.id = a.page_id AND p.deleted_at IS NULL \
         ORDER BY d.date DESC",
    )
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for (date, state, title, content) in rows {
        let day = match (content, state.as_str()) {
            (Some(content), _) => Day {
                date,
                state: DayState::Written,
                title,
                r#abstract: abstract_text(&content),
                route: Some(format!("/day/day_{}", date.format("%Y-%m-%d"))),
            },
            (None, "waiting") => Day { date, state: DayState::Waiting, title: None, r#abstract: None, route: None },
            (None, "writing") => Day { date, state: DayState::Writing, title: None, r#abstract: None, route: None },
            (None, _) => continue,
        };
        out.push(day);
    }
    Ok(out)
}

/// A page's Abstract as plain text, or `None` when the page does not open
/// with one (an owner may have started it with a heading).
fn abstract_text(content: &str) -> Option<String> {
    let first = crate::api::day_memory::abstract_of(content);
    if first.is_empty() || first.starts_with('#') {
        return None;
    }
    Some(crate::api::day_memory::plain(first)).filter(|s| !s.is_empty())
}

/// The home zone, for which days are finished and how findings read days.
async fn home_zone(pool: &PgPool) -> (String, Tz) {
    let name = crate::timezone::home_timezone_or_utc(pool, Utc::now().date_naive()).await;
    let tz = name.parse::<Tz>().unwrap_or(Tz::UTC);
    (name, tz)
}

/// Everything Meet yourself shows.
pub async fn meet(pool: &PgPool) -> Result<Meet> {
    let pass = pass(pool).await?;
    let days = days(pool).await?;
    let (_, tz) = home_zone(pool).await;
    let findings = findings(pool, tz).await?;
    let ordinary = crate::api::project_suggestions::list_open(pool).await?;
    let since = pass.started_at.unwrap_or_else(Utc::now) - chrono::Duration::days(DAYS);
    let wall = crate::api::setup_meet::wall(pool, since, tz).await?;
    let compose = crate::api::setup_meet::composed(pool).await?;
    Ok(Meet { pass, days, findings, suggestions: Suggestions { ordinary, sensitive: Vec::new() }, wall, compose })
}

/// The last read of the findings: the database and zone it was for, when,
/// and what it found.
type KeptFindings = (String, Tz, std::time::Instant, Vec<Finding>);
static FINDINGS: std::sync::Mutex<Option<KeptFindings>> = std::sync::Mutex::new(None);

/// [`crate::api::findings::setup_findings`], read again only after
/// [`FINDINGS_FRESH`] or for another database or zone. A failed read is not
/// kept.
async fn findings(pool: &PgPool, tz: Tz) -> Result<Vec<Finding>> {
    let db = pool.connect_options().get_database().unwrap_or_default().to_string();
    let kept = FINDINGS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if let Some((for_db, for_tz, at, found)) = kept {
        if for_db == db && for_tz == tz && at.elapsed() < FINDINGS_FRESH {
            return Ok(found);
        }
    }
    let found = crate::api::findings::setup_findings(pool, tz).await?;
    *FINDINGS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
        Some((db, tz, std::time::Instant::now(), found.clone()));
    Ok(found)
}

// ── Starting ────────────────────────────────────────────────────────────────

/// Start the pass if it has not started: stamp the start and make a row for
/// each of the last 7 finished days in the home zone. Returns when it
/// started. Calling it again changes nothing.
pub async fn begin(pool: &PgPool) -> Result<DateTime<Utc>> {
    let today = crate::timezone::home_today(pool).await;
    let mut tx = pool.begin().await?;
    let (id, started): (String, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT id, setup_pass_started_at FROM app_user_profile LIMIT 1 FOR UPDATE")
            .fetch_one(&mut *tx)
            .await?;
    if let Some(at) = started {
        // A pass that ended with nothing (no day written, nothing composed)
        // ran before the data arrived. It does not count as the one pass:
        // asking again starts over.
        if !found_nothing(&mut tx).await? {
            tx.commit().await?;
            return Ok(at);
        }
        tracing::info!(first_started_at = %at, "setup pass: the earlier pass found nothing; starting again");
    }
    let at: DateTime<Utc> = sqlx::query_scalar(
        "UPDATE app_user_profile SET setup_pass_started_at = now(), setup_pass_suggested_at = NULL \
         WHERE id = $1 RETURNING setup_pass_started_at",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    // A pass starts with exactly its own days.
    sqlx::query("DELETE FROM app_setup_pass_days").execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO app_setup_pass_days (date) \
         SELECT d::date FROM generate_series($1::date, $2::date, interval '1 day') AS d",
    )
    .bind(today - chrono::Duration::days(DAYS))
    .bind(today - chrono::Duration::days(1))
    .execute(&mut *tx)
    .await?;
    crate::api::setup_meet::reset(&mut tx).await?;
    tx.commit().await?;
    tracing::info!(started_at = %at, "setup pass: started");
    Ok(at)
}

/// Whether the pass that started has ended with nothing to show: every day
/// settled and none written, and the compose step skipped. A pass still
/// running has a day waiting or being written, or a compose step not yet
/// skipped, so it is never taken for one.
async fn found_nothing(tx: &mut sqlx::PgConnection) -> Result<bool> {
    let (open, written): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state IN ('waiting', 'writing')), \
                count(*) FILTER (WHERE state = 'written') FROM app_setup_pass_days",
    )
    .fetch_one(&mut *tx)
    .await?;
    let compose: Option<String> =
        sqlx::query_scalar("SELECT state FROM app_setup_meet WHERE id = 'meet'").fetch_optional(&mut *tx).await?;
    Ok(open == 0 && written == 0 && compose.as_deref() == Some("skipped"))
}

/// Refuse without AI, else start the pass and run it in the background.
async fn start(pool: &PgPool) -> Result<DateTime<Utc>> {
    if !crate::api::getting_started::compute(pool).await?.ai_connected {
        return Err(Error::InvalidInput(
            "Connect AI first. Your server writes your pages and suggests projects with the AI you connect in Setup.".into(),
        ));
    }
    let at = begin(pool).await?;
    spawn(pool.clone());
    Ok(at)
}

/// The pass runs once per process at a time.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Holds [`RUNNING`] while a pass runs, and lets it go however the pass ends.
struct Running;

impl Running {
    fn claim() -> Option<Self> {
        (!RUNNING.swap(true, Ordering::AcqRel)).then_some(Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Run the pass in the background unless it is running already. It stops
/// at shutdown; the rows say where it was, and the next start carries on.
pub fn spawn(pool: PgPool) {
    let Some(running) = Running::claim() else {
        tracing::debug!("setup pass: already running");
        return;
    };
    tokio::spawn(async move {
        let _running = running;
        tokio::select! {
            outcome = run(&pool) => {
                if let Err(e) = outcome {
                    tracing::warn!(error = %e, "setup pass: stopped; it carries on at the next start");
                }
            }
            () = crate::server::shutdown_signal() => {
                tracing::info!("setup pass: stopped for shutdown; it carries on at the next start");
            }
        }
    });
}

/// The boot hook: a pass that started and did not finish carries on if AI
/// is still connected.
pub fn resume(pool: PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(RESUME_DELAY).await;
        match pass(&pool).await {
            Ok(p) if p.state == PassState::Running => {}
            Ok(_) => return,
            Err(e) => {
                tracing::warn!(error = %e, "setup pass: could not read where it was; it carries on at the next start");
                return;
            }
        }
        match crate::api::getting_started::compute(&pool).await {
            Ok(s) if s.ai_connected => {
                tracing::info!("setup pass: carrying on where it stopped");
                spawn(pool);
            }
            Ok(_) => tracing::info!("setup pass: unfinished, and AI is not connected; it waits for AI"),
            Err(e) => tracing::warn!(error = %e, "setup pass: could not tell whether AI is connected"),
        }
    });
}

// ── The pass ────────────────────────────────────────────────────────────────

async fn run(pool: &PgPool) -> Result<()> {
    if pass(pool).await?.state != PassState::Running {
        return Ok(());
    }
    // A day left `writing` was being written when the process stopped.
    sqlx::query("UPDATE app_setup_pass_days SET state = 'waiting', updated_at = now() WHERE state = 'writing'")
        .execute(pool)
        .await?;
    let (zone, _) = home_zone(pool).await;
    let today = crate::timezone::home_today(pool).await;
    let mut waited = Duration::ZERO;

    let (from, _) = crate::api::day_summary::day_bounds(today - chrono::Duration::days(SUGGESTION_DAYS), Some(&zone));
    let (to, _) = crate::api::day_summary::day_bounds(today, Some(&zone));
    settle(pool, from, to, &mut waited).await?;

    let now = Utc::now();
    let window = crate::entity_resolution::TimeWindow::new(
        now - chrono::Duration::days(PEOPLE_BACK_DAYS),
        now + chrono::Duration::days(PEOPLE_AHEAD_DAYS),
    );
    let db = crate::database::Database::from_pool(pool.clone());
    // The pages and suggestions still read without new people, so a failure
    // here is logged and the pass goes on. The entity-resolution skill retries
    // after the next sync.
    match crate::entity_resolution::people::resolve_people(&db, window, &mut None).await {
        Ok(people) => tracing::info!(people, "setup pass: matched people across contacts, calendar and mail"),
        Err(e) => tracing::warn!(error = %e, "setup pass: matching people failed; going on without it"),
    }

    if !suggested(pool).await? {
        suggest(pool).await?;
        sqlx::query("UPDATE app_user_profile SET setup_pass_suggested_at = now()")
            .execute(pool)
            .await?;
    }

    write_days(pool, &zone, &mut waited).await?;

    let (_, tz) = home_zone(pool).await;
    crate::api::setup_meet::compose(pool, tz).await?;
    crate::api::setup_meet::discover(pool, tz).await?;
    tracing::info!("setup pass: done");
    Ok(())
}

/// The `app_ai_calls.feature` of every model call the pass starts: cutting a
/// day's timeline ([`CUT_FEATURE`]), writing its page
/// ([`crate::api::day_article::AI_FEATURES`]), the suggestions
/// ([`crate::api::project_suggestions::FEATURE`]) and Meet yourself's compose
/// call ([`crate::api::setup_meet::FEATURE`]). Matching people, rolling up
/// audio and scoring a day's events make no model call.
fn pass_features() -> Vec<&'static str> {
    let mut features = vec![CUT_FEATURE, crate::api::project_suggestions::FEATURE, crate::api::setup_meet::FEATURE];
    features.extend(crate::api::day_article::AI_FEATURES);
    features
}

/// What the pass's own model calls have cost the wallet since it began, in
/// micros-USD.
///
/// `app_ai_calls` carries no tag for the pass, so its calls are found by
/// what they record: one of [`pass_features`], made in this process, on or
/// after `setup_pass_started_at`. "In this process" is `skill_run_id IS
/// NULL`: the hourly day writer records the same features from a skill
/// run, which carries its run id. A day page someone writes in the server in
/// those minutes, such as a rewrite they ask for, records the same features
/// and counts too, which can only stop the pass sooner. The one skill run
/// the pass starts ([`crate::api::setup_meet::SKILL_ID`]) counts by its run
/// id.
///
/// Only `route = 'wallet'` rows count. A call on the person's own key or
/// ChatGPT plan records a cost of 0 that means unknown, and it costs the
/// wallet nothing. So a pass that spent the limit on the wallet and then
/// moved to another route still stops.
async fn spent(pool: &PgPool) -> Result<i64> {
    Ok(wallet_use(pool).await?.0)
}

/// What the pass's own wallet calls have cost, and how many there were.
async fn wallet_use(pool: &PgPool) -> Result<(i64, i64)> {
    let used: (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(cost_micros), 0)::bigint, count(*) FROM app_ai_calls \
         WHERE route = 'wallet' \
           AND ((skill_run_id IS NULL AND feature = ANY($1)) \
             OR skill_run_id IN (SELECT id FROM app_skill_runs WHERE skill_id = $2)) \
           AND created_at >= (SELECT setup_pass_started_at FROM app_user_profile LIMIT 1)",
    )
    .bind(pass_features())
    .bind(crate::api::setup_meet::SKILL_ID)
    .fetch_one(pool)
    .await?;
    Ok(used)
}

/// Whether the pass has spent [`SPEND_LIMIT_MICROS`], or made
/// [`CALL_LIMIT`] wallet calls, and may start no more AI work. The limit is
/// checked before each day, so the day under way when it is crossed
/// finishes, retries included.
pub(crate) async fn at_limit(pool: &PgPool) -> Result<bool> {
    let (micros, calls) = wallet_use(pool).await?;
    if micros >= SPEND_LIMIT_MICROS || calls >= CALL_LIMIT {
        tracing::info!(
            spent_micros = micros,
            limit_micros = SPEND_LIMIT_MICROS,
            calls,
            call_limit = CALL_LIMIT,
            "setup pass: at its limit"
        );
        return Ok(true);
    }
    Ok(false)
}

/// Whether the pass may start AI work that can spend up to `micros`: it is
/// not at its limit, and that much more still fits under
/// [`SPEND_LIMIT_MICROS`].
pub(crate) async fn has_room(pool: &PgPool, micros: i64) -> Result<bool> {
    if at_limit(pool).await? {
        return Ok(false);
    }
    Ok(spent(pool).await? + micros <= SPEND_LIMIT_MICROS)
}

async fn suggested(pool: &PgPool) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT setup_pass_suggested_at IS NOT NULL FROM app_user_profile LIMIT 1")
        .fetch_one(pool)
        .await?)
}

/// Ask for project suggestions, trying again after a failure. A pass that
/// cannot get them goes on to the days without them. Each try is a model
/// call, so none starts once the pass is at its spend limit.
async fn suggest(pool: &PgPool) -> Result<()> {
    for attempt in 1..=SUGGEST_TRIES {
        if at_limit(pool).await? {
            tracing::info!("setup pass: at its spend limit; going on without project suggestions");
            return Ok(());
        }
        match crate::api::project_suggestions::generate_setup_suggestions(pool).await {
            Ok(stored) => {
                tracing::info!(stored, "setup pass: project suggestions asked for");
                return Ok(());
            }
            Err(e) if attempt < SUGGEST_TRIES => {
                tracing::warn!(attempt, error = %e, "setup pass: project suggestions failed; trying again");
                tokio::time::sleep(RETRY_WAIT * attempt).await;
            }
            Err(e) => tracing::error!(error = %e, "setup pass: project suggestions failed; going on without them"),
        }
    }
    Ok(())
}

/// Write each waiting day, oldest first.
async fn write_days(pool: &PgPool, zone: &str, waited: &mut Duration) -> Result<()> {
    write_days_with(pool, zone, waited, |date| write_one(pool, date)).await
}

/// [`write_days`] with the writer of one day passed in, so a test can stand
/// in for the model.
///
/// The spend limit is read before each day starts, and a day that has
/// started is written to the end. Once the pass is at the limit, every day
/// left is marked with [`LIMIT_OUTCOME`] for the hourly day writer.
async fn write_days_with<F, Fut>(pool: &PgPool, zone: &str, waited: &mut Duration, mut write: F) -> Result<()>
where
    F: FnMut(NaiveDate) -> Fut,
    Fut: std::future::Future<Output = Result<NarrateOutcome>>,
{
    let dates: Vec<NaiveDate> =
        sqlx::query_scalar("SELECT date FROM app_setup_pass_days WHERE state = 'waiting' ORDER BY date")
            .fetch_all(pool)
            .await?;
    let mut failures: u32 = 0;
    let mut limited = false;
    let mut wallet_empty = false;
    for date in dates {
        if wallet_empty {
            mark(pool, date, "skipped", Some(WALLET_OUTCOME)).await?;
            continue;
        }
        if failures >= FAILURES_IN_A_ROW {
            mark(pool, date, "skipped", Some("error")).await?;
            continue;
        }
        limited = limited || at_limit(pool).await?;
        if limited {
            mark(pool, date, "skipped", Some(LIMIT_OUTCOME)).await?;
            continue;
        }
        let (from, to) = crate::api::day_summary::day_bounds(date, Some(zone));
        settle(pool, from, to, waited).await?;
        mark(pool, date, "writing", None).await?;
        let (state, outcome) = match write(date).await {
            Ok(outcome) => {
                failures = 0;
                (day_state(&outcome), outcome.label())
            }
            // An empty wallet stops every day the same way, so the pass stops
            // here and says why (`stopped_for_wallet`), instead of reading as a
            // pass that found nothing.
            Err(e) if crate::virtues_api::client::is_payment_refusal(&e) => {
                wallet_empty = true;
                tracing::info!(date = %date, error = %e, "setup pass: the wallet is empty; the hourly writer writes the rest once it is topped up");
                ("skipped", WALLET_OUTCOME)
            }
            Err(e) => {
                failures += 1;
                tracing::warn!(date = %date, error = %e, "setup pass: the day was not written; the nightly writer can still write it");
                ("skipped", "error")
            }
        };
        mark(pool, date, state, Some(outcome)).await?;
        tracing::info!(date = %date, outcome, "setup pass: day");
    }
    if failures >= FAILURES_IN_A_ROW {
        tracing::error!("setup pass: days kept failing; the rest are left to the nightly writer");
    }
    if limited {
        tracing::info!("setup pass: stopped at its spend limit; the rest of its days are left to the hourly day writer");
    }
    Ok(())
}

/// Write one day, waiting out another writer and trying once more after a
/// failure.
async fn write_one(pool: &PgPool, date: NaiveDate) -> Result<NarrateOutcome> {
    let (mut busy, mut failed) = (0, false);
    loop {
        match write_day(pool, date).await {
            Ok(NarrateOutcome::Busy) if busy < BUSY_TRIES => {
                busy += 1;
                tokio::time::sleep(BUSY_WAIT).await;
            }
            // A refused payment would be refused again: no second try.
            Err(e) if !failed && !crate::virtues_api::client::is_payment_refusal(&e) => {
                failed = true;
                tracing::warn!(date = %date, error = %e, "setup pass: writing the day failed; trying again");
                tokio::time::sleep(RETRY_WAIT).await;
            }
            other => return other,
        }
    }
}

/// One day the way the nightly chain writes it: the timeline cut and scored,
/// then the page. A day that already has its page, or whose page its owner
/// removed, goes straight to the page writer's guards with nothing cut.
///
/// A cut that fails fails the day, which is left unstamped for the nightly
/// writer to run whole. Scores only refine the timeline and the page does
/// not read them, so a scoring failure (an embedder still starting, say) is
/// logged and the page is written; that day's events keep no scores.
async fn write_day(pool: &PgPool, date: NaiveDate) -> Result<NarrateOutcome> {
    use crate::api::day_summary;
    let has_page = day_summary::day_page(pool, date).await?.is_some()
        || day_summary::day_page_is_removed(pool, date).await?;
    if !has_page {
        let cut = day_summary::cut_day(pool, date).await?;
        tracing::debug!(date = %date, events = cut.events, gap_ops = cut.gap_ops, "setup pass: day cut");
        if let Err(e) = crate::dayline::rescore_day(pool, date).await {
            tracing::warn!(date = %date, error = %e, "setup pass: scoring the day's events failed; writing its page without scores");
        }
    }
    day_summary::write_day_page(pool, date).await
}

/// `written` when the day has its page after the writer, else `skipped`.
fn day_state(outcome: &NarrateOutcome) -> &'static str {
    match outcome {
        NarrateOutcome::Written(_)
        | NarrateOutcome::AlreadyWritten
        | NarrateOutcome::Kept(
            SaveOutcome::KeptNever | SaveOutcome::KeptYourEdits | SaveOutcome::KeptOpened | SaveOutcome::Created | SaveOutcome::Replaced,
        ) => "written",
        NarrateOutcome::Kept(SaveOutcome::KeptRemoved | SaveOutcome::Empty)
        | NarrateOutcome::NotEnough
        | NarrateOutcome::NotOver
        | NarrateOutcome::Busy
        | NarrateOutcome::Empty => "skipped",
    }
}

async fn mark(pool: &PgPool, date: NaiveDate, state: &str, outcome: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE app_setup_pass_days SET state = $2, outcome = $3, updated_at = now() WHERE date = $1")
        .bind(date)
        .bind(state)
        .bind(outcome)
        .execute(pool)
        .await?;
    Ok(())
}

/// Wait while rows dated in `[from, to)` are still arriving, up to what is
/// left of [`SETTLE_LIMIT`] for this run.
async fn settle(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>, waited: &mut Duration) -> Result<()> {
    while *waited < SETTLE_LIMIT && still_arriving(pool, from, to).await? {
        tracing::info!(%from, %to, "setup pass: data for these days is still arriving; waiting");
        tokio::time::sleep(SETTLE_POLL).await;
        *waited += SETTLE_POLL;
    }
    Ok(())
}

/// Whether a row dated in `[from, to)` landed in any ingested table within
/// the last [`QUIET`]. The tables and their date columns come from the
/// registry, which is compile-time data, so they are safe to interpolate.
async fn still_arriving(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<bool> {
    let mut tables: Vec<(&str, &str)> = virtues_registry::record_types::registered_record_types()
        .into_iter()
        .filter(|o| o.table_name.starts_with("data_"))
        .map(|o| (o.table_name, o.timestamp_column))
        .collect();
    tables.sort_unstable();
    tables.dedup();
    if tables.is_empty() {
        return Ok(false);
    }
    let any = tables
        .iter()
        .map(|(table, ts)| {
            format!(
                "EXISTS (SELECT 1 FROM {table} WHERE {ts} >= $1 AND {ts} < $2 \
                 AND created_at > now() - make_interval(secs => $3))"
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ");
    Ok(sqlx::query_scalar(&format!("SELECT {any}"))
        .bind(from)
        .bind(to)
        .bind(QUIET.as_secs_f64())
        .fetch_one(pool)
        .await?)
}

// ── HTTP ────────────────────────────────────────────────────────────────────

/// `POST /api/setup/pass` -> `{ started_at }`. Safe to call again.
pub async fn start_handler(State(state): State<AppState>) -> Response {
    start(state.db.pool())
        .await
        .map(|started_at| Json(serde_json::json!({ "started_at": started_at })))
        .into_response()
}

/// `GET /api/setup/meet` -> [`Meet`].
pub async fn meet_handler(State(state): State<AppState>) -> Response {
    meet(state.db.pool()).await.map(Json).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ai_calls::{AiCall, Route};

    async fn day_rows(pool: &PgPool) -> Vec<(NaiveDate, String, Option<String>)> {
        sqlx::query_as("SELECT date, state, outcome FROM app_setup_pass_days ORDER BY date")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    async fn set_state(pool: &PgPool, state: &str) {
        sqlx::query("UPDATE app_setup_pass_days SET state = $1").bind(state).execute(pool).await.unwrap();
    }

    async fn set_day(pool: &PgPool, date: NaiveDate, state: &str) {
        sqlx::query("UPDATE app_setup_pass_days SET state = $2 WHERE date = $1")
            .bind(date)
            .bind(state)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn suggested_now(pool: &PgPool) {
        sqlx::query("UPDATE app_user_profile SET setup_pass_suggested_at = now()").execute(pool).await.unwrap();
    }

    async fn set_meet(pool: &PgPool, state: &str) {
        sqlx::query("UPDATE app_setup_meet SET state = $1").bind(state).execute(pool).await.unwrap();
    }

    /// A day page the way the writer saves one. Returns its page id.
    async fn write_page(pool: &PgPool, date: NaiveDate, content: &str) -> String {
        let day = crate::api::wiki_days::get_or_create_day(pool, date).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let title = date.format("%-d %B %Y").to_string();
        let article = crate::api::wiki_articles::create_article_in(&mut tx, "day", &day.id, &title, content)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        article.page_id
    }

    async fn message(pool: &PgPool, id: &str, body: &str, at: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO data_communication_message \
               (id, message_id, conversation_id, channel, body, from_identifier, occurred_at, \
                source_stream_id, source_table, source_provider, metadata) \
             VALUES ($1, $1, 'conv_nick', 'imessage', $2, '+15125550100', $3, $1, 'imessage', 'apple', $4)",
        )
        .bind(id)
        .bind(body)
        .bind(at)
        .bind(serde_json::json!({ "is_from_me": true }))
        .execute(pool)
        .await
        .unwrap();
    }

    /// A pass that ended with nothing ran before the data arrived: starting
    /// again begins a new one. A pass that wrote a day, or is still running,
    /// keeps its start.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_pass_that_found_nothing_starts_again(pool: PgPool) {
        let first = begin(&pool).await.unwrap();
        assert_eq!(begin(&pool).await.unwrap(), first, "a pass with days still waiting keeps its start");

        sqlx::query("UPDATE app_setup_pass_days SET state = 'skipped', outcome = 'nothing'").execute(&pool).await.unwrap();
        set_meet(&pool, "skipped").await;
        let second = begin(&pool).await.unwrap();
        assert!(second > first, "an empty pass does not count as the one pass");
        let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM app_setup_pass_days WHERE state = 'waiting'").fetch_one(&pool).await.unwrap();
        assert_eq!(waiting, DAYS);

        sqlx::query("UPDATE app_setup_pass_days SET state = 'skipped'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE app_setup_pass_days SET state = 'written' WHERE date = (SELECT max(date) FROM app_setup_pass_days)").execute(&pool).await.unwrap();
        set_meet(&pool, "skipped").await;
        assert_eq!(begin(&pool).await.unwrap(), second, "a pass that wrote a day is the one pass");
    }

    /// Starting twice keeps the first start and its days: the 7 finished
    /// days before today, each waiting, listed newest first.
    #[sqlx::test(migrations = "./migrations")]
    async fn starting_twice_keeps_the_first_start(pool: PgPool) {
        assert_eq!(
            pass(&pool).await.unwrap(),
            Pass { state: PassState::NotStarted, started_at: None, stopped_at_limit: false, stopped_for_wallet: false }
        );

        let first = begin(&pool).await.unwrap();
        set_day(&pool, crate::timezone::home_today(&pool).await - chrono::Duration::days(3), "skipped").await;
        let again = begin(&pool).await.unwrap();
        assert_eq!(first, again);

        let today = crate::timezone::home_today(&pool).await;
        let rows = day_rows(&pool).await;
        let dates: Vec<NaiveDate> = rows.iter().map(|r| r.0).collect();
        let want: Vec<NaiveDate> = (1..=DAYS).rev().map(|n| today - chrono::Duration::days(n)).collect();
        assert_eq!(dates, want);
        assert_eq!(rows.iter().filter(|r| r.1 == "skipped").count(), 1, "a second start leaves the days alone");

        let p = pass(&pool).await.unwrap();
        assert_eq!(p, Pass { state: PassState::Running, started_at: Some(first), stopped_at_limit: false, stopped_for_wallet: false });
        let days = days(&pool).await.unwrap();
        assert_eq!(days.len(), DAYS as usize - 1, "the skipped day is left out");
        assert_eq!(days[0].date, today - chrono::Duration::days(1), "newest first");
        assert!(days.iter().all(|d| d.state == DayState::Waiting && d.title.is_none() && d.route.is_none()));
    }

    /// The pass is running until the suggestions were asked for and no day
    /// is waiting or being written, and done after.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_pass_is_done_once_suggestions_and_every_day_are_settled(pool: PgPool) {
        begin(&pool).await.unwrap();
        set_state(&pool, "skipped").await;
        assert_eq!(pass(&pool).await.unwrap().state, PassState::Running, "no suggestions asked for yet");

        suggested_now(&pool).await;
        let yesterday = crate::timezone::home_today(&pool).await - chrono::Duration::days(1);
        set_day(&pool, yesterday, "writing").await;
        assert_eq!(pass(&pool).await.unwrap().state, PassState::Running, "a day is being written");
        let days = days(&pool).await.unwrap();
        assert_eq!(days.len(), 1);
        assert_eq!((days[0].date, days[0].state), (yesterday, DayState::Writing));

        set_day(&pool, yesterday, "written").await;
        assert_eq!(pass(&pool).await.unwrap().state, PassState::Running, "the wall is not composed yet");

        set_meet(&pool, "done").await;
        sqlx::query("UPDATE app_setup_meet SET discoveries_started_at = now()").execute(&pool).await.unwrap();
        assert_eq!(pass(&pool).await.unwrap().state, PassState::Running, "the skill is still looking");

        sqlx::query("UPDATE app_setup_meet SET discoveries_ended_at = now()").execute(&pool).await.unwrap();
        assert_eq!(pass(&pool).await.unwrap().state, PassState::Done);
    }

    /// A day with a page reads as written with its title, Abstract and
    /// route, whoever wrote it. A day the pass left without a page, or
    /// whose page went to the trash, is not listed.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_written_day_shows_its_page_and_a_skipped_one_is_left_out(pool: PgPool) {
        begin(&pool).await.unwrap();
        suggested_now(&pool).await;
        set_state(&pool, "skipped").await;
        let today = crate::timezone::home_today(&pool).await;
        let (written, waiting, trashed) =
            (today - chrono::Duration::days(2), today - chrono::Duration::days(5), today - chrono::Duration::days(7));

        write_page(
            &pool,
            written,
            "You and [Nick](/person/per_nick) moved the couch.[^ev-1]\n\n## Morning\n\nThe van came at nine.[^ev-2]\n\n[^ev-1]: Message · 9:02 AM\n[^ev-2]: Message · 9:05 AM\n",
        )
        .await;
        set_day(&pool, written, "written").await;
        // The nightly writer got to this one before the pass did.
        write_page(&pool, waiting, "A quiet day at home.[^ev-1]\n\n[^ev-1]: Message · 8:00 PM\n").await;
        set_day(&pool, waiting, "waiting").await;
        let page = write_page(&pool, trashed, "A day by the sea.[^ev-1]\n").await;
        sqlx::query("UPDATE app_pages SET deleted_at = now() WHERE id = $1").bind(&page).execute(&pool).await.unwrap();
        set_day(&pool, trashed, "written").await;

        let days = days(&pool).await.unwrap();
        assert_eq!(days.len(), 2, "{days:?}");
        assert_eq!(
            days[0],
            Day {
                date: written,
                state: DayState::Written,
                title: Some(written.format("%-d %B %Y").to_string()),
                r#abstract: Some("You and Nick moved the couch.".into()),
                route: Some(format!("/day/day_{}", written.format("%Y-%m-%d"))),
            }
        );
        assert_eq!(days[1].date, waiting);
        assert_eq!(days[1].state, DayState::Written);
        assert_eq!(days[1].r#abstract.as_deref(), Some("A quiet day at home."));
        assert_eq!(pass(&pool).await.unwrap().state, PassState::Running, "the pass still has a waiting day");
    }

    /// The whole pass on a record with nothing in it: no people, no
    /// suggestions, every day skipped for lack of substance, no model call,
    /// and the pass is done with no day listed.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_pass_on_an_empty_record_skips_every_day_and_finishes(pool: PgPool) {
        begin(&pool).await.unwrap();
        run(&pool).await.unwrap();

        let rows = day_rows(&pool).await;
        assert_eq!(rows.len(), DAYS as usize);
        assert!(
            rows.iter().all(|r| r.1 == "skipped" && r.2.as_deref() == Some("not_enough")),
            "{rows:?}"
        );
        assert!(suggested(&pool).await.unwrap());
        let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM app_ai_calls").fetch_one(&pool).await.unwrap();
        assert_eq!(calls, 0, "no model was called");

        let m = meet(&pool).await.unwrap();
        assert_eq!(m.pass.state, PassState::Done);
        assert!(m.days.is_empty());

        // A finished pass does nothing when it runs again.
        run(&pool).await.unwrap();
        assert_eq!(day_rows(&pool).await, rows);
    }

    /// One recorded model call, the way the gateway client records it.
    async fn ai_call(pool: &PgPool, feature: &str, route: Route, cost_micros: i64, skill_run_id: Option<&str>) {
        crate::api::ai_calls::record_ai_call(
            pool,
            &AiCall {
                feature: feature.into(),
                model: "m1".into(),
                cost_micros,
                route,
                skill_run_id: skill_run_id.map(str::to_string),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }

    /// The pass counts only its own wallet calls: its features, made in the
    /// server since it began. Once they reach the limit it asks for no
    /// suggestions and starts no day, and marks every day for the hourly
    /// writer.
    #[sqlx::test(migrations = "./migrations")]
    async fn wallet_calls_at_the_limit_stop_the_pass_and_mark_its_days(pool: PgPool) {
        // Before the pass began.
        ai_call(&pool, "day_article", Route::Wallet, 9_000_000, None).await;
        begin(&pool).await.unwrap();
        // The hourly day writer's own run, and a feature that is not the pass's.
        ai_call(&pool, "day_article", Route::Wallet, 9_000_000, Some("run_eod")).await;
        ai_call(&pool, "chat", Route::Wallet, 9_000_000, None).await;
        assert_eq!(spent(&pool).await.unwrap(), 0);
        assert!(!at_limit(&pool).await.unwrap());

        ai_call(&pool, crate::api::project_suggestions::FEATURE, Route::Wallet, 4_000_000, None).await;
        ai_call(&pool, "day_summary", Route::Wallet, 1_000_000, None).await;
        ai_call(&pool, "day_article_scout", Route::Wallet, 2_000_000, None).await;
        ai_call(&pool, "day_article_check", Route::Wallet, 2_999_999, None).await;
        assert!(!at_limit(&pool).await.unwrap(), "one micro short");
        ai_call(&pool, "day_article", Route::Wallet, 1, None).await;
        assert_eq!(spent(&pool).await.unwrap(), SPEND_LIMIT_MICROS);
        assert!(at_limit(&pool).await.unwrap());

        let calls_before: i64 = sqlx::query_scalar("SELECT count(*) FROM app_ai_calls").fetch_one(&pool).await.unwrap();
        run(&pool).await.unwrap();

        let rows = day_rows(&pool).await;
        assert_eq!(rows.len(), DAYS as usize);
        assert!(rows.iter().all(|r| r.1 == "skipped" && r.2.as_deref() == Some(LIMIT_OUTCOME)), "{rows:?}");
        assert!(suggested(&pool).await.unwrap(), "the suggestions are skipped, and the pass can finish");
        let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM app_ai_calls").fetch_one(&pool).await.unwrap();
        assert_eq!(calls, calls_before, "no model was called");

        let m = meet(&pool).await.unwrap();
        assert_eq!(m.pass.state, PassState::Done);
        assert!(m.pass.stopped_at_limit);
        assert!(m.days.is_empty(), "the days the pass left are not listed");
    }

    /// The day that crosses the limit is written to the end, and no day
    /// starts after it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_day_already_started_finishes_past_the_limit(pool: PgPool) {
        begin(&pool).await.unwrap();
        let (zone, _) = home_zone(&pool).await;
        let (mut waited, mut started) = (Duration::ZERO, Vec::new());
        write_days_with(&pool, &zone, &mut waited, |date| {
            started.push(date);
            let pool = pool.clone();
            async move {
                ai_call(&pool, "day_article", Route::Wallet, 4_000_000, None).await;
                Ok::<_, Error>(NarrateOutcome::AlreadyWritten)
            }
        })
        .await
        .unwrap();

        // 4 + 4 is under the limit; the third day takes it to 12 while it runs.
        assert_eq!(started.len(), 3, "{started:?}");
        let rows = day_rows(&pool).await;
        assert_eq!(rows.iter().map(|r| r.0).take(3).collect::<Vec<_>>(), started, "oldest first");
        assert!(rows[..3].iter().all(|r| r.1 == "written" && r.2.as_deref() == Some("already_written")), "{rows:?}");
        assert!(rows[3..].iter().all(|r| r.1 == "skipped" && r.2.as_deref() == Some(LIMIT_OUTCOME)), "{rows:?}");
        assert!(pass(&pool).await.unwrap().stopped_at_limit);
    }

    /// An empty wallet stops the pass at the day it met it. The rest are left
    /// to the hourly writer, and the page reads that as the wallet, not as a
    /// pass that found nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_empty_wallet_stops_the_pass_and_says_so(pool: PgPool) {
        begin(&pool).await.unwrap();
        let (zone, _) = home_zone(&pool).await;
        let (mut waited, mut started) = (Duration::ZERO, 0);
        write_days_with(&pool, &zone, &mut waited, |_| {
            started += 1;
            let first = started == 1;
            async move {
                if first {
                    Ok::<_, Error>(NarrateOutcome::AlreadyWritten)
                } else {
                    Err(Error::ExternalApi("Wallet empty. day article waits until the wallet is topped up. [background_paused]".into()))
                }
            }
        })
        .await
        .unwrap();

        assert_eq!(started, 2, "a day was started after the wallet ran out");
        let rows = day_rows(&pool).await;
        assert_eq!(rows[0].1, "written");
        assert!(rows[1..].iter().all(|r| r.1 == "skipped" && r.2.as_deref() == Some(WALLET_OUTCOME)), "{rows:?}");
        let p = pass(&pool).await.unwrap();
        assert!(p.stopped_for_wallet && !p.stopped_at_limit);
    }

    /// A pass whose calls the gateway reports no cost for still stops, at
    /// [`CALL_LIMIT`] wallet calls.
    #[sqlx::test(migrations = "./migrations")]
    async fn calls_with_no_cost_still_reach_the_call_limit(pool: PgPool) {
        begin(&pool).await.unwrap();
        for _ in 0..CALL_LIMIT {
            ai_call(&pool, "day_article", Route::Wallet, 0, None).await;
        }
        assert!(at_limit(&pool).await.unwrap());
    }

    /// Calls on the person's own key or ChatGPT plan cost the wallet nothing,
    /// so however much they record, the pass writes every day.
    #[sqlx::test(migrations = "./migrations")]
    async fn calls_off_the_wallet_never_reach_the_limit(pool: PgPool) {
        begin(&pool).await.unwrap();
        let (zone, _) = home_zone(&pool).await;
        let (mut waited, mut started) = (Duration::ZERO, 0);
        write_days_with(&pool, &zone, &mut waited, |_| {
            started += 1;
            let route = if started % 2 == 0 { Route::Byo } else { Route::ChatgptPlan };
            let pool = pool.clone();
            async move {
                ai_call(&pool, "day_article", route, 20_000_000, None).await;
                Ok::<_, Error>(NarrateOutcome::AlreadyWritten)
            }
        })
        .await
        .unwrap();

        assert_eq!(started, DAYS);
        assert_eq!(spent(&pool).await.unwrap(), 0);
        assert!(day_rows(&pool).await.iter().all(|r| r.1 == "written"));
        assert!(!pass(&pool).await.unwrap().stopped_at_limit);
    }

    /// A pass that has not started does nothing when run.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_pass_that_never_started_does_not_run(pool: PgPool) {
        run(&pool).await.unwrap();
        assert!(day_rows(&pool).await.is_empty());
        assert!(!suggested(&pool).await.unwrap());
    }

    /// Rows dated in a window that landed a moment ago mean the window is
    /// still arriving. Older days with no new rows are settled.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_window_is_settling_while_its_rows_arrive(pool: PgPool) {
        let now = Utc::now();
        message(&pool, "msg_1", "The movers cancelled, so it's just us and the van.", now - chrono::Duration::days(3)).await;
        let day = |n: i64| crate::api::day_summary::day_bounds((now - chrono::Duration::days(n)).date_naive(), Some("UTC"));
        let (from, to) = day(3);
        assert!(still_arriving(&pool, from, to).await.unwrap());
        let (from, to) = day(10);
        assert!(!still_arriving(&pool, from, to).await.unwrap());

        sqlx::query("UPDATE data_communication_message SET created_at = now() - interval '1 hour'")
            .execute(&pool)
            .await
            .unwrap();
        let (from, to) = day(3);
        assert!(!still_arriving(&pool, from, to).await.unwrap(), "it arrived an hour ago");
    }

    /// The response is the contract's shape, key for key.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_response_has_the_contract_shape(pool: PgPool) {
        let mut fresh = serde_json::to_value(meet(&pool).await.unwrap()).unwrap();
        // The wall's sources follow whatever streams the test database has.
        let sources = fresh["wall"].as_object_mut().unwrap().remove("sources");
        assert!(sources.is_some_and(|s| s.is_array()));
        // The reading's days follow today's date. An empty database has
        // nothing on any of them.
        let reading = fresh["wall"].as_object_mut().unwrap().remove("reading");
        let reading = reading.and_then(|r| r.as_array().cloned()).expect("the wall has its reading");
        assert!(!reading.is_empty());
        for day in &reading {
            for kind in ["messages", "events", "places", "heart"] {
                assert_eq!(day[kind], serde_json::json!({ "count": 0, "minutes": [] }), "{kind}");
            }
        }
        assert_eq!(
            fresh,
            serde_json::json!({
                "pass": { "state": "not_started", "started_at": null, "stopped_at_limit": false, "stopped_for_wallet": false },
                "days": [],
                "findings": [],
                "suggestions": { "ordinary": [], "sensitive": [] },
                "wall": { "coming_up": [], "places": [], "people": [], "photos": [], "sleep": null, "week": null, "hours": null, "talked": [] },
                "compose": {
                    "state": "waiting", "now_line": null, "now_receipts": [], "always_line": null, "first_read": null, "quote": null,
                    "tasks": {}, "discoveries": [], "years": { "people": [], "places": [] },
                },
            })
        );

        begin(&pool).await.unwrap();
        let yesterday = crate::timezone::home_today(&pool).await - chrono::Duration::days(1);
        write_page(&pool, yesterday, "You and Nick moved the couch.[^ev-1]\n").await;
        let now = Utc::now();
        message(&pool, "msg_1", "Can you help me move the couch on Saturday?", now - chrono::Duration::days(9)).await;
        message(&pool, "msg_2", "The movers cancelled, so it's just us and the van.", now - chrono::Duration::days(3)).await;
        let evidence = serde_json::json!([
            { "text": "Nov 3, to Nick: Can you help me move the couch on Saturday?", "route": "/record/communication_message/msg_1", "date": (now - chrono::Duration::days(9)).date_naive() },
            { "text": "Nov 9, to Nick: The movers cancelled, so it's just us and the van.", "route": "/record/communication_message/msg_2", "date": (now - chrono::Duration::days(3)).date_naive() },
        ]);
        sqlx::query(
            "INSERT INTO app_project_suggestions (id, name, brief, evidence) \
             VALUES ('tsug_move', 'Move to the new flat', 'You are moving with Nick''s help.', $1)",
        )
        .bind(evidence)
        .execute(&pool)
        .await
        .unwrap();

        let v = serde_json::to_value(meet(&pool).await.unwrap()).unwrap();
        let keys = |v: &serde_json::Value| -> Vec<String> {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        assert_eq!(keys(&v), ["compose", "days", "findings", "pass", "suggestions", "wall"]);
        assert_eq!(keys(&v["compose"]), ["always_line", "discoveries", "first_read", "now_line", "now_receipts", "quote", "state", "tasks", "years"]);
        assert_eq!(v["compose"]["state"], "waiting", "begin opens the compose step");
        assert_eq!(keys(&v["wall"]), ["coming_up", "hours", "people", "photos", "places", "reading", "sleep", "sources", "talked", "week"]);
        assert_eq!(v["pass"]["state"], "running");
        assert!(v["pass"]["started_at"].is_string());

        let days = v["days"].as_array().unwrap();
        assert_eq!(days.len(), DAYS as usize);
        assert_eq!(keys(&days[0]), ["abstract", "date", "route", "state", "title"]);
        assert_eq!(days[0]["date"], yesterday.format("%Y-%m-%d").to_string());
        assert_eq!(days[0]["state"], "written");
        assert_eq!(days[0]["abstract"], "You and Nick moved the couch.");
        assert_eq!(days[1]["state"], "waiting");
        assert!(days[1]["title"].is_null() && days[1]["abstract"].is_null() && days[1]["route"].is_null());

        assert_eq!(keys(&v["suggestions"]), ["ordinary", "sensitive"]);
        let s = &v["suggestions"]["ordinary"][0];
        assert_eq!(keys(s), ["brief", "evidence", "id", "name"]);
        assert_eq!(s["id"], "tsug_move");
        assert_eq!(keys(&s["evidence"][0]), ["route", "text"]);
        assert_eq!(s["evidence"][0]["route"], "/record/communication_message/msg_1");
        assert!(v["suggestions"]["sensitive"].as_array().unwrap().is_empty());
    }

    /// Each writer outcome lands the day in the state the page reads.
    #[test]
    fn a_day_is_written_only_when_it_has_its_page() {
        assert_eq!(day_state(&NarrateOutcome::AlreadyWritten), "written");
        assert_eq!(day_state(&NarrateOutcome::Kept(SaveOutcome::KeptYourEdits)), "written");
        assert_eq!(day_state(&NarrateOutcome::Kept(SaveOutcome::KeptRemoved)), "skipped");
        assert_eq!(day_state(&NarrateOutcome::NotEnough), "skipped");
        assert_eq!(day_state(&NarrateOutcome::Empty), "skipped");
    }

    #[test]
    fn an_abstract_is_the_first_paragraph_in_plain_text() {
        assert_eq!(
            abstract_text("You and [Nick](/person/per_nick) moved the couch.[^ev-1]\n\n## Morning\n").as_deref(),
            Some("You and Nick moved the couch.")
        );
        assert_eq!(abstract_text("## Notes\n\nSomething."), None, "a page that opens with a heading has no Abstract");
    }
}
