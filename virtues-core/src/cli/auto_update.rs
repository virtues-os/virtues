//! `virtues auto-update` — the nightly pass: prepare, then activate.
//!
//! The server fires this once a night (see `api::updates::spawn`) in its own
//! transient unit, `virtues-auto-update`, because activating restarts the very
//! service that would otherwise be running it. It is also safe to run by hand:
//! it does exactly what the night would.
//!
//! Every box follows its channel automatically, `stable` and `prerelease`
//! alike, unless the owner turns it off in Settings. The halt mechanisms that
//! remain are the ones `update` already has — preflight refuses a release the
//! schema can't take, activation dumps the database before migrating and
//! flips back on any failure — plus one this module adds: a release that
//! failed to activate is not retried. The box waits for a newer build, or for
//! a person, instead of restarting into the same failure every night.
//!
//! State is two files in the state root, beside `channel`, for the same reason
//! the channel lives there: this runs as root with no database.

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::update::{self, Prepared};

/// `off` turns the nightly pass off. Absent, or anything else, means on — the
/// default for every box, including ones that predate the setting.
fn enabled_path() -> PathBuf {
    crate::paths::data_dir().join("auto-update")
}

/// What the last nightly pass did. Written by this command (root), read by the
/// server for Settings.
fn last_path() -> PathBuf {
    crate::paths::data_dir().join("auto-update.json")
}

pub fn enabled() -> bool {
    fs::read_to_string(enabled_path())
        .map(|s| s.trim() != "off")
        .unwrap_or(true)
}

