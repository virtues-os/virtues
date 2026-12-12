// Mobile (iOS/Android) entry point.
//
// Desktop builds the bin from src/main.rs and never compiles this file. This
// deliberately does NOT reuse the desktop `main()` (tray, self-updater,
// localhost proxy probing — all desktop-only).
//
// The mobile app is: an in-process iroh reach loopback + a webview pointed at it
// + native collectors feeding a shared upload queue. This entry wires the
// reach + location plugins and picks the launch URL.
//
// NOTE: mobile does NOT resolve its URL the way desktop does, despite what this
// comment claimed until 2026-08-05. Desktop shells to the box and renders the
// build the box serves; mobile IS the bundled SvelteKit build and uses the box
// only as a REST/WS API. That difference is the whole reason `web_bundle`
// exists — see agents/record/spa-delivery.md.

/// OTA web-bundle overlay. Lives in the lib so BOTH shells can reach it: the
/// mobile entry below, and the desktop bin via `virtues_lib::web_bundle`.
pub mod web_bundle;

/// Version of the Tauri command surface this binary exposes.
///
/// **Why this exists.** The UI and the shell are separate artifacts with
/// separate version lines. On desktop the box literally serves the JavaScript
/// that `invoke()`s commands compiled into a different binary; with OTA, the
/// box hands mobile a bundle that does the same. Nothing negotiated between
/// them, so a UI newer than its shell called a command that did not exist and
/// threw inside whatever feature needed it.
///
/// **The contract.** A bundle declares the lowest surface it can run against as
/// `minShellVersion` (apps/web/bundle-contract.json). A shell reporting less
/// than that refuses the bundle rather than loading it and failing somewhere
/// unpredictable — see `web_bundle::check_and_apply`. Within a bundle that does
/// load, `bridge.ts`'s `shellSupports()` gates individual features so a missing
/// command degrades visibly instead of throwing.
///
/// **Bump this** when you add a command the UI may require, or change an
/// existing command's arguments or return shape. Do NOT bump for internal
/// changes that leave the surface identical — the number tracks the contract,
/// not the code. Raising `minShellVersion` to match strands every client that
/// has not updated its native app, so raise that only when the UI genuinely
/// cannot run on the older surface.
///
/// | v | change |
/// |---|---|
/// | 1 | baseline: the surface as of 2026-08-05 |
/// | 2 | `ota_check_now` — lets the UI trigger an update check on foreground |
/// | 3 | `update_state_cmd` / `apply_update_cmd` — the app updater's state and
/// |   | apply, for the sidebar's "Relaunch to X" chip (desktop-only commands;
/// |   | mobile at 3 still rejects them and the UI treats that as silence) |
/// | 4 | `check_app_update_cmd` — manual check trigger for This Mac's ledger |
/// | 5 | `reach|improv_owner_claim`, since removed with the hardware setup
/// |   | path; the number stays taken |
/// | 6 | `reach|reach_rehome`, since removed with the hardware setup path;
/// |   | the number stays taken |
/// | 7 | `recheck_collector` — make the Mac collector re-check its permissions
/// |   | now (SIGUSR1); `get_collector_status` gains `safari_library` |
/// |   | On iOS, same release: `location-probe|status`, `|request_location`
/// |   | (resolves on the person's answer), `|open_settings`; audio and health
/// |   | `status` gain `mic`/`enabled` and `permission` (Setup's Connections) |
/// | 8 | `bundle_update_ready` on both shells, and `ota_check_now` on the Mac:
/// |   | a staged UI bundle applies by reloading while hidden, each page load
/// |   | pinned to one bundle (`checkForNewUi` in `routes/(app)/+layout.svelte`, agents/record/local-ui.md) |
/// | 9 | a shell that can run a bundle the box serves: overlay files typed by
/// |   | extension, and only a navigation starts a page load. Below 9 every new
/// |   | chunk was served as `text/html` and the bundle booted white |
/// | 10 | `browser_login` (desktop) — log in to a source in a window of the
/// |   | app's own and hand back its cookie jar (`browser.rs`); the connect form
/// |   | offers "Log in" only at 10 and keeps the paste fields below it |
/// | 11 | `browser_pane_open` / `_bounds` / `_go` / `_agent` (desktop; the Mac
/// |   | implements them): the Browser is a pane beside the app's view, and on
/// |   | the Mac `browser_login` opens there instead of a window of its own |
/// | 12 | `start_dictation` (desktop; the Mac implements it): the composer's
/// |   | mic button starts the system's dictation in the focused field |
/// | 13 | `connect_agent` (desktop): pair an AI agent's MCP bridge as a device
/// |   | of its own; the bridge is this binary run as `mcp --name <name>` |
/// | 14 | `location-probe|sign_in` (iOS): a service's sign-in opens in Apple's
/// |   | sign-in sheet over the app instead of in Safari (`SignInSheet.swift`) |
/// | 15 | `reach|owner_proof_sign` (every shell): signs the owner proof for the
/// |   | reveal, pair, AI key and import routes (`ownerProofHeaders` in
/// |   | `$lib/api/client.ts`); `reach|reach_status` gains `problem` and
/// |   | `keyMissing` for a pairing this device has but cannot use |
/// | 16 | `close_permission_tile` (desktop; the Mac implements it): the Full
/// |   | Disk Access and Accessibility panes open with a drag tile for the
/// |   | collector, which the page closes once the grant lands |
/// | 17 | `browser_login_user_agent` (desktop): the user agent a `browser_login`
/// |   | session was made with, which the connect form sends to the server
/// |   | beside the cookies so a sync replays the session as that browser |
/// | 18 | `local_agent_stores` / `local_agent_snapshot` (desktop; Windows finds
/// |   | none): a snapshot of the chats Hermes Agent or OpenClaw keep on this
/// |   | computer, which Setup uploads through the chat import |
/// | 19 | `chatgpt_sign_in` (desktop): open the server's ChatGPT authorize URL
/// |   | in the system browser and return the `code` and `state` of OpenAI's
/// |   | redirect to `127.0.0.1:1455`, for "Use your ChatGPT plan" |
/// | 20 | `server_install_start` / `server_install_status` (desktop; the Mac
/// |   | implements them): install the Virtues server on this Mac through
/// |   | macOS's password prompt and report its progress and pairing code,
/// |   | for Setup's "This Mac, for now" (`server_install.rs`) |
/// | 21 | `finish_opening` / `move_to_applications` (desktop; the Mac plays
/// |   | them): the first launch's opening over the desktop shows the app's
/// |   | window (`opening.rs`), and its Begin moves an app opened from a disk
/// |   | image or Downloads into Applications (`app_location.rs`) |
/// | 22 | `stop_dictation` (desktop; the Mac implements it): a second ⌘D, or
/// |   | sending the message, stops the dictation `start_dictation` began |
/// | 23 | `server_install_start` takes `channel` (`stable` or `prerelease`):
/// |   | "This Mac, for now" can install an early build. An older shell
/// |   | ignores the argument and installs the released server |
/// | 24 | `plugin:audio|start_dictation` / `stop_dictation` (iOS): the phone
/// |   | composer's mic, Apple's speech recognizer run on the phone, with the
/// |   | words sent to the page over a channel as they are heard |
/// | 25 | `open_inspector` (desktop): ⌥⇧⌘I opens Web Inspector on the app's
/// |   | own window, in release builds too (the `devtools` feature) |
/// | 26 | `plugin:location-probe|take_opened_route` (iOS): the page a tapped
/// |   | notification names, which the phone shell opens
/// |   | (`NotificationTaps.swift`, `notificationTaps.ts`) |
/// | 27 | `plugin:audio|voice_open` / `voice_tool_result` / `voice_tell` /
/// |   | `voice_close` (iOS): a live voice session on the phone, with events
/// |   | sent to the page over a channel (`VoiceSession.swift`, `voice/native.ts`) |
/// | 28 | `plugin:audio|wake_listen` / `wake_claim` / `set_wake_talk_back` /
/// |   | `set_greetings` (iOS): talk back after "Hey Virtues", where a checked
/// |   | wake opens a live voice session (`WakeTalk.swift`, `voice/wake.ts`) |
/// | 29 | (iOS) the phone plays the sound that ends a voice session itself,
/// |   | so the page plays none there, and `voice_close` with no session
/// |   | open reports a start the page gave up on (`VoiceCue.swift`,
/// |   | `voice/native.ts`); `voice_request` sends a voice session's
/// |   | requests to your server over the app's own connection |
/// | 30 | `web_page` (Mac): web pages as main items, owned by the Swift
/// |   | core in `browser-core/` (`web_pages.rs`, `WebPageView.svelte`) |
///
/// `bundle-contract.json` requires 9. No shell below it has ever run a box
/// bundle (they all boot white), so requiring it strands no client: they keep
/// the UI they shipped with, which is all they ever had.
///
/// Lives here rather than in main.rs so mobile can see it: main.rs is the
/// desktop bin and is never compiled for iOS/Android.
pub const COMMAND_SURFACE_VERSION: u32 = 30;

