//! Moving the app into Applications.
//!
//! A Mac app opened straight from its disk image or from Downloads runs from
//! a read-only or temporary place: macOS runs a downloaded app from a random
//! read-only copy until it has been moved (App Translocation), and a disk
//! image is read-only too. From there the app cannot update itself
//! (bundle_location.rs). So the app offers to move itself, in two places:
//!
//! - the first launch's opening (opening.rs), whose Begin does the move;
//! - a prompt at every other launch from such a place (`offer_at_launch`),
//!   until the person says Not now to this version.
//!
//! The copy goes to a hidden name next to /Applications/Virtues.app and is
//! swapped in only once it is whole, so a failed copy never leaves no app in
//! Applications. An older copy goes to the Trash, not away for good. The
//! copy asks for an administrator's password only when this user lacks the
//! permission to make it. The original is left where it was.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::AppHandle;

use crate::bundle_location::{is_translocated, running_bundle};

const DESTINATION: &str = "/Applications/Virtues.app";

/// Set while a move runs, including while macOS's password prompt is open.
static MOVING: AtomicBool = AtomicBool::new(false);

/// Whether a move is running now. The opening's time limit waits for it, so
/// this copy's window never shows under the password prompt.
pub fn in_progress() -> bool {
    MOVING.load(Ordering::SeqCst)
}

/// Whether a bundle is already in an Applications folder.
fn in_applications(bundle: &Path, home: Option<&Path>) -> bool {
    bundle.starts_with("/Applications")
        || home.is_some_and(|h| bundle.starts_with(h.join("Applications")))
}

/// Where a translocated app really is: the folder the person opened it from,
/// such as Downloads. `None` when the path is not translocated or macOS
/// can't say.
#[cfg(target_os = "macos")]
fn original_of_translocated(bundle: &Path) -> Option<PathBuf> {
    use objc2::rc::Retained;
    use objc2_foundation::{NSString, NSURL};
    use std::ffi::c_void;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        // Security/SecTranslocate.h. The result follows the Create rule.
        fn SecTranslocateCreateOriginalPathForURL(
            translocated_path: *const c_void,
            error: *mut *mut c_void,
        ) -> *mut c_void;
    }

    if !is_translocated(bundle) {
        return None;
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(bundle.to_str()?));
    // SAFETY: NSURL is toll-free bridged to CFURLRef. The returned CFURLRef
    // is owned by us (Create rule), which `from_raw` takes over.
    let original = unsafe {
        let raw = SecTranslocateCreateOriginalPathForURL(
            Retained::as_ptr(&url).cast(),
            std::ptr::null_mut(),
        );
        Retained::<NSURL>::from_raw(raw.cast())?
    };
    Some(PathBuf::from(original.path()?.to_string()))
}

#[cfg(not(target_os = "macos"))]
fn original_of_translocated(_bundle: &Path) -> Option<PathBuf> {
    None
}

/// The bundle to copy into Applications, when the app runs from outside
/// them. For a translocated app that is the original the person opened, and
/// nothing when that original is already in Applications.
pub fn needs_move() -> Option<PathBuf> {
    // A dev profile is a second identity beside the real app; moving it would
    // put a dev build in place of the real /Applications/Virtues.app.
    if !cfg!(target_os = "macos") || tauri_plugin_reach::profile().is_some() {
        return None;
    }
    let running = running_bundle()?;
    let source = if is_translocated(&running) {
        original_of_translocated(&running).unwrap_or(running)
    } else {
        running
    };
    (!in_applications(&source, dirs::home_dir().as_deref())).then_some(source)
}

/// Why a move did not happen, in words the page and the prompt show as is.
#[derive(Debug)]
enum MoveError {
    /// The person closed the password prompt.
    Canceled,
    /// The copy failed. The detail goes to the log only.
    Failed(String),
}

impl MoveError {
    fn message(&self) -> &'static str {
        match self {
            MoveError::Canceled => {
                "You canceled the move. Virtues runs from here for now, where it can't update itself."
            }
            MoveError::Failed(_) => {
                "Virtues couldn't move itself. Drag Virtues to your Applications folder in Finder, then open it there."
            }
        }
    }
}

