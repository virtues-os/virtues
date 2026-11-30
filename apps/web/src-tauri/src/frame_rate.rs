//! Lets the main window draw at the display's full refresh rate.
//!
//! WKWebView renders pages at about 60 frames a second by default, even on a
//! 120Hz ProMotion display, while native AppKit views around it run at 120.
//! Every animation in the app then looks half as smooth as the window chrome
//! and as Chromium-based apps on the same screen. The cap is WebKit's
//! `PreferPageRenderingUpdatesNear60FPSEnabled` feature, which Safari exposes
//! under Develop > Feature Flags. Turning it off on a live webview takes
//! effect at once: in a bare WKWebView on macOS 27 the frame interval went
//! from 16.7ms to 8.3ms.
//!
//! The switch is WebKit SPI (`+[WKPreferences _features]`,
//! `-[WKPreferences _setEnabled:forFeature:]`), under the macos-private-api
//! flag this app already ships with. Every step checks that the SPI and the
//! feature exist, so a WebKit that renames or drops them leaves the default
//! cap in place instead of crashing.
//!
//! A display that tops out at 60Hz is unaffected, and ProMotion still drops
//! the rate when nothing on the page moves.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, sel};
use objc2_foundation::{NSArray, NSString};
use objc2_web_kit::WKWebView;
use tauri::{Runtime, WebviewWindow};

const CAP_FEATURE: &str = "PreferPageRenderingUpdatesNear60FPSEnabled";

/// Turns off WebKit's 60fps cap for `window`'s webview.
pub fn uncap<R: Runtime>(window: &WebviewWindow<R>) {
    let result = window.with_webview(|pw| {
        // SAFETY: on macOS `inner()` is the window's WKWebView, alive for the
        // duration of this call, which runs on the main thread.
        let Some(wk) = (unsafe { Retained::retain(pw.inner().cast::<WKWebView>()) }) else { return };
        if !unsafe { set_cap(&wk, false) } {
            eprintln!("[frame-rate] this WebKit has no {CAP_FEATURE}; staying at its default rate");
        }
    });
    if let Err(e) = result {
        eprintln!("[frame-rate] could not reach the webview: {e}");
    }
}

/// Sets the cap on `wk`'s live preferences. Returns false when the SPI or the
/// feature is missing.
///
/// # Safety
/// Main thread only, with a live WKWebView.
unsafe fn set_cap(wk: &WKWebView, enabled: bool) -> bool {
    let prefs = wk.configuration().preferences();
    let cls = class!(WKPreferences);
    let has_features: bool = msg_send![cls, respondsToSelector: sel!(_features)];
    let has_setter: bool = msg_send![&*prefs, respondsToSelector: sel!(_setEnabled:forFeature:)];
    if !has_features || !has_setter {
        return false;
    }
    let features: Option<Retained<NSArray<AnyObject>>> = msg_send![cls, _features];
    let Some(features) = features else { return false };
    let want = NSString::from_str(CAP_FEATURE);
    for feature in features.iter() {
        let key: Option<Retained<NSString>> = msg_send![&*feature, key];
        if key.is_some_and(|k| k.isEqualToString(&want)) {
            let _: () = msg_send![&*prefs, _setEnabled: Bool::new(enabled), forFeature: &*feature];
            return true;
        }
    }
    false
}
