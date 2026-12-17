//! System repairs — migration-like updates for the box itself, not the schema.
//!
//! SQL migrations are a **history**: numbered, applied exactly once, recorded,
//! and refused on divergence. That model fits a schema because a schema only
//! changes when a migration changes it. The box's filesystem is not like that —
//! ownership, modes and layout regress under us (a card-flash with an old
//! firstboot, a restored backup, a hand-run `chown`, a well-meaning `cp` as
//! root), so an applied-once ledger would confidently record a repair that is
//! no longer true. Repairs are therefore **convergent invariants**: each one
//! states something that must hold on every healthy box, checks it on every
//! run, and repairs it when it doesn't hold. Running them twice is the same as
//! running them once; running them on an already-correct box changes nothing.
//!
//! WHERE the root context actually is took two releases to get right, so
//! spell it out. During `virtues update`, the orchestrator (the OLD binary,
//! root) spawns the NEW binary as `virtues migrate` — also root, but only for
//! an instant: main.rs's `maybe_reexec_as_service_user` immediately re-execs
//! every DB-touching subcommand, `migrate` included, as the `virtues` user
//! (Postgres peer auth). v0.1.5-staging.72 hooked repairs *after* that
//! demotion, in the Migrate arm of cli/mod.rs — present on every box, root-
//! gated, and silently skipped on all of them. The working hooks are:
//!
//!   1. main.rs, in the re-exec guard, before the drop — the NEW binary's
//!      root instant, which is what heals a box on the update that first
//!      carries a repair;
//!   2. update.rs, after migrate succeeds — the orchestrator's own pass,
//!      which keeps firing on future updates once this release is the old
//!      half;
//!   3. restore.rs, after the backup's database loads and before its key
//!      check, in both `run` and `run_from_volume`. Restore runs as root and
//!      writes the backup's env file, whose key the database logins have to
//!      follow (`db_logins`).
//!
//!   (The Migrate arm's call stays as one more site: inert today because of
//!   the demotion, live again if the re-exec ever stops covering `migrate`.
//!   The server can't ever do this work: `virtues.service` runs as
//!   `User=virtues`, which cannot chown a root-owned directory to itself.)
//!
//! Hook 1 runs for `virtues migrate --check` too, which applies no migration.
//! The installer and first boot run that as root, so a new box gets the
//! repairs before its server first starts, and so does an update's
//! preflight, which runs it under the staged binary.
//!
//! `virtues migrate` is also a documented power-user command that runs
//! un-sudo'd, so everything here is gated on euid 0 and skips quietly without
//! it — a repair that can only half-run without privilege must not half-run.
//!
//! Repairs never fail the migrate that carries them, with one exception. The
//! update flow rolls the whole release back on a non-zero `migrate` exit, and
//! a box that could not be repaired is still a box that updated — no worse
//! than it was, and now running a binary whose boot probe will say loudly what
//! is wrong. The exception is a release that cannot run as it was staged
//! (`Outcome::Refused`, from `release-skills`): a box on it is worse than it
//! was, so `run` returns the reason and hook 1 exits non-zero with it, which
//! the updater of the release being replaced already turns into a refusal
//! (under `migrate --check`) or a rollback (under `migrate`).
//! Firstboot carries the same sweep for boxes cut from new images; this is the
//! vehicle for the fleet that already exists and only ever updates in place.

/// `Err` only when a repair refuses the release this binary is part of
/// (`Outcome::Refused`); the repairs after it don't run. Every other outcome
/// is printed and `Ok`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn run() -> Result<(), String> {
    // Root and a state root, or nothing to do. Keying "on a box" off the data
    // dir existing (not the install manifest) so a half-provisioned box still
    // gets repaired — the manifest is written late in install.
    if unsafe { libc::geteuid() } != 0 {
        return Ok(());
    }
    // A location the env file moved and install.json doesn't confirm: the
    // repairs would act on paths the service user chose.
    if !crate::paths::unconfirmed_locations().is_empty() {
        super::ui::warn(&format!("system repairs skipped. {}", crate::paths::unconfirmed_refusal()));
        return Ok(());
    }
    // A Mac's repairs are for a Mac install. A developer's Mac has no
    // manifest, reads as Linux, and has nothing to repair.
    #[cfg(target_os = "macos")]
    if crate::install_manifest::platform() != crate::install_manifest::Platform::Macos {
        return Ok(());
    }
    let data_dir = crate::paths::data_dir();
    if !data_dir.is_dir() {
        return Ok(());
    }
    for (name, repair) in REPAIRS {
        match repair(&data_dir) {
            Outcome::Refused(why) => return Err(format!("system repair `{name}` refused this release: {why}")),
            Outcome::Converged => {}
            Outcome::Repaired(what) => {
                super::ui::ok(&format!("system repair `{name}`: {what}"));
            }
            Outcome::Failed(why) => {
                // A warning, never an error: see the module doc. The boot-time
                // lake probe (`storage::health_check`) is the surface that
                // keeps shouting if this stays broken.
                //
                // First boot reads stdout for "`db-logins` could not finish"
                // to decide whether to retry (`virtues-firstboot.sh` §3), and
                // the installer forwards each "system repair `" line.
                super::ui::warn(&format!("system repair `{name}` could not finish: {why}"));
            }
        }
    }
    Ok(())
}

/// Other systems compile repairs out entirely; every invariant here is about
/// an installed server's layout.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn run() -> Result<(), String> {
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
enum Outcome {
    /// The invariant already held; say nothing.
    Converged,
    /// Something was wrong and is now fixed — the message says what.
    Repaired(String),
    /// The invariant does not hold and the repair could not make it hold.
    Failed(String),
    /// This binary's own release is missing something it cannot run without,
    /// and the repair could not supply it. The only outcome that fails the
    /// command carrying the repairs (see the module doc).
    Refused(String),
}

/// A Mac's invariants. The installer makes the layout, the console group and
/// the `pg_hba.conf` lines itself (`tools/virtues-installer/src/platform/
/// macos.rs`), so what is left is the skills folders' move to their new
/// names, which an update does without the installer, and the logins, which
/// follow the key.
#[cfg(target_os = "macos")]
const REPAIRS: &[(&str, fn(&std::path::Path) -> Outcome)] =
    &[("release-skills", release_skills), ("skill-folders", skill_folders), ("db-logins", db_logins)];

/// The release this binary came in carries its `skills/` and `skills-bin/`.
///
/// The slot is staged by the updater of the release being replaced, which
/// copies only the folders it knows by name. One from before the rename to
/// skills (v0.1.1, v0.2.0-staging.21 and earlier) looks for `applets/` and
/// `applets-bin/`, finds neither in a newer archive, and stages a slot without
/// any skill program, so every skill that runs one fails while the update
/// says it worked (VIR-444). That updater can't be changed; this binary is
/// the only new code it runs, as `migrate --check` in its preflight and as
/// `migrate` after the flip, and both run while its unpacked archive is still
/// on disk. So the missing folders are copied in from that archive, matched to
/// this slot by the commit in `BUILD.json`.
///
/// Without the archive (a prepared release activated later, whose scratch dir
/// is gone), the release is refused: under `migrate --check` the preflight
/// deletes the slot and leaves the box as it was, and under `migrate` the
/// updater flips back to the release it came from, whose skills still work.
/// The preflight of the same prepared release ran with the archive present,
/// so in practice this is reached only by a slot staged under `--force`.
///
/// Only this binary's own slot: a slot the binary isn't in is either the one
/// running, which is complete or would not have run, or one rollback could
/// flip to, which `skill-folders` renames.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn release_skills(data_dir: &std::path::Path) -> Outcome {
    let share = crate::paths::install_prefix().join("share/virtues");
    let Some(slot) = own_slot(&share.join("releases")) else {
        return Outcome::Converged;
    };
    let roots = [share.join("staging"), data_dir.join("upgrade-staging"), std::path::PathBuf::from("/var/lib/virtues/upgrade-staging")];
    match complete_slot(&slot, &roots, true) {
        Ok(None) => Outcome::Converged,
        Ok(Some(what)) => Outcome::Repaired(what),
        Err(why) => Outcome::Refused(why),
    }
}

/// The release slot the running binary is in, if it is in one under `releases`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn own_slot(releases: &std::path::Path) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let slot = exe.parent()?;
    (slot.parent()? == releases.canonicalize().ok()?).then(|| slot.to_path_buf())
}

/// The folders a release's skills need, each with the name an updater from
/// before the rename gives it (`skill-folders` moves those).
const SKILL_FOLDERS: [(&str, &str); 2] = [("skills", "applets"), ("skills-bin", "applets-bin")];

