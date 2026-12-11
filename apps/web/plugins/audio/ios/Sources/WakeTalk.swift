import AVFoundation
import Foundation
import Speech
import Tauri
import UIKit

// The reach plugin's connection to your server (`virtues_reach_warm` in its
// lib.rs). The whole app links one static lib, so this resolves by name.
@_silgen_name("virtues_reach_warm")
private func virtues_reach_warm()

/// Talk back after "Hey Virtues": hands a wake to the page so it opens a live
/// voice session (`voice/wake.ts`, `VoiceSession.swift`).
///
/// On a wake, with talk back on:
/// 1. Apple's on-device recognizer reads the two seconds before the wake.
///    The wake is dropped only when it heard other speech: three words or
///    more, none of them sounding like the name. That is the false wake in
///    the middle of talk or a broadcast, which stays a buzz instead of a
///    voice speaking to nobody. From a locked phone lying away from you the
///    recognizer too often mishears the name alone, or hears nothing, so a
///    short or empty transcript does not overrule the wake model.
/// 2. The page is told over the channel it registered (`wake_listen`) and
///    claims the wake (`wake_claim`) before it asks your server for a session.
///    A page that does not claim within `claimWindow` is not running, and
///    the wake stays on the silent path: buzz, cut, upload.
/// 3. If you paused after the name, a greeting your server wrote plays. With
///    the app open it plays as soon as the page has claimed the wake, while
///    the session connects. With the app in the background it waits for the
///    session to open. The page is kept running there for the hand-over
///    (`PageAwake`), but a greeting with no session behind it is a voice
///    speaking to nobody, so it waits for the proof. If you kept talking,
///    there is no greeting.
/// 4. The audio from the wake on is kept and handed to the session when it
///    opens (`takePreroll`), so words said before the socket was ready reach
///    the model. Audio under a greeting played on the speaker is left out.
/// 5. A wake no session takes within `handOverSeconds` goes back to the
///    silent path, so what you said is still uploaded as a spoken request.
///    If you were led to expect a voice, by a greeting or by the app being
///    open, the close sound (`VoiceCue`) plays then.
///
/// Nothing here leaves the phone. The recognizer runs on the device.
final class WakeTalk {
  static let shared = WakeTalk()

  private static let enabledKey = "virtues.wakeTalkBack.enabled"
  private static let greetingsVersionKey = "virtues.wakeTalkBack.greetingsVersion"
  /// How long the page has to claim a wake. A running page claims within
  /// a tenth of a second. One that iOS shut down while the phone was locked
  /// is loading again, and is told about the wake when it listens (`listen`),
  /// which takes a few seconds.
  private static let claimWindow: TimeInterval = 3.0
  /// A session request to your server takes about a second. A page with
  /// less than this left before the wake is let go is not told about it.
  private static let leastToAsk: TimeInterval = 1.2
  /// Quiet this long after the wake means you paused for an answer.
  private static let pauseToGreet: TimeInterval = 0.4
  /// Louder than this after the wake can be you talking (dBFS). The level
  /// used for one wake is `talkDb`, which is under this only when the name
  /// itself was about this quiet.
  private static let speechDb: Float = -38
  /// Talking after the name is within this many dB of the name itself.
  private static let belowName: Float = 12
  /// Talking is at least this many dB over the room before the wake.
  private static let overRoom: Float = 6
  /// Audio this soon after the wake is the tap the phone plays (0.19 s) and
  /// its echo in the room, so it says nothing about whether you kept talking.
  private static let tapTail: TimeInterval = 0.4
  /// Speech has to stay above `speechDb` this long in total to count; one
  /// loud buffer is a knock or a cough.
  private static let speechFor: TimeInterval = 0.25
  /// A session has this long to open after the wake. The page is told how
  /// much of it is left (`tell`) and gives up on its own request by then
  /// (`voice/wake.ts`), so a session never opens on a wake that was let go
  /// of here.
  private static let handOverSeconds: Double = 6
  /// The recognizer gets this long. With no answer by then the wake goes ahead.
  private static let checkTimeout: TimeInterval = 1.5
  /// On the speaker, the microphone stays shut this long after a greeting's
  /// sound ends. It covers the speaker's output delay and the room's echo of
  /// the last word. A person answering a question starts about this soon, so
  /// a longer wait cuts off the start of a quick answer.
  private static let greetingTail: CFTimeInterval = 0.2
  /// A greeting's sound has ended at its last sample louder than this
  /// (-40 dBFS). A rendered line ends in a few tenths of a second of silence.
  private static let soundFloor: Float = 0.01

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
  /// Louder than this after this wake is you talking. A fixed level reads a
  /// room with sound in it as talking, and then no greeting ever plays there.
  private var talkDb: Float = WakeTalk.speechDb
  private var lastLevelAt: Date?
  private var greeted = false
  /// The session took the audio; the wake stays active only for the pause check.
  private var opened = false
  /// The app was in the background when the wake came.
  private var wokeInBackground = false
  private var greeter: AVAudioPlayer?
  private var lastGreetings: [Int] = []
  /// Where each stored greeting's sound ends, in seconds, by file name.
  private var soundEnds: [String: TimeInterval] = [:]

