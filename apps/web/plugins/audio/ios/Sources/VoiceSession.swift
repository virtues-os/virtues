import AVFoundation
import Foundation
import Tauri

/// A live voice conversation: the phone's half of the voice transport
/// (`apps/web/src/lib/voice/transport.ts`).
///
/// The page fetches the session from your server and hands it to `open`. This
/// class opens the gateway's realtime WebSocket with the session's token,
/// sends the session's instructions, voice and tools, streams the microphone,
/// plays the model's voice, and reports what happens to the page over the
/// Channel the page passed in. It never talks to your server: the page runs
/// the tool calls and answers them through `toolResult`.
///
/// The microphone is shared with the always-on recorder (`AudioRecorder`).
/// While the recorder is armed, this reads the buffers its input tap already
/// receives (the "voice" tap sink) and plays through an engine that has only
/// the speaker (`speakerEngine`), on the same audio session. The speaker
/// engine starts when the assistant first speaks (`play`) and stops when the
/// session ends. While the recorder is not armed, this runs a small engine of
/// its own with the microphone and the speaker for as long as the session
/// lasts, as dictation does.
///
/// A session never changes the recorder's engine. Playback on it meant
/// rewiring the engine that records when the assistant first spoke and again
/// when the session ended, and each time the recorder stopped until you
/// opened the app, it stopped right after one of those changes.
///
/// Every session ends with the close sound (`VoiceCue`), a failed start
/// included.
///
/// Echo cancellation (`setVoiceProcessingEnabled`) is not used: it takes
/// AirPods off the route. On the speaker the microphone is not sent while
/// the assistant speaks, so you wait for it to finish. With headphones the
/// microphone stays open and you can interrupt.
///
/// Audio both ways is 16-bit little-endian mono PCM at the session's sample
/// rate, sent in 40 ms chunks. All state lives on `q`; the tap thread reads
/// only what sits behind `lock`.
final class VoiceSession: NSObject, URLSessionWebSocketDelegate {
  static let shared = VoiceSession()

  /// The page asks whether you are still there after 30 quiet seconds, ends
  /// the session 15 seconds after that, and ends it at 10 minutes
  /// (`session.ts`). These are wider backstops for a page that has gone
  /// away, such as a reload mid-session, so the microphone and the socket do
  /// not stay open with nobody listening. A tool call the page never answers
  /// does not hold the session open; a reply the page is waiting for does,
  /// up to the limit. Either ends with reason "closed": the
  /// page owns the idle and limit reasons.
  private static let idleEnd: CFTimeInterval = 60
  private static let limit: CFTimeInterval = 10 * 60 + 30
  /// How long `open` waits for the socket.
  private static let openTimeout: TimeInterval = 10
  /// On the speaker, how long the microphone stays shut after the assistant's
  /// last sound, so the room's echo of it is not sent.
  private static let echoTail: CFTimeInterval = 0.3
  /// How long a session opened by a wake may stay silent before the greeting plays.
  private static let quietBeforeGreeting: TimeInterval = 2
  /// Audio kept from before the session is ready, at most.
  private static let pendingSeconds = 10

  private let q = DispatchQueue(label: "com.virtues.voice", qos: .userInteractive)
  private lazy var urlSession = URLSession(configuration: .default, delegate: self, delegateQueue: nil)

  // MARK: State on `q`

  private var task: URLSessionWebSocketTask?
  private var channel: Channel?
  private var config: [String: Any] = [:]
  private var rate: Double = 24000
  private var chunkBytes = 24000 * 2 * 40 / 1000
  /// Resolves `open` once, with nil when the socket opened.
  private var opened: ((String?) -> Void)?
  private var ready = false
  private var ended = false
  private var pending = Data()
  private var outbox = Data()
  private var phase = ""
  private var startedAt: CFTimeInterval = 0
  private var lastActivity: CFTimeInterval = 0
  private var watchdog: DispatchSourceTimer?
  /// Tool calls the page has not answered yet. A session waiting on one is
  /// thinking, not idle.
  private var pendingTools = Set<String>()
  /// Buffers scheduled on the player and not yet played.
  private var queued = 0
  private var responseActive = false
  /// Your server has heard someone speak in this session.
  private var heardSpeech = false
  /// The page answered a tool call with "working" and holds a wait for the
  /// reply, which arrives through `tell`.
  private var awaitingReply = false
  private var currentResponse = ""
  /// A response the person talked over. Its remaining audio is dropped.
  private var interruptedResponse = ""
  private var onRecorder = false
  /// The engine the player is on while the session reads the recorder's tap.
  private var speakerEngine: AVAudioEngine?
  /// The speaker engine stopped and would not start again; logged once.
  private var speakerDownNoted = false
  /// When the stopped speaker engine was last asked to start (`restartSpeaker`).
  private var speakerRetryAt: CFTimeInterval = 0
  private var speakerObserver: NSObjectProtocol?
  private var ownEngine: AVAudioEngine?
  private var routeObserver: NSObjectProtocol?

