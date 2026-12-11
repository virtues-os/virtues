# Cross-platform apps — Android (views), and what is left on Windows/Linux

Status: open. The Android app waits on the go/no-go test C0. Windows and
Linux viewers build in CI and have not been walked through the current setup
path. Collectors are out of scope for all three.

## Where it stands

- Windows and Linux viewers build in `release-windows.yml` and
  `release-linux-desktop.yml`. Their one published build each predates Setup
  as one flow (2026-09-25), so rebuild and walk pairing and setup before
  pointing anyone at them. They still pair on `connect.html`
  ([onboarding-diy-plan.md](onboarding-diy-plan.md), slice 3).
- Android: collectors are gated to iOS in `src-tauri/Cargo.toml` and
  `lib.rs`, `capabilities/android.json` exists, and the reach plugin takes
  its storage base from `app_data_dir()`. There is no `gen/android`,
  `tauri.android.conf.json` or `release-android.yml`.

## Android, in order

Android builds run on macOS, so each step can be checked locally.

- **C0, go or no-go: does reach run on Android?**
  `cargo ndk -t arm64-v8a build -p virtues-reach-client`, then push a smoke
  binary to a device over `adb`. Compiling does not prove QUIC works under
  Android's network stack. If reach does not run, the whole app is blocked.
- **C3, project config.** `tauri android init` and track `gen/android`.
  Android blocks cleartext by default and the app calls
  `http://127.0.0.1:7117`, so add a `network_security_config.xml` that
  permits cleartext to `127.0.0.1`. The manifest asks for `INTERNET` only.
  `tauri.android.conf.json` mirrors `tauri.ios.conf.json`.
- **C4, build and run** on a device: it boots reach and the webview only,
  pairs, loads the UI over the loopback, and survives a background and
  foreground cycle.
- **C5, signing and CI.** `release-android.yml`, mirroring
  `release-mac.yml`. Ship an unsigned debug APK first to prove reach compiles
  in CI. The keystore and its secrets are an owner action: a person must
  generate and store the key.

Decided: `arm64-v8a` only, because each extra ABI is a full extra compile.
A sideloaded APK first, and the Play Store later.

## Known debt

- **The ingest action name.** `init_outbox` passes `"ios_ingest"` on every
  platform (`plugins/reach/src/lib.rs`). A platform-neutral name is right,
  but the rename breaks iPhones that are already paired, because template GC
  deletes renamed rows. Do it when the first Android collector lands, with an
  alias window.
- **Linux tray dependency.** The `tray-icon` feature is on for every desktop
  target (`src-tauri/Cargo.toml`), so the Linux build pulls
  `libayatana-appindicator3-dev` with no tray shown. Gate it to macOS.
- **Deferred on Android:** the Kotlin collector halves (`finance` has no
  Android equivalent), a network monitor, and keystore hardening of the
  reach store.

## Open decisions

1. **A tray on Windows and Linux.** Pick: windowed only until a desktop
   collector exists.
2. **Self-update.** Both builds ship with `createUpdaterArtifacts: false`.
   Pick: manual download first.
3. **Unverified by building:** `webkit2gtk` 4.1 on the Linux distros that
   matter.
