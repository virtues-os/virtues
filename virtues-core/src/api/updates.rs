//! Update status and channel, for Settings → Box.
//!
//! The Mac app has self-updated on a 6h poll since it shipped; the box has
//! never had an update path in the UI at all — `sudo virtues update` typed at
//! a terminal was the whole story, and nothing told you there was anything to
//! update to. This is the missing half.
//!
//! ## On checking in the background
//!
//! This module used to argue that checking must be on demand, because a
//! background poll would mean the appliance calling GitHub on its own
//! initiative. That reasoning doesn't survive contact with the numbers. The box
//! already calls GitHub the moment anyone opens this screen, and a check is two
//! small requests that reveal nothing but that a box exists. The real cost was
//! never the check — it was conflating the check with the ~120MB download that
//! used to follow it inside a single function.
//!
//! Now they are separate operations, so they get separate policies:
//!
//! · **Checking** is cheap and happens on a timer, on both channels.
//! · **Downloading** happens on a timer only on `stable`, where a release lands
//!   every few weeks. On `prerelease` a build lands most days and gets
//!   installed rarely, so a box on that channel checks and waits to be asked.
//! · **Activating** — the part that restarts the box and runs migrations —
//!   happens once a night, on both channels, unless the owner turns it off.
//!
//! ## On applying in the background
//!
//! This module used to refuse to activate anything on its own: with no fleet
//! telemetry there is no way to notice a bad release and halt it, so the human
//! pressing the button was the halt mechanism. In practice the button went
//! unpressed — boxes sat three and four stable releases behind, carrying bugs
//! that had long been fixed. A box that never updates is its own kind of bad
//! release, and one no rollback can reach.
//!
//! So the nightly pass (`virtues auto-update`, fired by [`spawn`]) installs
//! what it prepared, and the halts moved into the box itself: preflight refuses
//! a release the schema can't take, activation dumps the database before any
//! migration and flips back on failure, and a release that failed once is
//! never retried automatically. The owner can still turn the whole thing off.

use serde::{Deserialize, Serialize};

use crate::cli::channel::{self, Channel};
use crate::service::RootVerb;
use crate::error::{Error, Result};

#[derive(Debug, Serialize)]
pub struct UpdateStatus {
    /// This binary's version. The BUILD COUNTER (`CARGO_PKG_VERSION`), which is
    /// not what the box is running — see `running_version`. Kept because the
    /// number is still the migration/compat coordinate everything else speaks.
    pub current: String,
    /// The stored update PREFERENCE: `stable` | `prerelease`. What the box will
    /// be offered next, not what it is on now.
    pub channel: String,
    /// RELEASE IDENTITY — what this box is actually running, from the baked
    /// build tag (`git describe`). `edge`, `staging.4`, `v0.3.0`, `dev`.
    ///
    /// Separate from `current` on purpose, and the distinction this endpoint
    /// used to lose: every prerelease build reports the same bare crate version,
    /// so a screen showing `current` told an owner on `edge` they were running
    /// "0.3.0" — the number of a release their build is AHEAD of.
    pub running_version: String,
    /// The channel of the RUNNING BUILD, derived from that same tag:
    /// `stable` | `staging` | `edge` | `dev`. Compare with `channel` to see a
    /// box whose build came from a different track than its preference — the
    /// state that made this screen offer a downgrade as an update.
    pub running_channel: String,
    /// The running build came off a different, later track than the channel
    /// being followed — so the newest tag on that channel is probably BEHIND
    /// this box, and offering it would be a downgrade.
    pub running_ahead: bool,
    /// Newest tag on the followed channel, or `None` if the lookup failed.
    pub latest: Option<String>,
    /// Whether `latest` is something other than what's running.
    pub update_available: bool,
    /// A release already downloaded, verified, and preflighted — activating it
    /// is a flip, migrations, and a restart, with no transfer left to do.
    /// `None` means an update (if any) still has to be fetched first.
    pub staged: Option<crate::cli::update::StagedRelease>,
    /// Set when the lookup failed, so the UI can say "couldn't check" instead
    /// of "up to date" — those are very different claims.
    pub check_error: Option<String>,
    /// The nightly pass: whether it is on, and what it last did.
    pub auto_update: AutoUpdateStatus,
    /// On a Mac, how the last update the server asked the updater for ended
    /// (`service::last_root_result`). Always `None` on Linux.
    pub last_request: Option<crate::service::RootResult>,
    /// The command that updates this server by hand. The iPhone app carries
    /// its own copy of Settings, so it can be newer than the server; a server
    /// from before the rename sends nothing, and the app shows the old name.
    pub update_command: &'static str,
}

