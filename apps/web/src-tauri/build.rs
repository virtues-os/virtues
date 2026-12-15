// macOS privacy prompts CANNOT be exercised by `tauri dev`.
//
// `tauri dev` runs a bare binary, and TCC reads usage descriptions from an app
// BUNDLE's Info.plist. Embedding the plist in the executable's
// `__TEXT,__info_plist` section — the documented trick for non-bundled Mach-O
// — was tried on 2026-08-11 and does NOT satisfy TCC here: the process still
// died with `namespace: TCC, "attempted to access privacy-sensitive data
// without a usage description"`, naming the very key that was embedded.
//
// So the dev loop for anything behind a usage description (local network,
// camera, contacts) is:
//
//     pnpm tauri build --debug && open src-tauri/target/debug/bundle/macos/Virtues.app
//
// which carries the real Info.plist (see ../Info.plist) and prompts the first
// time. Everything else in the app dev-loops normally.
//
// This comment is the deliverable: the failure mode is a silent SIGABRT with
// no dialog and nothing in stdout, and the next person to hit it should find
// this instead of spending the afternoon re-deriving it.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// Every `#[tauri::command]` this shell registers, across BOTH entry points
/// (`main.rs` for desktop, `lib.rs` for mobile). The single source of truth
/// for the app's own ACL — the sibling of each plugin's `build.rs` COMMANDS.
///
/// WHY THIS EXISTS. A paired desktop window loads the box-served SPA at
/// `http://localhost:<loopback>`, which Tauri classifies as a REMOTE origin
/// (`is_local_url`: local means the tauri:// protocol, `frontendDist`, or a
/// registered custom scheme — a loopback HTTP URL is none of those). And for a
/// remote origin, `Webview::on_message` refuses any command whose ACL does not
/// resolve:
///
///     if (plugin_command.is_some() || has_app_acl_manifest || !is_local)
///        && invoke.acl.is_none() { reject("Command {} not allowed by ACL") }
///
/// The app previously declared NO app manifest, so its own commands had no
/// permissions to resolve, and every one of them was refused from the box UI —
/// "Command get_collector_status not allowed by ACL" on Settings → This Mac,
/// with the collector running perfectly the whole time. `remote.urls` in the
/// capability (added 2026-06-15 for exactly this symptom) makes the capability
/// APPLY to that origin, but grants nothing on its own: the permission still
/// has to exist. Fourth occurrence of the ACL-drift class, and the first one
/// outside the plugins.
///
/// CARE, both directions:
///   • declaring an app manifest turns `has_app_acl_manifest` on, which makes
///     LOCAL windows enforce the ACL too — so the airlock (`connect.html`) and
///     the whole mobile shell need their commands permitted as well, or adding
///     this list would break the very flows it is meant to fix. Hence the
///     capability check below covers every entry point.
///   • Tauri slugifies to `allow-$command` in kebab-case, so
///     `get_collector_status` is granted by `allow-get-collector-status`.
const APP_COMMANDS: &[&str] = &[
    // Shell identity + UI delivery (both platforms).
    "command_surface_version",
    "shell_identity_cmd",
    "bundle_boot_ok",
    "bundle_update_ready",
    "set_appearance",
    "ota_check_now",
    // A voice session's requests over the app's own connection (mobile).
    "voice_request",
    // App updater (desktop).
    "update_state_cmd",
    "apply_update_cmd",
    "check_app_update_cmd",
    // Pairing + box reachability (desktop).
    "get_client_status",
    "discover_servers",
    "pair_with_code",
    "install_helpers",
    "uninstall_helpers",
    "forget_pairing",
    "recheck_box",
    "diagnose_box",
    "restart_app",
    // The Mac collector (desktop).
    "get_collector_status",
    "install_collector",
    "uninstall_collector",
    "pause_collector",
    "resume_collector",
    "stop_collector",
    "recheck_collector",
    "open_full_disk_access",
    "open_accessibility_settings",
    "close_permission_tile",
    // An AI agent's MCP bridge, paired as its own device (desktop).
    "connect_agent",
    // The composer's mic: the Mac's own dictation (desktop).
    "start_dictation",
    "stop_dictation",
    // Window chrome (desktop).
    "set_summon_shortcut",
    // Web Inspector on the app's own window, ⌥⇧⌘I (desktop).
    "open_inspector",
    // Logging in to a source in a window of its own (desktop, browser.rs).
    "browser_login",
    "browser_login_user_agent",
    // The Browser pane beside the app's view (desktop, browser.rs).
    "browser_pane_open",
    "browser_pane_bounds",
    "browser_pane_go",
    "browser_pane_agent",
    // Web pages as main items, from the Swift core (desktop, web_pages.rs).
    "web_page",
    // Copying the chats an AI agent keeps on this computer for the chat
    // import (desktop, local_agents.rs).
    "local_agent_stores",
    "local_agent_snapshot",
    // The loopback callback of signing in with ChatGPT, for "Use your
    // ChatGPT plan" (desktop, chatgpt_plan.rs).
    "chatgpt_sign_in",
    // Installing the server on this Mac for Setup's "This Mac, for now"
    // (macOS, server_install.rs).
    "server_install_start",
    "server_install_status",
    // The first launch's opening hands over to the app's window (desktop,
    // opening.rs).
    "finish_opening",
    // The morning card sizes its window and puts itself away (macOS,
    // morning_card.rs).
    "morning_card_size",
    "morning_card_done",
    // Begin in the opening moves the app into Applications (macOS,
    // app_location.rs).
    "move_to_applications",
];

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let desktop = registered_commands(root, "src/main.rs");
    let mobile = registered_commands(root, "src/lib.rs");

    // 1. APP_COMMANDS must match what is actually registered, both ways. A
    //    registered-but-unlisted command is the runtime refusal this whole
    //    module exists to prevent; a listed-but-unregistered one grants a
    //    permission for a command that errors on dispatch.
    let registered: BTreeSet<&str> = desktop.union(&mobile).copied().collect();
    let listed: BTreeSet<&str> = APP_COMMANDS.iter().copied().collect();
    for cmd in registered.difference(&listed) {
        panic!(
            "[app-acl] `{cmd}` is in generate_handler! but not in APP_COMMANDS \
             (build.rs) — it would be refused at runtime from the box UI"
        );
    }
    for cmd in listed.difference(&registered) {
        panic!("[app-acl] `{cmd}` is in APP_COMMANDS but registered nowhere");
    }

    // 2. Every registered command needs `allow-<kebab>` in the capability that
    //    covers its platform, or the ACL cannot resolve it.
    check_capability(root, "capabilities/default.json", &desktop);
    // The Mac's own capability since 2026-09-29 (no remote grant: every page
    // it shows is its own copy). Same commands, so the same check.
    check_capability(root, "capabilities/mac.json", &desktop);
    check_capability(root, "capabilities/mobile.json", &mobile);

    build_browser_core(root);

    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(APP_COMMANDS)),
    )
    .expect("failed to run tauri build");
}

