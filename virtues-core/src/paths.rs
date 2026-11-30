//! Where this server keeps its state.
//!
//! Every per-server file and folder lives under one state root, and every
//! caller finds it through [`data_dir`]. The installer records the root in the
//! install manifest (`install_manifest::InstallManifest::data_dir`), so a
//! server installed with its state somewhere other than `/var/lib/virtues`,
//! such as a Mac, is found the same way as a Linux box with the default.
//!
//! Folders under the root that a dev checkout also needs (the lake, maps,
//! authored skills) go through [`state_path`], which is the one place a dev
//! fallback is decided.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::install_manifest::{InstallManifest, Platform};

/// The state root on a server whose install manifest names none. Every Linux
/// box installed before the manifest recorded its root uses this path.
pub const DEFAULT_DATA_DIR: &str = "/var/lib/virtues";

/// The state root this process uses.
///
/// `VIRTUES_DATA_DIR` first, as an override for tests and odd layouts. No part
/// of the system sets it. Then the install manifest's `data_dir`, which is
/// where the installer put the state. The installer takes `DATA_DIR` at
/// install time and writes only paths derived from it (`STORAGE_PATH`,
/// `VIRTUES_MODELS_DIR`) into the env file, so the manifest is the only record
/// of the root itself. Then [`DEFAULT_DATA_DIR`].
pub fn data_dir() -> PathBuf {
    resolve_data_dir(std::env::var_os("VIRTUES_DATA_DIR"), crate::install_manifest::get().as_ref())
}

/// [`data_dir`] without the `VIRTUES_DATA_DIR` override: where the installer
/// put the state on this machine. For questions about the install itself,
/// such as what `virtues uninstall` removes, which an override must not
/// answer.
pub fn installed_data_dir() -> PathBuf {
    resolve_data_dir(None, crate::install_manifest::get().as_ref())
}

/// The rule behind [`data_dir`], with its inputs passed in. `box_env` calls it
/// with a manifest it read without the cache.
///
/// A relative `data_dir` in the manifest is ignored: the installer always
/// writes an absolute one, and a relative one would resolve against whatever
/// folder a command happened to run in.
pub(crate) fn resolve_data_dir(explicit: Option<OsString>, manifest: Option<&InstallManifest>) -> PathBuf {
    if let Some(dir) = explicit.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    manifest
        .and_then(|m| m.data_dir.clone())
        .filter(|d| d.is_absolute())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR))
}

/// The folder for this server's own sockets.
///
/// On Linux, `/run` is a tmpfs that the system clears at boot, and a
/// tmpfiles rule makes `/run/virtues` there. A Mac has no `/run`, so its
/// install keeps the server's sockets in `run` under the state root, which
/// the service user owns. Postgres's socket is elsewhere on both
/// (`database::cluster`).
///
/// This and [`console_socket`] are the only places core picks a path by
/// platform; everything else under the state root follows [`data_dir`].
pub fn run_dir() -> PathBuf {
    run_dir_for(crate::install_manifest::platform(), &data_dir())
}

fn run_dir_for(platform: Platform, root: &Path) -> PathBuf {
    match platform {
        Platform::Linux => PathBuf::from("/run/virtues"),
        Platform::Macos => root.join("run"),
    }
}

/// Make [`run_dir`] on a Mac when it is missing, the way the installer does:
/// 0750, the service user's, group `virtues-console`, so a console-group
/// login can reach the console socket inside and nobody else can. The group
/// is set only when the service user is in it; otherwise the folder stays the
/// service user's alone, and the installer's own folder is the one to use.
/// On Linux the folder is `/run/virtues`, which a tmpfiles rule makes.
pub fn ensure_run_dir() {
    if crate::install_manifest::platform() != Platform::Macos {
        return;
    }
    let dir = run_dir();
    if dir.exists() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        if std::fs::DirBuilder::new().mode(0o750).create(&dir).is_err() {
            return;
        }
        // The mode asked for is masked by the umask; set it outright.
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o750));
        if let (Some(gid), Ok(path)) = (group_id(crate::console_socket::CONSOLE_GROUP), std::ffi::CString::new(dir.as_os_str().as_encoded_bytes())) {
            // SAFETY: `path` is a valid C string; uid -1 leaves the owner as is.
            unsafe { libc::chown(path.as_ptr(), u32::MAX as libc::uid_t, gid) };
        }
    }
}

