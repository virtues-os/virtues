# Reliable change signals for Gmail and Google Calendar

**Written 2026-12-01. Slices 1 and 4 built on wave the same day, not run on a server. Gmail stays at 15 minutes because each call is billed.** Goal: a change in Gmail or
Google Calendar reaches your server within seconds to a couple of minutes,
and a missed signal never costs more than one scheduled sync interval.

## Who this is for

- **Narrative seeker and quantified self.** "What did Nick say this morning?"
  and "how much of today is booked?" are wrong answers when the mail or the
  event landed ten minutes ago and the sync has not run yet. Both primaries
  get answers that include the last few minutes.
- **Tech prosumer.** An event made on the phone shows up on the server almost
  at once, which is the kind of thing people notice and mention.
- **Recovery.** Nothing changes for them. This adds no counts, streaks or
  alarms.
- **Data sovereign.** Each option below changes what passes through
  `api.virtues.com` or Truto. The privacy boundary rows are part of each
  slice, and the plan picks the option that sends the least.

## What exists today

### Google Calendar has push, end to end

1. The box asks virtues-api for its push id (`POST /v1/push/id`) and writes
   it into each calendar sync skill's state (`virtues-core/src/scheduler/google_push.rs`,
   `hand_out`). It does this once an hour.
2. The calendar sync skill starts a Google watch on each calendar it owns,
   writes to or reads, except published calendars and free/busy-only ones.
   The watch lasts 30 days and is renewed a day before it ends. A failed watch
   is retried a day later (`skills/google-calendar-sync/src/main.rs`,
   `start_watch`, `wants_watch`).
3. Google calls `POST /v1/push/google/calendar` with no body. virtues-api
   keeps the channel id in `push_pending`, at most 200 per box, and answers
   200 to everything (`services/virtues-api/src/routes/push.rs`).
4. The box holds `GET /v1/push/wait` open for 25 seconds at a time and gets
   the channel ids back. It runs **every** calendar sync skill on the box with
   those ids as `push_channels`. A skill that is already running is tried four
   more times, 30 seconds apart, and the signal is then dropped.
5. The skill syncs the calendars whose watch id is in `push_channels`, plus
   any calendar that is due anyway. A watched calendar is due every 15
   minutes, so a lost signal costs at most 15 minutes. That check is hourly
   since 2026-12-01.

The box never takes an incoming call. That keeps this working behind home
routers and is worth keeping for Gmail too.

### Gmail has no push

`google-gmail-sync` runs on `cron 0 */15 * * * *`. In history mode a quiet run
is one `history.list` request. A forgotten `historyId` (404) falls back to a
baseline listing (`skills/google-gmail-sync/src/main.rs`). New mail takes up to
15 minutes to arrive.

### Two ways an account reaches Google

- **Through Truto** (`api_base` set on the credential): box →
  `api.virtues.com` → Truto → Google, with Truto's verified Google app. This
  is the default for new Google sign-ins since 2026-11-20
  (`services/virtues-api/src/routes/vendor.rs`).
- **Direct**: box → Google, with our own Google OAuth client
  (`services/virtues-api/src/routes/oauth.rs`). A few older accounts still
  connect this way. Moving everyone back to this path waits on our own app
  passing Google's security assessment ([google-write-access-plan.md](google-write-access-plan.md)).

## What Google guarantees

From Google's documentation, read 2026-12-01:

- **Calendar push is not reliable by design.** "Notifications are not 100%
  reliable. Expect a small percentage of messages to get dropped under normal
  working conditions." Google retries only on 500, 502, 503 and 504, and the
  docs give no retry schedule. A periodic sync is required alongside push.
- **Calendar channels do not renew.** A new channel with a new id replaces an
  old one, and both may deliver for a while. The default TTL is 7 days; Google
  may cut a longer one short. `calendarList` can be watched too, once per
  account, and it fires when a calendar is added to the list.
- **Gmail push goes through Google Cloud Pub/Sub only.** `users.watch` names a
  Pub/Sub topic, and the topic "must exactly match your Google developer
  project id (the one executing this watch request)". The watch must be
  renewed at least every 7 days; Google recommends daily. The notification
  is `{"emailAddress", "historyId"}` and nothing else. At most one
  notification per second per mailbox; more are dropped. "In rare situations,
  notifications might be delayed or dropped", and Google recommends calling
  `history.list` after a quiet period.
