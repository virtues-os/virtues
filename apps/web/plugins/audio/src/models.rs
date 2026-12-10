use serde::{Deserialize, Serialize};

/// Start dictation. Swift sends `{text, final}` over `on_event` as words
/// are heard, then `final: true` when the session is over.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDictationRequest {
  pub on_event: tauri::ipc::Channel<serde_json::Value>,
}

/// Start a voice session. `session` is the session route's answer as JSON
/// text, which Swift parses as it is: its `tools` are passed to the gateway
/// unchanged.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceOpenRequest {
  pub session: String,
  pub on_event: tauri::ipc::Channel<serde_json::Value>,
}

/// Answer one tool call of a voice session.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceToolResultRequest {
  pub call_id: String,
  pub name: String,
  pub output: String,
}

/// Text for the voice session to say.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct VoiceTellRequest {
  pub text: String,
}

/// Claim one wake for a voice session (`WakeTalk.swift`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct WakeClaimRequest {
  pub id: u64,
}

/// The greetings your server wrote: a version and the audio files, base64.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct GreetingsRequest {
  pub version: String,
  pub clips: Vec<String>,
}

/// Empty payload for the mobile-plugin calls.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct EmptyRequest {}

/// Toggle the "notify me if recording stops" gap-nudge, or the wake phrase.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SetNotifyRequest {
  pub enabled: bool,
}

/// Start or end the Control Center override (mute-don't-release). `mode` is
/// "silence" or "record"; None ends the override. `minutes` None = open-ended.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SetOverrideRequest {
  pub mode: Option<String>,
  pub minutes: Option<u32>,
}

/// Quiet-hours window, minutes since local midnight; -1/-1 = off. The window
/// mutes chunk writing while the capture graph stays armed (mute-don't-release).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SetQuietHoursRequest {
  pub start: i32,
  pub end: i32,
}

/// The weekly mute schedule. `default_muted` is what happens outside every
/// window; a window inverts it. `false` + 22:00→07:00 is quiet hours; `true` +
/// 09:00→17:00 on weekdays is record-at-work-only. Windows are `[start, end]`
/// in minutes since local midnight, `start > end` wraps midnight. Days are
/// `mon`..`sun`. Carried as an opaque JSON document: the phone owns the shape
/// and evaluates it; Rust only relays it.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SetScheduleRequest {
  pub schedule: serde_json::Value,
}

/// The muted places, copied from the box's `wiki_places` rows with
/// `is_audio_muted`. The phone caches them so the gate runs offline; this is
/// a copy, never the authority. Each entry: `{id, name, lat, lon, radius_m}`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SetPlacesRequest {
  pub places: Vec<MutedPlace>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutedPlace {
  pub id: String,
  pub name: String,
  pub lat: f64,
  pub lon: f64,
  pub radius_m: f64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioStatus {
  /// Microphone permission has been granted. Deliberately required — no serde
  /// default: a Swift resolve missing it must fail loudly, not read back as a
  /// de-authorized mic. Every command resolves the full shape.
  pub authorized: bool,
  /// The microphone permission: `granted`, `denied` or `not_determined` —
  /// `authorized` with its two false cases told apart, since only `denied`
  /// needs Settings. `unavailable` on desktop. Absent on a native build that
  /// predates it.
  #[serde(default)]
  pub mic: Option<String>,
  /// The person left recording on. Stays true through a call, an
  /// interruption or a CarPlay pause, when `recording` is false. Same
  /// absence rule as `mic`.
  #[serde(default)]
  pub enabled: Option<bool>,
  /// The recorder is running (a chunk is actively being captured). Required
  /// for the same reason as `authorized`.
  pub recording: bool,
  /// The gap-nudge notification is enabled (default true).
  #[serde(default)]
  pub notify: bool,
  /// The phone listens for the wake phrase ("Hey Virtues"). Absent on a
  /// native build that predates it.
  #[serde(default)]
  pub wake_phrase: Option<bool>,
  /// A wake opens a live voice session. Absent on a native build that predates it.
  #[serde(default)]
  pub wake_talk_back: Option<bool>,
  /// The version of the greetings stored on the phone. Absent when none are.
  #[serde(default)]
  pub greetings_version: Option<String>,
  /// Quiet-hours window in minutes since local midnight. Only the `status`
  /// command reports these; None elsewhere (and on desktop).
  #[serde(default)]
  pub quiet_start: Option<i32>,
  #[serde(default)]
  pub quiet_end: Option<i32>,
  /// Capture is paused for a reason the user did not choose — "carplay" while
  /// a car audio route is present (the session is released so the car keeps
  /// its audio). Absent when recording, off, or paused by the user.
  #[serde(default)]
  pub paused_reason: Option<String>,
  /// The weekly schedule document (see `SetScheduleRequest`). Absent on a
  /// native build that predates it — the Svelte editor keys on presence.
  /// The first cut of this field was lost to a patch that matched an older
  /// tail of this struct and silently changed nothing; the Swift side sent
  /// it all along and this layer dropped it.
  #[serde(default)]
  pub schedule: Option<serde_json::Value>,
  /// The cached muted places. Same absence rule as `schedule`.
  #[serde(default)]
  pub places: Option<Vec<MutedPlace>>,
  /// Why chunk writing is paused right now: "pause", "schedule" or "place".
  /// Absent when recording normally.
  #[serde(default)]
  pub muted_by: Option<String>,
  /// The Control Center override in force: "silence" (paused) or "record"
  /// (recording through the schedule or a place). The mic stays on either
  /// way. Absent when there is none, and on a build that predates it.
  #[serde(default, rename = "override")]
  pub override_mode: Option<String>,
  /// When the override ends, in epoch milliseconds. Absent = open-ended.
  #[serde(default)]
  pub override_until: Option<f64>,
  /// Seconds the phone has spent listening (mic open, nothing written)
  /// since local midnight. Absent on a build that predates the gate, and
  /// on desktop.
  #[serde(default)]
  pub listening_seconds: Option<i64>,
}
