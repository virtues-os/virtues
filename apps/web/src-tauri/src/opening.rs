//! The Mac app's first launch.
//!
//! Before the app's window shows, `opening.html` (apps/web/static) plays in a
//! transparent window that covers the person's screen: their own desktop dims
//! a little, points light up all over it and spiral into the mark, and Begin
//! grows a sheet of paper out of the mark to exactly where the app's window
//! opens. The page then calls `finish_opening`, which shows the window and
//! closes this one.
//!
//! It plays once, on the first launch of a Mac that is not paired yet. Set
//! `VIRTUES_FORCE_OPENING=1` to see it again on any launch. The move to
//! Applications that its Begin offers does not depend on it: later launches
//! offer the move on their own (`app_location::offer_at_launch`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub(crate) const LABEL: &str = "opening";

/// The file whose presence means the opening has played on this Mac.
fn seen_marker() -> PathBuf {
    tauri_plugin_reach::virtues_dir().join("opening-seen")
}

/// Whether this launch plays the opening.
pub fn wanted(paired: bool) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    std::env::var_os("VIRTUES_FORCE_OPENING").is_some() || (!paired && !seen_marker().exists())
}

/// Opens the opening over the screen `main` will open on. `main` must be
/// built hidden: the opening shows it when the person presses Begin.
pub fn open(app: &AppHandle, main: &WebviewWindow, url: WebviewUrl) -> tauri::Result<()> {
    let Some(monitor) = main.current_monitor()?.or(app.primary_monitor()?) else {
        return main.show();
    };
    let scale = monitor.scale_factor();
    let screen_at = monitor.position().to_logical::<f64>(scale);
    let screen = monitor.size().to_logical::<f64>(scale);
    let window_at = main.outer_position()?.to_logical::<f64>(scale);
    let window = main.outer_size()?.to_logical::<f64>(scale);
    // Where the app's window will appear, in the opening's own points, so the
    // sheet it grows lands exactly on it.
    let frame = format!(
        "window.__VIRTUES_OPENING__ = {{ x: {}, y: {}, w: {}, h: {}, move: {} }};",
        window_at.x - screen_at.x,
        window_at.y - screen_at.y,
        window.width,
        window.height,
        // Begin also moves an app opened from outside Applications
        // (app_location.rs).
        crate::app_location::needs_move().is_some()
    );

    // Recorded before the window opens, so a crash part way through cannot
    // replay the opening on every launch.
    let marker = seen_marker();
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&marker, b"") {
        eprintln!("[opening] could not record that the opening played: {e}");
    }

    let loaded = Arc::new(AtomicBool::new(false));
    let seen_load = loaded.clone();
    WebviewWindowBuilder::new(app, LABEL, url)
        .title("Virtues")
        .initialization_script(&frame)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        // Above every app's windows, below the menu bar and the Dock.
        .always_on_top(true)
        .position(screen_at.x, screen_at.y)
        .inner_size(screen.width, screen.height)
        .focused(true)
        .visible(true)
        // The page is the app's own copy and goes nowhere else.
        .on_navigation(|url| url.scheme() == "virtues" && url.host_str() == Some("localhost"))
        .on_page_load(move |_, payload| {
            if payload.event() == PageLoadEvent::Finished {
                seen_load.store(true, Ordering::SeqCst);
            }
        })
        .build()?;

    // The app's window is hidden behind a window that covers the screen, so
    // nothing may leave it hidden for good. If the page never loads, or the
    // opening is still up long after anyone would read it, the app's window
    // shows and the opening goes. A move to Applications in progress holds
    // the limit off: macOS's password prompt may be open, and this copy's
    // window must not show under it. A move that fails clears the flag, and
    // the page then shows the window itself.
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LOAD_LIMIT);
        if !loaded.load(Ordering::SeqCst) {
            eprintln!("[opening] the page did not load; showing the app");
            finish_opening(handle);
            return;
        }
        std::thread::sleep(SHOW_LIMIT - LOAD_LIMIT);
        while crate::app_location::in_progress() {
            std::thread::sleep(Duration::from_secs(1));
        }
        if handle.get_webview_window(LABEL).is_some() {
            eprintln!("[opening] still up after {}s; showing the app", SHOW_LIMIT.as_secs());
            finish_opening(handle);
        }
    });
    Ok(())
}

/// How long the page has to load before the app's window shows anyway.
const LOAD_LIMIT: Duration = Duration::from_secs(15);
/// The longest the opening stays up, Begin screen included.
const SHOW_LIMIT: Duration = Duration::from_secs(180);

/// How long the opening stays after the app's window shows: long enough for
/// its music to fade out (`opening.html` fades it over 2.4 s).
const LINGER: Duration = Duration::from_millis(2800);

/// Shows the app's window and lets the opening go. The page calls this when
/// its sheet has reached the window's frame, or when Escape skips it.
///
/// The opening is not closed at once, because closing it would cut its music
/// off. Its page clears itself, the window stops taking clicks, and it goes
/// once the music has faded. It is destroyed rather than closed: the app's
/// close handler hides windows instead of closing them (main.rs), which would
/// keep the page and its music alive for the whole session.
#[tauri::command]
pub fn finish_opening(app: AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.set_focus();
    }
    if let Some(opening) = app.get_webview_window(LABEL) {
        let _ = opening.set_ignore_cursor_events(true);
        std::thread::spawn(move || {
            std::thread::sleep(LINGER);
            let _ = opening.destroy();
        });
    }
}