/// The id of group `name`, or `None` when there is no such group.
#[cfg(unix)]
fn group_id(name: &str) -> Option<libc::gid_t> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: getgrnam returns a pointer to static storage or null; it is read
    // at once, before any other call that could overwrite it.
    let group = unsafe { libc::getgrnam(name.as_ptr()) };
    (!group.is_null()).then(|| unsafe { (*group).gr_gid })
}

/// On a Mac, keep everything the server makes in the state root its own.
///
/// The state root is 0711 there, so a console-group login can pass through
/// to `run`. That lets any local user open a path under it whose name they
/// guess (`lake`, `backups`, `virtues.env`), and the files and folders the
/// server creates would otherwise be 0644 and 0755. So the server's umask is
/// 077, and any direct entry of the state root that it owns and that others
/// can open, except `run`, loses those bits at start. Linux keeps the state
/// root 0750 and its modes as they are.
pub fn keep_state_root_private() {
    if crate::install_manifest::platform() != Platform::Macos {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: umask cannot fail and only affects this process.
        unsafe { libc::umask(0o077) };
        // SAFETY: geteuid cannot fail.
        let me = unsafe { libc::geteuid() };
        let Ok(entries) = std::fs::read_dir(data_dir()) else { return };
        for entry in entries.flatten() {
            if entry.file_name() == "run" {
                continue;
            }
            // Never follow a link: only what is really here, and ours.
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else { continue };
            if meta.file_type().is_symlink() || meta.uid() != me || meta.mode() & 0o077 == 0 {
                continue;
            }
            let private = meta.mode() & 0o7700;
            if let Err(e) = std::fs::set_permissions(entry.path(), std::fs::Permissions::from_mode(private)) {
                tracing::warn!(path = %entry.path().display(), error = %e, "could not make this private to the service user");
            }
        }
    }
}

/// The console socket (`console_socket`): `/run/virtues/console.sock` on
/// Linux, where a tmpfiles rule makes the folder at boot, and
/// `<state root>/run/console.sock` on a Mac, in a folder the service user
/// owns and so can bind in without help.
pub fn console_socket() -> PathBuf {
    run_dir().join("console.sock")
}

/// Where the services write their output on a Mac, which has no journal:
/// `<state root>/logs/<name>.log`, as the LaunchDaemon plists name them.
pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

/// The folder the server writes root requests into on a Mac
/// (`service::request_root_verb`), which launchd watches for the
/// `com.virtues.updater` job.
pub fn request_dir() -> PathBuf {
    data_dir().join("requests")
}

/// The install prefix: `INSTALL_PREFIX`, as the installer writes it into the
/// env file, or `/usr/local`.
pub fn install_prefix() -> PathBuf {
    match std::env::var_os("INSTALL_PREFIX") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => PathBuf::from("/usr/local"),
    }
}

/// The state locations a key in the env file can move, each with its name
/// under the state root when the key is not set. Every `state_path` caller is
/// here, and so is the models folder.
///
/// Root takes these from the install manifest (`state_paths`) and never from
/// the env file, which the service user can write: see
/// [`root_location`].
pub const STATE_LOCATIONS: &[(&str, &str)] = &[
    ("STORAGE_PATH", "lake"),
    ("VIRTUES_SKILL_STATE_DIR", "skills"),
    ("VIRTUES_BACKUP_RECIPIENT", "backup-recipient"),
    ("VIRTUES_BACKGROUNDS_DIR", "backgrounds"),
    ("VIRTUES_CODE_DIR", "code"),
    ("VIRTUES_MAPS_DIR", "maps"),
    ("VIRTUES_MODELS_DIR", "models"),
    ("VIRTUES_PAGE_CONVERSION_DIR", "page-conversion"),
    ("VIRTUES_PUBLICATIONS_DIR", "publications"),
];