/// Body of `PUT /api/system/update/channel`, which carries both update
/// preferences. Each field is optional so either can change alone; older
/// clients send only `channel`.
#[derive(Debug, Deserialize)]
pub struct SetChannelRequest {
    pub channel: Option<String>,
    pub auto_update: Option<bool>,
}

/// Current version + channel, and whether the channel has something newer.
pub async fn status() -> UpdateStatus {
    let channel = channel::current();
    let current = env!("CARGO_PKG_VERSION").to_string();
    let staged = crate::cli::update::staged_release();

    let latest = match channel {
        Channel::Stable => crate::cli::update::fetch_latest_tag().await,
        Channel::Prerelease => crate::cli::update::fetch_latest_prerelease().await,
    };

    match latest {
        Ok(tag) => {
            let target = tag.trim_start_matches('v');

            // Ask what commit the tag points at. This is the only comparison
            // that works on BOTH channels: stable tags carry their identity in
            // the semver, but every prerelease build reports the bare crate
            // version, so version equality there compares two identical strings
            // and always says "yes, newer". That was this endpoint's answer on
            // `prerelease` until now — permanently, regardless of the truth.
            //
            // Two small requests, and only when this screen is open or the
            // scheduled check runs. The tarball that also carries this answer is
            // ~120MB, which is the entire argument for asking this way.
            let commit = crate::cli::update::fetch_tag_sha(&tag).await.ok();
            let by_commit = match (&commit, crate::cli::update::running_commit()) {
                (Some(sha), Some(_)) => Some(!crate::cli::update::is_running_commit(sha)),
                // Either the lookup failed or this binary can't say what commit
                // it is (a dev build). Fall through rather than guess.
                _ => None,
            };

            // OFF-CHANNEL BUILD. A box running `edge`/`staging` while its
            // preference says stable is normally AHEAD of the newest stable
            // tag, so "v0.3.0 is available" offered a downgrade as an update —
            // seen live on a box running an edge build newer than the tag it
            // was being offered (2026-08-13).
            //
            // We cannot prove ancestry without asking about every commit
            // between, so this does not claim the box is newer; it declines to
            // claim it is OLDER. The UI says which build is running and what
            // the channel holds, and lets the owner decide — the same
            // human-is-the-halt-mechanism argument the rest of this module
            // rests on.
            let running_ahead = channel == Channel::Stable
                && matches!(crate::codename::channel(), "edge" | "staging" | "dev");

            // A staged release IS an available update, whatever the comparison
            // concluded — we already downloaded and preflighted it, which is a
            // far stronger statement than any version string.
            let update_available = staged.is_some()
                || (!running_ahead
                    && by_commit.unwrap_or(match channel {
                        Channel::Stable => target != current,
                        Channel::Prerelease => true,
                    }));

            UpdateStatus {
                current,
                channel: channel.as_str().to_string(),
                running_version: crate::codename::version().to_string(),
                running_channel: crate::codename::channel().to_string(),
                running_ahead,
                latest: Some(tag),
                update_available,
                staged,
                check_error: None,
                auto_update: auto_update_status(),
                last_request: crate::service::last_root_result(),
                update_command: UPDATE_COMMAND,
            }
        }
        Err(e) => UpdateStatus {
            current,
            channel: channel.as_str().to_string(),
            running_version: crate::codename::version().to_string(),
            running_channel: crate::codename::channel().to_string(),
            running_ahead: false,
            latest: None,
            // A release we already hold is still installable with the network
            // down — that is rather the point of having fetched it early.
            update_available: staged.is_some(),
            staged,
            check_error: Some(e.to_string()),
            auto_update: auto_update_status(),
            last_request: crate::service::last_root_result(),
            update_command: UPDATE_COMMAND,
        },
    }
}

