//! Two-finger trackpad swipes in the main window, for Back and Forward.
//!
//! WebKit gives the page a trackpad swipe as plain `wheel` events. They carry
//! no start or end, and the momentum events that follow once the fingers lift
//! look like more swiping. AppKit knows the phases, so a local event monitor
//! reads each scroll event before the window gets it and sends the page the
//! finger travel as `swipe:nav` events (`begin`, `move`, `end`, `cancel`). The
//! monitor returns every event unchanged, so pages scroll as before. The page
//! draws the arrow and decides whether the swipe goes anywhere
//! (SwipeNav.svelte).
//!
//! Only swipes that start over the main webview are sent. The Browser pane is
//! a webview of its own with its own history. Nothing is sent while "Swipe
//! between pages" is off in Trackpad settings, or for a mouse wheel.

use std::cell::{Cell, OnceCell};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventPhase, NSView};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

/// One step of a swipe. `dx` is the fingers' travel since the swipe began, in
/// points, positive to the right whatever the scroll direction setting is.
/// `dy` is the vertical travel's size, so the page can tell a sideways swipe
/// from a scroll.
#[derive(Clone, Serialize)]
struct Swipe {
    phase: &'static str,
    dx: f64,
    dy: f64,
}

thread_local! {
    /// The monitor, kept for the life of the app. AppKit stops calling it once
    /// nothing retains it.
    static MONITOR: OnceCell<Retained<AnyObject>> = const { OnceCell::new() };
}

/// Starts reading trackpad swipes over `window`'s webview.
pub fn install<R: Runtime>(window: &WebviewWindow<R>) {
    let app = window.app_handle().clone();
    let label = window.label().to_string();
    let result = window.with_webview(move |pw| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        // SAFETY: on macOS `inner()` is the window's WKWebView, an NSView
        // that outlives this call; retaining it keeps it for the monitor.
        let Some(webview) = (unsafe { Retained::retain(pw.inner().cast::<NSView>()) }) else { return };
        start(app, label, webview, mtm);
    });
    if let Err(e) = result {
        eprintln!("[swipe] could not reach the webview: {e}");
    }
}

fn start<R: Runtime>(app: AppHandle<R>, label: String, webview: Retained<NSView>, mtm: MainThreadMarker) {
    let active = Cell::new(false);
    let dx = Cell::new(0.0_f64);
    let dy = Cell::new(0.0_f64);

    let emit = move |phase: &'static str, dx: f64, dy: f64| {
        let _ = app.emit_to(label.as_str(), "swipe:nav", Swipe { phase, dx, dy });
    };

    let block = RcBlock::new(move |ev: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit passes a live event for the duration of the call.
        let event = unsafe { ev.as_ref() };
        let phase = event.phase();

        if phase.contains(NSEventPhase::Began) {
            active.set(
                event.hasPreciseScrollingDeltas()
                    && NSEvent::isSwipeTrackingFromScrollEventsEnabled()
                    && over_webview(event, &webview, mtm),
            );
            dx.set(0.0);
            dy.set(0.0);
            if active.get() {
                emit("begin", 0.0, 0.0);
            }
        }
        if !active.get() {
            return ev.as_ptr();
        }

        if phase.contains(NSEventPhase::Began) || phase.contains(NSEventPhase::Changed) {
            // With natural scrolling the content follows the fingers, so the
            // delta already points the fingers' way. Without it, it is reversed.
            let sign = if event.isDirectionInvertedFromDevice() { 1.0 } else { -1.0 };
            dx.set(dx.get() + sign * event.scrollingDeltaX());
            dy.set(dy.get() + event.scrollingDeltaY().abs());
            emit("move", dx.get(), dy.get());
        } else if phase.contains(NSEventPhase::Ended) {
            active.set(false);
            emit("end", dx.get(), dy.get());
        } else if phase.contains(NSEventPhase::Cancelled) {
            active.set(false);
            emit("cancel", dx.get(), dy.get());
        }
        ev.as_ptr()
    });

    // SAFETY: the block returns the event it was given, as the monitor requires.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &block) };
    match monitor {
        Some(m) => MONITOR.with(|cell| {
            let _ = cell.set(m);
        }),
        None => eprintln!("[swipe] AppKit refused the scroll monitor"),
    }
}

/// Whether the event is over `webview` in its own window, and not over a view
/// stacked on it, such as the Browser pane's webview.
fn over_webview(event: &NSEvent, webview: &NSView, mtm: MainThreadMarker) -> bool {
    let (Some(window), Some(own)) = (event.window(mtm), webview.window()) else { return false };
    if !std::ptr::eq(Retained::as_ptr(&window), Retained::as_ptr(&own)) {
        return false;
    }
    let Some(content) = window.contentView() else { return false };
    // The content view fills the window from its origin, so a point in window
    // coordinates is also a point in the content view's superview.
    match content.hitTest(event.locationInWindow()) {
        Some(hit) => hit.isDescendantOf(webview),
        None => false,
    }
}
