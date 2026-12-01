# Pairing a phone over the relay

Status: slices 1 to 3 built on wave 2026-12-01 and run against a server
through relay.virtues.ch (slice 4, first half). Left: a phone on another
network against a staging box, and the manual change at release. Comes from
VIR-416.

## The problem

A phone that scans the server's own QR code can pair only if it reaches the
server's network address directly. The QR code holds that address, the
server's id and the six-digit code
(`qr_pair_line` in `virtues-core/src/cli/link.rs`). The app sends
`POST /api/pair/consume` to that address as plain HTTP
(`consume` in `crates/virtues-reach-client/src/pair.rs`). Nothing falls back
to the relay.

So the scan fails, with "This phone couldn't reach 192.168.1.20:8000 directly", in
each of these cases:

- the phone is on a different network from the server;
- the Wi-Fi keeps devices apart (client isolation: coworking spaces, hotels,
  guest networks);
- the server is a VM or a cloud machine whose address is private to its host;
- the person declined iOS's Local Network permission.

The relay can't be used today because the server's iroh endpoint closes any
connection from a key that isn't on its allowlist, before a single request
(`HttpHandler::accept` in `crates/virtues-iroh/src/server.rs`). A phone that
is pairing has no allowlisted key yet.

One path already works on any network: the handoff code a paired Mac app
shows under Settings → Devices (`crates/virtues-reach-client/src/handoff.rs`).
It needs a paired Mac to be open, so a server set up from its terminal, with
only the code `virtues pair` printed, has no way to pair a phone that isn't on
its network.

The goal: **every QR code a server shows pairs a phone on any network**, as
long as the server is on and has internet.

## The design

The server gets a second iroh protocol, `virtues/pair/1`, on the endpoint it
already runs. That protocol accepts a connection from any key, takes one
request, and serves one route: the pair code exchange. Everything else stays
behind the allowlist on `virtues/http/1`.

The publish door already works this way. It is a separate protocol
(`virtues/publish/1`, `crates/virtues-door/src/lib.rs`) that accepts any key
and decides what a request can reach by its token. Pairing works the same way,
with the pair code as the token.

The phone tries the direct address first, as it does today. When that fails
because the server can't be reached (a timeout, no route, or the network is
unreachable), and the QR code carried a server id, the phone dials the server
by that id through the relay on `virtues/pair/1` and sends the same request.

```text
phone (any network)                relay.virtues.ch                server
  1. scan: address, server id, code
  2. POST address/api/pair/consume ──── times out ────────────► (unreachable)
  3. iroh connect(server id, virtues/pair/1)
       with the key it will pair as ──► forwards ──────────────► accepts any key
  4. POST /api/pair/consume ─────────────────────────────────► checks the code,
                                                                 allowlists the key
  5. ◄──────────────── device id, relay, direct addresses ────────
  6. dial virtues/http/1 as usual ✓
```

### What the server does

1. **A pair handler.** It is a new `ProtocolHandler` beside `HttpHandler`,
   mounted on the box's endpoint in `relay::maybe_spawn`
   (`virtues-core/src/relay.rs`) with a second `.accept(PAIR_ALPN, …)`. It
   takes one bi-stream per connection, reads one HTTP request of at most
   16 KB, and closes. A request for anything other than
   `POST /api/pair/consume` gets a 404. It sends the request to a small axum
   router that holds only that route, never the full app, so a mistake in the
   handler can't open the rest of the API.

2. **The key in the request must be the key that connected.** The handler
   stamps a `PairingPeer(remote_id)` extension on the request.
   `consume_handler` refuses a request whose `device_node_id` differs from
   that id. The device that dialed has to prove it holds the key it enrolls,
   so nobody can enroll a key for someone else.

3. **Rate limits that still apply without an IP address.** Today
   `consume_rate_key` returns `None` for a request with no socket peer, and
   its comment assumes such a request came from an already-allowlisted device.
   That stops being true. A request carrying `PairingPeer` counts against one
   shared bucket, `relay`, with its own limit (decision 1). The limit of 20
   refused attempts per code (`MAX_REFUSALS_PER_CODE`) applies as it does
   today, and it is the real bound: 20 guesses at a code with a million
   values. Fresh iroh keys cost nothing to make, so keying the limit on the
   remote id would bound nothing.

4. **Audit.** The `pair_token_minted` and consume audit rows record that the
   pairing came over the relay (`"via": "relay"`), so the Devices log can tell
   the two paths apart.

### What the phone does

