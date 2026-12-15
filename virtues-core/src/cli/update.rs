//! `virtues update` — self-update from a GitHub Release, via atomic slots.
//!
//! A release is staged whole into `releases/<slot>/`, preflighted (the STAGED
//! binary runs `migrate --check` + a `--version` smoke before anything is
//! touched), then activated by flipping the `current` symlink — binary + web
//! + actions move together, atomically. Any failure before the flip leaves
//! the box byte-identical; any failure after flips straight back. `virtues
//! rollback` is the same flip in reverse. See `cli/slots.rs` for the layout.
//!
//! Strictly opt-in. No background auto-update — that lands when the
//! update path has been battle-tested.

use std::fs::{self, File};
use std::io::{Seek, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};

use sha2::{Digest, Sha256};

use super::{slots, ui};

const BINARY_PATH: &str = "/usr/local/bin/virtues";
pub(super) const RELEASE_REPO: &str = "virtues-os/virtues";
const USER_AGENT: &str = concat!("virtues-update/", env!("CARGO_PKG_VERSION"));

/// Transient unit an update or an activation runs under, whether Settings
/// started it or it re-launched itself out of the service (see
/// [`relaunched_outside_service`]). Named, so a second one while the first is
/// running fails on the name collision instead of starting over the top of it.
/// A release from before the rename runs its updates as `virtues-upgrade`.
/// The name no longer collides with that one, so [`acquire_lock`] takes that
/// release's lock as well as this one's.
pub(crate) const UPDATE_UNIT: &str = "virtues-update";

/// Transient unit `virtues rollback` re-launches itself under.
const ROLLBACK_UNIT: &str = "virtues-rollback";

pub async fn run(
    check: bool,
    version: Option<String>,
    pre: bool,
    force: bool,
    only: Option<String>,
) -> Result<(), crate::Error> {
    // Resolution order: explicit --version, then --pre as a one-off override,
    // then whatever channel this box is set to follow. `--pre` deliberately
    // still works without touching the stored channel — it's the "just this
    // once" escape hatch, and making it sticky would surprise anyone who has
    // used it before.
    let channel = super::channel::current();
    let target_tag = match version {
        Some(v) => v,
        None if pre || channel == super::channel::Channel::Prerelease => {
            fetch_latest_prerelease().await?
        }
        None => fetch_latest_tag().await?,
    };
    // The BAKED tag, not the crate semver. `codename::version()` documents
    // itself as the single source of truth for the version everywhere, and this
    // was the one place that reached past it to `CARGO_PKG_VERSION` — which
    // every prerelease build shares, whatever tag it was cut from. So a box on
    // `v0.1.0-staging.58` reported plain `0.1.0`, indistinguishable from
    // staging.12 or from stable, and the downgrade guard below had to be
    // switched off for the whole prerelease channel because nothing could be
    // ordered. With the real tag, `0.1.0-staging.58 < 0.1.0-staging.59 < 0.1.0`
    // orders exactly as semver says it should, and the guard works everywhere.
    let current = super::super::codename::version().trim_start_matches('v');
    let target = target_tag.trim_start_matches('v');

    ui::section("Update");
    ui::kv("current", current);
    ui::kv("channel", channel.as_str());
    ui::kv("target", target);
    println!();

    // Cheap no-op detection for any versioned tag, stable or `-staging.N`:
    // `current` is the baked release tag, so equal strings mean the same
    // release. Without this, a box already on the newest prerelease started
    // the update unit, which downloaded the tarball only to find the same SHA,
    // and the person at the terminal never saw that it had nothing to do.
    // The rolling `edge` tag does not start with a digit and still falls
    // through to the SHA comparison after download. `--force` bypasses every
    // equality short-circuit, and so does `--only`: refreshing the running
    // release's web/ is what it is for.
    let skip_if_current = equality_short_circuits(force, &only);
    let is_version_tag = target.chars().next().is_some_and(|c| c.is_ascii_digit());
    if skip_if_current && is_version_tag && target == current {
        ui::ok(&format!("already on {current} — nothing to do (--force to reinstall)"));
        return Ok(());
    }
    if check {
        let older = matches!(
            (Version::parse(current), Version::parse(target)),
            (Ok(cur), Ok(tgt)) if tgt < cur
        );
        if older {
            ui::ok(&format!("{target} is older than what's running ({current}) — nothing to apply"));
        } else {
            ui::ok(&format!("{target} is available — run `virtues update` to apply"));
        }
        return Ok(());
    }

    // Downgrade guard. A stale or tampered "latest", or an explicit older
    // `--version`, could otherwise roll the box back to a known-vulnerable
    // build.
    //
    // This used to skip the whole prerelease channel, because `current` was the
    // crate version and every staging build reported the same one — there was
    // nothing to compare. That is fixed above, so the guard now covers `--pre`
    // too: a prerelease box is exactly the box most likely to be handed a bad
    // "latest", and it was the one running without the check.
    //
    // `--force` is still the operator override, and unparseable versions (dev
    // builds, the rolling `edge` tag) skip rather than block — refusing to
    // update a box because its own version string is odd would be worse than
    // the risk being guarded against.
    if !force {
        if let (Ok(cur), Ok(tgt)) = (Version::parse(current), Version::parse(target)) {
            if tgt < cur {
                return Err(crate::Error::Other(format!(
                    "target {target} is older than current {current} — refusing to \
                     downgrade (pass --force to override)"
                )));
            }
        }
    }

    // Only root can write to /usr/local/bin or restart the service.
    if !running_as_root() {
        return Err(crate::Error::Other(
            "virtues update must run as root (try with sudo)".to_string(),
        ));
    }

    // `--only` refreshes files in the live slot and never stops the service,
    // so it can run where it was typed.
    if only.is_none() && relaunched_outside_service(UPDATE_UNIT)? {
        return Ok(());
    }

    // Single-flight: two concurrent updates interleaving binary swaps would
    // corrupt the install. Held until `run` returns (RAII). A crashed prior run
    // leaves a stale lock, which we reclaim once its PID is gone.
    let _lock = acquire_lock()?;

    let work = mkstage()?;
    let work_path: &Path = work.as_ref();
    let (tarball, asset_path) = download_release(&target_tag, work_path).await?;
    ui::ok("sha256 verified");

    ui::step("extracting…");
    // Unpacks the whole tarball under `work_path/extracted/` and returns the
    // `virtues` binary; the sibling artifacts (sidecars, web/, actions/,
    // actions-bin/) are pulled out of the same tree below.
    let new_binary = extract_binary(tarball, work_path)?;
    let extracted = work_path.join("extracted");

    // Which artifacts this tarball actually carries. Older releases ship a
    // subset — every member but `virtues` itself is optional.
    let new_llama = find_named(&extracted, "llama-server").ok();
    let web_src = find_dir_named(&extracted, "web").ok();
    let actions_src = first_dir_named(&extracted, SKILLS_DIRS);
    let actions_bin_src = first_dir_named(&extracted, SKILLS_BIN_DIRS);
    let build_json = find_named(&extracted, "BUILD.json").ok();
    let new_pdfium = find_named(&extracted, PDFIUM_DYLIB).ok();

    // Build identity from the tarball's BUILD.json (releases since the slot
    // era carry one). The SHA is the only honest identity for prerelease
    // builds — every edge build reports the same crate version.
    let build = read_build_manifest(&extracted);
    if skip_if_current {
        if let Some(sha) = build.as_ref().and_then(|b| b.sha.as_deref()) {
            let running = env!("GIT_COMMIT");
            if !running.is_empty() && running != "unknown" && sha.starts_with(&running[..running.len().min(7)]) {
                ui::ok(&format!(
                    "already on this exact build ({}) — nothing to do (--force to reinstall)",
                    &sha[..sha.len().min(7)]
                ));
                return Ok(());
            }
        }
    }

    // ── `--only web[,actions]` — the fast path ──────────────────────────────
    // Refresh just the named components IN the current slot, no binary swap,
    // no migration, no restart (web is static files; actions are re-globbed).
    // Deliberately mutates the live slot: this is the dev/UI iteration loop,
    // not a release activation.
    if let Some(list) = only {
        let dirs = InstallDirs::resolve();
        for part in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match part {
                "web" => match &web_src {
                    Some(src) => refresh_named("web UI", src, &canonical(&dirs.web)),
                    None => ui::warn("tarball carries no web/ — skipped"),
                },
                "skills" => {
                    match &actions_src {
                        Some(src) => refresh_named("skills", src, &canonical(&dirs.skills)),
                        None => ui::warn("tarball carries no skills/ — skipped"),
                    }
                    match &actions_bin_src {
                        Some(src) => {
                            refresh_named("skill binaries", src, &canonical(&dirs.skills_bin))
                        }
                        None => ui::warn("tarball carries no skills-bin/ — skipped"),
                    }
                }
                other => {
                    return Err(crate::Error::Other(format!(
                        "--only {other}: unknown component (web, skills)"
                    )))
                }
            }
        }
        println!();
        ui::ok(&format!("refreshed --only components from {target_tag}"));
        return Ok(());
    }

    // ── Slot layout required from here on ───────────────────────────────────
    let layout = slots::SlotLayout::system();
    if !layout.exists() {
        return Err(crate::Error::Other(
            "this box predates release slots (no `current` link under \
             /usr/local/share/virtues). Re-run the installer once to adopt the \
             slot layout:\n\n  curl -sSL https://virtues.com/sh | sudo sh\n"
                .to_string(),
        ));
    }
    let prior_slot = layout.current_slot();

    // ── Stage the whole release into its slot, then preflight it ────────────
    let slot_id = slot_id_for(&build, &target_tag);
    let slot = layout.slot_dir(&slot_id);
    stage_and_preflight(
        &layout,
        &slot,
        &asset_path,
        &extracted,
        &new_binary,
        &new_llama,
        &web_src,
        &actions_src,
        &actions_bin_src,
        &build_json,
        &new_pdfium,
        force,
    )?;

    activate(
        &layout,
        &slot,
        &slot_id,
        &target_tag,
        current,
        target,
        new_llama.is_some(),
        prior_slot,
    )
    .await
}

/// Whether an update may stop early because the box already runs the target.
/// Not under `--force`, and not under `--only`, whose common use is refreshing
/// the web/ of the release the box is already on.
fn equality_short_circuits(force: bool, only: &Option<String>) -> bool {
    !force && only.is_none()
}

/// This release's slot directory name: `<tag>-<sha7>` when the tarball carries
/// a manifest, else a timestamp. Shared by [`run`] and [`prepare`] so both name
/// the same slot for the same artifact — which is what lets `prepare` recognise
/// that the release it is about to fetch is already sitting on disk.
fn slot_id_for(build: &Option<BuildManifest>, target_tag: &str) -> String {
    build
        .as_ref()
        .and_then(|b| b.slot_id(target_tag))
        .unwrap_or_else(|| format!("{target_tag}-{}", chrono::Utc::now().format("%Y%m%dT%H%M%S")))
}

/// Copy a whole release into its slot and make it prove itself, leaving the box
/// byte-identical either way.
///
/// The preflight is the reason preparation is worth doing ahead of time at all:
///  1. `--version` smoke — the binary runs on this box at all.
///  2. `migrate --check` — lineage compatibility, applying nothing. This is what
///     turns "brick mid-swap on a migration mismatch" into a clean refusal.
///
/// `--force` skips only the lineage gate (older targets don't know `--check`),
/// never the smoke test.
///
/// A failed preflight deletes the slot. That matters more now than it did when
/// this ran inline: an undeleted bad slot would be the newest thing on disk and
/// would go on failing every subsequent attempt, rather than being re-fetched.
#[allow(clippy::too_many_arguments)]
fn stage_and_preflight(
    layout: &slots::SlotLayout,
    slot: &Path,
    asset_path: &Path,
    extracted: &Path,
    binary: &Path,
    llama: &Option<PathBuf>,
    web: &Option<PathBuf>,
    actions: &Option<PathBuf>,
    skills_bin: &Option<PathBuf>,
    build_json: &Option<PathBuf>,
    pdfium: &Option<PathBuf>,
    force: bool,
) -> Result<(), crate::Error> {
    // The scratch filesystem already proved it could hold the unpack; the slots
    // filesystem is frequently a different one, and has to hold a copy of it.
    if let Ok(meta) = fs::metadata(asset_path) {
        ensure_space(
            &layout.releases_dir(),
            meta.len() * SLOT_HEADROOM,
            "stage this release",
        )?;
    }

    ui::step(&format!("staging release into {}…", slot.display()));
    stage_slot(slot, binary, llama, web, actions, skills_bin, build_json, pdfium)?;
    stage_rest(extracted, slot)?;
    preflight(slot, force)
}

/// Make a staged slot prove itself. Deletes the slot on failure — see
/// [`stage_and_preflight`] for why.
///
/// Runs again at activation for a prepared release, because the gap between
/// preparing and activating is unbounded. `migrate --check` answers a question
/// about the box's CURRENT schema, and a box that ran migrations from another
/// source in the meantime can invalidate an answer given days ago. It costs
/// about a second and is the difference between a clean refusal and a failed
/// update that has to roll itself back.
fn preflight(slot: &Path, force: bool) -> Result<(), crate::Error> {
    let staged_bin = slot.join("virtues");
    ui::step("preflight: staged binary smoke test…");
    match Command::new(&staged_bin).arg("--version").output() {
        Ok(o) if o.status.success() => {
            ui::ok(&format!("staged: {}", String::from_utf8_lossy(&o.stdout).trim()));
        }
        Ok(o) => {
            let _ = fs::remove_dir_all(slot);
            return Err(crate::Error::Other(format!(
                "staged binary failed --version (exit {}); box untouched",
                o.status
            )));
        }
        Err(e) => {
            let _ = fs::remove_dir_all(slot);
            return Err(crate::Error::Other(format!(
                "staged binary would not run ({e}); box untouched"
            )));
        }
    }
    if !force {
        ui::step("preflight: migration lineage check…");
        match Command::new(&staged_bin).args(["migrate", "--check"]).output() {
            Ok(o) if o.status.success() => ui::ok("lineage OK"),
            Ok(o) => {
                let _ = fs::remove_dir_all(slot);
                eprintln!("{}", String::from_utf8_lossy(&o.stderr).trim_end());
                return Err(crate::Error::Other(
                    "migration preflight refused this release — box untouched \
                     (see reason above; `--force` overrides at your own risk)"
                        .to_string(),
                ));
            }
            Err(e) => {
                let _ = fs::remove_dir_all(slot);
                return Err(crate::Error::Other(format!(
                    "could not run migration preflight ({e}); box untouched"
                )));
            }
        }
    }
    Ok(())
}

