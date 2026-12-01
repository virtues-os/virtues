# Reminders — the box's way of reaching the owner

**Status:** Phase 1 (the address) is in staging prereleases from
`v0.1.10-staging.84` (efe49f8f box, dcb8613c phone, a29d8e80 audit fixes); no
stable release carries it, and it is unverified on a device. **Nothing sends:**
`aps-environment` is still absent from `virtues_iOS.entitlements`, so
registration fails, the phone reports itself unreachable, and both screens say
so. The step is the owner's: enable Push Notifications on the App ID in the
developer portal first, *then* add the entitlement — the other order breaks
signing. Phases 2 (signer) and 3 (reminders) are not built. Without push,
the Mac app and the recording phone already show your server's notices,
reminders included, by asking for them on connections they already make
([inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md), slice 8); push
is meant to deliver that same list.

A skill can be woken, can check a condition, and can write data.
It cannot *reach the owner*. [archive/applets-next-plan.md](../archive/applets-next-plan.md) (Persona) states this
when it marks Persona "v2 — not yet authorable": *no inbound wake, no channel,
no send capability — a model following the recipe today authors dead
manifests.* This plan builds the channel.

## Background: keys and addresses

A connection has two halves: **a key**, which is how a thing proves it is
itself, and **an address**, which is how you reach it. The box models keys
well — `app_device.endpoint_id` is an allowlisted iroh key and
`middleware::auth` says outright that the key *is* the credential. It has no
address for anything. Every path into the box is something else dialing in.

A reminder is the first thing that needs the box to go the other way.

## Scope

**Revised 2026-10-05 by [archive/notifications-plan.md](../archive/notifications-plan.md).** A
reminder is still the owner's object and the owner's word: they say a sentence
in chat and it comes back later. What it *sends* is now a notification — one
object shared with broken streams, skills and the box's own warnings — and
the delivery invariants and APNs signer below are that plan's router and first
push destination. "No notifications room" no longer holds; "no category
matrix, no per-source toggles" still does, and is enforced there.

A reminder is a skill row: it can be listed, opened, edited and deleted like
any other. It is inspectable because the owner wrote it.

## Decisions already made elsewhere

- **Wake and condition** — `agents/record/applets.md` (wake/gate/life). *Trigger =
  who wakes you; condition = what you check once awake.* Data triggers
  (`trigger=data:data_location` + `condition="speed < 5"`) are phase 4 there.
  This plan **depends on** that phase and adds nothing to it.
- **One-shot vs standing** — already the `until` field: absent = forever,
  `"once"` = first success, SQL bool = archive when true. Nothing new needed;
  the authoring model must simply fill it, and the UI must show what it chose.
- **Rate limiting** — `max_runs` per hour/day, already marked mandatory before
  data triggers light up composition loops.
- **Chat authoring** — `agents/record/applets.md`.
- **The iroh socket wedge** — `agents/record/reach-reliability.md` and iroh#4289, still
  open upstream as of 2026-09-22.

## Delivery

### Why APNs, and why it is not a fallback

Earlier drafting assumed most reminders could be evaluated on the phone
(`UNLocationNotificationTrigger` and calendar triggers fire with no network at
all). **That assumption is wrong for this product and the idea is dropped.**
The overwhelming majority of conditions worth reminding about need the box:
they are SQL over the owner's data, or they need inference, or they span sources.
A phone cannot evaluate "a charge over $500 posted" or "Nick finally replied
about the lease". Keeping a second, local mechanism for the thin slice iOS can
evaluate would be two mechanisms for one concept, and the thin slice is not
worth it.

So **the box decides, APNs delivers, and the phone displays.** There is one
path.

Holding the iroh endpoint up to let the box dial the phone was also considered
and dropped, for two reasons; either one is enough. First, measured from the code:
backgrounded, the drain loop ticks at 300s, holds to `CONSTRAINED_DRAIN_SECS`
(900s) on an expensive radio, and **parks the endpoint entirely when the outbox
is empty** — so the phone is reachable roughly 3–8% of the time when it has
data to send and 0% when it does not. The phone opens those windows only when it
has something to send; it is never listening. Second, an iOS notification-service
extension is a **separate process** and cannot inherit the app's endpoint, so
holding one up would not speed the notification path by a single millisecond.