/// What the native shell knows about itself.
///
/// Three artifacts carry three version lines — the box, the UI bundle, and this
/// binary — and until now only the first two were visible anywhere. On
/// 2026-08-05 a phone was running visibly newer UI than the Mac beside it and
/// the reason was not discoverable from either screen; it took `ssh` and a git
/// log. An update mechanism whose state cannot be read is one you cannot debug
/// when it misbehaves, so this ships before OTA is trusted, not after.
#[derive(serde::Serialize)]
pub struct ShellIdentity {
  /// This binary's version — `tauri.conf.json > version`.
  pub app_version: String,
  /// The command contract this binary exposes; see [`COMMAND_SURFACE_VERSION`].
  pub command_surface: u32,
  /// Content hash of the active OTA bundle, or `None` for the build baked into
  /// the app. The NEXT page load serves this; it differs from
  /// `serving_bundle` while an applied update waits for a reload.
  pub active_bundle: Option<String>,
  /// Content hash of the bundle THIS page loaded from, or `None` for the baked
  /// build. This is the bit the SPA cannot know about itself.
  pub serving_bundle: Option<String>,
  /// What the last update check concluded, or `None` if none has run.
  ///
  /// Carries the refusal case especially: a shell too old for the bundle the
  /// box offers stays on its baked build *correctly*, but with nothing on
  /// screen that is indistinguishable from OTA being broken or unconfigured.
  pub last_check: Option<serde_json::Value>,
}

