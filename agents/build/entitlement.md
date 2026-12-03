# Entitlement & Billing Architecture (Spec)

> How a paying customer's server gets AI and utility calls paid for. The
> reasons and the customer-facing language are in
> [`virtues-api.md`](virtues-api.md).
>
> The model that ships is a **linked prepaid ledger**
> ([`0005_accounts_ledger.sql`](../../services/virtues-api/migrations/0005_accounts_ledger.sql)).
> It replaced a double-blind voucher model on 2026-07-29. Section 1 says what
> that change gave up.

---

## 1. The privacy posture — read this first

**As shipped, anyone with access to both databases can link identity to
usage.** Atlas assigns each customer an opaque `account_id` and shares it with
virtues-api, which keys the wallet on it. Atlas turns `account_id` into a
Stripe customer and an email; virtues-api turns it into a spend history.
Nothing cryptographic prevents the join.

These properties are true today and must be protected:

- **`account_id` is an opaque random string** (`acct_<32hex>`). It is never a
  Stripe id or an email.
- **virtues-api stores token counts and costs only.** It never stores
  prompts, completions or any personal data.
- **virtues-api has no customer identity of its own.** It needs Atlas to turn
  an account into a person. Lint 10 (`tools/arch-lint.sh`) enforces this:
  `stripe_customer_id`, `billing_token`, `customer_id`, `activation_handle`,
  `payment_token` and `email` must never appear in virtues-api's migrations,
  and `bearer_hash`, `voucher_code` and `bearer` must never appear in
  Atlas's.
- **Atlas stores no roster of paired devices.** The `iroh_endpoints` table,
  which listed every server's and every paired device's EndpointId per
  account, was dropped with the relay admission callout it served (Atlas
  migration 0018). Atlas does still store each linked server's self-reported
  EndpointId on its key row (`box_key.endpoint_id`, a label that scopes key
  rotation), so a server's network identity can be joined to its account.
- **When admission logic is deleted, its registry goes in the same change.**
  A table that outlives its only reader is a liability with no purpose.

These claims are false today and must not be made:

- "No column exists in both schemas." `account_id` does.
- "A subpoena of both databases cannot tie usage to a person." It can.
- "Relay metadata cannot be tied to a customer." A server's EndpointId is on
  its Atlas key row.