/// The env key in [`STATE_LOCATIONS`] that `name` is, by key (`STORAGE_PATH`)
/// or by its folder's name (`lake`), under either name in
/// [`FORMER_STATE_LOCATIONS`].
pub fn location_key(name: &str) -> Option<&'static str> {
    STATE_LOCATIONS
        .iter()
        .find(|(k, n)| *k == name || *n == name)
        .map(|(k, _)| *k)
        .or_else(|| FORMER_STATE_LOCATIONS.iter().find(|(_, k, n)| *k == name || *n == name).map(|(k, _, _)| *k))
}

/// State locations whose key and folder were renamed: (the key now, the key
/// before, the folder's name before). A server keeps the old key in its env
/// file and install.json, and the folder under its old name, until the
/// `skill-folders` repair moves it (`cli/system_repairs.rs`). The repair
/// leaves a link under the old name, so a binary from before the rename
/// still finds the folder.
// TODO(2026-11-30): drop in release B of agents/plan/applet-removal-plan.md.
pub const FORMER_STATE_LOCATIONS: &[(&str, &str, &str)] = &[("VIRTUES_SKILL_STATE_DIR", "VIRTUES_APPLET_STATE_DIR", "applets")];

/// The key `key` had before a rename, if it had one.
pub fn former_location_key(key: &str) -> Option<&'static str> {
    FORMER_STATE_LOCATIONS.iter().find(|(k, _, _)| *k == key).map(|(_, f, _)| *f)
}

/// The folder name `key` has under the state root.
fn location_name(key: &str) -> &str {
    STATE_LOCATIONS.iter().find(|(k, _)| *k == key).map_or(key, |(_, n)| *n)
}

/// `path`, or the folder beside it under its name now when `path` names the
/// folder under its name before the rename and the upgrade has moved it. An
/// env file or install.json written before the move names the old folder.
///
/// Moved means the old name is the link `applets -> skills` and the new
/// folder exists, which is what the move leaves. An empty new folder beside a real old one is not a
/// move: something made it early, and the data is still under the old name.
pub fn moved_location(key: &str, path: PathBuf) -> PathBuf {
    let Some((_, _, former)) = FORMER_STATE_LOCATIONS.iter().find(|(k, _, _)| *k == key) else {
        return path;
    };
    if path.file_name().is_some_and(|n| n == *former)
        && std::fs::read_link(&path).is_ok_and(|t| t == Path::new(location_name(key)))
    {
        if let Some(moved) = path.parent().map(|p| p.join(location_name(key))).filter(|p| p.is_dir()) {
            return moved;
        }
    }
    path
}

/// Where `key`'s folder is under `root` when nothing names it: its name now,
/// or its name before a rename on a server whose folder has not moved yet
/// (the same test as [`moved_location`]).
pub fn default_location(key: &str, root: &Path) -> PathBuf {
    let now = root.join(location_name(key));
    if let Some((_, _, former)) = FORMER_STATE_LOCATIONS.iter().find(|(k, _, _)| *k == key) {
        let before = root.join(former);
        if before.is_dir() && moved_location(key, before.clone()) == before {
            return before;
        }
    }
    now
}

/// Where a root process takes a state location from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootLocation {
    /// The manifest names it, or the env file's value is the default.
    Trusted(PathBuf),
    /// The env file names somewhere else, and the manifest does not confirm
    /// it. Root does not use it.
    Unconfirmed(PathBuf),
}

