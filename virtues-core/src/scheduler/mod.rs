//! Cron scheduler for app_skills.
//!
//! Reads every enabled action with a cron schedule from `app_skills` and
//! registers a job with `tokio-cron-scheduler`. Each firing calls
//! [`crate::skill_runner::run_skill`] with `trigger = "cron"`; the unified
//! runner handles triggers validation, condition evaluation, concurrency, and
//! dispatch to subprocess / LLM agent.
//!
//! ## Cron Expression Format
//!
//! 6-field (tokio-cron-scheduler): `sec min hour day month day_of_week`
//!
//! - `0 0 */6 * * *`  every 6 hours
//! - `0 */15 * * * *` every 15 minutes
//! - `0 0 0 * * *`    daily at midnight (the box's local time — see below)
//! - `0 0 9 * * 1`    every Monday at 9:00 AM
//!
//! ## Timezone
//!
//! Schedules are interpreted in the box owner's local timezone (from the
//! profile), not UTC — so "9am daily" means 9am where the user is. This is a
//! single-tenant appliance, so there is one timezone per box. If no timezone is
//! set we fall back to UTC.
//!
//! `tokio-cron-scheduler` turns the zone into a fixed UTC offset when a job is
//! registered and computes every later firing in that offset. So each job
//! records the offset it was registered with, and the sync pass re-registers
//! any job whose zone now has a different offset: a DST change or a new
//! profile timezone takes effect within one [`REFRESH_INTERVAL`].

pub mod skills;
mod google_push;
pub mod slots;
pub mod watch;

use chrono_tz::Tz;
use sqlx::PgPool;
use std::collections::HashMap;
use std::time::Duration;
use tokio_cron_scheduler::{Job, JobScheduler};
use uuid::Uuid;

use crate::skill_runner::RunnerDeps;
use crate::error::{Error, Result};
use crate::server::yjs::YjsState;

/// How often the registered job set is re-derived from `app_skills`.
///
/// Cron granularity is one minute, so a minute of latency between a row
/// appearing and its job existing costs nothing in practice.
const REFRESH_INTERVAL: Duration = Duration::from_secs(60);

pub struct Scheduler {
    db: PgPool,
    yjs_state: YjsState,
    scheduler: JobScheduler,
    /// `skill_id -> (cron_expr, utc offset seconds, job id)` for everything
    /// currently registered. The cron expression is kept so an *edited*
    /// schedule reads as a change rather than a no-op — otherwise a user
    /// retiming a skill in the UI would keep firing on the old schedule
    /// until the next restart. The offset is kept for the same reason across
    /// a DST change (see the module docs).
    registered: HashMap<String, (String, i32, Uuid)>,
}

impl Scheduler {
    pub async fn new(db: PgPool, yjs_state: YjsState) -> Result<Self> {
        let scheduler = JobScheduler::new()
            .await
            .map_err(|e| Error::Other(format!("Failed to create scheduler: {e}")))?;

        Ok(Self {
            db,
            yjs_state,
            scheduler,
            registered: HashMap::new(),
        })
    }

