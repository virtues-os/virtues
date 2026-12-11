//! Where the running app's bundle is, and whether this user can replace it.
//!
//! The self-updater (main.rs) replaces the bundle in place: it renames
//! `Virtues.app` aside and moves the new release into its spot. Three places
//! make that impossible for the person running the app:
//!
//! - a disk image, which is read-only;
//! - the read-only copy macOS runs a downloaded app from until it has been
//!   moved (App Translocation);
//! - a copy this user cannot write, such as one another person on this Mac
//!   installed in /Applications.
//!
//! In the first two the update fails every time. In the third,
//! tauri-plugin-updater falls back to AppleScript `with administrator
//! privileges`, so a password prompt would appear out of nowhere in the
//! background. The updater checks `replaceable` first and stays out of all
//! three. The move to Applications (app_location.rs) finds the bundle it
//! copies the same way.

use std::path::{Path, PathBuf};

/// Why this copy of the app cannot replace itself with a newer release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CannotReplace {
    /// It runs from a disk image.
    DiskImage,
    /// It runs from App Translocation's read-only copy, or from another
    /// read-only volume.
    ReadOnly,
    /// This user cannot write to the app or to the folder it is in: another
    /// person on this Mac installed it, or a standard account cannot write
    /// to /Applications. Moving a folder to a new parent needs write access
    /// to the folder itself, so the bundle's own owner matters too.
    NotYours,
}

impl CannotReplace {
    /// A short stable name, for remembering which notice was shown.
    pub fn key(self) -> &'static str {
        match self {
            CannotReplace::DiskImage => "disk_image",
            CannotReplace::ReadOnly => "read_only",
            CannotReplace::NotYours => "not_yours",
        }
    }

    /// The notice's title and body: why the app can't update, and the fix.
    pub fn notice(self) -> (&'static str, &'static str) {
        match self {
            CannotReplace::DiskImage => (
                "Virtues can't update itself from the disk image",
                "Drag Virtues from the disk image to Applications, then open it there.",
            ),
            CannotReplace::ReadOnly => (
                "Virtues can't update itself from here",
                "Move Virtues to your Applications folder in Finder, then open it there.",
            ),
            CannotReplace::NotYours => (
                "Virtues can't update this copy",
                "Your account can't replace it. Download Virtues from virtues.com/downloads and drag it to Applications to update it.",
            ),
        }
    }
}

/// The running app's bundle (`Virtues.app`), when it runs from one. A debug
/// build runs a bare binary in cargo's target dir and has none.
pub fn running_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Virtues.app/Contents/MacOS/virtues
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

/// Whether a path is App Translocation's copy of an app. macOS mounts it
/// under a random `.../AppTranslocation/<uuid>/d/` folder, read-only.
pub fn is_translocated(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "AppTranslocation")
}

/// Whether this user can replace `bundle` the way the updater does. Checks
/// write access to the bundle and to its folder with access(2), which also
/// reports a read-only volume, as `EROFS`.
pub fn replaceable(bundle: &Path) -> Result<(), CannotReplace> {
    if is_translocated(bundle) {
        return Err(CannotReplace::ReadOnly);
    }
    let folder = bundle.parent().unwrap_or(bundle);
    for path in [folder, bundle] {
        writable(path).map_err(|errno| classify(bundle, errno))?;
    }
    Ok(())
}

const EROFS: i32 = 30;

/// What a failed write check means for this bundle.
fn classify(bundle: &Path, errno: i32) -> CannotReplace {
    match errno {
        EROFS if bundle.starts_with("/Volumes") => CannotReplace::DiskImage,
        EROFS => CannotReplace::ReadOnly,
        _ => CannotReplace::NotYours,
    }
}

/// `access(path, W_OK)` for the user running the app; the error is errno.
#[cfg(unix)]
fn writable(path: &Path) -> Result<(), i32> {
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn access(path: *const std::ffi::c_char, mode: std::ffi::c_int) -> std::ffi::c_int;
    }
    const W_OK: std::ffi::c_int = 2;
    // A path with a NUL byte in it can't exist: EINVAL.
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| 22)?;
    // SAFETY: `c` is a valid NUL-terminated string for the call's duration.
    if unsafe { access(c.as_ptr(), W_OK) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
    }
}

#[cfg(not(unix))]
fn writable(_path: &Path) -> Result<(), i32> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translocated_copies_are_never_replaceable() {
        let p = Path::new("/private/var/folders/xy/T/AppTranslocation/1A2B/d/Virtues.app");
        assert!(is_translocated(p));
        assert_eq!(replaceable(p), Err(CannotReplace::ReadOnly));
        assert!(!is_translocated(Path::new("/Applications/Virtues.app")));
    }

    #[test]
    fn a_read_only_volume_under_volumes_is_the_disk_image() {
        assert_eq!(classify(Path::new("/Volumes/Virtues/Virtues.app"), EROFS), CannotReplace::DiskImage);
        assert_eq!(classify(Path::new("/Users/nick/Virtues.app"), EROFS), CannotReplace::ReadOnly);
        // EACCES: another user's copy.
        assert_eq!(classify(Path::new("/Applications/Virtues.app"), 13), CannotReplace::NotYours);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_this_user_owns_is_replaceable_and_a_system_one_is_not() {
        let dir = std::env::temp_dir().join(format!("bundle-location-{}", std::process::id()));
        let bundle = dir.join("Virtues.app");
        std::fs::create_dir_all(&bundle).unwrap();
        assert_eq!(replaceable(&bundle), Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
        // /usr/bin is on the read-only system volume and belongs to root.
        if cfg!(target_os = "macos") {
            assert!(replaceable(Path::new("/usr/bin/true")).is_err());
        }
    }
}