/// The rule for a root process: the manifest's entry for `key`; else the
/// default under `root` when the env file's value is absent, empty or that
/// default; else [`RootLocation::Unconfirmed`].
///
/// A key renamed in [`FORMER_STATE_LOCATIONS`] also takes the manifest's
/// entry under its old key, and both that and the env file's value are read
/// through [`moved_location`], so a server whose upgrade has moved the folder
/// is not refused over the old folder's name.
pub fn root_location(key: &str, env_value: Option<&std::ffi::OsStr>, manifest: Option<&InstallManifest>, root: &Path) -> RootLocation {
    if let Some(p) = manifest.and_then(|m| m.state_paths.get(key)) {
        return RootLocation::Trusted(p.clone());
    }
    if let Some(p) = manifest.zip(former_location_key(key)).and_then(|(m, former)| m.state_paths.get(former)) {
        return RootLocation::Trusted(moved_location(key, p.clone()));
    }
    let default = default_location(key, root);
    match env_value.filter(|v| !v.is_empty()) {
        None => RootLocation::Trusted(default),
        Some(v) => {
            let v = moved_location(key, PathBuf::from(v));
            if v == default {
                RootLocation::Trusted(default)
            } else {
                RootLocation::Unconfirmed(v)
            }
        }
    }
}

/// The locations this root process found unconfirmed at start, set once by
/// `main`. Empty for any other process.
pub fn unconfirmed_locations() -> &'static [(String, PathBuf)] {
    UNCONFIRMED.get().map_or(&[], Vec::as_slice)
}

static UNCONFIRMED: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();

/// Record what [`unconfirmed_locations`] answers. Called once, at start.
pub fn set_unconfirmed_locations(found: Vec<(String, PathBuf)>) {
    let _ = UNCONFIRMED.set(found);
}

/// The sentence a root command prints when it refuses over
/// [`unconfirmed_locations`].
pub fn unconfirmed_refusal() -> String {
    let lines: Vec<String> = unconfirmed_locations()
        .iter()
        .map(|(key, path)| {
            format!(
                "The env file sets {key} to {}, and install.json doesn't confirm it, so root won't use it. \
                 If that is where it belongs, run: sudo virtues storage set-path {key} {}",
                path.display(),
                path.display()
            )
        })
        .collect();
    lines.join("\n")
}

/// The models folder: `VIRTUES_MODELS_DIR`, or `models` under the state root.
pub fn models_dir() -> PathBuf {
    std::env::var_os("VIRTUES_MODELS_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir().join("models"))
}

/// A folder or file of this server's state.
///
/// Resolution, in order:
///
/// 1. The env var `var`, when it is set and non-empty. The installer writes
///    `STORAGE_PATH` and `VIRTUES_SKILL_STATE_DIR`; the others are for tests
///    and odd layouts.
/// 2. `name` under the state root, when the state root exists.
/// 3. In a debug build only, `dev` resolved against virtues-core's source
///    folder, so `make dev`, `cargo test` and a skill binary run from any
///    folder all name the same place.
/// 4. `name` under the state root, even though the root does not exist yet.
///
/// Keying step 2 on the root rather than on `name` matters: the lake or the
/// skills folder legitimately does not exist on a server that has never
/// written one, and falling back to a source path there would put data
/// somewhere the server never reads.
///
/// A release build skips step 3 because the source folder it was built from
/// is a path on the build machine, a CI runner's checkout. Naming the state
/// root instead means a write fails with an error that names the real folder.
///
/// An empty `var` is treated as unset: systemd hands down `STORAGE_PATH=` as
/// an empty string, and treating that as a path would resolve against the
/// working directory.
pub fn state_path(var: &str, name: &str, dev: &str) -> PathBuf {
    let root = data_dir();
    let on_a_server = root.is_dir();
    pick(std::env::var_os(var), &root, on_a_server, name, dev_checkout(dev))
}

/// The decision in [`state_path`], with every input passed in so it can be
/// tested without a state root on the machine.
fn pick(configured: Option<OsString>, root: &Path, on_a_server: bool, name: &str, dev: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = configured.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    match dev {
        Some(dev) if !on_a_server => dev,
        _ => root.join(name),
    }
}

/// `rel` resolved against virtues-core's source folder, in a debug build.
/// `None` in a release build, whose source folder is not on the machine it
/// runs on.
#[cfg(debug_assertions)]
pub fn dev_checkout(rel: &str) -> Option<PathBuf> {
    Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel))
}