/// Collect [`ShellIdentity`]. Shared so the desktop bin and the mobile entry
/// answer identically — a diagnostic that differs by platform is worse than
/// none.
pub fn shell_identity<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> ShellIdentity {
  ShellIdentity {
    app_version: app.package_info().version.to_string(),
    command_surface: COMMAND_SURFACE_VERSION,
    active_bundle: ui_data_dir(app)
      .and_then(|d| web_bundle::active_bundle_id(&d)),
    serving_bundle: ui_data_dir(app)
      .and_then(|d| web_bundle::serving_bundle_id(&d)),
    last_check: ui_data_dir(app)
      .and_then(|d| web_bundle::last_outcome(&d)),
  }
}

// Appearance bridge: the SPA's themes are user-picked (not system-driven), so
// the iOS status bar can't ride the system light/dark mode — a dark theme on a
// light-mode phone gets an invisible clock. tao's window.set_theme() is a no-op
// on iOS, so flip UIWindow.overrideUserInterfaceStyle ourselves; the status
// bar, keyboard, and native sheets then all resolve from the app theme's
// darkness. Called by the SPA on startup and on every theme change.
#[cfg(target_os = "ios")]
#[tauri::command]
fn set_appearance(app: tauri::AppHandle, dark: bool) {
  let _ = app.run_on_main_thread(move || unsafe {
    use objc2::{class, msg_send, runtime::AnyObject};
    let ui_app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
    let windows: *mut AnyObject = msg_send![ui_app, windows];
    let count: usize = msg_send![windows, count];
    // UIUserInterfaceStyle: 1 = light, 2 = dark.
    let style: isize = if dark { 2 } else { 1 };
    for i in 0..count {
      let w: *mut AnyObject = msg_send![windows, objectAtIndex: i];
      let _: () = msg_send![w, setOverrideUserInterfaceStyle: style];
    }
  });
}

// Android resolves the theme through the webview alone; accept and ignore so
// the SPA can call unconditionally on mobile.
#[cfg(all(mobile, not(target_os = "ios")))]
#[tauri::command]
fn set_appearance(_dark: bool) {}

/// Mobile's half of the OTA contract. Mirrors the desktop commands of the same
/// names in main.rs — the SPA calls these without knowing which shell it is in,
/// so both must exist and agree.
#[cfg(mobile)]
#[tauri::command]
fn command_surface_version() -> u32 {
  COMMAND_SURFACE_VERSION
}

/// See `shell_identity_cmd` in main.rs — same command, same shape, both
/// platforms, so a diagnostic never differs by where it is read.
#[cfg(mobile)]
#[tauri::command]
fn shell_identity_cmd(app: tauri::AppHandle) -> ShellIdentity {
  shell_identity(&app)
}

/// See `bundle_boot_ok` in main.rs: a staged bundle is only kept once the UI it
/// contains has actually rendered.
#[cfg(mobile)]
#[tauri::command]
fn bundle_boot_ok(app: tauri::AppHandle) {
  confirm_page_load(&app);
}

/// See `bundle_update_ready` in main.rs.
#[cfg(mobile)]
#[tauri::command]
fn bundle_update_ready(app: tauri::AppHandle) -> bool {
  update_ready(&app)
}

/// Where this app keeps its own copy of the UI (web_bundle.rs): the app's
/// data dir, or a folder of its own under a dev profile (`VIRTUES_PROFILE`).
/// A profile pairs with a bench box, and that box's UI bundles must never
/// become the real app's.
pub fn ui_data_dir<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<std::path::PathBuf> {
  use tauri::Manager;
  let dir = app.path().app_data_dir().ok()?;
  Some(match tauri_plugin_reach::profile() {
    Some(p) => dir.join("profiles").join(p),
    None => dir,
  })
}