/// The union of every `generate_handler![...]` block in one entry point.
fn registered_commands(root: &Path, rel: &str) -> BTreeSet<&'static str> {
    let path = root.join(rel);
    println!("cargo:rerun-if-changed={}", path.display());
    let src = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("[app-acl] cannot read {}: {e}", path.display()));
    let mut found = BTreeSet::new();
    let mut rest = src.as_str();
    while let Some(at) = rest.find("generate_handler![") {
        rest = &rest[at + "generate_handler![".len()..];
        let close = rest
            .find(']')
            .unwrap_or_else(|| panic!("[app-acl] unterminated generate_handler! in {rel}"));
        for raw in rest[..close].split(',') {
            let name = raw.trim();
            if name.is_empty() || name.starts_with("//") {
                continue;
            }
            // Borrow from APP_COMMANDS so the set can outlive `src`; an
            // unknown name is reported by the caller's difference check.
            if let Some(known) = APP_COMMANDS.iter().find(|c| **c == name) {
                found.insert(*known);
            } else {
                panic!(
                    "[app-acl] `{name}` is in generate_handler! ({rel}) but not in \
                     APP_COMMANDS (build.rs) — it would be refused at runtime"
                );
            }
        }
        rest = &rest[close..];
    }
    found
}

/// Fail the build naming the exact line to add, rather than shipping a binary
/// that refuses its own commands on a real machine.
fn check_capability(root: &Path, rel: &str, commands: &BTreeSet<&str>) {
    let path = root.join(rel);
    println!("cargo:rerun-if-changed={}", path.display());
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("[app-acl] cannot read {}: {e}", path.display()));
    for cmd in commands {
        let perm = format!("allow-{}", cmd.replace('_', "-"));
        assert!(
            text.contains(&format!("\"{perm}\"")),
            "[app-acl] {rel} is missing \"{perm}\" — `{cmd}` would be refused by \
             the ACL. Add it to the capability's permissions array."
        );
    }
}

