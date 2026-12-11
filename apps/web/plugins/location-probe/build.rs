// COMMANDS is the single source of truth — lockstep verifies generate_handler!
// against it and generates default.toml from it (see plugins/lockstep).
// `resume_probe` sat here without a default-set grant until 2026-08-26;
// generation from this list is what closes that gap for good.
const COMMANDS: &[&str] = &[
  "start_probe",
  "resume_probe",
  "read_rows",
  "push_status",
  "request_push",
  "take_opened_route",
  "status",
  "request_location",
  "open_settings",
  "sign_in",
];

fn main() {
  virtues_plugin_lockstep::enforce(COMMANDS);
  tauri_plugin::Builder::new(COMMANDS)
    .android_path("android")
    .ios_path("ios")
    .build();
}