/// Everything from here on changes the box: dump → stop → flip → migrate →
/// start → prove healthy, with a flip-back on any failure.
///
/// Split from the download-and-preflight half so that half can run on its own,
/// unattended, hours or days earlier ([`prepare`]). The seam is not arbitrary —
/// it is the exact line above which the box is byte-identical and below which
/// it is not, which used to be a comment and is now enforced by the type of
/// work each function is allowed to do.
///
/// `replaces_sidecars` rather than the two binary paths: by activation time all
/// that matters is whether inference units need bouncing, and a prepared slot
/// answers that by what it contains, not by what a download found.
#[allow(clippy::too_many_arguments)]
async fn activate(
    layout: &slots::SlotLayout,
    slot: &Path,
    slot_id: &str,
    target_tag: &str,
    current: &str,
    target: &str,
    replaces_sidecars: bool,
    prior_slot: Option<PathBuf>,
) -> Result<(), crate::Error> {
    // Last thing before the box changes. Preflight has passed, so this release
    // is going in; a dump taken earlier would be paid for on releases we were
    // about to refuse anyway.
    let pre_dump = pre_migration_dump(current, target)?;

    // Relay migration: an update from a WireGuard-era release has an orphaned
    // `virtues-wireguard.service`. Best-effort; no-op on boxes that never had it.
    disable_legacy_wireguard();

    // ── Stop → flip → migrate → start ───────────────────────────────────────
    // Sidecars restart only when the release replaces their binaries
    // (reloading multi-GB GGUFs is slow; don't pay it for an app-only bump).
    ui::step("stopping the server…");
    service_stop("virtues");
    let sidecars = if replaces_sidecars {
        installed_inference_units()
    } else {
        Vec::new()
    };
    for unit in &sidecars {
        service_stop(unit);
    }

    // On any failure after this point: flip back to the prior slot and
    // restart, so the box always runs a COMPLETE release (binary + web +
    // actions together — the old per-component path could not promise that).
    let flip_back = |layout: &slots::SlotLayout, why: String| -> crate::Error {
        if let Some(prior) = &prior_slot {
            let _ = layout.flip(prior);
            ui::warn(&format!("rolled back to {}", prior.display()));
        }
        let _ = service_start("virtues");
        for unit in &sidecars {
            let _ = service_start(unit);
        }
        // The flip restored the binary. If the failure was the migration, the
        // schema is still forward of it, so say how to put the data back.
        println!();
        print_dump_restore(&pre_dump);
        crate::Error::Other(why)
    };

    ui::step("activating release (symlink flip)…");
    if let Err(e) = layout.flip(slot) {
        return Err(flip_back(layout, format!("could not flip current → {slot_id}: {e}")));
    }
    let_through_firewall(slot);

    ui::step("running migrations under the new binary…");
    // The child starts as root but demotes itself to `virtues` almost
    // immediately (main.rs `maybe_reexec_as_service_user` — Postgres peer
    // auth). The new binary runs its system repairs in that pre-demotion
    // instant; the `run()` after this match is THIS binary's own root-context
    // pass, so that once this orchestrator is the old half of a future
    // update, repairs fire even if the new binary's hook moves again.
    match Command::new(BINARY_PATH).arg("migrate").status() {
        Ok(s) if s.success() => {}
        Ok(s) => {
            return Err(flip_back(
                layout,
                format!("new binary's `migrate` exited {s} — rolled back"),
            ))
        }
        Err(e) => return Err(flip_back(layout, format!("invoke migrate: {e} — rolled back"))),
    }

    // This orchestrator's own repair pass — see the comment above the migrate
    // invocation. Never fails the update: the new binary's own pass, which
    // runs first, is the one that can refuse its release.
    if let Err(why) = crate::cli::system_repairs::run() {
        ui::warn(&why);
    }

    // The box keeps its default `virtues.local` name; remove the dead
    // hostname-rename sudoers grant from older installs. Best-effort.
    remove_stale_setup_sudoers();

    // A search model change that finished since the last update moves onto the
    // usual sidecar while the server is down. Never fails the update.
    super::model_set::settle_finished_change(false).await;

    ui::step("starting the server…");
    match service_start("virtues") {
        Ok(true) => {}
        _ => {
            return Err(flip_back(
                layout,
                "the server did not start on the new release — rolled back".to_string(),
            ))
        }
    }

    // Starting a service (a Type=simple unit, or a LaunchDaemon) returns as
    // soon as the process is SPAWNED — it proves nothing about whether the new release can actually
    // serve. A binary that panics on a migration it doesn't understand, or that
    // can't reach Postgres, "starts" cleanly and then fails every request; with
    // `Restart=on-failure` it crash-loops while the update reports success.
    //
    // /health is the honest signal: it returns 200 only after a `SELECT 1`
    // against the pool succeeds, so it covers both "bound its port" and "has a
    // working database". Not becoming healthy is a failed update, and gets the
    // same slot flip-back as a failed start.
    ui::step("waiting for the new release to serve…");
    if !wait_healthy(service_port()).await {
        // The unit is RUNNING (badly) on this path, unlike every other
        // flip_back caller. Stop it first: flipping `current` only re-points
        // the symlink, and the live process keeps its old inode open, so
        // without this the box would go on serving the broken binary from a
        // rolled-back slot.
        service_stop("virtues");
        return Err(flip_back(
            layout,
            format!("{target_tag} started but never became healthy — rolled back"),
        ));
    }

    // A unit retired since the list was taken (a finished model change's
    // temporary sidecar) is gone, not failed.
    for unit in sidecars.iter().filter(|u| crate::service::is_installed(u)) {
        if let Ok(false) | Err(_) = service_start(unit) {
            ui::warn(&format!(
                "{unit} did not start — search/embeddings degraded; check `{}`",
                crate::service::status_command(unit)
            ));
        }
    }

    // A release that is running is no longer a release that is pending. Clear
    // the pointer before pruning, or `prune` would exempt the same slot twice
    // and quietly keep one fewer rollback target than the keep-count promises.
    //
    // Guarded on identity because a direct `virtues update` can activate
    // something OTHER than what was prepared (an explicit `--version`, a
    // channel switch). That prepared release is still downloaded, still valid,
    // and still the thing the box was about to install — dropping it because an
    // unrelated update happened to run would throw away 120MB for nothing.
    //
    // Unless it is no longer newer: once the box runs something at least as new
    // as the prepared release, activating that release would be a downgrade,
    // which `activate_prepared` refuses. Kept, it would pin its slot against
    // pruning, and Settings would offer an update the button can never install.
    if let Some(prepared) = layout.prepared_slot() {
        if prepared == slot || stale_prepared(&prepared, target) {
            layout.clear_prepared();
        }
    }

    // Keep current + one previous; delete older slots.
    layout.prune(slots::KEEP_SLOTS - 1);

    // `virtues update` swaps binaries; the model files and sidecar units are
    // provisioned separately. On the recommended setup the release's models
    // follow it: retire the reranker, and start a background move to a new
    // embedding model if this release recommends one (`model_set`). Never
    // fails the update. A box on its own server keeps its owner's models.
    super::model_set::start_recommended_change().await;

    println!();
    ui::ok(&format!(
        "updated to {target_tag} (slot {slot_id}) — `virtues rollback` restores the previous release"
    ));
    println!();
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Prepare / activate — the two halves, usable apart
// ─────────────────────────────────────────────────────────────────────────────

/// What a [`prepare`] run concluded. Every variant is a success; the box is
/// byte-identical in all of them.
#[derive(Debug)]
pub enum Prepared {
    /// This box already runs the newest build on its channel.
    UpToDate,
    /// A staged release is already waiting, and still matches the newest build.
    Already { slot_id: String },
    /// Downloaded, staged, and preflighted just now.
    Staged { slot_id: String },
}

/// The commit a staged slot was built from, per the `BUILD.json` it carries.
///
/// This is the identity check that makes repeated preparation cheap, and it
/// reads the manifest rather than parsing the slot's directory name: the name
/// is a convenience for humans reading `ls`, while the manifest is what CI
/// actually stamped. Slots staged before manifests were copied in return
/// `None`, which costs one re-fetch and then fixes itself.
fn slot_build_sha(slot: &Path) -> Option<String> {
    let raw = fs::read(slot.join("BUILD.json")).ok()?;
    let m: BuildManifest = serde_json::from_slice(&raw).ok()?;
    m.sha
}

/// The version a slot holds, from its `BUILD.json`.
fn slot_version(slot: &Path) -> Option<Version> {
    let raw = fs::read(slot.join("BUILD.json")).ok()?;
    let m: BuildManifest = serde_json::from_slice(&raw).ok()?;
    Version::parse(m.version?.trim_start_matches('v')).ok()
}

/// Whether a prepared slot is no newer than `running` (a tag such as
/// `v0.1.10-staging.86`, build metadata allowed), so activating it would be a
/// downgrade. Compared by semver precedence, which ignores build metadata: a
/// dev build of staging.86 is running staging.86.
///
/// Anything unreadable on either side is NOT stale. Dropping a pointer
/// wrongly throws away a download, and keeping one wrongly is the behavior
/// that existed before this check.
fn stale_prepared(prepared: &Path, running: &str) -> bool {
    match (slot_version(prepared), Version::parse(running.trim_start_matches('v'))) {
        (Some(staged), Ok(running)) => staged.cmp_precedence(&running) != std::cmp::Ordering::Greater,
        _ => false,
    }
}

/// Download, verify, stage, and preflight the newest release on this box's
/// channel — and stop there, with `current` untouched.
///
/// This is the half of an update that is safe to run unattended, and the split
/// is what makes it safe: nothing below the preflight runs, so the box is
/// byte-identical whether this succeeds or fails. What it buys is that the
/// expensive and failure-prone work — a ~120MB transfer, an unpack, and the
/// migration-lineage check — happens while nobody is waiting, so activating
/// later is a symlink flip, migrations, and a restart.
///
/// ## It is nearly free when there is nothing to do
///
/// The common case by far is "already current", and answering that costs two
/// small API calls: the channel's newest tag, then the commit that tag points
/// at. Only a genuine mismatch reaches the download. That is what makes a
/// recurring check reasonable — checking is kilobytes, and fetching is the rare
/// event, not the scheduled one.
///
/// Deliberately does NOT decide policy. Whether a given box prepares at all,
/// and how often, is the caller's business — see the scheduler in `server`.
pub async fn prepare(force: bool) -> Result<Prepared, crate::Error> {
    let channel = super::channel::current();
    let target_tag = match channel {
        super::channel::Channel::Prerelease => fetch_latest_prerelease().await?,
        super::channel::Channel::Stable => fetch_latest_tag().await?,
    };

    let layout = slots::SlotLayout::system();
    if !layout.exists() {
        return Err(crate::Error::Other(
            "this box predates release slots — nothing to prepare into".to_string(),
        ));
    }

    // A release staged before the box moved past it (a manual `--version`, a
    // channel switch) can never be activated, but the pointer still pins its
    // slot. Nothing else clears it until something newer is staged over it,
    // which on a quiet channel can be weeks.
    if let Some(prepared) = layout.prepared_slot() {
        if stale_prepared(&prepared, super::super::codename::version()) {
            layout.clear_prepared();
            layout.prune(slots::KEEP_SLOTS - 1);
        }
    }

    // Refuse to prepare a downgrade for the same reason `run` refuses to apply
    // one: a stale or tampered "latest" must not be able to walk a box back to
    // a known-vulnerable build.
    //
    // This matters more here than in `run`, not less: `prepare` is the
    // unattended path — it runs on the scheduler, with nobody reading the
    // output — and it was the one restricted to the stable channel, so the
    // automatic downloads on prerelease boxes were the unguarded ones.
    // `codename::version()` gives the real tag, so both channels can be
    // ordered now.
    let current = super::super::codename::version().trim_start_matches('v');
    let target = target_tag.trim_start_matches('v');
    if !force {
        if let (Ok(cur), Ok(tgt)) = (Version::parse(current), Version::parse(target)) {
            if tgt < cur {
                return Ok(Prepared::UpToDate);
            }
        }
    }

    // The whole no-op path, in a few hundred bytes.
    let sha = fetch_tag_sha(&target_tag).await?;

    // A box can be running the target without `GIT_COMMIT` proving it (a dev
    // build, an older binary that didn't stamp one). The slot it booted from
    // still carries the manifest, so ask that too.
    let slot_is_target = |slot: &Path| slot_build_sha(slot).is_some_and(|s| sha_eq(&s, &sha));

    // Unconditional — `--force` does NOT override this, and that asymmetry with
    // `update --force` is deliberate.
    //
    // Slot ids are a function of the build, so re-preparing the release you are
    // already running resolves to the slot `current` points at, and staging
    // begins by deleting the slot it is about to write. The running process
    // survives on its open inodes, which is what makes this look harmless on a
    // live box and is exactly why it isn't: for the duration of the copy,
    // `current` names a half-written release, and anything that starts in that
    // window — a restart, a skill subprocess, the health probe — reads it.
    //
    // `update --force` accepts that risk because reinstalling in place is its
    // whole purpose and it restarts into the result. Preparation has no such
    // purpose: the release that is already running is, by definition, ready.
    if is_running_commit(&sha) || layout.current_slot().is_some_and(|s| slot_is_target(&s)) {
        return Ok(Prepared::UpToDate);
    }

    // This one IS what `--force` overrides: re-fetch a release already staged.
    if !force {
        if let Some(p) = layout.prepared_slot() {
            if slot_is_target(&p) {
                return Ok(Prepared::Already {
                    slot_id: slot_name(&p),
                });
            }
        }
    }

    if !running_as_root() {
        return Err(crate::Error::Other(
            "preparing a release must run as root".to_string(),
        ));
    }

    // Same single-flight lock a manual update takes. Held only for the fetch
    // and stage, then released — an unattended prepare must never be the reason
    // someone's `sudo virtues update` sits there saying nothing.
    let _lock = acquire_lock()?;
    sweep_stale_staging();

    let work = mkstage()?;
    let work_path: &Path = work.as_ref();

    ui::section("Prepare");
    ui::kv("channel", channel.as_str());
    ui::kv("target", target);
    let (tarball, asset_path) = download_release(&target_tag, work_path).await?;
    ui::ok("sha256 verified");

    ui::step("extracting…");
    let new_binary = extract_binary(tarball, work_path)?;
    let extracted = work_path.join("extracted");
    let new_llama = find_named(&extracted, "llama-server").ok();
    let web_src = find_dir_named(&extracted, "web").ok();
    let actions_src = first_dir_named(&extracted, SKILLS_DIRS);
    let actions_bin_src = first_dir_named(&extracted, SKILLS_BIN_DIRS);
    let build_json = find_named(&extracted, "BUILD.json").ok();
    let new_pdfium = find_named(&extracted, PDFIUM_DYLIB).ok();
    let build = read_build_manifest(&extracted);

    let slot_id = slot_id_for(&build, &target_tag);
    let slot = layout.slot_dir(&slot_id);

    // The same refusal as above, now that the real slot id is known.
    //
    // The check up there compares build manifests, so it cannot fire for a slot
    // staged before manifests were copied in — and those slots are named by the
    // same `<tag>-<sha7>` rule, so the id can still collide. Reaching here means
    // the next line would delete the running release.
    if layout.current_slot().as_deref() == Some(slot.as_path()) {
        return Ok(Prepared::UpToDate);
    }

    stage_and_preflight(
        &layout,
        &slot,
        &asset_path,
        &extracted,
        &new_binary,
        &new_llama,
        &web_src,
        &actions_src,
        &actions_bin_src,
        &build_json,
        &new_pdfium,
        force,
    )?;

    layout
        .set_prepared(&slot)
        .map_err(|e| crate::Error::Other(format!("could not mark {slot_id} prepared: {e}")))?;
    // Reclaim whatever this supersedes — an older prepared release is now dead
    // weight, and it is only reclaimable because the pointer moved off it first.
    layout.prune(slots::KEEP_SLOTS - 1);

    ui::ok(&format!("{target_tag} is staged and preflighted (slot {slot_id})"));
    Ok(Prepared::Staged { slot_id })
}

/// A slot's directory name, for display.
/// The staged release's slot id (`<tag>-<sha7>`), if one is staged.
pub fn prepared_slot_id() -> Option<String> {
    slots::SlotLayout::system().prepared_slot().map(|s| slot_name(&s))
}

fn slot_name(slot: &Path) -> String {
    slot.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| slot.display().to_string())
}

