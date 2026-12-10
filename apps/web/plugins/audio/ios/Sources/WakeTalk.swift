import AVFoundation
import Foundation
import Speech
import Tauri

/// Talk back after "Hey Virtues": hands a wake to the page so it opens a live
/// voice session (`voice/wake.ts`, `VoiceSession.swift`).
///
/// On a wake, with talk back on:
/// 1. Apple's on-device recognizer reads the two seconds before the wake and
///    must hear "Virtues". A false wake then stays a buzz instead of a voice
///    speaking to nobody.
/// 2. The page is told over the channel it registered (`wake_listen`) and
///    claims the wake (`wake_claim`) before it asks your server for a session.
///    A page that does not claim within a second is asleep, as on a locked
///    phone, and the wake stays on the silent path: buzz, cut, upload.
/// 3. If you paused after the name, a greeting your server wrote plays while
///    the session connects. If you kept talking, there is no greeting.
/// 4. The audio from the wake on is kept and handed to the session when it
///    opens (`takePreroll`), so words said before the socket was ready reach
///    the model. Audio under a greeting played on the speaker is left out.
///
/// Nothing here leaves the phone. The recognizer runs on the device.
final class WakeTalk {
  static let shared = WakeTalk()

  private static let enabledKey = "virtues.wakeTalkBack.enabled"
  private static let greetingsVersionKey = "virtues.wakeTalkBack.greetingsVersion"
  /// How long the page has to claim a wake.
  private static let claimWindow: TimeInterval = 1.0
  /// Quiet this long after the wake means you paused for an answer.
  private static let pauseToGreet: TimeInterval = 0.4
  /// Louder than this after the wake is you talking (dBFS).
  private static let speechDb: Float = -38
  /// Audio this soon after the wake is the tap the phone plays (0.19 s) and
  /// its echo in the room, so it says nothing about whether you kept talking.
  private static let tapTail: TimeInterval = 0.4
  /// Speech has to stay above `speechDb` this long in total to count; one
  /// loud buffer is a knock or a cough.
  private static let speechFor: TimeInterval = 0.25
  /// Audio kept from the wake on, at most.
  private static let prerollSeconds: Double = 10
  /// The recognizer gets this long before it counts as a failed check.
  private static let checkTimeout: TimeInterval = 1.5
  /// On the speaker, the room's echo of a greeting is left out this long after it ends.
  private static let echoTail: CFTimeInterval = 0.3

  private let q = DispatchQueue(label: "com.virtues.waketalk", qos: .userInteractive)
  var diag: ((String) -> Void)?

  // MARK: State on `q`

  private var channel: Channel?
  private var wakeId = 0
  /// The wake being handed over, if any.
  private var active: Int?
  private var heardAt: Date?
  private var checked = false
  private var claimed = false
  /// nil until decided: true when you paused, false when you kept talking.
  private var paused: Bool?
  private var quietFrom: Date?
  private var loudFor: TimeInterval = 0
  private var lastLevelAt: Date?
  private var greeted = false
  /// The session took the audio; the wake stays active only for the pause check.
  private var opened = false
  private var greeter: AVAudioPlayer?
  private var lastGreetings: [Int] = []

  // MARK: State the tap thread reads

  private let lock = NSLock()
  private var _collecting = false
  /// Levels still go to the pause check after the session has taken the
  /// audio: it often opens before you have paused long enough to tell.
  private var _measuring = false
  private var _preroll: [AVAudioPCMBuffer] = []
  private var _prerollFrames: Double = 0
  private var _greetingEnds: CFTimeInterval = 0

  private var cachedEnabled: Bool

  private init() {
    UserDefaults.standard.register(defaults: [Self.enabledKey: true])
    cachedEnabled = UserDefaults.standard.bool(forKey: Self.enabledKey)
  }

  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  // MARK: Settings

  func isEnabled() -> Bool { cachedEnabled }

  /// Turning it on asks for speech recognition, which the check needs.
  func setEnabled(_ on: Bool) {
    cachedEnabled = on
    UserDefaults.standard.set(on, forKey: Self.enabledKey)
    if on, SFSpeechRecognizer.authorizationStatus() == .notDetermined {
      SFSpeechRecognizer.requestAuthorization { _ in }
    }
  }

  /// The page's channel for wakes. A newer page replaces an older one.
  /// Talk back is on by default, so the first page to listen asks for the
  /// speech recognition the check needs.
  func listen(_ channel: Channel) {
    q.async { self.channel = channel }
    if cachedEnabled, SFSpeechRecognizer.authorizationStatus() == .notDetermined {
      SFSpeechRecognizer.requestAuthorization { _ in }
    }
  }

  /// The version of the greetings stored on the phone, or nil.
  func greetingsVersion() -> String? {
    UserDefaults.standard.string(forKey: Self.greetingsVersionKey)
  }

