import AudioToolbox
import AVFoundation
import CoreHaptics
import CoreML
import Foundation

/// Listens for "Hey Virtues" in the audio the recorder is already taking.
///
/// The recorder hands every converted buffer (16 kHz mono float) to `feed`.
/// Three Core ML models run once per 80 ms: a mel spectrogram, a speech
/// embedding and the phrase classifier (openWakeWord's chain). When the
/// phrase is heard, the phone taps and buzzes at once, then waits for the
/// request to end and asks the recorder to cut the recording and upload it,
/// so the request reaches the server in seconds instead of at the next
/// five-minute cut. With talk back on, `WakeTalk` also hands the wake to a
/// live voice session.
///
/// Nothing here leaves the phone. Muted audio never reaches `feed`.
final class WakePhrase {
  static let shared = WakePhrase()

  private static let enabledKey = "virtues.wakePhrase.enabled"
  private static let chunk = 1280  // 80 ms at 16 kHz
  private static let rawLen = 1760
  /// The first 16 chunks fill the buffers with real audio; scores before that
  /// are not meaningful.
  private static let warmup = 16
  /// A wake needs the score at or above this for `hold` chunks in a row.
  /// Holding for 4 chunks (320 ms) cut false wakes on 11 hours of ordinary
  /// audio about threefold against 2 chunks, for a few points of recall. The
  /// bundled model scores high on most speech near the phrase, so 0.99 is what
  /// brings its false wakes down to about one every two hours of talk.
  private static let threshold: Float = 0.99
  private static let hold = 4
  private static let debounce: TimeInterval = 2
  /// The request ends after this much quiet, at least `minRequest` after the
  /// wake, and never later than `maxRequest`.
  private static let quietDb: Float = -42
  private static let quietToEnd: TimeInterval = 1.2
  private static let minRequest: TimeInterval = 1.5
  private static let maxRequest: TimeInterval = 15

  private let q = DispatchQueue(label: "com.virtues.wake", qos: .userInteractive)

  /// Called on the wake queue when a request has ended. The recorder cuts
  /// the recording and uploads it.
  var onRequestEnded: (() -> Void)?
  var diag: ((String) -> Void)?

  private var models: (mel: MLModel, emb: MLModel, clf: MLModel)?
  private var loadFailed = false
  private var rawArr: MLMultiArray?
  private var melArr: MLMultiArray?
  private var featArr: MLMultiArray?

  private var pending: [Float] = []
  /// The last two seconds, for talk back's on-device check (`WakeTalk`).
  private var history: [Float] = []
  private static let historyLen = 32000
  private var raw = [Float](repeating: 0, count: rawLen)
  private var melBuf = [Float](repeating: 1, count: 76 * 32)
  private var feat = [Float](repeating: 0, count: 16 * 96)
  private var chunksSeen = 0
  private var above = 0
  private var lastWake: Date?
  private var requestStart: Date?
  private var quietSince: Date?
  /// Mirrored off the wake queue so the tap thread can read it.
  private let openLock = NSLock()
  private var _requestOpen = false

  private var tapSound: SystemSoundID = 0
  private var haptics: CHHapticEngine?
  private var buzz: CHHapticPatternPlayer?

  private var cachedEnabled: Bool

  private init() {
    UserDefaults.standard.register(defaults: [Self.enabledKey: true])
    cachedEnabled = UserDefaults.standard.bool(forKey: Self.enabledKey)
  }

  func isEnabled() -> Bool { cachedEnabled }

  /// A spoken request is open. The recorder will not rest while this is set.
  var requestOpen: Bool {
    openLock.lock()
    defer { openLock.unlock() }
    return _requestOpen
  }

  private func setRequestOpen(_ on: Bool) {
    openLock.lock()
    _requestOpen = on
    openLock.unlock()
  }

  func setEnabled(_ on: Bool) {
    cachedEnabled = on
    UserDefaults.standard.set(on, forKey: Self.enabledKey)
    q.async { [weak self] in self?.reset() }
  }

  /// One converted buffer from the recorder's tap. Copies the samples and
  /// returns at once; the models run on the wake queue.
  func feed(_ buf: AVAudioPCMBuffer) {
    guard cachedEnabled, !loadFailed, let ch = buf.floatChannelData?[0] else { return }
    let samples = Array(UnsafeBufferPointer(start: ch, count: Int(buf.frameLength)))
    WakeTalk.shared.collect(buf)
    q.async { [weak self] in self?.consume(samples) }
  }

