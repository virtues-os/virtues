import AppIntents
import SwiftUI
import WidgetKit

/// The Virtues widget: the Lock Screen card's circle, words and button
/// (RecordingCard in RecordingActivity.swift), on the Home Screen and as
/// Lock Screen widgets.
///
/// Small is the card stacked; medium adds today as a strip; large adds the
/// pause lengths and one line on how current your server is. Like the card,
/// it shows state and the action, never anything about the day.
///
/// It runs in this extension's process and never touches the box or the
/// outbox. It reads what the app writes into the App Group: the recorder's
/// state, heartbeat and today's stretches (defaults; MARK: Override and
/// MARK: Today's stretches in the audio plugin's Audio.swift) and the upload
/// snapshot (`uploads.json`, reach/src/widget.rs).
///
/// A recorder that dies cannot say so, so each timeline carries an entry
/// `staleAfter` past the last heartbeat that reads "Virtues stopped".
/// While the app is alive the heartbeat moves every minute and the widget's
/// own refresh replaces that entry before it shows. Tapping the widget opens
/// the app, and opening it is the one thing that can restart the mic.
struct RecordingWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: RecordingShared.widgetKind, provider: StatusProvider()) { entry in
      StatusView(entry: entry)
    }
    .configurationDisplayName("Recording")
    .description("See whether Virtues is recording, and pause or resume it.")
    .supportedFamilies([
      .systemSmall, .systemMedium, .systemLarge,
      .accessoryCircular, .accessoryRectangular, .accessoryInline,
    ])
  }
}

// MARK: - Timeline

struct StatusEntry: TimelineEntry {
  let date: Date
  let state: RecordingState
  let uploads: UploadSnapshot?
  /// Today's stretches, clipped to today.
  let day: [Stretch]
  /// Nothing from the recorder for `staleAfter`: it may have stopped.
  let stale: Bool
}

struct StatusProvider: TimelineProvider {
  /// Long enough that a widget refresh the system runs late does not cry
  /// wolf over a recorder that is fine (its heartbeat moves every minute).
  static let staleAfter: TimeInterval = 45 * 60
  /// Asked, not promised: the system spaces refreshes to its daily budget.
  static let refreshEvery: TimeInterval = 15 * 60

  func placeholder(in context: Context) -> StatusEntry { .preview }

  func getSnapshot(in context: Context, completion: @escaping (StatusEntry) -> Void) {
    completion(context.isPreview ? .preview : entry(at: Date()))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<StatusEntry>) -> Void) {
    let now = Date()
    let s = RecordingState.read(length: .oneHour, now: now)
    var dates = [now]
    // The moment an override runs out, and the moment silence turns stale.
    if let u = s.until, u > now { dates.append(u) }
    if let beat = s.heartbeat, beat + Self.staleAfter > now { dates.append(beat + Self.staleAfter) }
    let entries = dates.sorted().map { entry(at: $0) }
    completion(Timeline(entries: entries, policy: .after(now + Self.refreshEvery)))
  }

  private func entry(at date: Date) -> StatusEntry {
    let s = RecordingState.read(length: .oneHour, now: date)
    let silent = s.heartbeat.map { date.timeIntervalSince($0) >= Self.staleAfter } ?? false
    let stale = s.enabled && !s.carPlay && silent
    return StatusEntry(
      date: date, state: s, uploads: UploadSnapshot.read(),
      day: Stretch.today(at: date, heartbeat: stale ? nil : s.heartbeat), stale: stale)
  }
}

// MARK: - Today

/// One run of kept or muted audio. A gap is the absence of one.
struct Stretch: Identifiable {
  let start: Date
  let end: Date
  let kept: Bool
  var id: Double { start.timeIntervalSince1970 }

