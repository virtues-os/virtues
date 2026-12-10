use tauri::{command, AppHandle, Runtime};

use crate::models::*;
use crate::AudioExt;
use crate::Result;

/// Explicit "Enable" opt-in: prompts for microphone access, then starts
/// recording ambient audio in fixed-length chunks.
#[command]
pub(crate) async fn enable<R: Runtime>(app: AppHandle<R>) -> Result<AudioStatus> {
  app.audio().enable()
}

/// Turn the collector off (the This-device toggle / pause): finalize the current
/// chunk and stop recording. Persisted — a relaunch won't auto-resume.
#[command]
pub(crate) async fn disable<R: Runtime>(app: AppHandle<R>) -> Result<AudioStatus> {
  app.audio().disable()
}

/// Launch auto-resume: start recording only if already authorized AND left
/// enabled; never prompts.
#[command]
pub(crate) async fn resume<R: Runtime>(app: AppHandle<R>) -> Result<AudioStatus> {
  app.audio().resume()
}

#[command]
pub(crate) async fn status<R: Runtime>(app: AppHandle<R>) -> Result<AudioStatus> {
  app.audio().status()
}

/// Toggle the "notify me if recording stops" gap-nudge (default on).
#[command]
pub(crate) async fn set_notify<R: Runtime>(
  app: AppHandle<R>,
  enabled: bool,
) -> Result<AudioStatus> {
  app.audio().set_notify(enabled)
}

/// Turn listening for the wake phrase ("Hey Virtues") on or off (default on).
#[command]
pub(crate) async fn set_wake_phrase<R: Runtime>(
  app: AppHandle<R>,
  enabled: bool,
) -> Result<AudioStatus> {
  app.audio().set_wake_phrase(enabled)
}

/// Set the quiet-hours window (minutes since local midnight; -1/-1 = off).
/// Mute-don't-release: the capture graph stays armed, chunk writing pauses.
#[command]
pub(crate) async fn set_quiet_hours<R: Runtime>(
  app: AppHandle<R>,
  start: i32,
  end: i32,
) -> Result<AudioStatus> {
  app.audio().set_quiet_hours(start, end)
}

/// Replace the weekly mute schedule (see `SetScheduleRequest`). Mute-don't-
/// release, like quiet hours: the graph stays armed, chunk writing pauses.
#[command]
pub(crate) async fn set_schedule<R: Runtime>(
  app: AppHandle<R>,
  schedule: serde_json::Value,
) -> Result<AudioStatus> {
  app.audio().set_schedule(schedule)
}

/// Replace the cached muted places (copied from the box's `wiki_places`).
#[command]
pub(crate) async fn set_places<R: Runtime>(
  app: AppHandle<R>,
  places: Vec<MutedPlace>,
) -> Result<AudioStatus> {
  app.audio().set_places(places)
}

/// Start or end the override the Control Center control sets: `mode`
/// "silence" or "record" for `minutes` (None = open-ended), or no mode to end
/// it. Mute-don't-release, so the mic stays on either way.
#[command]
pub(crate) async fn set_override<R: Runtime>(
  app: AppHandle<R>,
  mode: Option<String>,
  minutes: Option<u32>,
) -> Result<AudioStatus> {
  app.audio().set_override(mode, minutes)
}

/// Dictate into the composer with Apple's on-device speech recognizer. Words
/// arrive over `on_event` as `{text, final}`; the command returns once
/// listening has started, or fails with a sentence the page can show.
#[command]
pub(crate) async fn start_dictation<R: Runtime>(
  app: AppHandle<R>,
  on_event: tauri::ipc::Channel<serde_json::Value>,
) -> Result<()> {
  app.audio().start_dictation(on_event)
}

/// Stop listening. The last words and `final: true` follow on the channel.
#[command]
pub(crate) async fn stop_dictation<R: Runtime>(app: AppHandle<R>) -> Result<()> {
  app.audio().stop_dictation()
}

/// Turn talk back after the wake phrase on or off (default off): a wake opens
/// a live voice session.
#[command]
pub(crate) async fn set_wake_talk_back<R: Runtime>(
  app: AppHandle<R>,
  enabled: bool,
) -> Result<AudioStatus> {
  app.audio().set_wake_talk_back(enabled)
}

/// The page's channel for wakes it may answer out loud. Each arrives as
/// `{ type: "wake", id }`, and the page claims it with `wake_claim`.
#[command]
pub(crate) async fn wake_listen<R: Runtime>(
  app: AppHandle<R>,
  on_event: tauri::ipc::Channel<serde_json::Value>,
) -> Result<()> {
  app.audio().wake_listen(on_event)
}

/// The page is opening a voice session for wake `id`.
#[command]
pub(crate) async fn wake_claim<R: Runtime>(app: AppHandle<R>, id: u64) -> Result<()> {
  app.audio().wake_claim(id)
}

/// Store the greetings your server wrote (audio files, base64), played the
/// moment you pause after the wake phrase.
#[command]
pub(crate) async fn set_greetings<R: Runtime>(
  app: AppHandle<R>,
  version: String,
  clips: Vec<String>,
) -> Result<AudioStatus> {
  app.audio().set_greetings(version, clips)
}

/// Start a live voice session with what `POST /api/voice/session` returned.
/// The phone opens the gateway's socket, streams the microphone and plays
/// the model's voice; events arrive over `on_event` in the shape of the web's
/// `TransportEvent`. Returns once the socket is open, or fails with a
/// sentence the page can show.
#[command]
pub(crate) async fn voice_open<R: Runtime>(
  app: AppHandle<R>,
  session: serde_json::Value,
  on_event: tauri::ipc::Channel<serde_json::Value>,
) -> Result<()> {
  app.audio().voice_open(session, on_event)
}

/// Answer a tool call the voice session reported.
#[command]
pub(crate) async fn voice_tool_result<R: Runtime>(
  app: AppHandle<R>,
  call_id: String,
  name: String,
  output: String,
) -> Result<()> {
  app.audio().voice_tool_result(call_id, name, output)
}

/// Have the voice session say something it was not asked for in this turn.
#[command]
pub(crate) async fn voice_tell<R: Runtime>(app: AppHandle<R>, text: String) -> Result<()> {
  app.audio().voice_tell(text)
}

/// End the voice session. An `ended` event follows on the channel.
#[command]
pub(crate) async fn voice_close<R: Runtime>(app: AppHandle<R>) -> Result<()> {
  app.audio().voice_close()
}
