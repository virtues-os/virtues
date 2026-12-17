# Virtues API — privacy claims and approved wording

> This page says what we may claim about the paid API and gives the
> plain-language wording for it. The technical design is in
> [`entitlement.md`](entitlement.md); the full list of what leaves a server
> is in [`privacy-boundary.md`](privacy-boundary.md).
>
> It describes the linked prepaid ledger that runs today
> ([`0005_accounts_ledger.sql`](../../services/virtues-api/migrations/0005_accounts_ledger.sql)).
> The earlier voucher model is described only in
> [The unlinkability we gave up](#the-unlinkability-we-gave-up).
> **Do not copy wording from that section.**

## Summary

**We can see how much your usage cost. We do not store what the usage was.**

Check every claim and every new feature against that sentence.

## What is guaranteed by architecture and what is only policy

For any privacy claim, ask which part the architecture enforces and which
part is only policy. An architectural guarantee still applies when nobody at
the company follows the rules. A policy does not.

**Guaranteed by the architecture:**

- **Your data is stored on your server.** Notes, location, health, messages,
  files. We have no copy and no way to fetch one.
- **The relay cannot read your traffic.** Traffic between your device and
  your server is end-to-end encrypted QUIC. Your device and your server have
  the keys; the relay has none. See [`open-relay.md`](../record/open-relay.md).
- **We keep no log of what you did.** The API stores a ledger of amounts
  (`-4200 micros, kind=charge`) and nothing about the request that caused
  it. There is no prompt log, completion log or history table.

**Policy combined with structure, real but reversible:**

- **The API stores no names, emails or payment details.** It knows an opaque
  `account_id` and a balance. Identity is in Billing.
- **Billing and the API share that `account_id`**, so we can join the two:
  Billing turns it into a customer, the API turns it into a spend history. A
  subpoena of both databases would produce that join.

The join is the limit of what we can promise. A subpoena to Billing alone
yields that this customer pays us. A subpoena to the API alone yields an
account id and a balance. A subpoena to both yields a spend timeline with a
name on it: amounts and timestamps, with no content and no model names.
Removing the join is the v2 objective, and until then we don't claim it.

Use an architectural claim for the three things in the first list only. In
one line: **Billing (Atlas) knows who you are and not what you did; the API
knows what each request cost and not what it was.**

## What actually passes through us

"We never see your data" is easy to say and easy to disprove, so this list
has to match the code.

- **AI requests pass through our gateway.** A request goes from your server
  to `virtues-api`, which forwards it to an upstream model provider and
  passes the answer back. The prompt, with whatever records the assistant
  retrieved for it, is in that request. We do not log it, store it or train
  on it: the proxy reads the response only to extract the cost, and what
  lands in the database is a number. Say that the prompt passes through us;
  do not rely on "we don't store it".
- **Accounts signed in through `api.virtues.com` pass through it in
  transit.** Gmail, Google Calendar and Outlook requests and responses for
  such an account go server → `api.virtues.com` → the connector vendor → the
  provider, and bank data goes server → `api.virtues.com` → Plaid. No body
  is stored (`services/virtues-api/src/routes/vendor.rs`, `plaid.rs`).
- **Web search, Places, Unsplash, map downloads and background styles** go
  through virtues-api.
- **Feedback notes pass through it.** `POST /v1/feedback` takes a note the
  owner sent from the Feedback dialog, adds the account's id and forwards
  it to the team's tracker (`INTRANET_URL`, `FEEDBACK_TOKEN`). It stores
  nothing and answers 503 while the token is unset
  (`services/virtues-api/src/routes/feedback.rs`).
- **Everything else stays on your server.** Collection, indexing, search and
  the day pages run there, and embeddings never leave it.

**With your own provider key, chat completions do not pass through us.**
`BearerClient` (`virtues_api/client.rs`) diverts every
`/v1/ai/chat/completions` request, streaming and buffered, before any bearer
is read (`diverts_to_byo`), so chat, compaction, day summaries, image
generation and transcription all leave by your endpoint. Every caller of a
chat model uses that one path, so a new caller cannot miss the fork.

- Web search still goes through us, because your endpoint cannot run it. It
  carries the search query and the objective behind it.
- BYO is all-or-nothing. There is no per-slot route, so a user cannot send
  chat to their key and leave audio with us.
- **Audio does not work on a BYO endpoint.** The transcription path sends an
  `image_url` data URI, which OpenAI-compatible providers reject, and it
  fails with the provider's own message. Do not write copy implying BYO
  covers transcription.
- Say "your AI", with the web search and transcription caveats.

**With a ChatGPT plan signed in, text calls go from your server to OpenAI.**
That fork runs ahead of the BYO fork on the same route. Image generation and
audio fall through to the BYO key or the wallet. The rules for it are in
[`privacy-boundary.md`](privacy-boundary.md).

## Every credential (reference)

| Credential | Created by | Raw value is on | Reference kept at | What it does |
|---|---|---|---|---|
| **Device api_key** | Billing, at link (rotatable) | your home server | Billing and the API, both hashed | proves "I'm a server linked to this account"; spends the wallet when the account has one |
| **Device key** (pairing bearer) | your server, at pairing | each of your devices | your server only | your phone or laptop ↔ your own server; Virtues' cloud never sees it |

Do not confuse the two. Your phone finds your server by dialing its iroh
node id. Virtues runs no lookup service that maps you to an address.

## What we keep, exactly

The migrations under `services/virtues-atlas/migrations/` and
`services/virtues-api/migrations/` are the source. A new table or column
that describes a customer gets a row here in the same change.

| Where | What | What it is not |
|---|---|---|
| Billing | email, Stripe customer, subscription status, `account_id`; the one word an owner chose for what brings them to Virtues; install and crash reports per server, with the crash lines `report_crash.rs` filters | no usage, no content |
| The API | `account_id`; each server key's hash and label, until that server links again; the wallet (balance, the part that is top-up credit, expiry) and its ledger rows (`amount`, `kind`, `timestamp`, real cost), deleted 7 days after the wallet lapses unless it still has top-up credit, which is kept until it is spent; per connected Google or Outlook account, the connector vendor's account id; per linked bank, a SHA-256 of Plaid's item id; a random push id per account and pending calendar channel ids | no prompts, no completions, no files, **not even which model you used**: an AI charge writes no reference to the call. No record of when a key was used. No mail, calendar or bank body |
| The relay | which two endpoint keys are connected, the addresses they connect from, and how many bytes pass when | it has no key to decrypt with. It is **not** "no logs": nothing enforces or attests that, and by design it sees volume and timing |
| Your server | everything | — |

A ledger row says money moved and when. It does not say what for.

## What we may and may not claim

- **Your data is stored on your own server.** This is the main point; come
  back to it.
- **The relay cannot decrypt your traffic.** Make this claim about content
  and stop there. The relay sees which two keys are talking, from where, and
  how much passes, so never call it "blind", "no logs" or "RAM-only". The
  user-facing wording is in `docs/operate/reach.md`.
- **With your own key, chat completions do not pass through us**, with the
  caveats above.

**Retired, do not use.** These described the voucher model and are false
now: "the link lives in your house", "two rooms, no shared cabinet", "a
baton, not a record", "one rotation among thousands", "nothing to hand
over".

**Also avoid:** "zero-knowledge" (a specific cryptographic term we don't
use), "anonymous" without qualification (the account is pseudonymous to the
proxy), "military-grade", "unhackable", and "your data never leaves your
server" without the AI and connected-account caveats. An overclaim
undermines every true claim next to it.

## FAQ answers (approved wording, use verbatim)

> **Check before reuse (2026-12-01).** These answers were approved before
> Google, Outlook and bank traffic went through `api.virtues.com` in
> transit, and before the API kept connection ids and linked-bank hashes.
> "That data never leaves your box" and "That's the complete list" no longer
> match the sections above. The owner has not approved new wording, so the
> text below is unchanged; do not publish those two answers as they stand.

**Q: Do you know what I use Virtues AI for?**
> No. We don't log or store your prompts or the answers, and we never train on
> them. All that lands in our database is an amount and a timestamp — the charge
> row doesn't even record which model served the request. Your prompts do pass
> through our gateway on the way to the model provider; if you'd rather they
> didn't, bring your own provider key and every AI request goes straight from
> your box to your provider, background work included.

**Q: Can you see my notes, location, or health data?**
> No. That data never leaves your box, so this does not depend on a policy. We
> have no copy of it and no way to request one. When you reach your box from
> away, the traffic goes through our relay, which has no key to decrypt it.

**Q: Could you be forced to hand over my activity?**
> We could be compelled to produce what our systems store: that you're a
> customer, and a ledger of what your account spent and when. We could not
> produce your prompts, your files, or your data, because we don't have them.
> We'd rather tell you that precisely than claim there's nothing to hand over.

**Q: How is this different from "we don't sell your data" promises?**
> In part it isn't — some of what we do is policy, and we say which parts. The
> part that isn't policy: your data is on hardware we don't own, and the relay
> that carries your traffic has no key to read it. Those are true whether or
> not you trust us.

**Q: What *can* you see?**
> Your email, your payment method, that you're a paying customer, and a ledger
> of amounts your account spent, with timestamps. That's the complete list. No
> prompts, no completions, no model names, no files, no browsing, no location.

**Q: Do I have to use Virtues' servers at all?**
> No. Run VirtuesOS on your own hardware and pay only for the conveniences you
> want — or bring your own provider keys and use none of ours.

**Q: What happens if I cancel?**
> Your prepaid balance runs out at the end of the month and doesn't renew, like
> a prepaid card.

**Q: Is it open source? Can I verify this?**
> The API is open source, under the MIT License. Billing's code is public under
> the Elastic License 2.0. Both are in the public repository — you can read the
> exact code that handles your subscription and your usage, including the ledger
> schema that shows what we store and the proxy that shows what we don't. A lint
> rule keeps customer-identity columns (email, Stripe ids) out of the API's
> schema entirely.

## Short explanation for a non-technical person

> "Everything Virtues knows about you — your notes, your location, your health,
> your days — lives on a little server in your house, not with us. When you use
> the AI, the question goes through us to reach the model, but we don't keep it.
> We keep only what it cost, the way a phone company keeps your bill and not
> your conversations. If you don't want even that, you can plug in your own AI
> key, and then your AI requests don't go through us at all."

## Rules for future features

**We do not store what you did.** A usage dashboard that lists past prompts,
a recommendation from your history, or any feature that needs the cloud to
remember the content of your activity gets a no, unless it can be built on
the server where the data already is.

The lint in `tools/arch-lint.sh` keeps customer-identity columns out of the
API's schema. Do not weaken it to land a feature.

## The unlinkability we gave up

**Nothing in this section describes what ships. Do not copy wording from it.**

In the first design Billing and the API shared no column. Each month the
server made a fresh random usage token, asked Billing for a one-time voucher
proving the account was paid up, and redeemed it at the API. Billing saw
`customer + voucher`, the API saw `voucher + token`, and no system had both
ends, so a subpoena could not produce a spend timeline with a name on it.

It was collapsed because every renewal was a round trip, the bearer was a
valuable secret that could not be recovered, and a 25-day anti-stacking rule
could lock a paying customer out. What the linked model gave up and got back
is itemized in
[`entitlement.md` §6](entitlement.md#6-what-the-linked-model-gave-up-and-got-back).

The way back is blind signatures
([RFC 9474](https://www.rfc-editor.org/rfc/rfc9474.html)): one party issues
and redeems tokens without being able to link the two. Do not rebuild the
voucher exchange. When v2 ships, the summary at the top can make the
stronger claim again.