  /// Today's stretches from the recorder's log, clipped to local midnight.
  /// The open stretch (the one the heartbeat is still extending) is drawn up
  /// to `date`, because the recorder writes it at most once a minute.
  static func today(at date: Date, heartbeat: Date?) -> [Stretch] {
    let midnight = Calendar.current.startOfDay(for: date)
    guard
      let str = UserDefaults(suiteName: RecordingShared.appGroup)?
        .string(forKey: RecordingShared.stretchesKey),
      let data = str.data(using: .utf8),
      let rows = (try? JSONSerialization.jsonObject(with: data)) as? [[Double]]
    else { return [] }
    var out: [Stretch] = []
    for (i, r) in rows.enumerated() where r.count == 3 {
      var end = Date(timeIntervalSince1970: r[1])
      if i == rows.count - 1, let beat = heartbeat, abs(beat.timeIntervalSince(end)) < 120 {
        end = max(end, date)
      }
      let start = max(Date(timeIntervalSince1970: r[0]), midnight)
      end = min(end, date)
      if end > start { out.append(Stretch(start: start, end: end, kept: r[2] == 1)) }
    }
    return out
  }
}

// MARK: - Uploads

/// `uploads.json`: per stream, what is queued and when the box last took it.
struct UploadSnapshot {
  struct Stream: Identifiable {
    let id: String
    let queued: Int
    let oldest: Date?
    let delivered: Date?

    /// The device screen's names for the outbox streams.
    var name: String {
      switch id {
      case "location": return "Location"
      case "healthkit": return "Health"
      case "eventkit": return "Calendar"
      case "contacts": return "Contacts"
      case "financekit": return "Finance"
      case "microphone": return "Audio"
      case "bookmark": return "Saved links"
      default: return id.prefix(1).uppercased() + id.dropFirst()
      }
    }
  }

  /// When the snapshot was written; an empty queue is current to here.
  let at: Date
  /// The box has given no answer at all since then.
  let unreachableSince: Date?
  let streams: [Stream]

  /// Your server has everything this stream recorded before this moment.
  func through(_ s: Stream) -> Date { s.queued > 0 ? (s.oldest ?? at) : at }

  /// The least current stream sets how current your record is.
  var through: Date { streams.map(through).min() ?? at }

  static func read() -> UploadSnapshot? {
    guard
      let url = FileManager.default
        .containerURL(forSecurityApplicationGroupIdentifier: RecordingShared.appGroup)?
        .appendingPathComponent("uploads.json"),
      let data = try? Data(contentsOf: url),
      let doc = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    else { return nil }
    let date = { (v: Any?) -> Date? in
      guard let n = v as? NSNumber, n.doubleValue > 0 else { return nil }
      return Date(timeIntervalSince1970: n.doubleValue)
    }
    let rows = (doc["streams"] as? [[String: Any]] ?? []).compactMap { r -> Stream? in
      guard let id = r["stream"] as? String else { return nil }
      return Stream(
        id: id,
        queued: (r["queued"] as? NSNumber)?.intValue ?? 0,
        oldest: date(r["oldest"]),
        delivered: date(r["delivered"]))
    }
    return UploadSnapshot(
      at: date(doc["at"]) ?? Date(),
      unreachableSince: date(doc["unreachableSince"]),
      streams: rows.sorted { $0.name < $1.name })
  }
}

// MARK: - Intent

enum OverrideAction: String, AppEnum {
  case pauseQuarter
  case pauseHour
  case pauseOpen
  case recordHour
  case end

  static let typeDisplayRepresentation: TypeDisplayRepresentation = "Recording change"
  static let caseDisplayRepresentations: [OverrideAction: DisplayRepresentation] = [
    .pauseQuarter: "Pause for 15 minutes",
    .pauseHour: "Pause for 1 hour",
    .pauseOpen: "Pause until I resume",
    .recordHour: "Record for 1 hour",
    .end: "Back to your hours and places",
  ]
}

/// The buttons on the widget and the Lock Screen card. A pause or a record
/// replaces whatever override is running.
struct OverrideIntent: AppIntent {
  static let title: LocalizedStringResource = "Change recording"
  static let isDiscoverable = false

  @Parameter(title: "Change")
  var action: OverrideAction

  init() {}

  init(_ action: OverrideAction) {
    self.action = action
  }

  func perform() async throws -> some IntentResult {
    guard RecordingState.read(length: .oneHour).enabled else { return .result() }
    switch action {
    case .pauseQuarter: OverrideStore.set("silence", minutes: 15)
    case .pauseHour: OverrideStore.set("silence", minutes: 60)
    case .pauseOpen: OverrideStore.set("silence", minutes: nil)
    case .recordHour: OverrideStore.set("record", minutes: 60)
    case .end: OverrideStore.clear()
    }
    return .result()
  }
}

