# App Store review access

How an Apple reviewer, who owns no server and cannot reach yours, uses the
iOS app well enough to clear guideline 2.1: a public demo server, and a pair
code that lasts the whole review.

**The demo server's address, instance id, firewall id and current pair code
are not in this repo.** They are in the private ops note beside the App
Review submission record. Never put them in a file, a commit message or an
issue here.

## Why a review code is needed

- Ordinary pair codes are too short-lived. A `oneoff` code lasts 5 to 30
  minutes and a `standing` code rotates about every 20. A reviewer may open
  the app days after submission, and resubmissions add rounds.
- Nothing in pairing checks that the phone is on the same network.
  `consume_handler` does no IP or subnet check and `normalize_server`
  (`apps/web/plugins/reach/src/lib.rs`) accepts any `http(s)` origin. "Same
  Wi-Fi" is UI copy. A server that is publicly reachable pairs from anywhere.
- `POST /api/pair/consume` arrives three ways (`virtues-core/src/api/pair.rs`):
  plain HTTP on `:8000`, over `virtues/http/1` from a paired device, and over
  `virtues/pair/1` through the relay. The reviewer uses the first, behind
  Caddy.

## How the review code works

Set `VIRTUES_REVIEW_PAIR_CODE` in `/var/lib/virtues/virtues.env`, the file
the unit reads and the installer writes. `/etc/virtues/env` exists on a real
server and nothing loads it: a variable put there installs no code, and the
only symptom is a reviewer who cannot pair.

- At startup `api::pair::ensure_review_code` installs one `app_pair_token`
  row with `kind = 'review'`, `status = 'authorized'` and a 10-year expiry
  (`REVIEW_TTL_DAYS`).
- `claim_pair_token` accepts any authorized, unexpired row and consumes only
  `kind = 'oneoff'`, so the review code is multi-use.
- The code is exactly 6 digits, because the phone's pairing field is numeric
  with `maxlength="7"` (`apps/web/src-tauri/ui/connect.html`). Startup refuses
  anything else.
- A code that is no longer the configured one is retired at startup. Clearing
  the variable and restarting revokes it; changing it rotates it.
- The per-code refusal limit (`MAX_REFUSALS_PER_CODE`, 20 wrong guesses from
  all addresses together) skips the review code, because retiring it would end
  a review.
- The boot log says `REVIEW PAIR CODE ACTIVE` when the row is installed. A
  missing variable is silent.

### Why the env var is the main safety control

Without the variable no review row is ever created, so a customer's server
cannot grow a permanent remote-pairing credential.

**Never set this variable on a server that stores a real person's data.** A
review code is a permanent 6-digit credential on a public origin. It is
acceptable only when all of these are true:

1. **The server stores invented data.** A correct guess exposes a fictional
   life.
2. **`VIRTUES_TRUSTED_PROXY=1` is set.** The limit on `/api/pair/consume` is
   10 attempts per address per 30 minutes (`middleware/rate_limit.rs`).
   Behind Caddy every request's socket peer is loopback. With the variable
   set, the limiter keys on the right-most `X-Forwarded-For` entry, which
   Caddy appends and a client cannot forge. Without it, every caller shares
   one `loopback` bucket, so there is no per-address limit and ten bad guesses
   from anyone lock the reviewer out for the window. The server logs
   `REVIEW PAIR CODE IS UNRATE-LIMITED` at boot when the code is active
   without the variable. Verify it: eleven bad codes in a row give ten 401s
   and then a 429.
3. **Caddy's password gate covers every path except the app's two.** The
   demo server runs `ENVIRONMENT=dev` (step 6b), and under `dev` core gives
   the owner's authority to every request Caddy forwards from loopback
   (`owner_by_transport` in `virtues-core/src/middleware/auth.rs`). That is
   how a browser uses the demo, because a browser behind a proxy has no other
   way to log in. It also means Caddy's basic auth is the server's only
   access control: a path Caddy forwards without the gate is the owner's on
   every route, with no code. Only `/api/pair/consume` and
   `/api/box/identity` may skip it (step 3). Neither handler reads the
   caller's identity, so being the owner changes nothing there.

Risks accepted with all three in place: the limit is per address, so a
distributed sweep is slowed and not stopped; a correct guess earns a
permanent allowlisted device, can spend inference credit through
`virtues-api`, and sees anything the reviewer's device synced. Attempts over
the relay share one bucket of 30 per 30 minutes. The gate's password is
shared with everyone given the demo, and anyone who has it is the owner in a
browser. That is acceptable because the server stores only invented data and
the prepaid API balance caps what they can spend.

