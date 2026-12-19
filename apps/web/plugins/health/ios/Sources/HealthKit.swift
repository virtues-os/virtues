import Foundation
import HealthKit

// Shared outbox enqueue (defined in the reach plugin's ffi.rs; one app binary).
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

// When history may go (the reach plugin's HistoryPolicy.swift): 0 wait,
// 1 slow, 2 full.
@_silgen_name("virtues_history_allowance")
private func virtues_history_allowance() -> Int32

private let iso: ISO8601DateFormatter = {
  let f = ISO8601DateFormatter()
  f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
  return f
}()

/// The phone's own calendar day. Cycle samples are all-day, and only the phone
/// knows which day a midnight belongs to; the box cannot recover it from UTC.
private let localDay: DateFormatter = {
  let f = DateFormatter()
  f.calendar = Calendar(identifier: .gregorian)
  f.locale = Locale(identifier: "en_US_POSIX")
  f.timeZone = .current
  f.dateFormat = "yyyy-MM-dd"
  return f
}()

/// A cycle-log category type and how its values read on the box. `fixed` is
/// the value for a type whose samples carry none of their own (Apple's
/// deviation flags); a type with neither sends no value (spotting).
private struct CycleType {
  let id: HKCategoryTypeIdentifier
  let kind: String
  var values: [Int: String] = [:]
  var fixed: String? = nil
}

/// One quantity metric we read, with its box `metric_type` + unit.
private struct QType {
  let id: HKQuantityTypeIdentifier
  let metric: String
  let unit: HKUnit
  let unitLabel: String
}

/// The HealthKit collector: this phone's health data → the shared outbox → box.
///
/// Backfill + incremental are one code path: an `HKAnchoredObjectQuery` with a
/// 3-year predicate. First run pages through all history (persisting the anchor
/// after each page → resumable); later runs return only new samples. Enqueue is
/// idempotent (id = HKSample.uuid), so re-fetching after a crash dedups at the box.
///
/// The backfill is history, and it pages only when `HistoryPolicy` allows:
/// while the phone charges on an unmetered network, or one page a pass once
/// it has waited a few days and the app is open. Until it is done,
/// `sendRecent` sends the last two weeks and everything new at every pass, so
/// nothing recent waits on a charge.
public final class HealthCollector {
  public static let shared = HealthCollector()

  private let store = HKHealthStore()
  private var timer: DispatchSourceTimer?
  private var collecting = false
  /// The pass over the general types: its number, whether it is under way,
  /// and when its last page came back. A first backfill takes many minutes,
  /// and a second pass started beside it by the 5-minute timer would read the
  /// same pages again and break the order.
  private var currentPass = 0
  private var passRunning = false
  private var passPageAt = Date.distantPast
  private let passLock = NSLock()
  /// A pass with no page back for this long is given up on, so a query whose
  /// answer never came cannot stop health collection until a relaunch. An
  /// answer can also arrive late, after iOS suspended the app mid-pass. The
  /// pass given up on then finishes the type it was on and stops.
  private let passQuietLimit: TimeInterval = 600
  /// Backfill pages one pass may read when history is allowed only slowly.
  private let slowPagesPerPass = 1
  /// What is left of that in the current pass.
  private var slowPagesLeft = 0

  /// How far back to backfill (user-expandable later).
  private let backfillYears = 3
  /// Sent newest first before a type's backfill starts. The backfill pages
  /// oldest first and the outbox sends in the order it was queued, so without
  /// this today's steps and heart rate reached the server hours after 2023.
  /// Two weeks is what a day page, a week chart and "how did I sleep" read.
  private let recentDays = 14
  /// Page size for the anchored backfill.
  private let pageLimit = 2000
  private let enabledKey = "virtues.health.enabled"
  /// Cycle tracking is its own opt-in with its own Health sheet, never part
  /// of the general one.
  private let cycleEnabledKey = "virtues.health.cycle.enabled"

  private init() {
    "healthkit".withCString { name in
      virtues_set_stream_state_provider(name) { buffer, size in
        writeStreamState(HealthCollector.shared.isCollecting ? "on" : "off", buffer, size)
      }
    }
  }

  public var isCollecting: Bool { collecting }

  public func isAvailable() -> Bool { HKHealthStore.isHealthDataAvailable() }

  /// The person went through `enable`. Not a grant: HealthKit never tells an
  /// app whether read access was allowed (a refusal reads back as an empty
  /// store), so this flag is all there is to gate collection on.
  public func optedIn() -> Bool { UserDefaults.standard.bool(forKey: enabledKey) }