  private var player = AVAudioPlayerNode()
  private var playFormat = AVAudioFormat(
    commonFormat: .pcmFormatFloat32, sampleRate: 24000, channels: 1, interleaved: false)!

  // MARK: State the tap thread reads

  private let lock = NSLock()
  private var _capturing = false
  private var _speaking = false
  private var _quietSince: CFTimeInterval = 0
  private var _headphones = false
  private var sendFormat = AVAudioFormat(
    commonFormat: .pcmFormatInt16, sampleRate: 24000, channels: 1, interleaved: true)!
  private var converter: AVAudioConverter?
  private var converterFrom: AVAudioFormat?

  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  /// Whether a session holds the microphone now. A wake during one is not handed over again.
  var isActive: Bool { locked { _capturing } }

  // MARK: Commands

  /// Start a session. `done` gets nil once the socket is open, or a sentence
  /// saying why it could not. Later failures arrive as an `ended` event.
  func open(session: [String: Any], channel: Channel, done: @escaping (String?) -> Void) {
    guard let token = session["token"] as? String, !token.isEmpty,
      let urlString = session["url"] as? String, let url = URL(string: urlString),
      url.scheme == "wss" || url.scheme == "ws"
    else {
      done("The voice session was incomplete. Try again.")
      return
    }
    AVAudioSession.sharedInstance().requestRecordPermission { granted in
      guard granted else {
        done("Talking needs the microphone. Turn it on for Virtues in Settings.")
        return
      }
      self.q.async { self.begin(session: session, token: token, url: url, channel: channel, done: done) }
    }
  }

  /// Answer a tool call, then ask for the response that uses it.
  func toolResult(callId: String, name: String, output: String) {
    q.async { [self] in
      guard task != nil, !ended else { return }
      pendingTools.remove(callId)
      lastActivity = CACurrentMediaTime()
      if output.contains("\"status\":\"working\"") { awaitingReply = true }
      send([
        "type": "conversation-item-create",
        "item": ["type": "function-call-output", "callId": callId, "name": name, "output": output],
      ])
      send(["type": "response-create"])
    }
  }

  /// Have the model say something it was not asked for in this turn: one
  /// response whose instructions carry the text.
  func tell(_ text: String) {
    q.async { [self] in
      guard task != nil, !ended else { return }
      lastActivity = CACurrentMediaTime()
      awaitingReply = false
      send(["type": "response-create", "options": ["instructions": text]])
    }
  }

  /// Stop the microphone and playback and close the socket. With no session
  /// open, the page gave up before it had one, which a claimed wake needs to
  /// hear about (`WakeTalk.gaveUp`).
  func close() {
    q.async { [self] in
      if task == nil, channel == nil {
        WakeTalk.shared.gaveUp()
        return
      }
      finish(reason: "closed", message: nil)
    }
  }

  // MARK: Start, on `q`