### The push carries the text

The push **carries the reminder text**; APNs allows ~4KB, which is ample. This
replaces a contentless-wake-plus-fetch design:

- No dial from the phone on the user-visible path, so no 1–5s cold start, no
  30s ceiling, and no fallback banner that says something useless.
- **It works when the box is asleep, offline, or wedged** — which is exactly
  when a fetch design fails.

**What that means for privacy, by phase.** Phase 2 sends the text in
**plaintext**: Apple and our signer can read every reminder in transit, and the
manual must say so in those words. Encryption to a key only the device holds
arrives in v2 with the notification-service extension (see Phases); only then
can the docs claim *"content is encrypted, so transit does not matter"*,
because encryption enforces it. Until v2 ships, no surface may claim the
payload is private.

Budget the payload well under 4KB: AEAD overhead plus base64 expands it in v2,
and `413 PayloadTooLarge` is a silent failure for the owner. Truncate the text
**before** encrypting, never after.

### Who signs

An APNs JWT must be signed by a key belonging to the Apple team that publishes
the app. That is ours, because we publish it. The capability is centralized by
Apple's design and cannot be delegated per-owner: a p8 cannot be scoped to a
customer or a device, so shipping one to every box would hand every owner a
global capability. Three tiers, one code path:

1. Box holds its own APNs credential (a DIY owner with their own Apple team and
   their own build) → signs locally, never touches our cloud.
2. Box has an account → our signer relays.
3. Neither → no push. Reminders wait on the box and the app finds them.

`VIRTUES_PUSH_SIGNER_URL` plus the local-p8 path is what makes tier 1 actually
work, so our signer is a default and not a hard dependency.

**What the signer sees.** Blind tickets were considered and
rejected (see Rejected options), so the signer could correlate requests; it is
designed to store nothing instead. Per request it sees the calling box's `api_key` (so, the account),
the device's APNs token, the request's source IP, and in phase 2 the reminder
text. It calls APNs, hands the status straight back to the box, and stores
nothing: feedback is **request/response, not callback**, so no correlation is
needed at any point. A box that wants none of this takes tier 1 and signs
locally.

### Time-sensitive

Time Sensitive is a self-serve capability, not one of the request-a-form
entitlements (that is Critical Alerts, a much harder ask). It is policed at App
Review by usage. The justification is the standard one: a reminder the owner
asked for, in their own words.

**Set per reminder, never globally.** If everything is time-sensitive the owner's
notification summary stops working and they turn the app off, which is worse
than a reminder landing an hour late. The authoring model proposes it; the
owner overrides it.

## Schema (built in phase 1)

Push authorization is not a second field: the phone reports an explicit `null`
address when notifications are off, so "can the box reach this phone" has one
source of truth.

| Column | Why |
|---|---|
| `app_device.push_address` | The address half of the pair, beside `endpoint_id`, on the row whose revocation already kills reachability for free. |
| `app_device.push_address_at` | When the box last heard this address was good — bumped on every accepted report, so it means *last confirmed*, not first registration. **Required** to handle a 410 correctly — see below. |

**Never name any of these `device_token`.** That name is already taken on the
wire by the pairing bearer (`PairingCompleteResponse.device_token`), and APNs
uses the same words for a different thing. This is the collision the
`node_id`/`endpoint_id` sweep existed to prevent.

## Invariants live in the evaluator, never in a prompt

A model routes around a prohibition in a system prompt, but it cannot use a
slot that does not exist. So anything that must always hold is structural, and only interpretation is left
to the authoring model.

| Rule | Where it lives |
|---|---|
| **A reminder never fires about a row older than itself.** | Evaluator injects an `occurred_at` floor. The authored SQL never sees the choice. Connect a finance source, it backfills two years, and without this the owner gets forty notifications about 2024 — which costs their trust in every reminder afterwards, permanently. |
| **Fire once per subject, not per evaluation.** | Evaluator, keyed on reminder + subject. The model declares *what the subject is* (a transaction id, an email id, a day) because that is a real grain decision; the dedupe itself is bookkeeping. |
| **One-shot vs standing** | `until`, already in the schema. Model fills it, UI shows it, owner corrects it. |
| **Downtime collapse** | Evaluator. If the box was off for a day and six became true, fire the most recent, collapse the rest, say how many. Same idea as `apns-collapse-id`. The model does not need to know the box was off. |