/// Run as an administrator when this user can't copy into Applications.
/// Arguments: $1 the bundle to copy, $2 the destination, $3 the hidden name
/// the copy is made under, $4 the person's user name, and $5 a folder of
/// theirs where an older copy is put for them to send to the Trash. The copy
/// is handed back to them, or the app's own updater could not replace it.
const ADMIN_SCRIPT: &str = r#"set -e
trap '/bin/rm -rf "$3"' EXIT
/bin/rm -rf "$3"
/usr/bin/ditto "$1" "$3"
/usr/bin/xattr -dr com.apple.quarantine "$3" 2>/dev/null || true
/usr/sbin/chown -R "$4" "$3"
if [ -e "$2" ]; then
  /bin/mv "$2" "$5/Virtues.app"
  /usr/sbin/chown -R "$4" "$5/Virtues.app"
  /bin/mv "$3" "$2" || { /bin/mv "$5/Virtues.app" "$2"; exit 1; }
else
  /bin/mv "$3" "$2"
fi"#;

/// The person running the app, by name, for handing the copy back to them.
fn user_name() -> Result<String, MoveError> {
    let out = Command::new("/usr/bin/id")
        .arg("-un")
        .output()
        .map_err(|e| MoveError::Failed(format!("id: {e}")))?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || name.is_empty() {
        return Err(MoveError::Failed("id printed no user name".into()));
    }
    Ok(name)
}

/// The copy's hidden name next to the destination, while it is being made.
fn incoming() -> PathBuf {
    PathBuf::from(format!("/Applications/.Virtues-incoming-{}", std::process::id()))
}

/// What the unprivileged attempt found.
enum Attempt {
    Done,
    /// This user lacks permission somewhere along the way.
    NeedsAdmin,
}

fn is_permission(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::PermissionDenied
}

/// Copies the bundle in as this user: ditto to the hidden name, clear the
/// quarantine mark, then swap the copy into place and send what it replaced
/// to the Trash.
fn copy_as_user(source: &Path) -> Result<Attempt, MoveError> {
    let tmp = incoming();
    let _ = std::fs::remove_dir_all(&tmp);
    match std::fs::create_dir(&tmp) {
        Ok(()) => {}
        Err(e) if is_permission(&e) => return Ok(Attempt::NeedsAdmin),
        Err(e) => return Err(MoveError::Failed(format!("create {}: {e}", tmp.display()))),
    }
    let ditto = Command::new("/usr/bin/ditto")
        .arg(source)
        .arg(&tmp)
        .output()
        .map_err(|e| MoveError::Failed(format!("ditto: {e}")))?;
    if !ditto.status.success() {
        let _ = std::fs::remove_dir_all(&tmp);
        let why = String::from_utf8_lossy(&ditto.stderr);
        if why.contains("Permission denied") {
            return Ok(Attempt::NeedsAdmin);
        }
        return Err(MoveError::Failed(format!("ditto: {}", why.trim())));
    }
    let _ = Command::new("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&tmp)
        .output();

    let dest = Path::new(DESTINATION);
    let placed = if dest.symlink_metadata().is_ok() {
        swap(&tmp, dest)
    } else {
        std::fs::rename(&tmp, dest)
    };
    match placed {
        Ok(()) => {}
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            if is_permission(&e) {
                return Ok(Attempt::NeedsAdmin);
            }
            return Err(MoveError::Failed(format!("place the copy: {e}")));
        }
    }
    // After a swap, the hidden name holds the copy that was there before.
    if tmp.exists() {
        trash_or_log(&tmp);
    }
    Ok(Attempt::Done)
}

/// Swaps two paths in one step (`renamex_np` with `RENAME_SWAP`), so
/// Applications always holds one whole copy.
#[cfg(target_os = "macos")]
fn swap(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::ffi::{c_char, c_int, c_uint, CString};
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    const RENAME_SWAP: c_uint = 0x2;
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: both are valid NUL-terminated paths for the call's duration.
    if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "macos"))]