/// Activate the release [`prepare`] left staged: preflight it again, then flip,
/// migrate, restart, and prove healthy.
///
/// Everything expensive already happened, so this is the short, loud part of an
/// update — which is the entire point of having prepared. It is also the only
/// part that needed a human to say go.
pub async fn activate_prepared() -> Result<(), crate::Error> {
    if !running_as_root() {
        return Err(crate::Error::Other(
            "activating a release must run as root (try with sudo)".to_string(),
        ));
    }
    let _lock = acquire_lock()?;

    let layout = slots::SlotLayout::system();
    let slot = layout.prepared_slot().ok_or_else(|| {
        crate::Error::Other(
            "no prepared release to activate — run `virtues update` to fetch and \
             install one in a single pass"
                .to_string(),
        )
    })?;
    let slot_id = slot_name(&slot);

    // Identity from the slot itself. A prepared release may have been staged
    // days ago by a different process; nothing about it should require another
    // network round-trip to describe.
    let build: Option<BuildManifest> = fs::read(slot.join("BUILD.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok());
    let target = build
        .as_ref()
        .and_then(|b| b.version.clone())
        .unwrap_or_else(|| slot_id.clone());

    // The real running version, not the crate literal — `run()` and `prepare()`
    // both use this and document why (a box's tag is baked, the binary's
    // CARGO_PKG_VERSION is whatever it was compiled as). Activation had neither
    // this nor the downgrade guard below, so a staged release could move a box
    // BACKWARDS with no check, so a stale staged release could flip a box to
    // an older build on its next update.
    let current = super::super::codename::version();
    let current = current.trim_start_matches('v');

    ui::section("Activate");
    ui::kv("current", current);
    ui::kv("staged", &slot_id);
    println!();

    let target_v = target.trim_start_matches('v');
    if let (Ok(cur), Ok(tgt)) = (Version::parse(current), Version::parse(target_v)) {
        if tgt < cur {
            return Err(crate::Error::Other(format!(
                "the staged release {target} is older than what's running ({current}) — \
                 refusing to downgrade. Remove it with `virtues update --check` guidance \
                 or clear the prepared slot."
            )));
        }
    }

    preflight(&slot, false)?;

    // What the slot CONTAINS decides whether sidecars bounce — the download
    // that would otherwise have answered this happened in another process.
    let replaces_sidecars = slot.join("llama-server").exists();
    let prior_slot = layout.current_slot();

    activate(
        &layout,
        &slot,
        &slot_id,
        &slot_id,
        current,
        &target,
        replaces_sidecars,
        prior_slot,
    )
    .await
}

/// `virtues rollback` — flip `current` back to the previous release slot and
/// restart. The inverse of an update's activation: one atomic symlink flip
/// moves binary + web + actions together. No migrations run — schema rolls
/// FORWARD only; a rolled-back binary boots with `ignore_missing`, so a
/// newer-schema DB is tolerated (features that need the newer binary are
/// simply gone until you update again).
pub async fn rollback() -> Result<(), crate::Error> {
    ui::section("Rollback");
    let layout = slots::SlotLayout::system();
    if !layout.exists() {
        return Err(crate::Error::Other(
            "no release slots on this box (re-run the installer once to adopt the slot layout)"
                .to_string(),
        ));
    }
    let current = layout
        .current_slot()
        .ok_or_else(|| crate::Error::Other("current release link dangles".to_string()))?;
    let Some(previous) = layout.previous_slot() else {
        return Err(crate::Error::Other(
            "no previous release kept — nothing to roll back to".to_string(),
        ));
    };
    ui::kv("current", &current.file_name().unwrap_or_default().to_string_lossy());
    ui::kv("target", &previous.file_name().unwrap_or_default().to_string_lossy());
    println!();

    if !running_as_root() {
        return Err(crate::Error::Other(
            "virtues rollback must run as root (try with sudo)".to_string(),
        ));
    }
    if relaunched_outside_service(ROLLBACK_UNIT)? {
        return Ok(());
    }
    let _lock = acquire_lock()?;

    ui::step("stopping services…");
    service_stop("virtues");
    let sidecars = installed_inference_units();
    for unit in &sidecars {
        service_stop(unit);
    }

    ui::step("flipping current → previous release…");
    layout
        .flip(&previous)
        .map_err(|e| crate::Error::Other(format!("flip failed: {e}")))?;
    let_through_firewall(&previous);

    ui::step("starting services…");
    match service_start("virtues") {
        Ok(true) => {}
        _ => {
            // Roll forward again rather than leave the box down on a release
            // that won't boot.
            let _ = layout.flip(&current);
            let _ = service_start("virtues");
            for unit in &sidecars {
                let _ = service_start(unit);
            }
            return Err(crate::Error::Other(
                "previous release would not start — flipped forward again".to_string(),
            ));
        }
    }
    for unit in &sidecars {
        let _ = service_start(unit);
    }

    println!();
    ui::ok("rolled back — the previous release is active");

    // Rollback moves code, never schema: migrations only roll forward, and the
    // older binary boots against the newer schema by design. So a rollback
    // prompted by *data* damage is only half a recovery, and the operator has no
    // way to know the other half exists unless it is named here.
    if let Some(dump) = newest_pre_update_dump() {
        println!();
        print_dump_restore(&dump);
    }
    Ok(())
}

/// Say how to put the database back to `dump`, the copy taken before an
/// update. Migrations only roll forward, so neither `rollback` nor a failed
/// update's flip back changes the schema, and both print this.
fn print_dump_restore(dump: &Path) {
    ui::warn("the database was not rolled back, because migrations only roll forward.");
    println!("  If a migration is what went wrong, restore the copy taken before the update.");
    println!("  Anything the server wrote after the update started is lost when you do.");
    println!("    {}", crate::service::stop_command("virtues"));
    println!("    {}", dump_restore_command(dump));
    println!("    {}", crate::service::start_command("virtues"));
}

/// The `pg_restore` that puts `dump` back, run as the service user and
/// connected the way the dump was taken (`Cluster::local_args`).
fn dump_restore_command(dump: &Path) -> String {
    let cluster = crate::database::cluster::get();
    let mut args = vec![
        "sudo".to_string(),
        "-u".to_string(),
        crate::install_manifest::service_user().to_string(),
        cluster.tool("pg_restore").display().to_string(),
    ];
    let connect = cluster.local_args();
    // Without -d, pg_restore writes SQL to the screen instead of restoring.
    // The distro's cluster passes none, and its database is `virtues`.
    let names_db = connect.iter().any(|a| a == "-d");
    args.extend(connect);
    if !names_db {
        args.extend(["-d".to_string(), "virtues".to_string()]);
    }
    args.extend(["--clean", "--if-exists", "--no-owner", "--no-acl"].map(String::from));
    args.push(dump.display().to_string());
    args.iter()
        .map(|a| shlex::try_quote(a).map(|q| q.into_owned()).unwrap_or_else(|_| a.clone()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The tarball's build identity, written by CI next to the binaries.
#[derive(serde::Deserialize)]
struct BuildManifest {
    version: Option<String>,
    sha: Option<String>,
}

impl BuildManifest {
    /// Directory name for this release's slot: `<tag>-<sha7>`. Unique per
    /// build (two edge cuts differ by sha), stable per artifact (re-running
    /// an update re-stages the same slot).
    fn slot_id(&self, tag: &str) -> Option<String> {
        let sha = self.sha.as_deref()?;
        Some(format!("{tag}-{}", &sha[..sha.len().min(7)]))
    }
}

/// Read `BUILD.json` from the extracted tarball. Absent on pre-slot-era
/// releases — every consumer treats it as optional.
fn read_build_manifest(extracted: &Path) -> Option<BuildManifest> {
    let p = find_named(extracted, "BUILD.json").ok()?;
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}

/// Copy one whole release into its slot dir. The slot is the unit of
/// activation and rollback, so it carries EVERYTHING the tarball shipped;
/// only `virtues` itself is mandatory.
#[allow(clippy::too_many_arguments)]
fn stage_slot(
    slot: &Path,
    binary: &Path,
    llama: &Option<PathBuf>,
    web: &Option<PathBuf>,
    actions: &Option<PathBuf>,
    skills_bin: &Option<PathBuf>,
    build_manifest: &Option<PathBuf>,
    pdfium: &Option<PathBuf>,
) -> Result<(), crate::Error> {
    // Re-staging the same slot id (a retried update) starts clean.
    let _ = fs::remove_dir_all(slot);
    fs::create_dir_all(slot)
        .map_err(|e| crate::Error::Other(format!("mkdir {}: {e}", slot.display())))?;

    let copy_bin = |src: &Path, name: &str| -> Result<(), crate::Error> {
        let dst = slot.join(name);
        fs::copy(src, &dst)
            .map_err(|e| crate::Error::Other(format!("stage {name}: {e}")))?;
        fs::set_permissions(&dst, fs::Permissions::from_mode(0o755))
            .map_err(|e| crate::Error::Other(format!("chmod {name}: {e}")))?;
        Ok(())
    };
    copy_bin(binary, "virtues")?;
    if let Some(p) = llama {
        copy_bin(p, "llama-server")?;
    }
    for (src, name) in [(web, "web"), (actions, "skills"), (skills_bin, "skills-bin")] {
        if let Some(s) = src {
            copy_dir_all(s, &slot.join(name))?;
        }
    }
    // Carry the build identity INTO the slot. Until preparation existed, the
    // manifest was read once from the unpacked tarball and thrown away with the
    // scratch dir, because activation always followed within the same process.
    // A prepared slot outlives that process — possibly by days — and whoever
    // activates it later has to be able to ask what it actually is without
    // going back to the network.
    if let Some(src) = build_manifest {
        let _ = fs::copy(src, slot.join("BUILD.json"));
    }
    // A Mac release carries libpdfium, and `<prefix>/lib/virtues/
    // libpdfium.dylib` links to it through `current`, so a slot without it
    // leaves that link dangling after the flip. Linux fetches it separately,
    // into the models folder, and its tarball has none.
    if let Some(src) = pdfium {
        fs::copy(src, slot.join(PDFIUM_DYLIB))
            .map_err(|e| crate::Error::Other(format!("stage {PDFIUM_DYLIB}: {e}")))?;
    }
    Ok(())
}

/// Copy everything else at the top of the archive into the slot, under the
/// name the archive gives it. [`stage_slot`] copies what it knows by name, and
/// an updater that copied only that is how a release renamed `applets/` to
/// `skills/` and arrived without its skill programs (VIR-444): the updater
/// that stages a release is always the one before it, so it has to carry
/// what it doesn't know yet. A name `stage_slot` already took is left alone.
fn stage_rest(extracted: &Path, slot: &Path) -> Result<(), crate::Error> {
    let entries =
        fs::read_dir(extracted).map_err(|e| crate::Error::Other(format!("read {}: {e}", extracted.display())))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let dst = slot.join(&name);
        if fs::symlink_metadata(&dst).is_ok() {
            continue;
        }
        let src = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() => copy_dir_all(&src, &dst)?,
            Ok(t) if t.is_file() => {
                fs::copy(&src, &dst).map_err(|e| crate::Error::Other(format!("stage {}: {e}", src.display())))?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The PDF library a Mac release ships beside the binary (`PDFIUM_DYLIB` in
/// the installer's `download.rs`).
const PDFIUM_DYLIB: &str = "libpdfium.dylib";

/// Resolve a well-known path through its symlinks to the real directory —
/// `--only` must write INTO the current slot, not replace the routing link.
fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// Resolved on-box install destinations for the shipped data dirs. (Binaries
/// are not among them: they install into release slots, see `slot_*`.) The
/// dirs follow the env vars the installer writes into the box env file,
/// falling back to the same `/usr/local` well-known defaults
/// `virtues-installer` uses so a manual `sudo virtues update` (which doesn't
/// load that env file) still targets the right paths. Mirrors `InstallConfig`
/// in the installer crate.
struct InstallDirs {
    web: PathBuf,
    skills: PathBuf,
    skills_bin: PathBuf,
}

impl InstallDirs {
    fn resolve() -> Self {
        let env_dir = |var: &str, default: &str| {
            std::env::var(var)
                .ok()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(default))
        };
        Self {
            web: env_dir("STATIC_DIR", "/usr/local/share/virtues/web"),
            skills: env_dir("VIRTUES_SKILLS_DIR", "/usr/local/share/virtues/skills"),
            skills_bin: env_dir("VIRTUES_SKILLS_BIN_DIR", "/usr/local/libexec/virtues"),
        }
    }
}

/// Atomically replace a shipped directory, logging a uniform success/skip line.
/// Best-effort: a copy failure leaves the prior dir untouched (install_web
/// stages into a sibling and only swaps on success) and never aborts the run.
fn refresh_named(label: &str, src: &Path, dst: &Path) {
    match install_web(src, dst) {
        Ok(()) => ui::ok(&format!("refreshed {label} → {}", dst.display())),
        Err(e) => ui::warn(&format!("{label} not refreshed ({e}); prior copy still in effect")),
    }
}

/// Re-launch this command, same binary and argv, in the transient unit `unit`
/// when it is running inside `virtues.service`'s cgroup. `Ok(true)` means it
/// did, and the caller stops there: the copy in `unit` does the work.
///
/// The app's Terminal is a tmux server the box server spawned, so its shells,
/// and a `sudo virtues update` typed in one, sit in the service's cgroup.
/// Stopping `virtues.service` kills that whole cgroup, this command included,
/// between the stop and the start, and the box stays down. Settings starts
/// these commands through `systemd-run` for the same reason
/// (`api::updates::apply`).
///
/// No `--pipe` or `--pty`: either ties the unit's output to this process,
/// which dies with the Terminal, so the update would take a SIGPIPE just
/// after it stopped the service. At a terminal, [`follow_unit`] reads the
/// unit's output back from the journal instead, which leaves the unit free
/// of this process.
///
/// Call it after the checks that refuse without touching anything, so those
/// still answer where the command was typed, and before [`acquire_lock`],
/// which the re-launched copy has to take.
pub(super) fn relaunched_outside_service(unit: &str) -> Result<bool, crate::Error> {
    // No cgroup file (not Linux) means no service to be inside of. On a Mac a
    // root update is typed in a login's own session or run by the
    // `com.virtues.updater` job, and neither is part of the server's job, so
    // stopping the server leaves it running.
    let in_service = fs::read_to_string("/proc/self/cgroup")
        .is_ok_and(|cgroups| in_unit_cgroup(&cgroups, "virtues.service"));
    // Without root, the caller refuses before it touches the service.
    if !in_service || !running_as_root() {
        return Ok(false);
    }

    let exe = std::env::current_exe()
        .map_err(|e| crate::Error::Other(format!("could not find this binary to re-launch it: {e}")))?;
    // Taken before the unit starts, so the journal read below begins at the
    // unit's first line.
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let output = Command::new("systemd-run")
        .args(["--unit", unit, "--collect", "--description"])
        .arg(format!("{unit} (re-launched from inside virtues.service)"))
        .arg(&exe)
        .args(std::env::args_os().skip(1))
        .output()
        .map_err(|e| crate::Error::Other(format!("could not invoke systemd-run: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = match stderr.trim() {
            "" => format!("systemd-run exited {}", output.status),
            s => s.to_string(),
        };
        return Err(crate::Error::Other(format!(
            "could not start {unit} outside virtues.service ({detail}). Running here \
             instead would stop the service, and this command with it, partway through. \
             If one is already running, `journalctl -u {unit} -f` shows it."
        )));
    }

    ui::ok(&format!("started as {unit}, outside virtues.service"));
    ui::skip("when the server restarts, this Terminal will drop and reconnect");
    ui::kv("log", &format!("journalctl -u {unit} -f"));
    // Scripts and captured output get the old behavior and return at once.
    if ui::tty() {
        follow_unit(unit, since_epoch)?;
    }
    Ok(true)
}

/// Prints a re-launched unit's output at this terminal until the unit ends.
///
/// Without this, the person who typed the command saw "started" and then
/// nothing. A failed download, a checksum mismatch or a "nothing to do"
/// reached only the journal.
///
/// A successful update or rollback restarts `virtues.service`, which ends
/// this process and the app's Terminal with it, as before. So if the unit
/// ends while this process is still here, the server did not restart, and
/// the unit's last lines say why. Ctrl-C ends this process and `journalctl`,
/// not the unit, which `systemd-run` already handed to systemd.
///
/// A unit that failed returns an error, so the command exits non-zero.
/// `--collect` unloads the unit as it exits, which leaves nothing for
/// `systemctl show -p Result` to read, so the result comes from systemd's own
/// journal entry. The unit stays collected because Settings starts
/// `virtues-update` under the same name, and a failed unit left loaded would
/// make its next `systemd-run` fail.
fn follow_unit(unit: &str, since_epoch: u64) -> Result<(), crate::Error> {
    let service = format!("{unit}.service");
    println!();
    ui::skip("its output follows. Ctrl-C stops watching, and the work carries on");
    println!();
    let journal = Command::new("journalctl")
        .args(["--follow", "--quiet", "--output=cat", "--lines=all"])
        .arg(format!("--since=@{since_epoch}"))
        // The unit's own output only, without systemd's start and stop lines.
        .arg(format!("_SYSTEMD_UNIT={service}"))
        .stdin(Stdio::null())
        .spawn();
    let mut journal = match journal {
        Ok(child) => child,
        Err(e) => {
            ui::warn(&format!("could not run journalctl ({e}). The log command above shows the output."));
            return Ok(());
        }
    };
    while unit_running(&service) {
        std::thread::sleep(Duration::from_secs(1));
    }
    // The journal can trail the unit's exit by a moment.
    std::thread::sleep(Duration::from_secs(2));
    let _ = journal.kill();
    let _ = journal.wait();
    println!();
    if let Some(result) = unit_failure(&service, since_epoch) {
        return Err(crate::Error::Other(format!(
            "{unit} stopped with an error ({result}). The lines above show why."
        )));
    }
    ui::skip(&format!(
        "{unit} has ended and the server did not restart. The lines above show what it did."
    ));
    Ok(())
}

/// The `MESSAGE_ID` systemd logs when a unit fails, beside `UNIT_RESULT`
/// (`exit-code`, `signal`, `timeout`, …). A unit that exits 0 gets no such
/// entry.
const UNIT_FAILED_MESSAGE_ID: &str = "d9b373ed55a64feb8242e02dbe79a49c";

/// How `service` failed since `since_epoch`, from systemd's journal entry.
/// `None` when it did not fail, or when the journal cannot be read; the
/// caller's message then says only that the unit ended.
fn unit_failure(service: &str, since_epoch: u64) -> Option<String> {
    let out = Command::new("journalctl")
        .args(["--quiet", "--no-pager", "--output=export"])
        .arg(format!("--since=@{since_epoch}"))
        // Two fields: journalctl matches entries that carry both.
        .arg(format!("UNIT={service}"))
        .arg(format!("MESSAGE_ID={UNIT_FAILED_MESSAGE_ID}"))
        .output()
        .ok()?;
    unit_result_from_export(&String::from_utf8_lossy(&out.stdout))
}

/// The last `UNIT_RESULT` in `journalctl --output=export` text.
fn unit_result_from_export(export: &str) -> Option<String> {
    export.lines().rev().find_map(|line| line.strip_prefix("UNIT_RESULT=")).map(str::to_string)
}

/// Whether systemd still runs `service`. A `--collect` unit is unloaded once
/// it exits, and `is-active` then answers `inactive`.
pub(crate) fn unit_running(service: &str) -> bool {
    Command::new("systemctl")
        .args(["is-active", service])
        .output()
        .is_ok_and(|out| unit_state_running(String::from_utf8_lossy(&out.stdout).trim()))
}

fn unit_state_running(state: &str) -> bool {
    matches!(state, "active" | "activating" | "deactivating" | "reloading" | "refreshing")
}

/// Whether a `/proc/<pid>/cgroup` body puts the process in the system unit
/// `unit`, or in a cgroup beneath it. Lines are `id:controllers:path`; cgroup
/// v2 has one (`0::/system.slice/virtues.service`), a v1 hybrid has the same
/// path on its `name=systemd` line.
fn in_unit_cgroup(proc_cgroup: &str, unit: &str) -> bool {
    let unit_path = format!("/system.slice/{unit}");
    proc_cgroup.lines().any(|line| {
        line.splitn(3, ':').nth(2).is_some_and(|path| {
            path == unit_path || path.strip_prefix(&unit_path).is_some_and(|rest| rest.starts_with('/'))
        })
    })
}

/// `systemctl stop <unit>` — best-effort (a not-yet-running unit is fine).
/// The inference sidecars actually installed on THIS box.
///
/// The llama.cpp sidecar (`virtues-embed`, plus `virtues-embed-next` during a
/// model change and `virtues-rerank` on older installs), or none on a box whose
/// search runs on its owner's server, so ask the filesystem instead of guessing.
/// Inference sidecars to cycle around the swap — the installer's DECLARED
/// topology, with a filesystem probe as the fallback for boxes older than the
/// manifest. See `crate::install_manifest`.
fn installed_inference_units() -> Vec<String> {
    crate::install_manifest::sidecar_units()
}

fn service_stop(unit: &str) {
    crate::service::stop(unit);
}

/// Relay migration: retire a leftover `virtues-wireguard.service` from a
/// WireGuard-era box. Stop + disable + remove the unit and binary so it doesn't
/// idle reconciling a wg0 that pairing no longer populates. All best-effort and
/// a no-op on boxes that never had WireGuard.
fn disable_legacy_wireguard() {
    const UNIT: &str = "virtues-wireguard.service";
    if !std::path::Path::new("/etc/systemd/system/virtues-wireguard.service").exists() {
        return;
    }
    ui::step("retiring legacy virtues-wireguard.service (relay model)…");
    crate::service::stop(UNIT);
    crate::service::disable(UNIT);
    let _ = std::fs::remove_file("/etc/systemd/system/virtues-wireguard.service");
    let _ = std::fs::remove_file("/usr/local/bin/virtues-wireguard");
    crate::service::reload_definitions();
}

/// Start `unit` (`service::start`): `Ok(true)` on success, `Ok(false)` when
/// the service manager refused, `Err` if it couldn't be invoked.
fn service_start(unit: &str) -> std::io::Result<bool> {
    crate::service::start(unit)
}

/// The port the server serves on (`service::server_port`).
pub(super) fn service_port() -> u16 {
    crate::service::server_port()
}

/// Poll the box's own `/health` until it answers 200, or the budget runs out.
///
/// Retries rather than probing once: a fresh process has to bind its listener
/// and open a Postgres pool, and the unit's `Restart=on-failure`/`RestartSec=5`
/// means a crash-looping binary needs a few cycles before it's distinguishable
/// from a slow-but-healthy start. 60s covers a cold start comfortably (the unit
/// itself allows `TimeoutStartSec=120`) without hanging a broken update for
/// minutes before rolling it back.
pub(super) async fn wait_healthy(port: u16) -> bool {
    const ATTEMPTS: u32 = 30;
    const EVERY: Duration = Duration::from_secs(2);

    let url = format!("http://127.0.0.1:{port}/health");
    // Loopback plain HTTP — `base_builder` is the codebase's known-good builder
    // and is already IPv4-only, which is exactly right for 127.0.0.1.
    let Ok(client) = crate::http_client::base_builder()
        .timeout(Duration::from_secs(3))
        .build()
    else {
        // Can't probe → don't claim unhealthy and trigger a spurious rollback.
        tracing::warn!("could not build health-probe client; skipping the probe");
        return true;
    };

    for attempt in 1..=ATTEMPTS {
        tokio::time::sleep(EVERY).await;
        if let Ok(r) = client.get(&url).send().await {
            if r.status().is_success() {
                ui::ok(&format!(
                    "health check passed after {}s",
                    attempt * EVERY.as_secs() as u32
                ));
                return true;
            }
        }
    }
    false
}

/// Exclusive process lock for the duration of an update. Created with
/// `create_new` (atomic O_EXCL), removed on drop. Lives in `/run` (tmpfs →
/// auto-cleared on reboot) so a power-loss mid-update never leaves a
/// permanently-stuck lock. A Mac has no `/run`; its `/var/run` is root's and
/// cleared at boot the same way, and not the service user's to fill.
///
/// Two files: this release's, then the one a release from before the rename
/// takes, `virtues-upgrade.lock`. During an update the old release's binary
/// runs the update while the new server starts and may start a prepare of
/// its own, so each has to see the other's lock.
// TODO(2026-12-09): migrate off the old lock file once no supported release
// takes it.
fn lock_paths() -> [&'static Path; 2] {
    match crate::service::manager() {
        crate::service::Manager::Systemd => [Path::new("/run/virtues-update.lock"), Path::new("/run/virtues-upgrade.lock")],
        crate::service::Manager::Launchd => {
            [Path::new("/var/run/virtues-update.lock"), Path::new("/var/run/virtues-upgrade.lock")]
        }
    }
}

/// The lock files this process holds, removed on drop.
pub(super) struct UpdateLock(Vec<&'static Path>);
impl Drop for UpdateLock {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

/// Acquire the single-flight lock, reclaiming a stale one left by a crashed
/// prior run (its recorded PID no longer exists). Returns an RAII guard whose
/// drop releases the lock.
/// How `acquire_lock` starts its refusal. Nothing was attempted, so a caller
/// that records outcomes (`auto_update::activate_recorded`) leaves it out.
const LOCK_HELD: &str = "another release operation is already running";

/// True when `err` is `acquire_lock` refusing because another release
/// operation holds the lock.
pub fn is_lock_held(err: &crate::Error) -> bool {
    err.to_string().contains(LOCK_HELD)
}

pub(super) fn acquire_lock() -> Result<UpdateLock, crate::Error> {
    // Taken in order. A refusal drops the guard, which removes the files
    // already taken.
    let mut held = UpdateLock(Vec::new());
    for path in lock_paths() {
        take_lock(path)?;
        held.0.push(path);
    }
    Ok(held)
}

fn take_lock(path: &'static Path) -> Result<(), crate::Error> {
    loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(mut f) => {
                let _ = write!(f, "{}", std::process::id());
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // A live holder keeps the lock; a dead one's PID no longer
                // exists, so we reclaim it and retry. An unreadable/corrupt
                // lock is treated as held (safer to refuse than to clobber).
                let holder_alive = fs::read_to_string(path)
                    .ok()
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .map(crate::service::process_exists)
                    .unwrap_or(true);
                if holder_alive {
                    // Name the scheduled prepare explicitly. It is now the most
                    // likely holder by far — it runs unattended every few hours
                    // and can hold the lock for the length of a ~120MB download
                    // — and "another update is already running" would send
                    // someone looking for an update nobody started.
                    return Err(crate::Error::Other(format!(
                        "{LOCK_HELD} (possibly the scheduled prepare — `{}`). It releases \
                         the lock when it finishes; try again shortly.",
                        prepare_log_command()
                    )));
                }
                let _ = fs::remove_file(path); // stale — reclaim and retry
            }
            Err(e) => {
                return Err(crate::Error::Other(format!("acquire update lock: {e}")));
            }
        }
    }
}

/// Whether this process runs as root, from the effective uid
/// (`service::running_as_root`).
pub(crate) fn running_as_root() -> bool {
    crate::service::running_as_root()
}

/// Where the scheduled prepare's output goes: its transient unit's journal on
/// Linux, the updater's log on a Mac.
fn prepare_log_command() -> String {
    match crate::service::manager() {
        crate::service::Manager::Systemd => {
            crate::service::log_command(crate::service::RootVerb::Prepare.unit(), Some(50))
        }
        crate::service::Manager::Launchd => {
            crate::service::log_command(crate::service::UPDATER_LABEL, Some(50))
        }
    }
}

/// macOS's application firewall, which allows programs rather than ports.
pub(crate) const SOCKETFILTERFW: &str = "/usr/libexec/ApplicationFirewall/socketfilterfw";

/// The programs updates let through the macOS firewall, one per line, in a
/// file beside the release slots that only root can write. Uninstall removes
/// each (`cli::uninstall`).
fn firewall_list() -> PathBuf {
    slots::SlotLayout::system().releases_dir().with_file_name("firewall-allowed")
}

/// The programs [`let_through_firewall`] recorded.
pub(crate) fn firewall_allowed() -> Vec<String> {
    fs::read_to_string(firewall_list())
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect())
        .unwrap_or_default()
}

/// On a Mac whose installer let the server through the application firewall
/// (a `socketfilterfw:<program>` entry in the manifest), let `slot`'s server
/// binary through too. The firewall allows a program by its path, and each
/// release is its own slot, so without this the next release's server would
/// be blocked. The earlier slots keep their entries, so a rollback to one
/// still serves. Each program is recorded in [`firewall_list`]; an entry for
/// a slot that has since been pruned is removed from the firewall and the
/// list here.
fn let_through_firewall(slot: &Path) {
    let allowed_one = crate::install_manifest::get()
        .as_ref()
        .is_some_and(|m| m.firewall.iter().any(|r| r.starts_with("socketfilterfw:")));
    if !allowed_one || crate::install_manifest::platform() != crate::install_manifest::Platform::Macos {
        return;
    }
    let program = slot.join("virtues");
    let ok = [["--add"], ["--unblockapp"]].iter().all(|flag| {
        Command::new(SOCKETFILTERFW)
            .args(flag)
            .arg(&program)
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if !ok {
        ui::warn(&format!(
            "couldn't let {} through the macOS firewall; devices on your network may not reach the server",
            program.display()
        ));
    }
    let program = program.display().to_string();
    let mut kept: Vec<String> = Vec::new();
    for listed in firewall_allowed().into_iter().chain(std::iter::once(program)) {
        if kept.contains(&listed) {
            continue;
        }
        if Path::new(&listed).exists() {
            kept.push(listed);
        } else {
            let _ = Command::new(SOCKETFILTERFW).arg("--remove").arg(&listed).output();
        }
    }
    let list = firewall_list();
    let tmp = list.with_extension("tmp");
    let written = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o644)
        .open(&tmp)
        .and_then(|mut f| f.write_all((kept.join("\n") + "\n").as_bytes()))
        .and_then(|()| fs::rename(&tmp, &list));
    if let Err(e) = written {
        ui::warn(&format!("couldn't record the firewall entries in {}: {e}", list.display()));
    }
}

/// Remove the dead `/etc/sudoers.d/virtues-setup` grant from boxes installed
/// when the in-app "name your box" rename step still existed. The box now keeps
/// its default `virtues.local` name, so nothing shells out to `sudo hostnamectl`
/// anymore. Best-effort — a missing file is the common (clean) case.
fn remove_stale_setup_sudoers() {
    const PATH: &str = "/etc/sudoers.d/virtues-setup";
    if Path::new(PATH).exists() {
        match fs::remove_file(PATH) {
            Ok(()) => ui::ok("removed dead box-rename sudoers rule"),
            Err(e) => ui::warn(&format!("couldn't remove stale {PATH} ({e})")),
        }
    }
}

/// The server tarball a release carries for this machine.
fn host_asset_name(tag: &str) -> String {
    format!("virtues-{tag}-{}-{}.tar.gz", host_arch(), host_os())
}

/// Download this machine's tarball for `tag` into `work`, checked against its
/// sha256. Returns the open file and its path.
async fn download_release(tag: &str, work: &Path) -> Result<(File, PathBuf), crate::Error> {
    let base = format!("https://github.com/{RELEASE_REPO}/releases/download/{tag}");
    let name = host_asset_name(tag);
    let path = work.join(&name);
    ui::step(&format!("downloading {name}…"));
    let file = download_verified(&format!("{base}/{name}"), &format!("{base}/{name}.sha256"), &path).await?;
    Ok((file, path))
}

/// The operating system part of a release tarball's name, as the release
/// workflows and the installer's `download::tarball_name` spell it.
fn host_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

pub(super) fn host_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        "unknown"
    }
}

/// Build the HTTP client used for all release fetches. When `force_ipv4`, bind
/// the local socket to an IPv4 address so the connection can't attempt IPv6.
///
/// Why: some networks (Tailscale-only, corporate or coworking Wi-Fi) advertise
/// an IPv6 default route that black-holes — the default connect stalls on the
/// AAAA record and the update fails with "error sending request", even though
/// IPv4 egress works fine (curl -4 succeeds). A short connect timeout makes that
/// stall fail fast so we can retry over IPv4.
fn build_client(force_ipv4: bool) -> Result<reqwest::Client, crate::Error> {
    // Start from the shared rooted builder — `reqwest` is `rustls-tls-no-provider`,
    // so a bare client has no CA roots and every HTTPS request fails to send
    // (the bug this fixes). `base_builder` installs the provider + OS native
    // roots and is already IPv4-only (so the IPv6-black-hole case is moot).
    let mut b = crate::http_client::base_builder()
        .user_agent(USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(10));
    if force_ipv4 {
        b = b.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    }
    b.build()
        .map_err(|e| crate::Error::Other(format!("build client: {e}")))
}

/// GET a URL, falling back to IPv4 if the default attempt can't connect/times
/// out (the IPv6-black-hole symptom). Returns the response after `error_for_status`.
pub(super) async fn send_get(url: &str) -> Result<reqwest::Response, crate::Error> {
    send_get_unchecked(url)
        .await?
        .error_for_status()
        .map_err(|e| crate::Error::Other(format!("GET {url}: {e}")))
}

/// [`send_get`] without `error_for_status`, for a caller that reads the
/// headers of an error response.
async fn send_get_unchecked(url: &str) -> Result<reqwest::Response, crate::Error> {
    let resp = match build_client(false)?.get(url).send().await {
        Ok(r) => r,
        Err(e) if e.is_connect() || e.is_timeout() => {
            tracing::warn!("GET {url} failed ({e}); retrying over IPv4");
            build_client(true)?
                .get(url)
                .send()
                .await
                .map_err(|e| crate::Error::Other(format!("GET {url} (ipv4 retry): {e}")))?
        }
        Err(e) => return Err(crate::Error::Other(format!("GET {url}: {e}"))),
    };
    Ok(resp)
}

/// How long the server answers a GitHub API question from memory.
///
/// GitHub allows 60 unauthenticated API requests an hour per IP address, and a
/// box shares its address with every other device in the house. Each update
/// status costs two requests, and the System info view asks for one every
/// minute while it is open, so without this one open view used up the limit
/// and the box stopped seeing new releases. A release appearing up to this
/// late on the Updates screen costs nothing: the nightly pass runs hours
/// apart.
///
/// The cache lives in the process. `virtues update` and the nightly pass run
/// in their own processes and start empty, so they ask again every time. They
/// ask the website's release index first ([`RELEASE_INDEX_URL`]), which has no
/// per-address limit, and reach GitHub's API only when the index can't be read.
/// The index's answer is kept in this cache too, under its own URL.
const GITHUB_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

/// Bounds on the pause after GitHub refuses for the rate limit. The floor
/// stops a reset time that is already past, or a skewed clock, from turning
/// into a retry on every request. The ceiling stops a bad header from
/// silencing checks for days.
const GITHUB_PAUSE_MIN: Duration = Duration::from_secs(60);
const GITHUB_PAUSE_MAX: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
struct GithubCache {
    /// Successful answers by URL, with when they were fetched.
    bodies: std::collections::HashMap<String, (std::time::Instant, serde_json::Value)>,
    /// Set when GitHub refused for the rate limit: no request goes out before
    /// this instant, and callers get the stored message instead.
    paused_until: Option<(std::time::Instant, String)>,
}

static GITHUB_CACHE: std::sync::LazyLock<std::sync::Mutex<GithubCache>> =
    std::sync::LazyLock::new(Default::default);

fn github_cache() -> std::sync::MutexGuard<'static, GithubCache> {
    // A panic while holding this lock leaves only cached JSON behind, which is
    // still valid, so a poisoned lock is safe to keep using.
    GITHUB_CACHE.lock().unwrap_or_else(|p| p.into_inner())
}

/// How long to stop asking GitHub, if this response is a rate-limit refusal.
///
/// GitHub refuses with 403 or 429. The primary limit says so with
/// `x-ratelimit-remaining: 0` and gives the reset as epoch seconds in
/// `x-ratelimit-reset`. A secondary limit sends `retry-after` in seconds. A
/// 403 with neither header is some other refusal and is not paused on.
fn github_pause(
    status: u16,
    remaining: Option<&str>,
    reset_epoch: Option<&str>,
    retry_after: Option<&str>,
    now_epoch: u64,
) -> Option<Duration> {
    if status != 403 && status != 429 {
        return None;
    }
    let secs = if let Some(s) = retry_after.and_then(|v| v.trim().parse::<u64>().ok()) {
        s
    } else if remaining.map(str::trim) == Some("0") {
        let reset = reset_epoch.and_then(|v| v.trim().parse::<u64>().ok())?;
        reset.saturating_sub(now_epoch)
    } else {
        return None;
    };
    Some(Duration::from_secs(secs).clamp(GITHUB_PAUSE_MIN, GITHUB_PAUSE_MAX))
}

/// GET a GitHub API URL as JSON, through [`GITHUB_CACHE`].
async fn github_json(url: &str) -> Result<serde_json::Value, crate::Error> {
    {
        let cache = github_cache();
        if let Some((at, body)) = cache.bodies.get(url) {
            if at.elapsed() < GITHUB_CACHE_TTL {
                return Ok(body.clone());
            }
        }
        if let Some((until, message)) = &cache.paused_until {
            if std::time::Instant::now() < *until {
                return Err(crate::Error::Other(message.clone()));
            }
        }
    }

    let resp = send_get_unchecked(url).await?;
    let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok());
    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Some(pause) = github_pause(
        resp.status().as_u16(),
        header("x-ratelimit-remaining"),
        header("x-ratelimit-reset"),
        header("retry-after"),
        now_epoch,
    ) {
        let resume = chrono::Utc::now()
            + chrono::Duration::from_std(pause).unwrap_or_else(|_| chrono::Duration::hours(1));
        let message = format!(
            "GitHub's limit on update checks from your network is used up. \
             Your server will check again after {} UTC.",
            resume.format("%H:%M")
        );
        tracing::warn!("{url}: GitHub rate limit; pausing release checks for {}s", pause.as_secs());
        github_cache().paused_until = Some((std::time::Instant::now() + pause, message.clone()));
        return Err(crate::Error::Other(message));
    }

    let body: serde_json::Value = resp
        .error_for_status()
        .map_err(|e| crate::Error::Other(format!("GET {url}: {e}")))?
        .json()
        .await
        .map_err(|e| crate::Error::Other(format!("parse github json from {url}: {e}")))?;
    let mut cache = github_cache();
    cache.paused_until = None;
    cache.bodies.insert(url.to_string(), (std::time::Instant::now(), body.clone()));
    Ok(body)
}

/// One release list carries every product: the box (`vX.Y.Z`,
/// `vX.Y.Z-staging.N`, `edge`), the Mac, Windows and Linux desktop apps
/// (`mac-*`, `win-*`, `linux-desktop-*`) and the model bucket (`models-1`, a
/// prerelease). The updater takes the newest match, so a tag from any other
/// product that gets through wins whenever it is newer, and the update then
/// 404s on a box asset that release does not carry.
///
/// So this says what a box tag is rather than listing what it is not: a list
/// of other products' prefixes is wrong the day a new product starts tagging.
fn is_box_tag(tag: &str) -> bool {
    tag == "edge"
        || tag
            .strip_prefix('v')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The website's copy of this repo's release list.
///
/// The website reads GitHub with its own token and serves the answer from a
/// cache, so a box asking here does not spend its network's 60 unauthenticated
/// GitHub API requests an hour. The index lists releases only: files are still
/// downloaded from GitHub's `/releases/download/`, and each one is still checked
/// against the `.sha256` file published beside it there. The digests in the
/// index are not used.
const RELEASE_INDEX_URL: &str = "https://virtues.com/releases.json";

/// The only index format this code reads. Any other value means the website
/// changed the shape, and the server asks GitHub instead of guessing.
const RELEASE_INDEX_SCHEMA: u64 = 1;

/// How long the whole index request may take. The release client sets only a
/// connect timeout, so a site that accepts the connection and then stalls
/// would hold the lookup forever and never reach the GitHub fallback.
const RELEASE_INDEX_TIMEOUT: Duration = Duration::from_secs(20);

/// Where every asset in the index must download from. An index that points an
/// asset anywhere else is refused whole.
fn release_download_prefix() -> String {
    format!("https://github.com/{RELEASE_REPO}/releases/download/")
}

/// The releases in an answer from [`RELEASE_INDEX_URL`], or why the answer
/// can't be used. Every `Err` sends the caller to GitHub's API: a non-200
/// status, a body that isn't JSON, a schema other than
/// [`RELEASE_INDEX_SCHEMA`], an index for another repo, or an asset URL
/// outside [`release_download_prefix`].
///
/// Each entry keeps GitHub's field names (`tag_name`, `draft`, `prerelease`,
/// `published_at`, `assets[].name`), so [`newest_box_tag`] reads it the same
/// way it reads GitHub's own list.
fn release_index_from_response(status: u16, body: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    if status != 200 {
        return Err(format!("status {status}"));
    }
    let index: serde_json::Value = serde_json::from_slice(body).map_err(|e| format!("not JSON: {e}"))?;
    match index.get("schema").and_then(|v| v.as_u64()) {
        Some(RELEASE_INDEX_SCHEMA) => {}
        other => return Err(format!("schema {other:?}, expected {RELEASE_INDEX_SCHEMA}")),
    }
    if index.get("repo").and_then(|v| v.as_str()) != Some(RELEASE_REPO) {
        return Err(format!("index is for {:?}, expected {RELEASE_REPO}", index.get("repo")));
    }
    let releases = index
        .get("releases")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "no releases array".to_string())?;
    let prefix = release_download_prefix();
    for r in releases {
        let tag = release_tag(r).ok_or_else(|| "a release has no tag_name".to_string())?;
        for asset in r.get("assets").and_then(|a| a.as_array()).into_iter().flatten() {
            let url = asset.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("");
            if !url.starts_with(&prefix) {
                return Err(format!("{tag} has an asset at {url:?}, outside {prefix}"));
            }
        }
    }
    Ok(releases.clone())
}

/// The release list from [`RELEASE_INDEX_URL`], through [`GITHUB_CACHE`].
/// Never paused: GitHub's rate limit does not apply to the website.
async fn release_index() -> Result<Vec<serde_json::Value>, String> {
    {
        let cache = github_cache();
        if let Some((at, body)) = cache.bodies.get(RELEASE_INDEX_URL) {
            if at.elapsed() < GITHUB_CACHE_TTL {
                return body.as_array().cloned().ok_or_else(|| "cached index is not a list".to_string());
            }
        }
    }
    let fetch = async {
        let resp = send_get_unchecked(RELEASE_INDEX_URL).await.map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let body = resp.bytes().await.map_err(|e| format!("read body: {e}"))?;
        Ok::<_, String>((status, body))
    };
    let (status, body) = tokio::time::timeout(RELEASE_INDEX_TIMEOUT, fetch)
        .await
        .map_err(|_| format!("no answer within {}s", RELEASE_INDEX_TIMEOUT.as_secs()))??;
    let releases = release_index_from_response(status, &body)?;
    github_cache()
        .bodies
        .insert(RELEASE_INDEX_URL.to_string(), (std::time::Instant::now(), serde_json::Value::Array(releases.clone())));
    Ok(releases)
}

/// Every release, newest first: from the website's index, or from GitHub's
/// API when the index can't be read.
async fn list_releases() -> Result<Vec<serde_json::Value>, crate::Error> {
    match release_index().await {
        Ok(releases) => return Ok(releases),
        Err(why) => tracing::warn!("release index {RELEASE_INDEX_URL} unusable ({why}); asking GitHub's API"),
    }
    let url = format!("https://api.github.com/repos/{RELEASE_REPO}/releases?per_page=30");
    let body = github_json(&url)
        .await
        .map_err(|e| crate::Error::Other(format!("github api: {e}")))?;
    body.as_array()
        .cloned()
        .ok_or_else(|| crate::Error::Other("github releases: expected an array".to_string()))
}

fn release_tag(r: &serde_json::Value) -> Option<&str> {
    r.get("tag_name").and_then(|v| v.as_str())
}
fn is_prerelease(r: &serde_json::Value) -> bool {
    r.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false)
}
fn is_draft(r: &serde_json::Value) -> bool {
    r.get("draft").and_then(|v| v.as_bool()).unwrap_or(false)
}

/// The newest box release on a channel: the one published last.
///
/// GitHub's list is not reliably newest-first. With `v0.2.0-staging.10`
/// published fifteen hours after `v0.2.0-staging.9`, the list still put
/// `.9` first, and taking the first match left prerelease boxes believing
/// `.9` was the newest. `published_at` is an ISO 8601 UTC time, so the
/// strings order as the times do. A release without one sorts last, and the
/// list's order breaks a tie.
///
/// Only a release that carries this machine's tarball (`asset_for`) counts.
/// A release ships without its macOS assets when the macOS build fails, and
/// a Mac that took it as the newest would fail every update with a 404
/// until the next tag.
fn newest_box_tag(rels: &[serde_json::Value], prerelease: bool, asset_for: impl Fn(&str) -> String) -> Option<String> {
    let has_asset = |r: &serde_json::Value, name: &str| {
        r.get("assets")
            .and_then(|a| a.as_array())
            .is_some_and(|a| a.iter().any(|x| x.get("name").and_then(|n| n.as_str()) == Some(name)))
    };
    let mut best: Option<(&str, &str)> = None;
    for r in rels.iter().filter(|r| !is_draft(r) && is_prerelease(r) == prerelease) {
        let Some(tag) = release_tag(r).filter(|t| is_box_tag(t)) else { continue };
        if !has_asset(r, &asset_for(tag)) {
            continue;
        }
        let published = r.get("published_at").and_then(|v| v.as_str()).unwrap_or("");
        if best.is_none_or(|(_, at)| published > at) {
            best = Some((tag, published));
        }
    }
    best.map(|(tag, _)| tag.to_string())
}

/// Newest stable (non-prerelease) box release tag.
pub(crate) async fn fetch_latest_tag() -> Result<String, crate::Error> {
    newest_box_tag(&list_releases().await?, false, host_asset_name)
        .ok_or_else(|| crate::Error::Other("no stable release for this machine found".to_string()))
}

/// Newest *prerelease* box tag (the staging/edge channel).
pub(crate) async fn fetch_latest_prerelease() -> Result<String, crate::Error> {
    newest_box_tag(&list_releases().await?, true, host_asset_name).ok_or_else(|| {
        crate::Error::Other("no prerelease for this machine found in the recent releases".to_string())
    })
}

/// The commit a release tag points at — without downloading the release.
///
/// This exists because version strings cannot answer "am I current?" on the
/// prerelease channel. Every edge build reports the bare `CARGO_PKG_VERSION`,
/// so comparing versions there is comparing two identical strings; the status
/// endpoint used to paper over that by reporting an update as permanently
/// available, which is true roughly as often as it is false and so tells you
/// nothing. The commit is the only thing that actually distinguishes two
/// prereleases, and `GIT_COMMIT` is baked into this binary at build time.
///
/// Costs a few hundred bytes, against ~120MB for the tarball that also carries
/// the answer in its `BUILD.json`. That asymmetry is the whole reason checking
/// and downloading are separate operations.
///
/// Annotated tags need a second hop: `refs/tags/x` points at a tag OBJECT,
/// which in turn points at the commit. Release tooling usually creates
/// lightweight tags (object type `commit`, one call), but a hand-cut annotated
/// tag would otherwise resolve to a SHA that matches no commit and read as
/// "always something newer" — the exact bug this replaces.
///
/// The website's index carries each tag's commit as `commit_sha`, already
/// dereferenced, so it is asked first. GitHub's git refs are the fallback.
pub(crate) async fn fetch_tag_sha(tag: &str) -> Result<String, crate::Error> {
    if let Some(sha) = release_index().await.ok().and_then(|rels| index_commit_sha(&rels, tag)) {
        return Ok(sha);
    }

    let deref = |v: &serde_json::Value| -> Option<(String, String)> {
        let obj = v.get("object")?;
        Some((
            obj.get("sha")?.as_str()?.to_string(),
            obj.get("type")?.as_str()?.to_string(),
        ))
    };

    let url = format!("https://api.github.com/repos/{RELEASE_REPO}/git/ref/tags/{tag}");
    let body = github_json(&url).await?;
    let (sha, kind) = deref(&body)
        .ok_or_else(|| crate::Error::Other(format!("git ref {tag}: no object sha")))?;
    if kind != "tag" {
        return Ok(sha);
    }

    let url = format!("https://api.github.com/repos/{RELEASE_REPO}/git/tags/{sha}");
    let body = github_json(&url).await?;
    deref(&body)
        .map(|(sha, _)| sha)
        .ok_or_else(|| crate::Error::Other(format!("annotated tag {tag}: no target sha")))
}

/// The commit `tag` points at, as the release index records it. Only a full
/// 40-character hex id counts; anything else is treated as absent.
fn index_commit_sha(rels: &[serde_json::Value], tag: &str) -> Option<String> {
    let sha = rels
        .iter()
        .find(|r| release_tag(r) == Some(tag))?
        .get("commit_sha")?
        .as_str()?;
    (sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sha.to_string())
}

/// The commit this binary was built from, if the build stamped one.
///
/// `None` for a dev build. Callers need that distinction rather than a bare
/// bool: "this is a different commit" and "this binary cannot say what it is"
/// are different answers, and collapsing them is what makes a status endpoint
/// claim an update is available forever.
pub fn running_commit() -> Option<&'static str> {
    let c = env!("GIT_COMMIT");
    (!c.is_empty() && c != "unknown").then_some(c)
}

/// Do two commit ids name the same commit?
///
/// Compares on the shorter one's length, because the sources genuinely differ:
/// the GitHub API returns 40 hex chars, `BUILD.json` carries whatever CI's
/// `GITHUB_SHA` held, and `GIT_COMMIT` is whatever the build stamped — often
/// abbreviated. Requiring exact equality would be correct today and silently
/// wrong the first time any one of those changes length, and "silently wrong"
/// here means re-downloading ~120MB every six hours forever, with no error to
/// notice. Seven hex chars is git's own abbreviation floor; below that, refuse
/// to call it a match at all.
fn sha_eq(a: &str, b: &str) -> bool {
    let n = a.len().min(b.len()).min(40);
    n >= 7 && a[..n].eq_ignore_ascii_case(&b[..n])
}

/// Does `sha` name the commit this binary was built from?
///
/// A binary that can't say what it is returns `false` rather than guessing —
/// reporting "up to date" on unknown provenance is the failure worth avoiding.
pub fn is_running_commit(sha: &str) -> bool {
    running_commit().is_some_and(|running| sha_eq(sha, running))
}

/// A release sitting in the `prepared` slot: downloaded, verified, preflighted,
/// and not yet activated.
#[derive(Debug, Clone, serde::Serialize)]
pub struct StagedRelease {
    /// Slot directory name, e.g. `v0.3.1-a1b2c3d`.
    pub slot_id: String,
    /// Version string from the release's own `BUILD.json`, when it carries one.
    pub version: Option<String>,
    /// Commit the release was built from, when known.
    pub sha: Option<String>,
}

/// What this box has staged and ready, if anything.
///
/// Reads the filesystem every call rather than caching. The answer can change
/// underneath a running server — a scheduled prepare stages one, an activation
/// consumes it, an operator clears `releases/` by hand — and a cached "ready to
/// install" that is no longer true is worse than no answer at all.
pub fn staged_release() -> Option<StagedRelease> {
    let layout = slots::SlotLayout::system();
    let slot = layout.prepared_slot()?;
    // Settings treats a staged release as an available update and the update
    // button activates it, so an older one would be offered and then refused
    // as a downgrade, on every click. Falling through to "nothing staged" sends
    // the button down the full `update` path instead.
    if stale_prepared(&slot, super::super::codename::version()) {
        return None;
    }
    let build: Option<BuildManifest> = fs::read(slot.join("BUILD.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok());
    Some(StagedRelease {
        slot_id: slot_name(&slot),
        version: build.as_ref().and_then(|b| b.version.clone()),
        sha: build.as_ref().and_then(|b| b.sha.clone()),
    })
}

async fn fetch_text(url: &str) -> Result<String, crate::Error> {
    let body = send_get(url)
        .await?
        .text()
        .await
        .map_err(|e| crate::Error::Other(format!("read body: {e}")))?;
    Ok(body)
}

/// Download `url` to `dest`, checking it against the sha256 published at
/// `sha_url` as it arrives, and hand back the open file, rewound. The caller
/// unpacks exactly the bytes that were checked, from this handle, and never
/// opens `dest` by name again.
pub(super) async fn download_verified(url: &str, sha_url: &str, dest: &Path) -> Result<File, crate::Error> {
    let expected = fetch_text(sha_url).await?;
    let expected_hex = expected.split_whitespace().next().unwrap_or("").to_lowercase();
    let mut resp = send_get(url).await?;
    // Refuse before writing rather than after: the failure we're avoiding is a
    // disk filled to zero by a ~120MB download that was never going to fit its
    // own unpack, on a box that then can't write anything else either.
    if let (Some(len), Some(dir)) = (resp.content_length(), dest.parent()) {
        ensure_space(dir, len * SCRATCH_HEADROOM, "download and unpack this release")?;
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dest)
        .map_err(|e| crate::Error::Other(format!("create {}: {e}", dest.display())))?;
    let mut hash = Sha256::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| crate::Error::Other(format!("download chunk: {e}")))?
    {
        hash.update(&chunk);
        file.write_all(&chunk)
            .map_err(|e| crate::Error::Other(format!("write chunk: {e}")))?;
    }
    file.flush()
        .map_err(|e| crate::Error::Other(format!("flush {}: {e}", dest.display())))?;
    check_sha(&format!("{:x}", hash.finalize()), &expected_hex)?;
    file.seek(std::io::SeekFrom::Start(0))
        .map_err(|e| crate::Error::Other(format!("rewind {}: {e}", dest.display())))?;
    Ok(file)
}

fn check_sha(got: &str, expected_hex: &str) -> Result<(), crate::Error> {
    if got != expected_hex {
        return Err(crate::Error::Other(format!(
            "sha256 mismatch (expected {expected_hex}, got {got}) — refusing to install"
        )));
    }
    Ok(())
}

fn extract_binary(file: File, work: &Path) -> Result<PathBuf, crate::Error> {
    let gz = flate2::read::GzDecoder::new(file);
    let mut t = tar::Archive::new(gz);
    let extract_dir = work.join("extracted");
    fs::create_dir_all(&extract_dir)
        .map_err(|e| crate::Error::Other(format!("mkdir extract: {e}")))?;
    t.unpack(&extract_dir)
        .map_err(|e| crate::Error::Other(format!("tar unpack: {e}")))?;
    // Find `virtues` somewhere in the extracted tree.
    let bin = find_named(&extract_dir, "virtues")?;
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755))
        .map_err(|e| crate::Error::Other(format!("chmod: {e}")))?;
    Ok(bin)
}

/// What a release archive names its skill files and its programs.
const SKILLS_DIRS: &[&str] = &["skills"];
const SKILLS_BIN_DIRS: &[&str] = &["skills-bin"];

/// The first of `names` that is a top-level directory of the extracted
/// release, by [`find_dir_named`].
fn first_dir_named(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|n| find_dir_named(dir, n).ok())
}