/// The page rendered: confirm the bundle it was pinned to at load. The shell's
/// own record (`web_bundle::serving_bundle_id`), never the page's claim, and
/// never the active pointer, which a background check may already have moved to
/// a bundle this page never ran. Shared by both shells' `bundle_boot_ok`.
pub fn confirm_page_load<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
  if let Some(dir) = ui_data_dir(app) {
    web_bundle::confirm_page_load(&dir);
  }
}

/// Is a newer UI bundle staged since this page loaded? The SPA asks when it is
/// hidden, and reloads if so (`checkForNewUi` in `routes/(app)/+layout.svelte`). Shared by both shells'
/// `bundle_update_ready`.
pub fn update_ready<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
  ui_data_dir(app)
    .map(|d| web_bundle::update_ready(&d))
    .unwrap_or(false)
}

/// Check for a new bundle now, at the UI's request.
///
/// The launch-time check is not enough on its own: this app stays alive for
/// days (the mic session is also the background keepalive), so a phone that is
/// never cold-started would never check again. The UI calls this when it comes
/// back to the foreground.
///
/// The requests a voice session makes, under `/api`.
#[cfg(mobile)]
const VOICE_PATHS: &[&str] = &[
  "/voice/session",
  "/voice/ask",
  "/voice/wait",
  "/voice/steps",
  "/voice/transcript",
];

#[cfg(mobile)]
const VOICE_NOT_REACHED: &str = "Your server didn't answer. Try again in a moment.";

/// How long one voice request keeps the endpoint up. Longer than the longest
/// request, and long enough that a conversation with a request every minute
/// or two never waits for a dial.
#[cfg(mobile)]
const VOICE_HOLD: std::time::Duration = std::time::Duration::from_secs(180);

/// A line for the phone's diagnostics log (`virtues_diag_note`, in the
/// location plugin's Swift).
#[cfg(target_os = "ios")]
fn diag_note(line: &str) {
  extern "C" {
    fn virtues_diag_note(text: *const std::ffi::c_char);
  }
  if let Ok(text) = std::ffi::CString::new(line) {
    unsafe { virtues_diag_note(text.as_ptr()) }
  }
}

#[cfg(all(mobile, not(target_os = "ios")))]
fn diag_note(_line: &str) {}

/// One of a voice session's requests, sent by the app over its own
/// connection to your server.
///
/// The page's `fetch` goes to the reach loopback, and in the background the
/// reach plugin parks the endpoint behind it between uploads, so the page's
/// request gets no answer on a locked phone. The app itself keeps running
/// there for the recorder. "Hey Virtues" on a locked phone needs the session
/// request to get through, and a conversation on a locked phone needs the
/// assistant's requests to. So this builds the connection when it is parked,
/// and each request holds it up for `VOICE_HOLD`. The request that saves the
/// transcript is a session's last, and lets the endpoint park again.
///
/// Answers `{status, body}` for the page to read as it reads a `fetch`. An
/// error is a sentence for the person.
#[cfg(mobile)]
#[tauri::command]
async fn voice_request(
  app: tauri::AppHandle,
  path: String,
  body: serde_json::Value,
) -> Result<serde_json::Value, String> {
  use tauri_plugin_reach::ReachExt;
  if !VOICE_PATHS.contains(&path.as_str()) {
    return Err(format!("{path} is not a voice request."));
  }
  // Only the request that starts a session is logged: the others repeat.
  let starts = path == "/voice/session";
  let ends = path == "/voice/transcript";
  tauri_plugin_reach::hold_endpoint(VOICE_HOLD);
  let asked = std::time::Instant::now();
  let Some(client) = app.reach().client_now().await else {
    if starts {
      diag_note(&format!(
        "audio: voice: no connection to your server for the session request after {:.1}s",
        asked.elapsed().as_secs_f32()
      ));
    }
    return Err(VOICE_NOT_REACHED.into());
  };
  let dialed = asked.elapsed().as_secs_f32();
  let body = body.to_string();
  let raw = format!(
    "POST /api{path} HTTP/1.1\r\nHost: box\r\nContent-Type: application/json\r\n\
     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
    body.len()
  );
  let answer = client
    .request(raw.as_bytes())
    .await
    .and_then(|bytes| virtues_reach_client::http::parse_response(&bytes));
  let took = asked.elapsed().as_secs_f32();
  if ends {
    tauri_plugin_reach::release_endpoint().await;
  }
  match answer {
    Ok(reply) => {
      if starts {
        diag_note(&format!(
          "audio: voice: your server answered the session request with {} in {took:.1}s ({dialed:.1}s to connect)",
          reply.status
        ));
      }
      // An answer with no JSON in it has no body to pass on.
      let body = serde_json::from_slice::<serde_json::Value>(&reply.body).unwrap_or(serde_json::Value::Null);
      Ok(serde_json::json!({ "status": reply.status, "body": body }))
    }
    Err(e) => {
      if starts {
        diag_note(&format!("audio: voice: the session request failed after {took:.1}s: {e:#}"));
      }
      Err(VOICE_NOT_REACHED.into())
    }
  }
}