  /// Talk back took the wake: the request is a voice session now, so it is
  /// not cut and uploaded as a spoken request.
  func handedOver() {
    q.async { [weak self] in
      self?.requestStart = nil
      self?.quietSince = nil
      self?.setRequestOpen(false)
    }
  }

  /// The recorder stopped or muted: the next audio starts a fresh stream.
  func streamBroke() {
    q.async { [weak self] in self?.reset() }
  }

  private func reset() {
    setRequestOpen(false)
    pending.removeAll()
    history.removeAll()
    raw = [Float](repeating: 0, count: Self.rawLen)
    melBuf = [Float](repeating: 1, count: 76 * 32)
    feat = [Float](repeating: 0, count: 16 * 96)
    chunksSeen = 0
    above = 0
    if requestStart != nil {
      requestStart = nil
      quietSince = nil
      onRequestEnded?()
    }
  }

  // MARK: - Detection

  private func consume(_ samples: [Float]) {
    guard cachedEnabled else { return }
    if models == nil && !load() { return }
    pending.append(contentsOf: samples)
    history.append(contentsOf: samples)
    if history.count > Self.historyLen { history.removeFirst(history.count - Self.historyLen) }
    while pending.count >= Self.chunk {
      let c = Array(pending[0..<Self.chunk])
      pending.removeFirst(Self.chunk)
      step(c)
    }
  }

  private func step(_ c: [Float]) {
    let now = Date()
    if requestStart != nil { trackRequest(c, now: now) }
    // The models were trained on int16-scale samples.
    let score: Float
    do { score = try push(c.map { $0 * 32768 }) } catch {
      diag?("wake: model run failed: \(error.localizedDescription)")
      return
    }
    chunksSeen += 1
    guard chunksSeen > Self.warmup else { return }
    above = score >= Self.threshold ? above + 1 : 0
    guard above >= Self.hold else { return }
    if let w = lastWake, now.timeIntervalSince(w) < Self.debounce { return }
    lastWake = now
    above = 0
    wake(score: score, at: now)
  }

  private func wake(score: Float, at now: Date) {
    // During a voice session the phrase is part of the conversation, or the
    // assistant's own voice from the speaker. A tap, a buzz and a spoken
    // request cut from the middle of it would act on words already answered.
    guard !VoiceSession.shared.isActive else {
      diag?("wake: heard the phrase during a voice session, left alone")
      return
    }
    playTap()
    playBuzz()
    diag?(String(format: "wake: heard the phrase (%.2f)", score))
    WakeTalk.shared.heard(before: history, at: now)
    // A second wake inside an open request extends it.
    requestStart = now
    quietSince = nil
    setRequestOpen(true)
  }

  private func trackRequest(_ c: [Float], now: Date) {
    guard let start = requestStart else { return }
    var sum: Float = 0
    for s in c { sum += s * s }
    let rms = sqrt(sum / Float(c.count))
    let db = rms > 0 ? 20 * log10(rms) : -160
    if db < Self.quietDb {
      if quietSince == nil { quietSince = now }
    } else {
      quietSince = nil
    }
    let long = now.timeIntervalSince(start)
    let quietLongEnough = quietSince.map { now.timeIntervalSince($0) >= Self.quietToEnd } ?? false
    // While talk back is handing the wake over, the request waits: it either
    // becomes a voice session (`handedOver`) or ends here once dropped.
    if WakeTalk.shared.handingOver, long < Self.maxRequest { return }
    if long >= Self.maxRequest || (long >= Self.minRequest && quietLongEnough) {
      requestStart = nil
      quietSince = nil
      setRequestOpen(false)
      diag?(String(format: "wake: request ended after %.1fs", long))
      onRequestEnded?()
    }
  }

  private func push(_ chunk: [Float]) throws -> Float {
    guard let m = models, let rawArr, let melArr, let featArr else { return 0 }
    raw.removeFirst(Self.chunk)
    raw.append(contentsOf: chunk)
    copy(raw, into: rawArr)
    let mel = try run(m.mel, rawArr)  // 8 x 32
    melBuf.removeFirst(mel.count)
    melBuf.append(contentsOf: mel.map { $0 / 10 + 2 })
    copy(melBuf, into: melArr)
    let e = try run(m.emb, melArr)  // 96
    feat.removeFirst(96)
    feat.append(contentsOf: e)
    copy(feat, into: featArr)
    return try run(m.clf, featArr).first ?? 0
  }