    /// Re-derive the registered job set from the database: add rows that have
    /// appeared, drop rows that are gone or disabled, and re-register any whose
    /// cron expression or UTC offset changed. Returns the number of jobs added.
    ///
    /// Called once at startup and then on a timer. It used to be a one-shot at
    /// boot, which meant a source connected while the box was running had its
    /// skill rows created by reconcile and then *never scheduled* — the row
    /// looked healthy in the DB and simply never fired, with no error anywhere.
    /// Deriving the set from the DB (rather than being notified of changes)
    /// keeps this self-healing: no write path has to remember to tell us.
    pub async fn sync_jobs(&mut self) -> Result<usize> {
        // View-only skills (no command, no agent) never run server-side —
        // exclude from cron scheduling so they don't tick into a no-op skip
        // every minute. Derived from field presence, not the legacy
        // `runtime` taxonomy.
        //
        // A skill whose account needs a new sign-in keeps its row (reconcile
        // keeps it for its sync cursors) but has nothing to run with: the
        // runner loads only an active credential, so every firing would
        // record a failed run. It is left unscheduled until the account is
        // active again, and the next refresh picks it up.
        let rows: Vec<(String, String, String, Option<chrono::DateTime<chrono::Utc>>, Option<i32>)> =
            sqlx::query_as(
                r#"SELECT id, name, schedule, next_due_at,
                      CASE WHEN jsonb_typeof(config->'spread_minutes') = 'number'
                           THEN (config->>'spread_minutes')::int END
               FROM app_skills
               WHERE enabled = TRUE
                 AND archived_at IS NULL
                 AND schedule IS NOT NULL
                 AND triggers @> '["cron"]'::jsonb
                 AND (command IS NOT NULL OR run_sql IS NOT NULL
                      OR (agent IS NOT NULL AND btrim(agent) <> ''))
                 AND (credential_id IS NULL OR EXISTS (
                      SELECT 1 FROM credentials c
                       WHERE c.id = app_skills.credential_id AND c.status = 'active'))"#,
            )
            .fetch_all(&self.db)
            .await?;

        // The registered job is named by its cron and its spread together, so
        // a changed spread re-registers it as a changed cron does.
        let mut desired: HashMap<String, (String, String, Option<chrono::DateTime<chrono::Utc>>, u32)> =
            rows.into_iter()
                .map(|(id, name, cron, due, spread)| {
                    let spread = spread.and_then(|m| u32::try_from(m).ok()).unwrap_or(0);
                    (id, (name, cron, due, spread))
                })
                .collect();

        // Single-tenant box → one timezone for every schedule. Resolved per
        // sync so a profile timezone change is picked up too.
        let tz = resolve_schedule_tz(&self.db).await;
        // The server's browser shows sites the same timezone.
        crate::chromium::set_timezone(tz.name());
        let offset = utc_offset_seconds(tz, chrono::Utc::now());

        // A job registered under another offset fires an hour off after a
        // DST change. Its schedule has not changed, so its slot pointer is
        // still right: re-register it and leave the pointer alone.
        let shifted: Vec<String> = self
            .registered
            .iter()
            .filter(|(id, (cron, registered_offset, _))| {
                *registered_offset != offset
                    && desired.get(*id).is_some_and(|(_, want, _, spread)| job_key(want, *spread) == *cron)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for skill_id in shifted {
            if let Some((_, _, job_id)) = self.registered.remove(&skill_id) {
                if let Err(e) = self.scheduler.remove(&job_id).await {
                    tracing::warn!(skill_id, error = %e, "failed to unregister cron job");
                } else {
                    tracing::info!(skill_id, offset, "re-registering cron action at a new UTC offset");
                }
            }
        }

        // Drop anything that vanished, was disabled, or was retimed. Collect
        // first so we aren't mutating `registered` while reading it.
        let stale: Vec<String> = self
            .registered
            .iter()
            .filter(|(id, (cron, _, _))| {
                desired
                    .get(*id)
                    .map(|(_, want, _, spread)| job_key(want, *spread) != *cron)
                    .unwrap_or(true)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for skill_id in stale {
            if let Some((_, _, job_id)) = self.registered.remove(&skill_id) {
                if let Err(e) = self.scheduler.remove(&job_id).await {
                    tracing::warn!(skill_id, error = %e, "failed to unregister cron job");
                } else {
                    tracing::info!(skill_id, "unregistered cron action");
                }
            }
            // The owed slot belonged to the old schedule. Clearing it makes
            // the pass below reseed from the new one — otherwise retiming an
            // skill from hourly to daily leaves it reading as an hour overdue
            // forever, and could fire a catch-up for a slot that no longer
            // exists on its schedule.
            //
            // Cleared in `desired` as well as in the row: `desired` was read
            // before this loop ran, so it still holds the old schedule's slot,
            // and the reconcile pass below reads from it. Writing only the row
            // leaves the pass looking at a value that is already gone.
            if let Err(e) = slots::seed_next_due(&self.db, &skill_id, None).await {
                tracing::warn!(skill_id, error = %e, "failed to clear stale slot pointer");
            }
            if let Some(entry) = desired.get_mut(&skill_id) {
                entry.2 = None;
            }
        }

        let mut added = 0usize;

        for (skill_id, (name, cron_expr, next_due_at, spread_minutes)) in desired {
            // Slot bookkeeping runs on EVERY pass, not just for newly
            // registered jobs — a missed slot is precisely the case where the
            // job was already registered and simply did not fire (box asleep,
            // process down, machine off).
            self.reconcile_slot(&skill_id, &cron_expr, next_due_at, tz)
                .await;

            if self.registered.contains_key(&skill_id) {
                continue;
            }
            let db = self.db.clone();
            let yjs = self.yjs_state.clone();
            let action_id_for_job = skill_id.clone();
            let name_for_log = name.clone();
            let cron_for_log = cron_expr.clone();
            let cron_for_job = cron_expr.clone();

            let job = Job::new_async_tz(cron_expr.as_str(), tz, move |_uuid, _lock| {
                let deps = RunnerDeps {
                    db: db.clone(),
                    yjs: yjs.clone(),
                };
                let skill_id = action_id_for_job.clone();
                let cron_expr = cron_for_job.clone();
                Box::pin(async move {
                    // Advance the pointer BEFORE running. A long run (an
                    // embedding drain is hours) would otherwise leave the slot
                    // unadvanced for its whole duration, and every sync pass
                    // in that window would read the skill as overdue.
                    if !claim_fired_slot(&deps.db, &skill_id, &cron_expr, tz).await {
                        tracing::info!(skill_id, "cron slot already ran; skipping the repeat");
                        return;
                    }

                    // A window (`every day between 07:00 and 10:00`) starts
                    // the run at a random moment inside it. The start is
                    // written to the row first, so a restart during the wait
                    // starts the run at the same moment (see `start`).
                    let wait = spread_wait(spread_minutes);
                    if !wait.is_zero() {
                        use chrono::SubsecRound;
                        let at = (chrono::Utc::now() + wait).trunc_subsecs(0);
                        tracing::info!(skill_id, minutes = wait.as_secs() / 60, "starting later inside the schedule's window");
                        match slots::set_pending_run(&deps.db, &skill_id, at).await {
                            Ok(()) => run_when_due(deps, skill_id, at).await,
                            Err(e) => {
                                tracing::warn!(skill_id, error = %e, "could not save the window's start; a restart before it skips this run");
                                tokio::time::sleep(wait).await;
                                if let Err(e) = crate::skill_runner::run_skill(&deps, &skill_id, "cron", None).await {
                                    tracing::error!(skill_id, error = %e, "scheduled cron run failed");
                                }
                            }
                        }
                        return;
                    }

                    if let Err(e) =
                        crate::skill_runner::run_skill(&deps, &skill_id, "cron", None).await
                    {
                        tracing::error!(skill_id, error = %e, "scheduled cron run failed");
                    }
                })
            })
            .map_err(|e| {
                Error::Other(format!(
                    "Failed to create cron job '{}' ({}): {}. Expected 6-field format \
                     (sec min hour day month dow). Example: '0 0 */6 * * *'",
                    name_for_log, cron_for_log, e
                ))
            });

            // One malformed cron expression must not abort the whole sync and
            // strand every other skill unscheduled — log it and keep going.
            let job = match job {
                Ok(j) => j,
                Err(e) => {
                    tracing::error!(skill_id, error = %e, "skipping unschedulable cron action");
                    continue;
                }
            };

            match self.scheduler.add(job).await {
                Ok(job_id) => {
                    self.registered.insert(skill_id.clone(), (job_key(&cron_expr, spread_minutes), offset, job_id));
                    added += 1;
                    tracing::debug!(skill_id = %skill_id, name = %name, "registered cron action");
                }
                Err(e) => {
                    tracing::error!(skill_id, error = %e, "failed to register cron job");
                }
            }
        }

        Ok(added)
    }

    /// Bring one skill's slot pointer up to date, and fire a catch-up run if
    /// the schedule is the kind that owes one.
    ///
    /// This is the half `tokio-cron-scheduler` structurally cannot do: it only
    /// knows whether a moment has arrived while it was watching. A slot that
    /// passed while this process was not running leaves no trace in it at all.
    async fn reconcile_slot(
        &self,
        skill_id: &str,
        cron_expr: &str,
        next_due_at: Option<chrono::DateTime<chrono::Utc>>,
        tz: Tz,
    ) {
        let Some(cron) = slots::parse(cron_expr) else {
            // Unschedulable — already logged where the job is registered.
            return;
        };
        let now = chrono::Utc::now();
        let Some(period) = slots::period(&cron, tz, now) else {
            return;
        };
        // Whatever we do with the missed slot, what we owe next is the first
        // occurrence after *now* — not after the missed slot. Advancing one
        // slot per pass would leave a 15-minute skill that fell two hours
        // behind needing eight sync passes to become current again, reading as
        // overdue the whole way.
        let next_from_now = slots::next_after(&cron, tz, now);

        match slots::decide(next_due_at, period, now, next_from_now) {
            slots::SlotAction::Wait => {}
            slots::SlotAction::Seed(next) => {
                if let Err(e) = slots::seed_next_due(&self.db, skill_id, next).await {
                    tracing::warn!(skill_id, error = %e, "failed to seed slot pointer");
                }
            }
            slots::SlotAction::Skip { slot } => {
                tracing::info!(
                    skill_id,
                    missed_slot = %slot,
                    "slot missed; not catching up on this cadence"
                );
                if let Err(e) =
                    slots::mark_slot_handled(&self.db, skill_id, slot, next_from_now).await
                {
                    tracing::warn!(skill_id, error = %e, "failed to advance slot pointer");
                }
            }
            slots::SlotAction::CatchUp { slot } => {
                // Advance first, then run. If the catch-up run itself fails,
                // the slot still counts as handled — anacron semantics are
                // "at most once", and a failing skill must not retry on
                // every sync pass for the rest of the period.
                if let Err(e) =
                    slots::mark_slot_handled(&self.db, skill_id, slot, next_from_now).await
                {
                    tracing::warn!(skill_id, error = %e, "failed to advance slot pointer");
                    return;
                }
                tracing::info!(skill_id, missed_slot = %slot, "catching up a missed slot");

                let deps = RunnerDeps {
                    db: self.db.clone(),
                    yjs: self.yjs_state.clone(),
                };
                let id = skill_id.to_string();
                // Detached: a catch-up must not hold up the rest of the sync
                // pass, and on a box that was off for a while there may be
                // several. The runner's own singleton gate keeps them honest.
                tokio::spawn(async move {
                    if let Err(e) = crate::skill_runner::run_skill(&deps, &id, "cron", None).await
                    {
                        tracing::error!(skill_id = %id, error = %e, "catch-up run failed");
                    }
                });
            }
        }
    }

    /// Keep the job set current for the life of the process.
    ///
    /// Also the owner of the `Scheduler` value: `tokio-cron-scheduler` runs its
    /// jobs on their own tasks, but the `JobScheduler` must stay in scope, so
    /// this never returns.
    pub async fn run_refresh_loop(mut self) {
        loop {
            tokio::time::sleep(REFRESH_INTERVAL).await;
            match self.sync_jobs().await {
                Ok(0) => {}
                Ok(n) => tracing::info!("scheduler picked up {n} new cron action(s)"),
                Err(e) => tracing::warn!(error = %e, "scheduler refresh failed; will retry"),
            }
            let deps = RunnerDeps { db: self.db.clone(), yjs: self.yjs_state.clone() };
            if let Err(e) = watch::poll(&deps).await {
                tracing::warn!(error = %e, "data trigger poll failed; will retry");
            }
        }
    }

    /// Start the underlying tokio-cron-scheduler.
    pub async fn start(&self) -> Result<()> {
        self.scheduler
            .start()
            .await
            .map_err(|e| Error::Other(format!("Failed to start scheduler: {e}")))?;

        // Calendar syncs also start early when Google says a calendar changed.
        google_push::spawn(RunnerDeps { db: self.db.clone(), yjs: self.yjs_state.clone() });

        // Notices go to phones through Apple push once virtues-api can sign.
        crate::api::notices::push::spawn(crate::database::Database::from_pool(self.db.clone()));

        // Runs that were waiting inside their window when the process stopped.
        match resume_pending_runs(RunnerDeps { db: self.db.clone(), yjs: self.yjs_state.clone() }).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("Waiting again for {n} run(s) a restart interrupted inside their window"),
            Err(e) => tracing::warn!(error = %e, "could not read the runs waiting inside their window"),
        }

        // Answers to questions heard aloud that a restart cut off.
        match crate::tools::answers::resume_cut_off(RunnerDeps { db: self.db.clone(), yjs: self.yjs_state.clone() }).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("Started again {n} answer(s) a restart cut off"),
            Err(e) => tracing::warn!(error = %e, "could not start again the answers a restart cut off"),
        }

        tracing::info!("Scheduler started");
        Ok(())
    }

    pub async fn stop(&mut self) -> Result<()> {
        self.scheduler
            .shutdown()
            .await
            .map_err(|e| Error::Other(format!("Failed to stop scheduler: {e}")))?;

        tracing::info!("Scheduler stopped");
        Ok(())
    }

}

/// What a registered job is named by: its cron, and its spread when it has one.
fn job_key(cron: &str, spread_minutes: u32) -> String {
    if spread_minutes == 0 {
        cron.to_string()
    } else {
        format!("{cron} spread {spread_minutes}m")
    }
}

/// Wait until `at`, then start the skill's run if this task is the one that
/// takes it. A run waiting from before a restart and one resumed after it
/// both end here, and [`slots::take_pending_run`] lets only one through.
async fn run_when_due(deps: RunnerDeps, skill_id: String, at: chrono::DateTime<chrono::Utc>) {
    let wait = (at - chrono::Utc::now()).to_std().unwrap_or_default();
    tokio::time::sleep(wait).await;
    match slots::take_pending_run(&deps.db, &skill_id, at).await {
        Ok(true) => {}
        Ok(false) => {
            tracing::info!(skill_id, "the window's run already started; skipping the repeat");
            return;
        }
        Err(e) => {
            tracing::warn!(skill_id, error = %e, "could not take the window's run; skipping it");
            return;
        }
    }
    if let Err(e) = crate::skill_runner::run_skill(&deps, &skill_id, "cron", None).await {
        tracing::error!(skill_id, error = %e, "scheduled cron run failed");
    }
}

/// Start waiting again for each run a restart interrupted inside its window,
/// and drop any that is more than an hour late. Returns how many it resumed.
async fn resume_pending_runs(deps: RunnerDeps) -> Result<usize> {
    let now = chrono::Utc::now();
    let mut resumed = 0;
    for (skill_id, at) in slots::pending_runs(&deps.db).await? {
        if slots::pending_run_still_due(at, now) {
            tokio::spawn(run_when_due(deps.clone(), skill_id, at));
            resumed += 1;
        } else {
            tracing::info!(skill_id, start = %at, "a run a restart interrupted missed its window; the next window runs");
            slots::take_pending_run(&deps.db, &skill_id, at).await?;
        }
    }
    Ok(resumed)
}

/// A random wait inside a spread of `minutes`, to the second.
fn spread_wait(minutes: u32) -> std::time::Duration {
    if minutes == 0 {
        return std::time::Duration::ZERO;
    }
    let secs = rand::random_range(0..u64::from(minutes) * 60);
    std::time::Duration::from_secs(secs)
}

/// Record that the slot this firing belongs to has been handled.
///
/// The slot is the scheduled occurrence, not the wake moment: a job wakes some
/// milliseconds after its slot, and stamping the wake time would walk
/// `next_due_at` forward by that drift on every single firing. Falls back to
/// the wake moment only if the expression will not yield an occurrence, which
/// keeps a strange schedule from freezing the pointer entirely.
/// Claim the slot a cron firing belongs to, and say whether to run. False
/// only when that slot already ran (or a later one did); a slot that cannot
/// be named or a failed write runs anyway, as before the claim existed.
async fn claim_fired_slot(db: &PgPool, skill_id: &str, cron_expr: &str, tz: Tz) -> bool {
    let now = chrono::Utc::now();
    let Some(cron) = slots::parse(cron_expr) else {
        return true;
    };
    let slot = slots::previous_at_or_before(&cron, tz, now).unwrap_or(now);
    let next = slots::next_after(&cron, tz, now);
    match slots::claim_slot(db, skill_id, slot, next).await {
        Ok(claimed) => claimed,
        Err(e) => {
            tracing::warn!(skill_id, error = %e, "failed to stamp fired slot");
            true
        }
    }
}

/// The UTC offset `tz` has at `at`, computed the way `Job::new_async_tz`
/// fixes it when a job is registered.
fn utc_offset_seconds(tz: Tz, at: chrono::DateTime<chrono::Utc>) -> i32 {
    use chrono::{Offset, TimeZone};
    tz.offset_from_utc_datetime(&at.naive_utc()).fix().local_minus_utc()
}

/// Resolve the timezone cron schedules are interpreted in: the box owner's
/// profile timezone, falling back to UTC if unset or unrecognized.
pub(crate) async fn resolve_schedule_tz(db: &PgPool) -> Tz {
    match crate::api::profile::get_timezone(db).await {
        Ok(Some(name)) => match name.parse::<Tz>() {
            Ok(tz) => tz,
            Err(_) => {
                tracing::warn!(timezone = %name, "unrecognized profile timezone; scheduling in UTC");
                Tz::UTC
            }
        },
        Ok(None) => Tz::UTC,
        Err(e) => {
            tracing::warn!(error = %e, "failed to read profile timezone; scheduling in UTC");
            Tz::UTC
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spread_wait_stays_inside_its_window() {
        assert!(spread_wait(0).is_zero());
        for _ in 0..200 {
            assert!(spread_wait(180) < std::time::Duration::from_secs(180 * 60));
        }
        assert_eq!(job_key("0 0 7 * * *", 0), "0 0 7 * * *");
        assert_ne!(job_key("0 0 7 * * *", 180), job_key("0 0 7 * * *", 120));
    }

    /// When the clocks go back, a re-registered job wakes again for times in
    /// the repeated hour. Its slot is already claimed, so it does not run
    /// twice; the next new slot still runs.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_slot_is_claimed_once(pool: PgPool) {
        sqlx::query("INSERT INTO app_skills (id, name, owner, schedule, command) VALUES ('tick', 'Tick', 'user', '0 30 1 * * *', '[\"true\"]')")
            .execute(&pool)
            .await
            .unwrap();
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc);
        let first = at("2031-11-02T06:30:00Z");
        assert!(slots::claim_slot(&pool, "tick", first, None).await.unwrap());
        assert!(!slots::claim_slot(&pool, "tick", first, None).await.unwrap(), "the same slot ran twice");
        assert!(!slots::claim_slot(&pool, "tick", at("2031-11-01T06:30:00Z"), None).await.unwrap());
        assert!(slots::claim_slot(&pool, "tick", at("2031-11-03T07:30:00Z"), None).await.unwrap());
    }

    // Requires a live Postgres: `#[sqlx::test]` provisions a scratch DB and
    // applies `core/migrations` automatically. Set DATABASE_URL when running.
    /// A window's run is written down before the wait, so a restart finds it,
    /// and two tasks reaching it start it once.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_waiting_run_survives_a_restart_and_starts_once(pool: PgPool) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, schedule, command) VALUES
               ('win', 'win', 'system', '0 0 7 * * *', 'echo'),
               ('off', 'off', 'system', '0 0 7 * * *', 'echo')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let at = chrono::DateTime::parse_from_rfc3339("2031-11-03T08:51:00Z").unwrap().with_timezone(&chrono::Utc);
        slots::set_pending_run(&pool, "win", at).await.unwrap();
        slots::set_pending_run(&pool, "off", at).await.unwrap();
        sqlx::query("UPDATE app_skills SET enabled = FALSE WHERE id = 'off'").execute(&pool).await.unwrap();

        let waiting = slots::pending_runs(&pool).await.unwrap();
        assert_eq!(waiting, vec![("win".to_string(), at)], "a disabled skill's run stays put");

        assert!(slots::take_pending_run(&pool, "win", at).await.unwrap());
        assert!(!slots::take_pending_run(&pool, "win", at).await.unwrap(), "the run started twice");
        assert!(slots::pending_runs(&pool).await.unwrap().is_empty());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_restart_resumes_a_due_run_and_drops_a_late_one(pool: PgPool) {
        insert_skill(&pool, "soon", "0 0 7 * * *").await;
        insert_skill(&pool, "late", "0 0 7 * * *").await;
        let soon = now_pg() + chrono::Duration::hours(2);
        let late = now_pg() - chrono::Duration::hours(2);
        slots::set_pending_run(&pool, "soon", soon).await.unwrap();
        slots::set_pending_run(&pool, "late", late).await.unwrap();

        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        assert_eq!(resume_pending_runs(deps).await.unwrap(), 1);
        assert_eq!(slots::pending_runs(&pool).await.unwrap(), vec![("soon".to_string(), soon)]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn test_scheduler_creation(pool: PgPool) {
        let yjs_state = YjsState::new(pool.clone());
        let result = Scheduler::new(pool, yjs_state).await;
        assert!(result.is_ok());
    }

    /// `Utc::now()` truncated to what Postgres can actually store.
    ///
    /// `timestamptz` keeps microseconds; `Utc::now()` carries nanoseconds. A
    /// timestamp written and read back therefore differs from the one
    /// generated, by whatever sub-microsecond remainder the clock handed out —
    /// so `assert_eq!` against the original fails roughly 999 times in 1000.
    /// It passed locally often enough to look stable and failed in CI.
    ///
    /// Truncate at the source: the value written is then the value returned.
    fn now_pg() -> chrono::DateTime<chrono::Utc> {
        use chrono::SubsecRound;
        chrono::Utc::now().trunc_subsecs(6)
    }

    async fn insert_skill(pool: &PgPool, id: &str, cron: &str) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, schedule, command)
             VALUES ($1, $1, 'system', $2, 'echo')",
        )
        .bind(id)
        .bind(cron)
        .execute(pool)
        .await
        .expect("insert skill");
    }

    async fn scheduler(pool: &PgPool) -> Scheduler {
        let yjs = YjsState::new(pool.clone());
        Scheduler::new(pool.clone(), yjs).await.expect("scheduler")
    }

    /// The regression this whole refresh loop exists for: a source connected
    /// while the box is running has its skill rows written by reconcile, and
    /// the scheduler must pick them up without a restart. Before this, jobs
    /// were registered once at boot and a later row simply never fired.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn picks_up_skills_created_after_the_first_sync(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 0, "empty catalog");

        insert_skill(&pool, "plaid-transactions-sync.cred_x", "0 */30 * * * *").await;

        assert_eq!(sched.sync_jobs().await.unwrap(), 1, "new row scheduled");
        assert_eq!(sched.sync_jobs().await.unwrap(), 0, "already registered");
    }

