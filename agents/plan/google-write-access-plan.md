# Google write access and Google's security assessment

**Written 2026-10-30. Slices 2 and 4 built 2026-11-19; the new scopes are live on the proxy.**
Slice 3 is built too. Slice 1 is partly built. Slices 5 to 7 are not started.
Let the assistant act on the owner's Gmail and Google Calendar: archive and
label mail, write drafts, and create or change events. Our own Google app
asks for broader scopes and passes Google's yearly security assessment (CASA).

## Decided

The owner's calls from 2026-10-30:

- "Bite the bullet and get the assessment done and modify permissions in
  gmail and calendar." Virtues passes the assessment with its own Google app.
- "Just google for now." Outlook is in
  [more-sources-plan.md](more-sources-plan.md).
- Drafting is wanted. It comes from `gmail.modify`.

**Changed since.** From 2026-11-20 a Google account can also sign in through
Truto's verified app, routed box → `api.virtues.com` → Truto → Google
(`services/virtues-api/src/routes/vendor.rs`,
`virtues-core/src/api/vendor_api.rs`). The code and
`agents/build/privacy-boundary.md` call this temporary, until Virtues has its
own verified app. The assessment below is how that step ends.

## Why we cannot skip the assessment

- **Google's rule covers any server.** The Gmail scopes page says "If you
  store restricted scope data on servers (or transmit), then you must go
  through a security assessment." The local-client exemption is gone from
  Google's current pages.
- **Local apps were made to do it anyway.** MailMate, which keeps mail on the
  Mac, was still required to by June 2024.
- **Our server can reach the mail.** The OAuth proxy redeems the code and
  runs every refresh with our client secret (`routes/oauth.rs`).
- **MCP does not change this.** Google reviews the OAuth app that asks for
  the scopes.

## Scopes

Checked against Google's scope pages on 2026-10-31. Live in `oauth.rs`.

- **`gmail.modify`** (restricted) replaces `gmail.readonly`. It covers
  archiving, labels and drafts, so `gmail.compose` is not asked for. It
  cannot permanently delete. It does allow sending; we build no send tool.
- **`calendar.events`** (sensitive, ordinary review) is added beside
  `calendar.readonly`, which the calendar list and the account lookup still
  need.

## Slices

Everything goes to Google in one submission after slice 6.

### 0. Where our app stands (read 2026-10-31)

- **Unverified, in production, external.** Users see Google's "unverified
  app" screen. The app was submitted once and not approved.
- **Branding is verified and published.** A pass lapses if it is not
  published within 7 days.
- **The 100-user cap applies.** Google counts it over the project's lifetime
  and never resets it, and an undeclared scope makes every sign-in count.
- **Data Access declares only `calendar.readonly`**, with no justification
  and no video.
- **The production client also lists `localhost` redirect URIs.** Move them
  to a development client before submitting.
- **The privacy policy describes Calendar read-only access only.** Its source
  is in the website repo. Slice 6 rewrites it.

### 1. Harden the proxy

An assessor tests the servers that handle Google data, which is
`virtues-api`. See
[account-plan.md](account-plan.md#oauth-proxy-and-entitlement).

- **In the code:** `/refresh` and `/sessions` require a known box key and
  answer 401 with `code` `missing_key` or `unknown_key`. A key outlives its
  wallet, so a free owner keeps syncing. `/exchange` requires the key that
  registered the session. Refusals are logged at warn with the reason only;
  a successful call leaves no line, and spans carry the route pattern, never
  the URI.
- **Trap:** released boxes read any 4xx from `/refresh` as a refused grant
  and show a reconnect prompt that does not help.
- **Not done:** turn on `OAUTH_REQUIRE_REGISTERED` once no released box
  starts a sign-in without a ticket, delete expired `oauth_session` rows on a
  timer (today the next sign-in deletes them), and review the rest of
  `virtues-api` against the assessment's requirements. Confirm what the
  running image has before relying on any of this.

### 2. Scopes and re-consent

Built. A reconnect adds the new scopes through `include_granted_scopes`. A
tool whose grant lacks them tells the owner to reconnect Google in Sources.
Not found in the code: a prompt on the Google source's page that asks an
older grant to add them.

### 3. Keep mail state current

Built: `skills/google-gmail-sync/src` reads `users.history.list` from a stored
`history_id` and updates `labels` on rows that changed.

### 4. Tools

Built in `virtues-core/src/tools/google.rs`.

- `email_archive` removes the `INBOX` label from a conversation and logs the
  reason. `undo: true` puts it back.
- `email_label` adds or removes a user label. `TRASH` and `SPAM` are refused.
- `email_draft` creates a draft, or replaces one it wrote, which it marks
  with an `X-Virtues-Draft` header.
- `calendar_event` creates, changes or deletes an event. A delete asks the
  owner first (`ToolExecutor::PERMISSION_REQUIRED`). Events it creates carry
  the private property `created_by: virtues`, and it sends no invitations.

There is no send tool. The owner sends from Gmail, so a prompt-injected email
cannot get the box to send mail as the owner.

### 5. The triage skill

Not built.

- `trigger: new communication_email`.
- It sorts each new message as needs you, for your information, or junk, by
  the model's judgment.
- `allowed-tools` has only `email_archive` and `email_label`, so an email
  that carries instructions can at worst archive mail, and every archive can
  be undone.
- It starts by suggesting. Once the owner has approved a sender's mail a few
  times, the skill archives that sender's mail on its own.
- What needs the owner goes into the morning brief's "Waiting on you" as
  sentences: who wrote, what they want, and by when.
- It shows no unread counts, no badge and nothing marked overdue.

### 6. Disclosure

The privacy policy names the model path and says no one trains models on the
data. Get that in writing from the gateway and each provider in the slots
first. The policy must also name Truto while accounts sign in through it.

### 7. Submission (owner, with help)

- A demo video on the owner's own account that shows triage, an archive and
  its undo, a draft and a calendar event, one per scope.
- Justification text for each scope, matched to the video.
- The self-assessment answer on logging. OWASP ASVS 7.1.3 asks that
  successful and failed authentication be logged. We log every failure and
  no successes, and say why: "Virtues keeps no record of how an owner uses
  their box. The servers log every refused key, token or secret, with the
  time, the route and the reason, which is enough to see and investigate an
  attack. A successful call is a box using its own key, and logging it would
  build a per-owner activity history that the product promises not to keep."
  The fallback is an hourly count with no account, time of day or route.
- A Tier 2 assessor from Google's list. Book it once slices 1 to 6 are done.

## What each persona gets

The narrative seeker gets important mail as sentences in the brief and a
draft that knows who the person is. The quantified self gets the same
sorting, and numbers about mail from chat. The tech prosumer gets an inbox
that sorts itself. Recovery: no counts, no streaks, no "you haven't replied"
reminders. The data sovereign gets mail from Google to the box with no third
party once our own app is verified; until then the Truto route is written
down in `privacy-boundary.md`.

## Open questions

- Should calendar writes ship first in their own submission? They need only
  ordinary review, but a second submission repeats the paperwork.
- Should triage run on a local model for owners who want no mail to leave
  the box?
- Ask Google's review team in writing whether a box the owner runs counts as
  a server? Forum threads asking this are unanswered, so nothing waits on it.

Sources: [Gmail API scopes](https://developers.google.com/workspace/gmail/api/auth/scopes),
[MailMate list, June 2024](https://lists.freron.com/mailmate/2024-June/017271.html).