/// A top-level directory of the extracted release (`web/`, `skills/`, …).
///
/// Top level only: the release tarball lays its components out flat
/// (`release-server.yml`), and a search that descends would take any nested
/// directory of the same name — a route folder called `web` inside the SPA
/// build, say — for the component.
fn find_dir_named(dir: &Path, name: &str) -> Result<PathBuf, crate::Error> {
    let path = dir.join(name);
    if path.is_dir() {
        Ok(path)
    } else {
        Err(crate::Error::Other(format!(
            "{name}/ not found at the top of the release tarball"
        )))
    }
}

/// Replace the contents of `dst` with the freshly-extracted `src` directory.
/// Copies into a sibling temp dir, then swaps via move-aside + rename so a
/// failure mid-swap leaves the prior dir recoverable rather than an empty hole.
/// Used for `web/`, `actions/`, and `actions-bin/` alike — `fs::copy` preserves
/// the exec bit, so the swapped-in action binaries stay runnable. (Named for
/// its original web-only use; now generic via `refresh_named`.)
fn install_web(src: &Path, dst: &Path) -> Result<(), crate::Error> {
    let parent = dst
        .parent()
        .ok_or_else(|| crate::Error::Other("target dir has no parent".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|e| crate::Error::Other(format!("mkdir {}: {e}", parent.display())))?;
    // Per-destination temp names (derived from the leaf) so refreshing two dirs
    // that share a parent — `web/` and `actions/` both live under
    // /usr/local/share/virtues — can't stomp each other's staging area.
    let leaf = dst
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("dir");
    let staged = parent.join(format!(".virtues-{leaf}.update-tmp"));
    let old = parent.join(format!(".virtues-{leaf}.update-old"));
    let _ = fs::remove_dir_all(&staged);
    let _ = fs::remove_dir_all(&old);
    // What a release from before the rename left under its names, if a swap
    // of its own was cut short.
    let _ = fs::remove_dir_all(parent.join(format!(".virtues-{leaf}.upgrade-tmp")));
    let _ = fs::remove_dir_all(parent.join(format!(".virtues-{leaf}.upgrade-old")));
    copy_dir_all(src, &staged)?;

    // Non-destructive swap: move the live dir ASIDE first, then move the new
    // one into place. A failure (or a kill) between the two renames leaves the
    // old dir recoverable at `old` — never an empty hole. Critical for
    // `actions-bin/`: a destructive remove-then-rename that died mid-swap would
    // wipe every action executable until a reinstall.
    let had_prior = dst.exists();
    if had_prior {
        fs::rename(dst, &old)
            .map_err(|e| crate::Error::Other(format!("move aside {}: {e}", dst.display())))?;
    }
    if let Err(e) = fs::rename(&staged, dst) {
        if had_prior {
            let _ = fs::rename(&old, dst); // restore the working dir
        }
        return Err(crate::Error::Other(format!(
            "swap dir into {}: {e}",
            dst.display()
        )));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), crate::Error> {
    fs::create_dir_all(dst)
        .map_err(|e| crate::Error::Other(format!("mkdir {}: {e}", dst.display())))?;
    for entry in
        fs::read_dir(src).map_err(|e| crate::Error::Other(format!("read {}: {e}", src.display())))?
    {
        let entry = entry.map_err(|e| crate::Error::Other(format!("dir entry: {e}")))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            fs::copy(&from, &to)
                .map_err(|e| crate::Error::Other(format!("copy {}: {e}", from.display())))?;
        }
    }
    Ok(())
}

fn find_named(dir: &Path, name: &str) -> Result<PathBuf, crate::Error> {
    for entry in fs::read_dir(dir)
        .map_err(|e| crate::Error::Other(format!("read {}: {e}", dir.display())))?
    {
        let entry = entry.map_err(|e| crate::Error::Other(format!("dir entry: {e}")))?;
        let path = entry.path();
        if path.is_dir() {
            if let Ok(found) = find_named(&path, name) {
                return Ok(found);
            }
        } else if path.file_name().and_then(|s| s.to_str()) == Some(name) {
            return Ok(path);
        }
    }
    Err(crate::Error::Other(format!(
        "{name} not found inside the release tarball"
    )))
}

pub(super) struct Stage(PathBuf);
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl AsRef<Path> for Stage {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

/// Scratch space for a download + unpack: `staging` beside the release
/// slots, a folder only root can write, made 0700.
///
/// Not under the state root: the service user owns that, so it could rename
/// a stage after the checksum and put its own files where root copies the
/// release from. The slots are on this filesystem anyway, so the unpack costs
/// no space the release would not need.
///
/// Deliberately NOT `std::env::temp_dir()`. On the boxes we ship, `/tmp` is
/// frequently tmpfs — so the old path spooled a ~120MB tarball and its ~350MB
/// unpacked tree through RAM, on exactly the small boards with the
/// least of it to spare. That was survivable when an update only ever ran
/// because a human typed it and watched. It is not survivable unattended, which
/// is what [`prepare`] does.
fn staging_dir() -> PathBuf {
    slots::SlotLayout::system().staging_dir()
}

pub(super) fn mkstage() -> Result<Stage, crate::Error> {
    let root = staging_dir();
    private_dir(&root)?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%f");
    let path = root.join(format!("update-{stamp}"));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .map_err(|e| crate::Error::Other(format!("staging dir {}: {e}", path.display())))?;
    Ok(Stage(path))
}

/// Make `dir` if it is missing, then refuse unless it is a real folder (not a
/// link), owned by this process's user, that nobody else can open.
fn private_dir(dir: &Path) -> Result<(), crate::Error> {
    use std::os::unix::fs::MetadataExt;
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(crate::Error::Other(format!("staging dir {}: {e}", dir.display()))),
    }
    let meta = fs::symlink_metadata(dir)
        .map_err(|e| crate::Error::Other(format!("staging dir {}: {e}", dir.display())))?;
    // SAFETY: geteuid cannot fail.
    let me = unsafe { libc::geteuid() };
    if !meta.file_type().is_dir() || meta.uid() != me {
        return Err(crate::Error::Other(format!(
            "{} is not a folder this user owns, so nothing is staged in it",
            dir.display()
        )));
    }
    if meta.mode() & 0o077 != 0 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| crate::Error::Other(format!("chmod {}: {e}", dir.display())))?;
    }
    Ok(())
}

