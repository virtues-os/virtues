import AVFoundation
import Foundation

/// The sound that ends a live voice conversation on the phone.
///
/// It plays when a session ends for any reason, and when a wake that led
/// you to expect a voice never became a session (`WakeTalk.drop`), so a
/// greeting is always followed by either the assistant or this sound. The
/// page plays its own cue in a browser (`voice.svelte.ts`); on the phone the
/// page's audio only starts after a press, and a session the wake word
/// opened has none.
///
/// The file is two falling notes, G4 then C4, in the voice of cuelume's
/// Press theme and rendered offline with cuelume (`WakeWord/NOTICES.txt`).
/// The theme's own "close" cue is mostly below 300 Hz, which a phone speaker
/// does not play. This plays through the audio session the voice uses, so
/// it follows the voice to the speaker or to headphones and is not muted by
/// the ring/silent switch.
enum VoiceCue {
  private static let lock = NSLock()
  /// Kept until the next one replaces it, so the sound is not cut short.
  private static var player: AVAudioPlayer?

  /// Play the close sound. Returns its length in seconds, or 0 when it could
  /// not play. Any thread.
  @discardableResult
  static func playClose() -> TimeInterval {
    guard let dir = Bundle.main.url(forResource: "WakeWord", withExtension: nil),
      let next = try? AVAudioPlayer(contentsOf: dir.appendingPathComponent("close.wav"))
    else { return 0 }
    next.prepareToPlay()
    guard next.play() else { return 0 }
    lock.lock()
    player = next
    lock.unlock()
    return next.duration
  }

  /// Where voice audio is about to go, for the phone's log: the output, the
  /// volume, and whether another app is playing. A voice that plays and is
  /// not heard leaves no other trace.
  static func outputNote() -> String {
    let session = AVAudioSession.sharedInstance()
    let outs = session.currentRoute.outputs.map { $0.portType.rawValue }.joined(separator: "+")
    return String(
      format: "output %@, volume %.2f%@", outs.isEmpty ? "none" : outs, session.outputVolume,
      session.isOtherAudioPlaying ? ", another app is playing" : "")
  }

  /// Move voice audio to the speaker when it would come out of the earpiece.
  /// `.playAndRecord` plays through the earpiece unless the speaker is asked
  /// for, and iOS can drop that request without a route change the recorder
  /// sees. True when it moved. Headphones and other outputs are left alone.
  @discardableResult
  static func toSpeaker() -> Bool {
    let session = AVAudioSession.sharedInstance()
    let outs = session.currentRoute.outputs.map { $0.portType }
    guard !outs.isEmpty, outs.allSatisfy({ $0 == .builtInReceiver }) else { return false }
    return (try? session.overrideOutputAudioPort(.speaker)) != nil
  }
}
