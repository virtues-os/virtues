# Version compatibility — when the app outruns the server

**Status (checked against the code 2026-12-01):** the floor is built. The
server reports an `api_version` integer in `/health`
(`virtues-core/src/api_version.rs`), and the app refuses a server below
`MIN_BOX_API` (`apps/web/src/lib/boxApi.ts`) with one "Your server needs an
update" screen whose button starts the update
(`routes/(recovery)/server-update`). See
[record/local-ui.md](../record/local-ui.md). Left: the CI ratchet, a test
matrix, and the two open questions below.

## The failure this prevents

`POST /api/chat` once required `model`. A later server release made it
optional, which was correct. An app built after that change omitted `model`,
and a server from before it rejected the body with a 422, so chat failed on
every message with a Retry that failed again. An App Store reviewer was two
taps from hitting it.

The asymmetry is permanent. Phones update themselves, and a server updates
when its owner runs `sudo virtues upgrade` or its nightly pass applies one. So
the app is the side that runs ahead, and the error appears in the app even
though the app is the part that is up to date.

A sweep of that release found the rule: **removing or tightening a request
field is the change that breaks chat.** A new endpoint on an old server is a
404 on one feature. A removed response field or an added one is safe, because
unknown fields are ignored.

## Rules in force

- **The API only grows** (`api_version.rs`): new request fields are optional,
  response fields are added and never removed or retyped, and renames keep
  the old name as an alias. It is enforced in review.
- **Raise `API_VERSION`** when the server gains something a UI may depend on,
  and add a row to the table there. Never lower it or reuse a number.
- **A feature gates on `boxApiVersion()`**; `MIN_BOX_API` rises only with a
  release note, because every server below it stops opening the app until it
  updates.
- **No `deny_unknown_fields` on a type that crosses the app and server wire.**
  `crates/virtues-helpers/src/contract.rs` says why for the skill envelope.
  Two types use it today, in `crates/virtues-door/src/protocol.rs` and
  `crates/virtues-document/src/contract.rs`.

## What is left

1. **A CI check that fails when a request-type field is removed or made
   required** without `API_VERSION` and the floor moving. Not found in
   `tools/` or `ci.yml`. It is the same ratchet shape as
   `tools/check-swallowed-queries.sh`, and its baseline must be cut in a
   scratch clone.
2. **A test matrix.** At least the current app against the two most recent
   server releases.
3. **Open: the reverse direction.** An old app against a new server is a
   permanent case. A newer shell running an older bundle has to keep the
   commands and the pairing handoff that bundle uses
   ([build/update-model.md](../build/update-model.md)).
4. **Open: one mechanism or two.** The shell's command surface version
   (`COMMAND_SURFACE_VERSION`) solves the same shape of problem, two
   artifacts shipped separately that must agree. Decide whether one mechanism
   covers both.

## Nightly updates do not replace the floor

This plan once listed nightly auto-upgrade under "what not to do". The code
changed: a nightly pass (`virtues auto-update`) now activates a prepared
release unless the owner turns it off, and `api/updates.rs` says why. It
shortens the gap and does not close it. It cannot reach a server that is off,
offline, pinned, or has the pass turned off.
