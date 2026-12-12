# Pairing a phone over the relay

Status: slices 1 to 3 are built and merged to staging (2026-12-01), and were
run against a scratch server through the production relay (slice 4, first
half). Left: a phone on another network scanning a staging server's code, and
the manual change at release. Comes from VIR-416.

## The problem and the design

A phone that scanned the server's own QR code could pair only if it reached
the server's network address directly, so it failed on another network, on
Wi-Fi that keeps devices apart, against a VM with a private address, and when
the person declined iOS's Local Network permission. The relay could not help,
because the server's iroh endpoint closes a connection from any key that is
not on its allowlist, and a phone that is pairing has no allowlisted key yet.

The server now has a second iroh protocol, `virtues/pair/1`, on the endpoint
it already runs. It accepts a connection from any key, takes one request, and
serves one route, the pair code exchange. Everything else stays behind the
allowlist on `virtues/http/1`. The publish door (`virtues/publish/1`) already
works this way. The phone tries the direct address first. When that fails to
connect and the QR code carried a server id, the phone dials the server by
that id through the relay and sends the same request.

## Decisions

The owner took all three picks on 2026-12-01 ("Yes, start slice 1", after
being asked to take the picks as written).

1. **The `relay` bucket's limit:** 30 attempts per 30 minutes, shared by all
   relay pairing. One attacker could use it up and block relay pairing for
   half an hour, but LAN pairing and the handoff code still work, and the
   attacker needs the server id.
2. **A server on a relay other than the default** stays direct-only for now.
   Adding a third field to the QR line breaks how released apps read it
   (`splitPasted` would no longer match, and the scan would be read as a
   handoff code).
3. **Direct first, then the relay,** with a 5-second connect limit on the
   direct attempt when a server id is present. Racing both would send a relay
   connection on every pairing, including when the phone is at home.

## Slices

1. **Server protocol. Built.** `PAIR_ALPN`, `PairingPeer` and
   `serve_with_pairing` in `crates/virtues-iroh/src/server.rs`;
   `pairing_router`, `enrolls_own_key` and `consume_limit` in
   `virtues-core/src/api/pair.rs`; `relay_pair_limiter` in
   `middleware/rate_limit.rs`; the mount in `relay::maybe_spawn`.
2. **Phone fallback. Built.** `consume_direct` and `consume_over_relay` in
   `crates/virtues-reach-client/src/pair.rs`. `DEFAULT_RELAY_URL` is in
   `virtues-iroh`, shared by the server, the door and the phone.
3. **Words. Built, except the manual.** `pairError` in
   `apps/web/src/lib/components/setup/pairing.ts` and its copy in
   `apps/web/src-tauri/ui/connect.html` match `RELAY_UNSUPPORTED` and
   `RELAY_UNREACHABLE` before the direct checks, since a relay error carries
   the direct error after it.
4. **Run it.** First half done 2026-12-01, below. The second half is a phone
   on a guest network scanning a staging server's code. Never against a real
   server from the simulator.

## Rules the code keeps

- **One route, one request.** The pair handler sends the request to a router
  with only `POST /api/pair/consume`, never the full app, with one request per
  connection and a 16 KB cap. A test asserts that `/api/session` and
  `/api/devices` return 404 on `virtues/pair/1`
  (`a_stranger_reaches_only_the_pairing_router`).
- **The key in the request must be the key that connected.** The device that
  dialed proves it has the key it enrolls, so nobody can enroll a key for
  someone else.
- **The per-code limit is the real bound.** 20 refused attempts per code
  (`MAX_REFUSALS_PER_CODE`), against a code with a million values. Fresh iroh
  keys cost nothing to make, so a limit keyed on the remote id would bound
  nothing. A standing setup code lasts the whole setup window, which is the
  case that needs the shared bucket most.
- **The server id is public.** It is in the QR code, on every paired device
  and visible to the relay, and any key that knows it can now make pair code
  guesses over the relay.
- **Fall back only on a reachability error,** and only when the line carried
  a server id: a scanned QR code, or a line pasted from `virtues pair`. A 401,
  a 429 or a pin mismatch is an answer from a server and is shown as before.
  A typed address and code carry no server id and stay direct-only.
- **The phone leaves its send half open until the reply is in.** A FIN before
  reading makes the server's hyper abort.
- **Audit rows** record `"via": "relay"` for a pairing that came over the
  relay.

## The run on 2026-12-01

A scratch server built from a clean clone of wave, with a fresh database and
the production relay, and the reach client's `consume` given an address
nothing answers at, so every pairing had to find the server through the
relay.