/// Returns immediately; the work runs on its own thread so a slow or
/// unreachable box cannot block the webview.
#[cfg(mobile)]
#[tauri::command]
fn ota_check_now(app: tauri::AppHandle) {
  let handle = app.clone();
  std::thread::spawn(move || ota_check(&handle));
}

/// Ask the box for a newer bundle and apply it if this shell can run it.
///
/// Runs off the launch path and never swaps the bundle the open page is
/// serving: each page load is pinned to its bundle (web_bundle.rs, "The bundle
/// a page load serves from"), so an applied bundle takes effect at the NEXT
/// page load, where `resolve_pending` is watching it. The SPA reloads while
/// hidden to get there (`checkForNewUi` in `routes/(app)/+layout.svelte`). Shared by both shells.
///
/// Every outcome is recorded (`record_outcome`) because this runs on a
/// background thread: by the time anyone looks at a screen the result is
/// otherwise gone, and a shell silently refusing every bundle looks exactly
/// like OTA never being configured.
pub fn ota_check<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
  use std::sync::atomic::{AtomicBool, Ordering};
  // One check at a time. The launch check and a foreground `ota_check_now`
  // can overlap (a download takes up to 30s), and two would unpack into the
  // same staging directory and tear each other's files. The second one is
  // simply skipped: the first is already asking the same question.
  static CHECKING: AtomicBool = AtomicBool::new(false);
  if CHECKING.swap(true, Ordering::SeqCst) {
    return;
  }
  struct Done;
  impl Drop for Done {
    fn drop(&mut self) {
      CHECKING.store(false, Ordering::SeqCst);
    }
  }
  let _done = Done;
  let Some(dir) = ui_data_dir(app) else { return };
  let baked = baked_bundle_version(app);
  match web_bundle::check_and_apply(&dir, COMMAND_SURFACE_VERSION, baked.as_deref()) {
    Ok(outcome) => {
      match &outcome {
        web_bundle::Outcome::Applied { content_hash } => {
          eprintln!("[ota] staged bundle {content_hash}; active at the next page load")
        }
        web_bundle::Outcome::ShellTooOld { needs, have } => eprintln!(
          "[ota] box bundle needs shell surface {needs}, this app has {have} — \
           staying on the bundled build until the app is updated"
        ),
        web_bundle::Outcome::DevBuild => {
          eprintln!("[ota] this app's UI is a dev build; not taking the box's")
        }
        _ => {}
      }
      web_bundle::record_outcome(&dir, &outcome);
    }
    Err(e) => {
      eprintln!("[ota] check failed (harmless, will retry): {e}");
      web_bundle::record_check_error(&dir, &e);
    }
  }
}

/// The `version` of the UI build compiled into THIS binary, read off the
/// manifest that build stamped for itself.
///
/// Read rather than asserted. `.virtues-bundle.json` is written by
/// `apps/web/scripts/write-bundle-manifest.mjs` into the build that
/// `scripts/bake-desktop-ui.sh` copies to each app's `frontendDist`
/// (`build-ios`, `build-desktop`), so the asset resolver hands
/// back the binary's own copy of exactly the document the box serves at
/// `/api/web-bundle/version`. Baking the version into Rust separately would be
/// a second number to keep in step, and the delivery plan's fourth invariant is
/// that no component asserts a fact it did not observe.
///
/// `None` when the manifest is missing — a build whose SPA was never stamped.
pub fn baked_bundle_version<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<String> {
  let asset = app.asset_resolver().get(".virtues-bundle.json".into())?;
  web_bundle::Manifest::parse(&String::from_utf8_lossy(&asset.bytes)).map(|m| m.version)
}