/// Build the Mac's web pages (`browser-core`, a Swift package) as a static
/// library for the architecture being built, and link it. `tauri build
/// --target universal-apple-darwin` runs this once per architecture.
///
/// The library targets macOS 15 so the release runner's SDK can build it; the
/// app itself needs 26.2. The Swift runtime comes from the system
/// (`/usr/lib/swift`), and the toolchain's paths serve its compatibility
/// libraries at link time.
fn build_browser_core(root: &Path) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    use std::process::Command;
    let package = root.join("browser-core");
    println!("cargo:rerun-if-changed={}", package.join("Package.swift").display());
    println!("cargo:rerun-if-changed={}", package.join("Sources").display());
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        other => panic!("[browser-core] no Swift triple for arch {other:?}"),
    };
    let triple = format!("{arch}-apple-macosx15.0");
    let scratch = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("browser-core");
    let args = |extra: &[&str]| {
        let mut c = Command::new("swift");
        c.arg("build").arg("-c").arg("release").arg("--package-path").arg(&package)
            .arg("--scratch-path").arg(&scratch).arg("--triple").arg(&triple).args(extra);
        // Cargo's own variables would point the Swift driver's linker at Rust's.
        c.env_remove("SDKROOT").env_remove("MACOSX_DEPLOYMENT_TARGET");
        c
    };
    let out = args(&[]).output().expect("[browser-core] cannot run `swift build`");
    if !out.status.success() {
        panic!(
            "[browser-core] swift build failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let bin = args(&["--show-bin-path"]).output().expect("[browser-core] --show-bin-path");
    let bin = String::from_utf8_lossy(&bin.stdout).trim().to_string();
    println!("cargo:rustc-link-search=native={bin}");
    println!("cargo:rustc-link-lib=static=BrowserCore");
    println!("cargo:rustc-link-lib=framework=WebKit");
    println!("cargo:rustc-link-lib=framework=AppKit");

    let info = Command::new("swift")
        .args(["-print-target-info", "-target", &triple])
        .output()
        .expect("[browser-core] swift -print-target-info");
    // The JSON's `"runtimeLibraryPaths": [ "…", "…" ]`, read without a JSON
    // crate: build.rs has no dependency for it.
    let info = String::from_utf8_lossy(&info.stdout);
    let list = info
        .split_once("\"runtimeLibraryPaths\"")
        .and_then(|(_, rest)| rest.split_once('['))
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(inside, _)| inside)
        .expect("[browser-core] no runtimeLibraryPaths in swift -print-target-info");
    for p in list.split(',').map(|p| p.trim().trim_matches('"')).filter(|p| !p.is_empty()) {
        println!("cargo:rustc-link-search=native={p}");
    }
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}