The accurate claim is data minimization: we store little, and none of it is
content. We cannot claim structural unlinkability. Blind unlinkability
([RFC 9474](https://www.rfc-editor.org/rfc/rfc9474.html)) is the documented
v2 goal and is not built.

---

## 2. Three parties

| Party | Run by | Knows | Never sees |
|---|---|---|---|
| **Server** | the owner | the device `api_key`; all of the owner's data | |
| **Atlas** (billing) | Virtues | customer, email, subscription, key hash, `account_id` | any usage detail; any content |
| **virtues-api** (gate) | Virtues | `account_id`, balance, ledger, key hash | who the customer is; any content |

Atlas mints `account_id` and hands it to virtues-api when it registers a
device or credits the wallet.

---

## 3. Schemas

**Atlas** (`services/virtues-atlas/migrations/`): `accounts` (the identity
root: `account_id`, email, optional `stripe_customer_id`), `customers` (the
billing side: caps, top-ups, the webhook mirror), `subscriptions`, `box_key`
(one row per live server key, hashed), `device_link` (link sessions),
`topup_charges`, `stripe_webhook_events`. Read the migrations for columns.

**virtues-api** (`services/virtues-api/migrations/`):

```sql
wallets(account_id PK, balance_micros, topup_micros, expires_at, created_at, updated_at)
device_keys(api_key_hash PK, account_id, box_id, created_at)  -- no FK to wallets
ledger(id PK, account_id FK → wallets, micros, kind, ts, ...) -- append-only, source of truth
blocklist(key_hash PK, reason_code, blocked_at, expires_at)
```

- **`wallets.balance_micros` is a projection of the ledger.** It must always
  equal `SUM(ledger.micros)` for the account and can be rebuilt from the
  ledger. The ledger is append-only; nothing is updated in place.
- **`device_keys` belongs to the account, not the wallet.** Rotating or
  losing an api_key replaces a row there and never touches the balance, so
  recovery does not cost the owner their wallet. A key also outlives its
  wallet: an account that never paid has a key and no wallet, and a lapsed
  wallet is swept without its keys. A key ends only when its server links
  again, when it is revoked or blocked, or when it is deleted on purpose.
- **The `accounts` view** onto `wallets` (migration 0011) exists for images
  older than the rename. Drop it once no running or rollback image is older
  than 0011.

---

## 4. Flows

### 4.1 Link, then subscribe

The server never has a Stripe key and never sees a checkout page. Linking is
a device-authorization flow (RFC 8628 shape,
`services/virtues-atlas/src/routes/link.rs`):

1. The server calls `POST /init/start` and gets a `device_code` (secret,
   stored in `credentials`) plus a short `user_code` and a verification URL.
2. The person opens the URL, enters an email and opens the magic link Atlas
   sends. The app's own sign-in does the same through `/init/approve` or
   `/init/grant`. A new address creates the account when the link is opened.
3. The confirm page approves the link for that account. No key exists yet.
   An approved link can be collected for 24 hours (`GRANT_TTL_HOURS`).
4. The server polls `POST /init/poll`. The poll that finds the link approved
   makes Atlas mint a random api_key, register its hash and `account_id` with
   virtues-api (`POST /internal/device`) and store only the hash. The answer
   carries the raw key, which the server stores in the credential vault under
   `source_id = "virtues_api"`.

Subscribing is a second step from the linked server. It asks
`POST /billing/checkout/sessions` with its key, and Atlas creates a Checkout
session stamped with the key's `account_id` (`metadata[account_id]`), reusing
the account's Stripe customer when there is one. After payment,
`GET /account/checkout/done` reads the account from the stamp, upserts
`customers` and `subscriptions`, and credits the wallet
(`POST /internal/credit`). A session without the stamp is refused.

**The email typed at Stripe never chooses an account.** Stripe does not check
that the payer owns the address, so choosing by it would let anyone attach a
key or a subscription to someone else's account.

Linking again rotates the api_key and points the device at the same
`account_id`, so the balance survives.

### 4.2 Renewal and top-ups

Both happen between Stripe, Atlas and virtues-api. The server has no refresh
token and runs no renewal.

- **Renewal** is a Stripe webhook to Atlas, which sets the month's allotment
  on the wallet through `POST /internal/credit`.
- **Top-ups** are a card charge through Atlas (`POST /credits/topup`, and
  `POST /credits/auto-topup` for the standing arrangement), which adds to
  the wallet.
- **A wallet has two kinds of credit** (virtues-api migration 0014). The
  monthly allotment (`RENEWAL_MICROS`) is spent first and reset at each
  renewal; unused allotment does not carry over. Top-up credit is spent only
  after the allotment and is kept at renewal. `balance_micros` is the total
  and `topup_micros` is the top-up part.
- **Usage is billed at cost** (`USAGE_MARKUP_BASIS_POINTS`, default 0).
- **A top-up is credited net of the card fee** (`CARD_FEE_BASIS_POINTS`,
  `CARD_FEE_FIXED_MICROS` in `services/virtues-atlas/src/config.rs`), so a
  top-up never costs Virtues money.
- **A top-up charges and credits once.** It carries a Stripe idempotency key,
  and `topup_charges` records each credited PaymentIntent.

Amounts and prices live in that config and in Stripe; do not write them into
prose.

### 4.3 What the wallet pays for

The wallet pays for AI only: model calls and web search. The server sends
`Authorization: Bearer <api_key>` on every call, and virtues-api hashes it
and resolves `device_keys` to the account (`BoxKey`).

- **AI** (`/v1/ai/*`) needs a live wallet (`BearerAuth`), refuses to start
  once the balance is spent, and settles the real cost after the call
  (`entitlement::settle`): the gateway's reported `usage.cost`, plus
  `SEARCH_FEE_MICROS` per web search.
- **Included services** (Plaid bank data, Places, maps, Unsplash) need a
  live wallet and are never debited. They keep working when the month's AI
  credit is spent and stop only when the subscription ends. Each has a
  fair-use limit far above ordinary use: `PLACES_DAILY_LIMIT` lookups per
  account per day, and `PLAID_MAX_BANKS` linked banks per account
  (`services/virtues-api/src/banks.rs`), which bounds what one account can
  cost. A bank over the limit is removed from Plaid at the exchange step and
  answered `bank_limit`.
- **Free routes** (the OAuth token proxy, including `/{provider}/revoke`,
  and `/v1/usage`) need only the key, so they keep working through a lapse.

Rules for releasing connections:

- A server calls `revoke` for every proxied source it disconnects. For Plaid
  that removes the bank from Plaid.
- Only the account a bank is recorded for may remove it. The server keeps the
  bank's token sealed until virtues-api confirms the removal, and asks again
  daily (`virtues-core/src/credentials/pending_release.rs`).
- Thirty days after a subscription lapses, the server revokes the connections
  of every source the catalog marks `release_on_lapse`
  (`virtues-core/src/credentials/lapse.rs`).

Status codes the server must handle (`services/virtues-api/src/bearer_auth.rs`):

| Status | Code | Meaning |
|---|---|---|
| 402 | `wallet_empty` | The balance is spent, or the account has no wallet (never paid, or swept). The server tells these apart from its last-known entitlement and tries one auto top-up. |
| 402 | `wallet_expired` | The wallet is past `expires_at`. |
| 401 | `unknown_key` | The key is not registered. Link again. |
| 403 | `blocked` | The key is on the blocklist (§11). |

### 4.4 Cancellation and refund

A Stripe webhook makes Atlas update `subscriptions.status` and stop
crediting. Spending ends by expiry plus exhaustion: `wallets.expires_at` is
the first of a month UTC, and leftover allotment is not carried. Atlas can
also act on one account directly (§6).

---

## 5. Cohort-aligned expiry

`expires_at` is set to the first of a month (UTC) and never to a per-customer
anniversary. It gives no privacy under the linked model. It is kept because
uniform month boundaries make renewal accounting and the sweeper simple. It
is not the billing date, which Atlas has (`renews_at`).

---

## 6. What the linked model gave up, and got back

| Capability | Voucher model | Linked model (ships today) |
|---|---|---|
| Instant per-account revocation | Impossible: no shared key | Available: Atlas knows the `account_id` |
| Chargeback clawback | Bounded loss of one month | Available: debit the ledger |
| Targeted abuse ban from the billing side | Impossible | Available |
| Recovery without losing the wallet | Awkward: the bearer was the wallet | Yes: `device_keys` is a rotatable pointer |
| A subpoena of both databases cannot join identity to usage | Yes | **No. This is what was given up.** |

The trade was accepted when Virtues had very few customers: the operations in
the top rows were all missing, and the privacy property protected almost
nobody. That changes as the customer count grows, which is why v2 (§10) is
written down.

---

## 7. Endpoints

The route tables are in `services/virtues-atlas/src/routes/` and
`services/virtues-api/src/main.rs`. The rules about them:

- **`POST /billing/checkout/sessions` is the only Atlas route that opens a
  subscription checkout.**
- **`POST /webhooks/stripe` is signature-verified and idempotent.**
- **Reach is not entitlement-gated.** `POST /relay/config` tells any linked
  server which relay to home on. The relay admits everyone and defends itself
  with rate limits ([open-relay.md](../record/open-relay.md), 2026-08-31).
  `/relay/authorize` and `/iroh/register` are deleted; the superseded design
  is in [relay-control-plane.md](../archive/relay-control-plane.md).
- **Every virtues-api `/internal/*` route is gated by the internal secret**,
  which only Atlas and virtues-api share: `device`, `device/revoke`,
  `credit`, `block`, `unblock`, `blocklist`.
- **The OAuth proxy serves a connect only to the key that started it.** The
  server registers each connect at `/{provider}/sessions` with its key, and
  `/exchange` serves only that key (`routes/oauth.rs`).
- Atlas has a `/diag/install` receiver that nothing posts to, and
  `/diag/crash` for the crash beacon ([recovery.md](recovery.md#diagnostics)).
- There is no `POST /voucher` and no `POST /v1/redeem`.

---

## 8. Housekeeping

- **virtues-api sweeper** (`sweeper.rs`) runs hourly. It deletes `wallets`
  past `expires_at + WALLET_GRACE_DAYS`, which cascades to `ledger` and
  leaves `device_keys`, and deletes expired `blocklist` rows. It reclaims
  space and does no privacy work.
- **Atlas** has no sweeper. It stores no usage and no per-call state.

---

## 9. Home-server client

The server talks to the cloud through `virtues-core/src/virtues_api/`.

- **Every call to a Virtues AI or utility upstream goes through
  `BearerClient`** (`client.rs`), which attaches the device api_key. That
  covers buffered AI calls, the streaming agent loop
  (`agent/stream.rs`), image generation (`api/image_gen.rs`), places, web
  search and Unsplash. Do not add a second client.
- **No server path sends `X-Internal-Secret`.** That header is for Atlas and
  virtues-api only.
- **Core does not read `AI_GATEWAY_API_KEY`** outside an ignored live test.
- **A 402 is not retried blindly.** On `wallet_empty` the client tries one
  auto top-up through Atlas and retries; any other 402 surfaces to the
  owner.
- **The api_key is one rotatable credential.** There is no refresh and access
  token pair. `renew.rs` keeps an old name and contains the key's lifecycle
  (`store_api_key`, `read_api_key`, `has_api_key`) plus `auto_topup`,
  `fetch_entitlement`, `fetch_portal_session` and `fetch_checkout_session`.
- **`link.rs`** is the server side of §4.1, driven by
  `POST /api/billing/link/start` and `GET /api/billing/link/status`
  (`server/api/settings.rs`). `POST /api/billing/subscribe` upgrades a
  linked free account.
- **`/api/subscription` is local-first.** It reads the vault for the api_key
  and does not call the cloud.
- **Atlas never exposes a billing UI.** `/api/billing/portal` asks Atlas for
  a Stripe Customer Portal session and returns `{url}`. Card, invoice and
  cancellation management all happen on Stripe.

---

## 10. Open / deferred

- **Blind unlinkability (v2). Not built.** It would restore the property §1
  says we gave up, with [RFC 9474](https://www.rfc-editor.org/rfc/rfc9474.html)
  blind signatures. A user-visible promise is attached to it, so it must not
  be dropped without a decision.
- **Device-link smoke test against real Stripe.** Not done; it needs a live
  Stripe test account.
- **Dunning recovery beyond `past_due`** (a full retry and grace flow). Not
  built.

---

## 11. Behavioral blocklist

Implemented in [`blocklist.rs`](../../services/virtues-api/src/blocklist.rs).

- **It is keyed on `key_hash`**, the SHA-256 of the api_key, and never on a
  customer record.
- **Blocks are cooldowns with a TTL, never permanent bans.** Usage has no
  appeal channel, so a permanent false positive could not be undone.
- **Enforcement:** the key auth layer checks `is_blocked` after resolving the
  account and answers 403 `blocked`.
- **Rate blocking only observes by default.** Each authenticated request
  counts against a per-key fixed window. Passing
  `BLOCKLIST_RATE_LIMIT_PER_MIN` flags and logs the key, and blocks only
  when `BLOCKLIST_RATE_AUTOBLOCK=true`, for `BLOCKLIST_BLOCK_TTL_SECS`. It is
  off because one api_key carries a whole server's traffic (background jobs,
  chat, parallel tool calls, autocomplete), and spend is already bounded by
  the wallet, so a false positive would lock out a paying household for
  little benefit. Turn it on only with a threshold known to clear real
  peaks.
- **Introspection:** `GET /internal/blocklist` returns `autoblock_enabled`,
  the rate ceiling, active blocks and the flagged watchlist.
- **Manual:** `POST /internal/block` and `POST /internal/unblock` take a
  `key_hash` learned from virtues-api's own abuse logs.
- The in-memory map is the hot path. The `blocklist` table is a restart
  snapshot, reloaded on boot and swept hourly.

---

## 12. The voucher model (superseded)

Nothing in this section runs today, and every table and endpoint it used is
deleted (dropped in
[`0005_accounts_ledger.sql`](../../services/virtues-api/migrations/0005_accounts_ledger.sql)).

Atlas and virtues-api shared no column. A one-time voucher passed from Atlas
to virtues-api through the owner's own server, and virtues-api discarded
which bearer redeemed it, so neither side stored the full identity-to-usage
chain. §6 lists what that cost.