fn swap(_a: &Path, _b: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Copies the bundle in as an administrator, through macOS's password prompt.
fn copy_as_admin(source: &Path) -> Result<(), MoveError> {
    let owner = user_name()?;
    let aside = std::env::temp_dir().join(format!("virtues-replaced-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&aside);
    std::fs::create_dir_all(&aside).map_err(|e| MoveError::Failed(format!("create {}: {e}", aside.display())))?;
    // Through argv and `quoted form`, so no path is ever parsed as
    // AppleScript or shell.
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "do shell script \"/bin/sh -c \" & quoted form of item 1 of argv & \" sh \" & quoted form of item 2 of argv & \" \" & quoted form of item 3 of argv & \" \" & quoted form of item 4 of argv & \" \" & quoted form of item 5 of argv & \" \" & quoted form of item 6 of argv with administrator privileges",
            "-e",
            "end run",
            ADMIN_SCRIPT,
        ])
        .arg(source)
        .arg(DESTINATION)
        .arg(incoming())
        .arg(&owner)
        .arg(&aside)
        .output()
        .map_err(|e| MoveError::Failed(format!("osascript: {e}")))?;
    let replaced = aside.join("Virtues.app");
    if replaced.exists() {
        trash_or_log(&replaced);
    }
    let _ = std::fs::remove_dir(&aside);
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    // -128 is AppleScript's "User canceled".
    if why.contains("-128") {
        return Err(MoveError::Canceled);
    }
    Err(MoveError::Failed(format!("as administrator: {}", why.trim())))
}

fn copy_in(source: &Path) -> Result<(), MoveError> {
    match copy_as_user(source)? {
        Attempt::Done => Ok(()),
        Attempt::NeedsAdmin => {
            eprintln!("[move] this user can't write the copy; asking for an administrator's password");
            copy_as_admin(source)
        }
    }
}

/// Sends a path to the person's Trash with NSFileManager, so it can be put
/// back from there. A failure is logged and the path is left where it is.
fn trash_or_log(path: &Path) {
    if let Err(e) = trash(path) {
        eprintln!("[move] could not move {} to the Trash: {e}", path.display());
    }
}

#[cfg(target_os = "macos")]
fn trash(path: &Path) -> Result<(), String> {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use objc2_foundation::{NSString, NSURL};

    let path = path.to_str().ok_or("the path is not UTF-8")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let mut error: *mut AnyObject = std::ptr::null_mut();
    let error_out: *mut *mut AnyObject = &mut error;
    let resulting: *mut *mut AnyObject = std::ptr::null_mut();
    // SAFETY: `trashItemAtURL:resultingItemURL:error:` takes an NSURL and two
    // nullable out-pointers; both outlive the call.
    let ok: Bool = unsafe {
        let fm: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
        msg_send![fm, trashItemAtURL: &*url, resultingItemURL: resulting, error: error_out]
    };
    if ok.as_bool() {
        Ok(())
    } else {
        Err("NSFileManager refused".into())
    }
}

#[cfg(not(target_os = "macos"))]
fn trash(_path: &Path) -> Result<(), String> {
    Err("no Trash on this platform".into())
}

/// Copies the app into Applications, then quits and opens the copy.
async fn move_and_relaunch(app: AppHandle) -> Result<(), MoveError> {
    let Some(source) = needs_move() else {
        return Ok(());
    };
    MOVING.store(true, Ordering::SeqCst);
    let copied = tauri::async_runtime::spawn_blocking(move || copy_in(&source))
        .await
        .map_err(|e| MoveError::Failed(format!("the copy stopped: {e}")))
        .and_then(|r| r);
    if let Err(e) = copied {
        MOVING.store(false, Ordering::SeqCst);
        if let MoveError::Failed(detail) = &e {
            eprintln!("[move] {detail}");
        }
        return Err(e);
    }

    // macOS lets one copy of an app run at a time: opening the new copy while
    // this one still runs would only bring this one forward. So the new copy
    // opens once this process has exited, or after 30 seconds at most.
    if let Err(e) = Command::new("/bin/sh")
        .args([
            "-c",
            "i=0; while /bin/kill -0 \"$2\" 2>/dev/null && [ $i -lt 150 ]; do /bin/sleep 0.2; i=$((i+1)); done; /usr/bin/open \"$1\"",
            "sh",
            DESTINATION,
        ])
        .arg(std::process::id().to_string())
        .spawn()
    {
        // The copy is in place; only the relaunch failed.
        eprintln!("[move] could not open the moved copy: {e}");
    }
    app.exit(0);
    Ok(())
}

/// The opening's Begin calls this when the opening was told the app needs to
/// move. The error is a sentence for the page to show.
#[tauri::command]
pub async fn move_to_applications(app: AppHandle) -> Result<(), String> {
    move_and_relaunch(app).await.map_err(|e| e.message().to_string())
}

/// The file holding the app version whose move offer was declined.
fn declined_marker() -> PathBuf {
    tauri_plugin_reach::virtues_dir().join("move-declined")
}

/// Offers the move at launch when the app runs from outside Applications.
/// Not now, or closing the password prompt it leads to, quiets the offer
/// until a different version of the app opens. Call it on launches that do
/// not play the opening; the opening makes the same offer itself.
pub fn offer_at_launch(app: &AppHandle) {
    if needs_move().is_none() {
        return;
    }
    let version = app.package_info().version.to_string();
    if std::fs::read_to_string(declined_marker()).is_ok_and(|v| v.trim() == version) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        // After the window has shown, so the prompt has something to sit over.
        std::thread::sleep(Duration::from_secs(2));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let pressed = alert(
                "Move Virtues to Applications?",
                "Virtues is running from a disk image or a temporary copy, so it can't update itself. It can move itself to Applications now.",
                &["Move to Applications", "Not now"],
            );
            if pressed != 0 {
                remember_decline(&version);
                return;
            }
            tauri::async_runtime::spawn(async move {
                let Err(e) = move_and_relaunch(handle.clone()).await else { return };
                if matches!(e, MoveError::Canceled) {
                    remember_decline(&version);
                }
                let _ = handle.run_on_main_thread(move || {
                    alert("Virtues didn't move", e.message(), &["OK"]);
                });
            });
        });
    });
}

