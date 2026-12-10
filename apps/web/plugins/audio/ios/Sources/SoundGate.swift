import Foundation

/// Decides whether the recorder is writing audio or only measuring the room.
///
/// Each call is one tap buffer: its RMS level in dBFS and the time it
/// arrived. The noise floor is the 10th percentile of those levels over
/// the last five minutes, kept in 1 dB bins. A window is active when it
/// sits at least `activeMarginDb` above the floor. Quiet for `quietHold`
/// moves to listening; two active windows inside `confirmSpan` move back
/// to recording. For the first five minutes of an unbroken run of levels,
/// and on a non-finite level, the state stays recording. A run starts at
/// `reset()` and after any gap longer than `maxGap`.
///
/// Foundation only, so a Mac replay can compile this file by itself.
public struct SoundGate {
  // Set by a replay over stored recordings. At 8 dB the gate rested through
  // chunks of faint speech. Under 6 dB it stops resting, because the level
  // of a steady room moves 3 to 4 dB between windows.
  public static let activeMarginDb: Float = 6
  public static let quietHold: TimeInterval = 30
  public static let confirmCount = 2
  public static let confirmSpan: TimeInterval = 1
  public static let preroll: TimeInterval = 3
  public static let loudFloorDb: Float = -45
  public static let history: TimeInterval = 5 * 60
  /// Levels further apart than this are two runs: the tap stopped, for a
  /// mute or a stall, and the room may have changed. A late callback is
  /// well under it.
  public static let maxGap: TimeInterval = 2
  public static let binWidthDb: Float = 1
  public static let binMinDb: Float = -120
  public static let binMaxDb: Float = 0
  public static let floorPercentile: Double = 0.10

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
  }

  public private(set) var state: State = .recording

  private let capacity: Int
  private var times: [TimeInterval]
  private var bins: [Int]
  private var head = 0
  private var count = 0
  private var histogram: [Int]
  private var lastTime: TimeInterval?
  /// The first level of the current unbroken run.
  private var runStart: TimeInterval?
  private var quietSince: TimeInterval?
  private var recentActive: [TimeInterval] = []

  public init() {
    // 20 ms windows over the history, with a little slack. Faster taps
    // drop the oldest bin; `push` then moves the run's start forward, so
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
    runStart = nil
    quietSince = nil
    recentActive.removeAll(keepingCapacity: true)
    return go(.recording)
  }

  /// The current floor, once the run is five minutes long.
  public func noiseFloorDb() -> Float? { currentFloor() }

  /// One window. `forceRecording` holds recording while a wake, a voice
  /// session, a tap reader or a mute is open; the recorder passes that, the
  /// gate does not know those states itself.
  public mutating func observe(
    levelDb: Float,
    at time: TimeInterval,
    forceRecording: Bool = false
  ) -> Decision {
    if !levelDb.isFinite || !time.isFinite {
      return go(.recording)
    }
    // The clock went backwards, or the levels stopped and came back.
    if let prev = lastTime, time + 0.001 < prev || time - prev > Self.maxGap {
      return reset()
    }
    if runStart == nil { runStart = time }
    lastTime = time
    push(level: levelDb, at: time)

    guard let floor = currentFloor() else {
      return go(.recording)
    }

    // A loud floor stays recording: speech over a fan or a car may never
    // clear the margin.
    if forceRecording || floor > Self.loudFloorDb {
      quietSince = nil
      recentActive.removeAll(keepingCapacity: true)
      return go(.recording)
    }

    if levelDb >= floor + Self.activeMarginDb {
      quietSince = nil
      recentActive.append(time)
      recentActive.removeAll { time - $0 > Self.confirmSpan }
    } else if quietSince == nil {
      quietSince = time
    }

    if state == .listening {
      if recentActive.count >= Self.confirmCount {
        recentActive.removeAll(keepingCapacity: true)
        return go(.recording)
      }
      return Decision(state: state, events: [])
    }

    if let since = quietSince, time - since >= Self.quietHold {
      return go(.listening)
    }
    return Decision(state: state, events: [])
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
      runStart = times[head]
    }
    let i = (head + count) % capacity
    times[i] = time
    bins[i] = bin
    count += 1
    histogram[bin] += 1
  }

  private func currentFloor() -> Float? {
    // Trust comes from the length of the run. The spread of the stored
    // times cannot be used: one late callback leaves a hole in them that
    // reaches the old end of the history five minutes later.
    guard count > 0, let start = runStart, let last = lastTime,
      last - start >= Self.history
    else { return nil }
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

  private mutating func go(_ next: State) -> Decision {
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
    return Decision(state: state, events: events)
  }
}