/// What a person types to update this server, without `sudo`.
const UPDATE_COMMAND: &str = "virtues update";

/// The update channel this server follows, by name ('stable', 'prerelease').
pub fn channel_name() -> String {
    channel::current().as_str().to_string()
}

/// Switch channels.
///
/// Note the asymmetry going back to stable: a box on `prerelease` is usually
/// *ahead* of the newest stable tag, and `virtues update`'s downgrade guard
/// refuses to move backwards. So switching to stable doesn't roll anything
/// back — it means "stop taking prereleases", and the box stays where it is
/// until stable catches up. The UI has to say that plainly, or it reads as the
/// setting having silently failed.
pub fn set_channel(req: SetChannelRequest) -> Result<UpdateChannelResponse> {
    if let Some(name) = &req.channel {
        let channel = Channel::parse(name).ok_or_else(|| {
            Error::Other(format!(
                "unknown channel {name:?} — expected 'stable' or 'prerelease'"
            ))
        })?;
        channel::set(channel)?;
    }
    if let Some(on) = req.auto_update {
        crate::cli::auto_update::set_enabled(on)?;
    }

    Ok(UpdateChannelResponse {
        channel: channel::current().as_str().to_string(),
        auto_update: auto_update_status(),
    })
}

#[derive(Debug, Serialize)]
pub struct UpdateChannelResponse {
    pub channel: String,
    pub auto_update: AutoUpdateStatus,
}

// ─────────────────────────────────────────────────────────────────────────────
// Apply
// ─────────────────────────────────────────────────────────────────────────────

const BINARY_PATH: &str = "/usr/local/bin/virtues";

#[derive(Debug, Serialize)]
pub struct ApplyResponse {
    /// Where the update runs: its transient unit on Linux, for
    /// `journalctl -u`, or the updater job on a Mac.
    pub unit: String,
    /// Whether this is activating an already-staged release (seconds) or
    /// fetching one first (minutes). The client's waiting copy depends on it —
    /// telling someone to expect a couple of minutes for something that takes
    /// fifteen seconds trains them to distrust the next estimate.
    pub staged: bool,
    /// What the client should expect next, in plain words.
    pub detail: String,
}

/// How often the box looks for a release worth fetching.
///
/// Matches the Mac app's existing cadence, which has run since it shipped. On
/// the overwhelmingly common pass there is nothing to do and this costs two
/// small API calls; a release only lands every few weeks.
pub const PREPARE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

/// How long after boot the first check waits.
///
/// A box coming up has migrations to finish, sidecars to load, and collectors
/// reconnecting. Fetching ~120MB into the middle of that would make an update
/// the reason a restart felt slow — which is precisely the impression this
/// whole mechanism exists to avoid.
pub const PREPARE_FIRST_DELAY: std::time::Duration = std::time::Duration::from_secs(300);

/// Local hour the nightly pass starts, in the owner's home timezone. Before the
/// 04:00 backup skill, so the night's backup captures the release the box
/// will actually run tomorrow — and the activation takes its own pre-migration
/// dump regardless.
const NIGHTLY_HOUR: u32 = 3;

/// Spread over the half hour after [`NIGHTLY_HOUR`], so every box on a channel
/// doesn't ask GitHub for the same tarball in the same second.
const NIGHTLY_JITTER_SECS: i64 = 30 * 60;