/// Answer one request on the `virtues://` scheme: the app's own copy of the UI.
///
/// Shared by both shells (the phone since it was built; the Mac since
/// 2026-09-29, agents/record/local-ui.md), so the two can never serve the
/// app two different ways. Airlock pages from the binary; then the page's
/// pinned overlay bundle; then the build baked into the binary.
///
/// A custom scheme rather than Tauri's own `tauri://` because Tauri owns that
/// one and gives no hook to intercept it. On the phone the cost was a one-time
/// origin change (`tauri://localhost` → `virtues://localhost`), which emptied
/// its IndexedDB once. That is a cache, not data: pages persist server-side in
/// `app_pages.yjs_state` and re-sync on connect. From here the origin never
/// moves again, so applying a bundle can never cost a user their local state.
///
/// Fail-safe: every path out of the handler that is not a confirmed overlay hit
/// falls through to the baked asset. A corrupt or half-written bundle costs
/// freshness, never the UI.
pub fn serve_ui<R: tauri::Runtime>(
  app: &tauri::AppHandle<R>,
  request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {

  let path = request.uri().path().to_string();
  let baked = |p: &str| app.asset_resolver().get(p.to_string());

  let Some(resolved) = web_bundle::resolve_request_path(&path) else {
    return tauri::http::Response::builder()
      .status(400)
      .body(Vec::new())
      .unwrap();
  };

  // The box's paths are never the app's: 404, and never a page load. See
  // `web_bundle::is_backend_path`.
  if web_bundle::is_backend_path(&path) {
    return tauri::http::Response::builder()
      .status(404)
      .body(Vec::new())
      .unwrap();
  }

  // The AIRLOCK pages are served from the binary, unconditionally, and
  // checked BEFORE the overlay/baked chain — not just as its fallback.
  // These pages gate pairing and setup; they must version with the binary
  // that runs them, never with a web bundle. Lived the alternative on
  // 2026-08-11: a stale mobile-pair.html inside the SPA build output (an
  // Aug 7 fossil in apps/web/build/) shadowed the compiled-in copy, and
  // every connect-screen fix that day silently never reached the phone —
  // five rebuilds of whack-a-mole against a file nobody was serving on
  // purpose. Same doctrine as the include_bytes fallback below ("an
  // airlock must not depend on packaging"), completed: it must not be
  // OVERRIDABLE by packaging either.
  let airlock: Option<(&'static [u8], &'static str)> = match resolved.as_str() {
    "connect.html" => Some((include_bytes!("../ui/connect.html"), "text/html")),
    "probe.html" => Some((include_bytes!("../ui/probe.html"), "text/html")),
    // jsQR (Apache-2.0), vendored because the airlock has no bundler and
    // must not depend on packaging. WebKit has NEVER shipped
    // `BarcodeDetector` — it is a Chrome API, and building the scanner on
    // it meant every iPhone reported itself "too old" while the camera
    // never even started. A real decoder is the only portable answer.
    "jsqr.js" => Some((include_bytes!("../ui/jsqr.js"), "text/javascript")),
    _ => None,
  };
  if let Some((bytes, mime)) = airlock {
    return tauri::http::Response::builder()
      .status(200)
      .header("Content-Type", mime)
      .body(bytes.to_vec())
      .unwrap();
  }

  let accept = request
    .headers()
    .get(tauri::http::header::ACCEPT)
    .and_then(|v| v.to_str().ok());
  let dir = ui_data_dir(app);

  // The baked build's file at exactly this path. Tauri's resolver answers a
  // miss with `index.html` instead of nothing, so an HTML answer for a path
  // that is not HTML is a miss, not the file.
  let baked_exact = |p: &str| {
    baked(p).filter(|a| p.ends_with(".html") || !a.mime_type.starts_with("text/html"))
  };
  let exists = |p: &str| {
    dir.as_deref().is_some_and(|d| web_bundle::overlay_has(d, p)) || baked_exact(p).is_some()
  };

  // A navigation to a route whose last segment has a dot in it (a file name
  // in a Drive path) resolves to a file that does not exist. It is a route:
  // answer it with the document, as a page load.
  let mut resolved = resolved;
  if accept.is_some_and(|a| a.contains("text/html"))
    && !web_bundle::is_page_document(&resolved)
    && !exists(&resolved)
  {
    resolved = "200.html".into();
  }

  // A navigation starts a page load: settle rollback and pin this load to
  // one bundle, so every asset it requests afterwards comes from the same
  // place (web_bundle.rs, "The bundle a page load serves from").
  if web_bundle::is_page_load(&resolved, accept) {
    if let Some(dir) = &dir {
      let load = web_bundle::begin_page_load(dir);
      if load.rolled_back {
        eprintln!("[ota] a staged bundle never confirmed a page load; rolled back");
      }
      #[cfg(desktop)]
      if load.unconfirmed {
        watch_boot(app.clone(), dir.clone(), load.generation);
      }
    }
  } else if web_bundle::is_page_document(&resolved) && resolved != "index.html" {
    // An extension-less path the page asked for as data: a call site that
    // should be reaching the box. Served the document, and named.
    eprintln!("[ui] {path} is not an app file; answered with 200.html (accept: {accept:?})");
  }

  // Overlay first, baked second, typed by extension either way. The baked
  // copy is looked up only on an overlay miss: the resolver decompresses it on
  // every call, and an overlay hit threw that work away.
  if let Some(bytes) = dir.as_deref().and_then(|d| web_bundle::read_from_overlay(d, &resolved)) {
    return tauri::http::Response::builder()
      .status(200)
      .header("Content-Type", web_bundle::content_type(&resolved))
      .body(bytes)
      .unwrap();
  }
  match baked_exact(&resolved) {
    Some(asset) => tauri::http::Response::builder()
      .status(200)
      .header("Content-Type", asset.mime_type)
      .body(asset.bytes)
      .unwrap(),
    None => tauri::http::Response::builder()
      .status(404)
      .body(Vec::new())
      .unwrap(),
  }
}

/// `serve_ui` as an asynchronous scheme handler, for both shells. WebKit calls
/// a synchronous handler on the main thread, so every UI file the page loaded
/// (file reads, and decompressing the built-in copy) waited behind and
/// blocked the UI. This answers from a blocking task instead.
pub fn serve_ui_async<R: tauri::Runtime>(
  app: tauri::AppHandle<R>,
  request: tauri::http::Request<Vec<u8>>,
  responder: tauri::UriSchemeResponder,
) {
  tauri::async_runtime::spawn_blocking(move || responder.respond(serve_ui(&app, &request)));
}

/// Reload a page that serves a pending bundle and has not confirmed within
/// [`web_bundle::BOOT_WATCHDOG`]. The reload is the bundle's next attempt, and
/// the last one rolls it back, so a bundle that boots white falls back to one
/// that works on its own. Without this a Mac, whose window is hidden rather
/// than closed and which is almost never relaunched, stayed white for days.
///
/// Desktop only. A phone suspends a hidden app, so a page that has not
/// confirmed there may simply not have run yet, and its next launch is the
/// next attempt anyway. A hidden Mac window is left alone for the same reason
/// and checked again later.
#[cfg(desktop)]
fn watch_boot<R: tauri::Runtime>(app: tauri::AppHandle<R>, dir: std::path::PathBuf, generation: u64) {
  use tauri::Manager;
  std::thread::spawn(move || loop {
    std::thread::sleep(web_bundle::BOOT_WATCHDOG);
    if !web_bundle::awaiting_confirmation(&dir, generation) {
      return;
    }
    let Some(window) = app.get_webview_window("main") else { return };
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
      continue;
    }
    eprintln!("[ota] the page did not confirm its bundle in time; reloading");
    let _ = window.eval("location.reload()");
    return;
  });
}

