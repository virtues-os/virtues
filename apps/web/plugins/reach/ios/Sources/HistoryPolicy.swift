import Foundation
import Network
import UIKit

// Which pairing this phone has (this plugin's own ffi.rs).
@_silgen_name("virtues_pairing_key")
private func virtues_pairing_key(_ buffer: UnsafeMutablePointer<CChar>, _ length: Int) -> Int32

/// When a collector may send history: what was on the phone before it began
/// sending, older than `recentDays`. New things and the last two weeks always
/// go. History is the bulk of a first sync (years of Health, a whole photo
/// library), and sending it while the phone is in use made a newly paired
/// phone slow and hot.
///
/// The answer, from `virtues_history_allowance`:
///   2  full: the phone is charging on a network that is not metered, it is
///      not in Low Power Mode and it is not hot. History goes as fast as it can.
///   1  slow: history has waited `fallbackDays` for a charge and still is not
///      done, and the app is open on screen. A small batch every few minutes,
///      so someone who rarely charges at home still gets their history.
///   0  wait.
/// Low Power Mode and a serious or critical thermal state make it 0 whatever
/// else is true.
///
/// When the answer rises (to 1 as the app comes on screen, or to 2 as the
/// phone goes on charge), `historyOpenNotification` is posted, so a collector
/// holding history starts at once instead of at its next pass.
///
/// The state is read from UIKit on the main thread and cached, so
/// `virtues_history_allowance` answers on any thread. `start()` runs from
/// `init_plugin_reach`, inside didFinishLaunching.
enum HistoryPolicy {
  /// The last days always sent, whatever the phone is doing.
  static let recentDays = 14
  /// How long history waits for a charge before the slow batches start.
  static let fallbackDays = 3
  /// Posted on the default center when the answer rises.
  static let historyOpenNotification = Notification.Name("virtues.history.open")

  private static let lock = NSLock()
  private static var charging = false
  private static var cheapNetwork = false
  private static var active = false
  private static var lastAnswer: Int32 = 0
  private static var started = false
  private static let monitor = NWPathMonitor()

  static func start() {
    guard !started else { return }
    started = true
    // Must be on, or batteryState always reads .unknown. The location plugin
    // turns it on too; both are the same switch.
    UIDevice.current.isBatteryMonitoringEnabled = true
    let center = NotificationCenter.default
    for name in [
      UIDevice.batteryStateDidChangeNotification,
      UIApplication.didBecomeActiveNotification,
      UIApplication.willResignActiveNotification,
    ] {
      center.addObserver(forName: name, object: nil, queue: .main) { _ in readUIKit() }
    }
    for name in [Notification.Name.NSProcessInfoPowerStateDidChange, ProcessInfo.thermalStateDidChangeNotification] {
      center.addObserver(forName: name, object: nil, queue: nil) { _ in changed() }
    }
    monitor.pathUpdateHandler = { path in
      lock.lock()
      cheapNetwork = path.status == .satisfied && !path.isExpensive && !path.isConstrained
      lock.unlock()
      changed()
    }
    monitor.start(queue: DispatchQueue.global(qos: .utility))
    if Thread.isMainThread { readUIKit() } else { DispatchQueue.main.async { readUIKit() } }
  }

  /// Battery and app state, which UIKit gives only on the main thread.
  private static func readUIKit() {
    let state = UIDevice.current.batteryState
    let isActive = UIApplication.shared.applicationState == .active
    lock.lock()
    charging = state == .charging || state == .full
    active = isActive
    lock.unlock()
    changed()
  }

  /// Post the notification when the answer rises. It reads the clock without
  /// starting it, since nothing here holds history.
  private static func changed() {
    let now = answer(heldSince: heldSince(start: false))
    lock.lock()
    let opened = now > lastAnswer
    lastAnswer = now
    lock.unlock()
    if opened { NotificationCenter.default.post(name: historyOpenNotification, object: nil) }
  }

  static func allowance() -> Int32 {
    answer(heldSince: heldSince(start: true))
  }

  static func unmetered() -> Bool {
    answer(heldSince: nil) == 2
  }

  private static func answer(heldSince: Date?) -> Int32 {
    let info = ProcessInfo.processInfo
    if info.isLowPowerModeEnabled { return 0 }
    if info.thermalState == .serious || info.thermalState == .critical { return 0 }
    lock.lock()
    let (charging, cheap, active) = (self.charging, cheapNetwork, self.active)
    lock.unlock()
    if charging && cheap { return 2 }
    if active, let since = heldSince,
      Date().timeIntervalSince(since) >= TimeInterval(fallbackDays) * 86_400
    {
      return 1
    }
    return 0
  }

  /// When history first waited for this pairing. The clock starts at the
  /// first question, which a collector asks only while it holds history, and
  /// a new pairing starts it again, since a new server gets everything again.
  private static func heldSince(start: Bool) -> Date? {
    var buffer = [CChar](repeating: 0, count: 256)
    guard virtues_pairing_key(&buffer, buffer.count) == 0 else { return nil }
    let key = "virtues.history.heldSince." + String(cString: buffer)
    let defaults = UserDefaults.standard
    if let since = defaults.object(forKey: key) as? Date { return since }
    guard start else { return nil }
    let now = Date()
    defaults.set(now, forKey: key)
    return now
  }
}

/// 1 while the phone charges on an unmetered network, not in Low Power Mode
/// and not hot: the time for heavy work that is not history, such as fetching
/// a favorite's full picture from iCloud. Unlike the allowance it starts no
/// clock. Any thread.
@_cdecl("virtues_power_unmetered")
public func virtues_power_unmetered() -> Int32 {
  HistoryPolicy.unmetered() ? 1 : 0
}

/// Whether a collector may send history now: 0 wait, 1 slow, 2 full. See
/// `HistoryPolicy`. Any thread.
@_cdecl("virtues_history_allowance")
public func virtues_history_allowance() -> Int32 {
  HistoryPolicy.allowance()
}