/// Persist the setting. The server calls this as the service user, which owns
/// the state root.
pub fn set_enabled(on: bool) -> Result<(), crate::Error> {
    let path = enabled_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| crate::Error::Other(format!("create {}: {e}", dir.display())))?;
    }
    fs::write(&path, if on { "on\n" } else { "off\n" })
        .map_err(|e| crate::Error::Other(format!("write {}: {e}", path.display())))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LastRun {
    /// When the pass last ran at all, whatever it concluded.
    pub checked_at: Option<DateTime<Utc>>,
    /// The last time it tried to install something. Kept across nights on
    /// which there was nothing to do, so Settings can still say when the box
    /// last moved.
    pub install: Option<Install>,
    /// Why the last pass stopped short, when it did: the download failed, or
    /// the staged release is one that already failed to install.
    pub problem: Option<String>,
    /// The last `virtues update` that failed, by hand or from Settings'
    /// Install button. Most stop before anything changes (a download, the
    /// space check, preflight), and nothing else records those, so without
    /// it the page could only wait and time out. Kept apart from `install`
    /// so the night still tries the release once the cause is fixed.
    /// Releases from before the rename wrote it as `upgrade_failed`.
    #[serde(default, alias = "upgrade_failed")]
    pub update_failed: Option<UpdateFailed>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateFailed {
    pub at: DateTime<Utc>,
    pub error: String,
    /// Set when the server's storage is too full to take the release.
    pub no_space: Option<update::NoSpace>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Install {
    pub at: DateTime<Utc>,
    pub from: String,
    /// The release slot, `<tag>-<sha7>`.
    pub to: String,
    pub ok: bool,
    pub error: Option<String>,
    /// Set when the server's storage was too full to take the release.
    #[serde(default)]
    pub no_space: Option<update::NoSpace>,
}

/// The record, or an empty one. A missing or corrupt file means "never ran",
/// which is the truth on every box until its first night.
pub fn last() -> LastRun {
    fs::read(last_path())
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

fn save(run: &LastRun) {
    let Ok(body) = serde_json::to_vec_pretty(run) else { return };
    let path = last_path();
    let tmp = path.with_extension("json.tmp");
    // Best-effort: a record that fails to write must never fail an update
    // that succeeded. The journal still has the whole story.
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub async fn run() -> Result<(), crate::Error> {
    if !enabled() {
        super::ui::ok("automatic updates are off - nothing to do");
        return Ok(());
    }

    let mut record = last();
    record.checked_at = Some(Utc::now());
    record.problem = None;

    let slot_id = match update::prepare(false).await {
        Ok(Prepared::UpToDate) => {
            save(&record);
            super::ui::ok("already on the newest build for this channel");
            // No release tonight, but a search model change may have finished
            // or still need starting (a failed download is retried here).
            // Under the release lock, so a hand-run update can't do the same
            // work at the same moment; if one holds it, it does this itself.
            if let Ok(_lock) = update::acquire_lock() {
                super::model_set::settle_finished_change(true).await;
                super::model_set::start_recommended_change().await;
            }
            return Ok(());
        }
        Ok(Prepared::Already { slot_id }) | Ok(Prepared::Staged { slot_id }) => slot_id,
        Err(e) => {
            record.problem = Some(format!("couldn't download the update: {e}"));
            save(&record);
            return Err(e);
        }
    };

    if let Some(prev) = &record.install {
        if !prev.ok && prev.to == slot_id {
            let why = format!(
                "{slot_id} failed to install on a previous night - waiting for a newer \
                 build, or for `sudo virtues activate`"
            );
            super::ui::warn(&why);
            record.problem = Some(why);
            save(&record);
            return Ok(());
        }
    }

    let from = crate::codename::version().to_string();
    let result = update::activate_prepared().await;
    record.install = Some(install_of(from, slot_id, &result));
    save(&record);
    result
}

/// `virtues activate`: install what is staged, and record the outcome in the
/// same place the nightly pass does.
///
/// Settings' Install button runs this. Without the record, an install that
/// failed and flipped back looked, from the page, like one that worked: the
/// box went away and came back. With it, Settings can say what happened, and
/// a release that failed by hand is not retried by the night either.
///
/// A refusal for a held lock is not recorded: nothing was attempted, and
/// recording it would keep the night from ever trying that release.
pub async fn activate_recorded() -> Result<(), crate::Error> {
    let to = update::prepared_slot_id();
    // Re-launched, this process installed nothing, so it records nothing; the
    // copy records its own outcome. With nothing staged, activation refuses
    // before touching the service, and can say so here.
    if to.is_some() && update::relaunched_outside_service(update::UPDATE_UNIT)? {
        return Ok(());
    }
    let from = crate::codename::version().to_string();
    let result = update::activate_prepared().await;
    let held = matches!(&result, Err(e) if update::is_lock_held(e));
    if let (Some(to), false) = (to, held) {
        let mut record = last();
        record.install = Some(install_of(from, to, &result));
        save(&record);
    }
    result
}

/// Keep a failed `virtues update` for Settings. A success clears nothing:
/// when `update` re-launches itself outside the service, the copy that ran
/// records its own failure and then this process returns `Ok`, so clearing
/// here would erase it. Settings only reads a record newer than its click.
///
/// A refusal for a held lock is not kept, since another update is running
/// and records its own outcome.
pub fn record_update_failure(err: &crate::Error) {
    if update::is_lock_held(err) {
        return;
    }
    let error = err.to_string();
    let mut record = last();
    record.update_failed = Some(UpdateFailed { at: Utc::now(), no_space: update::NoSpace::find_and_measure(&error), error });
    save(&record);
}

fn install_of(from: String, to: String, result: &Result<(), crate::Error>) -> Install {
    Install {
        at: Utc::now(),
        from,
        to,
        ok: result.is_ok(),
        error: result.as_ref().err().map(|e| e.to_string()),
        no_space: result.as_ref().err().and_then(|e| update::NoSpace::find_and_measure(&e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record a release from before the rename wrote still reads, and is
    /// written back under the new name.
    #[test]
    fn a_failure_recorded_under_the_old_name_still_reads() {
        let old = r#"{"upgrade_failed":{"at":"2026-12-01T10:00:00Z","error":"no space","no_space":null}}"#;
        let run: LastRun = serde_json::from_str(old).unwrap();
        assert_eq!(run.update_failed.as_ref().map(|f| f.error.as_str()), Some("no space"));
        let written = serde_json::to_value(&run).unwrap();
        assert!(written.get("update_failed").is_some() && written.get("upgrade_failed").is_none(), "{written}");
    }
}