// MARK: - Views

/// A server out of reach this long is worth a sentence; shorter is a blip.
private let unreachableNotice: TimeInterval = 30 * 60
/// A stream this far behind gets named.
private let behindNotice: TimeInterval = 2 * 3600

extension StatusEntry {
  /// This entry in the card's terms, so the widget and the card read alike.
  var cardState: RecordingActivityAttributes.ContentState {
    let s = state
    if !s.enabled {
      return .init(mode: "off", since: nil, until: nil, rule: nil, overridden: false)
    }
    if s.carPlay {
      return .init(mode: "carplay", since: nil, until: nil, rule: nil, overridden: false)
    }
    if s.override == "silence" {
      return .init(mode: "paused", since: nil, until: s.until, rule: nil, overridden: false)
    }
    if let rule = s.rule, s.override != "record" {
      return .init(mode: "muted", since: nil, until: nil, rule: rule, overridden: false)
    }
    return .init(
      mode: "recording", since: recordingSince, until: nil, rule: nil,
      overridden: s.override == "record")
  }

  /// When the current kept stretch began, while it is still running.
  private var recordingSince: Date? {
    guard let last = day.last, last.kept, date.timeIntervalSince(last.end) < 5 * 60 else {
      return nil
    }
    return last.start
  }
}

struct StatusView: View {
  @Environment(\.widgetFamily) private var family
  let entry: StatusEntry

  var body: some View {
    content.containerBackground(.background, for: .widget)
  }

  private var card: RecordingCard {
    RecordingCard(state: entry.cardState, stale: entry.stale, glass: false)
  }

  @ViewBuilder private var content: some View {
    switch family {
    case .accessoryCircular: circular
    case .accessoryRectangular: rectangular
    case .accessoryInline: Label { Text(card.title) } icon: { card.icon }
    case .systemSmall: small
    case .systemMedium: medium
    default: large
    }
  }

  // MARK: Lock Screen

  private var circular: some View {
    ZStack {
      AccessoryWidgetBackground()
      VStack(spacing: 1) {
        card.icon.font(.title3)
        Text(word).font(.system(size: 11, weight: .semibold))
      }
    }
    .widgetAccentable()
  }

  /// The circular widget's one word.
  private var word: String {
    if card.stale { return "Stopped" }
    if card.off { return "Off" }
    return card.recording ? "On" : "Paused"
  }