  // MARK: State the tap thread reads

  private let lock = NSLock()
  private var _inBackground = false
  private var _collecting = false
  /// The spoken request waits for the outcome: a session, or the silent path.
  private var _holding = false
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
    let nc = NotificationCenter.default
    nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil) { [weak self] _ in
      self?.setInBackground(true)
    }
    nc.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: nil) { [weak self] _ in
      self?.setInBackground(false)
    }
    // The app can be started in the background, with no notification to say so.
    DispatchQueue.main.async { [weak self] in
      self?.setInBackground(UIApplication.shared.applicationState == .background)
    }
  }

  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  private func setInBackground(_ on: Bool) {
    locked { _inBackground = on }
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

  /// The page's channel for wakes. A newer page replaces an older one, and
  /// is told about a wake the older one never claimed: iOS shuts the page
  /// down on a phone locked for a long time, and the wake is what brings it
  /// back. Talk back is on by default, so the first page to listen asks for
  /// the speech recognition the check needs.
  func listen(_ channel: Channel) {
    q.async { [self] in
      self.channel = channel
      if let id = active, checked, !claimed, tell(id) {
        diag?("wake: the page came back and was told about the wake")
      }
    }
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
    q.async {
      self.lastGreetings = []
      self.soundEnds = [:]
    }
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
      // A second wake while the first is being handed over is the same
      // request said again. Starting over would drop the audio kept so far.
      guard channel != nil, active == nil, !VoiceSession.shared.isActive else { return }
      // In the background the connection to your server is down between
      // uploads. It is dialed now, so it is up when the page asks for a session.
      virtues_reach_warm()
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
      talkDb = Self.talkLevel(after: before)
      wokeInBackground = locked {
        _preroll = []
        _prerollFrames = 0
        _collecting = true
        _measuring = true
        _holding = true
        return _inBackground
      }
      // Nothing is waiting on a wake that goes nowhere for long.
      q.asyncAfter(deadline: .now() + Self.handOverSeconds) { [weak self] in self?.drop(id, why: "nothing took it") }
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
    let underGreeting = CACurrentMediaTime() < _greetingEnds + Self.greetingTail && !Self.headphones()
    lock.unlock()

    let level = Self.db(buf)
    let at = Date()
    q.async { [weak self] in self?.listenForPause(level: level, at: at) }
    guard !underGreeting, locked({ _collecting }), let copy = Self.copy(buf) else { return }
    locked {
      guard _collecting else { return }
      _preroll.append(copy)
      _prerollFrames += Double(copy.frameLength)
      let cap = Self.handOverSeconds * copy.format.sampleRate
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
      diag?("wake: the page took the wake")
      greetIfPaused()
    }
  }

  /// A session opened: the audio since the wake, to send first. For a wake
  /// the page claimed, the request is a voice session from here on, so it is
  /// not cut and uploaded as a spoken request.
  func takePreroll() -> [AVAudioPCMBuffer] {
    let taken: [AVAudioPCMBuffer] = locked {
      guard _collecting else { return [] }
      _collecting = false
      let out = _preroll
      _preroll = []
      _prerollFrames = 0
      return out
    }
    q.async { [self] in
      guard active != nil, claimed, !opened else { return }
      opened = true
      WakePhrase.shared.handedOver()
      diag?("wake: the session opened")
      greetIfPaused()
    }
    return taken
  }

  /// The session has been open for a moment and your server has heard
  /// nobody, so the greeting plays even though you seemed to keep talking.
  func nobodySpoke() {
    q.async { [self] in
      guard active != nil, claimed, opened, !greeted else { return }
      paused = true
      locked { _measuring = false }
      diag?("wake: nobody spoke after the wake, so the greeting plays now")
      greetIfPaused()
    }
  }

  /// A wake is waiting for a session; the silent path waits for the outcome.
  var handingOver: Bool { locked { _holding } }

  /// A wake is being checked or handed over. The recorder stays writing.
  var holdsRecording: Bool { locked { _collecting || _measuring } }

  /// When the microphone opens again after a greeting on the speaker, for
  /// the session's echo gate.
  func greetingGateEnds() -> CFTimeInterval { locked { _greetingEnds } + Self.greetingTail }

  /// The page could not start a session for the wake it claimed. The
  /// greeting said the assistant was listening, so the close sound says it
  /// is not. Does nothing once a session has opened, which ends with its
  /// own close sound.
  func gaveUp() {
    q.async { [self] in
      guard let id = active, claimed, !opened else { return }
      drop(id, why: "the page could not start a session")
    }
  }

  // MARK: On `q`

  private func checked(_ id: Int, heard: Bool) {
    guard active == id else { return }
    guard heard else {
      drop(id, why: "the check heard other speech")
      return
    }
    checked = true
    // The page has a request to your server to make, in the background too.
    PageAwake.hold("wake")
    tell(id)
    q.asyncAfter(deadline: .now() + Self.claimWindow) { [weak self] in
      guard let self, self.active == id, !self.claimed else { return }
      self.drop(id, why: "the page did not take the wake")
    }
  }

  /// Tell the page about the wake, with how long it has to get a session
  /// (`ms`): the time left before the wake is let go, less half a second for
  /// the page to hand the session over. False when too little is left.
  @discardableResult
  private func tell(_ id: Int) -> Bool {
    guard let channel, let heardAt else { return false }
    let left = Self.handOverSeconds - Date().timeIntervalSince(heardAt) - 0.5
    guard left >= Self.leastToAsk else { return false }
    let event: JsonObject = ["type": "wake", "id": id, "ms": Int(left * 1000)]
    channel.send(event)
    return true
  }

  private func listenForPause(level: Float, at: Date) {
    guard active != nil, paused == nil, let start = heardAt else { return }
    let since = at.timeIntervalSince(start)
    let step = lastLevelAt.map { at.timeIntervalSince($0) } ?? 0
    lastLevelAt = at
    guard since > Self.tapTail else { return }
    if level > talkDb {
      loudFor += step
      quietFrom = nil
      if loudFor >= Self.speechFor {
        paused = false
        locked { _measuring = false }
        diag?(String(format: "wake: you kept talking (%.0f dB, over %.0f dB), so no greeting", level, talkDb))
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
    guard claimed, paused == true, !greeted, opened || !wokeInBackground else { return }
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
      let url = dir.appendingPathComponent(files[pick])
      let player = try AVAudioPlayer(contentsOf: url)
      player.prepareToPlay()
      // The gate follows the sound, not the file: the silence a clip ends in
      // would keep the microphone shut while you answer.
      let sound = soundEnds[files[pick]] ?? Self.soundEnd(of: url) ?? player.duration
      soundEnds[files[pick]] = sound
      let ends = CACurrentMediaTime() + min(sound, player.duration)
      locked { _greetingEnds = ends }
      let moved = VoiceCue.toSpeaker()
      var played = player.play()
      if !played {
        // A session iOS has set aside refuses to play; ask for it back once.
        try? AVAudioSession.sharedInstance().setActive(true)
        played = player.play()
      }
      greeter = player
      diag?(
        "wake: greeting \(played ? "played" : "refused by the audio session") (\(VoiceCue.outputNote())"
          + (moved ? ", moved off the earpiece)" : ")"))
    } catch {
      diag?("wake: the greeting did not play: \(error.localizedDescription)")
    }
  }

  private func drop(_ id: Int, why: String) {
    guard active == id else { return }
    active = nil
    // A session that opened holds the page itself.
    PageAwake.release("wake")
    locked {
      _collecting = false
      _measuring = false
      _holding = false
      _preroll = []
      _prerollFrames = 0
    }
    // A wake whose session opened is only being let go of here.
    guard !opened else { return }
    diag?("wake: no talk back (\(why))")
    // You were led to expect a voice, and none is coming.
    if greeted || (claimed && !wokeInBackground) { VoiceCue.playClose() }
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
        self?.diag?("wake: the check heard \(text)")
        done(heard)
      }
    }
    let task = recognizer.recognitionTask(with: request) { result, error in
      if let result, result.isFinal {
        let best = result.bestTranscription.formattedString
        let texts = [best] + result.transcriptions.map { $0.formattedString }
        if texts.contains(where: Self.saysVirtues) {
          finish(true, "\"\(best)\"")
        } else if texts.contains(where: Self.endsLikeVirtues) {
          finish(true, "\"\(best)\", close enough to \"Virtues\"")
        } else if Self.words(in: best).count < Self.otherSpeechWords {
          finish(true, "\"\(best)\", too short to be other speech")
        } else {
          finish(false, "\"\(best)\"")
        }
      } else if error != nil {
        // The recognizer found no words, which is what it does with a quiet
        // voice as well as with noise.
        finish(true, "no words")
      }
    }
    q.asyncAfter(deadline: .now() + Self.checkTimeout) {
      task.cancel()
      finish(true, "no answer in time")
    }
  }

  /// A transcript of this many words or more, with nothing in it like the
  /// name, is other speech. Two seconds of talk is four words or more, and
  /// the name misheard is one or two.
  private static let otherSpeechWords = 3

  static func words(in text: String) -> [String] {
    text.lowercased().split { !$0.isLetter }.map(String.init)
  }

  /// "Virtues" as the recognizer tends to spell it.
  static func saysVirtues(_ text: String) -> Bool {
    let t = text.lowercased()
    return ["virtu", "vertu", "virchu", "vurtu"].contains { t.contains($0) }
  }

  /// Whether the text ends in something that sounds like "Virtues".
  ///
  /// The recognizer gets a second of audio holding a rare word. From a
  /// phone lying on a desk it often writes a common word with the same
  /// consonants in its place, or one that matches only the end of the name.
  /// The wake model has already matched the sound, so the check only has to
  /// tell a near miss from different speech. The last word, and the last two
  /// words run together, are reduced to their consonant sounds. One passes
  /// when it differs from the sounds of "virtues" by one, or when it is the
  /// last two or three of them.
  static func endsLikeVirtues(_ text: String) -> Bool {
    let words = words(in: text)
    guard let last = words.last else { return false }
    var ends = [last]
    if words.count > 1 { ends.append(words[words.count - 2] + last) }
    let target = sounds(of: "virtues")
    return ends.contains {
      let heard = sounds(of: $0)
      return distance(heard, target) <= 1 || (heard.count >= 2 && target.suffix(heard.count) == heard[...])
    }
  }

  /// The consonant sounds of a word, one letter a sound: F for f and v, T
  /// for t, d, j and ch, S for s, z and a soft c, and so on. Vowels, h, w
  /// and y are left out, and a repeated sound is written once.
  static func sounds(of word: String) -> [Character] {
    let letters = Array(word)
    var out: [Character] = []
    var i = 0
    while i < letters.count {
      let c = letters[i]
      let next: Character? = i + 1 < letters.count ? letters[i + 1] : nil
      var sound: [Character] = []
      switch c {
      case "c":
        if next == "h" {
          sound = ["T"]
          i += 1
        } else if let next, "eiy".contains(next) {
          sound = ["S"]
        } else {
          sound = ["K"]
        }
      case "p":
        if next == "h" {
          sound = ["F"]
          i += 1
        } else {
          sound = ["P"]
        }
      case "f", "v": sound = ["F"]
      case "d":
        // "dg" is the j sound, as in "bridge".
        sound = ["T"]
        if next == "g" { i += 1 }
      case "t", "j": sound = ["T"]
      case "s", "z": sound = ["S"]
      case "x": sound = ["K", "S"]
      case "b": sound = ["P"]
      case "k", "q", "g": sound = ["K"]
      case "m", "n": sound = ["N"]
      case "l": sound = ["L"]
      case "r": sound = ["R"]
      default: break
      }
      for s in sound where out.last != s { out.append(s) }
      i += 1
    }
    return out
  }

  /// How many sounds must be added, removed or changed to turn `a` into `b`.
  static func distance(_ a: [Character], _ b: [Character]) -> Int {
    var row = Array(0...b.count)
    for (i, x) in a.enumerated() {
      var above = row[0]
      row[0] = i + 1
      for (j, y) in b.enumerated() {
        let next = min(row[j] + 1, row[j + 1] + 1, above + (x == y ? 0 : 1))
        above = row[j + 1]
        row[j + 1] = next
      }
    }
    return row[b.count]
  }

  // MARK: Helpers

  private static func headphones() -> Bool {
    let ports: Set<AVAudioSession.Port> = [.headphones, .bluetoothA2DP, .bluetoothHFP, .bluetoothLE]
    return AVAudioSession.sharedInstance().currentRoute.outputs.contains { ports.contains($0.portType) }
  }

  /// The time in a clip after which nothing is louder than `soundFloor`, or
  /// nil when the file cannot be read.
  private static func soundEnd(of url: URL) -> TimeInterval? {
    guard let file = try? AVAudioFile(forReading: url) else { return nil }
    let format = file.processingFormat
    // A greeting is a second or so. A file far longer is not read whole.
    guard format.sampleRate > 0, file.length > 0, Double(file.length) < format.sampleRate * 30,
      let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(file.length)),
      (try? file.read(into: buf)) != nil, let ch = buf.floatChannelData, buf.frameLength > 0
    else { return nil }
    var last = -1
    for c in 0..<Int(format.channelCount) {
      var i = Int(buf.frameLength) - 1
      while i > last, abs(ch[c][i]) < soundFloor { i -= 1 }
      last = max(last, i)
    }
    return last < 0 ? nil : Double(last + 1) / format.sampleRate
  }

  /// The level that counts as talking after a wake, from the two seconds
  /// before it (16 kHz). The loudest 0.3 s of the last 1.2 s is the name, and
  /// the quietest 0.3 s of the whole is the room. Talking is near the name
  /// and clear of the room, and the name at its own level always counts.
  static func talkLevel(after before: [Float]) -> Float {
    let window = 4800
    let hop = 1600
    guard before.count >= window else { return speechDb }
    var name: Float = -160
    var room: Float = 0
    let nameFrom = max(0, before.count - 19200)
    var start = 0
    while start + window <= before.count {
      var sum: Float = 0
      for i in start..<(start + window) { sum += before[i] * before[i] }
      let rms = (sum / Float(window)).squareRoot()
      let level: Float = rms > 0 ? 20 * log10(rms) : -160
      room = min(room, level)
      if start >= nameFrom { name = max(name, level) }
      start += hop
    }
    return min(max(speechDb, name - belowName, room + overRoom), name - 3)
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
