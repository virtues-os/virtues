# One wire — carrying setup over one Bluetooth session

Planned 2026-08-24 and built that week: sign in first, then one Bluetooth
session carried Wi-Fi, a pre-approved grant, a pairing with no typed code and
the reach ticket. Bluetooth setup has since been removed from the app and
the server. The half that still runs is in the account service
(`services/virtues-atlas`): per-server keys and the grant. This page keeps
that half and the failure classes behind the plan. Phases 1, 3 and 4 (the
Bluetooth work) are in git history.

## Why setup was reordered

Setup interleaved Bluetooth, the account service and the local network. The
server had to get online to mint a link code, and the app read that code
over Bluetooth and carried it to the account service. Every failure on the
bench day came from the interleave:

- A Bluetooth session ended while the owner waited minutes for an emailed
  code.
- A pairing write hung on the dead link.
- A reach ticket was issued with `relay_url: null` before the server had a
  relay. On a client-isolating network the app had no way to learn the
  relay afterwards.

The Mac has its own internet, so sign-in needs only the Mac and the account
service. The server needs the network only to redeem its credential, so a
grant delivered to it can wait for its first connection.

Two rules apply to any setup channel:

- A channel that closes when setup completes cannot carry a step that runs
  after completion. The last step's reply has to be complete.
- A typed code stays wherever it is a device's only proof: second devices,
  the CLI and pairing over the local network.

## Phase 0: one key per server

Atlas kept one `customers.api_key_hash` per customer and every attach
rotated it, so linking a second server ended the first server's key with no
error. Migration `0015_box_keys.sql` added `box_key`, one row per live
server key.

- `claim.rs::mint_box_key` is the only place a key is recorded. It replaces
  the key with the same label and the account's old unlabeled key, and it
  leaves other servers' keys alone. virtues-api applies the same rule to a
  key's `box_id`.
- The label is the iroh endpoint id the server reports. It arrives on an
  unauthenticated call, so it scopes rotation and never grants or denies
  anything. A link that reports no endpoint id gets a fresh `unlabeled-…`
  label, so it cannot rotate every key on the account.
- Every key-authenticated route resolves its key through `box_key`
  (`customer_id_by_key_hash`, `account_id_by_key_hash`).
- Since migration 0017 the rotation scope is the account, because an
  account that has not paid has no Stripe customer.

## Phase 2: the grant

`POST /init/grant` (`routes/link.rs`) takes an account session bearer and
returns a `device_code` that is already approved for that account.
Migration `0016_granted_links.sql` added the `granted` status and the
customer column on `device_link`.

- The server redeems the grant through its ordinary `POST /init/poll`. The
  key is created at redemption (`redeem_granted_link`), when the server can
  report its endpoint id. That is why the grant does not need to know which
  server will use it.
- A grant lasts 24 hours (`GRANT_TTL_HOURS`), because the server may sit
  offline while the owner finishes setup. Single-use claiming is the guard.
- A redemption takes a 60-second lease on the link. A second poll answers
  pending, and a poll that drops midway returns the link to `granted`. The
  key and the `claimed` status are written in one transaction.
- Only the key's hash is stored.
- Grants share the hourly attempt budget of `/init/approve`.
- Removing a server expires every approved link on the account that no
  server has collected (`expire_approved_links`).

Two parts of the plan changed after it shipped:

- **Entitlement is not checked.** The plan required an entitled account at
  the grant and again at redemption. Migration 0017 separated accounts from
  Stripe and removed both checks: linking proves identity, and the key of
  an unpaid account pays for nothing.
- **Checkout starts from the linked server.** The planned session-authed
  checkout was replaced by `POST /billing/checkout/sessions`, which the
  linked server calls with its key.

## Open

Nothing in this repository calls `/init/grant` since Bluetooth setup was
removed. The route and its tests remain.