fn remember_decline(version: &str) {
    let marker = declined_marker();
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&marker, version) {
        eprintln!("[move] could not remember Not now: {e}");
    }
}

/// A modal NSAlert. Returns the index of the button pressed. Main thread only.
#[cfg(target_os = "macos")]
fn alert(title: &str, body: &str, buttons: &[&str]) -> usize {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    // NSAlertFirstButtonReturn; each later button counts up from it.
    const FIRST_BUTTON: isize = 1000;
    // SAFETY: NSAlert's documented selectors, on the main thread (callers run
    // this through `run_on_main_thread`).
    unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&alert, setMessageText: &*NSString::from_str(title)];
        let _: () = msg_send![&alert, setInformativeText: &*NSString::from_str(body)];
        for b in buttons {
            let _: *mut AnyObject = msg_send![&alert, addButtonWithTitle: &*NSString::from_str(b)];
        }
        let ns_app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![ns_app, activateIgnoringOtherApps: true];
        let pressed: isize = msg_send![&alert, runModal];
        (pressed - FIRST_BUTTON).max(0) as usize
    }
}

#[cfg(not(target_os = "macos"))]
fn alert(_title: &str, _body: &str, _buttons: &[&str]) -> usize {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applications_folders_count_as_installed() {
        let home = Path::new("/Users/nick");
        assert!(in_applications(Path::new("/Applications/Virtues.app"), Some(home)));
        assert!(in_applications(Path::new("/Users/nick/Applications/Virtues.app"), Some(home)));
    }

    #[test]
    fn disk_images_downloads_and_translocation_do_not() {
        let home = Path::new("/Users/nick");
        for p in [
            "/Volumes/Virtues/Virtues.app",
            "/Users/nick/Downloads/Virtues.app",
            "/private/var/folders/xy/T/AppTranslocation/1A2B/d/Virtues.app",
            "/ApplicationsOld/Virtues.app",
        ] {
            assert!(!in_applications(Path::new(p), Some(home)), "{p}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_path_that_is_not_translocated_has_no_original() {
        assert_eq!(original_of_translocated(Path::new("/Applications/Virtues.app")), None);
    }

    #[test]
    fn error_messages_say_what_to_do_and_carry_no_detail() {
        let failed = MoveError::Failed("ditto: Read-only file system (os error 30)".into());
        assert!(!failed.message().contains("os error"));
        assert!(failed.message().contains("Applications"));
        assert!(MoveError::Canceled.message().starts_with("You canceled"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swap_exchanges_two_folders() {
        let dir = std::env::temp_dir().join(format!("app-location-swap-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("new"), b"").unwrap();
        std::fs::write(b.join("old"), b"").unwrap();
        swap(&a, &b).unwrap();
        assert!(b.join("new").exists() && a.join("old").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
