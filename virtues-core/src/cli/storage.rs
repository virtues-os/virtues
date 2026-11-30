//! Where this server's state locations are, as root sees them.
//!
//! Each location in `paths::STATE_LOCATIONS` (the lake, authored skills,
//! the models folder, …) can be moved by a key in the env file. The service
//! user can write that file, so a root process takes the locations from the
//! install manifest instead (`state_paths`), which only root can write
//! (`install_manifest::load_trusted`). [`settle_for_root`] applies that at
//! start and records the full set the first time the manifest holds none,
//! `virtues storage set-path` moves one on purpose, and the first root upgrade
//! also records a hand-set value a box already used before the manifest had
//! any.

use std::path::{Path, PathBuf};

use super::ui;
use crate::paths::{self, RootLocation, STATE_LOCATIONS};

/// Root commands that record a location the env file sets and the manifest
/// does not yet confirm, instead of refusing: the update verbs, so a box that
/// set `STORAGE_PATH` by hand before the manifest held locations keeps it
/// through the first update. Only while the manifest holds no locations at
/// all. The first root run records every location, so after it an update
/// ignores a different value in the env file like any command.
const RECORDS: &[&str] = &["upgrade", "activate", "auto-update"];

/// Root commands that never read a location, so need no decision.
const NEEDS_NONE: &[&str] = &["storage", "prepare"];

/// What a root process does about the state locations at start. `cmd` is
/// the subcommand. `Err` carries the sentence to print before exiting.
///
/// Sets each key in this process's environment to the trusted value
/// (`paths::root_location`) and removes an unconfirmed one. A command in
/// [`RECORDS`] records unconfirmed values in the manifest and uses them, and
/// says so. Every other command that stays root refuses, naming the command
/// that confirms a location. A command that re-runs as the service user goes
/// on: that process reads the env file the way the server does, and the root
/// repairs it runs first check [`paths::unconfirmed_locations`].
pub fn settle_for_root(cmd: &str) -> Result<(), String> {
    let manifest = crate::install_manifest::load_trusted(&crate::install_manifest::manifest_path());
    let root = paths::resolve_data_dir(None, manifest.as_ref());
    // Not an install (a developer running sudo in a checkout).
    if !root.join("virtues.env").exists() {
        return Ok(());
    }
    // A key renamed in `paths::FORMER_STATE_LOCATIONS` takes the env file's
    // value under its old name when the file has none under the new one.
    let env: Vec<(&str, Option<std::ffi::OsString>)> = STATE_LOCATIONS
        .iter()
        .map(|(k, _)| {
            let value = std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .or_else(|| paths::former_location_key(k).and_then(std::env::var_os));
            (*k, value)
        })
        .collect();
    let plan = plan(&env, manifest.as_ref(), &root);
    for (key, p) in &plan.trusted {
        std::env::set_var(key, p);
    }
    for (key, _) in &plan.unconfirmed {
        std::env::remove_var(key);
    }
    // The old names were read above, and nothing in root may read them
    // later: a reader that falls back to one would take the env file's value
    // unchecked.
    for (_, former, _) in paths::FORMER_STATE_LOCATIONS {
        std::env::remove_var(former);
    }
    for line in &plan.overridden {
        ui::warn(line);
    }
    let unconfirmed = plan.unconfirmed;
    // It keeps root and writes a sidecar into the models folder (`main.rs`).
    let cmd = if cmd == "configure-inference" && std::env::args().any(|a| a == "--recommended") {
        "configure-inference --recommended"
    } else {
        cmd
    };
    // The manifest is recorded in full the first time root sees it hold no
    // locations, defaults included, so it is never empty again. While it is
    // empty, an update verb also records a hand-set value the env file
    // already used. The service user can ask root for an update, so if the map
    // could stay empty it could put a path of its choosing in the manifest
    // later by editing the env file first.
    let can_record = manifest.as_ref().is_some_and(|m| m.state_paths.is_empty());
    let decision = decide(cmd, !unconfirmed.is_empty(), can_record);
    let entries = to_record(&decision, &plan.trusted, &unconfirmed, manifest.as_ref());
    match decision {
        Decision::Go => {
            // The command runs on trusted values either way, and the next
            // root run tries again, so a failed write does not stop it.
            if !entries.is_empty() {
                match crate::install_manifest::record_state_paths(&entries) {
                    Ok(()) => ui::ok("recorded this box's storage locations in install.json"),
                    Err(e) => ui::warn(&format!("could not record the storage locations in install.json: {e}")),
                }
            }
            Ok(())
        }
        Decision::Record => {
            crate::install_manifest::record_state_paths(&entries)
                .map_err(|e| format!("could not record the env file's locations in install.json: {e}"))?;
            for (key, p) in &unconfirmed {
                std::env::set_var(key, p);
                ui::ok(&format!(
                    "recorded {key}={} in install.json, because this box already uses it. \
                     Root takes it from there from now on; change it with sudo virtues storage set-path.",
                    p.display()
                ));
            }
            Ok(())
        }
        Decision::GoWithout => {
            paths::set_unconfirmed_locations(unconfirmed);
            Ok(())
        }
        Decision::Refuse => {
            paths::set_unconfirmed_locations(unconfirmed);
            Err(paths::unconfirmed_refusal())
        }
    }
}