/// Copy each folder of [`SKILL_FOLDERS`] that `slot` lacks from an unpacked
/// archive under one of `roots` whose `BUILD.json` names the slot's commit.
/// `Ok(None)` when nothing was missing; `Err` when something still is.
///
/// One of the roots, `/var/lib/virtues/upgrade-staging`, is under the state
/// root, where the service user can write. A stage counts only if it and its
/// `extracted` folder are root's and nobody else can write in them, which the
/// updater that made them gives them and the service user can't fake; and
/// the copy takes regular files and folders only, never a link.
/// `require_root` is off in tests, which can't make root's folders.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn complete_slot(slot: &std::path::Path, roots: &[std::path::PathBuf], require_root: bool) -> Result<Option<String>, String> {
    let missing: Vec<&str> =
        SKILL_FOLDERS.iter().filter(|(new, old)| !slot.join(new).is_dir() && !slot.join(old).is_dir()).map(|(new, _)| *new).collect();
    if missing.is_empty() {
        return Ok(None);
    }
    let what = missing.join("/ and ") + "/";
    let Some(sha) = build_sha(&slot.join("BUILD.json")) else {
        return Err(format!("{} has no {what} and no BUILD.json to find its archive by", slot.display()));
    };
    // Root's, and writable by nobody else: not by others, and by its group
    // only when that is root's group too. A folder the archive packed 0775
    // (the build machine's umask decides) unpacks owned by root:root, which
    // is still out of the service user's reach.
    let trusted = |p: &std::path::Path| {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(p).is_ok_and(|m| {
            m.is_dir() && (!require_root || (m.uid() == 0 && m.mode() & 0o002 == 0 && (m.mode() & 0o020 == 0 || m.gid() == 0)))
        })
    };
    let mut seen = std::collections::HashSet::new();
    let archive = roots
        .iter()
        .filter(|r| r.canonicalize().is_ok_and(|c| seen.insert(c)))
        .filter_map(|r| std::fs::read_dir(r).ok())
        .flat_map(|entries| entries.flatten().map(|e| e.path()))
        .filter(|stage| trusted(stage))
        .map(|stage| stage.join("extracted"))
        .find(|extracted| trusted(extracted) && build_sha(&extracted.join("BUILD.json")).as_deref() == Some(sha.as_str()));
    let Some(archive) = archive else {
        return Err(format!(
            "{} has no {what}, which the updater that staged it left out, and its unpacked archive is gone. \
             Update again with `sudo virtues update`, which unpacks the archive again",
            slot.display()
        ));
    };
    let mut done = Vec::new();
    for name in missing {
        let src = archive.join(name);
        if !trusted(&src) {
            return Err(format!("{} has no {name}/, and neither has its archive at {}", slot.display(), archive.display()));
        }
        // Copied beside its place and renamed in, so a copy cut short leaves
        // no half folder for the next run to take as whole.
        let part = slot.join(format!(".{name}.part"));
        let _ = std::fs::remove_dir_all(&part);
        copy_plain(&src, &part).map_err(|e| format!("could not copy {} into {}: {e}", src.display(), slot.display()))?;
        std::fs::rename(&part, slot.join(name)).map_err(|e| format!("could not move {} into place: {e}", part.display()))?;
        done.push(format!("copied {name}/ into {} from {}", slot.display(), archive.display()));
    }
    Ok(Some(done.join("; ")))
}

/// The commit a `BUILD.json` names, if it names one.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn build_sha(path: &std::path::Path) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    v.get("sha")?.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Copy a folder of regular files and folders, keeping each file's mode.
/// Anything else (a link, a socket) stops the copy.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn copy_plain(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let (from, to) = (entry.path(), dst.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_plain(&from, &to)?;
        } else if kind.is_file() {
            std::fs::copy(&from, &to)?;
        } else {
            return Err(std::io::Error::other(format!("{} is neither a file nor a folder", from.display())));
        }
    }
    Ok(())
}

/// The skills folders under their names since the rename to skills, on a
/// server that still has the old ones. The state root's `applets` becomes
/// `skills`; `<prefix>/share/virtues/skills` reaches the release slot's skill
/// files and `<prefix>/libexec/virtues` its programs; the env file names
/// them as `VIRTUES_SKILL_STATE_DIR`, `VIRTUES_SKILLS_DIR` and
/// `VIRTUES_SKILLS_BIN_DIR`; and install.json records the state folder under
/// the new key. No old name, key or link is left. This repair reads the old
/// names only to move them, and nothing else in the server reads them.
///
/// The state folder is the one root already trusts
/// (`cli::storage::settle_for_root` set `VIRTUES_SKILL_STATE_DIR` from
/// install.json or the default), unless install.json still names it under the
/// old key, which wins here. A folder by another name, which someone chose
/// with `virtues storage set-path`, stays where it is and is recorded under
/// the new key.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn skill_folders(data_dir: &std::path::Path) -> Outcome {
    const KEY: &str = "VIRTUES_SKILL_STATE_DIR";
    const OLD_KEY: &str = "VIRTUES_APPLET_STATE_DIR";
    const OLD_ENV_KEYS: &[&str] =
        &["VIRTUES_APPLET_STATE_DIR", "VIRTUES_APPLETS_DIR", "VIRTUES_APPLETS_BIN_DIR", "VIRTUES_ACTIONS_DIR", "VIRTUES_ACTIONS_BIN_DIR"];
    // `migrate --check` runs while the server from before the update is
    // still up (an update's preflight, an update's preparation), and that
    // server may write into the folder while it moves. The update's own
    // `migrate`, with the server stopped, does the move.
    if std::env::args().any(|a| a == "--check") {
        return Outcome::Converged;
    }
    let mut done: Vec<String> = Vec::new();
    let Some(trusted) = std::env::var_os(KEY).filter(|v| !v.is_empty()).map(std::path::PathBuf::from) else {
        // Not an install: `settle_for_root` sets the key wherever there is an
        // env file.
        if !data_dir.join("virtues.env").exists() {
            return Outcome::Converged;
        }
        return Outcome::Failed(format!("root has no trusted location for {KEY}"));
    };

    // install.json: an entry under the old key names the folder, and where
    // it moves to below.
    let manifest = crate::install_manifest::load_trusted(&crate::install_manifest::manifest_path());
    let old_entry = manifest.as_ref().and_then(|m| m.state_paths.get(OLD_KEY).cloned());
    let has_new_entry = manifest.as_ref().is_some_and(|m| m.state_paths.contains_key(KEY));
    // The default folder moves; one someone chose stays where it is, as the
    // installer leaves it (`former_skill_state` there).
    let state = match &old_entry {
        Some(old) if !has_new_entry && *old == data_dir.join("applets") => data_dir.join("skills"),
        Some(old) if !has_new_entry => old.clone(),
        _ => trusted,
    };

    // The folder.
    if state == data_dir.join("skills") {
        match move_to_skills(&data_dir.join("applets")) {
            Ok(Some(what)) => done.push(what),
            Ok(None) => {}
            Err(why) => return Outcome::Failed(why),
        }
    }
    if let Some(m) = &manifest {
        if m.state_paths.get(KEY) != Some(&state) {
            if let Err(e) = crate::install_manifest::record_state_paths(&[(KEY.to_string(), state.clone())]) {
                return Outcome::Failed(format!("could not record {KEY} in install.json: {e}"));
            }
            done.push(format!("recorded {KEY} in install.json"));
        }
        if old_entry.is_some() {
            if let Err(e) = crate::install_manifest::forget_state_paths(&[OLD_KEY]) {
                return Outcome::Failed(format!("could not remove {OLD_KEY} from install.json: {e}"));
            }
        }
    }
    // The rest of this process reads the folder by its new name.
    std::env::set_var(KEY, &state);

    // Run files under the folder's name before the rename: what a run killed
    // by the update's restart left, which can hold a decrypted key. The
    // server sweeps only `skill-env` now, and no run is in flight here.
    let old_runs = data_dir.join("applet-env");
    if old_runs.is_dir() && !old_runs.is_symlink() {
        if let Err(e) = std::fs::remove_dir_all(&old_runs) {
            return Outcome::Failed(format!("could not remove {}: {e}", old_runs.display()));
        }
        done.push(format!("removed {}", old_runs.display()));
    }

    // The shipped skill files and programs, through the release slot.
    let mut unlinked: Vec<String> = Vec::new();
    let prefix = crate::paths::install_prefix();
    let share = prefix.join("share/virtues");
    let current = share.join("current");
    if current.is_dir() {
        // Every slot names its folders `skills` and `skills-bin`, so the links
        // below stay right when `current` flips back to an earlier slot (a
        // failed start, `virtues rollback`). A slot an updater from before
        // this release staged has them as `applets` and `applets-bin`. The
        // slots are root's, so nothing here follows a link someone else made.
        if let Ok(slots) = std::fs::read_dir(share.join("releases")) {
            for slot in slots.flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.is_symlink()) {
                for (old, new) in [("applets", "skills"), ("applets-bin", "skills-bin")] {
                    let (from, to) = (slot.join(old), slot.join(new));
                    if from.is_dir() && !from.is_symlink() && std::fs::symlink_metadata(&to).is_err() {
                        if let Err(e) = std::fs::rename(&from, &to) {
                            return Outcome::Failed(format!("could not move {} to {new}: {e}", from.display()));
                        }
                        done.push(format!("moved {} to {}", from.display(), to.display()));
                    }
                }
            }
        }
        for (link, target) in [
            (share.join("skills"), current.join("skills")),
            (prefix.join("libexec/virtues"), current.join("skills-bin")),
        ] {
            // A link to a folder the release lacks would be reported as a
            // repair while every skill program failed (VIR-444). The rest of
            // the repair still runs; the miss is reported at the end.
            if !target.is_dir() {
                unlinked.push(format!("{} does not exist, so {} was not linked to it", target.display(), link.display()));
                continue;
            }
            match point_link(&link, &target) {
                Ok(true) => done.push(format!("linked {} to {}", link.display(), target.display())),
                Ok(false) => {}
                Err(why) => return Outcome::Failed(why),
            }
        }
        for old in ["applets", "actions"] {
            let link = share.join(old);
            if link.is_symlink() {
                if let Err(e) = std::fs::remove_file(&link) {
                    return Outcome::Failed(format!("could not remove the link {}: {e}", link.display()));
                }
                done.push(format!("removed the link {}", link.display()));
            }
        }
    } else if share.join("applets").is_dir() && !share.join("skills").exists() {
        // A layout without release slots keeps the files in place.
        if let Err(e) = std::fs::rename(share.join("applets"), share.join("skills")) {
            return Outcome::Failed(format!("could not move {} to skills: {e}", share.join("applets").display()));
        }
        done.push(format!("moved {} to {}", share.join("applets").display(), share.join("skills").display()));
    }

    // The env file: the new keys, taking a value someone chose from the old
    // key, and no old key.
    let env_path = data_dir.join("virtues.env");
    let Some(env) = crate::box_env::read(&env_path) else {
        return finish_unlinked(done, unlinked);
    };
    let old_value = |k: &str| env.get(k).filter(|v| !v.is_empty()).cloned();
    let mut set: Vec<(&str, String)> = Vec::new();
    // A folder someone chose in the env file alone, on a server whose
    // install.json names none, stays theirs under the new key. It is not
    // recorded in install.json: the service user can write the env file.
    let chosen_in_env = (old_entry.is_none() && !has_new_entry)
        .then(|| old_value(OLD_KEY))
        .flatten()
        .filter(|v| std::path::Path::new(v) != data_dir.join("applets"));
    let state_value = chosen_in_env.unwrap_or_else(|| state.display().to_string());
    if env.get(KEY) != Some(&state_value) {
        set.push((KEY, state_value));
    }
    if env.get("VIRTUES_SKILLS_DIR").is_none() {
        let chosen = old_value("VIRTUES_APPLETS_DIR").filter(|v| !v.ends_with("/share/virtues/applets") && !v.ends_with("/share/virtues/actions"));
        set.push(("VIRTUES_SKILLS_DIR", chosen.unwrap_or_else(|| share.join("skills").display().to_string())));
    }
    if env.get("VIRTUES_SKILLS_BIN_DIR").is_none() {
        let chosen = old_value("VIRTUES_APPLETS_BIN_DIR").or_else(|| old_value("VIRTUES_ACTIONS_BIN_DIR"));
        set.push(("VIRTUES_SKILLS_BIN_DIR", chosen.unwrap_or_else(|| prefix.join("libexec/virtues").display().to_string())));
    }
    let unset: Vec<&str> = OLD_ENV_KEYS.iter().copied().filter(|k| env.contains_key(*k)).collect();
    if !set.is_empty() || !unset.is_empty() {
        if let Err(e) = crate::box_env::edit(&env_path, &set, &unset) {
            return Outcome::Failed(format!("could not rewrite {}: {e}", env_path.display()));
        }
        done.push("rewrote the skills settings in virtues.env".to_string());
    }
    finish_unlinked(done, unlinked)
}