/// Sweep scratch dirs left by a killed or crashed run. `Stage` removes its own
/// on drop, but a SIGKILL mid-download leaves ~500MB behind, and unlike the old
/// `/tmp` location nothing here is cleared by a reboot — the same durability
/// that keeps us off tmpfs also means nobody else takes out the garbage.
fn sweep_stale_staging() {
    // Where stages went before they moved out of the state root. Removing it
    // never follows a link inside it or in its place.
    let _ = fs::remove_dir_all(crate::paths::data_dir().join("upgrade-staging"));
    let Ok(entries) = fs::read_dir(staging_dir()) else { return };
    for e in entries.flatten().filter(|e| e.path().is_dir()) {
        let _ = fs::remove_dir_all(e.path());
    }
}

/// Bytes free on the filesystem holding `path`, or `None` if it can't be
/// measured. Walks up to the nearest existing ancestor so it also answers for a
/// directory we are about to create.
///
/// Linux-only, because `libc` is a Linux-only dependency here and this whole
/// module targets a systemd box. Elsewhere — a developer's macOS checkout —
/// it reports "unmeasurable", which [`ensure_space`] already treats as "allow
/// through". Nothing that runs on a real box loses the guard.
#[cfg(target_os = "linux")]
fn free_bytes(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let mut probe = path;
    let existing = loop {
        if probe.exists() {
            break probe;
        }
        probe = probe.parent()?;
    };

    let c = CString::new(existing.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    (st.f_bavail as u64).checked_mul(st.f_frsize as u64)
}

#[cfg(not(target_os = "linux"))]
fn free_bytes(_path: &Path) -> Option<u64> {
    None
}

/// Refuse before writing when the filesystem clearly can't hold the result.
///
/// Checked per-path rather than once, because the scratch space (state root) and
/// the slots (`/usr/local/share`) are routinely different filesystems — a single
/// check against one of them would happily green-light filling the other.
///
/// An unmeasurable filesystem is allowed through. This guard exists to turn a
/// confusing half-written failure into a clear refusal, and blocking a
/// legitimate update because `statvfs` didn't answer would be a worse bug than
/// the one it prevents.
pub(super) fn ensure_space(path: &Path, need: u64, what: &str) -> Result<(), crate::Error> {
    let Some(free) = free_bytes(path) else { return Ok(()) };
    if free >= need {
        return Ok(());
    }
    Err(crate::Error::Other(no_space_message(path, need, free, what)))
}

/// The sentence [`ensure_space`] refuses with. [`NoSpace::find`] reads it
/// back, so the two change together.
fn no_space_message(path: &Path, need: u64, free: u64, what: &str) -> String {
    let mb = |b: u64| b / 1_048_576;
    format!(
        "not enough space to {what}: {} needs about {}MB free, has {}MB",
        path.display(),
        mb(need),
        mb(free),
    )
}

/// A refusal from [`ensure_space`], read back out of an error's text so
/// Settings can say the storage is full and where. The error reaches the
/// record as text, often wrapped ("couldn't download the update: ..."), so
/// this looks for the sentence anywhere in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoSpace {
    /// The folder that is out of space.
    pub path: String,
    pub need_mb: u64,
    pub free_mb: u64,
    /// The largest of the usual space users on the same disk, largest first,
    /// so the owner knows what to clear. Empty where none could be measured.
    #[serde(default)]
    pub using: Vec<SpaceUser>,
}