## Silent failures

The worst case is not latency. Typical delivery is about a second; a summary
can hold it to the next digest (time-sensitive fixes that); an offline device
is bounded by the `apns-expiration` we choose.

**The worst case is a stale address, which fails silently and forever.** APNs
tokens rotate on restore-from-backup, reinstall, and sometimes OS updates.
Classify every APNs response by whose fault it is, and let only device-class
errors touch a device row:

- **410 Unregistered** — device. But the response carries a **timestamp** for
  when the token died: if our `push_address_at` is newer, a stale send raced a
  fresh registration and we must **not** delete it. The time comparison is
  the guard; the 410 event alone is not enough.
- **400 BadDeviceToken** — *configuration*, usually a sandbox/production
  mismatch. Treat it as "device gone" and every debug build unregisters a
  tester's phone.
- **403 Expired/InvalidProviderToken** — our JWT. Must never touch a device
  row, or one bad key silently unregisters the fleet.
- **413** — payload. See the budget note above.
- **429 / 503** — retry, back off, touch nothing.

And the truly silent case is not an error at all: **if the owner disabled
notifications, APNs returns 200 and nothing displays.** Only the phone knows,
so the phone says so, as an explicit `null` address on every foreground.
Surface it in Devices in plain words —
*"This iPhone has not been reachable since Tuesday"* — because the detection is
worthless if nothing says so. Re-register on every launch, so most of this
heals itself the next time the app is opened.

## Out-of-band wake on the same key

