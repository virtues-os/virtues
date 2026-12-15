//! The morning card: yesterday's day page and today's calendar, in a small
//! window in the lower right corner of the screen, once a morning.
//!
//! The poll thread calls [`MorningCard::tick`] every ten seconds. Between
//! 5 AM and noon, on a day the card has not shown yet, and while you are at
//! the Mac, it asks your server whether there is a card (`GET /api/morning`,
//! virtues-core/src/server/api/morning.rs). There is one once yesterday's
//! page is written, unless you turned the card off on This Mac. Then it
//! opens a hidden window on the card's page (apps/web/src/routes/(card)).
//!
//! The page loads the cover and then calls `morning_card_size`, which places
//! the window in the corner and shows it. That first call records the day,
//! so a card that never got as far as showing is tried again later.
//!
//! The window floats above other apps' windows on every desktop space, but
//! not over an app in full screen. Clicking it makes Virtues the active app,
//! as a click on any window does; closing the card hands the screen back to
//! the app that was in front. A card still up at noon goes away by itself.
//!
//! Set `VIRTUES_FORCE_MORNING_CARD=1` to see the card on launch, at any
//! hour, whether or not it showed today.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, Timelike};
use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder, WindowEvent};

const LABEL: &str = "morning";
/// The card's page: apps/web/src/routes/(card)/morning-card.
const ROUTE: &str = "morning-card";
/// The event that asks the app's window to open a route (`onOpenRoute` in
/// apps/web/src/lib/tauri/bridge.ts).
const OPEN_ROUTE_EVENT: &str = "virtues://open-route";
/// The morning: the card shows from 5 AM, and not from noon on.
const FROM_HOUR: u32 = 5;
const UNTIL_HOUR: u32 = 12;
/// A card still up at noon stays at least this long after it showed.
const LEAST_UP: Duration = Duration::from_secs(30 * 60);
/// How often to ask your server again while yesterday's page is not written.
const ASK_EVERY: Duration = Duration::from_secs(5 * 60);
/// How long the page has to show the card before its window is let go.
const SHOW_LIMIT: Duration = Duration::from_secs(60);
/// You are at the Mac when a key or the pointer moved this recently.
const ACTIVE_WITHIN_SECS: f64 = 60.0;
/// The card at rest, before its page gives its size.
const REST_SIZE: (f64, f64) = (360.0, 200.0);
/// The card's distance from the edges of the screen.
const INSET: f64 = 16.0;

/// The card's window, from opening to putting away.
struct Card {
    opened_at: Option<Instant>,
    shown_at: Option<Instant>,
    /// The card has been clicked, so Virtues is now the app in front.
    clicked: bool,
    /// The app in front before the card was clicked; `None` when that was
    /// Virtues itself.
    previous: Option<i32>,
}

static CARD: Mutex<Card> = Mutex::new(Card { opened_at: None, shown_at: None, clicked: false, previous: None });

/// The file that holds the date the card last showed.
fn seen_marker() -> PathBuf {
    tauri_plugin_reach::virtues_dir().join("morning-card-seen")
}

fn seen_on(day: NaiveDate) -> bool {
    std::fs::read_to_string(seen_marker()).is_ok_and(|s| s.trim() == day.to_string())
}

fn mark_seen(day: NaiveDate) {
    let marker = seen_marker();
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&marker, day.to_string()) {
        eprintln!("[morning] could not record that the card showed: {e}");
    }
}

/// Whether your server has a card this morning: the card is on and
/// yesterday's page is written. An unreachable server has none.
fn has_a_card() -> bool {
    let Some((200, body)) = crate::get_blocking("/api/morning") else { return false };
    serde_json::from_str::<serde_json::Value>(&body).is_ok_and(|v| v["enabled"] == true && v["yesterday"].is_object())
}

#[derive(Default)]
pub struct MorningCard {
    next_ask: Option<Instant>,
    forced: bool,
}

impl MorningCard {
    pub fn tick(&mut self, app: &AppHandle) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let now = Local::now();

        if app.get_webview_window(LABEL).is_some() {
            let (opened_at, shown_at, clicked) = {
                let card = CARD.lock().unwrap();
                (card.opened_at, card.shown_at, card.clicked)
            };
            match shown_at {
                Some(shown) if now.hour() >= UNTIL_HOUR && shown.elapsed() >= LEAST_UP => put_away(app, None),
                Some(_) => {
                    if !clicked {
                        remember_front_app(app);
                    }
                }
                // The page never showed the card: let the window go, and ask
                // again later.
                None if opened_at.is_some_and(|t| t.elapsed() >= SHOW_LIMIT) => put_away(app, None),
                None => {}
            }
            return;
        }

