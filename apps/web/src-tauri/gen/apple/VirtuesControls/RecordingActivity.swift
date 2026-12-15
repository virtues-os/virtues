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
    /// "carplay".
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

struct RecordingCard: View {
  let state: RecordingActivityAttributes.ContentState
  let stale: Bool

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

  var icon: Image {
    Image(systemName: stale ? "mic.slash.fill" : recording ? "mic.fill" : "pause.fill")
  }

  var tint: Color { recording ? .red : .orange }

  func circle(size: CGFloat) -> some View {
    Circle()
      .fill(paper)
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
    .foregroundStyle(.white.opacity(0.72))
    .lineLimit(1)
    .minimumScaleFactor(0.85)
  }

  var title: String {
    if stale { return "Virtues stopped" }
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
  /// a place mute it. No button for CarPlay or a stopped recorder.
  @ViewBuilder var button: some View {
    if !stale {
      switch state.mode {
      case "recording":
        pill("Pause", state.overridden ? .end : .pauseHour, filled: false)
      case "paused":
        pill("Resume", .end, filled: true)
      case "muted":
        pill("Record", .recordHour, filled: false)
      default:
        EmptyView()
      }
    }
  }

  private func pill(_ label: String, _ action: OverrideAction, filled: Bool) -> some View {
    Button(intent: OverrideIntent(action)) {
      Text(label)
        .font(.system(size: 16, weight: .semibold))
        .padding(.horizontal, 16)
        .frame(height: 50)
        .background(Capsule().fill(filled ? AnyShapeStyle(.white) : AnyShapeStyle(.white.opacity(0.2))))
        .foregroundStyle(filled ? ink : .white)
    }
    .buttonStyle(.plain)
  }
}