- **Pub/Sub retries properly.** Any answer other than 102, 200, 201, 202 or
  204 is redelivered, with backoff, for up to 7 days by default. A push
  subscription can sign each delivery with an OIDC token, which the endpoint
  verifies (issuer, audience, service account email).
- **Gmail history** is "typically available for at least one week" and may be
  shorter. A 404 means a full sync.

## The constraint that decides Gmail

A Gmail watch made through Truto runs under Truto's Google project, so its
topic has to be in Truto's project. We cannot create a topic there. That
leaves three options for Gmail:

| Option | Works for | What passes through | Latency |
|---|---|---|---|
| **A. Google push, our own project.** Pub/Sub topic in our Google project, push subscription to `api.virtues.com` | Direct accounts only, so everyone once our own app is verified | The mailbox address and a `historyId`, in memory at `api.virtues.com` | Seconds |
| **B. Truto's inbound webhooks.** Truto forwards `record:*` events to us | Truto accounts, if Truto supports Gmail this way, which its docs do not say | By default the whole message, in Truto's unified shape plus Google's raw payload, at `api.virtues.com` | Seconds |
| **C. A faster poll.** Gmail sync every 1 or 2 minutes | Both paths, today | Nothing new; one `history.list` call per run, logged by Truto with its query | 1 to 2 minutes |

**Calls through the sign-in vendor are billed per call.** A faster poll
multiplies the calls each account makes, all day, whether or not mail
arrives, so C costs too much for accounts signed in through the vendor.
Calendar change signals
cost nothing, because Google calls `api.virtues.com` directly. The figures
are kept outside this repo.

B is barely documented: Truto's table
of record events lists "Emails: Google" and nothing else, its only Google
webhook guide is for Drive, where you create and renew the watch yourself,
and record events need its Unified Emails API, a separate product.
For Truto accounts, a mailbox's own Gmail watch would have to publish to a
topic in Truto's project, which Truto does not document offering.

Every sign-in made through virtues-api already passes its Gmail responses
through `api.virtues.com` in transit (`agents/build/privacy-boundary.md`),
so a Truto event reduced to "this account changed" and stored nowhere would
add no new party. Cost and what the vendor supports are what stop B, not
the data path.

The plan is **Gmail every 15 minutes through Truto, a question to Truto
about forwarding a bare Gmail change signal, and A once our own Google app
is live.**

## Gaps in the calendar path

Found reading the code on 2026-12-01:

1. **A new account waits up to an hour for its watches.** The box hands out
   the push id at its hourly refresh, so a calendar connected just after a
   refresh syncs every 15 minutes for the first hour.
2. **Every signal runs every calendar skill.** A box with three Google
   accounts runs all three syncs for a change in one. Each run still skips
   calendars that are not due, but the processes start, connect and write a
   run row.
3. **A signal that finds the skill busy is dropped after two minutes.** The
   change then waits for the 15-minute schedule. A burst of edits during a
   long run hits this.
4. **Nobody can tell when a watch has gone quiet.** If Google stops sending
   for a channel, the 15-minute schedule hides it. Nothing compares what the
   scheduled runs found with the signals that arrived.
5. **New calendars wait up to a day.** `calendarList` is cached for 24 hours
   and not watched.
6. **`push_pending` never expires.** A box that never comes back keeps its
   200 rows forever.
7. **Run rows pile up.** Nothing prunes `app_skill_runs`. A faster Gmail poll
   adds 720 to 1,440 rows a day per account.

## Design

### One signal router on the box

Replace the calendar-only loop with one router that serves every Google
signal:

- virtues-api returns each pending signal as `{kind, channel}`: kind is
  `calendar` or `gmail`. The calendar route keeps its path; Gmail gets
  `POST /v1/push/google/gmail`.
- The box keeps a map of channel → skill, built from each sync skill's state
  (`watches` for calendars, the mailbox key for Gmail), and runs only the
  skill that owns the channel. An unknown channel is logged and dropped.
