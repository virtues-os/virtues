// COMMANDS is the single source of truth for this plugin's command surface:
// lockstep verifies generate_handler! against it, generates default.toml from
// it, and prunes stale permission files (see plugins/lockstep). `set_notify`
// was missing from this list for six weeks while registered everywhere else —
// the ACL refused it at runtime and the notify toggle silently died.
const COMMANDS: &[&str] = &[
  "enable",
  "disable",
  "resume",
  "status",
  "set_notify",
  "set_wake_phrase",
  "set_wake_talk_back",
  "wake_listen",
  "wake_claim",
  "set_greetings",
  "set_quiet_hours",
  "set_schedule",
  "set_places",
  "set_override",
  "start_dictation",
  "stop_dictation",
  "voice_open",
  "voice_tool_result",
  "voice_tell",
  "voice_close",
];

fn main() {
  virtues_plugin_lockstep::enforce(COMMANDS);
  tauri_plugin::Builder::new(COMMANDS).ios_path("ios").build();
}
