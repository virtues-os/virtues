# Accounts, billing and pairing — what is still open

**Status:** Open. Written 2026-09-29 and checked against the code again on
2026-12-01. Delete an item when it ships and move its reasoning into a
record.

## Billing

- **A refunded top-up leaves its credit in the wallet.** Top-ups are now
  stamped (`metadata.kind = topup`). What is left: a refund or a lost dispute
  on a top-up should debit the wallet by that amount through virtues-api's
  internal credit endpoint. Today those events only handle a pre-order
  (`services/virtues-atlas/src/routes/webhooks.rs`).
- **Decide whether `past_due` gets a grace window** before hosted AI stops.

## Decisions nobody has made

- **What "delete my account" means.** atlas has no route for it. Proposed:
  atlas forgets you, and the server keeps working on the LAN and over the
  relay. This tests the claim that the server does not depend on us.
- **Multi-server policy.** One subscription covers every server on the
  account with nothing capping the count, and any server on the account can
  list the others and remove one (`routes/servers.rs`). Nobody chose this
  policy; confirm it or change it.

## Lifecycle, setup and pairing

- **A server cannot detach itself from its account.** `virtues unlink` is not
  found in the code, and atlas's removal route refuses a server removing
  itself. Build the command and the atlas release together.
- **A wrong clock.** Nothing in `virtues-core` checks that the clock is
  synced before talking to atlas. A wrong clock breaks TLS and every expiry
  check with errors that name neither. Detect it and say so.
- **One pairing surface.** With the hardware path deleted, two forms remain:
  the server's code, which is typed, pasted or scanned, and the handoff code
  a paired Mac shows. Open: one "I have a code / scan" surface for both.

## Relay

- **An aggregate-only relay dashboard.** `iroh-relay` exposes metrics on
  `127.0.0.1:9090` and nothing in this repo reads them. Four numbers:
  concurrent connections, relayed bytes per day, unique endpoints per day,
  and the share of sessions relayed. Aggregates only, unique endpoints
  counted with a sketch and no stored ids, nothing about who talked to whom.

## OAuth proxy and entitlement

Carried from [`../record/entitlement-split.md`](../record/entitlement-split.md)
and checked against `services/virtues-api/src/routes/oauth.rs`.

- **Bind an OAuth session to the server that started it.** Built: the server
  registers the connect with its key, and `/exchange` serves only that key.
  Left: a connect no server registered is still accepted, because released
  servers start connects without a ticket. Turn on
  `OAUTH_REQUIRE_REGISTERED=1` once the `unregistered_start` log line is near
  zero.
- **Require `X-Virtues-Api-Key` on the proxy.** Built in the code for
  `/sessions`, `/refresh` and `/exchange`. Check the running image before
  calling it deployed.
- **Count linked-free accounts.** One query on atlas, not yet run.

## Settled since this list was written

- The billing portal opens for any customer with a subscription, whatever
  its status (`billing_portal.rs`).
- Setup's Your AI step is required (`setup/steps/StepAi.svelte`), which
  closes the earlier conflict over whether setup mentions money.
- The setup phrase and pre-provisioning at a hardware purchase went with the
  hardware.