        let force = !self.forced && std::env::var_os("VIRTUES_FORCE_MORNING_CARD").is_some();
        if !force {
            if !(FROM_HOUR..UNTIL_HOUR).contains(&now.hour()) || seen_on(now.date_naive()) {
                return;
            }
            // Never over the first launch's opening, and only for someone
            // at the Mac to see.
            if app.get_webview_window(crate::opening::LABEL).is_some() || !at_the_mac() {
                return;
            }
            if self.next_ask.is_some_and(|t| Instant::now() < t) {
                return;
            }
        }
        self.forced = true;
        self.next_ask = Some(Instant::now() + ASK_EVERY);
        if !has_a_card() {
            return;
        }
        if let Err(e) = open(app) {
            eprintln!("[morning] could not open the card: {e}");
        }
    }
}

fn open(app: &AppHandle) -> tauri::Result<()> {
    // What the page needs from its shell, as the app's own window gets it
    // (main.rs): the loopback as the backend origin.
    let init = format!(
        "window.__VIRTUES_BACKEND_ORIGIN__ = 'http://127.0.0.1:{}'; window.__VIRTUES_PAIRED__ = true;",
        tauri_plugin_reach::loopback_port()
    );
    let mut builder = WebviewWindowBuilder::new(app, LABEL, crate::own_copy(ROUTE));
    // A dev profile's storage, as the app's own window has, so the card
    // reads the same theme and veil.
    #[cfg(target_os = "macos")]
    if let Some(p) = tauri_plugin_reach::profile() {
        builder = builder.data_store_identifier(crate::profile_store_id(p));
    }
    let window = builder
        .title("Virtues")
        .initialization_script(&init)
        .transparent(true)
        .decorations(false)
        .shadow(true)
        .resizable(false)
        .skip_taskbar(true)
        // Above other apps' windows, below the menu bar and the Dock.
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        // The first click on the card opens it, rather than only bringing
        // Virtues to the front.
        .accept_first_mouse(true)
        .focused(false)
        // Shown by the page's first `morning_card_size`, once it has its cover.
        .visible(false)
        .inner_size(REST_SIZE.0, REST_SIZE.1)
        // The page is the app's own copy and goes nowhere else.
        .on_navigation(|url| url.scheme() == "virtues" && url.host_str() == Some("localhost"))
        .build()?;

    window.on_window_event(|event| {
        if let WindowEvent::Focused(true) = event {
            CARD.lock().unwrap().clicked = true;
        }
    });
    *CARD.lock().unwrap() = Card { opened_at: Some(Instant::now()), shown_at: None, clicked: false, previous: None };
    remember_front_app(app);
    Ok(())
}

/// Note the app in front, to hand the screen back to when the card goes.
fn remember_front_app(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(|| {
            let front = mac::front_app();
            let mut card = CARD.lock().unwrap();
            if !card.clicked {
                card.previous = front;
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

fn at_the_mac() -> bool {
    #[cfg(target_os = "macos")]
    return mac::idle_secs() < ACTIVE_WITHIN_SECS;
    #[cfg(not(target_os = "macos"))]
    false
}

/// Put the card away. With a route, the app's window opens there; without
/// one, the app that was in front before the card was clicked comes back.
fn put_away(app: &AppHandle, route: Option<String>) {
    let previous = {
        let mut card = CARD.lock().unwrap();
        let previous = card.clicked.then_some(card.previous).flatten();
        *card = Card { opened_at: None, shown_at: None, clicked: false, previous: None };
        previous
    };
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
        // Destroyed rather than closed: the app's close handler hides windows
        // (main.rs). Not from inside the page's own call, which is still
        // being answered.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let _ = window.destroy();
        });
    }
    match route {
        Some(route) if route.starts_with('/') && !route.starts_with("//") => {
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.show();
                let _ = main.unminimize();
                let _ = main.set_focus();
            }
            let _ = app.emit_to("main", OPEN_ROUTE_EVENT, route);
        }
        _ => {
            #[cfg(target_os = "macos")]
            if let Some(pid) = previous {
                let _ = app.run_on_main_thread(move || mac::hand_back(pid));
            }
            #[cfg(not(target_os = "macos"))]
            let _ = previous;
        }
    }
}

