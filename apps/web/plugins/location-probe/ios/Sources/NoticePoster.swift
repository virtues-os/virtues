import Foundation
import UIKit
import UserNotifications

// Rust (reach plugin's ffi.rs): register the function that receives the box's
// notice list after each upload that reached the box. NULL stops it.
@_silgen_name("virtues_set_notice_handler")
private func virtues_set_notice_handler(
  _ handler: (@convention(c) (UnsafePointer<CChar>?, Int32) -> Void)?)

// Rust: ask for the list on the warm connection and hand it over as seen.
// Never dials; blocks up to `timeoutSecs`.
@_silgen_name("virtues_seed_notices")
private func virtues_seed_notices(_ timeoutSecs: Int32)

/// Shows the box's notices on the phone without Apple push.
///
/// The box keeps one list of what is worth a notification: a message that
/// asks you something, an invite for today or tomorrow, a reminder come due,
/// your server needing a look (`GET /api/inbox/notices`). The Mac app shows
/// the same list. While the phone records, it uploads to the box every few
/// minutes, and the reach plugin asks for the list on each upload's
/// connection and hands it here. See agents/plan/inbox-tasks-threads-plan.md,
/// slice 8.
///
/// The rules, each of which is a way this goes wrong:
///
/// 1. **Show a key once.** The keys already shown are kept across launches,
///    so a restart does not buzz for the same message again.
/// 2. **The first list ever only seeds.** A phone that just got this build
///    would otherwise buzz for everything already waiting.
/// 3. **Nothing while the app is open.** The Inbox is on screen, so a list
///    that arrives in the foreground is only noted as seen, and so is the
///    list asked for as the app goes to the background.
/// 4. **A settled thing leaves the lock screen.** A delivered notice whose
///    key is gone from the list (you replied, it was answered) is removed.
///    Your server's own problems are left alone: that part of the list skips
///    a check that fails, so a missing key there does not mean it was fixed.
///    The one summary notice leaves once none of what it summed up remains.
/// 5. **Never ask for permission here.** Notices show only if the owner
///    allowed notifications from the Connection card (`PushRegistrar`).
/// 6. **Leave a pushed notice to Apple.** When your server can reach this
///    phone through Apple push it sends the notices itself, and the list
///    marks each one it sends `pushed` (`api::notices::push`). Those are not
///    posted here and not counted as shown, so if a push never went out, the
///    next list hands the notice back unmarked and it is posted then.
final class NoticePoster {
  static let shared = NoticePoster()

  private let queue = DispatchQueue(label: "com.virtues.notices", qos: .utility)
  private static let shownKey = "virtues.notices.shown"
  /// How many shown keys to keep. Old keys fall off the front; a key that old
  /// is long gone from the box's list.
  private static let keep = 300
  /// Identifiers of notices this poster delivered, so removing settled ones
  /// never touches "Recording paused" or anything else the app posts.
  private static let prefix = "notice:"
  private static let severalId = prefix + "several"
  /// The keys the summary notice stands for, so it can leave with them.
  private static let severalKey = "virtues.notices.several"

  private init() {}

  func start() {
    NotificationCenter.default.addObserver(
      forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil
    ) { _ in NoticePoster.shared.seed() }
    virtues_set_notice_handler { json, backgrounded in
      guard let json else { return }
      // Copy before returning: the string is freed when the call ends.
      let data = Data(String(cString: json).utf8)
      NoticePoster.shared.queue.async {
        NoticePoster.shared.receive(data, backgrounded: backgrounded != 0)
      }
    }
  }

  /// Mark what the app was showing as seen, on the connection it was using.
  private func seed() {
    var task = UIBackgroundTaskIdentifier.invalid
    task = UIApplication.shared.beginBackgroundTask(withName: "virtues.notices.seed") {
      UIApplication.shared.endBackgroundTask(task)
    }
    DispatchQueue.global(qos: .utility).async {
      virtues_seed_notices(4)
      DispatchQueue.main.async { UIApplication.shared.endBackgroundTask(task) }
    }
  }

  private struct Notice: Decodable {
    let key: String
    let kind: String
    let title: String
    let body: String
    let route: String
    /// Absent from a server older than push.
    let pushed: Bool?
  }

  private func receive(_ data: Data, backgrounded: Bool) {
    guard let list = try? JSONDecoder().decode([Notice].self, from: data) else { return }
    let stored = UserDefaults.standard.array(forKey: Self.shownKey) as? [String]
    var shown = stored ?? []
    let fresh = list.filter { $0.pushed != true && !shown.contains($0.key) }
    shown.append(contentsOf: fresh.map(\.key))
    UserDefaults.standard.set(Array(shown.suffix(Self.keep)), forKey: Self.shownKey)

    removeSettled(current: Set(list.map(\.key)))
    guard stored != nil, backgrounded, !fresh.isEmpty else { return }
    UNUserNotificationCenter.current().getNotificationSettings { settings in
      let status = settings.authorizationStatus
      guard status != .denied, status != .notDetermined else { return }
      self.queue.async { self.post(fresh) }
    }
  }

  private func post(_ fresh: [Notice]) {
    let center = UNUserNotificationCenter.current()
    // A handful each get their own; more than that is one, so a busy hour
    // does not stack the lock screen. It never says how many. A tap opens the
    // notice's page, or the Inbox for several (NotificationTaps).
    let batch: [(id: String, title: String, body: String, route: String)] =
      fresh.count <= 3
      ? fresh.map { (Self.prefix + $0.key, $0.title, $0.body, $0.route) }
      : [
        (
          Self.severalId, "A few things need you",
          "\(fresh[0].title), and more. Open Virtues to see them.", "/inbox"
        )
      ]
    if fresh.count > 3 {
      let earlier = UserDefaults.standard.stringArray(forKey: Self.severalKey) ?? []
      UserDefaults.standard.set(earlier + fresh.map(\.key), forKey: Self.severalKey)
    }
    for n in batch {
      let content = UNMutableNotificationContent()
      content.title = n.title
      content.body = n.body
      content.sound = .default
      content.userInfo = ["route": n.route]
      center.add(UNNotificationRequest(identifier: n.id, content: content, trigger: nil))
    }
  }

  private func removeSettled(current: Set<String>) {
    var gone: [String] = []
    let summed = UserDefaults.standard.stringArray(forKey: Self.severalKey) ?? []
    if !summed.isEmpty, !summed.contains(where: current.contains) {
      gone.append(Self.severalId)
      UserDefaults.standard.removeObject(forKey: Self.severalKey)
    }
    let center = UNUserNotificationCenter.current()
    center.getDeliveredNotifications { delivered in
      gone += delivered.map(\.request.identifier).filter {
        guard $0.hasPrefix(Self.prefix), $0 != Self.severalId else { return false }
        let key = String($0.dropFirst(Self.prefix.count))
        return !key.hasPrefix("attention:") && !current.contains(key)
      }
      if !gone.isEmpty { center.removeDeliveredNotifications(withIdentifiers: gone) }
    }
  }
}
