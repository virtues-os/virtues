import SwiftRs
import Tauri
import UIKit
import WebKit

class RowsArgs: Decodable {
  let limit: Int?
  let fixesOnly: Bool?
}

class SignInArgs: Decodable {
  let url: String
}

class LocationProbePlugin: Plugin {
  /// The one moment Tauri hands a plugin the webview. Shell keyboard behavior
  /// (programmatic-focus keyboard, scroll-view parking) hooks in here — see
  /// KeyboardShell.swift for why it lives in this plugin.
  @objc public override func load(webview: WKWebView) {
    KeyboardShell.attach(webview)
    NotificationTaps.shared.attach(webview)
  }

  /// Explicit user opt-in ("Enable"): prompt for permission if undetermined,
  /// then start collecting.
  @objc public func startProbe(_ invoke: Invoke) throws {
    DispatchQueue.main.async { LocationProbe.shared.start(prompt: true) }
    invoke.resolve(["started": true])
  }

  /// The opt-in, answered: prompt if undetermined, start collecting on a
  /// grant, and resolve with the person's answer — not before it, as
  /// `startProbe` does. See `LocationProbe.requestPermission`. Not named
  /// `requestPermission(s)`: Tauri's `Plugin` base class owns that name.
  @objc public func requestLocation(_ invoke: Invoke) throws {
    LocationProbe.shared.requestPermission { invoke.resolve(["status": $0]) }
  }

  /// The current location authorization. Never prompts.
  @objc public func status(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      invoke.resolve(["status": LocationProbe.shared.authorizationString()])
    }
  }

  /// Open this app's page in the Settings app — the only way back from a
  /// denied permission, since iOS never shows a sheet twice. Resolves whether
  /// iOS opened it.
  @objc public func openSettings(_ invoke: Invoke) throws {
    DispatchQueue.main.async {
      guard let url = URL(string: UIApplication.openSettingsURLString) else {
        invoke.resolve(["opened": false])
        return
      }
      UIApplication.shared.open(url, options: [:]) { invoke.resolve(["opened": $0]) }
    }
  }

  /// Launch auto-resume: start collecting only if already authorized; never
  /// prompts. Called on every launch (incl. cold background relaunch).
  @objc public func resumeProbe(_ invoke: Invoke) throws {
    DispatchQueue.main.async { LocationProbe.shared.start(prompt: false) }
    invoke.resolve(["started": true])
  }

  /// Open a service's sign-in in Apple's sign-in sheet (SignInSheet.swift).
  /// Resolves when the sheet closes, with `finished`, `closed` or `failed`.
  @objc public func signIn(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(SignInArgs.self)
    guard let url = URL(string: args.url), url.scheme == "https" || url.scheme == "http" else {
      invoke.reject("A sign-in address starts with https://.")
      return
    }
    SignInSheet.shared.open(url, over: { self.manager.viewController?.view.window }) {
      invoke.resolve(["outcome": $0])
    }
  }

  /// Whether the server can reach this phone. Never prompts.
  @objc public func pushStatus(_ invoke: Invoke) throws {
    PushRegistrar.shared.status { invoke.resolve(["status": $0]) }
  }

  /// The owner pressed "Allow": the OS sheet if it has never been shown, then
  /// register and report. Resolves once the box has the answer.
  @objc public func requestPush(_ invoke: Invoke) throws {
    PushRegistrar.shared.request { invoke.resolve(["status": $0]) }
  }

  /// The route of the notification the owner last tapped, once. Resolves with
  /// no `route` when there is none. See NotificationTaps.swift.
  @objc public func takeOpenedRoute(_ invoke: Invoke) throws {
    if let route = NotificationTaps.shared.take() {
      invoke.resolve(["route": route])
    } else {
      invoke.resolve([:])
    }
  }

  /// Return the rows the native side has written to SQLite.
  @objc public func readRows(_ invoke: Invoke) throws {
    let args = try? invoke.parseArgs(RowsArgs.self)
    let rows = LocationProbe.shared.readRows(
      limit: args?.limit ?? 200, fixesOnly: args?.fixesOnly ?? false)
    invoke.resolve(["rows": rows])
  }
}

@_cdecl("init_plugin_location_probe")
func initPlugin() -> Plugin {
  // Start the reach recovery watchdog at launch (runs inside didFinishLaunching):
  // heals the iroh socket on every network-path change + app foreground so the
  // box is reachable whenever it's up — no force-quit.
  ReachMonitor.shared.start()
  // Register for MetricKit's daily battery/network/location digests.
  Metrics.shared.start()
  // Keep the box told where it can reach this phone. Installs the token
  // callback on the app delegate, then reports on every foreground — never on a
  // background relaunch, and never prompts. See PushRegistrar.swift.
  PushRegistrar.shared.start()
  // Open the page a tapped notification names. It has to be the notification
  // center's delegate before launching finishes, or iOS drops the tap that
  // launched the app. See NotificationTaps.swift.
  NotificationTaps.shared.start()
  // Show the box's notices: the reach plugin hands over its list after each
  // upload that reached the box. See NoticePoster.swift.
  NoticePoster.shared.start()
  // The deferred ask for Always runs on a launch or a return to the
  // foreground, never in the burst that granted While Using.
  LocationProbe.shared.installAlwaysEscalation()
  return LocationProbePlugin()
}
