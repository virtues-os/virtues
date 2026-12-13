import AVFoundation
import CallKit
import Foundation
import UIKit
import UserNotifications
import WidgetKit

// Shared outbox enqueue (defined in the reach plugin's ffi.rs). The whole app
// links one static lib, so this resolves by symbol name — no bridging header.
@_silgen_name("virtues_enqueue")
private func virtues_enqueue(_ stream: UnsafePointer<CChar>, _ json: UnsafePointer<CChar>) -> Int32

// The reach plugin (ffi.rs, same linkage) asks this before each upload and
// sends the answer to the server, so the server knows what this stream is
// doing. The function writes one word into the buffer and returns its length.
@_silgen_name("virtues_set_stream_state_provider")
private func virtues_set_stream_state_provider(
  _ stream: UnsafePointer<CChar>,
  _ provider: (@convention(c) (UnsafeMutablePointer<CChar>?, Int32) -> Int32)?)

private func writeStreamState(_ state: String, _ buffer: UnsafeMutablePointer<CChar>?, _ size: Int32) -> Int32 {
  guard let buffer = buffer, size > 1 else { return -1 }
  return state.withCString { s in
    let n = min(strlen(s), Int(size) - 1)
    memcpy(buffer, s, n)
    buffer[n] = 0
    return Int32(n)
  }
}

// One line for the phone's rolling diagnostics log (the location plugin's
// `rows` table; its @_cdecl, same one-static-lib linkage). Any thread.
@_silgen_name("virtues_drain_urgent")
private func virtues_drain_urgent(_ timeoutSecs: Int32) -> Int32

@_silgen_name("virtues_diag_note")
private func virtues_diag_note(_ text: UnsafePointer<CChar>)

// Hand the muted places to the location plugin as OS regions (its @_cdecl,
// same linkage). JSON array of {id, lat, lon, radius_m}; empty clears them.
// The OS then reports enter/exit for them even while location runs coarse,
// and on a cold relaunch whose first fix is too fuzzy to resolve a circle.
@_silgen_name("virtues_location_set_regions")
private func virtues_location_set_regions(_ json: UnsafePointer<CChar>)

private let isoMillis: ISO8601DateFormatter = {
  let f = ISO8601DateFormatter()
  f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
  return f
}()

/// Continuous ambient microphone recorder — **never-stopped capture graph**.
///
/// iOS forbids *starting* the mic from the background, and an `AVAudioRecorder`
/// chunk boundary (`stop()` → new recorder) IS a background start — so it dies at
/// the first ~5-min background boundary. The fix (researched): one `AVAudioEngine`
/// **armed once in the foreground and never stopped**; a continuous input tap
/// downsamples to 16 kHz mono and writes to an `AVAudioFile` that we **rotate**
/// (swap the output file) at chunk boundaries — no stop, no gap, no background
/// start. Each rotated file is a standalone `.m4a` → box pipeline unchanged.
///
/// A quiet room leaves that graph armed and stops the rest. `SoundGate`
/// watches the level of each buffer. After half a minute with nothing above
/// the room's own noise floor, the tap keeps a few seconds in memory and
/// does not convert, encode, or feed the wake phrase. Sound opens a new
/// chunk that starts with those seconds. The quiet stretch is a
/// metadata-only row on the silent path, without `muted_by`.
///
/// Session: `.playAndRecord` + [.mixWithOthers, .allowBluetoothA2DP], built-in mic
/// pinned. The WWDC-lab coexistence recipe: A2DP is output-only so our mic uses the
/// built-in mic while the user's music stays high-quality on their AirPods, and
/// mixing means we're never interrupted → the session stays live 24/7 (phone
/// calls gap us, and CarPlay pauses us by design — see `pausePorts`). No
/// `.defaultToSpeaker`/`.allowBluetooth` — those were the poison pills that
/// forced the speaker / tugged AirPods in our earlier tests.
///
/// Resurrection (safety net for the rare hard interruptions — calls / Siri / media
/// reset). Every arm reconfigures the session the whole phone shares, and that
/// can be heard in everyone's playback, so arms happen only at moments audio is
/// already changing: the foreground, or iOS handing audio back to a recorder
/// that ran in this process (interruption end, device switch, engine config
/// change, media reset, the car leaving), inside a short window after the event.
/// Outside that window, never on a timer or a location wake in the background:
/// iOS refuses a background mic start, so those tries could only ever be heard,
/// never succeed. A recorder that cannot come back waits for the app to open.
public final class AudioRecorder: NSObject {
  public static let shared = AudioRecorder()

  private let chunkSeconds: Double = 300  // rotation interval (gapless — pure cut)
  private let enabledKey = "virtues.audio.enabled"
  private let targetSampleRate = 16000.0
  private let targetBitRate = 24000  // ~24 kbps mono AAC
  // virtues_enqueue back-pressure code (reach ffi.rs): the outbox refused the
  // row for capacity — keep the file, and expect the same answer until acks
  // free space.
  private let rcOutboxCapacity: Int32 = -5

  // Gap-nudge: notify the user if recording is meant to be on but has been silently
  // down for a while (the cases the watchdog can't self-heal — app killed, exotic
  // takeovers). Default ON; user-toggleable. Suppressed during phone calls.
  private let notifyKey = "virtues.audio.notifyOnStop"        // user toggle (default true)
  private let lastGoodKey = "virtues.audio.lastGoodCapture"   // persisted across launches
  private let gapThreshold: TimeInterval = 300                // 5 min sustained gap
  private let nudgeId = "virtues.audio.gap"                   // fixed id → dedupe + auto-clear
  private let callObserver = CXCallObserver()
  private var nudgeFired = false
  private var lastGoodPersistAt: Date?

  // In-memory mirrors of the UserDefaults flags the 5s watchdog tick consults.
  // Every mutation goes through this class, so the mirrors can't drift; without
  // them the tick did several cfprefsd lookups per beat, ~17k/day of waste.
  private var cachedEnabled = false
  private var cachedNotify = true
  private var cachedLastGood: TimeInterval = 0

  // Quiet hours — MUTE, DON'T RELEASE. Inside the window the engine, session,
  // and tap all stay exactly as they are (releasing the mic would hit the
  // background-restart wall at window end — an app nobody opens at 7am would
  // never resume); `process()` just stops writing chunks. The mic stays hot, so
  // this is a privacy/alarm-margin feature more than a battery one — but it
  // does eliminate the window's chunk encode + drain dials. The window is a
  // pair of minutes-since-midnight in LOCAL wall-clock time; start==end or
  // unset (-1) = off; start>end wraps midnight (22:00→07:00).
  private let quietStartKey = "virtues.audio.quietStart"
  private let quietEndKey = "virtues.audio.quietEnd"
  private var cachedQuietStart: Int = -1
  private var cachedQuietEnd: Int = -1

  public func quietHours() -> (start: Int, end: Int) {
    (cachedQuietStart, cachedQuietEnd)
  }

  /// Legacy door, kept for an SPA older than the schedule: one window on every
  /// day. Writes the schedule; the two old keys mirror it (see applySchedule).
  public func setQuietHours(start: Int, end: Int) {
    applySchedule(MuteSchedule.uniform(start: start, end: end), source: "quiet-hours")
  }

  // MARK: - Mute policy: override + schedule + places (mute-don't-release)
  //
  // One gate, three reasons. The tap asks `muteReason(at:)` once per buffer
  // and the answer is nil, "pause", "schedule" or "place"; a manual override
  // (MARK: Override) outranks the other two in either direction. None ever
  // stops the session: iOS will not restart a background audio session for us
  // when a window ends, the owner walks out, or a pause runs out, so the
  // graph stays armed and only chunk writing pauses — the quiet-hours
  // contract, generalized. While muted, a metadata-only MARKER ships every
  // chunk interval naming the reason (never the place), so the box can tell a
  // chosen silence from a dead collector; without it both are the same thing:
  // no rows.

  /// The weekly schedule. `defaultMuted` is what happens outside every window;
  /// a window inverts it. `false` + 22:00→07:00 every day is quiet hours;
  /// `true` + 09:00→17:00 on weekdays is record-at-work-only. Windows are
  /// [start, end] minutes since local midnight; start > end wraps past
  /// midnight and belongs to the day it starts on. Days keyed mon..sun.
  private struct MuteSchedule: Equatable {
    var defaultMuted = false
    var days: [String: [[Int]]] = [:]
    /// Indexed by `Calendar.weekday - 1` (1 = Sunday).
    static let dayKeys = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]

    init() {}
    init(json: [String: Any]) {
      defaultMuted = json["default_muted"] as? Bool ?? false
      var out: [String: [[Int]]] = [:]
      if let d = json["days"] as? [String: Any] {
        for (k, v) in d {
          guard MuteSchedule.dayKeys.contains(k), let ws = v as? [[Any]] else { continue }
          out[k] = ws.compactMap { w in
            guard w.count == 2,
                  let a = (w[0] as? NSNumber)?.intValue, let b = (w[1] as? NSNumber)?.intValue,
                  (0...1440).contains(a), (0...1440).contains(b), a != b else { return nil }
            return [a, b]
          }
        }
      }
      days = out
    }
    var json: [String: Any] { ["v": 1, "default_muted": defaultMuted, "days": days] }

    /// One window on every day — what quiet hours is. -1/-1 or start==end = none.
    static func uniform(start: Int, end: Int) -> MuteSchedule {
      var s = MuteSchedule()
      if start >= 0, end >= 0, start != end {
        for k in dayKeys { s.days[k] = [[start, end]] }
      }
      return s
    }

    /// The single window shared by all seven days, if that is what this is;
    /// the legacy quiet-hours readout reports it, and -1/-1 for anything else.
    var uniformWindow: (Int, Int)? {
      guard !defaultMuted else { return nil }
      let lists = MuteSchedule.dayKeys.map { days[$0] ?? [] }
      guard let first = lists.first, first.count == 1, lists.allSatisfy({ $0 == first }) else { return nil }
      return (first[0][0], first[0][1])
    }