/// What [`settle_for_root`] writes to the manifest's `state_paths`. On
/// [`Decision::Go`], every trusted location the manifest lacks, which is each
/// default the first time. On [`Decision::Record`], those and the unconfirmed
/// values. Nothing on a decision that leaves a location unconfirmed, so the
/// map stays empty until an update can record the value the box uses.
/// Nothing without a trusted manifest, since there is none to write.
fn to_record(
    decision: &Decision,
    trusted: &[(String, PathBuf)],
    unconfirmed: &[(String, PathBuf)],
    manifest: Option<&crate::install_manifest::InstallManifest>,
) -> Vec<(String, PathBuf)> {
    let Some(m) = manifest else { return Vec::new() };
    let missing = trusted.iter().filter(|(k, _)| !m.state_paths.contains_key(k)).cloned();
    match decision {
        Decision::Go => missing.collect(),
        Decision::Record => missing.chain(unconfirmed.iter().cloned()).collect(),
        Decision::GoWithout | Decision::Refuse => Vec::new(),
    }
}

/// What a root process uses for each location, from the env file's values
/// (`env`) and the trusted manifest.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    /// The value to use.
    trusted: Vec<(String, PathBuf)>,
    /// An env-file value nothing confirms.
    unconfirmed: Vec<(String, PathBuf)>,
    /// A sentence for each env-file value that differs from the manifest's,
    /// which wins.
    overridden: Vec<String>,
}

fn plan(env: &[(&str, Option<std::ffi::OsString>)], manifest: Option<&crate::install_manifest::InstallManifest>, root: &Path) -> Plan {
    let mut out = Plan::default();
    for (key, value) in env {
        let value = value.as_deref().filter(|v| !v.is_empty());
        match paths::root_location(key, value, manifest, root) {
            RootLocation::Trusted(p) => {
                if let Some(v) = value.filter(|v| Path::new(v) != p) {
                    out.overridden.push(format!(
                        "The env file sets {key} to {}, but install.json says {}, so root uses {}. \
                         To move it, run: sudo virtues storage set-path {key} <path>",
                        Path::new(v).display(),
                        p.display(),
                        p.display()
                    ));
                }
                out.trusted.push((key.to_string(), p));
            }
            RootLocation::Unconfirmed(p) => out.unconfirmed.push((key.to_string(), p)),
        }
    }
    out
}

/// What [`settle_for_root`] does, given the command, whether any location is
/// unconfirmed, and whether recording is allowed: a trusted manifest that
/// holds no locations yet.
#[derive(Debug, PartialEq, Eq)]
enum Decision {
    /// Every location is trusted.
    Go,
    /// Record the unconfirmed ones and use them.
    Record,
    /// Go on without them: this command reads no location as root.
    GoWithout,
    /// Refuse, naming the command that confirms a location.
    Refuse,
}

fn decide(cmd: &str, any_unconfirmed: bool, can_record: bool) -> Decision {
    if !any_unconfirmed {
        Decision::Go
    } else if RECORDS.contains(&cmd) && can_record {
        Decision::Record
    } else if NEEDS_NONE.contains(&cmd) || crate::cli::types::RUNS_AS_SERVICE_USER.contains(&cmd) {
        Decision::GoWithout
    } else {
        Decision::Refuse
    }
}

