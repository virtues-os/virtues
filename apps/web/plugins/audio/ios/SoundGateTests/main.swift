import Foundation

/// Feeds `SoundGate` synthetic levels. Compile and run with `run.sh`
/// in this directory. The plugin target cannot host the test: it links
/// UIKit, and a second target cannot share `Sources/`.

var failed = 0

func check(_ cond: Bool, _ name: String) {
  if cond { return }
  failed += 1
  fputs("FAIL \(name)\n", stderr)
}

struct Step {
  var time: TimeInterval
  var decision: SoundGate.Decision
}

func run(
  _ gate: inout SoundGate,
  level: Float,
  from: TimeInterval,
  to: TimeInterval,
  step: TimeInterval = 0.1,
  force: Bool = false
) -> [Step] {
  var out: [Step] = []
  var t = from
  while t < to - 0.0001 {
    let d = gate.observe(levelDb: level, at: t, forceRecording: force)
    out.append(Step(time: t, decision: d))
    t += step
  }
  return out
}

func events(_ steps: [Step]) -> [SoundGate.Event] {
  steps.flatMap { $0.decision.events }
}

// A steady room. The floor is not trusted for five minutes, and the
// recorder rests 30 s after it is.
do {
  var g = SoundGate()
  let early = run(&g, level: -58, from: 0, to: 290)
  check(events(early).isEmpty, "steady: no rest during the first five minutes")
  check(g.noiseFloorDb() == nil, "steady: floor unpublished before five minutes")
  let warm = run(&g, level: -58, from: 290, to: 300)
  check(events(warm).isEmpty, "steady: still recording as the window fills")
  check(g.state == .recording, "steady: still recording at five minutes")
  let rest = run(&g, level: -58, from: 300, to: 340)
  let entered = rest.filter { $0.decision.events.contains(.enterListening) }
  check(entered.count == 1, "steady: rests once")
  if let at = entered.first?.time {
    check(at >= 329 && at <= 331, "steady: rests at five minutes plus the hold (at \(at))")
  }
  check(g.state == .listening, "steady: listening after the hold")
  check(g.noiseFloorDb() == -58, "steady: floor is the room tone")
  let stay = run(&g, level: -58, from: 340, to: 400)
  check(events(stay).isEmpty, "steady: stays listening")
}

// One loud window is a click. It does not leave listening, and it
// restarts the hold while recording.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 331)
  check(g.state == .listening, "click: listening before the click")
  let click = g.observe(levelDb: -20, at: 331)
  check(click.events.isEmpty && g.state == .listening, "click: one window stays listening")
  let after = run(&g, level: -58, from: 331.1, to: 340)
  check(events(after).isEmpty && g.state == .listening, "click: still listening after it")
}

do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 310)
  check(g.state == .recording, "click-hold: recording before the click")
  _ = g.observe(levelDb: -20, at: 310)
  let early = run(&g, level: -58, from: 310.1, to: 339)
  check(events(early).isEmpty, "click-hold: the click restarts the 30 s")
  let later = run(&g, level: -58, from: 339, to: 345)
  let entered = later.filter { $0.decision.events.contains(.enterListening) }
  check(entered.count == 1, "click-hold: rests once the hold passes")
  if let at = entered.first?.time {
    check(at >= 339.5 && at <= 341, "click-hold: rests about 30 s after the click (at \(at))")
  }
}

// Two seconds of sound leaves listening on the second active window.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 331)
  check(g.state == .listening, "burst: listening before the burst")
  var left: TimeInterval?
  var t = 331.0
  while t < 333 {
    let d = g.observe(levelDb: -20, at: t)
    if d.events.contains(.leaveListening) {
      left = t
      break
    }
    t += 0.1
  }
  check(left != nil, "burst: returns to recording")
  if let left {
    check(left <= 332, "burst: the second window is inside one second (at \(left))")
  }
  check(g.state == .recording, "burst: recording once it returns")
}

// A floor that rises stays recording while the new tone is still above
// the old floor, then rests once the floor has caught it.
do {
  var g = SoundGate()
  let before = run(&g, level: -70, from: 0, to: 300)
  check(events(before).isEmpty, "rise: quiet room has not rested yet")
  var rose: TimeInterval?
  var t = 300.0
  while t < 700 {
    let d = g.observe(levelDb: -55, at: t)
    if d.events.contains(.enterListening) {
      rose = t
      break
    }
    check(!d.events.contains(.leaveListening), "rise: no leave while already recording")
    t += 0.1
  }
  check(rose != nil, "rise: rests after the floor catches the new tone")
  if let rose {
    // The old tone has to fall under a tenth of the window first.
    check(rose >= 540, "rise: still recording while the new tone clears the old floor (at \(rose))")
    check(rose <= 660, "rise: rests within a minute of the floor settling (at \(rose))")
  }
  check(g.noiseFloorDb() == -55, "rise: floor is the new tone")
}