/// Kick off a background prepare, if this box is one that should do that.
///
/// Returns `Ok(false)` when the box deliberately skips — not a real install, or
/// on a channel that doesn't auto-fetch — so the caller can stay quiet about
/// the normal case instead of logging a failure that isn't one.
///
/// ## Why a root verb and not a direct call
///
/// Two reasons, either sufficient. `prepare` writes into
/// `/usr/local/share/virtues` and needs root; this server runs as the service
/// user. And a ~120MB transfer has no business living inside the
/// request-serving process. `service::request_root_verb` runs it in its own
/// transient unit on Linux, where `journalctl -u virtues-prepare` shows it and
/// it can be killed on its own, and in the `com.virtues.updater` job on a Mac.
///
/// Unlike [`apply`], nothing here restarts the box, so there is no cgroup
/// hazard to design around; this is about privilege and isolation only.
///
/// ## Why stable only
///
/// A stable release lands every few weeks and is nearly always wanted, so
/// fetching it early is a good trade. A prerelease lands most days and is
/// installed rarely — auto-fetching that channel would mean ~120MB a day, on
/// the boxes (Q6A, Jetson) least able to spare the bandwidth or the disk, for a
/// release that usually gets skipped. Boxes on `prerelease` still get an honest
/// answer from [`status`]; they just wait to be asked before downloading.
pub fn spawn_prepare() -> Result<bool> {
    if !std::path::Path::new(BINARY_PATH).exists() {
        return Ok(false);
    }
    if channel::current() != Channel::Stable {
        return Ok(false);
    }

    crate::service::request_root_verb(RootVerb::Prepare, "virtues prepare (scheduled)")?;
    Ok(true)
}

/// Fire the nightly pass in its own unit. Same shape as [`spawn_prepare`], and
/// for the same reasons — plus the one [`apply`] documents: activation restarts
/// `virtues.service`, so it cannot live in this process's cgroup.
pub fn spawn_auto_update() -> Result<bool> {
    if !std::path::Path::new(BINARY_PATH).exists() {
        return Ok(false);
    }
    if !crate::cli::auto_update::enabled() {
        return Ok(false);
    }

    crate::service::request_root_verb(RootVerb::AutoUpdate, "virtues auto-update (nightly)")?;
    Ok(true)
}

/// The zone "3 AM" is read in: the home timezone saved in the profile, which
/// the owner sets in Settings. The OS clock is only a fallback, because a box
/// installed from a stock image usually keeps it on UTC, which put the pass in
/// the owner's evening.
async fn nightly_zone(pool: &sqlx::PgPool) -> chrono_tz::Tz {
    let saved = match crate::api::profile::get_timezone(pool).await {
        Ok(tz) => tz,
        Err(e) => {
            tracing::warn!(error = %e, "update: couldn't read the home timezone; using the system clock");
            None
        }
    };
    saved
        .or_else(crate::timezone::system_timezone)
        .and_then(|name| name.parse().ok())
        .unwrap_or(chrono_tz::UTC)
}

/// The next nightly slot strictly after `now`: [`NIGHTLY_HOUR`] in `tz`, plus
/// this box's fixed offset into the jitter window. A DST gap at that hour
/// falls back to UTC for that one night rather than skipping it.
fn next_nightly(
    now: chrono::DateTime<chrono::Utc>,
    tz: chrono_tz::Tz,
    jitter_secs: i64,
) -> chrono::DateTime<chrono::Utc> {
    use chrono::{Duration, TimeZone};
    let local = now.with_timezone(&tz);
    let mut day = local.date_naive();
    loop {
        let at = day.and_hms_opt(NIGHTLY_HOUR, 0, 0).expect("valid hour");
        let slot = tz
            .from_local_datetime(&at)
            .earliest()
            .map(|t| t.with_timezone(&chrono::Utc))
            .unwrap_or_else(|| chrono::Utc.from_utc_datetime(&at))
            + Duration::seconds(jitter_secs);
        if slot > now {
            return slot;
        }
        day = day.succ_opt().expect("date in range");
    }
}