/// `virtues storage set-path <key> <path>`: move where Virtues looks for one
/// state location, in the manifest and the env file together, so root and the
/// server agree. Nothing is moved on disk.
pub fn set_path(name: &str, path: &Path) -> Result<(), crate::Error> {
    if !crate::service::running_as_root() {
        return Err(crate::Error::Other("Changing a location writes install.json. Run it with sudo.".into()));
    }
    let Some(key) = paths::location_key(name) else {
        let known: Vec<&str> = STATE_LOCATIONS.iter().map(|(k, n)| if *k == "STORAGE_PATH" { "STORAGE_PATH (lake)" } else { n }).collect();
        return Err(crate::Error::Other(format!("{name} is not a location. The locations are: {}.", known.join(", "))));
    };
    if !path.is_absolute() {
        return Err(crate::Error::Other(format!("{} is not an absolute path. Give the full path.", path.display())));
    }
    if crate::install_manifest::load_trusted(&crate::install_manifest::manifest_path()).is_none() {
        return Err(crate::Error::Other(
            "This machine has no install.json that root owns, so there is nothing to record the location in.".into(),
        ));
    }
    // A key renamed since is written under its old name too, which a binary
    // from before the rename reads after a rollback.
    let keys: Vec<&str> = std::iter::once(key).chain(paths::former_location_key(key)).collect();
    let entries: Vec<(String, std::path::PathBuf)> = keys.iter().map(|k| (k.to_string(), path.to_path_buf())).collect();
    crate::install_manifest::record_state_paths(&entries)
        .map_err(|e| crate::Error::Other(format!("could not write install.json: {e}")))?;
    let values: Vec<(&str, String)> = keys.iter().map(|k| (*k, path.display().to_string())).collect();
    crate::box_env::edit(&crate::box_env::installed_path(), &values, &[])?;
    ui::ok(&format!("{key} is now {} in install.json and the env file.", path.display()));
    ui::skip("Nothing was moved. Move what is there yourself if it should come along.");
    println!("  Restart the server so it uses it: {}", crate::service::restart_command("virtues"));
    Ok(())
}