**Rotate the code whenever the server's address becomes known outside App
Review.** An unpublished hostname only keeps opportunistic scanners away. It
is not a security control.

## Current demo box

A small VPS at the same provider as the cloud server, with nothing else on
it. A server installed beside billing would mean a second Postgres, a port
clash, and owner access next to the billing service.

| | |
|---|---|
| Machine | VPS, 2 vCPU / 4 GB / 40 GB, x86_64 |
| Address | a fixed IPv4 with two hostnames on it: a review hostname with a random label, and a stable one. Both are in the private ops note |
| Firewall | ufw: 22, 80, 443 only. iroh's UDP port stays closed. A device still connects directly when hole punching gets through its own network, and otherwise through the relay |
| Access | SSH, key only, no root login |
| Monitoring | `virtues-health` every ten minutes with the demo check file, which is kept with the demo tooling off this repo. The placement and reset units email on failure. The cloud server also probes the review hostname, because a dead server cannot report itself |

## Provisioning

1. A VPS as in the table, reinstalled with an SSH key so no password is ever
   mailed. Then key-only sshd, no root login, ufw 22/80/443,
   unattended-upgrades.
2. A records for both hostnames to the VPS address.
3. Caddy in front of both hostnames, with basic auth on everything. On the
   review hostname, `/api/pair/consume` and `/api/box/identity` skip the gate,
   because the app cannot send basic-auth credentials:

   ```caddy
   <review-host> {
     @app path /api/pair/consume /api/box/identity
     handle @app {
       reverse_proxy 127.0.0.1:8000
     }
     handle {
       basic_auth {
         <user> <bcrypt hash>
       }
       reverse_proxy 127.0.0.1:8000
     }
   }
   ```

   The stable hostname gets the `basic_auth` block on everything, with no
   exception. A bare `reverse_proxy` with no gate makes every visitor the
   owner (condition 3). Port 80 stays open for the ACME http-01 challenge.
4. 4 GB of swap. 4 GB of RAM is enough at rest, but the first index build
   needs headroom. Slow is acceptable; out of memory is not.
5. Install a current release (`gh release list`), pinned. Over ssh there is no
   terminal, so both of the installer's answers arrive as environment:

   ```sh
   curl -fsSL https://virtues.com/sh \
     | VIRTUES_VERSION=vX.Y.Z VIRTUES_INFERENCE=bundled sh -s -- --no-init
   ```

   `--no-init` skips only the interactive pairing handoff. Without
   `VIRTUES_INFERENCE=bundled` the installer reaches the inference step, has
   no terminal to ask on, and **exits 0 having installed nothing**. Check
   `systemctl is-active virtues-embed` instead of trusting the install log:
   on an old release a missing `libgomp1` kills the sidecar at exec while the
   installer still exits 0.
6. In `/var/lib/virtues/virtues.env`: `VIRTUES_PUBLIC_URL` and
   `VIRTUES_REVIEW_PAIR_CODE`. Draw the code on the server
   (`shuf -i 100000-999999 -n 1`) so it never travels as a command parameter,
   record it in the private ops note, then `systemctl restart virtues`.