/// The card's size in points. The window takes it, in the lower right corner
/// of the screen, and the first call shows the window.
#[tauri::command]
pub fn morning_card_size(app: AppHandle, width: f64, height: f64) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let first = {
        let mut card = CARD.lock().unwrap();
        let first = card.shown_at.is_none();
        if first {
            card.shown_at = Some(Instant::now());
        }
        first
    };
    if first {
        mark_seen(Local::now().date_naive());
    }
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(move || mac::place(&window, width, height, first));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, width, height);
}

/// Put the card away until tomorrow. With `route`, the app's window opens there.
#[tauri::command]
pub fn morning_card_done(app: AppHandle, route: Option<String>) {
    put_away(&app, route);
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::{msg_send, sel, MainThreadMarker};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSScreen, NSWindow,
        NSWindowCollectionBehavior, NSWorkspace,
    };
    use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
    use tauri::Manager;

    use super::INSET;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(source_state: i32, event_type: u32) -> f64;
    }
    /// `kCGEventSourceStateCombinedSessionState`.
    const COMBINED_SESSION: i32 = 0;
    /// `kCGAnyInputEventType`.
    const ANY_INPUT: u32 = u32::MAX;

    /// Seconds since a key or the pointer last moved. Needs no permission.
    pub fn idle_secs() -> f64 {
        // SAFETY: a pure query with two plain integer arguments.
        unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, ANY_INPUT) }
    }

    /// The app in front, unless it is Virtues.
    pub fn front_app() -> Option<i32> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid: i32 = unsafe { msg_send![&*app, processIdentifier] };
        (pid != std::process::id() as i32).then_some(pid)
    }

    /// Places the card in the lower right corner of its screen at the given
    /// size, and shows it the first time. Main thread.
    pub fn place(window: &tauri::WebviewWindow, width: f64, height: f64, first: bool) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Ok(ptr) = window.ns_window() else { return };
        // SAFETY: tauri's `ns_window()` pointer, used on the main thread.
        let Some(ns) = (unsafe { ptr.cast::<NSWindow>().as_ref() }) else { return };
        // The first time, the screen you are working on; after that, the
        // one the card is on.
        let screen = if first { NSScreen::mainScreen(mtm) } else { ns.screen().or_else(|| NSScreen::mainScreen(mtm)) };
        let Some(screen) = screen else { return };
        let vis = screen.visibleFrame();
        let w = width.min(vis.size.width - 2.0 * INSET).max(1.0);
        let h = height.min(vis.size.height - 2.0 * INSET).max(1.0);
        let frame = NSRect::new(
            NSPoint::new(vis.origin.x + vis.size.width - INSET - w, vis.origin.y + INSET),
            NSSize::new(w, h),
        );
        ns.setFrame_display(frame, true);
        if first {
            // Every desktop space, but not over an app in full screen,
            // where someone may be presenting.
            ns.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::IgnoresCycle);
            ns.setHasShadow(true);
            // Shown without making Virtues the active app.
            ns.orderFrontRegardless();
        }
        // The shadow follows the card's shape, which the page draws after
        // the frame changes: measure it again once it has.
        ns.invalidateShadow();
        let window = window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            let app = window.app_handle().clone();
            let _ = app.run_on_main_thread(move || {
                let Ok(ptr) = window.ns_window() else { return };
                // SAFETY: tauri's `ns_window()` pointer, used on the main thread.
                if let Some(ns) = unsafe { ptr.cast::<NSWindow>().as_ref() } {
                    ns.invalidateShadow();
                }
            });
        });
    }

    /// Hands the screen back to the app that was in front before the card was
    /// clicked. Main thread.
    pub fn hand_back(pid: i32) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        if !app.isActive() {
            return;
        }
        let Some(target) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else { return };
        // macOS 14 and later activate another app only when the active one
        // yields to it first.
        if app.respondsToSelector(sel!(yieldActivationToApplication:)) {
            // SAFETY: `yieldActivationToApplication:` takes an NSRunningApplication.
            let _: () = unsafe { msg_send![&*app, yieldActivationToApplication: &*target] };
        }
        #[allow(deprecated)]
        target.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}
