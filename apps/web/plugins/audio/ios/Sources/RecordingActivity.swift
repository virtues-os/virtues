import ActivityKit
import Foundation
import UIKit

/// The Lock Screen card: "Virtues recording" or "Virtues paused", with one
/// button that pauses or resumes. The card is a Live Activity, drawn by the
/// VirtuesControls extension (RecordingActivity.swift there); this half
/// starts, updates and ends it from the recorder's process.
///
/// It shows the state and the one action, never anything about the day: the
/// Lock Screen is readable by anyone holding the phone.
///
/// iOS only lets an app START a Live Activity while it is in the foreground,
/// and ends one after about 8 hours. So the card starts when Virtues opens
/// with recording on, the recorder updates it from the background on every
/// state change, and an activity older than `restartAfter` is replaced the
/// next time the app opens. Turning recording off ends it.
///
/// A recorder that dies cannot update the card, so every update carries a
/// stale date `staleAfter` ahead, and the heartbeat pushes it forward every
/// `staleRefresh`. Past it the extension draws "Virtues stopped".
@available(iOS 17.0, *)
public struct RecordingActivityAttributes: ActivityAttributes {
  /// Must match the extension's copy field for field: ActivityKit decodes
  /// this in the other process.
  public struct ContentState: Codable, Hashable {
    /// "recording", "paused" (by you), "muted" (your hours or a place), or
    /// "carplay".
    public var mode: String
    /// When the running kept stretch began, while recording.
    public var since: Date?
    /// When a pause ends; nil while it runs until you resume.
    public var until: Date?
    /// "schedule" or "place" while muted.
    public var rule: String?
    /// A "record anyway" override is running.
    public var overridden: Bool
  }

  public var startedAt: Date
}

@available(iOS 17.0, *)
enum RecordingActivity {
  static let staleAfter: TimeInterval = 45 * 60
  static let staleRefresh: TimeInterval = 10 * 60
  static let restartAfter: TimeInterval = 7 * 3600

  private static var lastState: RecordingActivityAttributes.ContentState?
  private static var lastStaleRefresh: Date?

  /// Bring the card in line with the shared defaults. Main thread only.
  /// `heartbeat` is the recorder's minute tick: it only moves the stale date.
  static func sync(_ d: UserDefaults?, heartbeat: Bool = false) {
    guard let d = d else { return }
    let now = Date()
    let live = Activity<RecordingActivityAttributes>.activities.filter {
      $0.activityState == .active || $0.activityState == .stale
    }
    guard d.bool(forKey: AudioRecorder.enabledMirrorKey),
          ActivityAuthorizationInfo().areActivitiesEnabled
    else {
      end(live)
      return
    }
    let state = read(d, now: now)
    if heartbeat {
      guard state == lastState,
            lastStaleRefresh.map({ now.timeIntervalSince($0) >= staleRefresh }) ?? true
      else { return }
    }
    lastState = state
    lastStaleRefresh = now
    let content = ActivityContent(state: state, staleDate: now + staleAfter)
    let active = UIApplication.shared.applicationState == .active

    guard let current = live.first else {
      if active { request(content, now: now) }
      return
    }
    close(Array(live.dropFirst()))
    if active, now.timeIntervalSince(current.attributes.startedAt) >= restartAfter {
      close([current])
      request(content, now: now)
    } else {
      Task { await current.update(content) }
    }
  }

  private static func request(
    _ content: ActivityContent<RecordingActivityAttributes.ContentState>, now: Date
  ) {
    _ = try? Activity.request(
      attributes: RecordingActivityAttributes(startedAt: now), content: content, pushType: nil)
  }

  /// Recording is off: no card, and the next sync starts from scratch.
  private static func end(_ activities: [Activity<RecordingActivityAttributes>]) {
    lastState = nil
    close(activities)
  }

  private static func close(_ activities: [Activity<RecordingActivityAttributes>]) {
    for a in activities {
      Task { await a.end(nil, dismissalPolicy: .immediate) }
    }
  }

  /// The same reading of the shared defaults the control and the widget make
  /// (RecordingState.read in the extension), so the three never disagree.
  private static func read(_ d: UserDefaults, now: Date) -> RecordingActivityAttributes.ContentState {
    let rule = d.string(forKey: AudioRecorder.ruleMirrorKey)
    var mode = d.string(forKey: AudioRecorder.overrideModeKey)
    let until = (d.object(forKey: AudioRecorder.overrideUntilKey) as? NSNumber)
      .map { Date(timeIntervalSince1970: $0.doubleValue) }
    if let u = until, now >= u { mode = nil }
    if mode == "record", rule == nil { mode = nil }

    if d.bool(forKey: AudioRecorder.carPlayKey) {
      return .init(mode: "carplay", since: nil, until: nil, rule: nil, overridden: false)
    }
    if mode == "silence" {
      return .init(mode: "paused", since: nil, until: until, rule: nil, overridden: false)
    }
    if rule != nil, mode != "record" {
      return .init(mode: "muted", since: nil, until: nil, rule: rule, overridden: false)
    }
    return .init(
      mode: "recording", since: keptSince(d, now: now), until: nil, rule: nil,
      overridden: mode == "record")
  }

  /// Start of the kept stretch still running, from the widget's strip.
  private static func keptSince(_ d: UserDefaults, now: Date) -> Date? {
    guard let str = d.string(forKey: AudioRecorder.stretchesKey),
          let data = str.data(using: .utf8),
          let rows = (try? JSONSerialization.jsonObject(with: data)) as? [[Double]],
          let last = rows.last, last.count == 3, last[2] == 1,
          now.timeIntervalSince1970 - last[1] < 5 * 60
    else { return nil }
    return Date(timeIntervalSince1970: last[0])
  }
}
