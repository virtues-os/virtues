//! Pressing both ⌘ keys at once summons Virtues from any app.
//!
//! A registered hotkey (`RegisterEventHotKey`, behind the ⌘⇧Space chord) needs
//! a non-modifier key, so it cannot express two modifiers alone. This module
//! watches modifier changes instead: AppKit sends `flagsChanged` events, and
//! each one carries device bits that tell left ⌘ from right ⌘.
//!
//! A global monitor for `flagsChanged` needs no permission. A spike on macOS 27
//! (2026-12-09) ran an app with neither Accessibility nor Input Monitoring
//! granted: it saw every ⌘ press in other apps, and its `keyDown` monitor saw
//! nothing. So the app sees the modifier keys and never what is typed.
//!
//! The global monitor only sees events sent to other apps. A local monitor
//! covers the case where Virtues is already in front, so the chord behaves the
//! same everywhere. The two never see the same event.

use std::cell::{Cell, OnceCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags};

/// `NX_DEVICELCMDKEYMASK` and `NX_DEVICERCMDKEYMASK` from IOKit's
/// `IOLLEvent.h`. AppKit passes them through in the low, device-dependent bits
/// of `modifierFlags`.
const LEFT_CMD: usize = 0x08;
const RIGHT_CMD: usize = 0x10;

thread_local! {
    /// The monitors, kept for the life of the app. AppKit stops calling a
    /// monitor once nothing retains it.
    static MONITORS: OnceCell<(Retained<AnyObject>, Retained<AnyObject>)> = const { OnceCell::new() };
}

/// What one `flagsChanged` event means for the chord.
///
/// The chord fires once, when the second ⌘ goes down. It fires again only
/// after both ⌘ keys are up, so holding both and letting one go does not fire
/// twice. Any other modifier held at the moment (⇧, ⌥, ⌃) means the person is
/// pressing a shortcut, so the chord does not fire.
fn step(flags: usize, armed: &Cell<bool>) -> bool {
    let left = flags & LEFT_CMD != 0;
    let right = flags & RIGHT_CMD != 0;
    if !left && !right {
        armed.set(true);
        return false;
    }
    let others = NSEventModifierFlags::Shift.0 | NSEventModifierFlags::Option.0 | NSEventModifierFlags::Control.0;
    if left && right && armed.get() && flags & others == 0 {
        armed.set(false);
        return true;
    }
    false
}

/// Starts watching for the chord. Call once, on the main thread, from setup.
pub fn install(on_chord: impl Fn() + 'static) {
    let armed = Rc::new(Cell::new(true));
    let on_chord = Rc::new(on_chord);

    let (g_armed, g_fire) = (armed.clone(), on_chord.clone());
    let global = RcBlock::new(move |ev: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a live event for the duration of the call.
        let flags = unsafe { ev.as_ref() }.modifierFlags().0;
        if step(flags, &g_armed) {
            g_fire();
        }
    });
    let local = RcBlock::new(move |ev: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: as above.
        let flags = unsafe { ev.as_ref() }.modifierFlags().0;
        if step(flags, &armed) {
            on_chord();
        }
        ev.as_ptr()
    });

    let global = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::FlagsChanged, &global);
    // SAFETY: the block returns the event it was given, as the monitor requires.
    let local = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::FlagsChanged, &local) };
    match (global, local) {
        (Some(g), Some(l)) => MONITORS.with(|cell| {
            let _ = cell.set((g, l));
        }),
        _ => eprintln!("[summon] could not watch the ⌘ keys"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: usize = 1 << 20;
    const SHIFT: usize = 1 << 17;

    fn run(events: &[usize]) -> usize {
        let armed = Cell::new(true);
        events.iter().filter(|&&f| step(f, &armed)).count()
    }

    #[test]
    fn both_keys_fire_once() {
        assert_eq!(run(&[CMD | LEFT_CMD, CMD | LEFT_CMD | RIGHT_CMD, CMD | LEFT_CMD, 0]), 1);
    }

    #[test]
    fn right_then_left_fires() {
        assert_eq!(run(&[CMD | RIGHT_CMD, CMD | LEFT_CMD | RIGHT_CMD, 0]), 1);
    }

    #[test]
    fn letting_one_go_and_pressing_again_does_not_refire() {
        let both = CMD | LEFT_CMD | RIGHT_CMD;
        assert_eq!(run(&[CMD | LEFT_CMD, both, CMD | LEFT_CMD, both, 0]), 1);
    }

    #[test]
    fn fires_again_after_both_are_up() {
        let both = CMD | LEFT_CMD | RIGHT_CMD;
        assert_eq!(run(&[CMD | LEFT_CMD, both, 0, CMD | RIGHT_CMD, both, 0]), 2);
    }

    #[test]
    fn one_cmd_key_or_a_double_tap_does_not_fire() {
        assert_eq!(run(&[CMD | LEFT_CMD, 0, CMD | LEFT_CMD, 0]), 0);
    }

    #[test]
    fn another_modifier_held_does_not_fire() {
        assert_eq!(run(&[CMD | SHIFT | LEFT_CMD, CMD | SHIFT | LEFT_CMD | RIGHT_CMD, 0]), 0);
    }
}