  /// Replace the stored greetings with `clips` (audio files, base64).
  func setGreetings(version: String, clips: [String]) -> String? {
    let fm = FileManager.default
    let dir = Self.greetingsDir()
    try? fm.removeItem(at: dir)
    do {
      try fm.createDirectory(at: dir, withIntermediateDirectories: true)
      for (i, clip) in clips.enumerated() {
        guard let data = Data(base64Encoded: clip) else { continue }
        try data.write(to: dir.appendingPathComponent("\(i).mp3"), options: .atomic)
      }
    } catch {
      UserDefaults.standard.removeObject(forKey: Self.greetingsVersionKey)
      return "The phone couldn't store the greetings."
    }
    UserDefaults.standard.set(version, forKey: Self.greetingsVersionKey)
    q.async { self.lastGreetings = [] }
    return nil
  }

  private static func greetingsDir() -> URL {
    let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    return base.appendingPathComponent("WakeGreetings", isDirectory: true)
  }

  // MARK: The wake

  /// WakePhrase heard the name. `before` is the last two seconds of 16 kHz
  /// audio, the name included. Called on the wake queue.
  func heard(before: [Float], at now: Date) {
    guard cachedEnabled else { return }
    q.async { [self] in
      guard channel != nil, !VoiceSession.shared.isActive else { return }
      wakeId += 1
      let id = wakeId
      active = id
      heardAt = now
      checked = false
      claimed = false
      opened = false
      paused = nil
      quietFrom = nil
      loudFor = 0
      lastLevelAt = nil
      greeted = false
      locked {
        _preroll = []
        _prerollFrames = 0
        _collecting = true
        _measuring = true
      }
      // Nothing is waiting on a wake that goes nowhere for long.
      q.asyncAfter(deadline: .now() + Self.prerollSeconds) { [weak self] in self?.drop(id, why: "nothing took it") }
      check(before) { [weak self] heard in
        self?.q.async { self?.checked(id, heard: heard) }
      }
    }
  }

  /// Every buffer the recorder converted (16 kHz mono float), while a wake is
  /// being handed over. Called on the tap thread.
  func collect(_ buf: AVAudioPCMBuffer) {
    lock.lock()
    guard _collecting || _measuring, buf.frameLength > 0 else { lock.unlock(); return }
    let underGreeting = CACurrentMediaTime() < _greetingEnds + Self.echoTail && !Self.headphones()
    lock.unlock()

    let level = Self.db(buf)
    let at = Date()
    q.async { [weak self] in self?.listenForPause(level: level, at: at) }
    guard !underGreeting, locked({ _collecting }), let copy = Self.copy(buf) else { return }
    locked {
      guard _collecting else { return }
      _preroll.append(copy)
      _prerollFrames += Double(copy.frameLength)
      let cap = Self.prerollSeconds * copy.format.sampleRate
      while _prerollFrames > cap, let first = _preroll.first {
        _preroll.removeFirst()
        _prerollFrames -= Double(first.frameLength)
      }
    }
  }

  /// The page claims the wake it was told about; it is asking for a session.
  func claim(_ id: Int) {
    q.async { [self] in
      guard active == id, checked else { return }
      claimed = true
      WakePhrase.shared.handedOver()
      AudioRecorder.shared.markVoice()
      diag?("wake: the page took the wake")
      greetIfPaused()
    }
  }

  /// The session opened: the audio since the wake, to send first. Ends the hand-over.
  func takePreroll() -> [AVAudioPCMBuffer] {
    let taken: [AVAudioPCMBuffer] = locked {
      guard _collecting else { return [] }
      _collecting = false
      let out = _preroll
      _preroll = []
      _prerollFrames = 0
      return out
    }
    q.async { self.opened = true }
    return taken
  }

  /// A wake is being handed to the page; the silent path waits for the outcome.
  var handingOver: Bool { locked { _collecting } }

  /// A wake is being checked or handed over. The recorder stays writing.
  var holdsRecording: Bool { locked { _collecting || _measuring } }

  /// When the greeting stops sounding, for the session's echo gate.
  func greetingEnds() -> CFTimeInterval { locked { _greetingEnds } }

  // MARK: On `q`

  private func checked(_ id: Int, heard: Bool) {
    guard active == id else { return }
    guard heard else {
      drop(id, why: "the check did not hear \"Virtues\"")
      return
    }
    checked = true
    let event: JsonObject = ["type": "wake", "id": id]
    channel?.send(event)
    q.asyncAfter(deadline: .now() + Self.claimWindow) { [weak self] in
      guard let self, self.active == id, !self.claimed else { return }
      self.drop(id, why: "the page did not take the wake")
    }
  }

  private func listenForPause(level: Float, at: Date) {
    guard active != nil, paused == nil, let start = heardAt else { return }
    let since = at.timeIntervalSince(start)
    let step = lastLevelAt.map { at.timeIntervalSince($0) } ?? 0
    lastLevelAt = at
    guard since > Self.tapTail else { return }
    if level > Self.speechDb {
      loudFor += step
      quietFrom = nil
      if loudFor >= Self.speechFor {
        paused = false
        locked { _measuring = false }
        diag?(String(format: "wake: you kept talking (%.0f dB), so no greeting", level))
      }
      return
    }
    if quietFrom == nil { quietFrom = at }
    if let q0 = quietFrom, at.timeIntervalSince(q0) >= Self.pauseToGreet {
      paused = true
      locked { _measuring = false }
      greetIfPaused()
    }
  }

