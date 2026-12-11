use serde::de::DeserializeOwned;
use tauri::{
  plugin::{PluginApi, PluginHandle},
  AppHandle, Runtime,
};

use crate::models::*;

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_audio);

pub fn init<R: Runtime, C: DeserializeOwned>(
  _app: &AppHandle<R>,
  api: PluginApi<R, C>,
) -> crate::Result<Audio<R>> {
  #[cfg(target_os = "android")]
  let handle = api.register_android_plugin("com.virtues.audio", "AudioPlugin")?;
  #[cfg(target_os = "ios")]
  let handle = api.register_ios_plugin(init_plugin_audio)?;
  Ok(Audio(handle))
}

/// Access to the microphone collector.
pub struct Audio<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Audio<R> {
  /// Explicit opt-in: prompt for mic access, then start recording.
  pub fn enable(&self) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("enable", EmptyRequest {})
      .map_err(Into::into)
  }

  /// Toggle off: finalize the current chunk + stop; persisted.
  pub fn disable(&self) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("disable", EmptyRequest {})
      .map_err(Into::into)
  }

  /// Launch auto-resume: record only if already authorized + left enabled.
  pub fn resume(&self) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("resume", EmptyRequest {})
      .map_err(Into::into)
  }

  pub fn status(&self) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("status", EmptyRequest {})
      .map_err(Into::into)
  }

  /// Toggle the "notify me if recording stops" gap-nudge.
  pub fn set_notify(&self, enabled: bool) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setNotify", SetNotifyRequest { enabled })
      .map_err(Into::into)
  }

  /// Turn listening for the wake phrase on or off.
  pub fn set_wake_phrase(&self, enabled: bool) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setWakePhrase", SetNotifyRequest { enabled })
      .map_err(Into::into)
  }

  /// Set the quiet-hours window (minutes since local midnight; -1/-1 = off).
  pub fn set_quiet_hours(&self, start: i32, end: i32) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setQuietHours", SetQuietHoursRequest { start, end })
      .map_err(Into::into)
  }

  /// Replace the weekly mute schedule.
  pub fn set_schedule(&self, schedule: serde_json::Value) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setSchedule", SetScheduleRequest { schedule })
      .map_err(Into::into)
  }

  /// Replace the cached muted places.
  pub fn set_places(&self, places: Vec<MutedPlace>) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setPlaces", SetPlacesRequest { places })
      .map_err(Into::into)
  }

  /// Start or end the Control Center override.
  pub fn set_override(&self, mode: Option<String>, minutes: Option<u32>) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setOverride", SetOverrideRequest { mode, minutes })
      .map_err(Into::into)
  }

  /// Start dictation; words arrive over `on_event`.
  pub fn start_dictation(&self, on_event: tauri::ipc::Channel<serde_json::Value>) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("startDictation", StartDictationRequest { on_event })
      .map(|_| ())
      .map_err(Into::into)
  }

  /// Stop dictation.
  pub fn stop_dictation(&self) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("stopDictation", EmptyRequest {})
      .map(|_| ())
      .map_err(Into::into)
  }

  /// Turn talk back after the wake phrase on or off.
  pub fn set_wake_talk_back(&self, enabled: bool) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setWakeTalkBack", SetNotifyRequest { enabled })
      .map_err(Into::into)
  }

  /// Register the page's channel for wakes.
  pub fn wake_listen(&self, on_event: tauri::ipc::Channel<serde_json::Value>) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("wakeListen", StartDictationRequest { on_event })
      .map(|_| ())
      .map_err(Into::into)
  }

  /// Claim one wake for a voice session.
  pub fn wake_claim(&self, id: u64) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("wakeClaim", WakeClaimRequest { id })
      .map(|_| ())
      .map_err(Into::into)
  }

  /// Replace the greetings stored on the phone.
  pub fn set_greetings(&self, version: String, clips: Vec<String>) -> crate::Result<AudioStatus> {
    self
      .0
      .run_mobile_plugin("setGreetings", GreetingsRequest { version, clips })
      .map_err(Into::into)
  }

  /// Start a voice session; events arrive over `on_event`.
  pub fn voice_open(
    &self,
    session: serde_json::Value,
    on_event: tauri::ipc::Channel<serde_json::Value>,
  ) -> crate::Result<()> {
    let session = session.to_string();
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("voiceOpen", VoiceOpenRequest { session, on_event })
      .map(|_| ())
      .map_err(Into::into)
  }

  /// Answer one tool call of the voice session.
  pub fn voice_tool_result(&self, call_id: String, name: String, output: String) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("voiceToolResult", VoiceToolResultRequest { call_id, name, output })
      .map(|_| ())
      .map_err(Into::into)
  }

  /// Have the voice session say `text`.
  pub fn voice_tell(&self, text: String) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("voiceTell", VoiceTellRequest { text })
      .map(|_| ())
      .map_err(Into::into)
  }

  /// End the voice session.
  pub fn voice_close(&self) -> crate::Result<()> {
    self
      .0
      .run_mobile_plugin::<serde_json::Value>("voiceClose", EmptyRequest {})
      .map(|_| ())
      .map_err(Into::into)
  }
}
