import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

/// The Lock Screen card: a circle with the mic or pause icon over the
/// flashlight, "Virtues recording" or "Virtues paused" beside it, and one
/// button over the camera that pauses or resumes.
///
/// The recorder starts, updates and ends it (RecordingActivity.swift in the
/// audio plugin); this draws it. It shows state and the one action, never
/// anything about the day, because anyone holding the phone can read it.
///
/// The buttons run `OverrideIntent` (RecordingWidget.swift), the widget's own
/// action, which writes the override and posts the note the recorder listens
/// for. The recorder then updates the card, so a recorder that has died
/// leaves the card unchanged and, past its stale date, reads "Virtues
/// stopped".
struct RecordingActivityAttributes: ActivityAttributes {
  /// Must match the audio plugin's copy field for field: ActivityKit decodes
  /// this in the other process.
  struct ContentState: Codable, Hashable {
    /// "recording", "paused" (by you), "muted" (your hours or a place), or
    /// "carplay". The Home Screen widget also draws "off"; the card ends
    /// instead.
    var mode: String
    var since: Date?
    var until: Date?
    var rule: String?
    var overridden: Bool
  }

  var startedAt: Date
}

struct RecordingActivityWidget: Widget {
  var body: some WidgetConfiguration {
    ActivityConfiguration(for: RecordingActivityAttributes.self) { context in
      RecordingCard(state: context.state, stale: context.isStale)
        .activityBackgroundTint(.clear)
        .activitySystemActionForegroundColor(.white)
    } dynamicIsland: { context in
      let card = RecordingCard(state: context.state, stale: context.isStale)
      return DynamicIsland {
        DynamicIslandExpandedRegion(.leading) { card.circle(size: 44) }
        DynamicIslandExpandedRegion(.center) { card.lines }
        DynamicIslandExpandedRegion(.trailing) { card.button }
      } compactLeading: {
        card.icon.foregroundStyle(card.tint)
      } compactTrailing: {
        card.compactDetail
      } minimal: {
        card.icon.foregroundStyle(card.tint)
      }
    }
  }
}

/// The colors of the app icon's ground and the accent.
private let paper = Color(red: 0.984, green: 0.980, blue: 0.969)
private let claret = Color(red: 0.541, green: 0.169, blue: 0.227)
private let ink = Color(red: 0.114, green: 0.141, blue: 0.200)

/// The card's parts, shared by the Lock Screen card and the Home Screen
/// widget (RecordingWidget.swift). `glass` is the Lock Screen's dark card;
/// off it, the parts take the widget's own light or dark background.
struct RecordingCard: View {
  let state: RecordingActivityAttributes.ContentState
  let stale: Bool
  var glass = true

  var body: some View {
    HStack(spacing: 12) {
      circle(size: 50)
      lines
      Spacer(minLength: 8)
      button
    }
    .padding(10)
    .background(Capsule().fill(Color.black.opacity(0.42)))
    // Draws the card in from the system's edge so the circle and the button
    // sit over the flashlight and camera buttons.
    .padding(.horizontal, 18)
    .padding(.vertical, 6)
  }

  // MARK: Pieces

  var recording: Bool { !stale && state.mode == "recording" }
  var off: Bool { !stale && state.mode == "off" }

  var icon: Image {
    Image(systemName: stale || off ? "mic.slash.fill" : recording ? "mic.fill" : "pause.fill")
  }

  var tint: Color { recording ? .red : .orange }

  func circle(size: CGFloat) -> some View {
    Circle()
      .fill(paper)
      .overlay(Circle().strokeBorder(ink.opacity(0.08), lineWidth: 1))
      .frame(width: size, height: size)
      .overlay(icon.font(.system(size: size * 0.4)).foregroundStyle(claret))
  }

  /// Both lines in one quiet style; the circle and the button carry the state.
  var lines: some View {
    VStack(alignment: .leading, spacing: 1) {
      Text(title)
      detail
    }
    .font(.system(size: 15))
    .foregroundStyle(glass ? AnyShapeStyle(.white.opacity(0.72)) : AnyShapeStyle(.secondary))
    .lineLimit(glass ? 1 : 2)
    .minimumScaleFactor(0.85)
  }

  var title: String {
    if stale { return "Virtues stopped" }
    if off { return "Virtues is off" }
    return recording ? "Virtues recording" : "Virtues paused"
  }

  @ViewBuilder var detail: some View {
    if stale {
      Text("Open Virtues to restart")
    } else {
      switch state.mode {
      case "recording":
        if let since = state.since { Text("Since ") + Text(since, style: .time) }
      case "paused":
        if let until = state.until, until > Date() {
          Text(timerInterval: Date()...until, countsDown: true) + Text(" left")
        } else {
          Text("Until you resume")
        }
      case "muted":
        Text(state.rule == "place" ? "At this place" : "By your hours")
      case "carplay":
        Text("While CarPlay is connected")
      case "off":
        Text("Turn it on in Virtues")
      default:
        EmptyView()
      }
    }
  }

  @ViewBuilder var compactDetail: some View {
    if !stale, state.mode == "paused", let until = state.until, until > Date() {
      Text(timerInterval: Date()...until, countsDown: true)
        .monospacedDigit()
        .frame(maxWidth: 44)
    }
  }

  /// Pause while recording, Resume while paused, Record while your hours or
  /// a place mute it. No button for CarPlay, off, or a stopped recorder.
  var button: some View { action() }

  @ViewBuilder func action(fill: Bool = false) -> some View {
    if !stale {
      switch state.mode {
      case "recording":
        pill("Pause", state.overridden ? .end : .pauseHour, filled: false, fill: fill)
      case "paused":
        pill("Resume", .end, filled: true, fill: fill)
      case "muted":
        pill("Record", .recordHour, filled: false, fill: fill)
      default:
        EmptyView()
      }
    }
  }

  /// One button. `filled` marks the way back to recording; `fill` stretches
  /// it across a small widget.
  func pill(_ label: String, _ action: OverrideAction, filled: Bool, fill: Bool = false)
    -> some View
  {
    Button(intent: OverrideIntent(action)) {
      Text(label)
        .font(.system(size: glass ? 16 : 15, weight: .semibold))
        .lineLimit(1)
        .minimumScaleFactor(0.8)
        .padding(.horizontal, 16)
        .frame(maxWidth: fill ? .infinity : nil)
        .frame(height: glass ? 50 : 40)
        .background(Capsule().fill(pillFill(filled)))
        .foregroundStyle(pillText(filled))
    }
    .buttonStyle(.plain)
  }

  private func pillFill(_ filled: Bool) -> AnyShapeStyle {
    switch (glass, filled) {
    case (true, true): return AnyShapeStyle(.white)
    case (true, false): return AnyShapeStyle(.white.opacity(0.2))
    case (false, true): return AnyShapeStyle(.primary)
    case (false, false): return AnyShapeStyle(.primary.opacity(0.08))
    }
  }

  private func pillText(_ filled: Bool) -> AnyShapeStyle {
    switch (glass, filled) {
    case (true, true): return AnyShapeStyle(ink)
    case (true, false): return AnyShapeStyle(.white)
    case (false, true): return AnyShapeStyle(.background)
    case (false, false): return AnyShapeStyle(.primary)
    }
  }
}