    /// A skill whose account needs a new sign-in has nothing to run with, so
    /// it is not scheduled, and it is picked up once the account is active.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn leaves_a_skill_unscheduled_while_its_account_needs_a_sign_in(pool: PgPool) {
        let set_status = |status: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query("UPDATE credentials SET status = $1 WHERE id = 'cred_s'")
                    .bind(status)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        };
        sqlx::query(
            "INSERT INTO credentials (id, kind, key, name, status, secrets_ciphertext) \
             VALUES ('cred_s', 'source', 'strava', 'Strava', 'reauth_required', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, schedule, command, credential_id) \
             VALUES ('strava-activities-sync.cred_s', 'Strava', 'system', '0 */30 * * * *', 'echo', 'cred_s')",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut sched = scheduler(&pool).await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 0, "not scheduled while the account needs a sign-in");

        set_status("active").await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 1, "scheduled once the account is active");

        set_status("reauth_required").await;
        sched.sync_jobs().await.unwrap();
        assert!(
            !sched.registered.contains_key("strava-activities-sync.cred_s"),
            "unscheduled when the account needs a sign-in again"
        );
    }

    /// Retiming a skill in the UI has to take effect, so a changed cron must
    /// read as a change and not as "already registered".
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn reregisters_an_skill_whose_cron_changed(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 * * * *").await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 1);

        sqlx::query("UPDATE app_skills SET schedule = '0 */5 * * * *' WHERE id = 'a'")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(sched.sync_jobs().await.unwrap(), 1, "retimed → re-registered");
        assert_eq!(
            sched.registered.get("a").map(|(c, _, _)| c.as_str()),
            Some("0 */5 * * * *")
        );
    }

    /// A job registered before a DST change keeps the old UTC offset inside
    /// tokio-cron-scheduler, so a daily 9:00 fires at 8:00 or 10:00 until the
    /// job is registered again. The sync pass must re-register it, and must
    /// not treat it as retimed: the slot pointer still belongs to its schedule.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn reregisters_a_job_whose_utc_offset_changed(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 9 * * *").await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 1);
        let (_, due_before) = pointer(&pool, "a").await;
        assert!(due_before.is_some(), "the first sync seeds the pointer");

        // The offset the job was registered under, an hour away from now's.
        sched.registered.get_mut("a").unwrap().1 += 3600;

        assert_eq!(sched.sync_jobs().await.unwrap(), 1, "new offset → re-registered");
        let tz = resolve_schedule_tz(&pool).await;
        assert_eq!(
            sched.registered.get("a").map(|(_, o, _)| *o),
            Some(utc_offset_seconds(tz, chrono::Utc::now()))
        );
        assert_eq!(pointer(&pool, "a").await.1, due_before, "the slot pointer is kept");
        assert_eq!(sched.sync_jobs().await.unwrap(), 0, "and then left alone");
    }

    /// The offset is read the way the scheduler crate fixes it, so it moves
    /// across a DST change.
    #[test]
    fn the_utc_offset_moves_across_dst() {
        let ny: Tz = "America/New_York".parse().unwrap();
        let summer = chrono::DateTime::parse_from_rfc3339("2026-10-31T12:00:00Z").unwrap();
        let winter = chrono::DateTime::parse_from_rfc3339("2026-11-02T12:00:00Z").unwrap();
        assert_eq!(utc_offset_seconds(ny, summer.into()), -4 * 3600);
        assert_eq!(utc_offset_seconds(ny, winter.into()), -5 * 3600);
    }

    type Utc0 = chrono::DateTime<chrono::Utc>;

    async fn pointer(pool: &PgPool, id: &str) -> (Option<Utc0>, Option<Utc0>) {
        sqlx::query_as("SELECT last_slot_at, next_due_at FROM app_skills WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .expect("pointer")
    }

    async fn set_due(pool: &PgPool, id: &str, due: chrono::DateTime<chrono::Utc>) {
        sqlx::query("UPDATE app_skills SET next_due_at = $2 WHERE id = $1")
            .bind(id)
            .bind(due)
            .execute(pool)
            .await
            .expect("set due");
    }

    /// Before this, nothing anywhere recorded when a skill was *supposed* to
    /// run — which is why a box that was off could not know it had missed
    /// anything, and why "expected but didn't run" was uncomputable.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn sync_seeds_the_slot_pointer(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 7 * * *").await;
        sched.sync_jobs().await.unwrap();

        let (last, next) = pointer(&pool, "a").await;
        assert!(last.is_none(), "nothing has been handled yet");
        let next = next.expect("next_due_at seeded");
        assert!(next > chrono::Utc::now(), "the owed slot is in the future");
    }

    /// A newly scheduled skill has missed nothing — it did not exist yet.
    /// Seeding must never look like a missed slot, or every skill would fire
    /// once the moment it was created.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_freshly_seeded_skill_does_not_catch_up(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 7 * * *").await;
        sched.sync_jobs().await.unwrap();
        sched.sync_jobs().await.unwrap();

        let (last, _) = pointer(&pool, "a").await;
        assert!(last.is_none(), "no slot was handled, so none was missed");
    }

    /// The box was asleep at 7am. On waking, the daily slot is owed and inside
    /// its period, so it is caught up once and the pointer advances.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_missed_daily_slot_is_caught_up_once(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 7 * * *").await;
        sched.sync_jobs().await.unwrap();

        let missed = now_pg() - chrono::Duration::hours(3);
        set_due(&pool, "a", missed).await;
        sched.sync_jobs().await.unwrap();

        let (last, next) = pointer(&pool, "a").await;
        assert_eq!(last, Some(missed), "the missed slot is the one handled");
        assert!(
            next.expect("advanced") > chrono::Utc::now(),
            "pointer moved past the missed slot rather than sticking on it"
        );
    }

    /// A 15-minute sync that missed a tick is served by the next tick, not by
    /// a backfill. The pointer still advances — otherwise it would read as
    /// overdue forever and nag from the needs-attention strip.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_missed_frequent_slot_advances_without_catching_up(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 */15 * * * *").await;
        sched.sync_jobs().await.unwrap();

        let missed = now_pg() - chrono::Duration::hours(2);
        set_due(&pool, "a", missed).await;
        sched.sync_jobs().await.unwrap();

        let (last, next) = pointer(&pool, "a").await;
        assert_eq!(last, Some(missed));
        assert!(next.expect("advanced") > chrono::Utc::now());
    }

    /// Retiming must not leave the old schedule's owed slot behind: it would
    /// read as permanently overdue, and could fire a catch-up for a slot the
    /// new schedule does not have.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn retiming_reseeds_the_pointer(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 7 * * *").await;
        sched.sync_jobs().await.unwrap();
        let (_, before) = pointer(&pool, "a").await;

        sqlx::query("UPDATE app_skills SET schedule = '0 0 22 * * *' WHERE id = 'a'")
            .execute(&pool)
            .await
            .unwrap();
        sched.sync_jobs().await.unwrap();

        let (_, after) = pointer(&pool, "a").await;
        assert!(after.is_some(), "reseeded from the new schedule");
        assert_ne!(before, after, "the old schedule's slot did not survive");
    }

    /// A finished skill must not be scheduled. Archiving sets enabled = FALSE
    /// so this was covered in practice, but the query never said so — and
    /// `slots::overdue` DID filter archived rows, so the two disagreed about
    /// what counts as live.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_finished_skill_is_never_scheduled(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 7 * * *").await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 1);

        sqlx::query(
            "UPDATE app_skills SET archived_at = now(), enabled = FALSE WHERE id = 'a'",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(sched.sync_jobs().await.unwrap(), 0);
        assert!(sched.registered.is_empty(), "unregistered once finished");

        // Enabled again but still archived — the belt-and-braces case, and the
        // one the enabled-only query would have re-scheduled.
        sqlx::query("UPDATE app_skills SET enabled = TRUE WHERE id = 'a'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(sched.sync_jobs().await.unwrap(), 0, "still finished");
    }

    /// Disabling or deleting a skill must unregister it, or a disconnected
    /// source would keep firing until the next restart.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn drops_disabled_and_deleted_skills(pool: PgPool) {
        let mut sched = scheduler(&pool).await;
        insert_skill(&pool, "a", "0 0 * * * *").await;
        insert_skill(&pool, "b", "0 0 * * * *").await;
        assert_eq!(sched.sync_jobs().await.unwrap(), 2);

        sqlx::query("UPDATE app_skills SET enabled = FALSE WHERE id = 'a'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM app_skills WHERE id = 'b'")
            .execute(&pool)
            .await
            .unwrap();

        assert_eq!(sched.sync_jobs().await.unwrap(), 0, "nothing new to add");
        assert!(sched.registered.is_empty(), "both unregistered");
    }
}