| Case | Result |
|---|---|
| Right code | Paired in 5.5 s: the 5 s direct limit, then 0.5 s through the relay |
| Then a request on `virtues/http/1`, relay only | Accepted 0.4 s later |
| Wrong code, or a code already used | 401 through the relay, worded as a wrong code |
| The direct address works | Paired at once, with no relay |
| Server off | `RELAY_UNREACHABLE` after 28 s |

After the run the relay limit went from 20 s to 10 s and the phone's endpoint
now closes in the background, so a server that is off should be reported in
about 15 s. That figure is worked out from the limits and not measured again.
The iOS app itself was not covered: the simulator shares the Mac's network.

## Pasted lines carry the id (2026-12-11)

The Mac app can't scan, so until this change it could only pair by a typed
address and code, which needs the server's port 8000 on the same network. A
host firewall or Wi-Fi that keeps devices apart stopped it, and the installer
had to open the firewall for that reason alone.

- `virtues pair` prints every pasteable line in the QR's form,
  `http://<id>@<address>:8000   <code>` (`cli::link::pair_line`). Setup in the
  app already read the id from that form (`splitPasted`), so a pasted line now
  pairs through the relay when the address can't be reached.
- `virtues pair --json` adds `server_id` beside the plain addresses.
- `connect.html`'s address form keeps the id from a pasted line and sends it.
  It used to drop it. The id is dropped again if the address is edited.
- Setup drops a pasted line's id when the address changes to another server
  or a found server is picked. Before, the old id stayed and refused the
  right server.
- The 90-second hint in `virtues pair` points at the pasted line and the QR
  code, instead of a phone hotspot and an SSH port forward.

### A host firewall doesn't stop the direct path (2026-12-11)

The test: does a device that reaches the server through the relay still get a
direct path when the server's firewall drops unsolicited inbound traffic?

A probe on a Mac dialed a real server (Ubuntu 24.04, v0.2.0) by its id through
the relay only, on the pairing protocol, with no IP address. On the server, an
iptables chain dropped new inbound UDP to 51820 and TCP to 8000 and let replies
through, which is what ufw does to ports it hasn't opened. Both machines were
on the same home network, and the server also had a global IPv6 address.

| Firewall | Runs | Path chosen | Time to direct |
|---|---|---|---|
| None | 1 | direct (IPv6) | 0.7 s |
| Dropping new inbound | 3 | direct (LAN IPv4 or IPv6) | 0.6-0.7 s |

The rule dropped 58 packets during the runs, and port 8000 refused the Mac, so
it was working. The direct path came through anyway: the server sends to the
device as part of the hole punch, which makes the device's packets replies
that the firewall lets in.

What follows:

- Pairing and every later connection work with the firewall closed, as long as
  the device has the server id: a scanned QR code or a pasted line. Only a
  typed address and code needs port 8000 open.
- The installer doesn't need to open 51820 for the app, and since 2026-12-11
  it doesn't. `--appliance` still opens 8000/tcp and 5353/udp, for the app's
  search, a typed code and `.local` names. Without the flag, a running
  firewall gets one line: paste a pairing line or scan the QR code, or run the
  command it gives to open those two. Uninstall still closes the rules earlier
  installs opened, 51820 included.

Not tested: a device on another network, such as a phone on cellular. The host
firewall behaves the same way there, but NAT between the two can still force
the relay, which is the relay's job.

## What is left at release

Release order: the server ships first. An app ahead of its server tries the
relay, gets the protocol refused, and shows the "update your server" text.

The manual publishes from `main`, so `docs/operate/reach.md` ("Pairing a
device") changes in the release that carries slices 1 and 2. Replace "If your
phone is on the same network as the server, the app can scan a QR code
instead." with:

> The app can scan a QR code instead. If your phone can't reach the server
> directly, because it's on another network or the Wi-Fi keeps devices
> apart, the app pairs through the relay. The pairing is end-to-end
> encrypted like everything else that passes through it. A server from
> before this change pairs a scanned code only on its own network.

The next paragraph's "A phone joining from a different network" becomes "A
phone can also get its identity from a laptop that's already paired".

## Personas

For the primaries, pairing the phone is how most of their data starts
arriving, and it now works on hotel or office Wi-Fi. The tech prosumer gets
pairing from anywhere. Nothing changes for someone in recovery. For the data
sovereign, the pairing request passes through the relay when the direct path
fails; the relay forwards end-to-end encrypted QUIC and sees only that a key
connected to the server's key. The manual says so, and nothing on screen
marks it.
