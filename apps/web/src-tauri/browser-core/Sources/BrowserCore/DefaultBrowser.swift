// Virtues as your default browser (agents/plan/mac-browser-plan.md, slice 7).
// The app declares web links and HTML documents in its Info.plist; a link
// opened that way arrives in Rust (`web_pages::opened`). Asking macOS to make
// the app the default shows the system's own confirmation.
//
// Passkeys on websites need Apple's web browser entitlement
// (`com.apple.developer.web-browser.public-key-credential`). WebKit offers
// them by itself once the signed app carries it, so there is no code for
// them here; the key goes into entitlements.plist when Apple grants it.

import AppKit

extension Core {
    /// Whether this app opens web links now.
    func isDefaultBrowser() -> Bool {
        guard let probe = URL(string: "https://example.com"),
              let app = NSWorkspace.shared.urlForApplication(toOpen: probe) else { return false }
        return app.standardizedFileURL == Bundle.main.bundleURL.standardizedFileURL
    }

    func reportDefaultBrowser() {
        emit(["type": "default_browser", "is": isDefaultBrowser()])
    }

    /// Ask macOS to open web links in this app. It asks you to confirm.
    func makeDefaultBrowser() {
        let app = Bundle.main.bundleURL
        NSWorkspace.shared.setDefaultApplication(at: app, toOpenURLsWithScheme: "http") { _ in
            NSWorkspace.shared.setDefaultApplication(at: app, toOpenURLsWithScheme: "https") { _ in
                DispatchQueue.main.async {
                    MainActor.assumeIsolated { Core.shared.reportDefaultBrowser() }
                }
            }
        }
    }
}
