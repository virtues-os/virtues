import Foundation

/// Decides whether the recorder is writing audio or only measuring the room.
///
/// Each call is one tap buffer: its RMS level in dBFS and the time it
/// arrived. The noise floor is the 10th percentile of those levels over
/// the last five minutes, kept in 1 dB bins. A window is active when it
/// sits at least `activeMarginDb` above the floor. Quiet for `quietHold`
/// moves to listening; two active windows inside `confirmSpan` move back
/// to recording. Until five minutes of history exist, after `reset()`, and
/// on a non-finite level, the state stays recording.
///
/// Foundation only, so a Mac replay can compile this file by itself.
public struct SoundGate {
  // Starting values. The replay over stored recordings is what moves them.
  public static let activeMarginDb: Float = 8
  public static let quietHold: TimeInterval = 30
  public static let confirmCount = 2
  public static let confirmSpan: TimeInterval = 1
  public static let preroll: TimeInterval = 3
  public static let loudFloorDb: Float = -45
  public static let history: TimeInterval = 5 * 60
  public static let binWidthDb: Float = 1
  public static let binMinDb: Float = -120
  public static let binMaxDb: Float = 0
  public static let floorPercentile: Double = 0.10
  /// A closed chunk with less active time than this ships metadata only.
  public static let quietChunk: TimeInterval = 0.5

  public enum State: Equatable {
    case recording
    case listening
  }

  public enum Event: Equatable {
    case enterListening
    case leaveListening
  }

  public struct Decision: Equatable {
    public var state: State
    public var events: [Event]
    /// This window cleared the margin over a known floor.
    public var active: Bool
  }

  public private(set) var state: State = .recording
  /// Active-window time since `beginChunk()`.
  public private(set) var chunkActive: TimeInterval = 0

  private let capacity: Int
  private var times: [TimeInterval]
  private var bins: [Int]
  private var head = 0
  private var count = 0
  private var histogram: [Int]
  private var lastTime: TimeInterval?
  private var quietSince: TimeInterval?
  private var recentActive: [TimeInterval] = []
  private var chunkAllTrusted = true
  private var chunkSawLoud = false

  public init() {
    // 20 ms windows over the history, with a little slack. Faster taps
    // drop the oldest bin; the span then falls under five minutes and
    // the gate stays in recording.
    capacity = Int(Self.history / 0.02) + 16
    times = Array(repeating: 0, count: capacity)
    bins = Array(repeating: 0, count: capacity)
    let n = Int((Self.binMaxDb - Self.binMinDb) / Self.binWidthDb) + 1
    histogram = Array(repeating: 0, count: n)
  }

  /// Drop the floor and return to recording. A route change or a re-arm
  /// calls this: the room on the new route is not the one just measured.
  public mutating func reset() -> Decision {
    head = 0
    count = 0
    histogram = Array(repeating: 0, count: histogram.count)
    lastTime = nil
    quietSince = nil
    recentActive.removeAll(keepingCapacity: true)
    chunkAllTrusted = false
    chunkSawLoud = false
    return go(.recording, active: false)
  }

  /// Start the active-time count for the chunk just opened.
  public mutating func beginChunk() {
    chunkActive = 0
    chunkAllTrusted = true
    chunkSawLoud = false
  }

  /// Add active time that was measured before this chunk was opened,
  /// such as the pre-roll written into it.
  public mutating func addChunkActive(_ seconds: TimeInterval) {
    guard seconds.isFinite, seconds > 0 else { return }
    chunkActive += seconds
  }

  /// The closed chunk had too little sound to keep, and the floor was
  /// known for the whole chunk. A loud floor keeps the audio: speech over
  /// a fan or a car may never clear the margin.
  public func chunkIsQuiet() -> Bool {
    chunkAllTrusted && !chunkSawLoud && chunkActive < Self.quietChunk
  }

  /// The current floor, once five minutes of levels are in hand.
  public func noiseFloorDb() -> Float? { currentFloor() }

  /// One window. `duration` is the buffer's length in seconds and is what
  /// counts toward `chunkActive`. `forceRecording` holds recording while a
  /// wake, a voice session, a tap reader or a mute is open; the recorder
  /// passes that, the gate does not know those states itself.
  public mutating func observe(
    levelDb: Float,
    at time: TimeInterval,
    duration: TimeInterval,
    forceRecording: Bool = false
  ) -> Decision {
    let dur = duration.isFinite && duration > 0 ? min(duration, 1) : 0
    if !levelDb.isFinite || !time.isFinite {
      chunkAllTrusted = false
      return go(.recording, active: false)
    }
    if let prev = lastTime, time + 0.001 < prev {
      return reset()
    }
    lastTime = time
    push(level: levelDb, at: time)

    guard let floor = currentFloor() else {
      chunkAllTrusted = false
      return go(.recording, active: false)
    }

    let loud = floor > Self.loudFloorDb
    if loud { chunkSawLoud = true }
    let active = levelDb >= floor + Self.activeMarginDb

    if forceRecording || loud {
      if state == .recording { chunkActive += dur }
      quietSince = nil
      recentActive.removeAll(keepingCapacity: true)
      return go(.recording, active: active)
    }

    if active {
      if state == .recording { chunkActive += dur }
      quietSince = nil
      recentActive.append(time)
      recentActive.removeAll { time - $0 > Self.confirmSpan }
    } else if quietSince == nil {
      quietSince = time
    }

    if state == .listening {
      if recentActive.count >= Self.confirmCount {
        recentActive.removeAll(keepingCapacity: true)
        return go(.recording, active: active)
      }
      return Decision(state: state, events: [], active: active)
    }

    if let since = quietSince, time - since >= Self.quietHold {
      return go(.listening, active: active)
    }
    return Decision(state: state, events: [], active: active)
  }

  // MARK: - Floor

  private mutating func push(level: Float, at time: TimeInterval) {
    let bin = binIndex(level)
    while count > 0 && time - times[head] > Self.history {
      histogram[bins[head]] -= 1
      head = (head + 1) % capacity
      count -= 1
    }
    if count == capacity {
      histogram[bins[head]] -= 1
      head = (head + 1) % capacity
      count -= 1
    }
    let i = (head + count) % capacity
    times[i] = time
    bins[i] = bin
    count += 1
    histogram[bin] += 1
  }

  private func currentFloor() -> Float? {
    guard count >= 2 else { return nil }
    let newest = times[(head + count - 1) % capacity]
    let oldest = times[head]
    // Expiry drops a sample once it is older than `history`, so a full
    // window's newest and oldest sit one buffer short of five minutes.
    guard newest - oldest >= Self.history - 0.25 else { return nil }
    let need = max(1, Int((Double(count) * Self.floorPercentile).rounded(.up)))
    var seen = 0
    for i in 0..<histogram.count where histogram[i] > 0 {
      seen += histogram[i]
      if seen >= need {
        return Self.binMinDb + Float(i) * Self.binWidthDb
      }
    }
    return nil
  }

  private func binIndex(_ level: Float) -> Int {
    let clamped = min(Self.binMaxDb, max(Self.binMinDb, level))
    let i = Int(floor((clamped - Self.binMinDb) / Self.binWidthDb))
    return min(histogram.count - 1, max(0, i))
  }

  private mutating func go(_ next: State, active: Bool) -> Decision {
    var events: [Event] = []
    if next != state {
      switch next {
      case .listening:
        events.append(.enterListening)
        recentActive.removeAll(keepingCapacity: true)
        quietSince = nil
      case .recording:
        events.append(.leaveListening)
        quietSince = nil
      }
      state = next
    }
    return Decision(state: state, events: events, active: active)
  }
}