/// A folder taking space on the disk that is full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceUser {
    pub path: String,
    pub mb: u64,
    /// What it is, in the owner's words: "Postgres logs".
    pub what: String,
}

impl NoSpace {
    /// The shortfall named in `error`, without measuring anything.
    pub fn find(error: &str) -> Option<NoSpace> {
        let (_, rest) = error.split_once("not enough space to ")?;
        let (_, rest) = rest.split_once(": ")?;
        let (path, rest) = rest.split_once(" needs about ")?;
        let (need, rest) = rest.split_once("MB free, has ")?;
        let free: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some(NoSpace {
            path: path.to_string(),
            need_mb: need.parse().ok()?,
            free_mb: free.parse().ok()?,
            using: Vec::new(),
        })
    }

    /// [`NoSpace::find`], then what is using the disk. For the records an
    /// update writes as root, which can read every folder it measures.
    pub fn find_and_measure(error: &str) -> Option<NoSpace> {
        let mut found = Self::find(error)?;
        found.using = space_users(Path::new(&found.path), &slots::SlotLayout::system());
        Some(found)
    }
}

/// Folders smaller than this are left out of [`space_users`]: clearing them
/// would not make room for a release.
const SPACE_USER_MIN_MB: u64 = 50;

/// The usual space users on the disk that holds `full`, largest first, at
/// most three: release folders other than the running one, Postgres logs,
/// the system journal, the package cache and leftover downloads.
///
/// Only these, because they are what fills a server's system disk, and
/// measuring the whole disk would take minutes on the path that reports the
/// failure. A folder on another disk is skipped, since clearing it frees
/// nothing here.
fn space_users(full: &Path, layout: &slots::SlotLayout) -> Vec<SpaceUser> {
    let Some(disk) = device_of(full) else { return Vec::new() };
    let current = layout.current_slot().and_then(|p| fs::canonicalize(p).ok());
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(layout.releases_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if fs::canonicalize(&path).ok() != current {
                candidates.push((path, "an older release".into()));
            }
        }
    }
    candidates.push((PathBuf::from("/var/log/postgresql"), "Postgres logs".into()));
    candidates.push((PathBuf::from("/var/log/journal"), "the system journal".into()));
    candidates.push((PathBuf::from("/var/cache/apt"), "the package cache".into()));
    candidates.push((layout.staging_dir(), "unfinished update downloads".into()));

    let mut users: Vec<SpaceUser> = candidates
        .into_iter()
        .filter(|(path, _)| device_of(path) == Some(disk))
        .map(|(path, what)| SpaceUser { mb: used_bytes(&path, disk) / 1_048_576, path: path.display().to_string(), what })
        .filter(|u| u.mb >= SPACE_USER_MIN_MB)
        .collect();
    users.sort_by(|a, b| b.mb.cmp(&a.mb));
    users.truncate(3);
    users
}

/// The disk `path` is on, from its nearest existing ancestor, since a
/// refused download names a folder that may not exist yet.
fn device_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    path.ancestors().find_map(|p| fs::metadata(p).ok()).map(|m| m.dev())
}

/// The space a folder takes on `disk`, counted in allocated blocks. Links are
/// not followed and other disks mounted inside are not counted.
fn used_bytes(root: &Path, disk: u64) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(meta) = fs::symlink_metadata(&dir) else { continue };
        if meta.dev() != disk {
            continue;
        }
        total = total.saturating_add(meta.blocks().saturating_mul(512));
        if meta.is_dir() {
            if let Ok(entries) = fs::read_dir(&dir) {
                stack.extend(entries.flatten().map(|e| e.path()));
            }
        }
    }
    total
}

/// How far a release tarball inflates when unpacked, as a multiple of the
/// compressed asset.
///
/// Measured on a real box rather than guessed: the aarch64 `edge` tarball is
/// 120MB and unpacks to 360MB, so 3.0×. (`skills-bin` is two thirds of it —
/// 236MB — which is why the ratio is higher than "mostly already-compressed
/// binaries" would suggest.)
const UNPACK_INFLATION: u64 = 3;

/// Space the SCRATCH directory needs: the tarball and its unpacked tree live
/// there at the same time, so it is the download plus everything the download
/// becomes.
///
/// This was `UNPACK_INFLATION` alone, which was simply wrong — it budgeted for
/// the unpacked tree and forgot the ~120MB archive sitting beside it. A box
/// with 400MB free passed the check and then had 40MB left, which is the exact
/// outcome the guard exists to prevent.
const SCRATCH_HEADROOM: u64 = UNPACK_INFLATION + 1;

/// Space the SLOTS directory needs: one copy of the unpacked tree. The tarball
/// never goes here, so this is genuinely smaller than the scratch requirement —
/// and they are frequently different filesystems, which is why they are
/// budgeted apart rather than with one number that has to be wrong somewhere.
const SLOT_HEADROOM: u64 = UNPACK_INFLATION;

#[cfg(test)]
mod tests {
    use super::*;