- **Busy means run again.** When the skill is running, the router marks it
  as owing a run and starts one as soon as the current run ends, with every
  channel collected meanwhile. One owed run per skill, however many signals
  arrive. This replaces the four 30-second retries.
- **Hand out the push id when a sync skill appears**, not only at the hourly
  refresh. The router re-reads the skill list when a credential is added
  (the same moment the skill row is created), so the first run already has
  `push` in its state.

### Calendar watch health

- **Watch `calendarList`** once per account. Its signal makes the next run
  re-list calendars, so a new calendar is watched within a minute of being
  added.
- **Record when each watch last signalled**, in the skill's state next to
  `watches`. When a scheduled run finds changes on a watched calendar that
  had no signal since the last run, count it as a missed signal for that
  watch. Two missed signals in a row restart that watch early.
- **Put the counts in the run summary**: signals received, changes found on
  schedule, watches restarted. This is how we find out whether push is
  working, and it costs nothing to keep.

### Gmail, now: every 15 minutes

- `google-gmail-sync` stays on its 15-minute schedule. A faster poll costs
  more in billed calls than it is worth.
- Gap 7 is handled anyway: the sweeper prunes old quiet run rows.

### Calendar backup check: hourly

- A watched calendar is checked without a signal once an hour
  (`WATCHED_EVERY_SECS` in `skills/google-calendar-sync/src/main.rs`), down
  from every 15 minutes, to cut those calls by three quarters. A lost
  signal can now leave a calendar up to an hour behind.

### Gmail, later: Google push for our own app (option A)

**In our Google project** (console steps the owner does, once):
1. A topic, `gmail-changes`, with `gmail-api-push@system.gserviceaccount.com`
   allowed to publish.
2. A push subscription to `https://api.virtues.com/v1/push/google/gmail`,
   signed with an OIDC token from a dedicated service account, exponential
   backoff, 7-day retention, and a dead-letter topic after 20 tries.

**At virtues-api:**
- The route verifies the token: Google's signature, issuer, the audience we
  set, and the service account's email.
- It decodes `{emailAddress, historyId}`, computes an HMAC of the lowercased
  address with a key only virtues-api has, and looks that up in a new table
  `push_mailboxes (mailbox_hmac, push_id)`. It records a pending signal
  `{kind: gmail, channel: mailbox_hmac}` and forgets the address and the
  `historyId`. The box reads its own history from Google, so the id is not
  needed.
- It answers 200 when the signal is recorded or the mailbox is unknown, and
  500 when the database fails, so Pub/Sub delivers it again. This is the one
  real difference from the calendar route, where a 500 buys nothing.
- `POST /v1/push/mailboxes` lets a box register or remove its mailbox. The box
  sends the address once, virtues-api stores only the HMAC, and the response
  tells the box the channel key to expect.

**In the Gmail sync skill** (direct accounts only):
- Call `users.watch` with the topic once a day, and on the first run after
  registering. Call `users.stop` when the account is disconnected.
- Watch every label except drafts, spam and trash if the label filter allows
  it. A draft's autosave is a new message each time and would otherwise
  signal every few seconds while someone types. Test this; the docs disagree
  on how the filter is written.
- Keep the 15-minute schedule as the fallback, as calendars do.

**Privacy boundary:** a new row. "A Gmail mailbox on our own Google app
changes: Google Pub/Sub calls `api.virtues.com` with the mailbox address and
a history number. `api.virtues.com` keeps an HMAC of the address, linked to
the box's push id, and discards the address and number after the lookup. No
message, subject or sender passes through."

## Reliability targets

| Measure | Calendar (push) | Gmail now (poll) | Gmail later (push) |
|---|---|---|---|
| Change to row, typical | under 30 s | under 15 min | under 30 s |
| Change to row, worst case | 1 hour | 15 min | 15 min |
| Signals lost to a busy skill | none | not applicable | none |

The box logs the time from signal to finished run, so the typical number can
be read off a real server instead of guessed.

## Slices

