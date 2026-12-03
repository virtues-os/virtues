# Devices, versions, and updatability — audit (2026-08-27)

Four parallel sweeps: the Devices page's data model, every version identity,
every update mechanism, and the user-facing status surfaces. Statuses were
checked against the code on 2026-12-01, without running an app or a server.

## What the audit found

Each surface showed a different version fact correctly, and none of them was
the authoritative one. Every update mechanism except the server's failed
silently in its most likely failure: only the server's told "could not
check" apart from "up to date".

- **The Devices version column showed which UI bundle a device's traffic
  came from.** Its only writer was the `X-Virtues-Client` header, sent by
  the web UI's fetch wrapper. No native client sent it, so a desktop row
  showed the server's own version and a collector row showed "version
  unknown" for good.
- **The console row was made up.** It is inserted at startup with a literal
  `'127.0.0.1'`, and nothing bumped its `last_seen_at`.
- **One Mac appeared as two rows.** The app and the collector are separate
  pairings, so permissions sat on one row and the version on the other.
- **Seventeen version identities existed.** The channel is derived from the
  tag in three places (`codename.rs`, `build.ts`,
  `write-bundle-manifest.mjs`), and the surfaces used four vocabularies for
  channel, three for collector state and four for sync.

## The defects

| | Defect | Status |
|---|---|---|
| U1 | A server on the `edge` tag sent the Mac updater to a manifest that did not exist. The check error was swallowed, so that Mac never updated again and said nothing. | Fixed, `1e20459d`: one channel, `mac-latest`. |
| U2 | The updater matched channel words `/health` never says, so `staging` fell through to stable. | Fixed with U1. |
| U3 | The failure counter counted only download failures, so no notification could fire for a failed check. | Fixed, `1e20459d`: every path records a `CheckOutcome`, and two failures in a row notify once. |
| U4 | A manual check showed "Up to date" after a failed check. | Fixed with U3. |
| U5 | The Mac edge channel could never publish: it took its version from the same file as stable and the workflow required a greater one. | Closed by removing the channel. |
| U6 | The update check runs every 6 hours with no jitter and no recheck on wake or network change. | Open (`main.rs`). |
| U7 | Windows and Linux have no tray and no self-update, and nothing says the binary is frozen. | Open. |
| U8 | The collector reconcile discarded the kickstart result. After a failed kickstart the files matched, so every later launch did nothing while the old process ran. | Fixed, `1e20459d`: a restart-pending marker. |
| U9 | Reconcile runs only at launch, and the app is built never to relaunch. | Eased by `4b8d8595`: a staged update applies after two hidden hours. |
| U10 | `mark_boot_ok` cleared the pending bundle without knowing which bundle booted, and raced the launch-time apply. The design only worked through that race. | Fixed, `1e20459d`: boot-ok confirms a hash. |
| U11 | A bundle that failed to boot was downloaded again forever. | Fixed, `1e20459d`: a poison file. |
| U12 | The check moved the active bundle during a session, and lazy chunks the old page had not fetched then returned 404. | Fixed since: a page load is pinned to one bundle (`web_bundle.rs`). |
| U13 | The desktop had no bundle update path and no shell-too-old gate. | Closed for the Mac, which shares `ota_check` and its `ShellTooOld` outcome with the phone. Windows and Linux still load the server's copy through the loopback port. |
| U14 | `shellSupports()` had no callers. | Closed: `bridge.ts` calls it. |
| U15 | No bundle had ever raised `minShellVersion`, so the shell-too-old path had never run. | Closed: it is 9 (`bundle-contract.json`). |
| U16 | `/health` was missing from the mobile proxy prefixes, so on iOS it returned `index.html` with 200 and every successful phone-started upgrade was reported as a failure. | Fixed, `1e20459d`. |
| U17 | `UpdateStatus.current` is the crate version, and a fallback comparison offered an update to a server already on that tag. | Partly open: the comparison is by commit, and still falls back when the tag's commit cannot be read (`api/updates.rs`). |
| U18 | Nothing told connected clients to reload after a server upgrade, so they kept pages whose hashed chunks no longer existed. | Fixed, `1e20459d`: the `X-Virtues-Box-Build` response header and a background reload. |
| U19 | The downgrade guard was skipped for any version that is not semver. | Partly open: it reads the baked tag and covers prereleases, and still skips a version that does not parse, such as `edge` (`cli/upgrade.rs`). |

## The three principles

1. **Each client reports its version to the server, and every page reads it
   from the server.**
2. **One row per machine.**
3. **A check that fails must say so.**

The tray stays because three of its jobs cannot move into a webview: showing
that the server is unreachable while the window is closed, quitting, and
applying a staged update.

## What was built

- **Slice 1, `834e6c0d`.** The `app=` field on `X-Virtues-Client`, so a
  device row can say which app binary it runs. The collector sends its
  stamped identity on uploads. `installed_by` folds the collector under its
  Mac in Devices. `virtues device ls` has a VERSION column.
- **Slice 2, `1e20459d`.** The fixes in the table, with updater state
  mirrored to the web UI for the sidebar's "Relaunch to update".
- **`4b8d8595`.** A staged Mac update applies itself after the window has
  been hidden for two hours.
- **Since.** The tray is one status line, Open Virtues and Quit Virtues
  (`setup_tray`). Console requests bump the console row's `last_seen_at`.

## Still open

- U6, U7, and the open parts of U13, U17 and U19.
- `/health` publishes `min_ios_version` and nothing reads it.
- `app_device.named_at` is read (`api/box_status.rs`) and never written.
- One vocabulary per fact was not checked again.