  private var rectangular: some View {
    VStack(alignment: .leading, spacing: 1) {
      Text(card.title).font(.headline).widgetAccentable()
      card.detail.font(.caption).foregroundStyle(.secondary)
    }
    .lineLimit(1)
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  // MARK: Home Screen

  private var small: some View {
    VStack(alignment: .leading, spacing: 0) {
      card.circle(size: 44)
      Spacer(minLength: 6)
      card.lines
      card.action(fill: true).padding(.top, 10)
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
  }

  private var row: some View {
    HStack(spacing: 12) {
      card.circle(size: 50)
      card.lines
      Spacer(minLength: 8)
      card.button
    }
  }

  private var medium: some View {
    VStack(alignment: .leading, spacing: 0) {
      row
      Spacer(minLength: 8)
      DayView(day: entry.day, now: entry.date)
    }
  }

  private var large: some View {
    VStack(alignment: .leading, spacing: 0) {
      row
      DayView(day: entry.day, now: entry.date).padding(.top, 18)
      Spacer(minLength: 12)
      choices
      uploadLine
        .font(.footnote)
        .foregroundStyle(.secondary)
        .lineLimit(1)
        .padding(.top, 14)
    }
  }

  /// The pause lengths, while recording or paused. Paused, a choice
  /// replaces the running pause.
  @ViewBuilder private var choices: some View {
    let mode = entry.cardState.mode
    if !entry.stale, mode == "recording" || mode == "paused" {
      VStack(alignment: .leading, spacing: 8) {
        Text(mode == "paused" ? "Pause longer" : "Pause for")
          .font(.footnote)
          .foregroundStyle(.secondary)
        if mode == "recording" {
          HStack(spacing: 8) {
            card.pill("15 min", .pauseQuarter, filled: false, fill: true)
            card.pill("1 hour", .pauseHour, filled: false, fill: true)
          }
          card.pill("Until I resume", .pauseOpen, filled: false, fill: true)
        } else {
          HStack(spacing: 8) {
            card.pill("1 hour", .pauseHour, filled: false, fill: true)
            card.pill("Until I resume", .pauseOpen, filled: false, fill: true)
          }
        }
      }
    }
  }

  /// How current your server is, or the stream that is behind.
  private var uploadLine: Text {
    guard let u = entry.uploads, !u.streams.isEmpty else {
      return Text("Upload status shows after the next sync")
    }
    if let since = u.unreachableSince, entry.date.timeIntervalSince(since) >= unreachableNotice {
      return Text("Can't reach your server since \(when(since))")
    }
    // One stream hours behind would drag "through" back for everything, so
    // the line names it instead and the rest stay current.
    let behind = u.streams.filter { entry.date.timeIntervalSince(u.through($0)) >= behindNotice }
    if let worst = behind.min(by: { u.through($0) < u.through($1) }) {
      let since = when(u.through(worst))
      return behind.count == 1
        ? Text("\(worst.name) behind since \(since)")
        : Text("\(behind.count) streams behind since \(since)")
    }
    return Text("Up to date through \(when(u.through))")
  }

  /// A time today, or a date for anything older.
  private func when(_ d: Date) -> Text {
    Calendar.current.isDate(d, inSameDayAs: entry.date)
      ? Text(d, format: .dateTime.hour().minute())
      : Text(d, format: .dateTime.month(.abbreviated).day())
  }
}

/// Today from midnight to midnight: kept is solid, muted is faint, a gap is
/// empty, and a hairline marks now.
struct DayView: View {
  let day: [Stretch]
  let now: Date

  var body: some View {
    let start = Calendar.current.startOfDay(for: now)
    let end = Calendar.current.date(byAdding: .day, value: 1, to: start) ?? start + 86_400
    let span = end.timeIntervalSince(start)
    VStack(spacing: 5) {
      GeometryReader { g in
        let w = g.size.width
        ZStack(alignment: .leading) {
          Capsule().strokeBorder(.primary.opacity(0.15), lineWidth: 0.5)
          ForEach(day) { s in
            Rectangle()
              .fill(s.kept ? AnyShapeStyle(.primary) : AnyShapeStyle(.primary.opacity(0.16)))
              .frame(width: Swift.max(1, w * s.end.timeIntervalSince(s.start) / span))
              .offset(x: w * s.start.timeIntervalSince(start) / span)
          }
          .widgetAccentable()
          Rectangle()
            .fill(.orange)
            .frame(width: 1.5)
            .offset(x: w * now.timeIntervalSince(start) / span)
        }
        .clipShape(Capsule())
      }
      .frame(height: 6)
      HStack {
        ForEach(0..<5) { i in
          if i > 0 { Spacer(minLength: 0) }
          Text(verbatim: hour(start.addingTimeInterval(Double(i) * 6 * 3600)))
        }
      }
      .font(.custom("IBMPlexMono-Regular", size: 10, relativeTo: .caption2))
      .foregroundStyle(.secondary)
    }
  }

  /// "12a", "6p": the narrow hour, without the space the formatter puts in.
  private func hour(_ d: Date) -> String {
    d.formatted(.dateTime.hour(.defaultDigits(amPM: .narrow)))
      .filter { !$0.isWhitespace }
  }
}

extension StatusEntry {
  static var preview: StatusEntry {
    let now = Date()
    let midnight = Calendar.current.startOfDay(for: now)
    return StatusEntry(
      date: now,
      state: RecordingState(
        enabled: true, override: nil, until: nil, rule: nil, length: .oneHour,
        heartbeat: now),
      uploads: UploadSnapshot(
        at: now, unreachableSince: nil,
        streams: [
          .init(id: "microphone", queued: 0, oldest: nil, delivered: now),
          .init(id: "location", queued: 0, oldest: nil, delivered: now),
          .init(id: "healthkit", queued: 0, oldest: nil, delivered: now),
        ]),
      day: [
        Stretch(start: midnight, end: midnight + 7 * 3600, kept: false),
        Stretch(start: midnight + 7 * 3600, end: now, kept: true),
      ],
      stale: false)
  }
}
