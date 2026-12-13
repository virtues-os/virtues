//! The traffic lights in the Mac app's window.
//!
//! The title bar is an overlay (main.rs), so the page runs to the window's top
//! edge and the three buttons sit in the window's top row: the sidebar's first
//! row (WindowHeader.svelte) while the sidebar shows, and the start of the main
//! view's header (ActionToolbar.svelte) while it is hidden. `place` puts them
//! on that row's centre line, and `end` tells the page where they finish, so
//! the row's controls can follow them.
//!
//! AppKit lays the title bar out again on every resize, a zoom included, and
//! puts the buttons back at its own spot and size each time: 14pt down, above
//! the row's 37pt centre line. So main.rs calls `place` after every resize, not
//! once. tao's `traffic_light_position` re-applies only when its own view
//! redraws, and the webview covers that view, so it lost them after the first
//! resize.
//!
//! The buttons' size and spacing depend on the SDK the app links: 14×16 and
//! 20pt apart with the macOS 15 SDK, 14×14 and 23pt apart with the macOS 26
//! SDK. Both are read from AppKit. The macOS 26 buttons are drawn smaller, to
//! the macOS 15 spacing, so every build shows the same lights (`PITCH`).

use std::cell::OnceCell;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSWindow, NSWindowButton, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// The top row's centre line: the window's 12pt of air, the card's 1pt edge,
/// then half the 48pt main header (`MAIN_HEADER_PX` in sidebarState.svelte.ts).
const CENTRE_Y: f64 = 37.0;
/// The close button's centre: 20pt in from the left edge of the sidebar's
/// glass, or of the main card while the sidebar is hidden. Both stand the
/// window's 12pt of air in from its edge.
const CLOSE_CENTRE_X: f64 = 32.0;
/// The most the buttons' centres stand apart. It is the macOS 15 SDK's
/// spacing, which release builds link. Buttons spaced wider are drawn smaller
/// in proportion, so the macOS 26 SDK's 14pt buttons come out at about 12pt.
const PITCH: f64 = 20.0;

/// The buttons as AppKit lays them out, before `place` changes them.
#[derive(Clone, Copy)]
struct Native {
    /// From one button's centre to the next.
    pitch: f64,
    /// One button's frame. The three are the same size.
    size: NSSize,
}

impl Native {
    /// How much smaller than AppKit's size the buttons are drawn: 1 with the
    /// macOS 15 SDK, 20/23 with the macOS 26 SDK.
    fn scale(self) -> f64 {
        (PITCH / self.pitch).min(1.0)
    }
}

thread_local! {
    /// `native`'s answer, read once. AppKit only builds windows on the main
    /// thread, so this is only ever filled there.
    static NATIVE: OnceCell<Option<Native>> = const { OnceCell::new() };
}

fn buttons(window: &NSWindow) -> Option<[Retained<NSButton>; 3]> {
    Some([
        window.standardWindowButton(NSWindowButton::CloseButton)?,
        window.standardWindowButton(NSWindowButton::MiniaturizeButton)?,
        window.standardWindowButton(NSWindowButton::ZoomButton)?,
    ])
}

/// The buttons' size and spacing, read from a window built the same way as
/// the main one that is never shown. The main window's own buttons cannot be
/// read for this once `place` has resized them. `None` when AppKit gives that
/// window no buttons.
fn native(mtm: MainThreadMarker) -> Option<Native> {
    NATIVE.with(|cell| *cell.get_or_init(|| measure(mtm)))
}

fn measure(mtm: MainThreadMarker) -> Option<Native> {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0));
    // SAFETY: a plain window that is never shown or closed. Dropping it
    // releases it.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            rect,
            style,
            NSBackingStoreType::Buffered,
            true,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitlebarAppearsTransparent(true);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    let [close, miniaturize, _] = buttons(&window)?;
    Some(Native {
        pitch: miniaturize.frame().origin.x - close.frame().origin.x,
        size: close.frame().size,
    })
}

/// Puts the lights on the top row's centre line, at `PITCH` spacing and the
/// size that goes with it. Does nothing in full screen, where macOS shows
/// them in its own bar.
pub fn place(ns_window: *mut c_void) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: tauri's `ns_window()` pointer, used on the main thread.
    let Some(window) = (unsafe { ns_window.cast::<NSWindow>().as_ref() }) else { return };
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let Some(native) = native(mtm) else { return };
    let Some(buttons) = buttons(window) else { return };
    let scale = native.scale();
    let pitch = native.pitch * scale;
    let size = NSSize::new(native.size.width * scale, native.size.height * scale);

    // The buttons sit in the title bar view, inside its container. The
    // container grows until the centre line is its middle, so the buttons
    // fit in it.
    let Some(bar) = (unsafe { buttons[0].superview() }) else { return };
    let Some(container) = (unsafe { bar.superview() }) else { return };
    let height = window.frame().size.height;
    let mut frame = container.frame();
    frame.size.height = 2.0 * CENTRE_Y;
    frame.origin.y = height - frame.size.height;
    container.setFrame(frame);

    for (i, button) in buttons.iter().enumerate() {
        // Window coordinates count up from the bottom edge.
        let centre = NSPoint::new(CLOSE_CENTRE_X + i as f64 * pitch, height - CENTRE_Y);
        let centre = bar.convertPoint_fromView(centre, None);
        // A frame smaller than the bounds draws the button scaled down, its
        // symbols included, and takes clicks only inside the smaller frame.
        // Both are set every time, since AppKit's layout puts the frame back.
        button.setFrameSize(size);
        button.setBoundsSize(native.size);
        button.setFrameOrigin(NSPoint::new(centre.x - size.width / 2.0, centre.y - size.height / 2.0));
    }
}

/// Where the zoom button ends once placed, in points from the window's left
/// edge. The page needs it before the main window exists. `None` when AppKit
/// gives no buttons; the page then keeps its own default.
pub fn end(mtm: MainThreadMarker) -> Option<f64> {
    let native = native(mtm)?;
    let scale = native.scale();
    Some(CLOSE_CENTRE_X + 2.0 * native.pitch * scale + native.size.width * scale / 2.0)
}
