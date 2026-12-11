import AVFoundation
import Speech
import Tauri

/// Dictation into the composer: Apple's speech recognizer, run on the phone.
///
/// The words go to the page as they are heard, over the Channel the page
/// passed to `start` ({text, final}, or {final: true} alone). Recognition is
/// on-device only (`requiresOnDeviceRecognition`): the audio never leaves the
/// phone, and a phone or language without an on-device model says so instead
/// of falling back to Apple's servers.
///
/// The microphone is shared with the always-on recorder (`AudioRecorder`).
/// While the recorder is armed, dictation reads the buffers its input tap
/// already receives (`setTapSink`), so nothing touches the capture
/// graph or the audio session the recorder keeps alive. While it is not,
/// dictation runs a small engine of its own for as long as it listens.
///
/// All state lives on `q`. A second `start` ends the first.
final class Dictation {
  static let shared = Dictation()

  private let q = DispatchQueue(label: "com.virtues.dictation")
  private var request: SFSpeechAudioBufferRecognitionRequest?
  private var task: SFSpeechRecognitionTask?
  private var recognizer: SFSpeechRecognizer?
  private var channel: Channel?
  /// The engine dictation runs when the recorder is not armed.
  private var ownEngine: AVAudioEngine?
  /// Whether the recorder's tap is feeding the request.
  private var onRecorder = false
  /// Ends a session whose recognizer never sends its final result.
  private var finishTimer: DispatchWorkItem?

  /// Ask for permission if needed, then listen. `done` gets nil once
  /// listening has started, or a sentence saying why it could not.
  func start(channel: Channel, done: @escaping (String?) -> Void) {
    SFSpeechRecognizer.requestAuthorization { status in
      guard status == .authorized else {
        done("Dictation needs speech recognition. Turn it on for Virtues in Settings.")
        return
      }
      AVAudioSession.sharedInstance().requestRecordPermission { granted in
        guard granted else {
          done("Dictation needs the microphone. Turn it on for Virtues in Settings.")
          return
        }
        self.q.async { done(self.begin(channel: channel)) }
      }
    }
  }

  /// Stop listening. The recognizer then sends what it heard as a final result.
  func stop() {
    q.async { self.endAudio() }
  }

  // MARK: - On `q`

  private func begin(channel: Channel) -> String? {
    finish(sendFinal: false)

    guard let recognizer = SFSpeechRecognizer(locale: Locale.current) ?? SFSpeechRecognizer(),
      recognizer.supportsOnDeviceRecognition
    else {
      return "Dictation on this iPhone isn't available for your language yet."
    }
    guard recognizer.isAvailable else {
      return "Dictation isn't available right now. Try again in a moment."
    }

    let request = SFSpeechAudioBufferRecognitionRequest()
    request.requiresOnDeviceRecognition = true
    request.shouldReportPartialResults = true
    if #available(iOS 16, *) { request.addsPunctuation = true }

    if AudioRecorder.shared.recording {
      AudioRecorder.shared.setTapSink("dictation") { buffer in request.append(buffer) }
      onRecorder = true
    } else if let failure = startOwnEngine(feeding: request) {
      return failure
    }

    self.recognizer = recognizer
    self.request = request
    self.channel = channel
    task = recognizer.recognitionTask(with: request) { [weak self] result, error in
      guard let self else { return }
      self.q.async {
        guard self.request === request else { return }
        if let result {
          let final = result.isFinal
          let event: JsonObject = ["text": result.bestTranscription.formattedString, "final": final]
          self.channel?.send(event)
          if final { self.finish(sendFinal: false) }
        } else if error != nil {
          // An empty session (stopped before any speech) ends with an error
          // and no result; the page only needs to know it is over.
          self.finish(sendFinal: true)
        }
      }
    }
    return nil
  }

  private func startOwnEngine(feeding request: SFSpeechAudioBufferRecognitionRequest) -> String? {
    let session = AVAudioSession.sharedInstance()
    do {
      // The recorder's category, so a recorder armed later finds the
      // session as it expects it, and other apps' audio keeps playing.
      try session.setCategory(.playAndRecord, mode: .default, options: [.mixWithOthers, .allowBluetoothA2DP])
      try session.setActive(true)
    } catch {
      return "Dictation couldn't use the microphone. Try again in a moment."
    }
    let engine = AVAudioEngine()
    let input = engine.inputNode
    let format = input.inputFormat(forBus: 0)
    // A call can hold the microphone and leave the input at 0 Hz; installing
    // a tap with that format raises an exception Swift cannot catch.
    guard format.sampleRate > 0, format.channelCount > 0 else {
      return "Dictation can't use the microphone during a call."
    }
    input.installTap(onBus: 0, bufferSize: 2048, format: format) { buffer, _ in
      request.append(buffer)
    }
    engine.prepare()
    do {
      try engine.start()
    } catch {
      input.removeTap(onBus: 0)
      return "Dictation couldn't use the microphone. Try again in a moment."
    }
    ownEngine = engine
    return nil
  }

  /// Stop feeding audio and wait a few seconds for the final result.
  private func endAudio() {
    guard let request else { return }
    detachAudio()
    request.endAudio()
    finishTimer?.cancel()
    let timer = DispatchWorkItem { [weak self] in self?.finish(sendFinal: true) }
    finishTimer = timer
    q.asyncAfter(deadline: .now() + 3, execute: timer)
  }

  private func detachAudio() {
    if onRecorder {
      AudioRecorder.shared.setTapSink("dictation", nil)
      onRecorder = false
    }
    if let engine = ownEngine {
      engine.inputNode.removeTap(onBus: 0)
      engine.stop()
      ownEngine = nil
    }
  }

  /// End the session. With `sendFinal`, tell the page it is over, for a
  /// session that ends without the recognizer's own final result.
  private func finish(sendFinal: Bool) {
    finishTimer?.cancel()
    finishTimer = nil
    detachAudio()
    task?.cancel()
    task = nil
    request?.endAudio()
    request = nil
    recognizer = nil
    if sendFinal {
      // Typed, or Swift picks Channel's throwing Encodable overload.
      let event: JsonObject = ["final": true]
      channel?.send(event)
    }
    channel = nil
  }
}