  private func greetIfPaused() {
    guard claimed, paused == true, !greeted else { return }
    greeted = true
    let dir = Self.greetingsDir()
    let files = ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? [])
      .filter { $0.hasSuffix(".mp3") }.sorted()
    guard !files.isEmpty else {
      diag?("wake: no greetings stored; the assistant greets when the session opens")
      return
    }
    // A random one, not one of the last two played.
    let fresh = files.indices.filter { !lastGreetings.contains($0) }
    let pick = (fresh.isEmpty ? Array(files.indices) : fresh).randomElement()!
    lastGreetings = Array((lastGreetings + [pick]).suffix(2))
    do {
      let player = try AVAudioPlayer(contentsOf: dir.appendingPathComponent(files[pick]))
      player.prepareToPlay()
      let ends = CACurrentMediaTime() + player.duration
      locked { _greetingEnds = ends }
      player.play()
      greeter = player
      diag?("wake: greeting played")
    } catch {
      diag?("wake: the greeting did not play: \(error.localizedDescription)")
    }
  }

  private func drop(_ id: Int, why: String) {
    guard active == id else { return }
    active = nil
    locked {
      _collecting = false
      _measuring = false
      _preroll = []
      _prerollFrames = 0
    }
    // A wake whose session opened is only being let go of here.
    if !opened { diag?("wake: no talk back (\(why))") }
  }

  // MARK: The on-device check

  private func check(_ samples: [Float], done: @escaping (Bool) -> Void) {
    guard SFSpeechRecognizer.authorizationStatus() == .authorized,
      let recognizer = SFSpeechRecognizer(locale: Locale(identifier: "en-US")),
      recognizer.isAvailable, recognizer.supportsOnDeviceRecognition,
      let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16000, channels: 1, interleaved: false),
      let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count))
    else {
      // Without the recognizer the check cannot run, and a talk back that
      // never works would be worse than an occasional false greeting.
      diag?("wake: the on-device check is unavailable; going ahead without it")
      done(true)
      return
    }
    buf.frameLength = AVAudioFrameCount(samples.count)
    samples.withUnsafeBufferPointer { buf.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }

    let request = SFSpeechAudioBufferRecognitionRequest()
    request.requiresOnDeviceRecognition = true
    request.shouldReportPartialResults = false
    request.contextualStrings = ["Virtues", "Hey Virtues"]
    request.append(buf)
    request.endAudio()

    var finished = false
    let finish: (Bool, String) -> Void = { [weak self] heard, text in
      self?.q.async {
        guard !finished else { return }
        finished = true
        self?.diag?("wake: the check heard \"\(text)\"")
        done(heard)
      }
    }
    let task = recognizer.recognitionTask(with: request) { result, error in
      if let result, result.isFinal {
        let texts = [result.bestTranscription.formattedString]
          + result.transcriptions.map { $0.formattedString }
        finish(texts.contains(where: Self.saysVirtues), result.bestTranscription.formattedString)
      } else if error != nil {
        finish(false, "")
      }
    }
    q.asyncAfter(deadline: .now() + Self.checkTimeout) {
      task.cancel()
      finish(false, "(no answer in time)")
    }
  }

  /// "Virtues" as the recognizer tends to spell it.
  static func saysVirtues(_ text: String) -> Bool {
    let t = text.lowercased()
    return ["virtu", "vertu", "virchu", "vurtu"].contains { t.contains($0) }
  }

  // MARK: Helpers

  private static func headphones() -> Bool {
    let ports: Set<AVAudioSession.Port> = [.headphones, .bluetoothA2DP, .bluetoothHFP, .bluetoothLE]
    return AVAudioSession.sharedInstance().currentRoute.outputs.contains { ports.contains($0.portType) }
  }

  private static func db(_ buf: AVAudioPCMBuffer) -> Float {
    guard let ch = buf.floatChannelData?[0], buf.frameLength > 0 else { return -160 }
    var sum: Float = 0
    for i in 0..<Int(buf.frameLength) { sum += ch[i] * ch[i] }
    let rms = sqrt(sum / Float(buf.frameLength))
    return rms > 0 ? 20 * log10(rms) : -160
  }

  private static func copy(_ buf: AVAudioPCMBuffer) -> AVAudioPCMBuffer? {
    guard let out = AVAudioPCMBuffer(pcmFormat: buf.format, frameCapacity: buf.frameLength),
      let src = buf.floatChannelData, let dst = out.floatChannelData
    else { return nil }
    out.frameLength = buf.frameLength
    for c in 0..<Int(buf.format.channelCount) {
      dst[c].update(from: src[c], count: Int(buf.frameLength))
    }
    return out
  }
}