  /// The person turned on cycle tracking. Not a grant, as with `optedIn`.
  public func cycleOptedIn() -> Bool { UserDefaults.standard.bool(forKey: cycleEnabledKey) }

  /// Whether the Health sheet has been shown for every type we read, which is
  /// the most iOS will say: `requested`, `not_requested`, `unavailable` (no
  /// HealthKit on this device) or `unknown` (iOS could not tell). `requested`
  /// says nothing about what the person allowed.
  public func permission(_ done: @escaping (String) -> Void) {
    guard isAvailable() else { done("unavailable"); return }
    store.getRequestStatusForAuthorization(toShare: [], read: readTypes()) { status, _ in
      switch status {
      case .unnecessary: done("requested")
      case .shouldRequest: done("not_requested")
      default: done("unknown")
      }
    }
  }

  /// The same as `permission`, for the cycle sheet.
  public func cyclePermission(_ done: @escaping (String) -> Void) {
    guard isAvailable() else { done("unavailable"); return }
    store.getRequestStatusForAuthorization(toShare: [], read: cycleReadTypes()) { status, _ in
      switch status {
      case .unnecessary: done("requested")
      case .shouldRequest: done("not_requested")
      default: done("unknown")
      }
    }
  }

  /// The quantity types in the order they are read, after sleep. The outbox
  /// sends health in the order it was queued, so this is the order the server
  /// gets them. Heart rate goes last: it has by far the most samples and says
  /// the least on its own.
  private let quantityTypes: [QType] = [
    QType(id: .stepCount, metric: "steps", unit: .count(), unitLabel: "steps"),
    QType(id: .activeEnergyBurned, metric: "active_energy", unit: .kilocalorie(), unitLabel: "kcal"),
    QType(id: .distanceWalkingRunning, metric: "distance", unit: .meter(), unitLabel: "m"),
    QType(id: .restingHeartRate, metric: "resting_heart_rate",
          unit: HKUnit.count().unitDivided(by: .minute()), unitLabel: "bpm"),
    QType(id: .heartRateVariabilitySDNN, metric: "heart_rate_variability",
          unit: HKUnit.secondUnit(with: .milli), unitLabel: "ms"),
    QType(id: .heartRate, metric: "heart_rate",
          unit: HKUnit.count().unitDivided(by: .minute()), unitLabel: "bpm"),
  ]

