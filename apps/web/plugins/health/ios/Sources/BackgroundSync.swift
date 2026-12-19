import BackgroundTasks
import Foundation
import UIKit

// Drain the outbox to the box (defined in the reach plugin's ffi.rs).
@_silgen_name("virtues_drain_blocking")
private func virtues_drain_blocking(_ timeoutSecs: Int32) -> Int32

// Move share-sheet saves onto the outbox (the reach plugin's ShareInbox.swift).
@_silgen_name("virtues_share_inbox_drain")
private func virtues_share_inbox_drain() -> Int32

// The photos collector (the photos plugin's PhotosPlugin.swift).
@_silgen_name("virtues_photos_collect")
private func virtues_photos_collect()
@_silgen_name("virtues_photos_history_held")
private func virtues_photos_history_held() -> Int32

/// Movement-independent background sync via `BGProcessingTask`.
///
/// Significant-location wakes only fire when you *move*; a stationary phone
/// would never sync while closed. `BGProcessingTask` is iOS's periodic "you're
/// idle (usually charging + on Wi-Fi), here's a longer window" — we use it to
/// collect fresh health samples and drain the whole outbox (all streams).
///
/// A second task, `historyTaskId`, is the history window: it asks for
/// external power and a network, so iOS runs it while the phone charges,
/// usually overnight. It runs the Health and Photos history that
/// `HistoryPolicy` holds back while the phone is in use, and asks for another
/// window until neither collector holds any.
///
/// iOS requires the handler be registered during app launch, so `register()` is
/// called from `init_plugin_health` (which runs inside didFinishLaunching).
final class BackgroundSync {
  static let shared = BackgroundSync()
  /// Must match `BGTaskSchedulerPermittedIdentifiers` in the plist.
  private let taskId = "com.virtues.ios.sync"
  private let historyTaskId = "com.virtues.ios.history"
  private var registered = false
  /// Empty drains in a row that end a history window: the collectors have
  /// had time to queue more and queued nothing.
  private let historyIdleDrains = 3

  private init() {}

  func register() {
    if registered { return }
    registered = true
    BGTaskScheduler.shared.register(forTaskWithIdentifier: taskId, using: nil) { [weak self] task in
      self?.handle(task as! BGProcessingTask)
    }
    BGTaskScheduler.shared.register(forTaskWithIdentifier: historyTaskId, using: nil) { [weak self] task in
      self?.handleHistory(task as! BGProcessingTask)
    }
  }

  /// Ask iOS for a history window on charge. A request already waiting is
  /// replaced, so this is safe to call at every pass that holds history.
  func scheduleHistory() {
    let request = BGProcessingTaskRequest(identifier: historyTaskId)
    request.requiresNetworkConnectivity = true
    request.requiresExternalPower = true
    do {
      try BGTaskScheduler.shared.submit(request)
    } catch {
      NSLog("[BackgroundSync] could not ask for a history window: %@", error.localizedDescription)
    }
  }

  /// Start both collectors, which send history now that the phone charges,
  /// and drain until they stop queuing or iOS ends the window.
  private func handleHistory(_ task: BGProcessingTask) {
    var cancelled = false
    var completed = false
    let lock = NSLock()
    /// iOS wants exactly one completion, promptly at expiry.
    let complete = { (success: Bool) in
      lock.lock()
      let first = !completed
      completed = true
      lock.unlock()
      if first { task.setTaskCompleted(success: success) }
    }
    let work = DispatchWorkItem { [weak self] in
      guard let self = self else { return }
      HealthCollector.shared.collectAll()
      virtues_photos_collect()
      var idle = 0
      while idle < self.historyIdleDrains {
        lock.lock()
        let stop = cancelled
        lock.unlock()
        if stop { break }
        let rc = virtues_drain_blocking(60)
        if rc > 0 {
          idle = 0
        } else {
          idle += 1
          // Give the collectors time to queue the next pages.
          Thread.sleep(forTimeInterval: 10)
        }
        // A Health pass ends when its pages stop; start the next one so the
        // backfill keeps going for as long as the window lasts.
        HealthCollector.shared.collectAll()
      }
      if HealthCollector.shared.historyPending() || virtues_photos_history_held() == 1 {
        self.scheduleHistory()
      }
      NSLog("[BackgroundSync] history window ended")
      complete(true)
    }
    task.expirationHandler = { [weak self] in
      lock.lock()
      cancelled = true
      lock.unlock()
      // The next window picks up where this one stopped.
      self?.scheduleHistory()
      complete(false)
    }
    DispatchQueue.global(qos: .utility).async(execute: work)
  }

  /// Ask iOS to schedule the next run (~15 min out, at its discretion). Call on
  /// foreground/background transitions.
  func schedule() {
    let request = BGProcessingTaskRequest(identifier: taskId)
    request.requiresNetworkConnectivity = true
    request.requiresExternalPower = false
    request.earliestBeginDate = Date(timeIntervalSinceNow: 15 * 60)
    try? BGTaskScheduler.shared.submit(request)
  }

  private func handle(_ task: BGProcessingTask) {
    schedule()  // chain the next one first

    // Collect fresh health samples (location keeps flowing via CLLocationManager),
    // then drain everything queued. Run off the main thread; end on completion.
    let work = DispatchWorkItem {
      HealthCollector.shared.collectAll()
      // Shares first, so one made while the app was closed leaves on this wake
      // rather than waiting for the app to be opened.
      _ = virtues_share_inbox_drain()
      let rc = virtues_drain_blocking(25)
      NSLog("[BackgroundSync] BGProcessingTask drain rc/count=%d", rc)
      task.setTaskCompleted(success: rc >= 0)
    }
    task.expirationHandler = { work.cancel() }
    DispatchQueue.global(qos: .background).async(execute: work)
  }
}

/// Ask iOS for a history window on charge, for the photos collector.
@_cdecl("virtues_history_schedule")
public func virtues_history_schedule() {
  BackgroundSync.shared.scheduleHistory()
}