  private func begin(
    session: [String: Any], token: String, url: URL, channel: Channel, done: @escaping (String?) -> Void
  ) {
    // A second session ends the first.
    finish(reason: "closed", message: nil)
    reset()

    rate = (session["sample_rate"] as? NSNumber)?.doubleValue ?? 24000
    if rate <= 0 { rate = 24000 }
    chunkBytes = Int(rate) * 2 * 40 / 1000
    let format: [String: Any] = ["type": "audio/pcm", "rate": Int(rate)]
    var config: [String: Any] = [
      "inputAudioFormat": format,
      "outputAudioFormat": format,
      "inputAudioTranscription": [String: Any](),
      "outputAudioTranscription": [String: Any](),
      "turnDetection": ["type": "server-vad", "silenceDurationMs": 600],
      "tools": session["tools"] as? [Any] ?? [],
    ]
    if let instructions = session["instructions"] as? String { config["instructions"] = instructions }
    if let voice = session["voice"] as? String, !voice.isEmpty { config["voice"] = voice }
    self.config = config
    self.channel = channel
    self.opened = done
    // The page answers the assistant's requests for the whole session, and
    // you may lock the phone part way through.
    PageAwake.hold("session")
    startedAt = CACurrentMediaTime()
    lastActivity = startedAt
    // From the start, so a socket that opens but never configures the
    // session still ends.
    startWatchdog()
    setPhase("connecting")

    if let failure = startAudio() {
      resolveOpen(failure)
      finish(reason: "error", message: failure, emit: false)
      return
    }

    let t = urlSession.webSocketTask(with: url, protocols: ["ai-gateway-realtime.v1", "ai-gateway-auth.\(token)"])
    task = t
    t.resume()
    receive(t)
    q.asyncAfter(deadline: .now() + Self.openTimeout) { [weak self, weak t] in
      guard let self, let t, self.task === t, self.opened != nil else { return }
      let sentence = "Couldn't reach the voice service. Try again in a moment."
      self.resolveOpen(sentence)
      self.finish(reason: "error", message: sentence, emit: false)
    }
  }

  private func reset() {
    ended = false
    ready = false
    heardSpeech = false
    pending = Data()
    outbox = Data()
    phase = ""
    pendingTools = []
    queued = 0
    responseActive = false
    awaitingReply = false
    currentResponse = ""
    interruptedResponse = ""
  }

  private func resolveOpen(_ failure: String?) {
    guard let opened else { return }
    self.opened = nil
    opened(failure)
  }

  // MARK: Audio, on `q`

