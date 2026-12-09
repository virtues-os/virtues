# Reminders — the box's way of reaching the owner

**Status:** Phase 1 (the address) is built, and the stable tag `v0.1.1`
carries it (tags read 2026-12-01). Phase 2 (the signer) was built on `wave`
on 2026-12-08 and is in no release. Neither is verified on a device.
`aps-environment` is in `virtues_iOS.entitlements`, virtues-api signs at
`/v1/apns` once `APNS_KEY`, `APNS_KEY_ID` and `APNS_TEAM_ID` are set, and
your server sends its notice list, reminders included, to every phone with
a push address (`virtues-core/src/api/notices/push.rs`). Until then the Mac
app and the recording phone show the same list without push
([inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md), slice 8), and
the phone still does whenever push cannot reach it. Phase 3 (reminders as a
skill) is not built.

A skill can be woken, check a gate and write data. It cannot reach the owner.
The box has a key for each device (`app_device.endpoint_id`) and, before
phase 1, no address for anything: every path into the box is something else
dialing in. A reminder is the first thing that needs the box to dial out.

## Scope

Revised 2026-10-05 by
[archive/notifications-plan.md](../archive/notifications-plan.md). A reminder
is the owner's object and word: they say a sentence in chat and it comes back
later. What it sends is a notification, one object shared with broken
streams, skills and the box's own warnings. There is no category matrix and
no per-source toggle. A reminder is a skill row, listed, opened, edited and
deleted like any other.

Triggers, gates and limits are in
[build/skill-shape.md](../build/skill-shape.md). Data triggers
(`new <table>`) are built, so phase 3 no longer waits on them.
`on <date> at <time>` runs once and archives itself, `limit:` takes
`N runs per hour`, and a data trigger gets `6 runs per hour` by default. The
iroh socket wedge is in `agents/record/reach-reliability.md`.

## Delivery

**The box decides, APNs delivers, the phone displays.** There is one path.
Most conditions worth a reminder are SQL over the owner's data, need
inference, or span sources, so the phone cannot evaluate them.

**The push carries the reminder text.** The phone makes no dial on the
visible path, and the push works when the box is asleep, offline or wedged.

**Privacy by phase.** Phase 2 sends the text in plaintext: Apple and our
signer can read every reminder in transit, and the manual must say so in
those words. Until v2 encrypts to a key only the device has, no page may
claim the payload is private.

Budget the payload well under APNs' 4 KB, because AEAD overhead and base64
expand it in v2 and `413 PayloadTooLarge` is silent for the owner. Truncate
the text before encrypting.

### Who signs

An APNs JWT must be signed by a key of the Apple team that publishes the app.
A p8 cannot be scoped to a customer or a device, so shipping one to every box
would hand every owner a global capability. Three tiers, one code path:

1. The box has its own APNs credential (a DIY owner with their own Apple team
   and build): it signs locally and never touches our cloud.
2. The box has an account: our signer relays.
3. Neither: no push. Reminders wait on the box and the app finds them.

`VIRTUES_PUSH_SIGNER_URL` and the local-p8 path make tier 1 work. Neither is
in the code yet. Per request the signer sees the box's `api_key`, the
device's APNs token, the source IP, and in phase 2 the reminder text. It
calls APNs, hands the status straight back, and stores nothing.

### Time Sensitive

A self-serve capability, policed at App Review by usage. Set it per reminder,
never globally: if everything is time-sensitive the owner's notification
summary stops working and they turn the app off.

## Schema, built in phase 1

- `app_device.push_address`: the address, on the row whose revocation
  already ends reachability.
- `app_device.push_address_at`: when the box last heard the address was good,
  bumped on every accepted report. A 410 cannot be handled without it.

The phone reports an explicit `null` address when notifications are off, so
"can the box reach this phone" has one source. **Never name any of these
`device_token`:** APNs uses those words for its token, and this codebase has
used them for a pairing bearer.

## Rules the evaluator enforces

A model can ignore a line in a prompt, so each rule that must always apply is
in the evaluator.

- **A reminder never fires about a row older than itself.** The evaluator
  injects an `occurred_at` floor. Without it, a source that backfills years
  sends a burst about old rows.
- **Fire once per subject,** keyed on reminder and subject. The model
  declares what the subject is (a transaction id, an email id, a day).
- **Downtime collapse.** If the box was off and six became true, fire the
  most recent, collapse the rest, and say how many.

## Silent failures

**A stale address fails silently and forever.** APNs tokens rotate on
restore-from-backup, reinstall, and sometimes OS updates. Let only
device-class errors touch a device row:

- **410 Unregistered:** device. The response carries the time the token died.
  If `push_address_at` is newer, a stale send raced a fresh registration, and
  the address must not be deleted.
- **400 BadDeviceToken:** configuration, usually sandbox against production.
  Treated as "device gone", every debug build unregisters a tester's phone.
- **403 Expired or InvalidProviderToken:** our JWT. It must never touch a
  device row, or one bad key unregisters the fleet.
- **413:** payload. **429 and 503:** retry, back off, touch nothing.

