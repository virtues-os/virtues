# Auth Model

Auth is pair-only: no passwords, email, magic links, session cookie, bearer
or CSRF token. Every client that talks to the server is a **device** with
its own iroh key, and the server's allowlist of device keys is the auth
surface.

**Why.** Password and email auth add a leak risk per password, a bearer
token in every magic link, the email provider in the trust chain, and a
login page to brute-force. A single-owner server can use access to the
machine as the root of trust, and pair codes extend it to devices.

Paying for AI is a separate credential: one rotatable `api_key` for
virtues-api (`virtues_api/renew.rs`), which authenticates nobody to the
server. Atlas and virtues-api share an opaque `account_id`, so the two
databases together can tie spend to an account
([build/entitlement.md](../build/entitlement.md)).

## How a request is authenticated

`middleware/auth.rs` accepts three things, checked in order:

1. **A proven iroh key.** The server serves its API over iroh. The QUIC
   handshake proves the peer's key, and `serve()` forwards only keys on the
   allowlist, which `relay::reconcile` keeps equal to the `endpoint_id` of
   every `app_device` row with no `revoked_at`. The extractor checks
   `revoked_at IS NULL` again on every request. An agent device (an MCP
   bridge on the owner's computer) reaches `/api/mcp` and no other route.
2. **The console.** A caller on the server's own machine, on the console
   Unix socket, admitted by its uid (`console_socket.rs`): root, the service
   user and the `virtues-console` group are the owner, as the device
   `local-console`. The outside agent's user reaches only the data verbs'
   routes. A TCP connection from loopback is not the console, because other
   logins and containers connect from there too.
3. **The dev fallback.** With `ENVIRONMENT=dev`, a peer on loopback is the
   owner. The installer writes `ENVIRONMENT=production`. The review demo
   server sets dev behind its proxy, so whatever the proxy forwards acts as
   the owner ([build/review-access.md](../build/review-access.md)).

The plain HTTP listener on port 8000 never carries a proven key, so a
request there reaches only the routes that need no device, such as
`/api/pair/consume`. A pair code, a signed OAuth state and a face token each
open one thing, and none of them opens the API.

`middleware/security.rs` refuses, with 421, a request in those three classes
whose `Host` the server does not serve, which keeps a DNS-rebinding page off
them. It refuses, with 403, a write in those classes whose `Origin` the CORS
layer would refuse. It sets `X-Frame-Options: DENY`, `nosniff` and a CSP on
every response, and `no-store` on any that carries a secret or a pair code.

## The desktop app's loopback port

On a computer where the desktop app is paired, the reach plugin listens on
`127.0.0.1:7117` and copies each connection onto the app's own iroh
connection (`virtues-reach-client`, `proxy.rs`). The server sees the app's
key, so any process on that computer that opens the port is that device for
every route the owner proof does not cover. The owner accepted this gap on
2026-10-27 ([secrets-audit-2026-10-27.md](secrets-audit-2026-10-27.md)). A
page on another site can also send a request to the port. CORS keeps it from
reading the reply, and the `Origin` check refuses its writes.

## The owner proof

A few routes need a fresh signature that only the app can make. The app asks
`POST /api/owner-proof/nonce` for a single-use nonce that lasts a minute,
signs the method, path and nonce with the device's iroh key in Rust, and
sends `X-Virtues-Owner-Proof`. The `OwnerProven` extractor verifies it.
Console requests are exempt, and an agent device never passes.

`api/owner_proof.rs` lists the routes: revealing a password or a key, adding
a device, Start over, changing the AI key or the ChatGPT sign-in, auto
top-up, the web terminal, and an admin skill chat turn.

The proof is only as strong as where the key is kept. The Mac app and iOS
keep the seed in the Keychain. Windows, Linux and Android keep it in
`box.json`, which any program running as the same user can read
(`apps/web/plugins/reach/src/store.rs`).

## Tables

| Table | Contents |
|---|---|
| `app_device` | One row per paired device: `kind` (`mobile_app`, `desktop_app`, `sensor`, `cli`, `agent`), iroh `endpoint_id`, `last_seen_at`, `revoked_at`. The `local-console` row stands for the server. |
| `app_pair_token` | Pair codes. Only SHA-256 of a code is stored, except a standing code's sealed display copy, which the CLI shows. |
| `app_auth_event` | Append-only log of pairings, enrollments, revokes, pair codes, AI key changes and each secret revealed. `GET /api/audit/auth` reads it, and no page shows it. |

A device has no row in `credentials`.

## Pairing

- **An unclaimed server** shows a standing six-digit code (`virtues pair`).
  It rotates every 15 minutes, lasts 20, pairs one device, and expires when
  the server is claimed.
- **Adding a device.** `virtues pair` on the server prints a one-time code
  that lasts 30 minutes. Add device in Settings calls `POST /api/pair/mint`
  with the owner proof for a code that lasts 5 minutes, and closing the
  modal denies it.
- **Consume.** The new device makes its own iroh key and sends it with the
  code to `POST /api/pair/consume`, the one pair route that needs no device.
  One transaction creates the `app_device` row and marks the code consumed,
  then the key is allowlisted and a `paired` row is written.
- **Guessing a code.** 10 attempts per 30 minutes per address. An IPv6 peer
  counts by its /64, loopback is one bucket, and codes sent over the relay
  share one bucket of 30. A code also dies after 20 refused attempts from
  anywhere. A server-wide lockout was rejected because an attacker could use
  it to lock the owner out.
- **Handoff.** For a phone that cannot reach the server, a paired laptop
  mints a key for it, enrolls it with `POST /api/devices/enroll-peer` and
  the owner proof, and shows one QR (`virtues-reach-client`, `handoff.rs`).
  The QR carries a private key, so whoever photographs it gets a device.

## Revoking

- **From the app,** `DELETE /api/devices/:id` refuses the last active device
  (409). Otherwise it sets `revoked_at` and clears the push address in one
  transaction, the allowlist drops the key, and a `revoked` row is written.
  The key is the device's only credential.
- **From the server,** `virtues device rm <id>` sets `revoked_at` with no
  last-device check and no audit row. The CLI process has no allowlist, so
  the running server drops the key at its next reconcile, within 15 minutes.
  Until then the `revoked_at` check refuses that device's requests.
- **Start over** (`POST /api/pair/reopen-onboarding`) revokes every device
  and keeps the data.

## What pair-only does not defend against

- A paired device running malicious code, which on a computer with the
  desktop app means any process there.
- A stolen device, until it is revoked. Noticing an unfamiliar device
  depends on the Devices list.
- A coerced owner.