// A loud steady floor never rests. Speech over it may not clear the margin.
do {
  var g = SoundGate()
  let steps = run(&g, level: -30, from: 0, to: 400)
  check(events(steps).isEmpty, "loud: never leaves recording")
  check(g.state == .recording, "loud: still recording")
}

// Exactly -45 is not "above -45", so a steady room there can rest.
do {
  var g = SoundGate()
  let steps = run(&g, level: -45, from: 0, to: 340)
  check(events(steps).contains(.enterListening), "edge: -45 dBFS can rest")
}

// The first five minutes stay recording even when every window is quiet.
do {
  var g = SoundGate()
  let steps = run(&g, level: -80, from: 0, to: 290)
  check(events(steps).isEmpty && g.state == .recording, "warmup: recording before the window is full")
  check(g.noiseFloorDb() == nil, "warmup: no floor yet")
}

// reset() forgets the floor. A route change must not rest on the old room.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 340)
  check(g.state == .listening, "reset: listening before it")
  let d = g.reset()
  check(d.events == [.leaveListening] && g.state == .recording, "reset: back to recording")
  let again = run(&g, level: -58, from: 1000, to: 1060)
  check(events(again).isEmpty && g.state == .recording, "reset: the next minute does not rest")
  check(g.noiseFloorDb() == nil, "reset: the floor is gone")
}

// One late callback does not wake the recorder, then or when the hole it
// left reaches the old end of the history five minutes on.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 400)
  check(g.state == .listening, "late: listening before the late callback")
  let after = run(&g, level: -58, from: 400.4, to: 1100)
  check(events(after).isEmpty && g.state == .listening, "late: a callback 0.4 s late changes nothing")
}

// Levels that stop and come back start a new run. A mute or a stall may
// end in a different room, so the gate records for five minutes again.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 340)
  check(g.state == .listening, "gap: listening before the gap")
  let back = g.observe(levelDb: -58, at: 350)
  check(back.events == [.leaveListening] && g.state == .recording, "gap: ten seconds without levels returns to recording")
  let warm = run(&g, level: -58, from: 350.1, to: 640)
  check(events(warm).isEmpty && g.noiseFloorDb() == nil, "gap: no floor for the next five minutes")
  let rest = run(&g, level: -58, from: 640, to: 700)
  check(events(rest) == [.enterListening], "gap: rests once the new run is five minutes and a hold long")
}

// A non-finite level fails open, including out of listening.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 340)
  let d = g.observe(levelDb: .nan, at: 340)
  check(d.state == .recording && d.events == [.leaveListening], "nan: leaves listening")
}

// The margin is 6 dB over the floor. Sound 7 dB up wakes the recorder;
// a room that moves 5 dB does not.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 331)
  check(g.state == .listening, "margin: listening before the sound")
  let under = run(&g, level: -53, from: 331, to: 336)
  check(events(under).isEmpty && g.state == .listening, "margin: 5 dB over the floor stays listening")
  let over = run(&g, level: -51, from: 336, to: 337)
  check(events(over) == [.leaveListening], "margin: 7 dB over the floor returns to recording")
}

// A hold (a wake, a voice session, a tap reader) cannot enter listening.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 320)
  let held = run(&g, level: -58, from: 320, to: 400, force: true)
  check(events(held).isEmpty && g.state == .recording, "hold: stays recording")
  let after = run(&g, level: -58, from: 400, to: 429)
  check(events(after).isEmpty, "hold: the 30 s starts when the hold ends")
  let rest = run(&g, level: -58, from: 429, to: 435)
  check(events(rest).contains(.enterListening), "hold: rests once the hold has been over for 30 s")
}

// Two active windows more than a second apart do not count as the pair.
do {
  var g = SoundGate()
  _ = run(&g, level: -58, from: 0, to: 331)
  _ = g.observe(levelDb: -20, at: 331)
  _ = run(&g, level: -58, from: 331.1, to: 332.5)
  let second = g.observe(levelDb: -20, at: 332.5)
  check(second.events.isEmpty && g.state == .listening, "pair: windows 1.5 s apart stay listening")
}

if failed == 0 {
  print("soundgate: all checks passed")
  exit(0)
}
fputs("soundgate: \(failed) failed\n", stderr)
exit(1)