1. **Router on the box. Built.** A signal runs only the skill whose saved
   `watches` hold its channel (`owners_of` in
   `virtues-core/src/scheduler/google_push.rs`). A signal that finds the
   skill running is kept in the runner's start-again map with every other
   signal that arrives meanwhile, and runs once when the run ends
   (`owe_signals` in `virtues-core/src/skill_runner/mod.rs`). The push id is
   handed out on every pass of the wait loop, about every 25 seconds, and a
   skill that was missing it runs at once to start its watches. The
   `{kind, channel}` shape moves to slice 5, since only calendars send
   signals until then.
2. **Calendar watch health.** `calendarList` watch, last signal per watch,
   missed-signal counting and early restart, counts in the run summary.
3. **virtues-api housekeeping.** Drop `push_pending` rows older than 7 days.
   Log counts per kind and outcome, as the calendar route does today.
4. **Run pruning and cheaper schedules. Built.** The 10-minute sweeper
   deletes a source sync's runs older than 7 days that wrote nothing, made
   no output or were skipped as busy (`prune_quiet_runs` in
   `virtues-core/src/maintenance/sweeper.rs`). Gmail stays at 15 minutes and
   the calendar backup check is hourly, because each call is billed. The
   2-minute Gmail poll was built and reverted the same day.
5. **Gmail push** (waits on our own Google app). `{kind, channel}` from
   `/v1/push/wait`, with bare channel ids still sent to older boxes. Topic
   and subscription,
   the OIDC check, `push_mailboxes` and the HMAC key, the mailbox
   registration route, `users.watch` and `users.stop` in the skill, the
   privacy boundary row and the manual page.
6. **Ask Truto** whether it can run a Gmail watch on its Pub/Sub topic and
   forward a bare "this mailbox changed" event to our webhook without the
   Unified Emails API. No code. Our own app is months away, so this is the
   only route to realtime Gmail before then.

Slices 1 to 4 do not depend on each other except that slice 2 uses the
router. Slice 5 waits on the security assessment in
[google-write-access-plan.md](google-write-access-plan.md).

## Decisions

Each has a default the plan uses unless the owner says otherwise.

1. **How often Gmail polls until push exists.** Decided 2026-12-01: every
   15 minutes, and the calendar backup check hourly.
2. **Truto's record events for Gmail (option B).** Default: no, unless Truto
   can forward a bare change signal without the Unified Emails API.
3. **How virtues-api finds the box for a Gmail notification.** Default: an
   HMAC of the address. The alternative is one Pub/Sub topic per box, routed
   by URL, which keeps no address mapping but needs virtues-api to create
   topics with an admin credential for our Google project.
4. **Run rows for quiet polls.** Default: keep them 7 days, then delete.
   The alternative is never writing a row for a run that changed nothing,
   which hides a poll that silently stopped.
5. **Watch `calendarList`.** Default: yes.

## Open questions

- Whether Google's Calendar domain verification still applies to the
  watch address. It is not on the current push page, and `api.virtues.com`
  already receives calls, so it is either met or gone.
- The exact `labelFilterBehavior` spelling for Gmail watch, and whether an
  exclude filter covers drafts.
- Pub/Sub pricing at our volume; the pricing page did not load during
  research.

## Sources

- [Gmail push notifications](https://developers.google.com/workspace/gmail/api/guides/push)
- [Gmail users.watch](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users/watch)
- [Gmail synchronization](https://developers.google.com/workspace/gmail/api/guides/sync)
- [Calendar push notifications](https://developers.google.com/workspace/calendar/api/guides/push)
- [Calendar synchronization](https://developers.google.com/workspace/calendar/api/guides/sync)
- [Pub/Sub push subscriptions](https://docs.cloud.google.com/pubsub/docs/push)
- [Authenticating push subscriptions](https://docs.cloud.google.com/pubsub/docs/authenticate-push-subscriptions)
- [Pub/Sub retry policy](https://docs.cloud.google.com/pubsub/docs/subscription-retry-policy)
- [Truto inbound vendor webhooks](https://truto.one/docs/guides/webhooks/inbound-vendor-webhooks.md)
- [Truto Google Drive guide](https://truto.one/docs/integration-guides/googledrive/)