/// Run [`spawn_prepare`] on a timer for the life of the server.
///
/// Deliberately fire-and-forget. Nothing downstream waits on the result,
/// because nothing should: a box that couldn't reach GitHub, or is on a channel
/// that doesn't auto-fetch, or isn't a real install at all, is a box that
/// carries on exactly as before. The only visible consequence of this loop
/// working is that an update someone chooses to install is already on disk.
pub fn spawn(pool: sqlx::PgPool) {
    tokio::spawn(async move {
        tokio::time::sleep(PREPARE_FIRST_DELAY).await;
        loop {
            // Asking returns as soon as the work is queued, but on Linux it is
            // still a fork+exec, and a request-serving runtime thread is not
            // the place to do one.
            match tokio::task::spawn_blocking(spawn_prepare).await {
                Ok(Ok(true)) => tracing::info!("update: scheduled prepare started"),
                // Skipped on purpose — a dev checkout, or the prerelease
                // channel. Not worth a line every six hours.
                Ok(Ok(false)) => {}
                // Includes the ordinary case of a prepare already running, which
                // collides on the unit name. Warn rather than error: the next
                // pass will do it, and nothing is broken.
                Ok(Err(e)) => tracing::warn!("update: scheduled prepare did not start: {e}"),
                Err(e) => tracing::warn!("update: prepare task panicked: {e}"),
            }
            tokio::time::sleep(PREPARE_INTERVAL).await;
        }
    });

    // The nightly pass. Fixed per process, so a box restarted mid-window
    // doesn't draw a second slot the same night.
    let jitter = rand::random_range(0..NIGHTLY_JITTER_SECS);
    tokio::spawn(async move {
        loop {
            // Read every night, so a home timezone changed in Settings
            // moves the next pass without a restart.
            let at = next_nightly(chrono::Utc::now(), nightly_zone(&pool).await, jitter);
            // Wake at least hourly and re-check the wall clock: a monotonic
            // sleep of many hours drifts from it across a suspend or a clock
            // step, and the whole point is to land at night.
            loop {
                let left = at - chrono::Utc::now();
                if left <= chrono::Duration::zero() {
                    break;
                }
                let step = left.to_std().unwrap_or_default().min(std::time::Duration::from_secs(3600));
                tokio::time::sleep(step).await;
            }
            match tokio::task::spawn_blocking(spawn_auto_update).await {
                Ok(Ok(true)) => tracing::info!("update: nightly auto-update started"),
                Ok(Ok(false)) => {}
                Ok(Err(e)) => tracing::warn!("update: nightly auto-update did not start: {e}"),
                Err(e) => tracing::warn!("update: auto-update task panicked: {e}"),
            }
            // Never twice in one window, even if the unit returned instantly.
            tokio::time::sleep(std::time::Duration::from_secs(60 * 60)).await;
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// Automatic updates (Settings)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct AutoUpdateStatus {
    pub enabled: bool,
    /// Local hour the nightly pass starts, for the Settings sentence.
    pub hour: u32,
    #[serde(flatten)]
    pub last: crate::cli::auto_update::LastRun,
    /// `last.update_failed` under its old name. The iPhone app carries its
    /// own copy of Settings, and a copy from before the rename reads only
    /// this one.
    // TODO(2026-12-09): migrate the apps off `upgrade_failed`, then drop it.
    pub upgrade_failed: Option<crate::cli::auto_update::UpdateFailed>,
}

fn auto_update_status() -> AutoUpdateStatus {
    let last = crate::cli::auto_update::last();
    AutoUpdateStatus {
        enabled: crate::cli::auto_update::enabled(),
        hour: NIGHTLY_HOUR,
        upgrade_failed: last.update_failed.clone(),
        last,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn next_nightly_is_strictly_after_now_and_within_a_day() {
        for h in 0..24 {
            let now = Utc.with_ymd_and_hms(2026, 9, 24, h, 17, 0).unwrap();
            let at = next_nightly(now, chrono_tz::UTC, 600);
            assert!(at > now);
            assert!(at - now <= chrono::Duration::hours(25));
        }
    }

    #[test]
    fn next_nightly_lands_at_three_in_the_given_zone() {
        use chrono::Timelike;
        let tz = chrono_tz::America::Chicago;
        // 21:00 in Chicago, after a UTC 3 AM would already have passed.
        let now = Utc.with_ymd_and_hms(2026, 12, 3, 3, 0, 0).unwrap();
        let at = next_nightly(now, tz, 0).with_timezone(&tz);
        assert_eq!((at.hour(), at.minute()), (NIGHTLY_HOUR, 0));
        assert_eq!(at.date_naive(), chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap());
    }
}

/// Start an update and return immediately.
///
/// ## Why this cannot just run `virtues update` as a child
///
/// `update` does `systemctl stop virtues` → flip → migrate →
/// `systemctl start virtues`. This server *is* `virtues.service`. A child
/// process inherits the service's cgroup, so the moment the update stops the
/// unit, systemd kills the whole cgroup — including the update itself, midway
/// through, with the symlink possibly already flipped and migrations not yet
/// run. The update would reliably kill itself at its most dangerous moment.
///
/// `systemd-run` puts it in its own transient unit and therefore its own
/// cgroup, which survives the restart of ours. That is the whole reason it is
/// here; it is not a stylistic choice. On a Mac the `com.virtues.updater` job
/// runs it, which launchd keeps apart from the server's job in the same way
/// (`service::request_root_verb`).
///
/// ## Privilege
///
/// On a Mac the service user has no sudo, and the updater accepts only the
/// four verbs in `service::RootVerb`. The rest of this section is Linux.
///
/// The `virtues` account already holds `NOPASSWD: ALL`
/// (`/etc/sudoers.d/virtues`, written by the installer) because the auth-gated
/// web terminal is an admin shell and the account has no password to
/// authenticate against interactively. So this adds no privilege that the
/// server did not already have — it is a *use* of an existing grant, not a new
/// one. The overhaul plan called for installing a narrow grant for exactly this
/// subcommand; that would be strictly worse than it sounds, because it would
/// sit alongside the broad grant rather than replacing it, and read as if the
/// surface were narrower than it is. Narrowing the existing grant is real work
/// and belongs with the terminal, not here.
///
/// ## No user input reaches the command line
///
/// The argv is fixed. The channel comes from the state-root file that
/// `virtues update` reads for itself, never from the request — so there is no
/// path from an HTTP body to a root command's arguments.
pub fn apply() -> Result<ApplyResponse> {
    if !std::path::Path::new(BINARY_PATH).exists() {
        return Err(Error::Other(format!(
            "{BINARY_PATH} is not installed — this looks like a dev checkout \
             rather than a box, and there is nothing to update"
        )));
    }

    // Use what's already on disk. A prepared release has been downloaded,
    // checksummed, and preflighted, so `update` would spend minutes fetching a
    // byte-identical copy of a slot it is standing next to.
    //
    // Falls back to the full path when nothing is staged, which keeps this
    // endpoint working exactly as before on a box that has never prepared —
    // including one that just switched channels and hasn't checked yet.
    let staged = crate::cli::update::staged_release().is_some();
    let verb = if staged { RootVerb::Activate } else { RootVerb::Update };

    // A second press while an update runs joins it. Starting the unit again
    // fails on its name ("Unit virtues-update.service was already loaded"),
    // which read as a failed update while the first one was going fine.
    if crate::service::manager() == crate::service::Manager::Systemd
        && crate::cli::update::unit_running(&format!("{}.service", verb.unit()))
    {
        return Ok(ApplyResponse {
            unit: verb.unit().to_string(),
            staged,
            detail: "An update is already running. Your server restarts when it \
                     finishes, and every connected device drops and reconnects."
                .to_string(),
        });
    }

    // Surfaces the actual reason on failure. "Update failed" with nothing
    // behind it is the thing that sends someone to SSH into the box to find
    // out why.
    let unit = crate::service::request_root_verb(verb, "virtues update (started from Settings)")?;

    Ok(ApplyResponse {
        unit,
        staged,
        detail: if staged {
            "The release is already downloaded, so this is a restart and a \
             migration — well under a minute. Every connected device drops, \
             not just this one."
                .to_string()
        } else {
            "The box will stop serving for a moment while it restarts. \
             Every connected device drops, not just this one."
                .to_string()
        },
    })
}