  /// Start capture and playback: the recorder's tap and, from the first
  /// sound, the speaker engine when the recorder is armed; an engine of our
  /// own with both when it is not. Nil, or a sentence for the page.
  private func startAudio() -> String? {
    playFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1, interleaved: false)!
    let send = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: rate, channels: 1, interleaved: true)!
    // A fresh node each session: a node detached from one engine is not
    // reused on another.
    player = AVAudioPlayerNode()
    locked {
      sendFormat = send
      converter = nil
      converterFrom = nil
      _speaking = false
      _quietSince = 0
      _headphones = Self.headphonesRoute()
      _capturing = true
    }
    // The recording this session falls in says a voice session ran in it.
    AudioRecorder.shared.markVoice()
    routeObserver = NotificationCenter.default.addObserver(
      forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil
    ) { [weak self] _ in
      guard let self else { return }
      let on = Self.headphonesRoute()
      self.locked { self._headphones = on }
    }

    // A session a wake started sends what you said since the wake first
    // (`WakeTalk`); it waits in `pending` until the session is configured.
    // WakeTalk already left out the audio under its greeting. The tap's
    // buffers reach `pending` from blocks that queue behind this one, so
    // they follow it.
    sendPreroll(WakeTalk.shared.takePreroll(), as: send)

    if AudioRecorder.shared.recording {
      // The recorder's tap is already running, so the microphone is read
      // from here on with no gap. The speaker engine starts when there is
      // something to play (`play`).
      AudioRecorder.shared.setTapSink("voice") { [weak self] buffer in self?.feed(buffer) }
      onRecorder = true
      return nil
    }
    return startOwnEngine()
  }

  /// Queue the audio kept since a wake, converted with a converter of its
  /// own: the tap's buffers arrive in another format on another thread.
  private func sendPreroll(_ buffers: [AVAudioPCMBuffer], as target: AVAudioFormat) {
    guard let first = buffers.first, let conv = AVAudioConverter(from: first.format, to: target) else { return }
    for buffer in buffers where buffer.format == first.format {
      if let data = Self.pcm(buffer, with: conv, to: target) { pending.append(data) }
    }
    let cap = Int(rate) * 2 * Self.pendingSeconds
    if pending.count > cap { pending.removeFirst(pending.count - cap) }
  }

  private func startOwnEngine() -> String? {
    let session = AVAudioSession.sharedInstance()
    do {
      // The recorder's category, so a recorder armed later finds the session
      // as it expects it, and other apps' audio keeps playing.
      try session.setCategory(.playAndRecord, mode: .default, options: [.mixWithOthers, .allowBluetoothA2DP])
      try session.setActive(true)
    } catch {
      return "Talking couldn't use the microphone. Try again in a moment."
    }
    // `.playAndRecord` plays through the quiet earpiece by default. Use the
    // speaker unless headphones or another output are connected.
    let outs = session.currentRoute.outputs.map { $0.portType }
    let external = outs.contains { $0 != .builtInReceiver && $0 != .builtInSpeaker }
    try? session.overrideOutputAudioPort(external ? .none : .speaker)

    let engine = AVAudioEngine()
    let input = engine.inputNode
    let format = input.inputFormat(forBus: 0)
    // A call can hold the microphone and leave the input at 0 Hz; installing
    // a tap with that format raises an exception Swift cannot catch.
    guard format.sampleRate > 0, format.channelCount > 0 else {
      return "Talking can't use the microphone during a call."
    }
    input.installTap(onBus: 0, bufferSize: 2048, format: format) { [weak self] buffer, _ in
      self?.feed(buffer)
    }
    engine.attach(player)
    engine.connect(player, to: engine.mainMixerNode, format: playFormat)
    engine.prepare()
    do {
      try engine.start()
    } catch {
      input.removeTap(onBus: 0)
      return "Talking couldn't use the microphone. Try again in a moment."
    }
    ownEngine = engine
    return nil
  }

  /// Start the engine that plays the assistant beside the recorder: the
  /// player wired to the speaker, and no microphone, since the input node is
  /// never read. It joins the audio session the recorder keeps active, so it
  /// starts in the background as well. Nil, or a sentence for the page.
  private func startSpeakerEngine() -> String? {
    let engine = AVAudioEngine()
    engine.attach(player)
    // Reading `mainMixerNode` wires the mixer to the speaker.
    engine.connect(player, to: engine.mainMixerNode, format: playFormat)
    engine.prepare()
    do {
      try engine.start()
    } catch {
      engine.detach(player)
      WakeTalk.shared.diag?("voice: the speaker engine would not start: \(error.localizedDescription)")
      return "Talking couldn't use the speaker. Try again in a moment."
    }
    speakerEngine = engine
    speakerDownNoted = false
    speakerRetryAt = 0
    // A route change, such as headphones coming or going or the recorder
    // moving output between the earpiece and the speaker, stops the engine.
    // It starts again at once, so the audio already queued still plays: the
    // next sound may never come, once the assistant has finished a reply.
    speakerObserver = NotificationCenter.default.addObserver(
      forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil
    ) { [weak self, weak engine] _ in
      guard let self, let engine else { return }
      self.q.async { self.speakerStopped(engine) }
    }
    WakeTalk.shared.diag?("voice: speaker engine started")
    return nil
  }

  /// The speaker engine stopped for a configuration change.
  private func speakerStopped(_ engine: AVAudioEngine) {
    guard engine === speakerEngine, !engine.isRunning else { return }
    if restartSpeaker(engine, now: true), queued > 0, !player.isPlaying { player.play() }
  }

  /// Start the stopped speaker engine again, at most once a second unless
  /// `now`, so a route that refuses does not cost an attempt per sound. When
  /// it will not start, the audio queued on it is dropped, since while any is
  /// queued the session counts as speaking, and on the speaker it sends no
  /// microphone audio. True when it runs.
  private func restartSpeaker(_ engine: AVAudioEngine, now: Bool = false) -> Bool {
    guard engine === speakerEngine else { return false }
    let t = CACurrentMediaTime()
    guard now || t - speakerRetryAt >= 1 else { return false }
    speakerRetryAt = t
    do {
      try engine.start()
      return true
    } catch {
      if !speakerDownNoted {
        speakerDownNoted = true
        WakeTalk.shared.diag?("voice: the speaker engine stopped and would not start again: \(error.localizedDescription)")
      }
      // A player on a stopped engine may never call back for its buffers,
      // so the count is cleared here and their late callbacks find it zero.
      if queued > 0 {
        player.stop()
        queued = 0
        drained()
      }
      return false
    }
  }

  /// `closing` is how long the close sound plays: an audio session this
  /// class activated stays active that long, or the sound would be cut.
  private func stopAudio(closing: TimeInterval) {
    locked { _capturing = false }
    if let routeObserver {
      NotificationCenter.default.removeObserver(routeObserver)
      self.routeObserver = nil
    }
    if onRecorder {
      AudioRecorder.shared.setTapSink("voice", nil)
      onRecorder = false
    }
    // The recorder keeps its engine and the audio session, so only the
    // speaker engine stops.
    if let speakerObserver {
      NotificationCenter.default.removeObserver(speakerObserver)
      self.speakerObserver = nil
    }
    if let engine = speakerEngine {
      player.stop()
      engine.stop()
      speakerEngine = nil
      WakeTalk.shared.diag?("voice: speaker engine stopped")
    }
    if let engine = ownEngine {
      player.stop()
      engine.inputNode.removeTap(onBus: 0)
      engine.stop()
      ownEngine = nil
      q.asyncAfter(deadline: .now() + closing) { [self] in
        // Leave the session to the recorder if it armed meanwhile, and to a
        // new voice session if one started.
        guard ownEngine == nil, !isActive, !AudioRecorder.shared.recording else { return }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
      }
    }
  }

  /// Headphones or a headset: the assistant's voice does not reach the
  /// microphone, so the microphone can stay open while it speaks.
  private static func headphonesRoute() -> Bool {
    let ports: Set<AVAudioSession.Port> = [.headphones, .bluetoothA2DP, .bluetoothHFP, .bluetoothLE]
    return AVAudioSession.sharedInstance().currentRoute.outputs.contains { ports.contains($0.portType) }
  }

  /// Called on the tap thread with every input buffer, in the hardware format.
  private func feed(_ buf: AVAudioPCMBuffer) {
    lock.lock()
    guard _capturing else { lock.unlock(); return }
    // On the speaker, nothing is sent while the assistant speaks, a wake's
    // greeting included.
    let now = CACurrentMediaTime()
    if !_headphones,
      _speaking || now < _quietSince + Self.echoTail || now < WakeTalk.shared.greetingGateEnds()
    {
      lock.unlock()
      return
    }
    if converter == nil || converterFrom != buf.format {
      converter = AVAudioConverter(from: buf.format, to: sendFormat)
      converterFrom = buf.format
    }
    let conv = converter
    let target = sendFormat
    lock.unlock()

    guard let conv, let data = Self.pcm(buf, with: conv, to: target) else { return }
    q.async { [self] in
      guard !ended else { return }
      if ready {
        outbox.append(data)
        flush()
      } else {
        pending.append(data)
        let cap = Int(rate) * 2 * Self.pendingSeconds
        if pending.count > cap { pending.removeFirst(pending.count - cap) }
      }
    }
  }

  /// One buffer as 16-bit mono PCM in the session's format, or nil when the
  /// converter gave nothing.
  private static func pcm(_ buf: AVAudioPCMBuffer, with conv: AVAudioConverter, to target: AVAudioFormat) -> Data? {
    guard buf.format.sampleRate > 0 else { return nil }
    let cap = AVAudioFrameCount(Double(buf.frameLength) * target.sampleRate / buf.format.sampleRate) + 64
    guard let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: cap) else { return nil }
    var fed = false
    var err: NSError?
    conv.convert(to: out, error: &err) { _, status in
      if fed {
        status.pointee = .noDataNow
        return nil
      }
      fed = true
      status.pointee = .haveData
      return buf
    }
    guard err == nil, out.frameLength > 0, let ch = out.int16ChannelData else { return nil }
    return Data(bytes: ch[0], count: Int(out.frameLength) * 2)
  }

  private func flush() {
    while outbox.count >= chunkBytes {
      let chunk = outbox.prefix(chunkBytes)
      outbox.removeFirst(chunkBytes)
      send(["type": "input-audio-append", "audio": chunk.base64EncodedString()])
    }
  }

  private func play(_ raw: Data) {
    let frames = raw.count / 2
    guard frames > 0,
      let buf = AVAudioPCMBuffer(pcmFormat: playFormat, frameCapacity: AVAudioFrameCount(frames))
    else { return }
    buf.frameLength = AVAudioFrameCount(frames)
    let dst = buf.floatChannelData![0]
    raw.withUnsafeBytes { (src: UnsafeRawBufferPointer) in
      let s = src.bindMemory(to: Int16.self)
      for i in 0..<frames { dst[i] = Float(Int16(littleEndian: s[i])) / 32768 }
    }
    // The first sound of a session that reads the recorder's tap starts the
    // speaker engine. A speaker engine that will not start ends the session.
    let first = onRecorder && speakerEngine == nil
    let moved = first && VoiceCue.toSpeaker()
    if first, let failure = startSpeakerEngine() {
      finish(reason: "error", message: failure)
      return
    }
    // Starting a player whose engine is not running raises an exception
    // Swift cannot catch. Audio that finds the engine stopped, and the
    // speaker engine unable to start again, is dropped.
    guard let engine = player.engine, engine.isRunning || restartSpeaker(engine) else {
      if first { WakeTalk.shared.diag?("voice: the first sound was dropped, the engine is not running") }
      return
    }
    if first {
      WakeTalk.shared.diag?(
        "voice: first sound (\(VoiceCue.outputNote())" + (moved ? ", moved off the earpiece)" : ")"))
    }
    queued += 1
    locked { _speaking = true }
    let node = player
    player.scheduleBuffer(buf, completionCallbackType: .dataPlayedBack) { [weak self] _ in
      self?.q.async { self?.played(by: node) }
    }
    if !player.isPlaying { player.play() }
  }

  /// One scheduled buffer finished playing, or was flushed by `stop`.
  private func played(by node: AVAudioPlayerNode) {
    // A previous session's player flushes its buffers as it stops.
    guard node === player, queued > 0 else { return }
    queued -= 1
    if queued == 0 { drained() }
  }

  private func drained() {
    let now = CACurrentMediaTime()
    locked {
      _speaking = false
      _quietSince = now
    }
    lastActivity = now
    if !responseActive { settle() }
  }

  /// Interrupt the assistant: drop what is queued and what is still coming.
  private func interrupt() {
    interruptedResponse = currentResponse
    player.stop()
  }

  /// The phase after the assistant stops: thinking while a tool call is
  /// out, otherwise listening.
  private func settle() {
    guard queued == 0 else { return }
    setPhase(pendingTools.isEmpty ? "listening" : "thinking")
  }

  // MARK: Socket, on `q`

  func urlSession(
    _ session: URLSession, webSocketTask: URLSessionWebSocketTask, didOpenWithProtocol protocol: String?
  ) {
    q.async { [self] in
      guard webSocketTask === task, !ended else { return }
      send(["type": "session-update", "config": config])
      resolveOpen(nil)
    }
  }

  func urlSession(
    _ session: URLSession, webSocketTask: URLSessionWebSocketTask,
    didCloseWith closeCode: URLSessionWebSocketTask.CloseCode, reason: Data?
  ) {
    q.async { [self] in
      guard webSocketTask === task else { return }
      let normal = closeCode == .normalClosure || closeCode == .goingAway
      closed(normal ? nil : "The voice connection closed. Try again.")
    }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    q.async { [self] in
      guard task === self.task, error != nil else { return }
      closed("The voice connection dropped. Try again.")
    }
  }

  private func closed(_ failure: String?) {
    if opened != nil {
      let sentence = failure ?? "Couldn't reach the voice service. Try again in a moment."
      resolveOpen(sentence)
      finish(reason: "error", message: sentence, emit: false)
    } else {
      finish(reason: failure == nil ? "closed" : "error", message: failure)
    }
  }

  private func send(_ obj: [String: Any]) {
    guard let t = task, let data = try? JSONSerialization.data(withJSONObject: obj),
      let s = String(data: data, encoding: .utf8)
    else { return }
    t.send(.string(s)) { err in
      if let err { NSLog("[Voice] send failed: %@", err.localizedDescription) }
    }
  }

  private func receive(_ t: URLSessionWebSocketTask) {
    t.receive { [weak self] result in
      guard let self else { return }
      self.q.async {
        guard t === self.task else { return }
        switch result {
        case .failure:
          // A socket the gateway closed normally also fails its last receive.
          let normal = t.closeCode == .normalClosure || t.closeCode == .goingAway
          self.closed(normal ? nil : "The voice connection dropped. Try again.")
        case .success(let msg):
          if case .string(let s) = msg, let d = s.data(using: .utf8),
            let ev = try? JSONSerialization.jsonObject(with: d) as? [String: Any]
          {
            self.handle(ev)
          }
          if self.task === t { self.receive(t) }
        }
      }
    }
  }

  private func handle(_ ev: [String: Any]) {
    let type = ev["type"] as? String ?? ""
    let now = CACurrentMediaTime()
    switch type {
    case "session-updated":
      guard !ready else { return }
      ready = true
      lastActivity = now
      setPhase("listening")
      // What was said while the socket opened goes out first.
      outbox.append(pending)
      pending = Data()
      flush()
      startWatchdog()
      // A wake gets no greeting when you seem to keep talking, and room
      // noise can look like that. If your server then hears nobody, the
      // greeting plays after all, so the session does not open in silence.
      let mine = startedAt
      q.asyncAfter(deadline: .now() + Self.quietBeforeGreeting) { [weak self] in
        guard let self, self.startedAt == mine, self.ready, !self.ended,
          !self.heardSpeech, !self.responseActive
        else { return }
        WakeTalk.shared.nobodySpoke()
      }
    case "speech-started":
      heardSpeech = true
      lastActivity = now
      // Only reaches here while the assistant speaks when the microphone is
      // open, which is with headphones: the person is talking over it.
      if queued > 0 { interrupt() }
      setPhase("listening")
      emit(["type": "speech"])
    case "speech-stopped":
      lastActivity = now
      setPhase("thinking")
    case "input-transcription-completed":
      let text = (ev["transcript"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      if !text.isEmpty { emit(["type": "heard", "text": text]) }
    case "response-created":
      responseActive = true
      currentResponse = ev["responseId"] as? String ?? ""
    case "audio-delta":
      let response = ev["responseId"] as? String ?? ""
      if !response.isEmpty, response == interruptedResponse { return }
      guard let b64 = ev["delta"] as? String, let raw = Data(base64Encoded: b64) else { return }
      if !response.isEmpty { currentResponse = response }
      responseActive = true
      lastActivity = now
      play(raw)
      if queued > 0 { setPhase("speaking") }
    case "audio-transcript-done":
      let text = (ev["transcript"] as? String ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
      if !text.isEmpty { emit(["type": "said", "text": text]) }
    case "function-call-arguments-done":
      let callId = ev["callId"] as? String ?? ""
      let name = ev["name"] as? String ?? ""
      lastActivity = now
      pendingTools.insert(callId)
      emit(["type": "tool", "callId": callId, "name": name, "args": ev["arguments"] as? String ?? "{}"])
      if queued == 0 { setPhase("thinking") }
    case "response-done":
      responseActive = false
      lastActivity = now
      settle()
    case "error":
      let message = ev["message"] as? String ?? "unknown"
      NSLog("[Voice] gateway error: %@ %@", message, ev["code"] as? String ?? "")
      // An error before the session is ready means it never will be.
      if !ready { finish(reason: "error", message: "The voice service refused the session. Try again.") }
    default:
      break
    }
  }

  // MARK: Ending, on `q`

  private func startWatchdog() {
    watchdog?.cancel()
    let t = DispatchSource.makeTimerSource(queue: q)
    t.schedule(deadline: .now() + 1, repeating: 1)
    t.setEventHandler { [weak self] in
      guard let self else { return }
      let now = CACurrentMediaTime()
      if now - self.startedAt > Self.limit {
        WakeTalk.shared.diag?("voice: the session reached its time limit")
        self.finish(reason: "closed", message: nil)
        return
      }
      let waiting = self.responseActive || self.queued > 0 || self.awaitingReply
      if !waiting, now - self.lastActivity > Self.idleEnd {
        WakeTalk.shared.diag?("voice: nobody spoke for a while, so the session ends")
        self.finish(reason: "closed", message: nil)
      }
    }
    t.resume()
    watchdog = t
  }

  /// End the session once. With `emit` false the page is not told, for a
  /// failure `open` already reported.
  private func finish(reason: String, message: String?, emit: Bool = true) {
    guard task != nil || channel != nil, !ended else { return }
    ended = true
    WakeTalk.shared.diag?("voice: the session ended (\(reason))" + (message.map { ": \($0)" } ?? ""))
    PageAwake.release("session")
    watchdog?.cancel()
    watchdog = nil
    stopAudio(closing: VoiceCue.playClose() + 0.1)
    let t = task
    task = nil
    t?.cancel(with: .normalClosure, reason: nil)
    resolveOpen("The voice session ended before it started.")
    if emit {
      setPhase("ended")
      var event: JsonObject = ["type": "ended", "reason": reason]
      if let message { event["message"] = message }
      self.emit(event)
    }
    channel = nil
    ready = false
    pending = Data()
    outbox = Data()
  }

  private func setPhase(_ next: String) {
    guard next != phase, !(ended && next != "ended") else { return }
    phase = next
    emit(["type": "phase", "phase": next])
  }

  private func emit(_ event: JsonObject) {
    channel?.send(event)
  }
}
