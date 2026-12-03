//! Where a dev checkout keeps this server's state, on top of the state-root
//! helpers in `virtues_helpers::paths`, which this module re-exports.
//!
//! [`state_path`] lives here because its dev fallback resolves against
//! virtues-core's own source folder (`CARGO_MANIFEST_DIR`) and needs to know
//! when virtues-core itself is under test (`cfg!(test)`). Both of those
//! would mean another crate if this moved.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use virtues_helpers::paths::*;

/// A folder or file of this server's state.
///
/// Resolution, in order:
///
/// 1. The env var `var`, when it is set and non-empty. The installer writes
///    `STORAGE_PATH` and `VIRTUES_SKILL_STATE_DIR`; the others are for tests
///    and odd layouts.
/// 2. `name` under the state root, when the state root exists, except in a
///    test build. Tests run on the same Mac as an installed server, whose
///    state root the test process cannot write and must not change, so a
///    test resolves every state path the way it does on a machine with no
///    server.
/// 3. In a debug build only, `name` under the checkout's gitignored `data/`
///    folder ([`DEV_STATE_ROOT`]), resolved against virtues-core's source
///    folder, so `make dev`, `cargo test` and a skill binary run from any
///    folder all name the same place. Each folder there has the name the
///    same state has under a server's state root.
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
pub fn state_path(var: &str, name: &str) -> PathBuf {
    let root = data_dir();
    let on_a_server = uses_installed(&root);
    let dev = dev_checkout(DEV_STATE_ROOT).map(|d| d.join(name));
    pick(std::env::var_os(var), &root, on_a_server, name, dev)
}

/// Whether this process uses `dir`, a folder an installed server has: the
/// folder exists and this is not a test build. The tests also run on a Mac
/// that runs a server, whose folders the test process cannot write and must
/// not change, so a test build takes the path a machine with no server takes.
pub fn uses_installed(dir: &Path) -> bool {
    !cfg!(test) && dir.is_dir()
}

/// A dev checkout's state root, relative to virtues-core: `data/` at the
/// repo root, which `.gitignore` keeps out of the repo.
const DEV_STATE_ROOT: &str = "../data";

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
        let dev = dev_checkout(DEV_STATE_ROOT).expect("a debug build has a source folder").join("lake");
        assert!(dev.is_absolute(), "dev fallback must not depend on the working directory, got {}", dev.display());
        assert!(dev.ends_with("data/lake"), "unexpected dev path: {dev:?}");
    }
}
