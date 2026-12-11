# Phone pairing audit, 2026-12-01

Pairing an iPhone from the Mac app had been reported as ready three times and
had failed each time. This records why, what an audit of the whole path found
on 2026-12-01, what was fixed that day, and what is still open. Line numbers
are as of that day.

## Why the scan code kept failing

The Mac app's "Add your iPhone" sheet showed "Couldn't prepare a scan code:
decode the proof nonce: trailing characters at line 2 column 1" on every try
(VIR-418).

The Mac app talks to the server by writing HTTP/1 request bytes onto an iroh
stream and reading the reply itself. Its reader took everything after the
headers as the body. Since the server added a compression layer on 2026-11-16,
every reply from its routes has been sent chunked: tower-http 0.5 hid the
length of a reply it left uncompressed, so hyper fell back to chunked framing.
The owner-proof nonce reply is always 100 bytes, so its body began with the
size line `64`, which the JSON parser read as a number followed by junk. That
made the failure deterministic.

Each side had unit tests, and each side's tests used bytes typed by hand, so
both passed while the two sides disagreed. Fixes also landed on `wave` without
reaching a release: on 2026-12-01 no Mac release (mac-v1.0.37 and earlier)
and no iOS release (ios-v1.2.23) contained the fixes below. The Mac app's Rust
and the phone's `connect.html` only change with an app release, never with a
server update.

## What was fixed

- The server sends a length with its replies again (tower-http 0.6 in
  `virtues-core`). The Mac apps people already have read those correctly, so
  their scan code works once their server updates.
- One reader for raw replies, `virtues_reach_client::http`, which undoes all
  three HTTP/1.1 framings. The four separate readers, and three callers that
  searched the raw reply for a string, all use it now.
- The Mac checks the server's enroll reply before drawing a scan code, and the
  phone checks it again when it reads one. A reply with no device, no server
  id, or no way to reach the server is refused with a sentence, so a phone is
  never stored as paired with a server it cannot reach.
- The server puts a new device's key on its allowlist before it replies to a
  pairing, so a phone that dials at once is not turned away.
- The phone's scanner skips a code that just failed. Before, it resubmitted
  the same failed code on every frame, which hid the error and used up the
  server's 10 attempts per 30 minutes in about 15 seconds.
- The scanner refuses a code that isn't for pairing (such as the code to get
  the app) without sending it anywhere, asks the camera for a higher
  resolution, and forgets a pairing the server refused straight away.
- A pair attempt that reaches a captive portal or another device at the
  server's address treats it as unreachable, so the relay still gets its try.
- The sheet names the phone's real buttons ("Begin Setup", then "Open the
  camera"), shows why the scan code is missing in words, shows the server's
  fingerprint and keeps a paired state so it can be compared, says when the
  Mac can't reach the server, and counts down by the clock from the moment the
  code was made.
- A key shown as a scan code is revoked a minute after the sheet lets go of it,
  and only if its phone never arrived. Revoking it at once stranded a phone
  that was still on its first dial over the relay.

## What guards it now

`virtues-core/src/server/pairing_wire_tests.rs` sends the Mac app's own
request bytes to the real router, every layer included, over a real iroh
endpoint, reads the replies with the app's own parsers, carries the result
through the scan code into the phone's store, and then makes a request as the
phone. It also fails if a pairing reply loses its length, which would break
the apps already installed. CI runs it on every pull request.

## Still open

- Releases. Nothing above reaches a person until a server release (for the
  length), a Mac release, and an iOS release ship. Check with
  `git merge-base --is-ancestor <commit> <tag>` before saying pairing works.
- No test covers the relay, the pairing door against the real server, the
  `virtues/pair/1` router over real bytes, the Tauri commands around the
  handoff, or a real phone.
- A server with no relay sends only local addresses, so its scan code works
  only on its own network, and the sheet does not say so.
- The phone's relay pairing always dials the default relay
  (`crates/virtues-reach-client/src/pair.rs`); the server's QR carries no
  relay.
- The handoff payload carries every direct address, IPv6 included, which makes
  a dense code.
- The pairing door picks the interface that routes to the internet, which is a
  VPN's tunnel when one is on (`apps/web/plugins/reach/src/lib.rs`
  `lan_address`).
- `ReachState::pair` does not stop the previous connection before serving the
  new pairing, as `accept_handoff` does.
- The Mac collector's Swift reader (`apps/mac-source/Sources/Core/HTTPWire.swift`)
  does not undo chunking, so against a server older than this fix its
  skill-id recovery reads nothing.
