// Suspending quiet pages (agents/plan/mac-browser-plan.md, slice 5).
//
// Each page is a WebKit process of its own, about 200 MB for a heavy site.
// A page that has been off screen for `quietAfter` is suspended: its
// `interactionState` (address, back and forward history, scroll position)
// is kept, and its web view and process go. Showing it again makes a new web
// view from that state, which takes a short reload. A page playing sound or
// video, loading, or waiting on a question you have not answered stays.

import AppKit
import WebKit

/// How long a page stays off screen before it is suspended.
let quietAfter: TimeInterval = 30 * 60

@MainActor
final class Suspender {
    static let shared = Suspender()

    /// When each page left the screen.
    var hiddenAt: [String: Date] = [:]
    /// Suspended pages' state, kept until they are shown or closed.
    var saved: [String: Any] = [:]
    var timer: Timer?

    func start() {
        guard timer == nil else { return }
        timer = Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { _ in
            MainActor.assumeIsolated { Suspender.shared.sweep() }
        }
    }

    func hidden(_ id: String) {
        if hiddenAt[id] == nil { hiddenAt[id] = Date() }
    }

    func shown(_ id: String) { hiddenAt[id] = nil }

    func forget(_ id: String) {
        hiddenAt[id] = nil
        saved[id] = nil
    }

    func sweep() {
        let core = Core.shared
        let now = Date()
        for (id, at) in hiddenAt where now.timeIntervalSince(at) >= quietAfter {
            guard let wv = core.pages[id], wv.isHidden, !wv.isLoading,
                  !core.waitingOn(id) else { continue }
            wv.requestMediaPlaybackState { state in
                MainActor.assumeIsolated {
                    guard state == .none || state == .paused else { return }
                    Suspender.shared.suspend(id)
                }
            }
        }
    }

    func suspend(_ id: String) {
        let core = Core.shared
        guard let wv = core.pages[id], wv.isHidden else { return }
        saved[id] = wv.interactionState
        hiddenAt[id] = nil
        core.pages.removeValue(forKey: id)
        core.observers.removeValue(forKey: id)
        Logins.shared.forget(id)
        core.extensionsPage(id, event: "closed")
        wv.stopLoading()
        wv.removeFromSuperview()
        emit(["type": "suspended", "id": id])
    }

    /// Make a suspended page again, where it was left. False when it was
    /// not suspended.
    func restore(_ id: String) -> Bool {
        guard let state = saved.removeValue(forKey: id) else { return false }
        let wv = Core.shared.makePage(id)
        wv.interactionState = state
        return true
    }
}