/// [`finish`], unless a link was left unmade, which fails the repair.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn finish_unlinked(done: Vec<String>, unlinked: Vec<String>) -> Outcome {
    if unlinked.is_empty() {
        return finish(done);
    }
    Outcome::Failed(done.into_iter().chain(unlinked).collect::<Vec<_>>().join("; "))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn finish(done: Vec<String>) -> Outcome {
    if done.is_empty() {
        Outcome::Converged
    } else {
        Outcome::Repaired(done.join("; "))
    }
}

/// Make `link` a link to `target`. A link elsewhere is replaced; anything
/// that is not a link is left alone. `Ok(true)` when it changed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn point_link(link: &std::path::Path, target: &std::path::Path) -> Result<bool, String> {
    match std::fs::read_link(link) {
        Ok(t) if t == target => return Ok(false),
        Ok(_) => std::fs::remove_file(link).map_err(|e| format!("could not remove the link {}: {e}", link.display()))?,
        Err(_) if link.exists() => return Ok(false),
        Err(_) => {}
    }
    std::os::unix::fs::symlink(target, link).map_err(|e| format!("could not link {}: {e}", link.display()))?;
    Ok(true)
}

/// Move a state folder named `applets` to `skills` beside it. A link
/// `applets -> skills`, which release A left, is removed. Returns what
/// changed, if anything.
///
/// The parent is the state root, which the service user writes in, so each
/// step refuses what it did not expect instead of following it: a `skills`
/// that is anything but an empty folder stops the move, and a rename of a
/// folder onto a name someone put there in between fails.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn move_to_skills(old: &std::path::Path) -> Result<Option<String>, String> {
    let new = old.with_file_name("skills");
    let old_meta = match std::fs::symlink_metadata(old) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("could not read {}: {e}", old.display())),
    };
    if old_meta.file_type().is_symlink() && std::fs::read_link(old).is_ok_and(|t| t == std::path::Path::new("skills")) {
        std::fs::remove_file(old).map_err(|e| format!("could not remove the link {}: {e}", old.display()))?;
        return Ok(Some(format!("removed the link {}", old.display())));
    }
    match std::fs::symlink_metadata(&new) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Ok(m) if m.is_dir() && std::fs::read_dir(&new).is_ok_and(|mut d| d.next().is_none()) => {
            std::fs::remove_dir(&new).map_err(|e| format!("could not remove the empty {}: {e}", new.display()))?;
        }
        Ok(_) => {
            return Err(format!(
                "both {} and {} exist. Move what you want to keep into {}, remove {}, and run sudo virtues migrate",
                old.display(),
                new.display(),
                new.display(),
                old.display()
            ))
        }
        Err(e) => return Err(format!("could not read {}: {e}", new.display())),
    }
    std::fs::rename(old, &new).map_err(|e| format!("could not move {} to {}: {e}", old.display(), new.display()))?;
    Ok(Some(format!("moved {} to {}", old.display(), new.display())))
}

/// The restricted logins can log in with the passwords the server derives
/// from the box key (`database::restricted`), on the Postgres this install
/// uses (`database::cluster`): [`bundled_db_logins`] for the release's own,
/// [`distro_db_logins`] for a Linux box on the distro's.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn db_logins(data_dir: &std::path::Path) -> Outcome {
    let cluster = crate::database::cluster::get();
    // `migrate --check` runs while the server from before the update is
    // still up, and that server logs in under the roles' old names. Renaming
    // them then would cut it off until it restarts, or for good if it is
    // older than the release that reads either name. The update's own
    // `migrate`, with the server stopped, renames them.
    if std::env::args().any(|a| a == "--check") && still_has_former_roles(&cluster) {
        return Outcome::Converged;
    }
    let Some(key) = crate::box_env::read(&data_dir.join("virtues.env"))
        .and_then(|mut env| env.remove("VIRTUES_ENCRYPTION_KEY"))
        .filter(|k| !k.is_empty())
    else {
        return Outcome::Failed("virtues.env has no VIRTUES_ENCRYPTION_KEY to derive the logins from".into());
    };
    if cluster.bundled {
        return with_skill_logins(bundled_db_logins(&key, &cluster), &cluster);
    }
    #[cfg(target_os = "linux")]
    {
        with_skill_logins(distro_db_logins(&key, &cluster), &cluster)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Outcome::Failed("this install has no bundled Postgres to set the logins on".into())
    }
}

/// `outcome` of setting the restricted logins, then [`allow_skill_logins`]
/// when those are in place.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn with_skill_logins(outcome: Outcome, cluster: &crate::database::cluster::Cluster) -> Outcome {
    let before = match outcome {
        Outcome::Converged => Vec::new(),
        Outcome::Repaired(what) => vec![what],
        failed => return failed,
    };
    match allow_skill_logins(cluster) {
        Ok(done) => finish(before.into_iter().chain(done).collect()),
        Err(why) => Outcome::Failed(before.into_iter().chain([why]).collect::<Vec<_>>().join("; ")),
    }
}

/// The `pg_hba.conf` line for each skill's own login, named like its schema
/// (`database::restricted::begin_skill`), where the server connects it: the
/// socket on a bundled Postgres, 127.0.0.1 on the distro's.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn skill_logins_line(bundled: bool) -> &'static str {
    if bundled {
        "local virtues /^skill_ scram-sha-256"
    } else {
        "host virtues /^skill_ 127.0.0.1/32 scram-sha-256"
    }
}

/// Let the server make each skill's own login, which a view's
/// `virtues.write` runs as: `CREATEROLE` for the role that owns the
/// database, and [`skill_logins_line`]. Only on Postgres 16 and later. Before
/// 16, `CREATEROLE` reaches every role that is not a superuser, the reader
/// and writer included, and `pg_hba.conf` has no patterns for role names, so
/// there a view only reads. `Ok` says what changed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn allow_skill_logins(cluster: &crate::database::cluster::Cluster) -> Result<Vec<String>, String> {
    let version: u32 = superuser_query(cluster, "SHOW server_version_num")?
        .parse()
        .map_err(|_| "could not read the Postgres version".to_string())?;
    if version < 160_000 {
        return Ok(Vec::new());
    }
    let mut done = Vec::new();
    let owner = superuser_query(
        cluster,
        "SELECT r.rolname || '|' || r.rolcreaterole FROM pg_database d JOIN pg_roles r ON r.oid = d.datdba \
         WHERE d.datname = 'virtues'",
    )?;
    let Some((role, has)) = owner.split_once('|') else {
        return Err("could not find the role that owns the virtues database".into());
    };
    if has == "f" {
        if !role.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return Err(format!("the role {role} owns the virtues database, and its name is not one this repair writes into SQL"));
        }
        superuser_sql(cluster, &format!("ALTER ROLE \"{role}\" CREATEROLE"))
            .map_err(|why| format!("could not let {role} make skills' logins: {why}"))?;
        done.push(format!("let {role} make each skill's own login"));
    }
    match add_hba_line(cluster, skill_logins_line(cluster.bundled), "a skill's view writes as the skill's own login, with a password.") {
        Ok((hba, true)) => done.push(format!("let skills' own logins log in with a password ({})", hba.display())),
        Ok((_, false)) => {}
        Err(why) => return Err(why),
    }
    Ok(done)
}

/// Run `sql` as the Postgres superuser on `cluster`, with the SQL on stdin
/// because it carries a password and argv is readable in `ps`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn superuser_sql(cluster: &crate::database::cluster::Cluster, sql: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = cluster
        .as_superuser("psql")
        .args(["-X", "-v", "ON_ERROR_STOP=1", "-d", "postgres", "-q"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run psql as {}: {e}", cluster.os_user))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(format!("{sql};\n").as_bytes()).map_err(|e| format!("could not write to psql: {e}"))?;
    }
    match child.wait_with_output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(format!("psql as {} did not finish: {e}", cluster.os_user)),
    }
}