The same APNs key also gives the box an **out-of-band wake** for a device whose
iroh socket has wedged (iroh#4289, still open) — the one channel that is not
iroh, for the case where iroh is the thing that is broken. A `content-available`
push, budgeted and rare, which is fine because it is needed rarely.

**Keep it a separate concept in the schema and the vocabulary even though it
rides the same key.** A wake that says "your phone thinks it is offline" is
plumbing; a reminder is the owner's object. Sharing the transport is fine. Sharing
a name is how `credentials` ended up storing two opposite trust directions.

## Phases

1. **Address** — built (see Status). What later phases inherit from it:
   - `push_address` + `push_address_at` (written together; `_at` means *last
     confirmed*, which is what an APNs 410's timestamp is compared against),
     re-registered on every foreground, explicit `null` when notifications are
     off, cleared on every revoke path.
   - The token reaches the box through Rust (`virtues_report_push_address` in
     the reach plugin, request builder `reach_client::push`), not JS, because JS
     is not guaranteed to exist when iOS delivers a token.
   - Tauri forwards no remote-notification callbacks to plugins, so
     `PushRegistrar.swift` attaches them to tao's app-delegate class at runtime
     (`class_addMethod`). **The first device test is whether that hook fires.**
   - Phase 2 also needs a `UNUserNotificationCenterDelegate` with
     `willPresent`: iOS shows nothing for a notification that arrives while the
     app is foregrounded unless the app asks.
2. **Signer.** Relay through `virtues-api`, `VIRTUES_PUSH_SIGNER_URL`, the
   local-p8 path, full response classification. **Plaintext payload** — the
   push carries the text and iOS displays it, no extension involved.
3. **Reminders.** The skill archetype, the evaluator invariants, the authoring
   loop, the Devices and skill surfaces. **Gated on data triggers** (see
   [archive/applets-next-plan.md](../archive/applets-next-plan.md), now built) for anything ingest-shaped; cron + condition
   covers the rest at a latency cost, exactly as that plan says.

**v2, deferred: the encrypted payload + notification-service
extension.** Everything above is unchanged by it — same column, same signer,
same registration, same error handling. Encryption changes only what goes in
the `alert` field. The Swift is about thirty lines; the cost is the plumbing
around it (a second Xcode target inside a Tauri-generated project, an App Group
and shared keychain access group for the key, a key minted at pair time, and a sane fallback body for when the extension times out and iOS
shows the payload unmodified). Build it once the feature has proven useful.

**The crypto itself is about an hour, and is not the reason to defer.**
`virtues_helpers::crypto::seal_aes_256_gcm` already exists, is CI-linted, and
seals as `nonce(12) || ciphertext || tag(16)` — byte-for-byte what CryptoKit's
`AES.GCM.SealedBox(combined:)` expects, so the device side is two lines and
needs no HPKE, no age, no curve conversion and no new dependency. The only
missing piece is a shared key, and it needs no agreement protocol: mint 32
random bytes at pair time and hand them over the iroh channel the
raw-public-key handshake has already authenticated, keychain on the device and
`TokenEncryptor` at rest on the box, exactly as `credentials` does it. **Do not
derive it from the device's iroh key** — that would make one key do both
authentication and encryption, the same kind of mixed role the Background
section warns about. The tradeoff we accept is no forward secrecy: a stolen device key
decrypts past pushes, which is tolerable because whoever holds it also holds
that device's iroh credential and therefore all of the owner's data. Overhead is 28
bytes plus base64, so a 200-character reminder is about 300 bytes against a
4KB budget. So the v1/v2 boundary is the extension: once the NSE is built,
encryption adds almost no work.

## Rejected options

- **Local-only notifications** (`UNLocationNotificationTrigger`, calendar
  triggers) as a tier. Covers a thin slice; a second mechanism for one concept
  is not worth it. Dropped 2026-09-22.
- **Holding the iroh endpoint up so the box can dial the phone.** Undoes
  endpoint parking, and the extension is a separate process that could not use
  it anyway.
- **A heartbeat drain** ("anything for me?") on an empty outbox. Spends a dial
  every five minutes forever to rebuild, worse, a connection Apple already
  maintains for every app on the device.
- **Contentless wake plus a fetch from the extension.** Superseded by carrying
  the text in the push: it put a cold iroh dial on the user-visible path and
  failed precisely when the box was unreachable.
- **Mac-first notifications** (for reminders; a Mac banner for a fix that can
  only happen on that Mac is allowed by `archive/notifications-plan.md`). Free to build and zero-infrastructure,
  but a desktop banner is a weak product surface and would not have told us
  whether the feature is any good. Dropped 2026-09-22.
- **A channel list — Telegram, Slack, Discord, Signal, email — with the owner's
  own credential.** It is more independent than APNs in one way
  (the box talks straight to the service and we are nowhere in the path). But
  it turns delivery into a settings screen, and the first version should push
  from the box to the owner's own phone. Keep it in reserve: once a destination field exists, each sink is about a day.
- **Linq / iMessage as the channel.** It is bidirectional and does more than a
  notification system — a reply loop, no app required, reaches every Apple
  device the owner owns. It was rejected for privacy reasons, not capability:
  **every reminder would transit a vendor's servers in the clear**, which
  contradicts the product's core privacy claim, kills the DIY tier (no self-hoster gets an account),
  and brings an A2P compliance stack — opt-out keywords, line reputation,
  volume ramps — to the job of telling someone their own reminder. Possible
  v2 as an **inbound** channel (the owner chooses to text their own box; the box
  is not sending their data out) or as an explicit per-reminder opt-out of the
  default.
- **Web Push / VAPID.** The only architecture needing no Apple team key, no
  signer and no entitlement — the box would sign with its own key. Rejected
  because it does not work in a WKWebView, so it would require owners to
  install a home-screen PWA *instead of* the App Store app. That would fork the
  product.
- **Blind tickets** (Privacy Pass at the signer). A week of work for a property
  that egress IP undermines anyway: it removes the durable database join but
  the signer still sees where the request came from. Instead, document what the
  signer sees (see "Who signs"). Revisit only if it becomes a real objection.

## Open

- Whether to pursue the time-sensitive capability now or after phase 3.
- Whether the drain cadence should tighten while a reminder depends on
  phone-sourced data. Needs the battery cost of a shortened
  `CONSTRAINED_DRAIN_SECS` measured on a real device first.
- What `apns-expiration` should be. It is the whole of "how long we keep
  trying" and nobody has picked a number.
- Whether a fired reminder lands in chat as something the owner can answer
  ("did it" / "remind me tomorrow"), or simply ends. That choice decides
  whether this is a plain reminder app or part of the assistant.
