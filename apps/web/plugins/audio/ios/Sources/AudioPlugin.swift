import Tauri
import UIKit

class AudioPlugin: Plugin {
  /// The one status payload every command resolves. Rust's AudioStatus REQUIRES
  /// authorized/recording (no serde defaults — a partial payload rejects the
  /// whole invoke, which is how set_notify shipped broken once), and the Svelte
  /// screen assigns the whole response to its `audio` state — so omitting the
  /// quiet fields wipes the quiet-hours UI until the next full load. One
  /// builder, so no resolve site can drift from the shape.
  private static func fullStatus() -> [String: Any] {
    let r = AudioRecorder.shared
    let quiet = r.quietHours()
    var status: [String: Any] = [
      "authorized": r.authorized(),
      "mic": r.micPermission(),
      "enabled": r.isEnabled(),
      "recording": r.recording,
      "notify": r.notifyEnabled(),
      "wakePhrase": WakePhrase.shared.isEnabled(),
      "wakeTalkBack": WakeTalk.shared.isEnabled(),
      "silentDropped": r.silentDroppedCount(),
      "listeningSeconds": r.listeningSecondsToday(),
      "quietStart": quiet.start,
      "quietEnd": quiet.end,
      // Present on every build that has them: the Svelte editor keys on
      // presence to tell this native build from one that predates the policy.
      "schedule": r.scheduleJSON(),
      "places": r.placesJSON(),
    ]
    if let why = r.mutedBy() { status["mutedBy"] = why }
    if let v = WakeTalk.shared.greetingsVersion() { status["greetingsVersion"] = v }
    // Absent when there is no reason. Rust's Option<String> would decode a
    // JSON null just as well; absent keeps the common payload identical to
    // what shipped before the field existed.
    if let reason = r.pausedReason() { status["pausedReason"] = reason }
    // The Control Center override, absent when there is none. A missing
    // `overrideUntil` means open-ended.
    if let o = r.overrideStatus() {
      status["override"] = o.mode
      if let u = o.untilMs { status["overrideUntil"] = u }
    }
    return status
  }

  /// Explicit "Enable": prompt for microphone access, then start recording.
  @objc public func enable(_ invoke: Invoke) throws {
    AudioRecorder.shared.enable { _ in
      invoke.resolve(AudioPlugin.fullStatus())
    }
  }