/// Put `line` in `cluster`'s `pg_hba.conf` ahead of its first rule and
/// reload, unless it is there already. Returns the file, and whether this
/// added the line.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn add_hba_line(cluster: &crate::database::cluster::Cluster, line: &str, why: &str) -> Result<(std::path::PathBuf, bool), String> {
    let hba = superuser_query(cluster, "SHOW hba_file")
        .ok()
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .ok_or("could not ask Postgres where pg_hba.conf is")?;
    let text = std::fs::read_to_string(&hba).map_err(|e| format!("could not read {}: {e}", hba.display()))?;
    let Some(updated) = with_hba_line(&text, line, why) else {
        return Ok((hba, false));
    };
    replace_keeping_owner(&hba, &updated).map_err(|e| format!("could not write {}: {e}", hba.display()))?;
    superuser_query(cluster, "SELECT pg_reload_conf()")
        .map_err(|_| format!("added `{line}` to {} but could not reload Postgres", hba.display()))?;
    Ok((hba, true))
}

/// Rename the restricted roles from their names before the rename to skills
/// (`virtues_face_reader`, `virtues_applet_writer`) where the cluster still
/// has them. A rename keeps every grant and everything the role owns. The
/// password, which is derived from the name, is set again by the caller.
/// `Ok` says what it renamed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_roles(cluster: &crate::database::cluster::Cluster) -> Result<Vec<&'static str>, String> {
    use crate::database::restricted::Login;
    let mut renamed = Vec::new();
    for login in Login::ALL {
        let (old, new) = (login.former_role(), login.role());
        let sql = format!(
            "SELECT (SELECT count(*) FROM pg_roles WHERE rolname = '{old}')::text || \
             (SELECT count(*) FROM pg_roles WHERE rolname = '{new}')::text"
        );
        match superuser_query(cluster, &sql)?.as_str() {
            "10" => {
                superuser_sql(cluster, &format!("ALTER ROLE {old} RENAME TO {new}"))
                    .map_err(|why| format!("could not rename {old} to {new}: {why}"))?;
                renamed.push(new);
            }
            "11" => {
                return Err(format!(
                    "the cluster has both {old} and {new}. Move what {old} owns to {new}, drop {old}, and run sudo virtues migrate"
                ))
            }
            _ => {}
        }
    }
    Ok(renamed)
}

/// Whether `cluster` still has a restricted role under its name before the
/// rename to skills. A failed check reads as no, so the repair goes on and
/// says what it found.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn still_has_former_roles(cluster: &crate::database::cluster::Cluster) -> bool {
    use crate::database::restricted::Login;
    let names = Login::ALL.iter().map(|l| format!("'{}'", l.former_role())).collect::<Vec<_>>().join(", ");
    superuser_query(cluster, &format!("SELECT count(*) > 0 FROM pg_roles WHERE rolname IN ({names})")).is_ok_and(|v| v == "t")
}

/// One value from `sql`, run as the Postgres superuser on `cluster`. For SQL
/// without a secret in it; [`superuser_sql`] takes SQL that has one.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn superuser_query(cluster: &crate::database::cluster::Cluster, sql: &str) -> Result<String, String> {
    let out = cluster
        .as_superuser("psql")
        .args(["-X", "-d", "postgres", "-tAc", sql])
        .output()
        .map_err(|e| format!("could not run psql as {}: {e}", cluster.os_user))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Set the restricted logins on `cluster` from `key`, for a command that
/// builds a bundled cluster outside the repairs (`cli::postgres_move`).
/// `Ok` says what changed, if anything.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn set_bundled_logins(key: &str, cluster: &crate::database::cluster::Cluster) -> Result<Option<String>, String> {
    match with_skill_logins(bundled_db_logins(key, cluster), cluster) {
        Outcome::Converged => Ok(None),
        Outcome::Repaired(what) => Ok(Some(what)),
        Outcome::Failed(why) | Outcome::Refused(why) => Err(why),
    }
}

/// [`db_logins`] on the release's own Postgres. It listens only on its socket
/// and runs as its own account, which peer auth lets in as the superuser, and
/// the installer's `pg_hba.conf` already takes both restricted logins'
/// passwords on that socket. So this sets the passwords as that account and
/// checks the logins work there, the way the server connects them.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn bundled_db_logins(key: &str, cluster: &crate::database::cluster::Cluster) -> Outcome {
    use crate::database::restricted::{alter_login_sql, password, Login};
    use std::process::Command;

    let renamed = match rename_roles(cluster) {
        Ok(r) => r,
        Err(why) => return Outcome::Failed(why),
    };
    let psql = cluster.tool("psql");
    // The password goes through the environment, never argv.
    let can_log_in = |login: Login| {
        Command::new(&psql)
            .arg("-X")
            .arg("-h")
            .arg(&cluster.socket_dir)
            .args(["-U", login.role(), "-d", "virtues", "-w", "-tAc", "SELECT 1"])
            .env("PGPASSWORD", password(key, login))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    let mut done: Vec<String> = renamed.iter().map(|r| format!("renamed the role {r}")).collect();
    let missing: Vec<Login> = Login::ALL.into_iter().filter(|l| !can_log_in(*l)).collect();
    if missing.is_empty() {
        return finish(done);
    }
    for login in &missing {
        if let Err(why) = superuser_sql(cluster, &alter_login_sql(key, *login)) {
            return Outcome::Failed(format!("ALTER ROLE {} failed: {why}", login.role()));
        }
    }
    let roles = missing.iter().map(|l| l.role()).collect::<Vec<_>>().join(", ");
    done.push(format!("set the login for {roles}"));
    // A cluster installed before the rename has `pg_hba.conf` lines for the
    // old names only.
    if !missing.iter().all(|l| can_log_in(*l)) {
        for login in &missing {
            let line = format!("local virtues {} scram-sha-256", login.role());
            match add_hba_line(cluster, &line, "chat and skill SQL logs in with a password on the socket.") {
                Ok((_, true)) => done.push(format!("let {} log in on the socket", login.role())),
                Ok((_, false)) => {}
                Err(why) => return Outcome::Failed(format!("set the login for {roles}, but {why}")),
            }
        }
    }
    if missing.iter().all(|l| can_log_in(*l)) {
        finish(done)
    } else {
        Outcome::Failed(format!(
            "set the login for {roles}, but Postgres still refuses it on its socket in {} (check the \
             cluster's pg_hba.conf for a `local virtues {roles} scram-sha-256` line for each)",
            cluster.socket_dir.display()
        ))
    }
}

/// The invariants. Order is the run order; each entry must be safe to run on
/// every box, every update, forever — retiring one is a deliberate act, not
/// a consequence of it having "already run".
#[cfg(target_os = "linux")]
const REPAIRS: &[(&str, fn(&std::path::Path) -> Outcome)] = &[
    ("release-skills", release_skills),
    ("skill-folders", skill_folders),
    ("state-ownership", state_ownership),
    ("db-logins", db_logins),
    ("retired-hardware", retired_hardware),
    ("retired-npu", retired_npu),
    ("console-socket", console_socket),
    ("sidecar-limits", sidecar_limits),
    ("browser-packages", browser_packages),
    ("data-disk-layout", data_disk_layout),
];

/// The script that moves a hardware server's data disk to its own layout,
/// built in so the repair and the curl command people run run the same code.
#[cfg(any(target_os = "linux", test))]
const DATA_DISK_SCRIPT: &str = include_str!("../../../tools/move-releases-to-data-disk.sh");
#[cfg(any(target_os = "linux", test))]
const DATA_DISK_SCRIPT_PATH: &str = "/usr/local/lib/virtues/move-releases-to-data-disk.sh";
/// The job that runs it, and the unit that runs it again at boot while a
/// move is unfinished. The script writes and starts both
/// (`write_job`, `write_boot_unit`), so there is one definition of each.
pub const DATA_DISK_JOB: &str = "virtues-data-disk.service";
pub const DATA_DISK_BOOT_UNIT: &str = "virtues-data-disk-boot.service";

/// Which layout `/etc/fstab` gives a hardware server's data disk, the one
/// the old installer labeled `virtues-data`.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq)]
enum DiskLayout {
    /// No such disk: one disk, or a disk of the owner's own.
    None,
    /// Mounted whole at `/var/lib/virtues`, with the releases on the card.
    Old,
    /// Mounted at `/srv/virtues`, with `state` and `releases` bind-mounted.
    New,
}

#[cfg(any(target_os = "linux", test))]
fn disk_layout(fstab: &str) -> DiskLayout {
    for line in fstab.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("LABEL=virtues-data") {
            continue;
        }
        match fields.next() {
            Some("/var/lib/virtues") => return DiskLayout::Old,
            Some("/srv/virtues") => return DiskLayout::New,
            _ => {}
        }
    }
    DiskLayout::None
}

