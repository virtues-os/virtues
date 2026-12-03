# The fleet update model

One mental model for versioning every app, which each new app fits into.
How the web payload reaches each client is
[spa-delivery.md](../record/spa-delivery.md); the app↔box floor is
[version-compat-plan.md](../plan/version-compat-plan.md).

## Core idea

> **A thin native shell you ship rarely + a fast web payload you push freely,
> with a version contract between them.** Maximize the surface you can update
> on your own and shrink the surface a store gates. The box is the escape
> hatch for everything else.

Tauri makes this possible: one `apps/web` codebase becomes the Mac, Windows
and Linux desktop apps and the iPhone app.

| Layer | What | Changes | Ships via |
|-------|------|---------|-----------|
| **Native shell** | Tauri Rust and platform bits (permissions, plugins) | rarely | store / notarization |
| **Web payload** | `apps/web` SPA, nearly all product logic | constantly | box-serve / OTA |

## Three tiers, by update mechanism

| Tier | How it ships | Version = | Rollback |
|------|--------------|-----------|----------|
| **Continuous** | pushed anytime: git tag, box-serve, OTA, self-hosted updater feed | git tag | redeploy prior tag |
| **Store-gated native** | store review, own cadence, needs signing | store version | new submission |
| **Manual infra** | ssh, rarely | pinned | ssh |

## Where each thing lands

| App / artifact | Tier | Notes |
|----------------|------|-------|
| Box (`virtues` + inference sidecar) | Continuous | `virtues.com/sh` + `virtues upgrade`; a nightly `virtues auto-update` follows the box's channel unless the owner turns it off |
| Cloud (atlas, virtues-api) | Continuous | build from a pushed ref + redeploy ([deployment.md](deployment.md)) |
| Web SPA (desktop **and** mobile payload) | Continuous | box-serve / OTA |
| **Mac desktop shell** | Continuous | **our own Tauri updater feed, not the Mac App Store**: `mac-latest` (stable) and `mac-edge` (prerelease) on GitHub Releases |
| Windows / Linux desktop shells | Continuous | their own release workflows; viewers and setup instruments, no collector |
| **iPhone app** (Tauri shell + native plugins) | Store-gated | App Store; its web payload arrives OTA from the box |
| Mac collector | with the Mac shell | bundled in the DMG |
| Relay | Manual infra | ssh + pinned version |

**The only hard store gate in the fleet is the iOS App Store.**

## The iOS exception

Apple allows OTA updates of web content in a webview (guideline 3.3.2), so
the SPA payload updates from the box. Only a native-shell or new-capability
change needs a store release, and `minShellVersion` in the bundle manifest
is the gate between the two.

The 24/7 collectors (HealthKit, location, audio) cannot run in a webview, so
they are native Tauri plugins (`apps/web/plugins/`) inside the same shell
and ship with it.

## What all tiers share

Delivery is not unified; each tier keeps its native transport. Two things
are unified:

1. **Identity.** Every artifact reports `{version, sha, channel}` the same
   way, and devices report theirs to the box, so the Devices page answers
   "what's running where."
2. **A compatibility floor.** One min-version check at the app ↔ box edge
   (`MIN_BOX_API`), plus `minShellVersion` for the web-payload ↔ shell edge.

## Rules

- **Web-first.** A new feature goes in `apps/web`, so it ships everywhere
  without a store.
- **Keep native shells thin and stable.** Touch them only for permissions,
  plugins and Tauri bumps, which need a store release anyway.
- **Keep the collectors dumb sensor pipes and move logic into the box.**
  Logic in the box can be fixed without an App Store round trip.
- **Automate the iOS build up to TestFlight, no further.** An `ios-vX.Y.Z`
  tag runs `.github/workflows/release-ios.yml`: the `make ios-release`
  build, signed with the team's App Store Connect API key, verified and
  uploaded. `make ios-release` still builds locally. Metadata, screenshots
  and review submission stay manual.
- **The box is the escape hatch.** It can tell an old client that it is too
  old and what to do, so a stale store app is never a dead end.

## Open work, highest leverage first

1. **The app ↔ box floor.** A shell ahead of its box is the ordinary case:
   phones update themselves, boxes when their owner or the nightly pass
   does. OTA takes the box's bundle whenever the shell can run it, and the
   SPA refuses a box below `MIN_BOX_API`. Not built: the other direction. A
   newer shell running an older bundle has to keep the commands and the
   airlock handoff that bundle uses. See
   [version-compat-plan.md](../plan/version-compat-plan.md).
2. **One origin on the Mac.** The Mac bakes the SPA for setup and recovery
   and runs the box's live copy once paired, so with the box unreachable it
   can show the reconnect screen and none of the owner's documents. See
   [local-ui.md](../record/local-ui.md).
3. **Keep shrinking the collectors into the box.**