1. **The key comes first.** `consume` already creates the device's iroh seed
   before it sends anything. The relay attempt builds its endpoint from that
   same seed (`virtues_iroh::build_endpoint(secret, Some(relay), None)`), so
   the key that connects is the key the request enrolls and stores.

2. **When to fall back.** Only on a reachability error from the direct
   attempt, and only when the QR code carried a server id. A 401, a 429 or a
   pin mismatch is an answer from a server, so the phone shows it as it does
   today. A typed address and code carry no server id, so they stay
   direct-only.

3. **Which relay.** `relay::DEFAULT_RELAY_URL` (`https://relay.virtues.ch`).
   The phone already ships that URL, and every box install homes on it unless
   someone changed its relay. A box on another relay is decision 2.

4. **Direct addresses as a hint.** The iroh dial also carries the QR's address
   with the box's pinned iroh port, so on a network where the direct path does
   work, iroh can still use it.

5. **The rest is the same.** The response is the one `/api/pair/consume`
   returns today. `check_pinned` runs on it, and the same `PairedBox` is
   stored. `box_url` stays the QR's address, which is the HTTP fallback only.

### What a person sees

The scan screen doesn't change. The error text in `pairError`
(`apps/web/src/lib/components/setup/pairing.ts` and its copy in
`apps/web/src-tauri/ui/connect.html`) changes for the case where both attempts
fail:

- Before: "This phone couldn't reach 192.168.1.20:8000 directly. Make sure
  both are on the same network. Some networks and virtual machines keep
  devices apart."
- After, when the relay was tried: "This phone couldn't reach your server.
  Check that it's on and connected to the internet, then scan the code
  again."
- A server too old to have `virtues/pair/1` refuses the protocol: "This
  phone couldn't reach 192.168.1.20:8000 directly. Make sure both are on the
  same network, or update your server to pair from any network."

## Personas

- **Narrative seeker and quantified self (primaries).** Pairing the phone is
  how most of their data starts arriving. Today a phone on hotel or office
  Wi-Fi can't pair from the server's code, and the error asks them to fix
  their network. After this change it just pairs. Nothing about replies or
  charts changes.
- **Tech prosumer.** Pairing from anywhere is the polish they expect from a
  product like Tailscale.
- **Recovery.** Nothing changes. No counts, streaks or alarms are added.
- **Data sovereign.** The pairing request now passes through the relay when
  the direct path fails. The relay forwards end-to-end encrypted QUIC and
  sees only that a key connected to the server's key. The manual's reach
  page gets a sentence saying so when this ships (slice 3). Nothing on screen
  marks it. `agents/build/privacy-boundary.md` needs no change: it leaves
  transport to that manual page, and nothing new becomes readable off the
  server.

## Security

- **New exposure.** Any key that knows the server's id can now open a
  connection to it and make pair code guesses over the relay. The id is in the
  QR code, on every paired device, and visible to the relay. It isn't secret,
  so treat it as public.
- **What bounds guessing.** The 20-refusal limit per code, the code's expiry
  (5 minutes from the app, 30 from the CLI), and the `relay` bucket. A
  standing setup code lasts the whole setup window, which is the case that
  needs the bucket most.
- **What the pair protocol can't reach.** It reaches one route through its
  own router, with one request per connection and a size cap. A test asserts
  that `/api/session` and `/api/devices` return 404 on `virtues/pair/1`.
- **What stays the same.** `virtues/http/1` still refuses unknown keys at
  connect, and revoking a device still removes its key from the allowlist.

## Slices

1. **Server protocol. Built.** `PAIR_ALPN`, `PairingPeer` and
   `serve_with_pairing` in `crates/virtues-iroh/src/server.rs`;
   `pairing_router`, the key check (`enrolls_own_key`) and the relay bucket
   (`consume_limit`, `relay_pair_limiter`) in `virtues-core/src/api/pair.rs`
   and `middleware/rate_limit.rs`; the mount in `relay::maybe_spawn`. Tests:
   `a_stranger_reaches_only_the_pairing_router` (virtues-iroh) and
   `relay_pairing_tests` (pair.rs). The per-code limit is unchanged and keeps
   its own test.