/// A hardware server's data disk has the layout where updates fit and the
/// service account can't change its programs (VIR-457).
///
/// The old installer mounted the whole disk at `/var/lib/virtues` and left
/// the releases on a 7.5 GB system disk, which updates outgrow. The move stops
/// Postgres and the services, so it can't run here: under `migrate --check`
/// the release may never activate, and under `migrate` the update is still
/// going. This writes the script and runs it. The script hands the move to
/// its own job and returns at once; the job waits for the update's lock,
/// then moves the disk to `/srv/virtues` with `state` and `releases`
/// bind-mounted at the old paths. Once the disk is in the new layout, the
/// units and the script are removed.
#[cfg(target_os = "linux")]
fn data_disk_layout(data_dir: &std::path::Path) -> Outcome {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    if data_dir != std::path::Path::new(crate::paths::DEFAULT_DATA_DIR) {
        return Outcome::Converged;
    }
    match disk_layout(&std::fs::read_to_string("/etc/fstab").unwrap_or_default()) {
        DiskLayout::None => Outcome::Converged,
        DiskLayout::New => {
            let left: Vec<String> = [DATA_DISK_JOB, DATA_DISK_BOOT_UNIT]
                .iter()
                .map(|unit| format!("/etc/systemd/system/{unit}"))
                .chain([DATA_DISK_SCRIPT_PATH.to_string()])
                .filter(|path| std::path::Path::new(path).exists())
                .collect();
            if left.is_empty() {
                return Outcome::Converged;
            }
            for path in &left {
                let _ = std::fs::remove_file(path);
            }
            crate::service::reload_definitions();
            Outcome::Repaired("the data disk is in its new layout; removed the job that moved it".to_string())
        }
        DiskLayout::Old if std::env::args().any(|a| a == "--check") => Outcome::Converged,
        DiskLayout::Old => {
            let write = || -> std::io::Result<()> {
                if std::fs::read_to_string(DATA_DISK_SCRIPT_PATH).ok().as_deref() != Some(DATA_DISK_SCRIPT) {
                    if let Some(dir) = std::path::Path::new(DATA_DISK_SCRIPT_PATH).parent() {
                        std::fs::create_dir_all(dir)?;
                    }
                    std::fs::write(DATA_DISK_SCRIPT_PATH, DATA_DISK_SCRIPT)?;
                }
                std::fs::set_permissions(DATA_DISK_SCRIPT_PATH, std::fs::Permissions::from_mode(0o755))
            };
            if let Err(e) = write() {
                return Outcome::Failed(format!("writing {DATA_DISK_SCRIPT_PATH}: {e}"));
            }
            // The script says in its first line what it did: it started the
            // job, or it left the server alone and why.
            let run = match Command::new("/bin/sh").arg(DATA_DISK_SCRIPT_PATH).output() {
                Ok(run) => run,
                Err(e) => return Outcome::Failed(format!("running {DATA_DISK_SCRIPT_PATH}: {e}")),
            };
            let first_line = |bytes: &[u8]| String::from_utf8_lossy(bytes).lines().next().unwrap_or_default().to_string();
            if !run.status.success() {
                return Outcome::Failed(first_line(&run.stderr));
            }
            Outcome::Repaired(format!("{} (`journalctl -u {DATA_DISK_JOB}`)", first_line(&run.stdout)))
        }
    }
}

/// The tmpfiles rule that makes the console socket's folder at every boot.
/// The server runs as `virtues` and cannot create a folder under `/run`.
pub const CONSOLE_TMPFILES: &str = "/etc/tmpfiles.d/virtues.conf";
pub const CONSOLE_TMPFILES_RULE: &str = "d /run/virtues 0755 virtues virtues -\n";

/// The console socket can be opened, and the owner can use it
/// (`crate::console_socket`): the `virtues-console` group exists, the
/// tmpfiles rule for `/run/virtues` is written and the folder is there, and
/// the login that ran this through sudo is in the group.
///
/// That login is whoever ran the installer or `sudo virtues migrate` or
/// `sudo virtues update`. It already has root through sudo, so the group
/// gives it nothing it could not take, and it is what lets that person reach
/// the console without sudo, including from a browser over SSH. Membership
/// applies at once: the console socket checks the caller's uid against the
/// group as each connection arrives (`console_socket::classify`).
#[cfg(target_os = "linux")]
fn console_socket(_data_dir: &std::path::Path) -> Outcome {
    use std::path::Path;
    use std::process::Command;

    let group = crate::paths::CONSOLE_GROUP;
    let mut done: Vec<String> = Vec::new();
    let ran = |cmd: &mut Command| cmd.output().map_or(false, |o| o.status.success());

    if !ran(Command::new("getent").args(["group", group])) {
        if !ran(Command::new("groupadd").args(["--system", group])) {
            return Outcome::Failed(format!("could not create the {group} group"));
        }
        done.push(format!("created the {group} group"));
    }

    let rule_ok = std::fs::read_to_string(CONSOLE_TMPFILES).is_ok_and(|c| c == CONSOLE_TMPFILES_RULE);
    if !rule_ok {
        if let Err(e) = std::fs::write(CONSOLE_TMPFILES, CONSOLE_TMPFILES_RULE) {
            return Outcome::Failed(format!("writing {CONSOLE_TMPFILES}: {e}"));
        }
        done.push(format!("wrote {CONSOLE_TMPFILES}"));
    }
    if !Path::new("/run/virtues").is_dir() || !rule_ok {
        if !ran(Command::new("systemd-tmpfiles").args(["--create", CONSOLE_TMPFILES])) {
            return Outcome::Failed("systemd-tmpfiles could not create /run/virtues".to_string());
        }
        done.push("created /run/virtues".to_string());
    }

    if let Some(login) = std::env::var("SUDO_USER").ok().filter(|u| !u.is_empty() && u != "root") {
        let in_group = Command::new("id")
            .args(["-nG", &login])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|g| g == group));
        match in_group {
            Some(true) => {}
            Some(false) => {
                if !ran(Command::new("usermod").args(["-aG", group, &login])) {
                    return Outcome::Failed(format!("could not add {login} to the {group} group"));
                }
                done.push(format!("added {login} to the {group} group"));
            }
            // `id` cannot name the login: nothing to add.
            None => {}
        }
    }

    if done.is_empty() {
        Outcome::Converged
    } else {
        Outcome::Repaired(done.join(", "))
    }
}

/// Nothing is left of the hardware Virtues no longer ships: the display
/// panel's kiosk unit and its shim (the page it loaded is gone), the polkit
/// rule that let the server manage NetworkManager (it no longer manages the
/// network), and the logind drop-in that handed the power key to the reset
/// button (the key goes back to logind's default at the next boot). The
/// first-boot unit stays: each of its sections is guarded, and it still
/// repairs a cluster after a power cut.
///
/// A repair, not an update step, because the update orchestrator is the
/// old binary: only the new binary's root instant (hook 1 above) runs on the
/// update that first carries this. Converged on a server that never had
/// any of it.
#[cfg(target_os = "linux")]
fn retired_hardware(_data_dir: &std::path::Path) -> Outcome {
    use std::path::Path;
    use std::process::Command;
    const UNIT: &str = "virtues-display.service";
    const UNIT_FILE: &str = "/etc/systemd/system/virtues-display.service";
    let mut removed = Vec::new();
    if Path::new(UNIT_FILE).exists() {
        // Best-effort stop: a unit that is already stopped or broken still
        // has its file removed below.
        crate::service::disable_now(UNIT);
        if let Err(e) = std::fs::remove_file(UNIT_FILE) {
            return Outcome::Failed(format!("removing {UNIT_FILE}: {e}"));
        }
        let _ = std::fs::remove_file("/usr/local/lib/virtues/display.py");
        crate::service::reload_definitions();
        removed.push(UNIT);
    }
    for f in [
        "/etc/polkit-1/rules.d/50-virtues-network.rules",
        "/etc/systemd/logind.conf.d/10-virtues-power-key.conf",
    ] {
        if Path::new(f).exists() {
            if let Err(e) = std::fs::remove_file(f) {
                return Outcome::Failed(format!("removing {f}: {e}"));
            }
            removed.push(f);
        }
    }
    if removed.is_empty() {
        Outcome::Converged
    } else {
        Outcome::Repaired(format!("removed {}", removed.join(", ")))
    }
}

/// Nothing is left of the Dragon's NPU search, which releases no longer ship:
/// the `virtues-qnnd` unit, its link into a release folder that has no such
/// file, the settings that pointed at it, and the NPU and Local mode model
/// files. A box still set to `VIRTUES_INFERENCE=dragon` is set to `bundled`,
/// so the recommended model starts on its CPU at the next update or nightly
/// pass, or at once with `sudo virtues configure-inference --recommended`
/// (`cli::model_set`). Until that model's index is built such a box has no
/// search by meaning: the daemon that served it went with the release.
///
/// A repair, not an update step, for the reason `retired_hardware` gives:
/// the update that first carries this is run by the old binary, which stops
/// and starts `virtues-qnnd` around the swap. Converged on a server that
/// never had any of it.
#[cfg(target_os = "linux")]
fn retired_npu(_data_dir: &std::path::Path) -> Outcome {
    use std::path::Path;
    use std::process::Command;
    const UNIT: &str = "virtues-qnnd.service";
    const UNIT_FILE: &str = "/etc/systemd/system/virtues-qnnd.service";
    const LINK: &str = "/usr/local/bin/virtues-qnnd";
    let mut done = Vec::new();
    if Path::new(UNIT_FILE).exists() {
        let _ = Command::new("systemctl").args(["disable", "--now", UNIT]).status();
        if let Err(e) = std::fs::remove_file(UNIT_FILE) {
            return Outcome::Failed(format!("removing {UNIT_FILE}: {e}"));
        }
        let _ = Command::new("systemctl").arg("daemon-reload").status();
        done.push(format!("removed {UNIT}"));
    }
    if std::fs::symlink_metadata(LINK).is_ok() {
        if let Err(e) = std::fs::remove_file(LINK) {
            return Outcome::Failed(format!("removing {LINK}: {e}"));
        }
        done.push(format!("removed {LINK}"));
    }
    let models = crate::box_env::get("VIRTUES_MODELS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/var/lib/virtues/models"));
    for dir in ["qnn", "local"] {
        let d = models.join(dir);
        if d.is_dir() {
            if let Err(e) = std::fs::remove_dir_all(&d) {
                return Outcome::Failed(format!("removing {}: {e}", d.display()));
            }
            done.push(format!("removed {}", d.display()));
        }
    }
    let was_dragon = crate::box_env::get("VIRTUES_INFERENCE").as_deref() == Some("dragon");
    let set: Vec<(&str, String)> =
        if was_dragon { vec![("VIRTUES_INFERENCE", "bundled".to_string())] } else { Vec::new() };
    let unset = ["VIRTUES_QNND_MODELS_DIR"];
    if was_dragon || crate::box_env::get(unset[0]).is_some() {
        if let Err(e) = crate::box_env::edit(&crate::box_env::path(), &set, &unset) {
            return Outcome::Failed(format!("editing the box env: {e}"));
        }
        if was_dragon {
            done.push(
                "set VIRTUES_INFERENCE=bundled; search by meaning starts again once the recommended \
                 model is running (sudo virtues configure-inference --recommended)"
                    .to_string(),
            );
        } else {
            done.push("removed VIRTUES_QNND_MODELS_DIR".to_string());
        }
    }
    if done.is_empty() {
        Outcome::Converged
    } else {
        Outcome::Repaired(done.join(", "))
    }
}