    /// A release archive's skills are found under `skills/` and
    /// `skills-bin/`.
    #[test]
    fn the_skills_are_found_in_the_archive() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("skills")).unwrap();
        fs::create_dir_all(d.path().join("skills-bin")).unwrap();
        assert_eq!(first_dir_named(d.path(), SKILLS_DIRS), Some(d.path().join("skills")));
        assert_eq!(first_dir_named(d.path(), SKILLS_BIN_DIRS), Some(d.path().join("skills-bin")));
        assert_eq!(first_dir_named(tempfile::tempdir().unwrap().path(), SKILLS_DIRS), None);
    }

    #[test]
    fn a_failed_unit_is_read_from_systemds_journal_entry() {
        let export = "__CURSOR=s=1\nMESSAGE_ID=d9b373ed55a64feb8242e02dbe79a49c\n\
                      MESSAGE=virtues-update.service: Failed with result 'exit-code'.\n\
                      UNIT=virtues-update.service\nUNIT_RESULT=exit-code\n\n";
        assert_eq!(unit_result_from_export(export).as_deref(), Some("exit-code"));
        assert_eq!(unit_result_from_export(""), None);
    }

    #[test]
    fn a_unit_counts_as_running_until_systemd_has_finished_with_it() {
        for state in ["active", "activating", "deactivating", "reloading", "refreshing"] {
            assert!(unit_state_running(state), "{state}");
        }
        for state in ["inactive", "failed", "unknown", ""] {
            assert!(!unit_state_running(state), "{state}");
        }
    }

    #[test]
    fn github_pause_reads_the_primary_rate_limit() {
        let now = 1_000_000;
        // Limit spent, reset in ten minutes.
        assert_eq!(
            github_pause(403, Some("0"), Some("1000600"), None, now),
            Some(Duration::from_secs(600))
        );
        // A reset already past still waits the floor, never zero.
        assert_eq!(github_pause(403, Some("0"), Some("999000"), None, now), Some(GITHUB_PAUSE_MIN));
        // A reset days away is capped.
        assert_eq!(github_pause(403, Some("0"), Some("9000000"), None, now), Some(GITHUB_PAUSE_MAX));
    }

    #[test]
    fn github_pause_reads_retry_after() {
        assert_eq!(
            github_pause(429, None, None, Some("120"), 0),
            Some(Duration::from_secs(120))
        );
    }

    /// An invented index in the website's shape: a box prerelease, a stable
    /// box release, a Mac app release and the model bucket, newest first.
    fn index_fixture() -> serde_json::Value {
        let dl = |tag: &str, name: &str| {
            serde_json::json!({
                "name": name,
                "size": 1,
                "digest": "sha256:00",
                "browser_download_url": format!("https://github.com/virtues-os/virtues/releases/download/{tag}/{name}"),
            })
        };
        serde_json::json!({
            "schema": 1,
            "repo": "virtues-os/virtues",
            "fetched_at": "2030-01-05T00:00:00Z",
            "releases": [
                { "tag_name": "v0.3.0-staging.2", "draft": false, "prerelease": true,
                  "published_at": "2030-01-04T00:00:00Z", "html_url": "https://github.com/virtues-os/virtues/releases/tag/v0.3.0-staging.2",
                  "commit_sha": "1111111111111111111111111111111111111111",
                  "assets": [dl("v0.3.0-staging.2", "virtues-v0.3.0-staging.2-x86_64-linux.tar.gz")] },
                { "tag_name": "mac-v0.3.0", "draft": false, "prerelease": false,
                  "published_at": "2030-01-03T00:00:00Z", "html_url": "https://github.com/virtues-os/virtues/releases/tag/mac-v0.3.0",
                  "commit_sha": "2222222222222222222222222222222222222222",
                  "assets": [dl("mac-v0.3.0", "virtues-mac-v0.3.0-x86_64-linux.tar.gz")] },
                { "tag_name": "v0.2.0", "draft": false, "prerelease": false,
                  "published_at": "2030-01-02T00:00:00Z", "html_url": "https://github.com/virtues-os/virtues/releases/tag/v0.2.0",
                  "commit_sha": "abcdef0123456789abcdef0123456789abcdef01",
                  "assets": [dl("v0.2.0", "virtues-v0.2.0-x86_64-linux.tar.gz"), dl("v0.2.0", "virtues-v0.2.0-x86_64-linux.tar.gz.sha256")] },
                { "tag_name": "models-1", "draft": false, "prerelease": true,
                  "published_at": "2029-06-01T00:00:00Z", "html_url": "https://github.com/virtues-os/virtues/releases/tag/models-1",
                  "commit_sha": "3333333333333333333333333333333333333333",
                  "assets": [dl("models-1", "model.gguf")] },
            ],
        })
    }

    fn index_bytes(v: &serde_json::Value) -> Vec<u8> {
        serde_json::to_vec(v).unwrap()
    }

    #[test]
    fn the_release_index_is_read_like_githubs_list() {
        let rels = release_index_from_response(200, &index_bytes(&index_fixture())).expect("index parses");
        assert_eq!(rels.len(), 4);
        let linux = |t: &str| format!("virtues-{t}-x86_64-linux.tar.gz");
        assert_eq!(newest_box_tag(&rels, false, linux).as_deref(), Some("v0.2.0"));
        assert_eq!(newest_box_tag(&rels, true, linux).as_deref(), Some("v0.3.0-staging.2"));
        let mac = |t: &str| format!("virtues-{t}-aarch64-darwin.tar.gz");
        assert_eq!(newest_box_tag(&rels, false, mac), None);
    }

    #[test]
    fn a_tags_commit_comes_from_the_index() {
        let rels = release_index_from_response(200, &index_bytes(&index_fixture())).unwrap();
        assert_eq!(
            index_commit_sha(&rels, "v0.2.0").as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef01")
        );
        // A tag the index doesn't list goes to GitHub's git refs.
        assert_eq!(index_commit_sha(&rels, "v9.9.9"), None);

        // A missing or malformed commit_sha is treated as absent, not trusted.
        let mut idx = index_fixture();
        idx["releases"][2]["commit_sha"] = serde_json::json!("abcdef0");
        idx["releases"][0]["commit_sha"] = serde_json::Value::Null;
        let rels = release_index_from_response(200, &index_bytes(&idx)).unwrap();
        assert_eq!(index_commit_sha(&rels, "v0.2.0"), None);
        assert_eq!(index_commit_sha(&rels, "v0.3.0-staging.2"), None);
        idx["releases"][2]["commit_sha"] = serde_json::json!("zzzzzz0123456789abcdef0123456789abcdef01");
        let rels = release_index_from_response(200, &index_bytes(&idx)).unwrap();
        assert_eq!(index_commit_sha(&rels, "v0.2.0"), None);
    }

    #[test]
    fn an_unusable_index_sends_the_lookup_to_github() {
        let good = index_bytes(&index_fixture());
        // The site's 503 and any other non-200 status.
        assert!(release_index_from_response(503, br#"{"error":"github unreachable"}"#).is_err());
        assert!(release_index_from_response(404, &good).is_err());
        // A body that isn't JSON, such as a proxy's HTML error page.
        assert!(release_index_from_response(200, b"<html>bad gateway</html>").is_err());
        assert!(release_index_from_response(200, b"").is_err());

        let with = |f: &dyn Fn(&mut serde_json::Value)| {
            let mut v = index_fixture();
            f(&mut v);
            release_index_from_response(200, &index_bytes(&v))
        };
        // Another schema, or none.
        assert!(with(&|v| v["schema"] = serde_json::json!(2)).is_err());
        assert!(with(&|v| v["schema"] = serde_json::json!("1")).is_err());
        assert!(with(&|v| { v.as_object_mut().unwrap().remove("schema"); }).is_err());
        // An index for another repo.
        assert!(with(&|v| v["repo"] = serde_json::json!("someone/else")).is_err());
        // No release list, or a release without a tag.
        assert!(with(&|v| v["releases"] = serde_json::json!({})).is_err());
        assert!(with(&|v| { v["releases"][1].as_object_mut().unwrap().remove("tag_name"); }).is_err());
        // An empty list is a usable answer: no releases yet.
        assert_eq!(with(&|v| v["releases"] = serde_json::json!([])).unwrap().len(), 0);
    }

    #[test]
    fn an_index_with_an_asset_from_elsewhere_is_refused() {
        for url in [
            "https://example.com/virtues-v0.2.0-x86_64-linux.tar.gz",
            "https://github.com/someone/virtues/releases/download/v0.2.0/virtues-v0.2.0-x86_64-linux.tar.gz",
            "http://github.com/virtues-os/virtues/releases/download/v0.2.0/virtues-v0.2.0-x86_64-linux.tar.gz",
            "https://github.com.example.com/virtues-os/virtues/releases/download/v0.2.0/x.tar.gz",
            "https://objects.githubusercontent.com/virtues-v0.2.0-x86_64-linux.tar.gz",
            "",
        ] {
            let mut v = index_fixture();
            v["releases"][2]["assets"][0]["browser_download_url"] = serde_json::json!(url);
            assert!(release_index_from_response(200, &index_bytes(&v)).is_err(), "{url:?} must be refused");
        }
        // An asset with no URL at all is refused too.
        let mut v = index_fixture();
        v["releases"][2]["assets"][0].as_object_mut().unwrap().remove("browser_download_url");
        assert!(release_index_from_response(200, &index_bytes(&v)).is_err());
    }

    #[test]
    fn github_pause_ignores_other_refusals() {
        // A 403 with requests left is a permissions refusal, not the limit.
        assert_eq!(github_pause(403, Some("12"), Some("1000600"), None, 1_000_000), None);
        assert_eq!(github_pause(403, None, None, None, 0), None);
        assert_eq!(github_pause(404, Some("0"), Some("1000600"), None, 1_000_000), None);
        assert_eq!(github_pause(200, Some("0"), Some("1000600"), None, 1_000_000), None);
    }

    #[test]
    fn only_skips_the_already_current_short_circuit() {
        assert!(equality_short_circuits(false, &None));
        assert!(!equality_short_circuits(true, &None));
        assert!(
            !equality_short_circuits(false, &Some("web".into())),
            "--only web must be able to refresh the release the box already runs"
        );
    }

    #[test]
    fn box_tags_are_the_only_releases_an_update_considers() {
        for tag in ["v0.1.0", "v0.1.1-staging.2", "v12.0.3", "edge"] {
            assert!(is_box_tag(tag), "{tag} is a box release");
        }
        for tag in [
            "mac-v1.0.30",
            "mac-latest",
            "mac-edge",
            "win-v1.0.0",
            "win-edge",
            "linux-desktop-v1.0.0",
            "linux-desktop-edge",
            "models-1",
            "v",
            "vnext",
            "edge-2",
        ] {
            assert!(!is_box_tag(tag), "{tag} is not a box release");
        }
    }

    /// GitHub listed `.9` ahead of `.10`; the later publish time decides.
    #[test]
    fn the_newest_release_is_the_one_published_last_whatever_the_list_order() {
        let linux = |tag: &str| format!("virtues-{tag}-x86_64-linux.tar.gz");
        let assets = |tag: &str| serde_json::json!([{ "name": linux(tag) }, { "name": format!("{}.sha256", linux(tag)) }]);
        let rels = serde_json::json!([
            { "tag_name": "v0.2.0-staging.9", "prerelease": true, "draft": false, "published_at": "2026-11-20T03:31:04Z", "assets": assets("v0.2.0-staging.9") },
            { "tag_name": "v0.2.0-staging.10", "prerelease": true, "draft": false, "published_at": "2026-11-20T18:06:59Z", "assets": assets("v0.2.0-staging.10") },
            { "tag_name": "v0.2.0-staging.11", "prerelease": true, "draft": true, "published_at": null, "assets": assets("v0.2.0-staging.11") },
            { "tag_name": "mac-v9.9.9", "prerelease": true, "draft": false, "published_at": "2026-11-21T00:00:00Z", "assets": [] },
            { "tag_name": "v0.1.1", "prerelease": false, "draft": false, "published_at": "2026-10-01T00:00:00Z", "assets": assets("v0.1.1") },
            { "tag_name": "v0.1.0", "prerelease": false, "draft": false, "published_at": "2026-09-01T00:00:00Z", "assets": assets("v0.1.0") },
        ]);
        let rels = rels.as_array().unwrap();
        assert_eq!(newest_box_tag(rels, true, linux).as_deref(), Some("v0.2.0-staging.10"));
        assert_eq!(newest_box_tag(rels, false, linux).as_deref(), Some("v0.1.1"));
        assert_eq!(newest_box_tag(&[], true, linux), None);
    }

    /// A release that shipped without this machine's tarball is passed over
    /// for the newest one that has it.
    #[test]
    fn a_release_without_this_machines_tarball_is_not_the_newest() {
        let linux = |tag: &str| format!("virtues-{tag}-x86_64-linux.tar.gz");
        let mac = |tag: &str| format!("virtues-{tag}-aarch64-darwin.tar.gz");
        let rels = serde_json::json!([
            { "tag_name": "v0.3.0", "prerelease": false, "draft": false, "published_at": "2026-12-02T00:00:00Z",
              "assets": [{ "name": linux("v0.3.0") }] },
            { "tag_name": "v0.2.0", "prerelease": false, "draft": false, "published_at": "2026-12-01T00:00:00Z",
              "assets": [{ "name": linux("v0.2.0") }, { "name": mac("v0.2.0") }] },
            { "tag_name": "v0.1.0", "prerelease": false, "draft": false, "published_at": "2026-11-01T00:00:00Z" },
        ]);
        let rels = rels.as_array().unwrap();
        assert_eq!(newest_box_tag(rels, false, linux).as_deref(), Some("v0.3.0"));
        assert_eq!(newest_box_tag(rels, false, mac).as_deref(), Some("v0.2.0"));
        assert_eq!(newest_box_tag(rels, true, mac), None);
    }

    #[test]
    fn find_dir_named_looks_only_at_the_top_level() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("skills/web")).unwrap();
        assert!(
            find_dir_named(d.path(), "web").is_err(),
            "a nested web/ is not the release's web component"
        );
        fs::create_dir_all(d.path().join("web")).unwrap();
        assert_eq!(find_dir_named(d.path(), "web").unwrap(), d.path().join("web"));
    }

    fn slot_with_version(name: &str, version: Option<&str>) -> PathBuf {
        let d = std::env::temp_dir().join(format!("stale-prepared-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        if let Some(v) = version {
            fs::write(d.join("BUILD.json"), format!(r#"{{"version":"{v}","sha":"cf71b22"}}"#)).unwrap();
        }
        d
    }

    /// The case found on a bench box: v0.1.9 staged by the nightly, then the
    /// box moved to a staging build by hand. That release can never activate.
    #[test]
    fn a_prepared_release_older_than_the_running_one_is_stale() {
        let s = slot_with_version("older", Some("v0.1.9"));
        assert!(stale_prepared(&s, "v0.1.10-staging.86"));
        assert!(stale_prepared(&s, "v0.1.10-staging.86+136.gebfb6879"), "dev builds carry build metadata");
        assert!(stale_prepared(&s, "v0.1.9"), "the same release is not an update either");
    }

    #[test]
    fn a_prepared_release_newer_than_the_running_one_is_kept() {
        let s = slot_with_version("newer", Some("v0.1.10-staging.88"));
        assert!(!stale_prepared(&s, "v0.1.10-staging.86"));
        assert!(!stale_prepared(&s, "v0.1.9"));
        let stable = slot_with_version("stable", Some("v0.1.10"));
        assert!(!stale_prepared(&stable, "v0.1.10-staging.88"), "a stable release outranks its prereleases");
    }

    /// Unreadable means unknown, and unknown keeps the pointer: dropping it
    /// wrongly discards a download, keeping it wrongly is the old behavior.
    #[test]
    fn anything_unreadable_is_not_stale() {
        let none = slot_with_version("no-manifest", None);
        assert!(!stale_prepared(&none, "v0.1.10"));
        let junk = slot_with_version("junk-version", Some("not-a-version"));
        assert!(!stale_prepared(&junk, "v0.1.10"));
        let s = slot_with_version("dev-running", Some("v0.1.9"));
        assert!(!stale_prepared(&s, "0.1.0-dirty-unparseable+"), "an unparseable running version");
    }

    /// The scratch directory holds the tarball AND its unpacked tree at once,
    /// so its budget must exceed the slots budget by exactly one tarball.
    /// Getting this wrong is silent: the check passes and the disk fills.
    #[test]
    fn scratch_budget_covers_the_archive_as_well_as_what_it_unpacks_to() {
        // The real aarch64 edge tarball, and what it actually unpacks to.
        const TARBALL_MB: u64 = 120;
        const UNPACKED_MB: u64 = 360;

        assert_eq!(
            UNPACKED_MB,
            TARBALL_MB * UNPACK_INFLATION,
            "measured inflation drifted from the constant"
        );
        assert!(
            TARBALL_MB * SCRATCH_HEADROOM >= TARBALL_MB + UNPACKED_MB,
            "scratch budget must hold the archive plus the unpacked tree"
        );
        assert!(
            TARBALL_MB * SLOT_HEADROOM >= UNPACKED_MB,
            "slot budget must hold the unpacked tree"
        );
        assert!(
            SCRATCH_HEADROOM > SLOT_HEADROOM,
            "scratch needs strictly more than slots — it also holds the archive"
        );
    }

    /// The refusal branch, which no real box has exercised: every machine this
    /// has run on had tens of gigabytes free. An unmeasurable filesystem is
    /// allowed through on purpose — blocking a legitimate update because
    /// `statvfs` didn't answer would be worse than the failure being guarded.
    #[test]
    fn ensure_space_refuses_only_when_it_can_measure_a_shortfall() {
        let dir = std::env::temp_dir();
        let free = free_bytes(&dir);

        // Never satisfiable on any real disk.
        let absurd = u64::MAX / 2;
        match free {
            Some(_) => {
                let err = ensure_space(&dir, absurd, "do the thing")
                    .expect_err("a request for 8EB must be refused");
                let msg = err.to_string();
                // The message has to name the path and both numbers, or it
                // sends someone to the box to work out which disk is full.
                assert!(msg.contains("do the thing"), "names the operation: {msg}");
                assert!(msg.contains(&dir.display().to_string()), "names the path: {msg}");
                assert!(msg.contains("MB free"), "reports what is actually free: {msg}");
            }
            // Non-Linux: free_bytes is a stub, so everything passes.
            None => assert!(ensure_space(&dir, absurd, "do the thing").is_ok()),
        }

        // Zero need always passes, measurable or not.
        assert!(ensure_space(&dir, 0, "do nothing").is_ok());
    }

    /// Settings reads the shortfall back out of the refusal, even after the
    /// nightly pass has wrapped it in its own words.
    #[test]
    fn a_space_refusal_reads_back_its_folder_and_sizes() {
        let msg = no_space_message(
            Path::new("/usr/local/share/virtues/staging/update-1"),
            952 * 1_048_576,
            31 * 1_048_576,
            "download and unpack this release",
        );
        let want = NoSpace {
            path: "/usr/local/share/virtues/staging/update-1".into(),
            need_mb: 952,
            free_mb: 31,
            using: Vec::new(),
        };
        assert_eq!(NoSpace::find(&msg), Some(want.clone()));
        assert_eq!(NoSpace::find(&format!("couldn't download the update: {msg}")), Some(want));
        assert_eq!(NoSpace::find("the download failed: connection reset"), None);
    }

    /// The folders named are the large ones on the full disk, largest first,
    /// and the running release is never among them.
    #[test]
    fn space_users_name_the_large_folders_but_not_the_running_release() {
        let base = std::env::temp_dir().join(format!("virtues-space-users-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let layout = slots::SlotLayout::new(&base);
        let write = |dir: &Path, mb: usize| {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("blob"), vec![1u8; mb * 1_048_576]).unwrap();
        };
        let running = layout.slot_dir("v0.2.0-staging.30-0000000");
        write(&running, 120);
        write(&layout.slot_dir("v0.2.0-staging.19-0000000"), 90);
        write(&layout.slot_dir("v0.2.0-staging.12-0000000"), 60);
        write(&layout.staging_dir().join("update-1"), 10);
        std::os::unix::fs::symlink(&running, layout.current_link()).unwrap();

        let users = space_users(&layout.staging_dir().join("update-2"), &layout);
        let _ = fs::remove_dir_all(&base);

        let named: Vec<(&str, u64)> = users
            .iter()
            .map(|u| (u.path.rsplit('/').next().unwrap(), u.mb))
            .filter(|(name, _)| name.starts_with("v0.2.0"))
            .collect();
        assert_eq!(named.len(), 2, "{users:?}");
        assert!(named[0].0.contains("staging.19") && named[0].1 >= 90, "{users:?}");
        assert!(named[1].0.contains("staging.12"), "{users:?}");
        assert!(users.iter().all(|u| !u.path.contains("staging.30")), "{users:?}");
        assert!(users.iter().all(|u| !u.path.ends_with("staging")), "small folders are left out: {users:?}");
        assert!(users.windows(2).all(|w| w[0].mb >= w[1].mb));
    }

    /// `sha_eq` gates every download decision: it decides whether a box is
    /// already on a release, and whether a staged one still matches. A false
    /// negative costs ~120MB on every scheduled pass, silently and forever.
    #[test]
    fn sha_eq_matches_across_abbreviations() {
        let full = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        assert!(sha_eq(full, full));
        assert!(sha_eq(full, "a1b2c3d"), "40-char vs git's 7-char abbreviation");
        assert!(sha_eq("a1b2c3d", full), "argument order is irrelevant");
        assert!(sha_eq(full, "A1B2C3D"), "hex case is not identity");

        assert!(!sha_eq(full, "a1b2c3e4e5f60718293a4b5c6d7e8f9012345678"));
        assert!(!sha_eq(full, "b1b2c3d"));
    }

    /// Too short to be a commit id is not the same as "matches everything" —
    /// an empty or truncated value must never read as a match, or a box with a
    /// malformed manifest would conclude it is up to date with anything.
    #[test]
    fn sha_eq_refuses_below_gits_abbreviation_floor() {
        let full = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        assert!(!sha_eq(full, ""));
        assert!(!sha_eq("", ""));
        assert!(!sha_eq(full, "a1b2c3"), "six chars is below the floor");
        assert!(sha_eq(full, "a1b2c3d"), "seven is exactly the floor");
    }

    /// A binary that cannot say what commit it is must report "not current"
    /// rather than guessing. Claiming up-to-date on unknown provenance is how a
    /// box quietly stops updating.
    #[test]
    fn unknown_provenance_never_reads_as_current() {
        // Whatever this build stamped, an empty candidate is never a match.
        assert!(!is_running_commit(""));
        if running_commit().is_none() {
            assert!(!is_running_commit("a1b2c3d4e5f60718293a4b5c6d7e8f9012345678"));
        }
    }

    /// A folder or file this updater has no name for still goes into the
    /// slot, so a release can rename or add one (VIR-444).
    #[test]
    fn a_slot_carries_what_the_updater_has_no_name_for() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("extracted");
        fs::create_dir_all(src.join("tools-next/sub")).unwrap();
        fs::create_dir_all(src.join("skills")).unwrap();
        fs::write(src.join("virtues"), b"bin").unwrap();
        fs::write(src.join("tools-next/sub/prog"), b"prog").unwrap();
        fs::write(src.join("NOTICE"), b"n").unwrap();
        let slot = dir.path().join("slot");
        let none = None;
        stage_slot(&slot, &src.join("virtues"), &none, &none, &Some(src.join("skills")), &none, &none, &none).unwrap();
        stage_rest(&src, &slot).unwrap();
        assert_eq!(fs::read(slot.join("tools-next/sub/prog")).unwrap(), b"prog");
        assert_eq!(fs::read(slot.join("NOTICE")).unwrap(), b"n");
        assert_eq!(fs::read(slot.join("virtues")).unwrap(), b"bin");
        assert!(slot.join("skills").is_dir());
    }

    /// A Mac release's libpdfium goes into the slot, where the routing link
    /// `<prefix>/lib/virtues/libpdfium.dylib -> current/libpdfium.dylib`
    /// expects it after the flip. A Linux tarball has none, and the slot
    /// gets none.
    #[test]
    fn a_slot_carries_libpdfium_when_the_release_does() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("extracted");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("virtues"), b"bin").unwrap();
        fs::write(src.join(PDFIUM_DYLIB), b"dylib").unwrap();
        let layout = slots::SlotLayout::new(dir.path().join("share"));
        let slot = layout.slot_dir("v0.2.0-abc1234");
        let none = None;
        stage_slot(&slot, &src.join("virtues"), &none, &none, &none, &none, &none, &Some(src.join(PDFIUM_DYLIB)))
            .unwrap();
        assert_eq!(fs::read(slot.join(PDFIUM_DYLIB)).unwrap(), b"dylib");

        layout.flip(&slot).unwrap();
        let link = dir.path().join("lib/virtues").join(PDFIUM_DYLIB);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(layout.current_link().join(PDFIUM_DYLIB), &link).unwrap();
        let next = layout.slot_dir("v0.2.1-def5678");
        stage_slot(&next, &src.join("virtues"), &none, &none, &none, &none, &none, &Some(src.join(PDFIUM_DYLIB)))
            .unwrap();
        layout.flip(&next).unwrap();
        assert_eq!(fs::read(&link).unwrap(), b"dylib", "the link resolves after the flip");

        let linux = layout.slot_dir("v0.2.2-0123456");
        stage_slot(&linux, &src.join("virtues"), &none, &none, &none, &none, &none, &none).unwrap();
        assert!(!linux.join(PDFIUM_DYLIB).exists());
    }

    /// Stages live in a folder only this user can open, and a link or a
    /// folder someone else could open is refused or closed.
    #[test]
    fn the_staging_folder_is_private_and_never_a_link() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        private_dir(&staging).unwrap();
        assert_eq!(fs::metadata(&staging).unwrap().mode() & 0o777, 0o700);

        fs::set_permissions(&staging, fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&staging).unwrap();
        assert_eq!(fs::metadata(&staging).unwrap().mode() & 0o777, 0o700, "opened up, then closed again");

        let elsewhere = dir.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let linked = dir.path().join("linked");
        std::os::unix::fs::symlink(&elsewhere, &linked).unwrap();
        assert!(private_dir(&linked).is_err());
    }

    #[test]
    fn a_checksum_must_match_exactly() {
        assert!(check_sha("ab12", "ab12").is_ok());
        assert!(check_sha("ab12", "ab13").is_err());
    }

    #[test]
    fn a_terminal_shell_sits_in_the_service_cgroup() {
        assert!(in_unit_cgroup("0::/system.slice/virtues.service\n", "virtues.service"));
        // A cgroup v1 hybrid names the unit on its systemd line.
        assert!(in_unit_cgroup(
            "12:cpuset:/\n1:name=systemd:/system.slice/virtues.service\n0::/\n",
            "virtues.service"
        ));
    }

    #[test]
    fn other_cgroups_are_not_the_service() {
        assert!(!in_unit_cgroup("0::/user.slice/user-1000.slice/session-3.scope\n", "virtues.service"));
        // The re-launched copy itself. Matching here would re-launch forever.
        assert!(!in_unit_cgroup("0::/system.slice/virtues-update.service\n", "virtues.service"));
        assert!(!in_unit_cgroup("", "virtues.service"));
    }
}