6a. `VIRTUES_TRUSTED_PROXY=1` in the same file. This is required; see
   [Why the env var is the main safety control](#why-the-env-var-is-the-main-safety-control).
6b. `VIRTUES_PUBLIC_ORIGINS=https://<stable-host>,https://<review-host>`
   in the same file: the origins a browser opens the UI from through Caddy.
   Each is an exact `https://host` with no path or wildcard. A page's socket
   and CORS accept the app's own origins and these (`server::public_origins`).
   The terminal and the owner's browser socket accept the app's own origins
   only. Without the list every page waits on Loading and saves nothing.

   Set `ENVIRONMENT=dev` in this file, in place of the `production` the
   installer writes. It lets a browser use the demo through Caddy, and it
   makes Caddy's gate the only access control (condition 3). On `dev`, the
   Host check (`middleware::security::ServedNames`) serves only the proxied
   names in this list, and a name left out gets 421 on every API and socket
   request, pairing included. With `production`, the iOS app still works,
   because it pairs with the code and then uses iroh, but no browser can use
   either hostname.
6c. On the cloud server, `OAUTH_RETURN_HOSTS` in `/etc/virtues/api.env` lists
   the stable hostname (comma-separated, exact hostnames, https only). A
   connect started from an unlisted public name is refused with "invalid
   return_url". An env change needs the container recreated.
7. **Install the demo life.** The demo data and its tooling are not in this
   repo. They were removed on 2026-10-19 until a demo is built from pure
   invention and reviewed, and the running demo server keeps its installed
   copies. The demo tooling's install empties the server's record, so it
   requires the server to be marked as a demo first (`VIRTUES_DEMO_BOX=1`,
   read by that tooling and by nothing in this repo).
8. **Give the server a funded API key.** The app is chat-first, there is no
   local chat model, and the BYO key screen cannot be reached from a phone.
   Without a key every message fails with "no virtues_api key".
   `VIRTUES_API_KEY` in the environment overrides the stored key
   (`virtues-core/src/virtues_api/mod.rs`), so no link flow is needed:
   generate a 64-hex-character key, insert
   `(sha256(key), <account_id>, box_id)` into **virtues-api**'s `device_keys`,
   put the raw key in the env file and restart. Give `box_id` a real value
   such as `review-demo`, because a NULL is retired by the next labelled
   registration on that account. Revoking is a `DELETE` of that row, and the
   prepaid balance is the most a leak can cost. Reach needs no subscription
   and no account.
9. Confirm `REVIEW PAIR CODE ACTIVE` in the boot log.
10. Pair a real phone **over cellular**. On Wi-Fi the LAN path would pass and
    prove nothing about the reviewer's path.

Chat goes to `virtues-api`, so no local language model is needed. Embeddings
run locally on CPU.

## Before every submission

- **The demo server runs a release at least as new as the app being
  submitted.** Phones update themselves and a server updates only when
  someone runs `sudo virtues update`, so a request field the app stopped
  sending can fail every message against an older server. Send the app's
  exact request shape to the demo server before submitting.
- **Check that the gate is in place.** Both hostnames' root must return 401
  without credentials, and `/api/box/identity` on the review hostname must
  return 200. The demo health check tests all three every ten minutes.
- **Check the claims in this file against the running server.** The first
  bring-up found four of them false, three of which looked like success:
  [review-access-first-run.md](../record/review-access-first-run.md).

## Between review rounds

- Reinstall the demo life (step 7). It clears every synced row, so a
  reviewer's own health, location, contacts and audio do not persist into the
  next round. The nightly reset clears only visitor chats and pages. To drop
  the paired devices too, run `virtues reset --yes` first, then steps 6 and 7.
- **Leave it running.** A stopped VPS bills the same, and the fixed address
  keeps DNS valid.
- **To move it**, install the same version, then carry the database dump and
  `/var/lib/virtues/virtues.env` unchanged. The server's iroh identity is a
  `kind = 'box'` row in `credentials` sealed with `VIRTUES_ENCRYPTION_KEY`, so
  the two together keep the reviewer's pairing. Copy Caddy's certificate
  directory too.
- Revoke or rotate the code by changing the variable and restarting.
- Watch `paired_from_ip` in the device list for anything unexpected. Refused
  attempts log a warning with the caller's address.

## App Review notes

Give them the URL and the code, and say the app requires a paired server and
the demo instance stands in for one. Reviewers type an address and six
digits. They never SSH or run `virtues pair`.

- **Write the address with `https://`.** A dotted public hostname typed bare
  now normalizes to `https://<host>`, and LAN names (a single label,
  `localhost`, `.local`, `.lan`, `.home`, `.internal`, an IPv4 literal) keep
  `http://<host>:8000`. Builds before 2026-09-05 sent every bare name to
  port 8000, which the firewall closes, and that caused a 2.1 rejection.
- **CallKit: keep China off the territory list, and keep `CXCallObserver`.**
  MIIT requires CallKit off for apps available in China. The audio plugin
  uses one read-only `CXCallObserver` to stay quiet about a paused recording
  while a phone call has the microphone. It is the only signal that says a
  call is up now independently of our own audio session, so the fix was
  removing China from the territories in App Store Connect.

## Shooting App Store screenshots

The demo server is also the screenshot rig. Drive a simulator against it: it
gives exact store canvas sizes, no personal data, and
`xcrun simctl status_bar override` for a clean status bar.

- **Check the size App Store Connect asks for** and `simctl create` the
  matching device. Sizes with different aspect ratios cannot be rescaled.
- **`bind 127.0.0.1:7117: Address already in use`**: simulator apps share the
  Mac's loopback, so the Mac app's proxy port collides. Launch with
  `SIMCTL_CHILD_VIRTUES_PROXY_PORT=<free port>`.
- **The founder's letter does not scroll under injected touches.** Open
  `http://127.0.0.1:<proxy port>` in a browser, which is the paired device's
  session, and click through there.
- Delete probe chats from the server before shooting the chat list.

## Alternative considered: in-app demo mode

Not built. Canned local data with no server and no pairing would remove the
hosted demo server and avoid storing a reviewer's data. It is real product
work. Revisit it if review rounds become routine.