2. **Phone fallback. Built.** `consume_direct` and `consume_over_relay` in
   `crates/virtues-reach-client/src/pair.rs`. `consume` falls back on a
   connect failure or timeout when a server id is present, with a 5-second
   connect limit on the direct attempt then, and 10 seconds for the relay
   attempt. A failure through the relay says `RELAY_UNREACHABLE` or, for a
   server without `virtues/pair/1`, `RELAY_UNSUPPORTED`, followed by the
   direct error; slice 3 words both. `DEFAULT_RELAY_URL` moved to
   `virtues-iroh`, so the server, the door and the phone share it. Tests:
   `an_unreachable_server_is_paired_through_the_relay`,
   `an_old_server_says_it_takes_no_relay_pairing` and
   `a_typed_code_never_tries_the_relay`, against an in-process iroh server
   with no relay. The plugin command's signature is unchanged, so
   `connect.html` and `pairing.ts` keep calling `plugin:reach|pair`. The
   device leaves its send half open until the reply is in, because a FIN
   before reading makes the server's hyper abort (`VirtuesIrohClient::request`
   says the same).
3. **Words. Built, except the manual.** `pairError` in `pairing.ts` and
   `connect.html` matches `RELAY_UNSUPPORTED` and `RELAY_UNREACHABLE` before
   the direct checks, since a relay error carries the direct error after it.
   A server's own answer through the relay (a wrong code, a lockout) is worded
   as it is directly. Tests in `pairing.test.ts` and `connect-router.test.mjs`.

   The manual publishes from `main` and claims only what ships, so the reach
   page (`docs/operate/reach.md`, "Pairing a device") changes in the release
   that carries slices 1 and 2. Replace "If your phone is on the same network
   as the server, the app can scan a QR code instead." with:

   > The app can scan a QR code instead. If your phone can't reach the server
   > directly, because it's on another network or the Wi-Fi keeps devices
   > apart, the app pairs through the relay. The pairing is end-to-end
   > encrypted like everything else that passes through it. A server from
   > before this change pairs a scanned code only on its own network.

   And the next paragraph's "A phone joining from a different network" becomes
   "A phone can also get its identity from a laptop that's already paired",
   since the server's own QR code now works from a different network too.
4. **Run it. First half done 2026-12-01.** A scratch server built from a
   clean clone of wave (fresh database, its own ports, `VIRTUES_RELAY_URL`
   set to the production relay) and the reach client's `consume`, given an
   address nothing answers at (`192.0.2.1`) and the server's id, so every
   pairing had to find the server through relay.virtues.ch:

   | Case | Result |
   |---|---|
   | Right code | Paired in 5.5 s (the 5 s direct limit, then 0.5 s through the relay), `via: relay` in the audit row |
   | Then a request on `virtues/http/1`, relay only | Accepted 0.4 s later: the new key was on the allowlist |
   | Wrong code, or a code already used | 401 through the relay, worded as a wrong code |
   | The direct address works | Paired at once, no relay, no `via` |
   | Server off | `RELAY_UNREACHABLE` after 28 s: 5 s direct, 20 s relay, about 3 s closing the phone's endpoint |

   Not covered: the iOS app itself. The simulator shares the Mac's network,
   so it can't be on another one, and the app reaches the same `consume`
   through `plugin:reach|pair`. The second half is a phone on a guest
   network scanning a staging box's code, which needs these commits in a
   staging prerelease. Never against a real box from the simulator.

   Fixed after the run: 28 s was a long wait for a server that is off. The
   relay limit went from 20 s to 10 s (a relay dial that works answered in
   under 1 s here), and the phone's endpoint now closes in the background
   instead of holding the screen for about 3 s. A server that is off should
   now be reported in about 15 s; that figure is worked out from the limits,
   not measured again.

Release order: the server ships first. An app that is ahead of its server
tries the relay, gets the protocol refused, and shows the "update your server"
text, so the app can ship in any order after slice 1 is on staging.

## Decisions

The owner took all three picks below on 2026-12-01 ("Yes, start slice 1",
after being asked to take the picks as written).

1. **The `relay` bucket's limit.** Pick: 30 attempts per 30 minutes, shared by
   all relay pairing. One attacker could use it up and block relay pairing
   for half an hour, but LAN pairing and the handoff code still work, and the
   attacker needs the server id. The alternative is no bucket, which leaves
   only the per-code limit.
2. **A box on a relay other than the default.** Pick: don't carry the relay in
   the QR code for now, so those boxes stay direct-only. Adding a third field
   to the QR line breaks how released apps read it (`splitPasted` would no
   longer match, and the scan would be read as a handoff code).
3. **Direct first, or both at once.** Pick: direct first, with a 5-second
   limit when a server id is present (15 seconds today), then the relay. Racing
   both is faster on a hostile network but sends a relay connection on every
   pairing, including the common case where the phone is at home.