/// Pre-update dumps live beside `virtues backup`'s output: an operator hunting
/// for "the thing that can undo this" should find both in one directory.
fn pre_update_dir() -> PathBuf {
    crate::cli::backup::default_dir()
}

/// Floor for the free-space guard when the database size cannot be measured.
/// Filling the disk and *then* failing a migration is strictly worse than not
/// updating, so an unmeasurable box gets a conservative fixed requirement.
const PRE_UPDATE_MIN_FREE: u64 = 2 * 1024 * 1024 * 1024;

/// Dump the database before migrations run, and return the dump's path.
///
/// `virtues rollback` re-flips `current` and restarts. It does not touch the
/// schema, because migrations only ever roll forward — `database::run_migrations`
/// sets `ignore_missing`, and an older binary is expected to boot against a newer
/// schema. So a migration that destroys data leaves rollback restoring *code onto
/// damaged data*, which is the one failure the slot system cannot cover on its own.
/// This closes it.
///
/// It is the data half of a release slot, not a backup: no encryption (the box
/// already holds the key, and this never leaves it), no manifest, no lake, and it
/// is pruned in lockstep with the slots it corresponds to.
///
/// Runs as `virtues`, not root. `update` requires root and is deliberately
/// absent from main.rs's `DB_COMMANDS` re-exec list, so a pg_dump inheriting this
/// process's identity would authenticate to a peer-auth cluster as `root` and be
/// refused.
fn pre_migration_dump(from: &str, to: &str) -> Result<PathBuf, crate::Error> {
    let dir = pre_update_dir();
    let existed = dir.is_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| crate::Error::Other(format!("creating {}: {e}", dir.display())))?;
    // `update` runs as root, so a directory it creates lands root-owned — but
    // the dump below is written by `pg_dump` running as `virtues` (peer auth
    // requires it), which then cannot write there. Every sibling under the data
    // dir is virtues-owned for the same reason; this one has to match.
    //
    // Also repairs a directory an earlier build left root-owned, which
    // additionally broke `virtues backup`, since that writes here too.
    if !existed || !dir_is_service_owned(&dir) {
        crate::cli::restore::give_to_service_user(&dir);
    }

    let need = database_size_bytes().unwrap_or(PRE_UPDATE_MIN_FREE);
    if let Some(free) = crate::storage::lake::free_bytes_at(&dir) {
        if free < need {
            return Err(crate::Error::Other(format!(
                "refusing to update: the pre-migration dump needs ~{} MB and {} has \
                 {} MB free. Migrations roll forward only, so updating without this \
                 dump means `virtues rollback` could not undo a migration that ate \
                 data. Free some space and run the update again.",
                need / (1024 * 1024),
                dir.display(),
                free / (1024 * 1024),
            )));
        }
    }

    let dest = dir.join(format!(
        "pre-update-{}-{}.dump",
        sanitize_tag(from),
        sanitize_tag(to)
    ));
    ui::step("preflight: dumping database before migration…");
    let status = Command::new("sudo")
        .args(["-u", crate::install_manifest::service_user()])
        .arg(crate::database::cluster::get().tool("pg_dump"))
        .args(crate::database::cluster::get().local_args())
        .args(["--format=custom", "--no-owner", "--no-acl", "-f"])
        .arg(&dest)
        .status()
        .map_err(|e| crate::Error::Other(format!("invoking pg_dump: {e}")))?;
    if !status.success() {
        let _ = fs::remove_file(&dest);
        return Err(crate::Error::Other(format!(
            "pre-migration pg_dump exited {status}; box untouched"
        )));
    }
    let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    ui::ok(&format!(
        "dumped {} ({:.1} MB)",
        dest.display(),
        size as f64 / (1024.0 * 1024.0)
    ));
    prune_pre_update_dumps(slots::KEEP_SLOTS);
    Ok(dest)
}

/// Is the directory already owned by the service user? Avoids shelling out to
/// `chown` on every update once it is correct.
fn dir_is_service_owned(dir: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let Ok(meta) = fs::metadata(dir) else {
            return false;
        };
        let uid = Command::new("id")
            .args(["-u", crate::install_manifest::service_user()])
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok());
        return uid.is_some_and(|u| meta.uid() == u);
    }
    #[cfg(not(unix))]
    true
}

/// Database size, as `virtues`, for the free-space guard. `None` when it cannot
/// be measured — the caller falls back to a fixed floor rather than skipping the
/// check.
fn database_size_bytes() -> Option<u64> {
    let out = Command::new("sudo")
        .args(["-u", crate::install_manifest::service_user()])
        .arg(crate::database::cluster::get().tool("psql"))
        .args(crate::database::cluster::get().local_args())
        .args(["-tAc", "SELECT pg_database_size(current_database())"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Tags become filenames; keep them to characters that survive that.
fn sanitize_tag(tag: &str) -> String {
    tag.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect()
}

/// Keep the same number of dumps as release slots. They are two halves of one
/// thing: a slot you can flip back to, and the data that slot expects.
/// A copy taken before an update, by name. Releases from before the rename
/// called them `pre-upgrade-*.dump`, and those are pruned and found too.
fn is_pre_update_dump(name: &str) -> bool {
    (name.starts_with("pre-update-") || name.starts_with("pre-upgrade-")) && name.ends_with(".dump")
}

fn prune_pre_update_dumps(keep: usize) {
    prune_dumps_in(&pre_update_dir(), keep)
}

/// Split from `prune_pre_update_dumps` so it can be tested against a scratch
/// directory. This function deletes files, and it does so in the directory that
/// also holds `virtues backup` output — the prefix/suffix filter is the only
/// thing standing between a prune and someone's actual backup.
fn prune_dumps_in(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut dumps: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_pre_update_dump)
        })
        .filter_map(|p| {
            let t = fs::metadata(&p).and_then(|m| m.modified()).ok()?;
            Some((t, p))
        })
        .collect();
    dumps.sort_by(|a, b| b.0.cmp(&a.0)); // newest first
    for (_, path) in dumps.into_iter().skip(keep) {
        let _ = fs::remove_file(path);
    }
}

/// The newest pre-update dump, if any. `rollback` surfaces it: restoring the
/// binary while leaving a bad migration in place is exactly the case where the
/// operator needs to know this file exists.
fn newest_pre_update_dump() -> Option<PathBuf> {
    let entries = fs::read_dir(pre_update_dir()).ok()?;
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_pre_update_dump)
        })
        .filter_map(|p| {
            let t = fs::metadata(&p).and_then(|m| m.modified()).ok()?;
            Some((t, p))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, p)| p)
}

#[cfg(test)]
mod pre_update_dump_tests {
    /// The printed restore names the database exactly once, on either kind
    /// of cluster, since a `pg_restore` without one writes SQL to the screen.
    /// A path with a space stays one word.
    #[test]
    fn the_restore_command_names_a_database_and_quotes_the_dump() {
        let cmd = super::dump_restore_command(std::path::Path::new("/var/lib/my backups/pre-update-a-b.dump"));
        let words = shlex::split(&cmd).expect("the command parses as shell words");
        assert_eq!(words.iter().filter(|w| *w == "-d").count(), 1, "{cmd}");
        assert_eq!(words.last().map(String::as_str), Some("/var/lib/my backups/pre-update-a-b.dump"), "{cmd}");
        assert_eq!(words.first().map(String::as_str), Some("sudo"), "{cmd}");
    }

    use super::*;

    fn touch(dir: &Path, name: &str, age_secs: u64) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, b"x").unwrap();
        let when = std::time::SystemTime::now() - Duration::from_secs(age_secs);
        let f = File::options().write(true).open(&p).unwrap();
        f.set_times(fs::FileTimes::new().set_modified(when)).unwrap();
        p
    }

    #[test]
    fn prune_keeps_the_newest_and_never_eats_a_real_backup() {
        let dir = std::env::temp_dir().join(format!("virtues-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // The two older copies have the name releases before the rename gave
        // them, so a box that updates past the rename still prunes them.
        let newest = touch(&dir, "pre-update-0.1.0-0.4.0.dump", 10);
        let middle = touch(&dir, "pre-upgrade-0.1.0-0.3.0.dump", 100);
        let oldest = touch(&dir, "pre-upgrade-0.1.0-0.2.0.dump", 1000);
        // Shares the directory, and is the one thing that must never be pruned
        // by the update path — it is the user's actual backup.
        let backup = touch(&dir, "virtues-20260725T030000Z.tar.gz", 5000);

        prune_dumps_in(&dir, 2);

        assert!(newest.exists(), "newest dump was pruned");
        assert!(middle.exists(), "second-newest dump was pruned");
        assert!(!oldest.exists(), "oldest dump should have been pruned");
        assert!(
            backup.exists(),
            "prune ate a virtues backup sharing the directory"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_on_a_missing_directory_is_a_no_op() {
        prune_dumps_in(Path::new("/nonexistent/virtues/backups"), 2);
    }

    #[test]
    fn tags_survive_becoming_filenames() {
        assert_eq!(sanitize_tag("v0.1.0-staging.56"), "v0.1.0-staging.56");
        assert_eq!(sanitize_tag("edge"), "edge");
        // Dots are legal in tags and stay; the separators are what matter, and
        // without one the result cannot escape the directory it is joined to.
        let escaped = sanitize_tag("../../etc/passwd");
        assert_eq!(escaped, ".._.._etc_passwd");
        assert!(!escaped.contains('/'), "sanitized tag can still traverse");
    }
}