  /// Toggle off / pause: finalize the current chunk and stop.
  @objc public func disable(_ invoke: Invoke) throws {
    AudioRecorder.shared.disable()
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Start or end the override the Control Center control sets: "silence"
  /// or "record", for `minutes` (absent = open-ended); no mode ends it.
  /// Mute-don't-release, like the schedule.
  @objc public func setOverride(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(OverrideArgs.self)
    AudioRecorder.shared.setOverride(mode: args.mode, minutes: args.minutes)
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Launch auto-resume: record only if already authorized + left enabled,
  /// and only in the foreground (see `AudioRecorder.resume`).
  @objc public func resume(_ invoke: Invoke) throws {
    AudioRecorder.shared.resume()
    invoke.resolve(AudioPlugin.fullStatus())
  }

  @objc public func status(_ invoke: Invoke) throws {
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Toggle the "notify me if recording stops" gap-nudge (default on).
  @objc public func setNotify(_ invoke: Invoke) throws {
    let on = (try? invoke.parseArgs(NotifyArgs.self))?.enabled ?? true
    AudioRecorder.shared.setNotifyEnabled(on)
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Set the quiet-hours window (minutes since local midnight; -1/-1 = off).
  /// Mute-don't-release: the mic stays hot, chunks stop being written.
  @objc public func setWakePhrase(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(NotifyArgs.self)
    WakePhrase.shared.setEnabled(args.enabled)
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Talk back after "Hey Virtues" (default on): a wake opens a live voice session.
  @objc public func setWakeTalkBack(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(NotifyArgs.self)
    WakeTalk.shared.setEnabled(args.enabled)
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// The page's channel for wakes it may answer out loud (`WakeTalk`).
  @objc public func wakeListen(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(DictationArgs.self)
    WakeTalk.shared.listen(args.onEvent)
    invoke.resolve()
  }

  /// The page is starting a session for this wake.
  @objc public func wakeClaim(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(WakeClaimArgs.self)
    WakeTalk.shared.claim(args.id)
    invoke.resolve()
  }

  /// Store the greetings your server wrote, to play the moment you pause.
  @objc public func setGreetings(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(GreetingsArgs.self)
    if let failure = WakeTalk.shared.setGreetings(version: args.version, clips: args.clips) {
      invoke.reject(failure)
    } else {
      invoke.resolve(AudioPlugin.fullStatus())
    }
  }

  @objc public func setQuietHours(_ invoke: Invoke) throws {
    let args = (try? invoke.parseArgs(QuietHoursArgs.self))
    AudioRecorder.shared.setQuietHours(start: args?.start ?? -1, end: args?.end ?? -1)
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Replace the weekly mute schedule. Mute-don't-release, like quiet hours.
  /// A malformed document is rejected rather than read as "no schedule" — an
  /// unparseable edit must not silently turn recording back on everywhere.
  @objc public func setSchedule(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(ScheduleArgs.self)
    AudioRecorder.shared.setSchedule(json: args.schedule.json)
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Replace the cached muted places (the SPA copies the box's rows here).
  @objc public func setPlaces(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(PlacesArgs.self)
    AudioRecorder.shared.setPlaces(json: args.places.map { $0.json })
    invoke.resolve(AudioPlugin.fullStatus())
  }

  /// Start dictation into the composer. Words arrive over `onEvent`; the
  /// invoke resolves once listening has started, or rejects with a sentence
  /// the page can show.
  @objc public func startDictation(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(DictationArgs.self)
    Dictation.shared.start(channel: args.onEvent) { failure in
      if let failure {
        invoke.reject(failure)
      } else {
        invoke.resolve()
      }
    }
  }

  /// Stop listening. The last words and `final: true` follow on the channel.
  @objc public func stopDictation(_ invoke: Invoke) throws {
    Dictation.shared.stop()
    invoke.resolve()
  }

  /// Start a live voice session with what `POST /api/voice/session` returned
  /// (as JSON text). Events arrive over `onEvent` in the shape of the web's
  /// `TransportEvent`; the invoke resolves once the socket is open, or
  /// rejects with a sentence the page can show.
  @objc public func voiceOpen(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(VoiceOpenArgs.self)
    guard let data = args.session.data(using: .utf8),
      let session = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    else {
      invoke.reject("The voice session was incomplete. Try again.")
      return
    }
    VoiceSession.shared.open(session: session, channel: args.onEvent) { failure in
      if let failure {
        invoke.reject(failure)
      } else {
        invoke.resolve()
      }
    }
  }

  /// Answer a tool call the session reported.
  @objc public func voiceToolResult(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(VoiceToolResultArgs.self)
    VoiceSession.shared.toolResult(callId: args.callId, name: args.name, output: args.output)
    invoke.resolve()
  }

  /// Have the assistant say something, such as a reply that arrived late.
  @objc public func voiceTell(_ invoke: Invoke) throws {
    let args = try invoke.parseArgs(VoiceTellArgs.self)
    VoiceSession.shared.tell(args.text)
    invoke.resolve()
  }

  /// End the session. An `ended` event with reason "closed" follows.
  @objc public func voiceClose(_ invoke: Invoke) throws {
    VoiceSession.shared.close()
    invoke.resolve()
  }
}

struct VoiceOpenArgs: Decodable {
  let session: String
  let onEvent: Channel
}

struct VoiceToolResultArgs: Decodable {
  let callId: String
  let name: String
  let output: String
}

struct VoiceTellArgs: Decodable {
  let text: String
}

struct WakeClaimArgs: Decodable {
  let id: Int
}

struct GreetingsArgs: Decodable {
  let version: String
  let clips: [String]
}

struct DictationArgs: Decodable {
  let onEvent: Channel
}

struct ScheduleArgs: Decodable {
  let schedule: ScheduleDoc
}

/// The schedule document as the SPA sends it (see the plugin's models.rs).
struct ScheduleDoc: Decodable {
  let default_muted: Bool?
  let days: [String: [[Int]]]?
  var json: [String: Any] {
    ["default_muted": default_muted ?? false, "days": days ?? [:]]
  }
}

struct PlacesArgs: Decodable {
  let places: [PlaceArg]
}

struct PlaceArg: Decodable {
  let id: String
  let name: String?
  let lat: Double
  let lon: Double
  let radiusM: Double?
  var json: [String: Any] {
    ["id": id, "name": name ?? "", "lat": lat, "lon": lon, "radiusM": radiusM ?? 100]
  }
}

struct OverrideArgs: Decodable {
  let mode: String?
  let minutes: Int?
}

struct NotifyArgs: Decodable {
  let enabled: Bool
}

struct QuietHoursArgs: Decodable {
  let start: Int
  let end: Int
}

@_cdecl("init_plugin_audio")
func initPlugin() -> Plugin {
  return AudioPlugin()
}

/// C-ABI: the location plugin hands every fix here for the place gate. Any
/// thread; the recorder locks. A negative accuracy is CoreLocation's "invalid".
@_cdecl("virtues_audio_location")
func virtues_audio_location(_ lat: Double, _ lon: Double, _ accuracyM: Double) {
  AudioRecorder.shared.updateLocation(lat: lat, lon: lon, accuracy: accuracyM)
}

/// C-ABI: a geofence verdict for one muted place (1 = inside, 0 = outside).
@_cdecl("virtues_audio_region")
func virtues_audio_region(_ placeId: UnsafePointer<CChar>, _ inside: Int32) {
  AudioRecorder.shared.regionEvent(placeId: String(cString: placeId), inside: inside != 0)
}