#[cfg(mobile)]
#[tauri::mobile_entry_point]
pub fn run() {
  use tauri::{WebviewUrl, WebviewWindowBuilder};
  use tauri_plugin_reach::ReachExt;

  // OTA asset protocol: every request for the UI comes through `serve_ui`.
  let builder = tauri::Builder::default()
    .plugin(tauri_plugin_reach::init())
    .register_asynchronous_uri_scheme_protocol("virtues", |ctx, request, responder| {
      serve_ui_async(ctx.app_handle().clone(), request, responder)
    });

  // The seven collectors are iOS-only: Rust shims over Swift halves, with no
  // Android counterpart yet (see Cargo.toml). Android boots reach + the webview
  // alone — a viewer. Chained conditionally rather than `cfg`-ing each line, the
  // same pattern main.rs uses for the single-instance plugin.
  #[cfg(target_os = "ios")]
  let builder = builder
    .plugin(tauri_plugin_location_probe::init())
    .plugin(tauri_plugin_health::init())
    .plugin(tauri_plugin_eventkit::init())
    .plugin(tauri_plugin_contacts::init())
    .plugin(tauri_plugin_photos::init())
    .plugin(tauri_plugin_finance::init())
    .plugin(tauri_plugin_audio::init())
    .plugin(tauri_plugin_haptics::init());

  builder
    .invoke_handler(tauri::generate_handler![
      set_appearance,
      command_surface_version,
      bundle_boot_ok,
      bundle_update_ready,
      shell_identity_cmd,
      ota_check_now,
      voice_request
    ])
    .setup(|app| {
      // Collector resume — iOS only, mirroring the plugin registrations above.
      #[cfg(target_os = "ios")]
      {
        use tauri_plugin_audio::AudioExt;
        use tauri_plugin_contacts::ContactsExt;
        use tauri_plugin_eventkit::EventKitExt;
        use tauri_plugin_finance::FinanceExt;
        use tauri_plugin_health::HealthExt;
        use tauri_plugin_location_probe::LocationProbeExt;
        use tauri_plugin_photos::PhotosExt;

        // Background location: install the CLLocationManager delegate as early as
        // Tauri lets us (runs on every launch, incl. cold background relaunch).
        // resume_probe only (re)starts if already authorized — it never prompts,
        // so a fresh/unauthorized install isn't cold-slapped before onboarding.
        // The explicit "Enable" opt-in calls start_probe (which prompts).
        if let Err(e) = app.location_probe().resume_probe() {
          eprintln!("[location-probe] resume failed: {e}");
        }
        // HealthKit: resume collecting only if already opted in (never prompts).
        if let Err(e) = app.health().resume() {
          eprintln!("[health] resume failed: {e}");
        }
        // Calendar: re-scan on launch if already authorized (never prompts).
        if let Err(e) = app.eventkit().resume() {
          eprintln!("[eventkit] resume failed: {e}");
        }
        // Contacts: re-snapshot on launch if already authorized (never prompts).
        if let Err(e) = app.contacts().resume() {
          eprintln!("[contacts] resume failed: {e}");
        }
        // Photos: send what changed since the last pass, or finish an
        // interrupted first pass, if already authorized (never prompts).
        if let Err(e) = app.photos().resume() {
          eprintln!("[photos] resume failed: {e}");
        }
        // Finance: re-sync on launch if already opted in (never prompts).
        if let Err(e) = app.finance().resume() {
          eprintln!("[finance] resume failed: {e}");
        }
        // Audio: resume recording only if already authorized + left enabled. A
        // relaunch the OS made in the background (a location event) cannot
        // start the mic, so there this only starts the gap nudge's clock.
        if let Err(e) = app.audio().resume() {
          eprintln!("[audio] resume failed: {e}");
        }
      }

      // OTA rollback is settled per page load now, in `serve_ui` (web_bundle.rs,
      // "The bundle a page load serves from"), not once here.
      if let Some(dir) = ui_data_dir(app.handle()) {
        // A dev build shows its own UI, not an overlay a release build left in
        // the container. Before the window, because this moves the pointer a
        // live page would be serving from.
        let baked = baked_bundle_version(app.handle());
        if let Some(dropped) = web_bundle::drop_overlay_for_dev_build(&dir, baked.as_deref()) {
          eprintln!("[ota] dev build: stopped serving overlay {dropped}");
        }
      }

      // Bundled-SPA architecture (Option A): the app IS the bundled SvelteKit
      // build; the box is a REST/WS API reached over the in-process iroh
      // loopback. We inject the loopback origin so the SPA's /api + /ws route
      // there (see lib/config/backend.ts), and bind the loopback before load so
      // the first request queues rather than gets refused.
      let reach = app.reach();
      let paired = reach.is_paired();
      // Only the bind waits; the client build (a name lookup and a dial) runs
      // on a task so the launch never waits on the network.
      if paired {
        match reach.bind_loopback() {
          Ok(Some(bound)) => {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
              if let Err(e) = handle.reach().serve_bound(bound).await {
                eprintln!("[reach] serve failed: {e}");
              }
            });
          }
          Ok(None) => {}
          Err(e) => eprintln!("[reach] serve failed: {e}"),
        }
      }

      // Ask the box whether it has newer UI, off the launch path entirely.
      //
      // Deliberately AFTER the window is decided and on its own thread: an
      // update must never delay a launch, and must never change the bundle the
      // open page is already running. A bundle applied now takes effect at the
      // NEXT page load, where `resolve_pending` (in `serve_ui`) is watching
      // it. That ordering is what makes a bad bundle survivable.
      if paired {
        let handle = app.handle().clone();
        std::thread::spawn(move || ota_check(&handle));
      }

      // Always launch the connect shell; when paired it immediately redirects to
      // the SPA root ("/"), which guarantees SvelteKit boots at "/" rather than
      // "/index.html". Pre-pair it shows discovery + pairing.
      // __VIRTUES_MOBILE__ tells the SPA to render the bottom-tab phone chrome
      // (hide the desktop sidebar) — see lib/stores/mobileLayout.svelte.ts.
      let init = format!(
        "window.__VIRTUES_BACKEND_ORIGIN__ = '{}'; window.__VIRTUES_PAIRED__ = {}; window.__VIRTUES_MOBILE__ = true;",
        reach.loopback_url(),
        paired
      );
      // Loaded through the `virtues://` scheme registered above, not Tauri's
      // built-in asset protocol — that is what lets an OTA bundle answer these
      // requests. The URL is otherwise identical to what `WebviewUrl::App`
      // produced, and the handler falls back to the baked asset, so with no
      // overlay present this behaves exactly as before.
      //
      // UNPAIRED, THE iPHONE OPENS SETUP (2026-09-27). Setup's first half
      // (find the server, pair by address and code) runs from
      // this app's own baked copy, over the same reach commands the connect
      // page used (apps/web/src/lib/components/setup/prepair.svelte.ts), so
      // the flow runs unbroken from Welcome to the app. A route path is
      // answered with the SPA's `200.html`. Android has no radio bridge in
      // the SPA and keeps the connect page; so does every recovery screen
      // (`connect.html#reset`, `#unreachable`), which the SPA links to.
      let start = if paired || cfg!(not(target_os = "ios")) {
        "virtues://localhost/connect.html"
      } else {
        "virtues://localhost/onboarding"
      }
      .parse()
      .expect("static url");
      WebviewWindowBuilder::new(app, "main", WebviewUrl::CustomProtocol(start))
        .title("Virtues")
        .initialization_script(&init)
        .build()?;
      Ok(())
    })
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