  /// The models ship in the app bundle's WakeWord folder, compiled. A build
  /// without them leaves the wake phrase off and says so once in the log.
  private func load() -> Bool {
    guard !loadFailed else { return false }
    do {
      let cfg = MLModelConfiguration()
      cfg.computeUnits = .cpuOnly
      func model(_ name: String) throws -> MLModel {
        guard let dir = Bundle.main.url(forResource: "WakeWord", withExtension: nil) else {
          throw NSError(domain: "WakePhrase", code: 1,
                        userInfo: [NSLocalizedDescriptionKey: "the WakeWord folder is missing from the app"])
        }
        return try MLModel(contentsOf: dir.appendingPathComponent("\(name).mlmodelc"), configuration: cfg)
      }
      models = (try model("Melspectrogram"), try model("Embedding"), try model("HeyVirtues"))
      rawArr = try MLMultiArray(shape: [1, NSNumber(value: Self.rawLen)], dataType: .float32)
      melArr = try MLMultiArray(shape: [1, 76, 32, 1], dataType: .float32)
      featArr = try MLMultiArray(shape: [1, 16, 96], dataType: .float32)
      prepareFeedback()
      diag?("wake: listening for the phrase")
      return true
    } catch {
      loadFailed = true
      diag?("wake: models failed to load: \(error.localizedDescription)")
      return false
    }
  }

  private func copy(_ src: [Float], into arr: MLMultiArray) {
    let p = arr.dataPointer.bindMemory(to: Float.self, capacity: src.count)
    src.withUnsafeBufferPointer { p.update(from: $0.baseAddress!, count: src.count) }
  }

  private func run(_ model: MLModel, _ input: MLMultiArray) throws -> [Float] {
    let out = try model.prediction(from: MLDictionaryFeatureProvider(dictionary: ["input": input]))
    guard let arr = out.featureValue(for: "output")?.multiArrayValue else { return [] }
    let n = arr.count
    if arr.dataType == .float32 {
      let p = arr.dataPointer.bindMemory(to: Float.self, capacity: n)
      return Array(UnsafeBufferPointer(start: p, count: n))
    }
    return (0..<n).map { arr[$0].floatValue }
  }

  // MARK: - Tap and buzz

  /// The tap is cuelume's Default "tap" cue (MIT), rendered to a file. It
  /// plays as a system sound, so the ring/silent switch mutes it; the buzz
  /// still comes through.
  private func prepareFeedback() {
    if let dir = Bundle.main.url(forResource: "WakeWord", withExtension: nil) {
      let url = dir.appendingPathComponent("tap.wav")
      if AudioServicesCreateSystemSoundID(url as CFURL, &tapSound) != noErr { tapSound = 0 }
    }
    guard CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return }
    do {
      let e = try CHHapticEngine()
      e.playsHapticsOnly = true
      e.isAutoShutdownEnabled = true
      e.resetHandler = { [weak self] in try? self?.haptics?.start() }
      let event = CHHapticEvent(eventType: .hapticContinuous, parameters: [
        CHHapticEventParameter(parameterID: .hapticIntensity, value: 0.9),
        CHHapticEventParameter(parameterID: .hapticSharpness, value: 0.45),
      ], relativeTime: 0, duration: 0.15)
      buzz = try e.makePlayer(with: CHHapticPattern(events: [event], parameters: []))
      haptics = e
    } catch {
      haptics = nil
    }
  }

  private func playTap() {
    if tapSound != 0 { AudioServicesPlaySystemSound(tapSound) }
  }

  private func playBuzz() {
    do {
      guard let e = haptics, let p = buzz else { throw NSError(domain: "WakePhrase", code: 2) }
      try e.start()
      try p.start(atTime: CHHapticTimeImmediate)
    } catch {
      // Core Haptics can refuse in the background; three short pops are close.
      AudioServicesPlaySystemSound(1520)
      q.asyncAfter(deadline: .now() + 0.07) { AudioServicesPlaySystemSound(1520) }
      q.asyncAfter(deadline: .now() + 0.14) { AudioServicesPlaySystemSound(1520) }
    }
  }
}