/// `virtues storage show`: each location, where root takes it from.
pub fn show() {
    ui::section("Storage locations");
    let manifest = crate::install_manifest::get().as_ref();
    for (key, name) in STATE_LOCATIONS {
        let recorded = manifest.and_then(|m| m.state_paths.get(*key));
        let value = match recorded {
            Some(p) => format!("{}  (install.json)", p.display()),
            None => format!("{}  (default)", paths::data_dir().join(name).display()),
        };
        ui::kv(key, &value);
    }
    for (key, p) in paths::unconfirmed_locations() {
        ui::warn(&format!("the env file sets {key} to {}, which install.json doesn't confirm", p.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_manifest::InstallManifest;

    fn env(storage: &str) -> Vec<(&'static str, Option<std::ffi::OsString>)> {
        vec![("STORAGE_PATH", Some(storage.into())), ("VIRTUES_MAPS_DIR", None)]
    }

    /// The first root update on a box whose manifest holds no locations
    /// records the hand-set lake once.
    #[test]
    fn the_first_update_records_a_hand_set_lake() {
        let root = Path::new("/var/lib/virtues");
        let manifest = InstallManifest::default();
        let p = plan(&env("/mnt/lake"), Some(&manifest), root);
        assert_eq!(p.unconfirmed, [("STORAGE_PATH".to_string(), PathBuf::from("/mnt/lake"))]);
        let can_record = manifest.state_paths.is_empty();
        assert_eq!(decide("upgrade", !p.unconfirmed.is_empty(), can_record), Decision::Record);
    }

    /// After that, the service user changing the env file and asking for an
    /// update gets nothing recorded: the update runs on the manifest's lake
    /// and says the env file's value was not used.
    #[test]
    fn a_later_update_keeps_the_manifests_lake() {
        let root = Path::new("/var/lib/virtues");
        let mut manifest = InstallManifest::default();
        manifest.state_paths.insert("STORAGE_PATH".into(), PathBuf::from("/mnt/lake"));
        manifest.state_paths.insert("VIRTUES_MAPS_DIR".into(), PathBuf::from("/var/lib/virtues/maps"));
        let p = plan(&env("/home/someone-else"), Some(&manifest), root);
        assert!(p.unconfirmed.is_empty());
        assert_eq!(p.trusted[0], ("STORAGE_PATH".to_string(), PathBuf::from("/mnt/lake")));
        assert_eq!(p.overridden.len(), 1);
        assert!(p.overridden[0].contains("sudo virtues storage set-path STORAGE_PATH"), "{}", p.overridden[0]);
        assert_eq!(decide("upgrade", false, false), Decision::Go);

        // A key the manifest lacks, once it holds others, is refused rather
        // than recorded.
        let partial = InstallManifest {
            state_paths: [("VIRTUES_MAPS_DIR".to_string(), PathBuf::from("/var/lib/virtues/maps"))].into(),
            ..Default::default()
        };
        let p = plan(&env("/mnt/elsewhere"), Some(&partial), root);
        assert_eq!(p.unconfirmed.len(), 1);
        assert_eq!(decide("upgrade", true, partial.state_paths.is_empty()), Decision::Refuse);
    }

    /// Every location at its default.
    fn all_defaults() -> Vec<(&'static str, Option<std::ffi::OsString>)> {
        STATE_LOCATIONS.iter().map(|(k, _)| (*k, None)).collect()
    }

    /// A box whose manifest holds no locations and whose env file moves none
    /// records every default on its first root run, so the map is never
    /// empty again and no later update can record an env-file value.
    #[test]
    fn an_empty_manifest_with_all_defaults_records_all_of_them() {
        let root = Path::new("/var/lib/virtues");
        let manifest = InstallManifest::default();
        let p = plan(&all_defaults(), Some(&manifest), root);
        assert!(p.unconfirmed.is_empty());
        for cmd in ["upgrade", "auto-update", "restore"] {
            let d = decide(cmd, false, manifest.state_paths.is_empty());
            assert_eq!(d, Decision::Go, "{cmd}");
            let rec = to_record(&d, &p.trusted, &p.unconfirmed, Some(&manifest));
            assert_eq!(rec.len(), STATE_LOCATIONS.len(), "{cmd}");
            for (key, name) in STATE_LOCATIONS {
                assert!(rec.contains(&(key.to_string(), root.join(name))), "{cmd} {key}");
            }
        }

        // Once recorded, the next run has nothing to add.
        let full = InstallManifest { state_paths: p.trusted.iter().cloned().collect(), ..Default::default() };
        let again = plan(&all_defaults(), Some(&full), root);
        assert!(to_record(&Decision::Go, &again.trusted, &again.unconfirmed, Some(&full)).is_empty());

        // No trusted manifest, nothing to write.
        assert!(to_record(&Decision::Go, &p.trusted, &p.unconfirmed, None).is_empty());
    }

    /// The first update with a hand-set lake records it and every default
    /// beside it in one write.
    #[test]
    fn the_first_update_records_the_hand_set_lake_and_the_defaults() {
        let root = Path::new("/var/lib/virtues");
        let manifest = InstallManifest::default();
        let mut env = all_defaults();
        env[0] = ("STORAGE_PATH", Some("/mnt/lake".into()));
        let p = plan(&env, Some(&manifest), root);
        let d = decide("upgrade", true, true);
        assert_eq!(d, Decision::Record);
        let rec = to_record(&d, &p.trusted, &p.unconfirmed, Some(&manifest));
        assert_eq!(rec.len(), STATE_LOCATIONS.len());
        assert!(rec.contains(&("STORAGE_PATH".to_string(), PathBuf::from("/mnt/lake"))));

        // A command that refuses records nothing, defaults included, so the
        // map stays empty and the update can still record the lake.
        let d = decide("restore", true, true);
        assert_eq!(d, Decision::Refuse);
        assert!(to_record(&d, &p.trusted, &p.unconfirmed, Some(&manifest)).is_empty());
    }

    /// Once the manifest holds every location, an env file that names a
    /// different lake is refused on every root command: root uses the
    /// manifest's lake, records nothing and says to run `storage set-path`.
    #[test]
    fn a_full_manifest_refuses_a_different_env_value() {
        let root = Path::new("/var/lib/virtues");
        let full = InstallManifest {
            state_paths: STATE_LOCATIONS.iter().map(|(k, n)| (k.to_string(), root.join(n))).collect(),
            ..Default::default()
        };
        let mut env = all_defaults();
        env[0] = ("STORAGE_PATH", Some("/home/someone-else".into()));
        let p = plan(&env, Some(&full), root);
        assert!(p.unconfirmed.is_empty());
        assert!(p.trusted.contains(&("STORAGE_PATH".to_string(), root.join("lake"))));
        assert_eq!(p.overridden.len(), 1);
        assert!(p.overridden[0].contains("sudo virtues storage set-path STORAGE_PATH"), "{}", p.overridden[0]);
        for cmd in ["upgrade", "auto-update", "activate"] {
            let d = decide(cmd, !p.unconfirmed.is_empty(), full.state_paths.is_empty());
            assert_eq!(d, Decision::Go);
            assert!(to_record(&d, &p.trusted, &p.unconfirmed, Some(&full)).is_empty(), "{cmd}");
        }
    }

    #[test]
    fn root_records_an_unconfirmed_location_only_on_an_update() {
        assert_eq!(decide("restore", false, true), Decision::Go);
        for update in ["upgrade", "activate", "auto-update"] {
            assert_eq!(decide(update, true, true), Decision::Record, "{update}");
            assert_eq!(
                decide(update, true, false),
                Decision::Refuse,
                "no manifest, or one that already holds locations: an update refuses like anything else"
            );
        }
        for stays_root in ["restore", "uninstall", "rollback", "configure-inference --recommended"] {
            assert_eq!(decide(stays_root, true, true), Decision::Refuse, "{stays_root}");
        }
        // These re-run as the service user, or read no location; the repairs
        // `migrate` runs first check the list themselves.
        for goes_on in ["migrate", "backup", "pair", "storage", "prepare"] {
            assert_eq!(decide(goes_on, true, true), Decision::GoWithout, "{goes_on}");
        }
    }
}