If the owner disabled notifications, APNs returns 200 and nothing displays.
Only the phone knows, so it reports a `null` address on every foreground and
Devices says so in plain words. The phone re-registers on every launch.

## Out-of-band wake on the same key

The same APNs key can wake a device whose iroh socket has wedged, with a rare
`content-available` push. Keep it a separate concept in the schema and the
vocabulary: a wake is plumbing and a reminder is the owner's object.

## Phases

1. **Address.** Built. What later phases inherit:
   - The two columns are written together and cleared on every revoke path
     (`api/devices.rs`).
   - The token reaches the box through Rust (`virtues_report_push_address`
     in the reach plugin, `virtues_reach_client::push`), because JS may not
     exist when iOS delivers a token.
   - Tauri forwards no remote-notification callbacks to plugins, so
     `PushRegistrar.swift` attaches them to tao's app-delegate class at
     runtime (`class_addMethod`). **The first device test is whether that
     hook fires.**
   - iOS shows nothing for a notification that arrives while the app is
     in front unless a `UNUserNotificationCenterDelegate` asks with
     `willPresent`. None does, which matches `NoticePoster`'s rule that
     nothing posts while the app is open.
2. **Signer.** Built 2026-12-08, not released, not tried on a device:
   - virtues-api's `routes/apns.rs` signs an ES256 token with the key
     (`virtues_helpers::crypto::apns`), keeps it 50 minutes, sends over
     HTTP/2 and passes Apple's answer back. It stores nothing and logs no
     text.
   - The phone does not say which of Apple's servers its address belongs
     to. The signer tries production, and sandbox only after production
     answers `BadDeviceToken`, so a build run from Xcode costs a second
     request per notification.
   - Your server sends the notice list (`api::notices`), not only
     reminders, so the four kinds the owner chose reach the phone the same
     way. `app_notice_deliveries` records per phone and notice whether it
     went by push or was the phone's to post; the list marks each notice
     `pushed` for the phone asking, and `NoticePoster` posts only the rest.
     A phone's first pass sends nothing, as the phone's own first list only
     seeds.
   - The answers are handled as "Silent failures" above says.
   - `apns-expiration` is 24 hours, how long a message or reminder stays on
     the notice list.
   - A tap opens the notice's page. Each notification carries the notice's
     `route` (beside `aps` in a push, in `userInfo` when the phone posts
     it), `NotificationTaps.swift` keeps it, and the phone shell opens it
     (`notificationTaps.ts`).
   - Not built: `VIRTUES_PUSH_SIGNER_URL` and the local-p8 path (tier 1).
3. **Reminders.** The skill archetype, the evaluator rules, the authoring
   loop, and the Devices and skill pages.

**v2, deferred: the encrypted payload and a notification-service extension.**
Only the `alert` field changes. The cost is the plumbing: a second Xcode
target inside a Tauri-generated project, an App Group and shared keychain
group, and a fallback body for when the extension times out.
`virtues_helpers::crypto::seal_aes_256_gcm` seals as
`nonce(12) || ciphertext || tag(16)`, which CryptoKit's
`AES.GCM.SealedBox(combined:)` reads. Mint 32 random bytes at pair time and
send them over the authenticated iroh channel. **Do not derive the key from
the device's iroh key,** which would make one key authenticate and encrypt.
There is no forward secrecy; whoever steals the key already has that device's
iroh credential.

## Rejected options

- **Local-only notifications** (location and calendar triggers on the
  phone): a second mechanism for a thin slice. Dropped 2026-09-22.
- **Holding the iroh endpoint up so the box can dial the phone.**
  Backgrounded, the drain loop ticks every 300 s, waits
  `CONSTRAINED_DRAIN_SECS` (900 s) on an expensive radio, and parks when the
  outbox is empty. The extension is a separate process and could not use the
  endpoint anyway.
- **A heartbeat drain** on an empty outbox: a dial every five minutes.
- **A contentless wake plus a fetch from the extension:** a cold iroh dial
  on the visible path, failing when the box is unreachable.
- **Mac-first notifications for reminders.** Dropped 2026-09-22. The Mac app
  does show the notice list since 2026-12-01.
- **A channel list** (Telegram, Slack, email) with the owner's credential:
  it turns delivery into a settings screen. Kept in reserve.
- **Linq or iMessage as the channel.** Every reminder would cross a vendor's
  servers in the clear, and the DIY tier gets no account.
- **Web Push / VAPID.** It does not work in a WKWebView.
- **Blind tickets** (Privacy Pass at the signer): the signer still sees the
  source IP.

## Open

- Whether to pursue the Time Sensitive capability now or after phase 3.
- Whether the drain cadence should tighten while a reminder depends on
  phone-sourced data. Measure the battery cost of a shorter
  `CONSTRAINED_DRAIN_SECS` on a real device first.
- Whether 24 hours is right for `apns-expiration`. It was set on
  2026-12-08 to match the notice list; nobody has decided otherwise.
- Whether a fired reminder lands in chat as something the owner can answer
  ("did it" / "remind me tomorrow"), or ends.
