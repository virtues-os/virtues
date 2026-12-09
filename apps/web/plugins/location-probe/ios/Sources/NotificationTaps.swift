import Foundation
import UserNotifications
import WebKit

/// Opens the page a tapped notification names.
///
/// Each notice on your server's list has an in-app route (`api::notices`),
/// such as `/task/task_1`. The notification for it carries that route as
/// `route`: beside `aps` when your server sends it through Apple push
/// (`services/virtues-api/src/routes/apns.rs`), and in `userInfo` when this
/// phone posts it itself (`NoticePoster`). Both arrive here as `userInfo`.
///
/// A tap keeps the route until the page takes it (`take_opened_route`):
///
/// - A tap that launches the app arrives before the page has loaded, so the
///   page asks once its shell is up (`notificationTaps.ts`).
/// - A tap while the app is running calls `window.__virtuesNotificationOpened`,
///   and the page asks then.
///
/// This is the app's one notification-center delegate. iOS hands a tap that
/// launched the app only to a delegate set before launching finishes, so
/// `start` runs from plugin init, inside didFinishLaunching.
final class NotificationTaps: NSObject, UNUserNotificationCenterDelegate {
  static let shared = NotificationTaps()

  private let lock = NSLock()
  private var opened: String?
  private weak var webview: WKWebView?

  private override init() {}

  func start() {
    UNUserNotificationCenter.current().delegate = self
  }

  func attach(_ webview: WKWebView) {
    self.webview = webview
  }

  /// The route of the notification last tapped, once.
  func take() -> String? {
    lock.lock()
    defer { lock.unlock() }
    let route = opened
    opened = nil
    return route
  }

  /// Nothing shows while the app is open, as before this delegate existed:
  /// the Inbox is on screen (NoticePoster, rule 3).
  func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    completionHandler([])
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    defer { completionHandler() }
    guard response.actionIdentifier == UNNotificationDefaultActionIdentifier,
      let route = response.notification.request.content.userInfo["route"] as? String,
      Self.isRoute(route)
    else { return }
    lock.lock()
    opened = route
    lock.unlock()
    DispatchQueue.main.async {
      self.webview?.evaluateJavaScript(
        "window.__virtuesNotificationOpened && window.__virtuesNotificationOpened()",
        completionHandler: nil)
    }
  }

  /// The check virtues-api makes: a path inside the app of at most 256
  /// bytes, printable ASCII with no spaces. `//` would be another host.
  static func isRoute(_ route: String) -> Bool {
    route.utf8.count <= 256 && route.hasPrefix("/") && !route.hasPrefix("//")
      && route.unicodeScalars.allSatisfy { $0.value > 0x20 && $0.value < 0x7f }
  }
}