/// Every llama-server sidecar unit carries the resource limits
/// (`model_set::SIDECAR_LIMITS`): low CPU and I/O weight so a backfill yields
/// to the server, and a memory ceiling so a runaway kills the sidecar instead
/// of hanging the box. New installs write them; this adds them to the units
/// existing boxes already have, and moves a unit with older values onto the
/// current ones.
///
/// A changed unit that is running is restarted, because `Nice=` takes effect
/// only when the process starts. During an update that replaces the sidecars
/// they are already stopped here, and the restart is skipped.
///
/// The repair waits while the server runs. An update's preflight runs it
/// (under `migrate --check`) before the server stops, and a restart then would
/// fail the indexer's in-flight batch. The chunks it then skips stay missing
/// when they are not a record's first, because the indexer checks a record's
/// freshness on chunk 0 alone. The same update runs the repair again under
/// `migrate`, after the server has stopped.
///
/// A unit without a `RestartSec=` line is not one Virtues wrote and is left
/// alone. A box set up on its owner's own server has none of these units. One
/// that moved there later keeps a disabled `virtues-embed`, which gets the
/// lines and stays stopped.
#[cfg(target_os = "linux")]
fn sidecar_limits(_data_dir: &std::path::Path) -> Outcome {
    use std::process::Command;
    if crate::service::is_active("virtues") != Some(false) {
        // Nothing to report yet: the run after the server stops does the work.
        return Outcome::Converged;
    }
    let mut changed: Vec<&str> = Vec::new();
    for unit in ["virtues-embed", "virtues-embed-next", "virtues-rerank"] {
        let path = std::path::PathBuf::from(format!("/etc/systemd/system/{unit}.service"));
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Some(limited) = super::model_set::with_sidecar_limits(&text) else { continue };
        if limited == text {
            continue;
        }
        if let Err(e) = replace_keeping_owner(&path, &limited) {
            return Outcome::Failed(format!("writing {}: {e}", path.display()));
        }
        changed.push(unit);
    }
    if changed.is_empty() {
        return Outcome::Converged;
    }
    crate::service::reload_definitions();
    for unit in &changed {
        // `try-restart` leaves a stopped unit stopped.
        let _ = Command::new("systemctl").args(["try-restart", &format!("{unit}.service")]).status();
    }
    Outcome::Repaired(format!("set CPU, I/O and memory limits on {}", changed.join(", ")))
}

/// The packages the assistant's browser on the server needs (`crate::chromium`)
/// are installed: Xvfb for its virtual display, the libraries Chrome links,
/// fonts, without which every page draws as boxes, and on a server with a
/// GPU the Vulkan driver Chrome draws through. Run at
/// install and on every update, so a box installed before the browser
/// existed gets them too.
///
/// Debian 13 and Ubuntu 24.04 renamed three of the libraries with a `t64`
/// suffix, and apt refuses the old names there, so the names follow the
/// release ([`browser_apt_packages`]).
///
/// TODO(2026-12-08): the same for Fedora and Arch boxes. Without these
/// packages `chromium::can_run` is false there, and the assistant has no
/// browser on such a server.
#[cfg(target_os = "linux")]
fn browser_packages(_data_dir: &std::path::Path) -> Outcome {
    use std::process::Command;
    if !crate::chromium::install::supported() || !std::path::Path::new("/usr/bin/apt-get").is_file() {
        return Outcome::Converged;
    }
    let os_release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let gpu = std::fs::read_dir("/dev/dri")
        .is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("renderD")));
    let wanted = browser_apt_packages(&os_release, gpu);
    let missing: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|pkg| {
            let status = Command::new("dpkg-query").args(["-W", "-f=${Status}", pkg]).output();
            !status.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("install ok installed"))
        })
        .collect();
    if missing.is_empty() {
        return Outcome::Converged;
    }
    let out = Command::new("apt-get")
        .args(["install", "-y", "-qq", "--no-install-recommends"])
        .args(&missing)
        .env("DEBIAN_FRONTEND", "noninteractive")
        .output();
    match out {
        Ok(o) if o.status.success() => Outcome::Repaired(format!("installed {} for the browser", missing.join(", "))),
        Ok(o) => Outcome::Failed(format!(
            "apt-get could not install {}: {}",
            missing.join(", "),
            String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("no message")
        )),
        Err(e) => Outcome::Failed(format!("could not run apt-get: {e}")),
    }
}

/// The browser's apt packages for the release `/etc/os-release` names.
#[cfg(any(target_os = "linux", test))]
fn browser_apt_packages(os_release: &str, gpu: bool) -> Vec<&'static str> {
    let field = |key: &str| {
        os_release
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .map(|v| v.trim().trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let version: f32 = field("VERSION_ID").parse().unwrap_or(0.0);
    let base = field("ID");
    let like = field("ID_LIKE");
    let ubuntu = base == "ubuntu" || like.split(' ').any(|l| l == "ubuntu");
    // Mint and Pop!_OS report their own versions; their base is in ID_LIKE,
    // and only Ubuntu's own numbering is known here, so they take the
    // renamed packages when their Ubuntu base is 24.04 or newer, which
    // UBUNTU_CODENAME says.
    let codename = field("UBUNTU_CODENAME");
    // Debian's side: LMDE names its Debian base in DEBIAN_CODENAME, Devuan
    // its own release in VERSION_CODENAME, and testing and sid carry no
    // VERSION_ID at all, so the codename decides when there is one. The
    // releases from before the rename are the closed list.
    let debian_codename = Some(field("DEBIAN_CODENAME")).filter(|c| !c.is_empty()).unwrap_or_else(|| field("VERSION_CODENAME"));
    let t64 = if ubuntu {
        if base == "ubuntu" { version >= 24.04 } else { !matches!(codename.as_str(), "focal" | "jammy" | "") }
    } else if !debian_codename.is_empty() {
        !matches!(debian_codename.as_str(), "buster" | "bullseye" | "bookworm" | "beowulf" | "chimaera" | "daedalus")
    } else {
        version == 0.0 || version >= 13.0
    };
    let mut pkgs = vec![
        "xvfb",
        // The live view captures and encodes the virtual display with it.
        "ffmpeg",
        // Latin metric fonts, and one font that covers Arabic, Hebrew,
        // Greek and Cyrillic, so a page in those scripts shows letters in
        // the live view and screenshots instead of empty boxes.
        "fonts-liberation",
        "fonts-dejavu-core",
        // Color emoji, as every desktop draws them.
        "fonts-noto-color-emoji",
        "libnss3",
        "libatk-bridge2.0-0",
        "libdrm2",
        "libxkbcommon0",
        "libxcomposite1",
        "libxdamage1",
        "libxfixes3",
        "libxrandr2",
        "libgbm1",
        "libpango-1.0-0",
        "libcairo2",
    ];
    if t64 {
        pkgs.extend(["libasound2t64", "libatk1.0-0t64", "libcups2t64"]);
        // Renamed with its sibling above.
        pkgs.retain(|p| *p != "libatk-bridge2.0-0");
        pkgs.push("libatk-bridge2.0-0t64");
    } else {
        pkgs.extend(["libasound2", "libatk1.0-0", "libcups2"]);
    }
    if gpu {
        // Mesa's Vulkan drivers, for `chromium::render_node`.
        pkgs.push("mesa-vulkan-drivers");
    }
    pkgs
}

/// The two low-privilege Postgres roles can log in, with the passwords the
/// server derives from this box's encryption key (`database::restricted`).
/// Model- and skill-written SQL runs on those logins, and a box refuses to
/// run that SQL without them.
///
/// Root is needed because the server's role has no CREATEROLE and so cannot
/// alter the roles itself. Checked by logging in over TCP the way the server
/// will, so a `pg_hba.conf` that refuses the login reports as Failed instead
/// of Converged. The installer and first boot run this after the key exists
/// and before the server first starts (see the module doc), and every update
/// runs it again before the new server starts. Restore runs it after loading
/// a backup, because the backup's env file can bring back a different key
/// than the one the logins were set from, and loading a dump never changes a
/// role.
///
/// Debian's `pg_hba.conf` takes a password on 127.0.0.1. Fedora's uses
/// `ident` there, which these roles cannot pass because they have no OS user,
/// so when the login still fails after its password is set, the repair adds
/// [`logins_tcp_line`] and checks again.
///
/// On Postgres 16 and later the repair also lets the server make each
/// skill's own login, which a view writes as ([`allow_skill_logins`]).
///
/// Sandboxed skill code has no network, so it logs in as the writer on the
/// Postgres socket instead. A box's `pg_hba.conf` maps socket logins to OS
/// users (`peer`), and the sandbox's throwaway user is no Postgres role, so
/// the repair adds [`writer_socket_line`] for that and checks the login works.
#[cfg(target_os = "linux")]
fn distro_db_logins(key: &str, cluster: &crate::database::cluster::Cluster) -> Outcome {
    use crate::database::restricted::{alter_login_sql, password, Login};
    use std::process::Command;

    let renamed = match rename_roles(cluster) {
        Ok(r) => r,
        Err(why) => return Outcome::Failed(why),
    };

    // The password goes through the environment, never argv, which any user
    // can read in `ps`.
    let can_log_in = |login: Login| {
        Command::new(cluster.tool("psql"))
            .args(["-h", "127.0.0.1", "-U", login.role(), "-d", "virtues", "-w", "-tAc", "SELECT 1"])
            .env("PGPASSWORD", password(key, login))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    let add_hba_line = |line: &str, why: &str| add_hba_line(cluster, line, why);

    let mut done: Vec<String> = renamed.iter().map(|r| format!("renamed the role {r}")).collect();
    let missing: Vec<Login> = Login::ALL.into_iter().filter(|l| !can_log_in(*l)).collect();
    for login in &missing {
        // The SQL goes on stdin for the same reason.
        if let Err(why) = superuser_sql(cluster, &alter_login_sql(key, *login)) {
            return Outcome::Failed(format!("ALTER ROLE {} failed: {why}", login.role()));
        }
    }
    if !missing.is_empty() {
        let roles = missing.iter().map(|l| l.role()).collect::<Vec<_>>().join(", ");
        done.push(format!("set the login for {roles}"));
        if !missing.iter().all(|l| can_log_in(*l)) {
            let hba = match add_hba_line(&logins_tcp_line(), "chat and skill SQL logs in with a password on 127.0.0.1.") {
                Ok((hba, added)) => {
                    if added {
                        done.push(format!("let them log in with a password on 127.0.0.1 ({})", hba.display()));
                    }
                    hba
                }
                Err(why) => return Outcome::Failed(format!("set the login for {roles}, but {why}")),
            };
            if !missing.iter().all(|l| can_log_in(*l)) {
                return Outcome::Failed(format!(
                    "set the login for {roles}, but Postgres still refuses it on 127.0.0.1 (check {})",
                    hba.display()
                ));
            }
        }
    }

    let writer_on_socket = || {
        Command::new(cluster.tool("psql"))
            .arg(format!(
                "host={} user={} dbname=virtues",
                cluster.socket_dir.display(),
                Login::Writer.role()
            ))
            .args(["-w", "-tAc", "SELECT 1"])
            .env("PGPASSWORD", password(key, Login::Writer))
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if !writer_on_socket() {
        let hba = match add_hba_line(&writer_socket_line(), "sandboxed skill code logs in as the writer with its password.") {
            Ok((hba, added)) => {
                if added {
                    done.push(format!("let the skill writer log in on the socket ({})", hba.display()));
                }
                hba
            }
            Err(why) => return Outcome::Failed(why),
        };
        if !writer_on_socket() {
            return Outcome::Failed(format!(
                "Postgres refuses the skill writer on the socket (check {})",
                hba.display()
            ));
        }
    }

    if done.is_empty() {
        Outcome::Converged
    } else {
        Outcome::Repaired(done.join("; "))
    }
}

/// The `pg_hba.conf` line that lets sandboxed skill code log in as the
/// writer on the socket with its password, under the role's name on this
/// cluster (`database::restricted::Login::role`).
#[cfg(any(target_os = "linux", test))]
fn writer_socket_line() -> String {
    use crate::database::restricted::Login;
    format!("local virtues {} scram-sha-256", Login::Writer.role())
}

/// The `pg_hba.conf` line that lets both restricted roles log in with their
/// passwords on 127.0.0.1, where the server connects them.
#[cfg(any(target_os = "linux", test))]
fn logins_tcp_line() -> String {
    use crate::database::restricted::Login;
    format!("host virtues {},{} 127.0.0.1/32 scram-sha-256", Login::Reader.role(), Login::Writer.role())
}

/// `hba` with `line`, under a comment that says `why`, ahead of its first
/// rule, or `None` when it already has the line. Postgres takes the first
/// rule that matches, so the line has to come before the `peer` and `ident`
/// rules a box ships with.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn with_hba_line(hba: &str, line: &str, why: &str) -> Option<String> {
    let has = hba.lines().any(|l| l.split_whitespace().collect::<Vec<_>>().join(" ") == line);
    if has {
        return None;
    }
    let block = format!("# Virtues: {why}\n{line}\n");
    let mut out = String::with_capacity(hba.len() + block.len());
    let mut placed = false;
    for existing in hba.split_inclusive('\n') {
        let t = existing.trim();
        if !placed && !t.is_empty() && !t.starts_with('#') {
            out.push_str(&block);
            placed = true;
        }
        out.push_str(existing);
    }
    if !placed {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&block);
    }
    Some(out)
}

/// Write `path` through a file beside it and a rename, with the original's
/// owner and mode, so a failed write cannot leave Postgres a half file.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn replace_keeping_owner(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = std::fs::metadata(path)?;
    let tmp = path.with_extension("virtues-new");
    std::fs::write(&tmp, contents)?;
    std::os::unix::fs::chown(&tmp, Some(meta.uid()), Some(meta.gid()))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(meta.mode() & 0o7777))?;
    std::fs::rename(&tmp, path)
}