/// `None`: a release build has no source folder to fall back to.
#[cfg(not(debug_assertions))]
pub fn dev_checkout(_rel: &str) -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_root_follows_the_manifest_unless_overridden() {
        assert_eq!(resolve_data_dir(None, None), PathBuf::from(DEFAULT_DATA_DIR));
        let moved = InstallManifest { data_dir: Some(PathBuf::from("/srv/virtues")), ..Default::default() };
        assert_eq!(resolve_data_dir(None, Some(&moved)), PathBuf::from("/srv/virtues"));
        assert_eq!(resolve_data_dir(None, Some(&InstallManifest::default())), PathBuf::from(DEFAULT_DATA_DIR));
        assert_eq!(resolve_data_dir(Some("/tmp/drill".into()), Some(&moved)), PathBuf::from("/tmp/drill"));
        assert_eq!(resolve_data_dir(Some("".into()), Some(&moved)), PathBuf::from("/srv/virtues"));
    }

    #[test]
    fn a_relative_state_root_in_the_manifest_is_ignored() {
        let relative = InstallManifest { data_dir: Some(PathBuf::from("virtues")), ..Default::default() };
        assert_eq!(resolve_data_dir(None, Some(&relative)), PathBuf::from(DEFAULT_DATA_DIR));
    }

    #[test]
    fn sockets_live_in_run_on_linux_and_under_the_state_root_on_a_mac() {
        let root = Path::new("/usr/local/var/virtues");
        assert_eq!(run_dir_for(Platform::Linux, root), PathBuf::from("/run/virtues"));
        assert_eq!(run_dir_for(Platform::Macos, root), PathBuf::from("/usr/local/var/virtues/run"));
    }

    #[test]
    fn root_takes_a_location_from_the_manifest_or_the_default_only() {
        let root = Path::new("/var/lib/virtues");
        let none = InstallManifest::default();
        let trusted = |p: &str| RootLocation::Trusted(PathBuf::from(p));
        assert_eq!(root_location("STORAGE_PATH", None, None, root), trusted("/var/lib/virtues/lake"));
        assert_eq!(root_location("STORAGE_PATH", Some("".as_ref()), Some(&none), root), trusted("/var/lib/virtues/lake"));
        assert_eq!(
            root_location("STORAGE_PATH", Some("/var/lib/virtues/lake".as_ref()), Some(&none), root),
            trusted("/var/lib/virtues/lake")
        );
        assert_eq!(
            root_location("STORAGE_PATH", Some("/mnt/lake".as_ref()), Some(&none), root),
            RootLocation::Unconfirmed(PathBuf::from("/mnt/lake")),
            "a value the manifest doesn't confirm is not used"
        );
        let mut recorded = InstallManifest::default();
        recorded.state_paths.insert("STORAGE_PATH".into(), PathBuf::from("/mnt/lake"));
        assert_eq!(root_location("STORAGE_PATH", Some("/etc".as_ref()), Some(&recorded), root), trusted("/mnt/lake"), "the manifest wins over the env file");
        assert_eq!(root_location("VIRTUES_MODELS_DIR", None, Some(&recorded), root), trusted("/var/lib/virtues/models"));
        assert_eq!(location_key("lake"), Some("STORAGE_PATH"));
        assert_eq!(location_key("STORAGE_PATH"), Some("STORAGE_PATH"));
        assert_eq!(location_key("DATABASE_URL"), None);
    }

    /// The skills folder is found under its old name until the upgrade moves
    /// it, and under its new name afterwards, from install.json's old key, the
    /// env file's old value or neither.
    #[test]
    fn a_renamed_location_is_found_before_and_after_the_move() {
        let key = "VIRTUES_SKILL_STATE_DIR";
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let before = root.join("applets");
        let after = root.join("skills");
        assert_eq!(default_location(key, root), after, "a new server uses the new name");
        std::fs::create_dir_all(&before).unwrap();
        std::fs::create_dir_all(&after).unwrap();
        // An empty `skills` made early, beside the real folder, is not a move.
        assert_eq!(moved_location(key, before.clone()), before);
        std::fs::remove_dir(&after).unwrap();
        let mut m = InstallManifest::default();
        m.state_paths.insert("VIRTUES_APPLET_STATE_DIR".into(), before.clone());
        assert_eq!(default_location(key, root), before);
        assert_eq!(root_location(key, None, Some(&m), root), RootLocation::Trusted(before.clone()));
        assert_eq!(root_location(key, Some(before.as_os_str()), None, root), RootLocation::Trusted(before.clone()));

        std::fs::rename(&before, &after).unwrap();
        std::os::unix::fs::symlink("skills", &before).unwrap();
        assert_eq!(default_location(key, root), after);
        assert_eq!(root_location(key, None, Some(&m), root), RootLocation::Trusted(after.clone()));
        assert_eq!(root_location(key, Some(before.as_os_str()), None, root), RootLocation::Trusted(after.clone()));
        assert_eq!(moved_location(key, root.join("elsewhere")), root.join("elsewhere"));
        assert_eq!(moved_location("STORAGE_PATH", before.clone()), before, "only a renamed key moves");
        assert_eq!(location_key("applets"), Some(key));
        assert_eq!(location_key("VIRTUES_APPLET_STATE_DIR"), Some(key));
    }

    #[test]
    fn a_configured_path_wins_everywhere() {
        let root = Path::new("/srv/virtues");
        for on_a_server in [true, false] {
            for dev in [None, Some(PathBuf::from("/src/data/lake"))] {
                assert_eq!(
                    pick(Some("/mnt/archive/lake".into()), root, on_a_server, "lake", dev),
                    PathBuf::from("/mnt/archive/lake"),
                );
            }
        }
    }

    #[test]
    fn an_empty_configured_value_falls_through() {
        let root = Path::new("/srv/virtues");
        assert_eq!(pick(Some("".into()), root, true, "lake", None), root.join("lake"));
    }

    #[test]
    fn a_server_uses_its_state_root() {
        let root = Path::new("/srv/virtues");
        let dev = Some(PathBuf::from("/src/data/lake"));
        assert_eq!(pick(None, root, true, "lake", dev), root.join("lake"));
    }

    #[test]
    fn a_dev_checkout_without_a_state_root_uses_the_source_folder() {
        let root = Path::new("/srv/virtues");
        let dev = Some(PathBuf::from("/src/data/lake"));
        assert_eq!(pick(None, root, false, "lake", dev), PathBuf::from("/src/data/lake"));
    }

    #[test]
    fn a_release_build_never_names_the_source_folder() {
        // `dev_checkout` returns `None` in a release build. Without a state
        // root on the machine, the answer is still the state root's folder.
        let root = Path::new("/srv/virtues");
        assert_eq!(pick(None, root, false, "lake", None), root.join("lake"));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_dev_fallback_is_absolute_and_cwd_independent() {
        let dev = dev_checkout("../data/lake").expect("a debug build has a source folder");
        assert!(dev.is_absolute(), "dev fallback must not depend on the working directory, got {}", dev.display());
        assert!(dev.ends_with("data/lake"), "unexpected dev path: {dev:?}");
    }
}