  private func readTypes() -> Set<HKObjectType> {
    var s = Set<HKObjectType>()
    for qt in quantityTypes {
      if let t = HKObjectType.quantityType(forIdentifier: qt.id) { s.insert(t) }
    }
    if let sleep = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) { s.insert(sleep) }
    return s
  }

  // MARK: - Cycle types
  //
  // Never requested: sexual activity, pregnancy and progesterone tests, and
  // (until their own switch) pregnancy and lactation. Not asking is what keeps
  // them on the phone. See agents/plan/cycle-tracking-plan.md.

  private func cycleTypes() -> [CycleType] {
    var t = [
      CycleType(id: .menstrualFlow, kind: "flow",
                values: [1: "unspecified", 2: "light", 3: "medium", 4: "heavy", 5: "none"]),
      CycleType(id: .intermenstrualBleeding, kind: "spotting"),
      CycleType(id: .ovulationTestResult, kind: "ovulation_test",
                values: [1: "negative", 2: "lh_surge", 3: "indeterminate", 4: "estrogen_surge"]),
      CycleType(id: .cervicalMucusQuality, kind: "cervical_mucus",
                values: [1: "dry", 2: "sticky", 3: "creamy", 4: "watery", 5: "egg_white"]),
    ]
    if #available(iOS 14.3, *) {
      t.append(CycleType(id: .contraceptive, kind: "contraceptive",
                         values: [1: "unspecified", 2: "implant", 3: "injection", 4: "iud",
                                  5: "ring", 6: "oral", 7: "patch"]))
    }
    if #available(iOS 16.0, *) {
      t.append(CycleType(id: .irregularMenstrualCycles, kind: "deviation", fixed: "irregular"))
      t.append(CycleType(id: .infrequentMenstrualCycles, kind: "deviation", fixed: "infrequent"))
      t.append(CycleType(id: .prolongedMenstrualPeriods, kind: "deviation", fixed: "prolonged"))
      t.append(CycleType(id: .persistentIntermenstrualBleeding, kind: "deviation",
                         fixed: "persistent_spotting"))
    }
    return t
  }

  /// Every HealthKit symptom type, by the name the box stores.
  private let symptomTypes: [(HKCategoryTypeIdentifier, String)] = [
    (.abdominalCramps, "abdominal_cramps"), (.acne, "acne"),
    (.appetiteChanges, "appetite_changes"), (.bladderIncontinence, "bladder_incontinence"),
    (.bloating, "bloating"), (.breastPain, "breast_pain"),
    (.chestTightnessOrPain, "chest_tightness_or_pain"), (.chills, "chills"),
    (.constipation, "constipation"), (.coughing, "coughing"), (.diarrhea, "diarrhea"),
    (.dizziness, "dizziness"), (.drySkin, "dry_skin"), (.fainting, "fainting"),
    (.fatigue, "fatigue"), (.fever, "fever"), (.generalizedBodyAche, "generalized_body_ache"),
    (.hairLoss, "hair_loss"), (.headache, "headache"), (.heartburn, "heartburn"),
    (.hotFlashes, "hot_flashes"), (.lossOfSmell, "loss_of_smell"),
    (.lossOfTaste, "loss_of_taste"), (.lowerBackPain, "lower_back_pain"),
    (.memoryLapse, "memory_lapse"), (.moodChanges, "mood_changes"), (.nausea, "nausea"),
    (.nightSweats, "night_sweats"), (.pelvicPain, "pelvic_pain"),
    (.rapidPoundingOrFlutteringHeartbeat, "rapid_pounding_or_fluttering_heartbeat"),
    (.runnyNose, "runny_nose"), (.shortnessOfBreath, "shortness_of_breath"),
    (.sinusCongestion, "sinus_congestion"), (.skippedHeartbeat, "skipped_heartbeat"),
    (.sleepChanges, "sleep_changes"), (.soreThroat, "sore_throat"),
    (.vaginalDryness, "vaginal_dryness"), (.vomiting, "vomiting"), (.wheezing, "wheezing"),
  ]

  /// A symptom's value names, which follow its HealthKit enum. Zero means
  /// "unspecified" for severity but "present" for presence, so the raw int
  /// never travels alone.
  private func symptomValue(_ name: String, _ raw: Int) -> String? {
    switch name {
    case "mood_changes", "sleep_changes":
      return [0: "present", 1: "not_present"][raw]
    case "appetite_changes":
      return [0: "unspecified", 1: "no_change", 2: "decreased", 3: "increased"][raw]
    default:
      return [0: "unspecified", 1: "not_present", 2: "mild", 3: "moderate", 4: "severe"][raw]
    }
  }

  private func cycleReadTypes() -> Set<HKObjectType> {
    var s = Set<HKObjectType>()
    for c in cycleTypes() {
      if let t = HKObjectType.categoryType(forIdentifier: c.id) { s.insert(t) }
    }
    for (id, _) in symptomTypes {
      if let t = HKObjectType.categoryType(forIdentifier: id) { s.insert(t) }
    }
    if let t = HKObjectType.quantityType(forIdentifier: .basalBodyTemperature) { s.insert(t) }
    if #available(iOS 16.0, *),
      let t = HKObjectType.quantityType(forIdentifier: .appleSleepingWristTemperature) {
      s.insert(t)
    }
    return s
  }

  // MARK: - Lifecycle

  /// Explicit opt-in: prompt for access, then backfill + start collecting.
  public func enable(_ completion: @escaping (Bool) -> Void) {
    guard isAvailable() else { completion(false); return }
    store.requestAuthorization(toShare: nil, read: readTypes()) { [weak self] ok, _ in
      DispatchQueue.main.async {
        if ok { UserDefaults.standard.set(true, forKey: self?.enabledKey ?? "virtues.health.enabled") }
        self?.start()
        completion(ok)
      }
    }
  }

  /// Cycle tracking's own opt-in: its own Health sheet, then a backfill of
  /// the whole history for these types. The app turns this on only for a box
  /// that can store them (`api_version` 5); a box below that would drop them
  /// while the anchors move past.
  public func enableCycle(_ completion: @escaping (Bool) -> Void) {
    guard isAvailable() else { completion(false); return }
    store.requestAuthorization(toShare: nil, read: cycleReadTypes()) { [weak self] ok, _ in
      DispatchQueue.main.async {
        guard let self = self else { return }
        if ok { UserDefaults.standard.set(true, forKey: self.cycleEnabledKey) }
        self.start()
        self.collectAll()
        completion(ok)
      }
    }
  }

  /// Launch auto-resume: start collecting only if already opted in; no prompt.
  public func resume() {
    guard isAvailable(), optedIn() || cycleOptedIn() else { return }
    start()
  }

  private func start() {
    if collecting { return }
    collecting = true

    // One-time: an earlier build sent sleep in the wrong shape, so the box
    // dropped it while our anchor advanced past it. Reset the sleep anchor once
    // to re-backfill (the box dedups on HKSample.uuid, so re-fetch is safe).
    let migKey = "virtues.health.sleep_refetch_v1"
    if !UserDefaults.standard.bool(forKey: migKey) {
      UserDefaults.standard.removeObject(forKey: anchorKey(HKCategoryTypeIdentifier.sleepAnalysis.rawValue))
      UserDefaults.standard.set(true, forKey: migKey)
    }

    collectAll()  // immediate

    // Ask iOS for a periodic background window (stationary catch-up); the
    // handler self-chains thereafter. The history window waits for a charge.
    BackgroundSync.shared.schedule()
    if historyPending() { BackgroundSync.shared.scheduleHistory() }

    // History may go now (the phone went on charge, or the app came on screen
    // after history waited): start rather than wait for the next timer pass.
    NotificationCenter.default.addObserver(
      forName: Notification.Name("virtues.history.open"), object: nil, queue: nil
    ) { [weak self] _ in self?.collectAll() }

    // While the process is alive, poll every 5 min for new samples. Background
    // catch-up comes from BGProcessingTask / any wake calling collectAll().
    let t = DispatchSource.makeTimerSource(queue: .global(qos: .utility))
    t.schedule(deadline: .now() + 300, repeating: 300)
    t.setEventHandler { [weak self] in self?.collectAll() }
    t.resume()
    timer = t
  }

  /// Fetch new samples for every type (safe to call from any wake). No-op if
  /// not authorized.
  ///
  /// The general types are read one at a time, sleep first and then
  /// `quantityTypes` in order, each finishing every page before the next
  /// starts. Queries run side by side would queue their pages mixed together.
  /// A call while a pass is under way leaves the general types to that pass.
  /// Cycle types are small and run beside it.
  ///
  /// A type whose backfill has not finished first sends its last
  /// `recentDays`, newest first (`sendRecent`), for every type before any
  /// history. The backfill sends those samples again later. They keep their
  /// ids, so the outbox and the server keep one copy.
  public func collectAll() {
    if optedIn(), let pass = beginPass() {
      sendRecent(from: 0, pass: pass) { [weak self] in
        self?.collectSleep(pass: pass) { self?.collectQuantities(from: 0, pass: pass) }
      }
    }
    if cycleOptedIn() { collectCycle() }
  }

  /// Sleep, then `quantityTypes` in order: the general types, as one list.
  private func generalTypes() -> [(type: HKSampleType, record: (HKSample) -> [String: Any]?)] {
    var out: [(type: HKSampleType, record: (HKSample) -> [String: Any]?)] = []
    if let sleep = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) {
      out.append((sleep, { [weak self] s in self?.sleepRecord(s) }))
    }
    for qt in quantityTypes {
      guard let type = HKObjectType.quantityType(forIdentifier: qt.id) else { continue }
      out.append((type, { [weak self] s in self?.quantityRecord(s, qt) }))
    }
    return out
  }

  /// Send the last `recentDays` of each general type whose backfill has not
  /// finished, newest first, one type after another, then call `done`.
  ///
  /// This reads with a plain sample query and never touches the anchors, so
  /// what the backfill sends, and when its anchor may advance, is unchanged.
  /// A failed enqueue here only means the backfill delivers the sample in its
  /// turn instead.
  ///
  /// A backfill takes many passes when iOS suspends the app. Each later pass
  /// sends only what started after the previous one asked, less an hour for
  /// samples a watch syncs late, so the same two weeks are not queued again
  /// at every pass.
  private func sendRecent(from index: Int, pass: Int, done: @escaping () -> Void) {
    guard isCurrent(pass) else { return }
    let types = generalTypes()
    guard index < types.count else { done(); return }
    let (type, record) = types[index]
    guard backfillPending(type) else {
      sendRecent(from: index + 1, pass: pass, done: done)
      return
    }
    let sentKey = recentSentKey(type.identifier)
    let floor = Calendar.current.date(byAdding: .day, value: -recentDays, to: Date()) ?? Date()
    let start = max(floor, UserDefaults.standard.object(forKey: sentKey) as? Date ?? floor)
    let askedAt = Date()
    let predicate = HKQuery.predicateForSamples(withStart: start, end: nil, options: [])
    let newestFirst = NSSortDescriptor(key: HKSampleSortIdentifierStartDate, ascending: false)
    let query = HKSampleQuery(
      sampleType: type, predicate: predicate, limit: HKObjectQueryNoLimit,
      sortDescriptors: [newestFirst]
    ) { [weak self] _, samples, _ in
      guard let self = self else { return }
      self.notePage(pass)
      var allEnqueued = true
      for s in samples ?? [] {
        if let rec = record(s), !self.enqueue(rec) { allEnqueued = false }
      }
      if allEnqueued {
        UserDefaults.standard.set(askedAt.addingTimeInterval(-3600), forKey: sentKey)
      }
      self.sendRecent(from: index + 1, pass: pass, done: done)
    }
    store.execute(query)
  }

  /// Whether `type`'s backfill has yet to finish: it never started (no
  /// anchor), or it started and has not reached a short page. An install
  /// that was mid-backfill before this flag existed reads as finished, and
  /// its backfill goes on as before.
  private func backfillPending(_ type: HKSampleType) -> Bool {
    let d = UserDefaults.standard
    if d.data(forKey: anchorKey(type.identifier)) == nil { return true }
    return d.string(forKey: backfillKey(type.identifier)) == "running"
  }

  /// Whether any general type still has history to send. The background
  /// history window asks this to decide whether to ask iOS for another.
  public func historyPending() -> Bool {
    optedIn() && generalTypes().contains { backfillPending($0.type) }
  }

  /// Whether the next backfill page may be read now (`HistoryPolicy`). A
  /// slow allowance gives each pass `slowPagesPerPass` pages.
  private func mayPageHistory() -> Bool {
    switch virtues_history_allowance() {
    case 2:
      return true
    case 1:
      passLock.lock()
      defer { passLock.unlock() }
      guard slowPagesLeft > 0 else { return false }
      slowPagesLeft -= 1
      return true
    default:
      return false
    }
  }

  private func anchorKey(_ identifier: String) -> String { "virtues.health.anchor." + identifier }
  private func backfillKey(_ identifier: String) -> String { "virtues.health.backfill." + identifier }
  private func recentSentKey(_ identifier: String) -> String { "virtues.health.recentSent." + identifier }

  /// Read `quantityTypes` from `index` on, one after another, then end the
  /// pass. A pass that was given up on stops here.
  private func collectQuantities(from index: Int, pass: Int) {
    guard isCurrent(pass) else { return }
    guard index < quantityTypes.count else { endPass(pass); return }
    collectQuantity(quantityTypes[index], pass: pass) { [weak self] in
      self?.collectQuantities(from: index + 1, pass: pass)
    }
  }

  /// Start a pass and return its number, or nil while another is under way.
  private func beginPass() -> Int? {
    passLock.lock()
    defer { passLock.unlock() }
    if passRunning && Date().timeIntervalSince(passPageAt) < passQuietLimit { return nil }
    currentPass += 1
    passRunning = true
    passPageAt = Date()
    slowPagesLeft = slowPagesPerPass
    return currentPass
  }

  private func isCurrent(_ pass: Int) -> Bool {
    passLock.lock()
    defer { passLock.unlock() }
    return passRunning && pass == currentPass
  }

  /// A page came back for `pass`. Only the current pass's pages count, so
  /// the cycle types and a pass given up on cannot keep a stuck one alive.
  private func notePage(_ pass: Int) {
    passLock.lock()
    if pass == currentPass { passPageAt = Date() }
    passLock.unlock()
  }

  private func endPass(_ pass: Int) {
    passLock.lock()
    if pass == currentPass { passRunning = false }
    passLock.unlock()
  }

  // MARK: - Collection

  private func collectQuantity(_ qt: QType, pass: Int, done: @escaping () -> Void) {
    guard let type = HKObjectType.quantityType(forIdentifier: qt.id) else { done(); return }
    runAnchored(type: type, done: done) { [weak self] samples -> Bool in
      guard let self = self else { return false }
      self.notePage(pass)
      var allEnqueued = true
      for s in samples {
        guard let rec = self.quantityRecord(s, qt) else { continue }
        if !self.enqueue(rec) { allEnqueued = false }
      }
      return allEnqueued
    }
  }

  /// The record for one quantity sample. The backfill and `sendRecent` both
  /// build it here, so a sample sent twice is the same record with the same id.
  private func quantityRecord(_ s: HKSample, _ qt: QType) -> [String: Any]? {
    guard let q = s as? HKQuantitySample else { return nil }
    let value = q.quantity.doubleValue(for: qt.unit)
    var raw = provenance(q)
    if qt.metric == "heart_rate",
      let ctx = q.metadata?[HKMetadataKeyHeartRateMotionContext] as? Int {
      raw["activity_context"] = ctx == 1 ? "resting" : (ctx == 2 ? "active" : "unknown")
    }
    return [
      "id": q.uuid.uuidString,
      "timestamp": iso.string(from: q.startDate),
      "metric_type": qt.metric,
      "value": (value * 100).rounded() / 100,
      "unit": qt.unitLabel,
      "raw_data": raw,
    ]
  }

  private func collectSleep(pass: Int, done: @escaping () -> Void) {
    guard let type = HKObjectType.categoryType(forIdentifier: .sleepAnalysis) else { done(); return }
    runAnchored(type: type, done: done) { [weak self] samples -> Bool in
      guard let self = self else { return false }
      self.notePage(pass)
      var allEnqueued = true
      for s in samples {
        guard let rec = self.sleepRecord(s) else { continue }
        if !self.enqueue(rec) { allEnqueued = false }
      }
      return allEnqueued
    }
  }

  /// The record for one sleep sample, as `quantityRecord` is for a quantity.
  private func sleepRecord(_ s: HKSample) -> [String: Any]? {
    guard let c = s as? HKCategorySample else { return nil }
    // Integer minutes — the box reads duration as i64 (a JSON float fails
    // `as_i64()`); it wants top-level `sleep_duration` + `sleep_stage`.
    let mins = Int((c.endDate.timeIntervalSince(c.startDate) / 60).rounded())
    let stage = sleepStateName(c.value)
    var raw = provenance(c)
    raw["sleep_state"] = stage
    raw["duration_minutes"] = mins
    return [
      "id": c.uuid.uuidString,
      "timestamp": iso.string(from: c.startDate),
      "metric_type": "sleep",
      "unit": "minutes",
      "sleep_duration": mins,
      "sleep_stage": stage,
      "raw_data": raw,
    ]
  }

  // MARK: - Cycle collection

  private func collectCycle() {
    for c in cycleTypes() {
      guard let type = HKObjectType.categoryType(forIdentifier: c.id) else { continue }
      runAnchored(type: type, fullHistory: true, done: {}) { [weak self] samples -> Bool in
        guard let self = self else { return false }
        var allEnqueued = true
        for s in samples {
          guard let cs = s as? HKCategorySample else { continue }
          var rec = self.daySample(cs, metric: "cycle")
          rec["kind"] = c.kind
          if let v = c.fixed ?? c.values[cs.value] {
            rec["value"] = v
          } else if !c.values.isEmpty {
            // A value this build does not know (a newer iOS case). Skipping is
            // safe for the anchor: the box would refuse it anyway.
            NSLog("[Health] unknown %@ value %d, skipped", c.kind, cs.value)
            continue
          }
          if c.kind == "flow",
            let start = cs.metadata?[HKMetadataKeyMenstrualCycleStart] as? NSNumber {
            rec["is_cycle_start"] = start.boolValue
          }
          if !self.enqueue(rec) { allEnqueued = false }
        }
        return allEnqueued
      }
    }

    for (id, name) in symptomTypes {
      guard let type = HKObjectType.categoryType(forIdentifier: id) else { continue }
      runAnchored(type: type, fullHistory: true, done: {}) { [weak self] samples -> Bool in
        guard let self = self else { return false }
        var allEnqueued = true
        for s in samples {
          guard let cs = s as? HKCategorySample,
            let value = self.symptomValue(name, cs.value)
          else { continue }
          var rec = self.daySample(cs, metric: "symptom")
          rec["symptom"] = name
          rec["value"] = value
          if !self.enqueue(rec) { allEnqueued = false }
        }
        return allEnqueued
      }
    }

    if let type = HKObjectType.quantityType(forIdentifier: .basalBodyTemperature) {
      runAnchored(type: type, fullHistory: true, done: {}) { [weak self] samples -> Bool in
        guard let self = self else { return false }
        var allEnqueued = true
        for s in samples {
          guard let q = s as? HKQuantitySample else { continue }
          var rec = self.daySample(q, metric: "cycle")
          rec["kind"] = "basal_temperature"
          rec["temperature_celsius"] = celsius(q)
          if !self.enqueue(rec) { allEnqueued = false }
        }
        return allEnqueued
      }
    }

    if #available(iOS 16.0, *),
      let type = HKObjectType.quantityType(forIdentifier: .appleSleepingWristTemperature) {
      runAnchored(type: type, fullHistory: true, done: {}) { [weak self] samples -> Bool in
        guard let self = self else { return false }
        var allEnqueued = true
        for s in samples {
          guard let q = s as? HKQuantitySample else { continue }
          // The night a reading belongs to is the day it began, counting a
          // start before noon as the night before. That is a definition, not
          // an inference: a night that starts after midnight is still last
          // night.
          let night = q.startDate.addingTimeInterval(-12 * 3600)
          var raw = self.provenance(q)
          raw["hk_type"] = type.identifier
          if !self.enqueue([
            "id": q.uuid.uuidString,
            "metric_type": "wrist_temperature",
            "temperature_celsius": celsius(q),
            "local_start_date": localDay.string(from: night),
            "timestamp": iso.string(from: q.startDate),
            "end_timestamp": iso.string(from: q.endDate),
            "raw_data": raw,
          ]) { allEnqueued = false }
        }
        return allEnqueued
      }
    }
  }

  /// A temperature to the hundredth of a degree. The °F → °C conversion
  /// otherwise leaves float noise (97.7 °F arrives as 36.50000000000006).
  private func celsius(_ q: HKQuantitySample) -> Double {
    (q.quantity.doubleValue(for: .degreeCelsius()) * 100).rounded() / 100
  }

  /// The fields every cycle and symptom record shares: the instants, and the
  /// phone's calendar days. Health logs a day as an instant at local noon, so
  /// a zero-length sample's last day is its first; a span's last day is the
  /// one just before its end.
  ///
  /// A cycle factor still running ("Ended: Not Yet") carries `distantFuture`
  /// as its end. It is sent with no end at all, which the box stores as an
  /// open interval, rather than as the year 4000.
  private func daySample(_ s: HKSample, metric: String) -> [String: Any] {
    let open = s.endDate >= Date.distantFuture.addingTimeInterval(-86_400 * 366)
    let last = s.endDate > s.startDate ? s.endDate.addingTimeInterval(-1) : s.startDate
    // Only JSON types in here: a boxed nil makes JSONSerialization raise an
    // Objective-C exception, which no `try?` catches.
    var raw = provenance(s)
    raw["hk_type"] = s.sampleType.identifier
    if let c = s as? HKCategorySample { raw["hk_value"] = c.value }
    var rec: [String: Any] = [
      "id": s.uuid.uuidString,
      "metric_type": metric,
      "local_start_date": localDay.string(from: s.startDate),
      "timestamp": iso.string(from: s.startDate),
      "raw_data": raw,
    ]
    if !open {
      rec["local_end_date"] = localDay.string(from: last)
      rec["end_timestamp"] = iso.string(from: s.endDate)
    }
    return rec
  }

  /// What wrote a sample: the app (`source_bundle`) and the hardware
  /// (`product_type` such as `Watch7,1`, `device_model` such as `Watch`).
  /// Without it a day the watch stayed on the charger reads as a day the
  /// owner barely moved. Model identifiers only, never the device's name,
  /// which is usually the owner's. Only non-nil values go in: a boxed nil
  /// makes JSONSerialization raise.
  private func provenance(_ s: HKSample) -> [String: Any] {
    var p: [String: Any] = ["source_bundle": s.sourceRevision.source.bundleIdentifier]
    if let t = s.sourceRevision.productType { p["product_type"] = t }
    if let m = s.device?.model { p["device_model"] = m }
    return p
  }

  /// Run an anchored query and page through history. Persists the anchor after
  /// each page (over-fetch after a crash is deduped at the box), so an
  /// interrupted 3-year backfill resumes instead of restarting.
  ///
  /// The anchor advances ONLY when `handle` reports that every sample in the
  /// page reached the outbox. An `HKQueryAnchor` cannot be rewound: once it
  /// moves past a sample, the only recovery is resetting it to nil and
  /// re-backfilling everything. So an anchor that advances past a failed
  /// enqueue is permanent, silent data loss — which has already happened once
  /// here (see the `sleep_refetch_v1` migration key in `start`: an earlier build
  /// sent sleep in a shape the box dropped while the anchor advanced through
  /// it, and recovery required shipping code). Paging also stops on failure —
  /// pulling more history we cannot store just widens the hole.
  ///
  /// `done` runs once, after the last page or after a page that failed. A
  /// failed type ends there and the pass goes on to the next type, so one
  /// type that cannot be stored never holds back the others.
  private func runAnchored(
    type: HKSampleType, fullHistory: Bool = false, done: @escaping () -> Void,
    handle: @escaping ([HKSample]) -> Bool
  ) {
    // A backfill page is history. It waits for HistoryPolicy, and `sendRecent`
    // covers the last two weeks and anything new meanwhile. Cycle types are
    // small, so their whole history goes at once.
    if !fullHistory && backfillPending(type) && !mayPageHistory() {
      done()
      return
    }
    let key = anchorKey(type.identifier)
    let anchor = loadAnchor(key)
    // A backfill starting from nothing is running until a short page.
    // `sendRecent` reads this to send the newest weeks first.
    if anchor == nil {
      UserDefaults.standard.set("running", forKey: backfillKey(type.identifier))
    }
    // Cycle types take the whole history: years of cycles are what make a
    // person's own pattern, and the rows are small.
    let predicate: NSPredicate? = fullHistory
      ? nil
      : HKQuery.predicateForSamples(
          withStart: Calendar.current.date(byAdding: .year, value: -backfillYears, to: Date()),
          end: nil, options: [])

    let query = HKAnchoredObjectQuery(
      type: type, predicate: predicate, anchor: anchor, limit: pageLimit
    ) { [weak self] _, samples, deleted, newAnchor, _ in
      guard let self = self else { done(); return }
      let samples = samples ?? []
      let deleted = deleted ?? []
      // Deletions ride the same anchor as samples, so they count toward
      // whether the page is durable. Without them a sample deleted in Health
      // stays on the box for good.
      let durable = handle(samples) && self.enqueueDeletions(deleted)
      guard durable else {
        NSLog("[Health] enqueue failed for %@ — anchor HELD, will retry this page",
              type.identifier)
        done()
        return
      }
      if let a = newAnchor { self.saveAnchor(key, a) }
      // A full page means there may be more history — page again.
      if samples.count + deleted.count >= self.pageLimit {
        self.runAnchored(type: type, fullHistory: fullHistory, done: done, handle: handle)
      } else {
        UserDefaults.standard.set("done", forKey: self.backfillKey(type.identifier))
        done()
      }
    }
    store.execute(query)
  }

  /// Tell the box which samples were deleted in Health. The box tombstones
  /// the row on whichever table holds it. The record's own `id` cannot be the
  /// sample's: the outbox ignores an id it has already queued, and the sample
  /// may still be in it.
  private func enqueueDeletions(_ deleted: [HKDeletedObject]) -> Bool {
    var allEnqueued = true
    for d in deleted {
      let uuid = d.uuid.uuidString
      if !enqueue([
        "id": "deleted:" + uuid,
        "metric_type": "deleted",
        "deleted_id": uuid,
        "timestamp": iso.string(from: Date()),
      ]) { allEnqueued = false }
    }
    return allEnqueued
  }

  /// Hand one record to the outbox. Returns whether it was actually taken —
  /// the caller uses this to decide if the anchor may advance past it.
  ///
  /// A serialization failure counts as NOT durable. It is our bug rather than
  /// the outbox's, but the sample is equally lost either way, and reporting it
  /// as stored is what turns a bug into missing history.
  @discardableResult
  private func enqueue(_ rec: [String: Any]) -> Bool {
    guard
      let data = try? JSONSerialization.data(withJSONObject: rec),
      let json = String(data: data, encoding: .utf8)
    else {
      NSLog("[Health] record failed to serialize — treating as not durable")
      return false
    }
    let rc = "healthkit".withCString { s in json.withCString { j in virtues_enqueue(s, j) } }
    if rc != 0 { NSLog("[Health] enqueue failed rc=%d", rc) }
    return rc == 0
  }

  // MARK: - Anchor persistence

  private func loadAnchor(_ key: String) -> HKQueryAnchor? {
    guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
    return try? NSKeyedUnarchiver.unarchivedObject(ofClass: HKQueryAnchor.self, from: data)
  }

  private func saveAnchor(_ key: String, _ anchor: HKQueryAnchor) {
    if let data = try? NSKeyedArchiver.archivedData(withRootObject: anchor, requiringSecureCoding: true) {
      UserDefaults.standard.set(data, forKey: key)
    }
  }

  private func sleepStateName(_ v: Int) -> String {
    if v == HKCategoryValueSleepAnalysis.inBed.rawValue { return "in_bed" }
    if v == HKCategoryValueSleepAnalysis.awake.rawValue { return "awake" }
    if #available(iOS 16.0, *) {
      switch v {
      case HKCategoryValueSleepAnalysis.asleepCore.rawValue: return "asleep_core"
      case HKCategoryValueSleepAnalysis.asleepDeep.rawValue: return "asleep_deep"
      case HKCategoryValueSleepAnalysis.asleepREM.rawValue: return "asleep_rem"
      case HKCategoryValueSleepAnalysis.asleepUnspecified.rawValue: return "asleep"
      default: return "unknown"
      }
    }
    if v == HKCategoryValueSleepAnalysis.asleep.rawValue { return "asleep" }
    return "unknown"
  }
}