/// Everything under the data dir is written by the `virtues` service user and
/// must be owned by it — except the Postgres cluster (owned by `postgres`;
/// chowning it breaks `pg_filenode.map` and surfaces as a confusing role
/// error) and the journal (journald requires `root:systemd-journal`; taking it
/// would create the same disease this repair exists to cure, one directory
/// over).
///
/// Not hypothetical: boxes flashed from the v0.1.3/v0.1.4 masters booted with
/// a root-owned `lake` — firstboot seeded it root-side and never chowned it —
/// and every ingest skill failed with `Permission denied (os error 13)` on
/// every run, for days, while every surface reported the source as merely
/// idle. Those boxes update in place and never re-flash, so the fixed
/// firstboot in newer images can't reach them; this can.
///
/// A list-free sweep with prunes, deliberately copying the installer's and
/// firstboot's shape rather than naming `lake`: enumerating siblings means the
/// NEXT directory added gets forgotten, which is exactly how the bug happened.
/// Shells out to `find`/`chown` like `restore::give_to_service_user` — a pure
/// Rust walk would need the uid/gid lookup anyway, and `find -exec {} +` is
/// the idiom every other owner of this invariant already uses.
#[cfg(target_os = "linux")]
fn state_ownership(data_dir: &std::path::Path) -> Outcome {
    use std::process::Command;

    let dir = data_dir.display().to_string();
    let user = crate::install_manifest::service_user();
    let owner = crate::install_manifest::service_owner();
    let postgres = data_dir.join("postgresql").display().to_string();
    let journal = data_dir.join("journal").display().to_string();
    let journal_glob = format!("{journal}/*");
    let prunes = |cmd: &mut Command| {
        cmd.arg(&dir)
            .args(["-path", &postgres, "-prune", "-o"])
            .args(["(", "-path", &journal, "-o", "-path", &journal_glob, ")", "-prune", "-o"])
            .args(["!", "-user", user]);
    };

    // Detect first, repair second, as two invocations: the log wants the list
    // of what was wrong, and threading a cap into the REPAIRING pass (a la
    // `| head`) lets SIGPIPE kill it after the cap — silently fixing a prefix
    // and leaving the rest, the same shape of half-truth this repair exists to
    // end. The full list is held in memory, which is fine: mass wrong
    // ownership is repaired at its sources (restore chowns after unpacking,
    // firstboot after seeding), so what reaches this sweep is drift, not bulk.
    let mut detect = Command::new("find");
    prunes(&mut detect);
    detect.arg("-print");
    let (found, detect_ok) = match detect.output() {
        Ok(o) => (
            String::from_utf8_lossy(&o.stdout).trim().to_string(),
            o.status.success(),
        ),
        Err(e) => return Outcome::Failed(format!("could not run find: {e}")),
    };
    if found.is_empty() {
        // Nothing found by a find that also FAILED is not convergence — e.g.
        // `-user virtues` hard-errors before traversal on a machine with no
        // such user. Reading that as "all good" is the swallowed-error shape
        // this repo keeps paying for.
        if !detect_ok {
            return Outcome::Failed("ownership scan failed before finding anything".to_string());
        }
        return Outcome::Converged;
    }

    // `-h`: `find ! -user` tests the symlink ITSELF, so repair the symlink
    // itself — plain chown would dereference and change the target's owner
    // while leaving the link that failed the test untouched.
    let mut repair = Command::new("find");
    prunes(&mut repair);
    repair.args(["-exec", "chown", "-h", &owner, "{}", "+"]);
    match repair.output() {
        Ok(o) if o.status.success() => {
            let paths: Vec<&str> = found.lines().collect();
            let shown = paths.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
            let extra = paths.len().saturating_sub(5);
            Outcome::Repaired(if extra > 0 {
                format!(
                    "{} path(s) were not owned by virtues — repaired ({shown}, +{extra} more)",
                    paths.len()
                )
            } else {
                format!("{} path(s) were not owned by virtues — repaired ({shown})", paths.len())
            })
        }
        Ok(o) => Outcome::Failed(format!(
            "chown sweep exited {} ({})",
            o.status,
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Outcome::Failed(format!("could not run chown sweep: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slot staged by an updater from before the rename has neither skills
    /// folder (VIR-444). They come from the unpacked archive whose BUILD.json
    /// names the slot's commit, and with no such archive the release is
    /// refused.
    #[test]
    fn a_slot_without_its_skills_takes_them_from_its_own_archive() {
        let dir = tempfile::tempdir().unwrap();
        let slot = dir.path().join("releases/v0.2.0-abc1234");
        std::fs::create_dir_all(&slot).unwrap();
        std::fs::write(slot.join("BUILD.json"), r#"{"version":"v0.2.0","sha":"abc1234def"}"#).unwrap();
        let roots = [dir.path().join("staging"), dir.path().join("upgrade-staging")];

        let refused = complete_slot(&slot, &roots, false).unwrap_err();
        assert!(refused.contains("skills/ and skills-bin/"), "{refused}");

        let other = dir.path().join("staging/upgrade-1/extracted");
        std::fs::create_dir_all(other.join("skills-bin")).unwrap();
        std::fs::create_dir_all(other.join("skills")).unwrap();
        std::fs::write(other.join("BUILD.json"), r#"{"sha":"0000000"}"#).unwrap();
        assert!(complete_slot(&slot, &roots, false).is_err(), "another build's archive doesn't count");

        let own = dir.path().join("upgrade-staging/upgrade-2/extracted");
        std::fs::create_dir_all(own.join("skills/gmail")).unwrap();
        std::fs::create_dir_all(own.join("skills-bin")).unwrap();
        std::fs::write(own.join("skills/gmail/SKILL.md"), b"run: google_gmail_sync").unwrap();
        std::fs::write(own.join("skills-bin/google_gmail_sync"), b"prog").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(own.join("skills-bin/google_gmail_sync"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(own.join("BUILD.json"), r#"{"sha":"abc1234def"}"#).unwrap();

        let done = complete_slot(&slot, &roots, false).unwrap().unwrap();
        assert!(done.contains("copied skills/") && done.contains("copied skills-bin/"), "{done}");
        assert_eq!(std::fs::read(slot.join("skills/gmail/SKILL.md")).unwrap(), b"run: google_gmail_sync");
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(slot.join("skills-bin/google_gmail_sync")).unwrap().permissions().mode()
        };
        assert_eq!(mode & 0o111, 0o111, "programs stay runnable");
        assert!(complete_slot(&slot, &roots, false).unwrap().is_none(), "a whole slot is left alone");
    }

    /// A link in the archive stops the copy instead of being followed.
    #[test]
    fn a_link_in_the_archive_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", src.join("prog")).unwrap();
        assert!(copy_plain(&src, &dir.path().join("dst")).is_err());
    }

    #[test]
    fn the_writer_socket_line_goes_ahead_of_the_first_rule_once() {
        let line = writer_socket_line();
        let line = line.as_str();
        let hba = "# comment\n\nlocal   all   postgres   peer\nlocal all all peer\nhost all all 127.0.0.1/32 scram-sha-256\n";
        let updated = with_hba_line(hba, line, "why").unwrap();
        let rules: Vec<&str> = updated.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
        assert_eq!(rules[0], line);
        assert_eq!(rules[1], "local   all   postgres   peer");
        assert!(updated.starts_with("# comment\n"), "comments above the rules stay first");
        assert!(with_hba_line(&updated, line, "why").is_none(), "added once");
        let spaced = updated.replace(line, &line.split(' ').collect::<Vec<_>>().join("  "));
        assert!(with_hba_line(&spaced, line, "why").is_none(), "spacing does not matter");
    }

    /// Fedora's `postgresql-setup --initdb` writes `ident` for 127.0.0.1,
    /// which a role with no OS user cannot pass. The password line has to
    /// come first, and adding the socket line later keeps both.
    #[test]
    fn the_tcp_line_goes_ahead_of_an_ident_rule() {
        let hba = "local all all peer\nhost all all 127.0.0.1/32 ident\nhost all all ::1/128 ident\n";
        let (tcp_line, socket_line) = (logins_tcp_line(), writer_socket_line());
        let updated = with_hba_line(hba, &tcp_line, "why").unwrap();
        let updated = with_hba_line(&updated, &socket_line, "why").unwrap();
        let rules: Vec<&str> = updated.lines().filter(|l| !l.starts_with('#')).collect();
        let tcp = rules.iter().position(|l| *l == tcp_line).unwrap();
        let ident = rules.iter().position(|l| l.contains("127.0.0.1/32 ident")).unwrap();
        assert!(tcp < ident, "{updated}");
        assert!(rules.contains(&socket_line.as_str()));
        assert!(with_hba_line(&updated, &tcp_line, "why").is_none(), "added once");
    }

    /// The state folder moves once and keeps what is in it, with no link
    /// left. A link release A left is removed, and a `skills` that already
    /// holds something stops it.
    #[test]
    fn the_skills_state_folder_moves_once() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("applets");
        std::fs::create_dir_all(old.join("user/tides")).unwrap();
        std::fs::create_dir_all(d.path().join("skills")).unwrap();
        assert!(move_to_skills(&old).unwrap().is_some(), "an empty skills folder is replaced");
        assert!(d.path().join("skills/user/tides").is_dir());
        assert!(std::fs::symlink_metadata(&old).is_err(), "no old name is left");
        assert_eq!(move_to_skills(&old).unwrap(), None, "a second run changes nothing");

        let e = tempfile::tempdir().unwrap();
        let old = e.path().join("applets");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(e.path().join("skills/kept")).unwrap();
        assert!(move_to_skills(&old).is_err(), "two folders with contents are not merged");
        assert!(old.is_dir() && !old.is_symlink());

        let f = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(f.path().join("skills/user/tides")).unwrap();
        std::os::unix::fs::symlink("skills", f.path().join("applets")).unwrap();
        assert!(move_to_skills(&f.path().join("applets")).unwrap().is_some());
        assert!(std::fs::symlink_metadata(f.path().join("applets")).is_err(), "release A's link is removed");
        assert!(f.path().join("skills/user/tides").is_dir());
    }

    /// A link is pointed at its target once; something that is not a link
    /// is left alone.
    #[test]
    fn a_link_is_pointed_once() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, link) = (d.path().join("a"), d.path().join("b"), d.path().join("link"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        assert!(point_link(&link, &a).unwrap());
        assert!(!point_link(&link, &a).unwrap());
        assert!(point_link(&link, &b).unwrap());
        assert_eq!(std::fs::read_link(&link).unwrap(), b);
        assert!(!point_link(&a, &b).unwrap(), "a real folder stays");
    }

    #[test]
    fn the_browser_packages_follow_the_t64_rename() {
        let noble = "ID=ubuntu\nVERSION_ID=\"24.04\"\nUBUNTU_CODENAME=noble\n";
        let jammy = "ID=ubuntu\nVERSION_ID=\"22.04\"\nUBUNTU_CODENAME=jammy\n";
        let bookworm = "ID=debian\nVERSION_ID=\"12\"\n";
        let trixie = "ID=debian\nVERSION_ID=\"13\"\n";
        let mint = "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\nVERSION_ID=\"22\"\nUBUNTU_CODENAME=noble\n";
        let sid = "ID=debian\nVERSION_CODENAME=forky\n";
        let lmde6 = "ID=linuxmint\nID_LIKE=debian\nVERSION_ID=\"6\"\nDEBIAN_CODENAME=bookworm\n";
        let lmde7 = "ID=linuxmint\nID_LIKE=debian\nVERSION_ID=\"7\"\nDEBIAN_CODENAME=trixie\n";
        let devuan6 = "ID=devuan\nID_LIKE=debian\nVERSION_ID=\"6\"\nVERSION_CODENAME=excalibur\n";
        let devuan5 = "ID=devuan\nID_LIKE=debian\nVERSION_ID=\"5\"\nVERSION_CODENAME=daedalus\n";
        let cases = [
            (noble, true),
            (jammy, false),
            (bookworm, false),
            (trixie, true),
            (mint, true),
            (sid, true),
            (lmde6, false),
            (lmde7, true),
            (devuan6, true),
            (devuan5, false),
        ];
        for (release, t64) in cases {
            let pkgs = browser_apt_packages(release, false);
            assert_eq!(pkgs.contains(&"libasound2t64"), t64, "{release}");
            assert_eq!(pkgs.contains(&"libasound2"), !t64, "{release}");
            assert!(pkgs.contains(&"xvfb"));
            assert!(pkgs.contains(&"ffmpeg"));
            assert!(pkgs.contains(&"fonts-noto-color-emoji"));
            assert!(!pkgs.contains(&"mesa-vulkan-drivers"));
            assert!(browser_apt_packages(release, true).contains(&"mesa-vulkan-drivers"));
        }
    }

    /// The lines name the roles `database::restricted` connects as.
    #[test]
    fn the_hba_lines_name_the_restricted_roles() {
        use crate::database::restricted::Login;
        let roles = Login::ALL.iter().map(|l| l.role()).collect::<Vec<_>>().join(",");
        assert_eq!(logins_tcp_line().split_whitespace().nth(2), Some(roles.as_str()));
        assert_eq!(writer_socket_line().split_whitespace().nth(2), Some(Login::Writer.role()));
        // A skill's own login is named like its schema, and the installer
        // writes the bundled cluster's line the way the repair does.
        for bundled in [true, false] {
            let user = skill_logins_line(bundled).split_whitespace().nth(2).unwrap();
            assert_eq!(user, format!("/^{}", crate::scheduler::skills::SKILL_SCHEMA_PREFIX));
        }
        let installer = include_str!("../../../tools/virtues-installer/src/platform/postgres.rs");
        assert!(installer.contains(&format!("{}\\n", skill_logins_line(true))));
    }

    #[test]
    fn the_data_disk_layout_is_read_off_the_labeled_fstab_line() {
        let old = "UUID=1234 / ext4 defaults 0 1\nLABEL=virtues-data /var/lib/virtues ext4 defaults,nofail,x-systemd.device-timeout=300s 0 2\n";
        assert_eq!(disk_layout(old), DiskLayout::Old);
        assert_eq!(disk_layout("LABEL=virtues-data\t/srv/virtues\text4\tdefaults,nofail 0 2\n"), DiskLayout::New);
        // One disk, a disk of the owner's own, a commented-out line.
        assert_eq!(disk_layout("UUID=1234 / ext4 defaults 0 1\n"), DiskLayout::None);
        assert_eq!(disk_layout("LABEL=my-disk /var/lib/virtues ext4 defaults 0 2\n"), DiskLayout::None);
        assert_eq!(disk_layout("# LABEL=virtues-data /var/lib/virtues ext4 defaults 0 2\n"), DiskLayout::None);
    }

    #[test]
    fn the_data_disk_script_names_the_units_and_path_the_repair_uses() {
        for line in [
            format!("SELF_UNIT={DATA_DISK_JOB}"),
            format!("BOOT_UNIT={DATA_DISK_BOOT_UNIT}"),
            format!("SCRIPT_PATH={DATA_DISK_SCRIPT_PATH}"),
        ] {
            assert!(DATA_DISK_SCRIPT.lines().any(|l| l == line), "the script has no line `{line}`");
        }
        assert!(DATA_DISK_SCRIPT.starts_with("#!/bin/sh"));
        // Everything runs from main(), called last, so a cut-off copy runs nothing.
        assert_eq!(DATA_DISK_SCRIPT.trim_end().lines().last(), Some("main \"$@\""));
    }
}