    func muted(at now: Date, calendar: Calendar) -> Bool {
      let c = calendar.dateComponents([.weekday, .hour, .minute], from: now)
      let m = (c.hour ?? 0) * 60 + (c.minute ?? 0)
      let wd = ((c.weekday ?? 1) - 1 + 7) % 7
      let today = MuteSchedule.dayKeys[wd]
      let yesterday = MuteSchedule.dayKeys[(wd + 6) % 7]
      var inWindow = false
      for w in days[today] ?? [] {
        let a = w[0], b = w[1]
        if a < b ? (m >= a && m < b) : (m >= a) { inWindow = true; break }
      }
      if !inWindow {
        // A window that started yesterday and wraps past midnight covers the
        // early part of today.
        for w in days[yesterday] ?? [] where w[0] > w[1] && m < w[1] { inWindow = true; break }
      }
      return inWindow != defaultMuted
    }
  }

  /// A muted place — the phone's copy of a `wiki_places` row with
  /// `is_audio_muted`. The row is the authority; this cache is what lets the
  /// gate run with no network.
  private struct MutedPlace {
    let id: String
    let name: String
    let lat: Double
    let lon: Double
    let radiusM: Double

    init?(json: [String: Any]) {
      guard let id = json["id"] as? String,
            let lat = (json["lat"] as? NSNumber)?.doubleValue,
            let lon = (json["lon"] as? NSNumber)?.doubleValue,
            lat.isFinite, lon.isFinite else { return nil }
      self.id = id
      name = json["name"] as? String ?? ""
      self.lat = lat
      self.lon = lon
      radiusM = (json["radiusM"] as? NSNumber)?.doubleValue
        ?? (json["radius_m"] as? NSNumber)?.doubleValue ?? 100
    }
    var json: [String: Any] { ["id": id, "name": name, "lat": lat, "lon": lon, "radiusM": radiusM] }
    /// The enter radius: a user-created place is 50 m on the box, which loses
    /// to GPS jitter, so nothing tighter than 100 m is ever tested.
    var enterRadius: Double { max(radiusM, 100) }
    /// The exit radius, wider, so the writer cannot flap at the boundary.
    var exitRadius: Double { max(enterRadius * 1.5, enterRadius + 50) }
  }

  private let scheduleKey = "virtues.audio.schedule"
  private let placesKey = "virtues.audio.places"
  /// Everything the gate reads on the realtime tap while other threads write
  /// it (location pushes, plugin commands) sits behind this one lock. The
  /// critical sections are a few comparisons; the tap never blocks for long.
  private let policyLock = NSLock()
  private var schedule = MuteSchedule()
  private var places: [MutedPlace] = []
  /// Sticky place state: changes only when a fix or a region verdict proves
  /// it. A stale or coarse fix changes nothing — someone who walked into the
  /// clinic and then sat still stays muted until something proves they left.
  private var insidePlaceId: String?
  private var lastFix: (lat: Double, lon: Double, acc: Double, at: Date)?
  /// What the tap decided on its last buffer, for status ("schedule"/"place").
  private var currentMuteReason: String?
  // Marker bookkeeping — tap thread only (and `stopEngine` on q, after the
  // tap is removed, so never concurrently).
  private var markerStart: Date?
  private var markerReason: String?

  public func scheduleJSON() -> [String: Any] {
    policyLock.lock(); defer { policyLock.unlock() }
    return schedule.json
  }

  public func placesJSON() -> [[String: Any]] {
    policyLock.lock(); defer { policyLock.unlock() }
    return places.map { $0.json }
  }

  public func mutedBy() -> String? {
    policyLock.lock(); defer { policyLock.unlock() }
    return currentMuteReason
  }

  public func setSchedule(json: [String: Any]) {
    applySchedule(MuteSchedule(json: json), source: "schedule")
  }

  private func applySchedule(_ s: MuteSchedule, source: String) {
    policyLock.lock()
    schedule = s
    policyLock.unlock()
    let d = UserDefaults.standard
    if let data = try? JSONSerialization.data(withJSONObject: s.json),
       let str = String(data: data, encoding: .utf8) {
      d.set(str, forKey: scheduleKey)
    }
    // The two legacy keys mirror the schedule so an older SPA's quiet-hours
    // readout stays honest: one window on every day IS quiet hours; anything
    // richer reads as "off" there rather than as a window that is not the
    // whole truth.
    let u = s.uniformWindow
    cachedQuietStart = u?.0 ?? -1
    cachedQuietEnd = u?.1 ?? -1
    d.set(cachedQuietStart, forKey: quietStartKey)
    d.set(cachedQuietEnd, forKey: quietEndKey)
    let n = s.days.values.reduce(0) { $0 + $1.count }
    NSLog("[Audio] schedule set (%@): default %@, %d windows", source,
          s.defaultMuted ? "muted" : "recording", n)
  }

  /// Replace the cached muted places (the box's rows, copied by the SPA).
  public func setPlaces(json: [[String: Any]]) {
    let ps = json.compactMap(MutedPlace.init(json:))
    policyLock.lock()
    places = ps
    // A place that is no longer muted cannot keep us muted.
    if let cur = insidePlaceId, !ps.contains(where: { $0.id == cur }) { insidePlaceId = nil }
    let fix = lastFix
    policyLock.unlock()
    let d = UserDefaults.standard
    if let data = try? JSONSerialization.data(withJSONObject: ps.map { $0.json }),
       let str = String(data: data, encoding: .utf8) {
      d.set(str, forKey: placesKey)
    }
    NSLog("[Audio] muted places set: %d", ps.count)
    pushRegions(ps)
    // A place added while standing in it ("Mute here") should mute now, not on
    // the next fix: re-run the last fix if it is fresh enough to mean anything.
    if let f = fix, Date().timeIntervalSince(f.at) < 900 {
      updateLocation(lat: f.lat, lon: f.lon, accuracy: f.acc)
    }
  }

  private func pushRegions(_ ps: [MutedPlace]) {
    let arr: [[String: Any]] = ps.map {
      ["id": $0.id, "lat": $0.lat, "lon": $0.lon, "radius_m": $0.enterRadius]
    }
    guard let data = try? JSONSerialization.data(withJSONObject: arr),
          let str = String(data: data, encoding: .utf8) else { return }
    str.withCString { virtues_location_set_regions($0) }
  }

  /// A fix from the location plugin (any thread). Enter when the circle
  /// provably contains the fix (`distance + accuracy < enter radius`); exit
  /// when it provably does not (`distance − accuracy > exit radius`). A fix
  /// that proves neither — coarse mode's 3 km cell fixes — changes nothing.
  public func updateLocation(lat: Double, lon: Double, accuracy: Double) {
    guard lat.isFinite, lon.isFinite, accuracy.isFinite, accuracy >= 0 else { return }
    policyLock.lock()
    lastFix = (lat, lon, accuracy, Date())
    let ps = places
    let before = insidePlaceId
    var after = before
    if let cur = before, let p = ps.first(where: { $0.id == cur }) {
      if haversine(lat, lon, p.lat, p.lon) - accuracy > p.exitRadius { after = nil }
    }
    if after == nil {
      var best: (id: String, d: Double)?
      for p in ps {
        let d = haversine(lat, lon, p.lat, p.lon)
        if d + accuracy < p.enterRadius, best == nil || d < best!.d { best = (p.id, d) }
      }
      after = best?.id
    }
    insidePlaceId = after
    policyLock.unlock()
    if before != after {
      NSLog("[Audio] place %@ → %@ (fix ±%.0fm)", before ?? "-", after ?? "-", accuracy)
    }
  }

  /// A region verdict from the OS (any thread) — the location plugin monitors
  /// the muted places as geofences. Treated as proof, like a fix of accuracy
  /// zero: it is what covers coarse mode and a cold relaunch.
  public func regionEvent(placeId: String, inside: Bool) {
    policyLock.lock()
    let before = insidePlaceId
    if inside {
      if places.contains(where: { $0.id == placeId }) { insidePlaceId = placeId }
    } else if insidePlaceId == placeId {
      insidePlaceId = nil
    }
    let after = insidePlaceId
    policyLock.unlock()
    if before != after {
      NSLog("[Audio] region %@ %@ → inside %@", placeId, inside ? "enter" : "exit", after ?? "-")
    }
  }

  private func haversine(_ lat1: Double, _ lon1: Double, _ lat2: Double, _ lon2: Double) -> Double {
    let r = 6_371_000.0
    let dLat = (lat2 - lat1) * .pi / 180
    let dLon = (lon2 - lon1) * .pi / 180
    let a = sin(dLat / 2) * sin(dLat / 2)
      + cos(lat1 * .pi / 180) * cos(lat2 * .pi / 180) * sin(dLon / 2) * sin(dLon / 2)
    return 2 * r * atan2(sqrt(a), sqrt(1 - a))
  }

  /// Why the tap must not keep this buffer; nil to record. A manual override
  /// first, then the rules: schedule (no location needed), then place. Also
  /// publishes what the rules alone say whenever that changes, so the control
  /// can offer "record anyway" while they mute. Tap thread only.
  private func muteReason(at now: Date) -> String? {
    let g = gate(at: now)
    if !rulePublished || g.rule != lastRule {
      rulePublished = true
      lastRule = g.rule
      publishRule(g.rule)
    }
    return g.mute
  }

  private func gate(at now: Date) -> (mute: String?, rule: String?) {
    policyLock.lock()
    var rule: String?
    if schedule.muted(at: now, calendar: Calendar.current) {
      rule = "schedule"
    } else if insidePlaceId != nil {
      rule = "place"
    }
    var ended: Override?
    if let m = manual {
      let timeUp = m.until.map { now >= $0 } ?? false
      if timeUp || (m.mode == "record" && rule == nil) {
        ended = m
        manual = nil
      }
    }
    let m = manual
    policyLock.unlock()
    if let e = ended { overrideEnded(e) }
    if let m = m { return (m.mode == "silence" ? "pause" : nil, rule) }
    return (rule, rule)
  }

  // MARK: - Override (the Control Center control)
  //
  // The one mute decision a person makes by hand, in either direction:
  // "silence" mutes while the rules would record, "record" keeps audio while
  // the schedule or a place would mute. The Virtues control in Control Center
  // (the VirtuesControls widget extension) sets one; the app can end it. Both
  // mute, never release, so starting or ending one works from the lock screen
  // without opening the app. The orange dot stays lit through a silence, which
  // is why the control says "Paused" and never "Mic off"; the real off is
  // `disable()`.
  //
  // Every override ends by itself. A silence ends at `until`, or when the
  // person resumes if there is none. A record ends at `until` or when the
  // rules stop muting, whichever is first, so "record anyway" at a muted place
  // cannot outlive the visit and quietly switch the place rule off. The tap
  // notices the end on its next buffer; nothing has to wake.
  //
  // The control runs in its own process, so the override lives in the App
  // Group's defaults. The control writes it and posts `overrideChangedNote`;
  // this process re-reads on that note, and again on every ensureRecording but
  // the watchdog's (launch, foreground, the hand-back events), so a note posted
  // while we were suspended lands on the next of those. The recorder mirrors back what the control and the widget
  // need to label themselves: whether recording is on in the app, what the
  // rules say, a CarPlay pause, and a heartbeat (the last good buffer, at
  // most once a minute) the widget uses to notice a recorder that died.
  // These names must match VirtuesControls/RecordingControl.swift.
  static let appGroup = "group.com.virtues.app"
  static let overrideModeKey = "virtues.audio.override"  // "silence" | "record"
  static let overrideUntilKey = "virtues.audio.overrideUntil"  // epoch s; absent = open
  static let enabledMirrorKey = "virtues.audio.enabled"
  static let ruleMirrorKey = "virtues.audio.ruleMute"  // "schedule" | "place" | absent
  static let heartbeatKey = "virtues.audio.heartbeat"  // epoch s of the last good buffer
  static let carPlayKey = "virtues.audio.carplay"  // true while paused for CarPlay
  static let overrideChangedNote = "com.virtues.audio.override-changed"
  static let controlKind = "com.virtues.app.recording"
  static let widgetKind = "com.virtues.app.recording-widget"

  struct Override: Equatable {
    let mode: String
    let until: Date?
  }

  private let groupDefaults = UserDefaults(suiteName: AudioRecorder.appGroup)
  /// Behind `policyLock`: the tap reads it.
  private var manual: Override?
  // What the rules last said, tap thread only.
  private var lastRule: String?
  private var rulePublished = false

  /// The live override for status: mode and end in epoch ms (nil = open).
  public func overrideStatus() -> (mode: String, untilMs: Double?)? {
    policyLock.lock(); defer { policyLock.unlock() }
    guard let m = manual else { return nil }
    if let u = m.until, u <= Date() { return nil }
    return (m.mode, m.until.map { $0.timeIntervalSince1970 * 1000 })
  }

  /// Start or end an override from the app; the control writes its own.
  /// `mode` nil ends it; `minutes` nil leaves it open-ended.
  public func setOverride(mode: String?, minutes: Int?) {
    let d = groupDefaults
    if let mode = mode, mode == "silence" || mode == "record" {
      if let m = minutes, m > 0 {
        d?.set(Date().addingTimeInterval(Double(m) * 60).timeIntervalSince1970,
               forKey: Self.overrideUntilKey)
      } else {
        d?.removeObject(forKey: Self.overrideUntilKey)
      }
      d?.set(mode, forKey: Self.overrideModeKey)
    } else {
      d?.removeObject(forKey: Self.overrideModeKey)
      d?.removeObject(forKey: Self.overrideUntilKey)
    }
    reloadOverride(source: "app")
    reloadControl()
  }

  private func storedOverride() -> Override? {
    guard let d = groupDefaults, let mode = d.string(forKey: Self.overrideModeKey),
          mode == "silence" || mode == "record" else { return nil }
    let until = (d.object(forKey: Self.overrideUntilKey) as? NSNumber)?.doubleValue
    return Override(mode: mode, until: until.map { Date(timeIntervalSince1970: $0) })
  }

  private func reloadOverride(source: String) {
    let next = storedOverride()
    policyLock.lock()
    let was = manual
    manual = next
    policyLock.unlock()
    if was != next {
      diag("override \(describe(was)) → \(describe(next)) (\(source))")
    }
  }

  /// The tap saw an override run out. Clear it from the shared defaults only
  /// if it is still the one stored: the control may have just written a new
  /// one, and that must not be wiped by the end of the old.
  private func overrideEnded(_ e: Override) {
    diag("override ended: \(describe(e))")
    DispatchQueue.main.async { [weak self] in
      guard let self = self else { return }
      if self.storedOverride() == e {
        self.groupDefaults?.removeObject(forKey: Self.overrideModeKey)
        self.groupDefaults?.removeObject(forKey: Self.overrideUntilKey)
      }
      self.reloadControl()
    }
  }

  private func publishRule(_ rule: String?) {
    DispatchQueue.main.async { [weak self] in
      guard let self = self else { return }
      if let r = rule {
        self.groupDefaults?.set(r, forKey: Self.ruleMirrorKey)
      } else {
        self.groupDefaults?.removeObject(forKey: Self.ruleMirrorKey)
      }
      self.reloadControl()
    }
  }

  private func describe(_ o: Override?) -> String {
    guard let o = o else { return "none" }
    guard let u = o.until else { return "\(o.mode) (open)" }
    return "\(o.mode) until \(isoMillis.string(from: u))"
  }

  /// The control shows Off rather than Recording when the in-app switch is
  /// off, so the switch's state is mirrored where it can read it.
  private func mirrorEnabled() {
    groupDefaults?.set(cachedEnabled, forKey: Self.enabledMirrorKey)
    reloadControl()
  }

  /// Redraw the control and the widget after a state change. Only on
  /// changes: a background reload spends the widget's daily refresh budget,
  /// and the heartbeat needs none (the widget re-reads it on its own clock).
  private func reloadControl() {
    WidgetCenter.shared.reloadTimelines(ofKind: Self.widgetKind)
    if #available(iOS 18.0, *) {
      ControlCenter.shared.reloadControls(ofKind: Self.controlKind)
    }
  }

  // MARK: - Today's stretches (the widget's strip)
  //
  // The widget draws today as a strip: kept, muted, and the gaps between. The
  // tap extends the current stretch on every buffer and starts a new one when
  // the state flips or buffers stopped for longer than `stretchJoin`; that
  // pause is what the strip shows as missing. Written to the App Group as
  // [[start, end, kind]] (epoch s; 1 kept, 2 muted) at every flip and at most
  // once a minute between, and 36 hours are kept so a relaunch carries on the
  // same day.
  static let stretchesKey = "virtues.audio.stretches"
  private let stretchJoin: TimeInterval = 90
  /// Tap thread only, after `loadStretches` at init.
  private var stretches: [[Double]] = []
  private var stretchesPersistAt: Date?

  private func noteStretch(kept: Bool, at now: Date) {
    let t = now.timeIntervalSince1970
    let kind: Double = kept ? 1 : 2
    var flipped = false
    if let last = stretches.last, last[2] == kind, t - last[1] < stretchJoin {
      stretches[stretches.count - 1][1] = t
    } else {
      stretches.append([t, t, kind])
      flipped = true
    }
    guard flipped || stretchesPersistAt.map({ now.timeIntervalSince($0) > 60 }) ?? true else {
      return
    }
    stretchesPersistAt = now
    stretches.removeAll { $0[1] < t - 36 * 3600 }
    if let data = try? JSONSerialization.data(withJSONObject: stretches),
       let str = String(data: data, encoding: .utf8) {
      groupDefaults?.set(str, forKey: Self.stretchesKey)
    }
    // A flip is a change the strip should show now; the minute ticks between
    // flips wait for the widget's own refresh.
    if flipped { DispatchQueue.main.async { [weak self] in self?.reloadControl() } }
  }

  private func loadStretches() {
    guard let str = groupDefaults?.string(forKey: Self.stretchesKey),
          let data = str.data(using: .utf8),
          let arr = (try? JSONSerialization.jsonObject(with: data)) as? [[Double]]
    else { return }
    stretches = arr.filter { $0.count == 3 }
  }

  private func observeOverrideNote() {
    CFNotificationCenterAddObserver(
      CFNotificationCenterGetDarwinNotifyCenter(), Unmanaged.passUnretained(self).toOpaque(),
      { _, _, _, _, _ in AudioRecorder.shared.reloadOverride(source: "control") },
      AudioRecorder.overrideChangedNote as CFString, nil, .deliverImmediately)
  }

  // Markers. Every `chunkSeconds` of continuous mute ships one metadata-only
  // record on the silent path (no bytes, 30-minute deferred drain, NULL
  // audio_url on the box) with `muted_by`. One per would-be chunk: ≤288 rows
  // a day, the same order as a quiet home's silent chunks. The reason is
  // named; the place never is — location already recorded where we were.

  private func noteMuted(_ why: String, at now: Date) {
    if markerReason != why {
      flushMarker(at: now)
      markerStart = now
      markerReason = why
      setMuteReason(why)
      diag("muted by \(why)")
    } else if let s = markerStart, now.timeIntervalSince(s) >= chunkSeconds {
      enqueueMarker(start: s, end: now, why: why)
      markerStart = now
    }
  }

  private func noteRecording(at now: Date) {
    guard markerReason != nil else { return }
    flushMarker(at: now)
    diag("mute ended")
  }

  /// Close the open span. A sub-minute sliver is not worth a row.
  private func flushMarker(at now: Date) {
    if let s = markerStart, let why = markerReason, now.timeIntervalSince(s) >= 60 {
      enqueueMarker(start: s, end: now, why: why)
    }
    markerStart = nil
    markerReason = nil
    setMuteReason(nil)
  }

  private func setMuteReason(_ r: String?) {
    policyLock.lock(); currentMuteReason = r; policyLock.unlock()
  }

  private func enqueueMarker(start: Date, end: Date, why: String) {
    let rec: [String: Any] = [
      "id": UUID().uuidString,
      "audio_format": "m4a",
      "timestamp_start": isoMillis.string(from: start),
      "timestamp_end": isoMillis.string(from: end),
      "duration_seconds": end.timeIntervalSince(start),
      "is_silent": true,
      "muted_by": why,
    ]
    q.async {
      guard let json = try? JSONSerialization.data(withJSONObject: rec),
            let str = String(data: json, encoding: .utf8) else { return }
      let rc = "microphone".withCString { s in str.withCString { j in virtues_enqueue(s, j) } }
      NSLog("[Audio] muted marker (%@) %.0fs rc=%d", why, end.timeIntervalSince(start), rc)
    }
  }

  private let session = AVAudioSession.sharedInstance()
  /// Replaced, never rewired: an engine first started for the microphone
  /// alone fails every later start with error -10875 once the speaker is
  /// wired in, and a new engine wired for both starts. So adding or removing
  /// the voice player builds a new engine (`rebuildEngine`), and an arm that
  /// finds playback wiring with no player builds one too. On `q`.
  private var engine = AVAudioEngine()
  private var converter: AVAudioConverter?
  private var hwFormat: AVAudioFormat?
  private let targetFormat = AVAudioFormat(
    commonFormat: .pcmFormatFloat32, sampleRate: 16000, channels: 1, interleaved: false)!

  private var outFile: AVAudioFile?
  private var chunkStart: Date?
  private var framesInChunk: AVAudioFrameCount = 0
  private var sumSq: Double = 0
  private var sampleCount: Double = 0
  private var tapInstalled = false

  // SoundGate, the pre-roll, and the open listening span. The tap writes
  // them and `q` reads the span when a stop flushes it, so they share a lock.
  private let gateLock = NSLock()
  private var gate = SoundGate()
  private var gateNeedsReset = false
  private struct Preroll {
    var buffer: AVAudioPCMBuffer
    var at: Date
  }
  private var preroll: [Preroll] = []
  private var listenStart: Date?
  private var listenPower: Double = 0
  private var listenWindows = 0
  /// One quiet row covers at most this long, so a killed app loses at most
  /// one of them.
  private let listenRowMax: TimeInterval = 30 * 60
  private let listeningTodayKey = "virtues.audio.listeningToday"
  private var listeningDay = ""
  private var listeningSeconds: TimeInterval = 0

  // Liveness: `recording` can be true while the tap silently stops firing (iOS
  // 18.4+ interruption bug — start() succeeds but no buffers arrive). We stamp each
  // tap buffer and a watchdog forces a rebuild if the stamp goes stale.
  private var lastBufferAt: Date?
  private var watchdog: DispatchSourceTimer?
  private let livenessTimeout: TimeInterval = 5

  // Notified-interruption hold: iOS gives us two distinct down-states and they need
  // different recovery cadences. A SILENT death (18.4 tap bug — no notification)
  // wants the fast 5s watchdog rebuild. A NOTIFIED interruption (`.began` — alarm,
  // call, Siri) means higher-priority audio owns the session BY DESIGN: re-arming
  // `setActive(true)` against it every 5s is a fight we lose, and mid-alarm it cut
  // the user's wake-up alarm to a snippet. While the hold is set, watchdog re-arms
  // slow to one per `interruptedRetryInterval` (a fallback for the documented
  // cases where `.ended` never arrives; in the background a tick arms only
  // inside a hand-back window, see `mayArmInBackground`); the REAL resume is
  // event-driven — `.ended` / foreground / route change / media reset clear the
  // hold, and a flowing buffer clears a stale one.
  private var interruptionHoldUntil: Date? {
    // Everything that ends an interruption clears the hold, so this is the
    // one place that knows it is over.
    didSet { if interruptionHoldUntil == nil { interrupted = false } }
  }
  /// iOS gave the audio session to something else (an alarm, Siri, another
  /// app recording) and has not handed it back. Only for `streamState`: the
  /// server waits out an interruption before it says the recorder stopped.
  /// Same non-atomic-Bool discipline as `recording`.
  private var interrupted = false
  private let interruptedRetryInterval: TimeInterval = 60

  // The background rule (see the class doc). iOS refuses a mic start from the
  // background, and every arm reconfigures the session the whole phone shares,
  // so a background try that cannot succeed is only a blip in someone else's
  // music. A background arm is allowed only inside `recoveryUntil`: a window
  // opened on main when iOS hands audio back (`recover`), long enough for the
  // staggered tries and two watchdog ticks after them (the 18.4 dead-tap
  // rebuild, or a retry of a refused try); a later hand-back extends an open
  // window, never shortens it. And only for a recorder that ran in this
  // process: a relaunch the OS made for a location event never had a session
  // to continue.
  // `armedThisProcess` is written on q and read on main, same non-atomic-Bool
  // discipline as `recording`; `recoveryUntil` and `backgroundSkips` are main only.
  private var armedThisProcess = false
  private var recoveryUntil: Date?
  private let recoveryGrace: TimeInterval = 12
  /// Background arms declined in the current outage; the first is logged, and
  /// the count is logged when the recorder tries again or capture resumes.
  private var backgroundSkips = 0

  // CarPlay — RELEASE, DON'T COEXIST. CarPlay is a coupled input+output port,
  // and a `.playAndRecord` session on that route evicts the car's audio: with
  // the built-in mic pinned iOS moves every app's output to the phone speaker,
  // and with the car mic it drops the car to mono (Apple forum 732202). Every
  // arm re-runs `configureSession`, so in a car each one evicts it again and
  // the user's music jumps to the handset. Coexisting is a
  // guess about route arbitration we cannot test without a car; a released
  // session has one predictable outcome (CarPlay behaves as for any app that
  // is not recording). So while any output port in `pausePorts` is present the
  // engine stops, the session deactivates, and EVERY re-arm vector is gated —
  // foreground included, unlike the interruption hold, or opening the app in
  // the car re-evicts it. The cost is the known one: a background arm after
  // our own deactivation may be refused, and the gap nudge + foreground are
  // the recovery. This path is dead code on any phone not connected to a car
  // (`.carAudio` never appears otherwise), which is what makes it shippable
  // without CarPlay QA. Same non-atomic-Bool discipline as `recording`.
  //
  // Route reads are asymmetric while paused. A POSITIVE read (the car port is
  // listed) is trusted anywhere: nothing lists a car that is not there. A
  // NEGATIVE read is not: the session is INACTIVE for the whole pause, and an
  // inactive session's currentRoute has been seen to omit CarPlay (Apple
  // forum 715244). So the pause enters on any positive read but exits only on
  // an `.oldDeviceUnavailable` whose PREVIOUS route (the system's own record)
  // listed the car — never on a bare negative, which our own category/override
  // notifications would otherwise turn into an activate/evict/release loop.
  // The one deliberate negative read is the foreground backstop in
  // `handleForeground`: the user is holding the phone, and a missed edge must
  // not strand them on "Paused · CarPlay" at home.
  //
  // QA stand-in without a car: wired EarPods are the same coupled shape —
  // flip the set to `[.headphones]` in a debug build to exercise the pause,
  // release and resume seams, then flip it back before release.
  private let pausePorts: Set<AVAudioSession.Port> = [.carAudio]
  private var carPlayPaused = false
  // The foreground backstop is rate-limited: didBecomeActive fires on every
  // unlock and Control Center dismissal, and if the foreground read is ALSO
  // wrong about the car (the same forum report says it can be), each one
  // would be an activation/eviction/release for a passenger using the phone.
  private var lastForegroundBackstopAt: Date?
  private let foregroundBackstopInterval: TimeInterval = 600

  private func hasPausePort(_ route: AVAudioSessionRouteDescription) -> Bool {
    route.outputs.contains { pausePorts.contains($0.portType) }
  }

  private func carPlayRoute() -> Bool {
    hasPausePort(session.currentRoute)
  }

  /// The shared session carries OUR configuration (some arm has run
  /// configureSession since launch). A never-enabled user's session is the
  /// default category, and it is not ours to deactivate or re-pin — the
  /// webview's own playback rides the same shared instance.
  private func sessionIsOurs() -> Bool {
    session.category == .playAndRecord
  }

  /// What the recorder is doing, as one word for the server. The reach plugin
  /// asks before every upload, so the server can tell a recorder that is off
  /// or paused on purpose from one that stopped
  /// (virtues-core/src/api/attention/streams.rs acts on these words).
  ///
  /// - `off`: recording is turned off.
  /// - `denied`: turned on, and the microphone permission is not granted.
  /// - `recording`: the microphone is open. A quiet room counts.
  /// - `muted:pause`, `muted:schedule`, `muted:place`: open, keeping nothing.
  /// - `paused:mute`: not running, during a mute the person chose. Nothing
  ///   would be kept, so the gap notice waits for the mute to end
  ///   (`checkGapAndNudge`) and the server does the same.
  /// - `paused:carplay`: released for the car.
  /// - `paused:call`: a call has the microphone.
  /// - `paused:interruption`: something else has it, and iOS has not handed
  ///   it back.
  /// - `down`: turned on and not running.
  ///
  /// Any thread: it reads the flags the status payload reads.
  public func streamState() -> String {
    guard cachedEnabled else { return "off" }
    guard authorized() else { return "denied" }
    if recording {
      if let why = mutedBy() { return "muted:\(why)" }
      return "recording"
    }
    if gate(at: Date()).mute != nil { return "paused:mute" }
    if carPlayPaused { return "paused:carplay" }
    if callActive() { return "paused:call" }
    if interrupted { return "paused:interruption" }
    return "down"
  }

  /// Why capture is paused for a reason the user did not choose, for the UI;
  /// nil when recording, off, or paused by the user. Only "carplay" today.
  public func pausedReason() -> String? {
    (carPlayPaused && cachedEnabled && authorized()) ? "carplay" : nil
  }

  // Serialize engine lifecycle (start/stop/restart) off the realtime tap thread.
  private let q = DispatchQueue(label: "com.virtues.audio", qos: .userInitiated)

  private(set) var recording = false

  /// Other readers of the input tap, by name: "dictation" (`Dictation`) and
  /// "voice" (`VoiceSession`). Each gets every buffer in the hardware format.
  /// The tap runs on the audio thread and readers set themselves from their
  /// own queues, so both go through the lock. A reader survives a re-arm:
  /// the new tap feeds it too.
  private let sinkLock = NSLock()
  private var tapSinks: [String: (AVAudioPCMBuffer) -> Void] = [:]

  func setTapSink(_ name: String, _ sink: ((AVAudioPCMBuffer) -> Void)?) {
    sinkLock.lock()
    tapSinks[name] = sink
    sinkLock.unlock()
  }

  /// Play a voice session's audio on the recorder's engine, so the microphone
  /// and the speaker share the one engine and audio session. False when the
  /// recorder is not running, or when the engine with the speaker would not
  /// start; capture is then back on an engine of its own.
  ///
  /// The recorder's engine renders no output until something plays. Wiring
  /// the speaker into it is refused (see `engine`), so the recorder moves to
  /// a new engine with the microphone tap and the player. The chunk being
  /// written carries on across the move.
  func attachVoicePlayer(_ player: AVAudioPlayerNode, format: AVAudioFormat) -> Bool {
    q.sync {
      guard recording, engine.isRunning else { return false }
      if player.engine === engine { return true }
      // A player left from a session that ended in the background: the
      // engine already has the speaker, so the new player takes its place.
      if let old = parkedPlayer {
        parkedPlayer = nil
        if old.engine === engine, hasOutputWired {
          engine.detach(old)
          player.engine?.detach(player)
          engine.attach(player)
          engine.connect(player, to: engine.mainMixerNode, format: format)
          diag("voice player attached in place of a parked one")
          return true
        }
        old.engine?.detach(old)
      }
      do {
        try rebuildEngine(player: player, format: format)
        diag("voice player attached on a new engine")
        return true
      } catch {
        diag("voice: engine with the speaker failed: \(error.localizedDescription)")
        player.engine?.detach(player)
        restoreCapture(after: "a failed voice start")
        return false
      }
    }
  }

  /// Take the voice player off the recorder's engine, which goes back to
  /// capture only on a new engine.
  ///
  /// That needs an engine start, and iOS refuses a microphone start in the
  /// background, which would leave the recorder off until the app is opened.
  /// So a session that ends in the background only stops its player; the
  /// player is taken off when the app comes to the foreground, or when the
  /// next session takes its place.
  func detachVoicePlayer(_ player: AVAudioPlayerNode) {
    q.async { [self] in
      guard player.engine === engine else { return }
      player.stop()
      if inBackground, engine.isRunning {
        parkedPlayer = player
        diag("voice player parked until the foreground")
        return
      }
      if parkedPlayer === player { parkedPlayer = nil }
      // Capture moves first, so the player leaves an engine that has stopped.
      if recording { restoreCapture(after: "playback") }
      player.engine?.detach(player)
      diag("voice player detached")
    }
  }

  /// A voice player is on the recorder's engine. On `q`.
  private var hasVoicePlayer: Bool {
    engine.attachedNodes.contains { $0 is AVAudioPlayerNode }
  }

  /// The engine's mixer is wired to the speaker. On `q`.
  private var hasOutputWired: Bool {
    engine.inputConnectionPoint(for: engine.outputNode, inputBus: 0) != nil
  }

  /// Move capture to a new engine: the microphone tap and, when given, the
  /// voice player wired to the speaker. The audio session, the chunk and the
  /// converter stay as they are; a new input format gets a new converter.
  /// Throws when the new engine will not start, with no tap left on it. On `q`.
  private func rebuildEngine(player: AVAudioPlayerNode?, format: AVAudioFormat?) throws {
    if tapInstalled { engine.inputNode.removeTap(onBus: 0); tapInstalled = false }
    if engine.isRunning { engine.stop() }
    let fresh = AVAudioEngine()
    engine = fresh
    let input = fresh.inputNode
    let hw = input.inputFormat(forBus: 0)
    guard hw.sampleRate > 0, hw.channelCount > 0 else {
      throw NSError(domain: "virtues.audio", code: 1, userInfo: [
        NSLocalizedDescriptionKey: String(format: "unusable input format %.0fHz/%dch", hw.sampleRate, hw.channelCount),
      ])
    }
    if hw != hwFormat {
      guard let conv = AVAudioConverter(from: hw, to: targetFormat) else {
        throw NSError(domain: "virtues.audio", code: 2, userInfo: [
          NSLocalizedDescriptionKey: String(format: "converter init failed for %.0fHz/%dch", hw.sampleRate, hw.channelCount),
        ])
      }
      hwFormat = hw
      converter = conv
    }
    // Re-arm, and a format change makes the held buffers unplayable. The
    // next tap buffer drops the floor and the pre-roll.
    requestGateReset()
    input.installTap(onBus: 0, bufferSize: 4096, format: hw) { [weak self] buf, _ in
      self?.process(buf)
      self?.feedSinks(buf)
    }
    tapInstalled = true
    lastBufferAt = Date()
    if let player, let format {
      player.engine?.detach(player)
      fresh.attach(player)
      // Reading `mainMixerNode` wires the mixer to the speaker.
      fresh.connect(player, to: fresh.mainMixerNode, format: format)
    }
    fresh.prepare()
    do {
      try fresh.start()
    } catch {
      input.removeTap(onBus: 0)
      tapInstalled = false
      if let player { fresh.detach(player) }
      throw error
    }
  }

  /// Put capture back on an engine of its own after a voice player leaves or
  /// fails to start. If that start fails too, the recorder is marked down and
  /// the watchdog arms it again, on a new engine. On `q`.
  private func restoreCapture(after what: String) {
    do {
      try rebuildEngine(player: nil, format: nil)
    } catch {
      diag("capture restart after \(what) failed: \(error.localizedDescription)")
      recording = false
    }
  }

  /// Set by the wake phrase when a spoken request has ended; the next tap
  /// buffer cuts the recording there and uploads it at once.
  private var wakeCutPending = false

  /// A live voice session was on during the current chunk. Its words are a
  /// conversation already answered, so the chunk says so (`voice`) and spoken
  /// requests can leave it alone. Guarded by `sinkLock`.
  private var voiceInChunk = false

  /// A voice session started or is running: mark the current chunk. Any thread.
  func markVoice() {
    sinkLock.lock()
    voiceInChunk = true
    sinkLock.unlock()
  }

  /// Whether the app is in the background, mirrored onto `q` for
  /// `detachVoicePlayer`, which may not read `UIApplication` off the main thread.
  private var inBackground = false
  /// A voice player whose session ended in the background, still attached
  /// and stopped (`detachVoicePlayer`). On `q`.
  private var parkedPlayer: AVAudioPlayerNode?

  @objc private func appEnteredBackground() {
    q.async { [self] in inBackground = true }
  }

  @objc private func appEnteringForeground() {
    q.async { [self] in
      inBackground = false
      if let player = parkedPlayer {
        parkedPlayer = nil
        detachVoicePlayer(player)
      }
    }
  }

  private func feedSinks(_ buf: AVAudioPCMBuffer) {
    sinkLock.lock()
    let sinks = tapSinks.values
    sinkLock.unlock()
    for sink in sinks { sink(buf) }
  }

  private override init() {
    super.init()
    "microphone".withCString { name in
      virtues_set_stream_state_provider(name) { buffer, size in
        writeStreamState(AudioRecorder.shared.streamState(), buffer, size)
      }
    }
    WakePhrase.shared.diag = { [weak self] line in self?.diag(line) }
    WakeTalk.shared.diag = { [weak self] line in self?.diag(line) }
    WakePhrase.shared.onRequestEnded = { [weak self] in self?.wakeCutPending = true }
    let d = UserDefaults.standard
    cachedEnabled = d.bool(forKey: enabledKey)
    cachedNotify = d.object(forKey: notifyKey) == nil ? true : d.bool(forKey: notifyKey)
    cachedLastGood = d.double(forKey: lastGoodKey)
    cachedQuietStart = d.object(forKey: quietStartKey) == nil ? -1 : d.integer(forKey: quietStartKey)
    cachedQuietEnd = d.object(forKey: quietEndKey) == nil ? -1 : d.integer(forKey: quietEndKey)
    if let raw = d.string(forKey: scheduleKey), let data = raw.data(using: .utf8),
       let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
      schedule = MuteSchedule(json: obj)
    } else if cachedQuietStart >= 0, cachedQuietEnd >= 0 {
      // First launch of a build that has the schedule: the quiet-hours window
      // becomes its seven-day form, so nothing changes for the user.
      schedule = MuteSchedule.uniform(start: cachedQuietStart, end: cachedQuietEnd)
    }
    if let raw = d.string(forKey: placesKey), let data = raw.data(using: .utf8),
       let arr = (try? JSONSerialization.jsonObject(with: data)) as? [[String: Any]] {
      places = arr.compactMap(MutedPlace.init(json:))
    }
    // The OS keeps monitored regions across launches, but the location
    // plugin's own list starts empty; hand it ours again.
    pushRegions(places)
    reloadOverride(source: "launch")
    loadStretches()
    loadListeningToday()
    mirrorEnabled()
    observeOverrideNote()
    let nc = NotificationCenter.default
    nc.addObserver(self, selector: #selector(handleInterruption),
      name: AVAudioSession.interruptionNotification, object: session)
    nc.addObserver(self, selector: #selector(handleRouteChange),
      name: AVAudioSession.routeChangeNotification, object: session)
    nc.addObserver(self, selector: #selector(handleMediaReset),
      name: AVAudioSession.mediaServicesWereResetNotification, object: session)
    // Any engine: the recorder's is replaced, and the handler keeps the
    // current one's notes.
    nc.addObserver(self, selector: #selector(handleConfigChange),
      name: Notification.Name.AVAudioEngineConfigurationChange, object: nil)
    nc.addObserver(self, selector: #selector(handleForeground),
      name: UIApplication.didBecomeActiveNotification, object: nil)
    nc.addObserver(self, selector: #selector(appEnteredBackground),
      name: UIApplication.didEnterBackgroundNotification, object: nil)
    nc.addObserver(self, selector: #selector(appEnteringForeground),
      name: UIApplication.willEnterForegroundNotification, object: nil)
  }

  /// An event for the phone's rolling diagnostics log as well as the console:
  /// what the recorder did to the shared audio session, and why. The log row
  /// carries the app state and launch reason itself. Port types only, never
  /// port names: a name is often a person's ("Nick's AirPods").
  private func diag(_ line: String) {
    NSLog("[Audio] %@", line)
    "audio: \(line)".withCString { virtues_diag_note($0) }
  }

  // MARK: - Authorization

  public func authorized() -> Bool {
    if #available(iOS 17.0, *) {
      return AVAudioApplication.shared.recordPermission == .granted
    } else {
      return session.recordPermission == .granted
    }
  }

  /// The microphone permission as a word for the UI: `granted`, `denied` or
  /// `not_determined`. `authorized()` folds the last two together, and a
  /// screen needs them apart — only `denied` sends a person to Settings.
  public func micPermission() -> String {
    if #available(iOS 17.0, *) {
      switch AVAudioApplication.shared.recordPermission {
      case .granted: return "granted"
      case .undetermined: return "not_determined"
      default: return "denied"
      }
    } else {
      switch session.recordPermission {
      case .granted: return "granted"
      case .undetermined: return "not_determined"
      default: return "denied"
      }
    }
  }

  /// The person left recording on. Distinct from `recording`, which drops
  /// during a call, an interruption or a CarPlay pause while this stays true.
  public func isEnabled() -> Bool { cachedEnabled }

  private func requestPermission(_ completion: @escaping (Bool) -> Void) {
    if #available(iOS 17.0, *) {
      AVAudioApplication.requestRecordPermission { granted in completion(granted) }
    } else {
      session.requestRecordPermission { granted in completion(granted) }
    }
  }

  // MARK: - Public control (plugin commands)

  /// Explicit opt-in: prompt for the microphone, persist enabled, arm the
  /// engine (must be foreground).
  ///
  /// Asks for the microphone and nothing else. The notification sheet belongs
  /// to PushRegistrar (location-probe plugin), which shows it from its own
  /// button: iOS shows that sheet once per install, and spent here, unasked,
  /// it is gone when the screen that explains it comes to ask. The gap nudge
  /// posts through whatever that grant allows, and no-ops without one.
  public func enable(_ completion: @escaping (Bool) -> Void) {
    requestPermission { [weak self] granted in
      guard let self = self else { completion(false); return }
      if granted {
        self.cachedEnabled = true
        UserDefaults.standard.set(true, forKey: self.enabledKey)
        // Turning recording on means following the rules again: an override
        // left from before the last Stop does not outlive it.
        self.setOverride(mode: nil, minutes: nil)
        self.mirrorEnabled()
        self.diag("on")
        self.armEngine(reason: "enable")
      }
      completion(granted)
    }
  }

  /// Toggle off: clear the enabled flag, finalize, and stop the engine.
  public func disable() {
    cachedEnabled = false
    UserDefaults.standard.set(false, forKey: enabledKey)
    mirrorEnabled()
    diag("off")
    // stopWatchdog runs on q: `watchdog` is written by startWatchdog on q (via
    // startEngine), and stopping it from the caller's thread (Tauri's ipc
    // queue) is an unsynchronized ARC assignment race. A tick that fires
    // before this block lands no-ops — cachedEnabled is already false.
    q.async { [weak self] in
      guard let self = self else { return }
      self.stopWatchdog()
      self.stopEngine(finalize: true)
    }
  }

  /// Every launch, from lib.rs — a cold relaunch the OS made in the background
  /// for a location event included. The background rule makes that one a
  /// no-op beyond starting the gap nudge's clock; a foreground launch arms.
  public func resume() {
    interruptionHoldUntil = nil  // a fresh process has no interrupter to wait out
    ensureRecording(reason: "launch")
  }

  /// Idempotent re-arm — start if we should be recording but the engine is down (or
  /// silently wedged). Called from the foreground, launch, the hand-back events
  /// (via `recover`) and the 5s watchdog; the background rule decides which of
  /// those may actually arm.
  public func ensureRecording(reason: String = "ensure") {
    if !Thread.isMainThread {
      DispatchQueue.main.async { [weak self] in self?.ensureRecording(reason: reason) }
      return
    }
    // The backstop for a missed override note (see MARK: Override). Every
    // vector but the 5s watchdog, which would make it a defaults read per beat.
    if reason != "watchdog" { reloadOverride(source: reason) }
    guard authorized(), cachedEnabled else { return }
    // CarPlay pause outranks every re-arm vector, including the foreground and
    // explicit-resume paths that clear the interruption hold: any arm here
    // re-runs configureSession on the car route and evicts its audio again.
    // Cleared only by the route-change handler when the car port is gone.
    if carPlayPaused { return }
    // Liveness: if we think we're recording but no tap buffer has arrived within the
    // timeout, the tap silently died — drop the flag so armEngine does a full
    // rebuild instead of short-circuiting on `recording == true`.
    if recording, let last = lastBufferAt, Date().timeIntervalSince(last) > livenessTimeout {
      diag(String(format: "tap dead, no buffers for %.0fs (%@)", Date().timeIntervalSince(last), reason))
      recording = false
    }
    if recording {
      // Capture came back without an arm of ours (a `.began` that did not stop
      // the engine, buffers resuming): close the outage in the log, so the next
      // one gets its own "down" line and count.
      if backgroundSkips > 0 {
        diag("capturing again (\(reason)) after \(backgroundSkips) background tries declined")
        backgroundSkips = 0
      }
      // Healthy, but still evaluate (clears a stale nudge fast). Not on the
      // CarPlay exit's staggered attempts: `recording` goes true one IO
      // buffer (~90ms) before the first buffer refreshes lastGood, and a
      // staggered call landing in that window would fire the drive-stale
      // nudge only for the buffer to retract it.
      if reason != "carplay-disconnect" { checkGapAndNudge() }
      return  // already live — don't churn a bg-task assertion (watchdog)
    }
    // The background rule (see `armedThisProcess`): outside a hand-back window
    // no arm here can succeed, so none may touch the session. The watchdog
    // keeps ticking only while the gap notice is pending, and the foreground arms.
    if UIApplication.shared.applicationState == .background, !mayArmInBackground() {
      noteBackgroundSkip(reason: reason)
      if reason != "carplay-disconnect" { checkGapAndNudge() }
      if !nudgePending() {
        // Nothing left for the watchdog here: no background tick may arm, and
        // the foreground and the hand-back events arm without it. A successful
        // arm restarts it. Ordered on q behind any arm already queued there.
        q.async { [weak self] in
          guard let self = self, !self.recording else { return }
          self.stopWatchdog()
        }
      }
      return
    }
    // Notified interruption in progress: don't fight the interrupter (see the hold's
    // declaration). Most event handlers clear the hold before calling us (a config
    // change deliberately does not), so this gate mainly slows the foreground
    // watchdog. On fallback expiry, try once and re-arm the hold — a success
    // clears it via the first buffer.
    if let hold = interruptionHoldUntil {
      if Date() < hold { return }
      interruptionHoldUntil = Date().addingTimeInterval(interruptedRetryInterval)
    }
    if backgroundSkips > 0 {
      diag("trying again (\(reason)) after \(backgroundSkips) background tries declined")
      backgroundSkips = 0
    }
    armEngine(reason: reason)
    // Evaluate the gap AFTER attempting recovery: if the arm just succeeded a buffer
    // will land and clear things; if it failed (killed / bg-start wall / exotic
    // takeover), this is where we decide to nudge. Not on the CarPlay exit:
    // lastGood is a whole drive stale by design, so the nudge would fire here
    // synchronously and be retracted by the first buffer ~100ms later — a
    // banner flash at the end of every commute. A refused arm still nudges,
    // from the watchdog's next tick.
    if reason != "carplay-disconnect" { checkGapAndNudge() }
  }

  private func mayArmInBackground() -> Bool {
    guard armedThisProcess, let until = recoveryUntil else { return false }
    return Date() < until
  }

  /// A background arm declined. Logged once per outage; the count is logged
  /// when the recorder tries again or capture resumes.
  private func noteBackgroundSkip(reason: String) {
    backgroundSkips += 1
    guard backgroundSkips == 1 else { return }
    diag("down in the background (\(reason)): waiting for the app to open or for iOS to hand audio back")
    guard nudgePending() else { return }
    // The watchdog is the gap nudge's clock, and a relaunch the OS made for a
    // location event never armed, so nothing else would start it. Flags read
    // on q beside the start, as in exitCarPlayPause, so a Stop that lands in
    // between cannot leave a timer running for a recorder that is off.
    q.async { [weak self] in
      guard let self = self, self.cachedEnabled, !self.carPlayPaused else { return }
      self.startWatchdog()
    }
  }

  /// The gap notice could still fire for this outage: it is turned on, has not
  /// fired yet, and there is a last capture to measure the gap from.
  private func nudgePending() -> Bool {
    cachedNotify && !nudgeFired && cachedLastGood > 0
  }

  /// iOS handed audio back: an interruption ended, a device switched, the
  /// engine's configuration changed, media services reset, the car left. The
  /// one kind of moment a background arm has worked, and one where audio is
  /// already changing. Opens the background window for the staggered tries and
  /// a little after them (see `recoveryGrace`), then makes them.
  private func recover(_ reason: String, after delays: [Double]) {
    DispatchQueue.main.async { [weak self] in
      guard let self = self else { return }
      let until = Date().addingTimeInterval((delays.max() ?? 0) + self.recoveryGrace)
      if (self.recoveryUntil.map { $0 < until }) ?? true { self.recoveryUntil = until }
      for d in delays {
        DispatchQueue.main.asyncAfter(deadline: .now() + d) { [weak self] in
          self?.ensureRecording(reason: reason)
        }
      }
    }
  }

  // MARK: - Gap nudge

  public func notifyEnabled() -> Bool {
    cachedNotify  // default-ON semantics live in the cache's init
  }

  public func setNotifyEnabled(_ on: Bool) {
    cachedNotify = on
    UserDefaults.standard.set(on, forKey: notifyKey)
    if !on { clearNudge(); nudgeFired = false }
  }

  private func callActive() -> Bool {
    callObserver.calls.contains { !$0.hasEnded }
  }

  /// Decide whether to surface "Recording paused — tap to resume". Fires once per
  /// gap episode (reset when a buffer flows again, in `process`). Suppressed while a
  /// call owns the mic (that gap is expected + self-heals on hang-up).
  private func checkGapAndNudge() {
    guard cachedEnabled, cachedNotify else { return }
    if nudgeFired { return }              // already showing — once-and-done per episode
    if callActive() { return }            // legit call gap — never nudge
    if carPlayPaused { return }           // deliberate pause — nudge after the drive, not during
    // Gap measured from the persisted last-good-capture (survives kill→relaunch), so
    // a nudge fires ~gapThreshold after recording ACTUALLY died, not after relaunch.
    let lastGood = cachedLastGood
    guard lastGood > 0 else { return }    // never captured yet → nothing to nudge about
    if Date().timeIntervalSince1970 - lastGood > gapThreshold {
      // A mute the person chose (schedule, place, Pause) would not be keeping
      // audio anyway. The notice waits for the mute to end, and the watchdog's
      // next tick after that fires it if the recorder is still down.
      if gate(at: Date()).mute != nil { return }
      fireNudge()
    }
  }

  private func fireNudge() {
    nudgeFired = true
    let content = UNMutableNotificationContent()
    content.title = "Recording paused"
    content.body = "Tap to resume recording."
    // `.active` (polite, no Focus break-through) is already the default interruption
    // level, so we don't set it — avoids the iOS 15 availability gate.
    let req = UNNotificationRequest(identifier: nudgeId, content: content, trigger: nil)
    UNUserNotificationCenter.current().add(req)
    diag(String(format: "notice sent: down more than %.0fs", gapThreshold))
  }

  private func clearNudge() {
    let c = UNUserNotificationCenter.current()
    c.removePendingNotificationRequests(withIdentifiers: [nudgeId])
    c.removeDeliveredNotifications(withIdentifiers: [nudgeId])
  }

  /// Repeating liveness probe. In the foreground (and inside a hand-back window)
  /// a silently-dead tap self-heals within ~5s; in the background otherwise it
  /// only notices, and is the gap nudge's clock.
  private func startWatchdog() {
    if watchdog != nil { return }
    let t = DispatchSource.makeTimerSource(queue: q)
    t.schedule(deadline: .now() + livenessTimeout, repeating: livenessTimeout)
    t.setEventHandler { [weak self] in self?.ensureRecording(reason: "watchdog") }
    watchdog = t
    t.resume()
  }

  private func stopWatchdog() {
    watchdog?.cancel()
    watchdog = nil
  }

  // MARK: - Engine lifecycle

  /// Arm/re-arm the capture graph, wrapped in a background-task assertion so a
  /// background re-arm (a hand-back, see `recover`) has execution time.
  private func armEngine(reason: String) {
    var bg = UIBackgroundTaskIdentifier.invalid
    bg = UIApplication.shared.beginBackgroundTask(withName: "virtues-audio-arm") {
      UIApplication.shared.endBackgroundTask(bg); bg = .invalid
    }
    q.async { [weak self] in
      guard let self = self else { return }
      // Re-check the desire flag ON q: a tick can pass ensureRecording's guard
      // on main, then disable() clears the flag and enqueues its stop block
      // ahead of this one — without this check the stale arm restarts the
      // engine after the user said stop, and nothing ever stops it again
      // (ensureRecording bails on the flag without tearing down). The q block
      // that ran disable's stop has acquired the flag write, so this read is
      // ordered.
      if self.cachedEnabled, !self.recording, !self.carPlayPaused {
        self.startEngine(reason: reason)
      }
      if bg != .invalid { UIApplication.shared.endBackgroundTask(bg); bg = .invalid }
    }
  }

  private func startEngine(reason: String) {
    // CarPlay gate, checked twice. Before activation covers a launch that
    // happens inside the car (no route-change notification ever fires for a
    // route that was already there); after activation is the authoritative
    // read — an inactive session's currentRoute has been seen to miss CarPlay
    // from the background (Apple forum 715244) — at the cost of one activation
    // that is released a few lines later.
    if carPlayRoute() {
      enterCarPlayPause(reason: "arm/\(reason)")
      releaseSession()
      return
    }
    // Which step threw, for the log: a refused activation leaves the shared
    // session alone, a refused start comes after everything else ran.
    var step = "session"
    do {
      try configureSession()
      if carPlayRoute() {
        enterCarPlayPause(reason: "post-activate/\(reason)")
        releaseSession()
        return
      }
      var input = engine.inputNode
      // ALWAYS tear down and reinstall the tap. After an interruption iOS can leave
      // the engine "running" (start() succeeds) while the old tap silently stops
      // firing (iOS 18.4+ bug) — reusing it re-arms onto a corpse (recording=true,
      // no buffers, no dot). A fresh stop→removeTap→installTap→start is the
      // documented recovery (same as the manual disable/enable the user found).
      if engine.isRunning { engine.stop() }
      if tapInstalled { input.removeTap(onBus: 0); tapInstalled = false }
      // Playback wiring with no voice player on it is left from a session
      // whose engine change failed, and this engine would refuse every start
      // (see `engine`). Capture goes on a new one.
      if !hasVoicePlayer, hasOutputWired {
        engine = AVAudioEngine()
        input = engine.inputNode
        diag("playback wiring left on the engine: arming a new one")
      }
      let hw = input.inputFormat(forBus: 0)
      // A phone call (or any exclusive owner of the mic) can leave the input
      // node at 0 Hz/0 ch even after setActive(true) succeeds — .mixWithOthers
      // activates fine mid-call. installTap with that format throws an ObjC
      // exception no Swift catch can see → SIGABRT (the 1.2.14 field crash).
      // Guarded BEFORE hwFormat is stored so a straggler tap callback can
      // never divide by a 0 Hz rate in process().
      guard hw.sampleRate > 0, hw.channelCount > 0 else {
        diag(String(format: "arm failed (%@): unusable input format %.0fHz/%dch",
                    reason, hw.sampleRate, hw.channelCount))
        bailArm()
        return
      }
      // A nil converter is the sibling wedge: buffers would flow and stamp the
      // health signals while zero bytes ever get written, invisible to the
      // watchdog. Logged apart from the format case — it arrives with a
      // healthy-looking format, and a shared line would read as a format
      // problem that does not exist.
      guard let conv = AVAudioConverter(from: hw, to: targetFormat) else {
        diag(String(format: "arm failed (%@): converter init failed for %.0fHz/%dch",
                    reason, hw.sampleRate, hw.channelCount))
        bailArm()
        return
      }
      hwFormat = hw
      converter = conv
      // Re-arm: the floor of the previous route does not apply.
      requestGateReset()
      input.installTap(onBus: 0, bufferSize: 4096, format: hw) { [weak self] buf, _ in
        self?.process(buf)
        self?.feedSinks(buf)
      }
      tapInstalled = true
      lastBufferAt = Date()  // reset heartbeat so the watchdog gives the new tap time
      step = "chunk"
      try openChunk()
      engine.prepare()
      step = "start"
      try engine.start()
      recording = true
      armedThisProcess = true
      startWatchdog()
      diag(String(format: "armed (%@) %.0fHz/%dch", reason, hw.sampleRate, hw.channelCount))
      // After the live chunk is open, so the sweep can tell it apart from the
      // orphans it is retrying.
      sweepOrphanChunks()
    } catch {
      let failed = error as? SessionStepError
      let cause = (failed?.underlying ?? error) as NSError
      diag("arm failed at \(failed?.step ?? step) (\(reason)): code \(cause.code) \(cause.localizedDescription)")
      bailArm()
    }
  }

  /// Which `configureSession` call threw, so the log can tell a refused
  /// activation from a refused category.
  private struct SessionStepError: Error {
    let step: String
    let underlying: Error
  }

  /// Shared exit for an arm attempt that cannot proceed (unusable format,
  /// converter failure, configure/start throw). An app opened mid-call has no
  /// .began hold (and foreground clears any hold), so without one the watchdog
  /// spins 5s bails against the call — match the .began cadence for the call's
  /// remainder instead. On q, like every caller of startEngine.
  private func bailArm() {
    recording = false
    if callActive() {
      interruptionHoldUntil = Date().addingTimeInterval(interruptedRetryInterval)
    }
    // A refused arm needs a clock to retry on: the hold's minute in the
    // foreground, the rest of a hand-back window in the background. Past the
    // window the next tick is a background skip, which stops it again once no
    // gap notice is pending. Nothing else would start it for a process that
    // never armed, or whose watchdog a skip stopped.
    if cachedEnabled, !carPlayPaused { startWatchdog() }
  }

  private func stopEngine(finalize: Bool) {
    if finalize { rotate(restart: false) }
    if tapInstalled { engine.inputNode.removeTap(onBus: 0); tapInstalled = false }
    // No tap fires after this line, so the marker span is ours to close: left
    // open, the next armed buffer would extend it across the whole stop.
    flushMarker(at: Date())
    if engine.isRunning { engine.stop() }
    recording = false
    diag("engine stopped")
  }

  // MARK: - CarPlay pause (see `carPlayPaused`)

  /// Flag the pause. Callable from any thread; the teardown itself is
  /// `releaseSession`, which is q-confined like every other engine mutation.
  private func enterCarPlayPause(reason: String) {
    carPlayPaused = true
    diag("CarPlay route (\(reason)): releasing the session until the car disconnects")
    groupDefaults?.set(true, forKey: Self.carPlayKey)
    reloadControl()
  }

  /// Stop the graph and DEACTIVATE — the one place this class ever calls
  /// `setActive(false)`. Everywhere else the session stays active by design
  /// (a background re-arm only works as a continuation); here the point is
  /// to be absent from the car's route entirely. Released for a STOPPED
  /// recorder too: Stop never deactivates, so it leaves the session active
  /// with the mic pinned, and that is the state that evicts the car. Not for
  /// a never-enabled one: that session is not ours (see sessionIsOurs), and
  /// deactivating it would cut the webview's own playback or throw IsBusy.
  /// The watchdog stops with the engine: every tick for the length of a drive
  /// would be a guaranteed dead hop to main, and the exit restarts it.
  private func releaseSession() {
    stopWatchdog()
    stopEngine(finalize: true)
    guard sessionIsOurs() else { return }
    do {
      try session.setActive(false)
      diag("session released")
    } catch {
      // A refused deactivation (IsBusy while some IO winds down) would leave
      // the session active with the mic pinned for the whole drive — the
      // exact state the pause exists to end — and nothing else re-tries it:
      // every later route event while paused returns before this runs. One
      // delayed retry, still on q, still gated on the pause holding.
      diag("session release failed: \(error.localizedDescription); retrying in 1s")
      q.asyncAfter(deadline: .now() + 1) { [weak self] in
        guard let self = self, self.carPlayPaused, self.sessionIsOurs() else { return }
        do {
          try self.session.setActive(false)
          self.diag("session released on retry")
        } catch {
          self.diag("session release retry failed: \(error.localizedDescription)")
        }
      }
    }
  }

  /// The car port is gone. Same shape as the device-switch recovery below:
  /// clear any standing hold (a call that began before the car connected
  /// left one, and the pause gated every tick that would have expired it),
  /// then staggered attempts while the route settles. A background arm after
  /// our own deactivation may be refused (it is not a continuation); then the
  /// recorder waits for the app to open, like any refused hand-back. The hold
  /// set after the tries keeps a foreground watchdog to one try a minute
  /// against whatever refused them; a success clears it with its first
  /// buffer, and the foreground clears it too. The watchdog is restarted as
  /// the gap nudge's clock, even for a process that launched inside the car
  /// and never armed.
  private func exitCarPlayPause() {
    DispatchQueue.main.async { [weak self] in
      guard let self = self else { return }
      self.carPlayPaused = false
      self.interruptionHoldUntil = nil
      self.groupDefaults?.set(false, forKey: Self.carPlayKey)
      self.reloadControl()
      self.diag("CarPlay route gone: attempting resume")
      // Flag read ON q, next to the start, so a Stop that lands between a
      // main-thread read and the enqueue cannot leave a timer running for a
      // recorder that is off (disable's stop block would already have run).
      self.q.async { [weak self] in
        guard let self = self, self.cachedEnabled else { return }
        self.startWatchdog()
      }
      self.recover("carplay-disconnect", after: [0.0, 0.7, 2.5])
      DispatchQueue.main.asyncAfter(deadline: .now() + 3.5) { [weak self] in
        guard let self = self, self.cachedEnabled, !self.recording else { return }
        self.interruptionHoldUntil = Date().addingTimeInterval(self.interruptedRetryInterval)
      }
    }
  }

  private func configureSession() throws {
    // `.playAndRecord` + [.mixWithOthers, .allowBluetoothA2DP], mode `.default`.
    // The coexistence recipe, tuned on-device. Why each option:
    //   • `.mixWithOthers` — never interrupt / never get interrupted → session stays
    //     live 24/7 → the "can't restart mic from background" wall is never hit
    //     (only phone calls gap us, and we auto-resume on interruption-end).
    //   • `.allowBluetoothA2DP` — A2DP is OUTPUT-ONLY, so iOS can't route our mic to
    //     the AirPods; it uses the built-in mic while the user's audio stays
    //     high-quality on their AirPods. (`.allowBluetooth`/HFP is the POISON PILL —
    //     it grabs the AirPods mic in mono call-mode; never add it.)
    // NOTE: we deliberately do NOT put `.defaultToSpeaker` in the category. It means
    // "force output to the phone speaker," so re-activating in the BACKGROUND while
    // another app owns the AirPods route would require seizing that route → iOS
    // rejects it with `.cannotInterruptOthers` (560557684) on EVERY retry, wedging
    // recording after a speaker→AirPods switch. The earpiece fix is instead done
    // dynamically below, only when it can't interrupt anyone.
    //
    // Residual risk: the AirPods TUG (Continuity moving them Mac→iPhone) has NO
    // programmatic opt-out — input activity alone can trigger it. This config
    // minimizes it (never requests an AirPods route); the hard fix is the user's
    // AirPods setting "Connect to This iPhone → When Last Connected to This iPhone".
    // We deliberately do NOT register MPNowPlayingInfoCenter (a second tug trigger).
    // Pin the built-in mic BEFORE activating (belt-and-suspenders).
    //
    // Setting the category clears the speaker override below, even when the
    // category does not change, so it is set only when it differs. A re-arm
    // must not move the route: each move stops the engine that was just
    // started, which asks for another re-arm, and that loop runs twice a
    // second with the microphone restarting each time.
    let options: AVAudioSession.CategoryOptions = [.mixWithOthers, .allowBluetoothA2DP]
    if session.category != .playAndRecord || session.mode != .default
      || session.categoryOptions != options
    {
      do {
        try session.setCategory(.playAndRecord, mode: .default, options: options)
      } catch {
        throw SessionStepError(step: "category", underlying: error)
      }
    }
    // Largest IO buffer iOS grants (~93ms / 4096 frames vs the ~23ms default):
    // ~4× fewer audio-thread wakeups, which matters for a 24/7 capture graph.
    // Ambient recording has no latency requirement. Best-effort — iOS clamps.
    try? session.setPreferredIOBufferDuration(0.093)
    if let builtIn = session.availableInputs?.first(where: { $0.portType == .builtInMic }) {
      try? session.setPreferredInput(builtIn)
    }
    // Fewer deaths to recover from: when an incoming call shows as a banner
    // (an unlocked phone, with banner-style calls set), only an ACCEPTED call
    // interrupts the session, not the ring itself, so a
    // declined or ignored call no longer leaves the recorder down. No effect
    // for people who use full-screen call alerts. Best-effort, like the two
    // preferences above.
    if #available(iOS 14.5, *) {
      try? session.setPrefersNoInterruptionsFromSystemAlerts(true)
    }
    // The wake phrase taps and buzzes while the mic is open; iOS mutes both
    // during recording unless this is set.
    try? session.setAllowHapticsAndSystemSoundsDuringRecording(true)
    do {
      try session.setActive(true, options: .notifyOthersOnDeactivation)
    } catch {
      throw SessionStepError(step: "activate", underlying: error)
    }

    // Earpiece fix, done safely: `.playAndRecord` defaults output to the RECEIVER
    // (quiet top earpiece), and our always-on session owns the shared route — so
    // other apps' playback would come out the earpiece. Bump it to the bottom
    // speaker, but ONLY when there's no external output (built-in receiver/speaker).
    // When AirPods/headphones are active we override to `.none` (leave their route
    // untouched) — never seizing it, so we never hit `.cannotInterruptOthers`. This
    // only affects OTHER apps' output; our capture is unaffected, so `try?` is safe.
    // Output already on the speaker is left alone, so a re-arm moves nothing.
    let outs = session.currentRoute.outputs.map { $0.portType }
    let hasExternal = outs.contains { $0 != .builtInReceiver && $0 != .builtInSpeaker }
    if hasExternal {
      try? session.overrideOutputAudioPort(.none)
    } else if outs != [.builtInSpeaker] {
      try? session.overrideOutputAudioPort(.speaker)
    }
  }

  // MARK: - Chunk file (rotate without stopping the engine)

  private func openChunk(at start: Date = Date()) throws {
    let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    let url = dir.appendingPathComponent("mic_\(UUID().uuidString).m4a")
    let settings: [String: Any] = [
      AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
      AVSampleRateKey: targetSampleRate,
      AVNumberOfChannelsKey: 1,
      AVEncoderBitRateKey: targetBitRate,
    ]
    outFile = try AVAudioFile(forWriting: url, settings: settings,
                              commonFormat: .pcmFormatFloat32, interleaved: false)
    excludeFromBackup(url)
    chunkStart = start
    framesInChunk = 0
    sumSq = 0
    sampleCount = 0
  }

  /// Chunks outlive their enqueue by days when the outbox is at capacity
  /// (rc -5 keeps them for the sweep), and Documents rides iCloud/device
  /// backups by default — raw room audio must not reach a backup. Same
  /// posture as the outbox dir's exclusion in ReachPlugin. Best-effort, but
  /// a failure is logged: a silent one would put audio back in backups.
  private func excludeFromBackup(_ url: URL) {
    var u = url
    var vals = URLResourceValues()
    vals.isExcludedFromBackup = true
    do {
      try u.setResourceValues(vals)
    } catch {
      NSLog("[Audio] backup exclusion failed for %@: %@",
            url.lastPathComponent, error.localizedDescription)
    }
  }

  /// Called on the realtime tap thread for every input buffer.
  private func process(_ input: AVAudioPCMBuffer) {
    let now = Date()
    lastBufferAt = now  // liveness heartbeat (watchdog reads this)
    // Persist "last good capture" (throttled) so a kill→relaunch measures the REAL
    // gap (from when recording actually died, not from relaunch). And if a nudge was
    // showing, we've recovered — clear it so no stale "paused" lie lingers.
    if lastGoodPersistAt == nil || now.timeIntervalSince(lastGoodPersistAt!) > 60 {
      lastGoodPersistAt = now
      cachedLastGood = now.timeIntervalSince1970
      UserDefaults.standard.set(now.timeIntervalSince1970, forKey: lastGoodKey)
      groupDefaults?.set(now.timeIntervalSince1970, forKey: Self.heartbeatKey)
      persistListening()
    }
    if nudgeFired {
      nudgeFired = false
      DispatchQueue.main.async { [weak self] in self?.clearNudge() }
    }
    interruptionHoldUntil = nil  // audio is flowing — any interruption is over
    // The same evidence for the flag: a `.began` that did not in fact stop the
    // engine cleared it, and left false the watchdog would rebuild a healthy
    // engine (or, in the background, report it down). Every path that stops
    // the engine for real removes the tap first, so no buffer lands after it.
    // The background skip may have stopped the watchdog meanwhile; a live
    // recorder needs it back for liveness.
    if !recording {
      recording = true
      q.async { [weak self] in
        guard let self = self, self.cachedEnabled, self.recording, !self.carPlayPaused else { return }
        self.startWatchdog()
      }
    }
    // Schedule / place mute: mute, don't release. Everything above still ran — the
    // heartbeat and lastGood stamps say "capture is HEALTHY, just muted", which
    // keeps the watchdog quiet and the gap nudge silent. On window entry the
    // partial chunk finalizes once (outFile goes nil);
    // on exit the next buffer reopens a chunk and capture resumes seamlessly.
    let why = muteReason(at: now)
    // Listening is kept time. A mute is the only stretch the strip draws faint,
    // and a gap is only the absence of buffers. The heartbeat above already
    // ran, so a quiet room still reads as healthy.
    noteStretch(kept: why == nil, at: now)
    if let why = why {
      // The mute owns this stretch. Close a listening span so its row does
      // not run through the hours the person turned off, and drop pre-roll
      // from before the mute.
      flushListening(at: now)
      preroll.removeAll()
      endChunk()
      noteMuted(why, at: now)
      return
    }
    noteRecording(at: now)
    // A route change or a re-arm drops the floor. This buffer is recorded
    // from here; pre-roll from the old route is discarded.
    _ = consumeGateReset(at: now)
    let level = windowLevelDb(input)
    let dur = input.format.sampleRate > 0
      ? Double(input.frameLength) / input.format.sampleRate : 0
    let hold = recordingHold()
    let decision = withGate {
      $0.observe(levelDb: level, at: now.timeIntervalSince1970, forceRecording: hold)
    }
    if decision.events.contains(.enterListening) {
      enterListening()
    }
    if decision.events.contains(.leaveListening) {
      pushPreroll(input, at: now)
      drainPreroll(at: now)
      return
    }
    if withGate({ $0.state }) == .listening {
      pushPreroll(input, at: now)
      noteListening(level: level, at: now)
      addListening(dur, at: now)
      return
    }
    if outFile == nil { try? openChunk() }
    writeConverted(input)
    finishChunkIfDue()
  }

  /// RMS of the raw tap buffer, in dBFS, before conversion. The same measure
  /// in both gate states, so a level means one thing. Non-finite when the
  /// buffer is not float PCM: the gate then stays in recording.
  private func windowLevelDb(_ buf: AVAudioPCMBuffer) -> Float {
    guard let channels = buf.floatChannelData, buf.frameLength > 0 else { return .nan }
    let n = Int(buf.frameLength)
    let chs = Int(buf.format.channelCount)
    guard n > 0, chs > 0 else { return .nan }
    var sum = 0.0
    for c in 0..<chs {
      let p = channels[c]
      for i in 0..<n {
        let s = Double(p[i])
        sum += s * s
      }
    }
    let rms = sqrt(sum / Double(n * chs))
    return rms > 0 ? 20 * log10(Float(rms)) : -160
  }

  /// Wake, voice, dictation, or any other tap reader. The gate stays in
  /// recording while one of these is open. A schedule or place mute is
  /// handled before the gate and never reaches here.
  private func recordingHold() -> Bool {
    if WakePhrase.shared.requestOpen { return true }
    if WakeTalk.shared.holdsRecording { return true }
    if VoiceSession.shared.isActive { return true }
    sinkLock.lock()
    let attached = !tapSinks.isEmpty
    sinkLock.unlock()
    return attached
  }

  private func withGate<T>(_ body: (inout SoundGate) -> T) -> T {
    gateLock.lock()
    defer { gateLock.unlock() }
    return body(&gate)
  }

  /// A route change or a re-arm asked the gate to forget its floor. Runs on
  /// the tap thread. True when it fired.
  private func consumeGateReset(at now: Date) -> Bool {
    let decision = withGate { g -> SoundGate.Decision? in
      guard gateNeedsReset else { return nil }
      gateNeedsReset = false
      return g.reset()
    }
    guard let decision else { return false }
    preroll.removeAll()
    flushListening(at: now)
    if decision.events.contains(.leaveListening) {
      diag("gate: recording")
    }
    return true
  }

  private func requestGateReset() {
    gateLock.lock()
    gateNeedsReset = true
    gateLock.unlock()
  }

  /// Close the open chunk and rest. The buffer that crossed the hold is not
  /// in the file; it becomes the start of the pre-roll.
  private func enterListening() {
    endChunk()
    let floor = withGate { $0.noiseFloorDb() }
    if let floor {
      diag(String(format: "gate: listening, floor %.0f dB", floor))
    } else {
      diag("gate: listening")
    }
    persistListening()
  }

  private func pushPreroll(_ input: AVAudioPCMBuffer, at now: Date) {
    if let first = preroll.first, first.buffer.format != input.format {
      preroll.removeAll()
    }
    guard let copy = copyBuffer(input) else { return }
    preroll.append(Preroll(buffer: copy, at: now))
    let limit = now.addingTimeInterval(-SoundGate.preroll)
    while let first = preroll.first, first.at < limit {
      preroll.removeFirst()
    }
  }

  /// Open a chunk at the start of the pre-roll and write those buffers
  /// through the converter.
  private func drainPreroll(at now: Date) {
    let start = preroll.first?.at ?? now
    flushListening(at: start)
    diag("gate: recording")
    persistListening()
    let batch = preroll
    preroll.removeAll()
    do {
      try openChunk(at: start)
    } catch {
      diag("gate: chunk open failed: \(error.localizedDescription)")
      return
    }
    for item in batch { writeConverted(item.buffer) }
    finishChunkIfDue()
  }

  private func copyBuffer(_ buf: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
    guard let out = AVAudioPCMBuffer(pcmFormat: buf.format, frameCapacity: buf.frameLength),
      let src = buf.floatChannelData, let dst = out.floatChannelData
    else { return nil }
    out.frameLength = buf.frameLength
    let n = Int(buf.frameLength)
    for c in 0..<Int(buf.format.channelCount) {
      dst[c].update(from: src[c], count: n)
    }
    return out
  }

  /// Convert one hardware buffer into the open chunk and the wake phrase.
  private func writeConverted(_ input: AVAudioPCMBuffer) {
    guard let converter = converter else { return }
    let ratio = targetSampleRate / (hwFormat?.sampleRate ?? targetSampleRate)
    // A 0 Hz hwFormat would make this infinite and the AVAudioFrameCount cast
    // below traps on non-finite doubles. The arm guard keeps 0 Hz out of
    // hwFormat; this covers any straggler buffer racing a teardown.
    guard ratio.isFinite, ratio > 0 else { return }
    let cap = AVAudioFrameCount(Double(input.frameLength) * ratio) + 32
    guard let out = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: cap) else { return }
    var err: NSError?
    var fed = false
    converter.convert(to: out, error: &err) { _, status in
      if fed { status.pointee = .noDataNow; return nil }
      fed = true; status.pointee = .haveData; return input
    }
    if err != nil || out.frameLength == 0 { return }

    if let ch = out.floatChannelData?[0] {
      let n = Int(out.frameLength)
      for i in 0..<n {
        let s = ch[i]
        sumSq += Double(s * s)
      }
      sampleCount += Double(n)
    }

    try? outFile?.write(from: out)
    framesInChunk += out.frameLength
    WakePhrase.shared.feed(out)
  }

  private func finishChunkIfDue() {
    if wakeCutPending {
      wakeCutPending = false
      rotate(restart: true, urgent: true)
    } else if Double(framesInChunk) >= chunkSeconds * targetSampleRate {
      rotate(restart: true)
    }
  }

  private func noteListening(level: Float, at now: Date) {
    gateLock.lock()
    if listenStart == nil {
      listenStart = now
      listenPower = 0
      listenWindows = 0
    }
    if level.isFinite {
      listenPower += pow(10, Double(level) / 10)
      listenWindows += 1
    }
    let start = listenStart ?? now
    let due = now.timeIntervalSince(start) >= listenRowMax
    let avg = listenAvgLocked()
    if due {
      listenStart = now
      listenPower = 0
      listenWindows = 0
    }
    gateLock.unlock()
    if due { enqueueQuiet(start: start, end: now, avgDb: avg) }
  }

  /// Close the open listening span. `end` is the chunk that follows when
  /// sound returned, so the quiet row stops where the audio starts.
  private func flushListening(at end: Date) {
    gateLock.lock()
    let start = listenStart
    let avg = listenAvgLocked()
    listenStart = nil
    listenPower = 0
    listenWindows = 0
    gateLock.unlock()
    guard let start else { return }
    let rowEnd = min(end, start.addingTimeInterval(listenRowMax))
    guard rowEnd.timeIntervalSince(start) >= 0.5 else { return }
    enqueueQuiet(start: start, end: rowEnd, avgDb: avg)
  }

  private func listenAvgLocked() -> Float {
    guard listenWindows > 0, listenPower > 0 else { return -160 }
    return 10 * log10(Float(listenPower / Double(listenWindows)))
  }

  /// A quiet stretch on the silent path. No `muted_by`: that key is a
  /// silence the person chose. No `audio_data`.
  private func enqueueQuiet(start: Date, end: Date, avgDb: Float) {
    let rec: [String: Any] = [
      "id": UUID().uuidString,
      "audio_format": "m4a",
      "timestamp_start": isoMillis.string(from: start),
      "timestamp_end": isoMillis.string(from: end),
      "duration_seconds": end.timeIntervalSince(start),
      "is_silent": true,
      "average_db_level": Double(avgDb),
    ]
    q.async {
      guard let json = try? JSONSerialization.data(withJSONObject: rec),
            let str = String(data: json, encoding: .utf8) else { return }
      let rc = "microphone".withCString { s in str.withCString { j in virtues_enqueue(s, j) } }
      NSLog("[Audio] quiet %.0fs avg=%.0fdB rc=%d", end.timeIntervalSince(start), avgDb, rc)
    }
  }

  private func dayStamp(_ date: Date) -> String {
    let c = Calendar.current.dateComponents([.year, .month, .day], from: date)
    return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
  }

  private func loadListeningToday() {
    let today = dayStamp(Date())
    listeningDay = today
    guard let raw = UserDefaults.standard.string(forKey: listeningTodayKey) else { return }
    let parts = raw.split(separator: " ")
    guard parts.count == 2, parts[0] == Substring(today), let seconds = Double(parts[1]) else { return }
    listeningSeconds = seconds
  }

  private func addListening(_ seconds: TimeInterval, at now: Date) {
    guard seconds.isFinite, seconds > 0 else { return }
    gateLock.lock()
    let day = dayStamp(now)
    if day != listeningDay {
      listeningDay = day
      listeningSeconds = 0
    }
    listeningSeconds += seconds
    gateLock.unlock()
  }

  private func persistListening() {
    gateLock.lock()
    let raw = "\(listeningDay) \(listeningSeconds)"
    gateLock.unlock()
    UserDefaults.standard.set(raw, forKey: listeningTodayKey)
  }

  /// Seconds the gate has spent listening today, for the Device screen's
  /// audio status.
  public func listeningSecondsToday() -> Int {
    gateLock.lock()
    let day = dayStamp(Date())
    if day != listeningDay {
      listeningDay = day
      listeningSeconds = 0
    }
    let seconds = listeningSeconds
    gateLock.unlock()
    return Int(seconds.rounded())
  }

  /// End the open chunk without opening another, for a mute or a quiet room.
  /// A chunk with samples ships. A chunk with none is deleted: rotate() would
  /// return at its sampleCount guard and leave the writer open, and the chunk
  /// would then span the gap with wrong timestamps.
  ///
  /// This never binds `outFile` to a local. A local keeps the writer alive
  /// past rotate()'s `outFile = nil`, and the file is then read before it is
  /// finalized.
  private func endChunk() {
    guard outFile != nil else { return }
    WakePhrase.shared.streamBroke()
    if sampleCount > 0 {
      rotate(restart: false)
      return
    }
    let url = outFile!.url
    outFile = nil
    try? FileManager.default.removeItem(at: url)
  }

  /// Close the current file, enqueue it, open a fresh one.
  /// Runs on the tap thread at a boundary, or on `q` for stop/teardown.
  ///
  /// `urgent` is a spoken request the wake phrase just closed: the chunk is
  /// uploaded right after it is queued instead of at the next drain.
  private func rotate(restart: Bool, urgent: Bool = false) {
    // A stop or a rest closes the listening span too. A mid-chunk rotate
    // does not: that span is only open while no file is.
    if !restart { flushListening(at: Date()) }
    guard outFile != nil, let start = chunkStart, sampleCount > 0 else {
      if restart { try? openChunk() }
      return
    }
    let url = outFile!.url
    let end = Date()
    let rms = sqrt(sumSq / sampleCount)
    let avgDb = rms > 0 ? 20 * log10(Float(rms)) : -160
    // Drop the writer's ONLY strong reference so ARC deallocates it RIGHT NOW — its
    // destructor is what writes the `moov` atom (codec config + sample tables) that
    // makes the .m4a a valid, decodable file. CRITICAL: do NOT bind `let done =
    // outFile` and read via that — a lingering strong local keeps the file alive
    // past `outFile = nil`, so the destructor never runs before the async read
    // below, and we ship an unfinalized chunk (ftyp + raw AAC, no moov). That is
    // exactly the corruption that made every chunk unplayable + Gemini hallucinate.
    // Reading `outFile!.url` into a value first, then nil-ing, guarantees no
    // surviving reference → synchronous dealloc → finalized file → safe to read.
    // close() writes the `moov` atom now, whatever else still refers to the
    // writer, so the read below never depends on when ARC frees it.
    if #available(iOS 18.0, macOS 15.0, *) { outFile?.close() }
    outFile = nil
    if restart { try? openChunk() }

    // Every chunk the gate opened keeps its audio. A replay over stored
    // recordings showed that dropping chunks with little sound above the
    // floor dropped faint speech.
    sinkLock.lock()
    // A session still running at the cut is in the next chunk as well, even
    // if it ends before that chunk does.
    let live = VoiceSession.shared.isActive
    let voice = voiceInChunk || live
    voiceInChunk = live
    sinkLock.unlock()
    q.async { [weak self] in
      guard let self = self else { return }
      let rc = self.finalizeAndEnqueue(
        url: url, start: start, end: end, avgDb: avgDb, wake: urgent, voice: voice)
      if urgent && rc == 0 { self.uploadNow() }
    }
  }

  /// Upload the outbox now, for a spoken request. Off the recorder's queue,
  /// because a drain can take seconds, and under a background-task
  /// assertion, so iOS lets it finish when the app is in the background.
  private func uploadNow() {
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      var bg: UIBackgroundTaskIdentifier = .invalid
      bg = UIApplication.shared.beginBackgroundTask(withName: "virtues-spoken-request") {
        UIApplication.shared.endBackgroundTask(bg); bg = .invalid
      }
      let rc = virtues_drain_urgent(20)
      self?.diag("wake: request uploaded (rc \(rc))")
      if bg != .invalid { UIApplication.shared.endBackgroundTask(bg) }
    }
  }

  /// Returns the outbox rc (0 = taken, rcOutboxCapacity = refused for space,
  /// other negatives = broken) so the orphan sweep can stop on a deterministic
  /// refusal; 0 when the chunk was dropped as worthless, -1 when our own
  /// serialization failed (file kept). rotate() ignores the value.
  @discardableResult
  private func finalizeAndEnqueue(
    url: URL, start: Date, end: Date, avgDb: Float, wake: Bool = false, voice: Bool = false
  ) -> Int32 {
    // NO blanket `defer { removeItem }` here. Every other stream this app
    // collects re-reads a source that persists — chat.db, HealthKit, Contacts —
    // so a failed handoff costs a retry. Audio's source IS this file. Deleting
    // it unconditionally, before the enqueue below has even run, made a full
    // disk or an uninitialized outbox destroy the recording permanently, with
    // one NSLog as the only trace. The file is now deleted at exactly two
    // points: when it is provably worthless, and when the outbox has taken it.
    guard let data = try? Data(contentsOf: url), data.count > 1000 else {
      // Worthless: nothing recoverable in a truncated or unreadable husk.
      NSLog("[Audio] chunk too small / unreadable, dropping")
      try? FileManager.default.removeItem(at: url)
      return 0
    }
    var rec: [String: Any] = [
      "id": UUID().uuidString,
      "audio_format": "m4a",
      "timestamp_start": isoMillis.string(from: start),
      "timestamp_end": isoMillis.string(from: end),
      "duration_seconds": end.timeIntervalSince(start),
      "is_silent": false,
      "average_db_level": Double(avgDb),
      "audio_data": data.base64EncodedString(),
    ]
    // The wake phrase cut this chunk: it ends with a spoken request, so the
    // server transcribes it and reads it for requests at once.
    if wake { rec["wake"] = true }
    // A live voice session ran during this chunk (`markVoice`).
    if voice { rec["voice"] = true }
    guard let json = try? JSONSerialization.data(withJSONObject: rec),
          let str = String(data: json, encoding: .utf8) else {
      // Our own encoding bug, not the file's fault — keep the audio. The sweep
      // will retry it, and its age cap eventually bounds the damage.
      NSLog("[Audio] chunk failed to serialize — KEPT at %@", url.lastPathComponent)
      return -1
    }
    let rc = "microphone".withCString { s in str.withCString { j in virtues_enqueue(s, j) } }
    NSLog("[Audio] enqueued chunk %d bytes, avg=%.0fdB rc=%d", data.count, avgDb, rc)
    guard rc == 0 else {
      // The outbox did NOT take it (capacity, uninitialized, disk full, SQLite
      // error). Keeping the file is the whole point: the outbox is durable once
      // a row lands, so the only unrecoverable window is right here.
      NSLog("[Audio] enqueue failed rc=%d — chunk KEPT at %@", rc, url.lastPathComponent)
      return rc
    }
    try? FileManager.default.removeItem(at: url)
    return 0
  }

  /// Re-offer chunks that a previous run wrote but could not hand to the outbox.
  ///
  /// This is the other half of not deleting on failure: without it, a retained
  /// chunk is never retried and never removed, and Documents grows without
  /// bound. Runs on arm, which is the same trigger that would have produced
  /// them, so recovery needs no new schedule.
  ///
  /// `maxAge` is a backstop, not a policy — a chunk nothing has accepted in a
  /// week is not going to be accepted, and unbounded growth on a phone is its
  /// own failure. It is deliberately far longer than any transient outbox
  /// problem.
  private func sweepOrphanChunks() {
    let fm = FileManager.default
    guard let dir = fm.urls(for: .documentDirectory, in: .userDomainMask).first,
          let files = try? fm.contentsOfDirectory(
            at: dir, includingPropertiesForKeys: [.contentModificationDateKey])
    else { return }
    let live = outFile?.url
    let maxAge: TimeInterval = 7 * 24 * 60 * 60
    for url in files where url.lastPathComponent.hasPrefix("mic_")
      && url.pathExtension == "m4a" && url != live {
      let modified = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?
        .contentModificationDate ?? Date()
      if Date().timeIntervalSince(modified) > maxAge {
        NSLog("[Audio] orphan chunk older than 7d, dropping %@", url.lastPathComponent)
        try? fm.removeItem(at: url)
        continue
      }
      // Timestamps are unknown for a chunk we did not just close, so bound it
      // by the file's own mtime rather than inventing a span. Better a slightly
      // imprecise window than a lost recording.
      guard let data = try? Data(contentsOf: url), data.count > 1000 else {
        try? fm.removeItem(at: url)
        continue
      }
      let end = modified
      let start = end.addingTimeInterval(-chunkSeconds)
      excludeFromBackup(url)  // legacy orphans predate creation-time flagging
      NSLog("[Audio] retrying orphan chunk %@", url.lastPathComponent)
      // Pool per chunk: this loop runs inside ONE dispatch block (startEngine
      // on q, under armEngine's bg-task assertion), and the ~2.4MB of
      // base64/JSON temporaries per chunk otherwise accumulate for the whole
      // sweep — a serial queue's default pool drains at thread idle, not per
      // block. After a long outbox outage that is jetsam bait at exactly the
      // moment the background memory limit is tightest.
      let rc = autoreleasepool {
        finalizeAndEnqueue(url: url, start: start, end: end, avgDb: -50)
      }
      // Capacity is a property of the queue, not the chunk: every later orphan
      // in this pass gets the same refusal, so stop paying the read + base64
      // for guaranteed no's. The next arm retries; the age cap still bounds
      // the backlog.
      if rc == rcOutboxCapacity {
        NSLog("[Audio] outbox at capacity — deferring remaining orphan retries to next arm")
        break
      }
    }
  }

  // MARK: - Interruptions / route / config / foreground (resurrection vectors)

  @objc private func handleInterruption(_ note: Notification) {
    guard let info = note.userInfo,
      let raw = info[AVAudioSessionInterruptionTypeKey] as? UInt,
      let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
    switch type {
    case .began:
      // Alarm/call/Siri deactivated our session + stopped the engine. Finalize the
      // partial chunk. Do NOT setActive(false) — keep it as recoverable as possible.
      // Log the reason (iOS 14.5+): field debugging can't otherwise tell an alarm
      // from a call from an app-suspend, and the fix for each differs.
      var why = "n/a"
      if #available(iOS 14.5, *), let raw = info[AVAudioSessionInterruptionReasonKey] as? UInt {
        switch AVAudioSession.InterruptionReason(rawValue: raw) {
        case .default: why = "default"
        case .builtInMicMuted: why = "builtInMicMuted"
        case .some(let other): why = "raw=\(other.rawValue)"  // e.g. routeDisconnected (iOS 17)
        case .none: why = "raw=\(raw)"
        }
      }
      diag("interruption began (reason=\(why)): holding re-arms")
      interruptionHoldUntil = Date().addingTimeInterval(interruptedRetryInterval)
      interrupted = true
      q.async { [weak self] in
        guard let self = self else { return }
        self.rotate(restart: false)
        self.recording = false
      }
    case .ended:
      // Always TRY to resume (drop the .shouldResume gate — an always-on recorder
      // always wants back). This is the hand-back a background resume has been
      // seen to work for; armEngine wraps it in a bg-task assertion.
      diag("interruption ended: attempting resume")
      interruptionHoldUntil = nil
      recover("interruption-end", after: [0.3])
    @unknown default: break
    }
  }

  @objc private func handleConfigChange(_ note: Notification) {
    // Route/format change stopped the engine. Finalize + re-arm (new hw format).
    // Deliberately does NOT clear interruptionHoldUntil: a config change can be
    // a SIDE EFFECT of the interruption that set the hold (the engine stops when
    // an alarm/call takes the session), and clearing here would reintroduce the
    // mid-ring re-arm fight. If a hold stands, the re-arm below gates and the
    // real resume arrives with `.ended`; with no hold, behavior is unchanged.
    guard let changed = note.object as? AVAudioEngine else { return }
    q.async { [weak self] in
      guard let self = self, changed === self.engine else { return }
      self.diag("engine config change: re-arming")
      self.rotate(restart: false)
      if self.tapInstalled { self.engine.inputNode.removeTap(onBus: 0); self.tapInstalled = false }
      if self.engine.isRunning { self.engine.stop() }
      self.recording = false
      self.recover("config-change", after: [0.25])
    }
  }

  @objc private func handleRouteChange(_ note: Notification) {
    guard let raw = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
      let reason = AVAudioSession.RouteChangeReason(rawValue: raw) else { return }
    // Every route change, our own category and override changes included: the
    // log should show how often the session moved, and who moved it.
    let outs = session.currentRoute.outputs.map { $0.portType.rawValue }.joined(separator: "+")
    diag("route change: \(routeChangeName(reason)), output \(outs.isEmpty ? "none" : outs)")
    // The floor belongs to the route that was just measured.
    requestGateReset()
    // CarPlay gate, before the reason switch. ENTER on any positive read, on
    // any reason: the car can arrive as newDeviceAvailable,
    // routeConfigurationChange or override depending on wired/wireless and on
    // what else was routed. EXIT only on the system's own word that the car
    // left — `.oldDeviceUnavailable` with the car in the previous route —
    // never on a bare negative read (see the asymmetry at `pausePorts`).
    // While paused, every other route event is swallowed: each would
    // otherwise re-pin the mic on the car route.
    let car = carPlayRoute()
    if car, !carPlayPaused {
      enterCarPlayPause(reason: "route-change")
      q.async { [weak self] in self?.releaseSession() }
      return
    }
    if carPlayPaused {
      let prev = note.userInfo?[AVAudioSessionRouteChangePreviousRouteKey]
        as? AVAudioSessionRouteDescription
      if reason == .oldDeviceUnavailable, !car, let p = prev, hasPausePort(p) {
        exitCarPlayPause()
      }
      return
    }
    switch reason {
    case .newDeviceAvailable, .oldDeviceUnavailable:
      // A device switch (e.g. plugging into / out of AirPods) deactivates our
      // session and stops the engine, but — unlike a phone call — delivers an
      // interruption `.began` with NO matching `.ended`. So we can't wait passively:
      // re-pin the mic, then SELF-RECOVER with staggered re-arms (the session may
      // still be settling at the first attempt). ensureRecording is idempotent, so
      // once one succeeds the rest are no-ops. If none does, the recorder waits
      // for the app to open.
      interruptionHoldUntil = nil
      // Only a session that is already ours gets re-pinned. Unguarded, this
      // activated a playAndRecord session with the built-in mic pinned on
      // every device switch for users who had NEVER enabled recording — a
      // route mutation nobody asked for. A STOPPED recorder's session is
      // still ours and still active, and this refresh is what restores its
      // speaker override after a device switch resets it (otherwise other
      // apps' output lands in the receiver), so it deliberately keeps
      // running for that case. Re-checked against the CarPlay flag ON q: a
      // block queued by the AirPods coming out as the user gets in the car
      // would otherwise run ahead of the pause's release and evict once.
      q.async { [weak self] in
        guard let self = self, self.sessionIsOurs(), !self.carPlayPaused else { return }
        try? self.configureSession()
      }
      recover("route-change", after: [0.7, 2.5])
    default: break
    }
  }

  private func routeChangeName(_ r: AVAudioSession.RouteChangeReason) -> String {
    switch r {
    case .newDeviceAvailable: return "new device"
    case .oldDeviceUnavailable: return "device gone"
    case .categoryChange: return "category change"
    case .override: return "override"
    case .wakeFromSleep: return "wake from sleep"
    case .noSuitableRouteForCategory: return "no suitable route"
    case .routeConfigurationChange: return "configuration change"
    case .unknown: return "unknown"
    @unknown default: return "raw=\(r.rawValue)"
    }
  }

  @objc private func handleMediaReset() {
    // Full audio-subsystem reset — rebuild everything.
    diag("media services reset: rebuilding")
    interruptionHoldUntil = nil
    q.async { [weak self] in
      guard let self = self else { return }
      if self.tapInstalled { self.engine.inputNode.removeTap(onBus: 0); self.tapInstalled = false }
      self.flushListening(at: Date())
      // The next buffer, if one arrives, drops the pre-roll with the floor.
      self.requestGateReset()
      self.converter = nil
      self.recording = false
    }
    recover("media-reset", after: [0.3])
  }

  @objc private func handleForeground() {
    interruptionHoldUntil = nil
    // The one deliberate negative route read (see `pausePorts`): a missed
    // disconnect edge must not strand a user at home on "Paused · CarPlay".
    // If the read is wrong and the car is in fact there, the cost is one
    // activation that the post-activate check releases — with the user
    // holding the phone, not every couple of minutes in the background.
    if carPlayPaused, !carPlayRoute() {
      let now = Date()
      if let last = lastForegroundBackstopAt,
         now.timeIntervalSince(last) < foregroundBackstopInterval {
        return  // recently tried and the car was in fact still there
      }
      lastForegroundBackstopAt = now
      diag("foreground with no car port while paused: treating as disconnect")
      exitCarPlayPause()
      return
    }
    ensureRecording(reason: "foreground")
  }
}
