# BYO AI plan

**Status:** Open. The route axis is not built, so BYO is still all-or-nothing:
every chat completion diverts if one credential exists. What remains is the
resolver and per-route audio encoder (Phase 2), many credentials (3b), the
"Test this slot" probes (4), and the per-slot route UI (6).

A second kind of credential, a ChatGPT plan reached through OpenAI's sign-in,
was spiked on 2026-11-18. Its server side and the app's side are built on
`wave` and not yet run against OpenAI; the section below says what was built,
what differs from the proposal, the first test with a real account, and which
decisions are still open. Decision 1 blocks a release, and it is not code: see
"What blocks a release".

Shipped, and not re-described here: every chat completion forks at
`BearerClient` (no per-caller opt-in, no fallback to the wallet on failure),
and web search stays on the subscription;
`normalize_upstream_error`; the per-slot model map on the credential
(`apply_byo_model` — a model id is an address on one gateway, so the route
carries the address and the slot keeps the role); tokens-not-dollars for BYO
usage; the endpoint-URL field replacing the provider dropdown; the
employer-visibility warning. The idea is the same one
[`composable-inference.md`](../build/composable-inference.md) ships for
embeddings and reranking: the user owns the endpoint, and we validate it
before serving it.

**Known limitation worth carrying into the manual:** BYO audio transcription
does not work. The `transcription_resolution` applet sends audio as an
`image_url` data URI, the Vercel-gateway idiom; OpenAI-compatible endpoints
want `input_audio` (chat attachments already send that shape, from
`api/compaction.rs`). Fixing it needs the route axis, because the encoder has
to know where the call is going. It fails with a visible error —
`normalize_upstream_error` turns the provider's 2xx-with-error body into a 502
carrying their message — but it cannot succeed in that shape.

## Architecture in one sentence

**A slot has two independent axes — which model fills it, and whose
credential pays for it — and BYO moves only the second.**

Today the route axis has one position: a single active BYO credential takes
every AI call. Splitting the two axes per slot is the whole plan. Once route and
model are separate, "BYO" is a per-slot routing decision instead of a global
mode, and that settles most of the hard questions below.

## The five slots under BYO

| slot | model axis | route axis | admission check |
|---|---|---|---|
| **Standard** | user-choosable *(already shipped)* | BYO | `slot_model_smoke` legs |
| **Deep** | user-choosable *(already shipped)* | BYO | `slot_model_smoke` legs |
| **Lite** | user-choosable *(already shipped)* | BYO | answers; no runaway reasoning tokens |
| **Image** | overridable (`image_model_id`); not yet a picker option | BYO | prompt → bytes decode as an image |
| **Omni** | **pinned** (the registry's Omni default, a Gemini flash) | BYO | transport only — reaches the id, accepts our audio shape |

The names are the registry's (`ModelSlot::all`). Standard was spelled `chat`
before 2026-10-05, and a saved credential may still carry that key.

Omni stays pinned on the model axis because only one model does this job well
today. Local STT is not a substitute — in-pocket, muffled audio
needs multimodal understanding, and nothing local is close. Every non-Gemini
audio-in model is rejected by the gateway besides. Revisit when that changes;
until then a user choice here can only make the result worse.

But Omni is also the **largest single line item** — plausibly $10–20/mo on
its own, likely the majority of a subscriber's AI spend. So routing Omni is
not optional: a BYO path that cannot move Omni saves roughly a third of the
bill and is not worth building. The user brings a Google AI Studio key, or a
gateway that carries Gemini, and pays Google directly for the same model we
would have picked.

## Locked decisions

| decision | rationale |
|---|---|
| **Route and model are separate axes** | Conflating them is why BYO is all-or-nothing today. Separated, Omni can be BYO-routed while staying model-pinned — the only design that keeps quality and also moves the cost to the user. |
| **The recommended path is a gateway credential; a raw provider key is secondary** | Our request body already *is* the gateway contract (OpenAI chat/completions), and our slot ids are already `provider/model`. One gateway credential fills all five slots. A raw provider key fills them unevenly and requires per-provider request translation we have twice refused to write. |
| **Bedrock is reached through the user's gateway, never directly** | Bedrock is SigV4 — access key + secret + region — not a bearer token. A pasted API key can never work. Vercel AI Gateway and OpenRouter both do BYOK, so "I have Bedrock through work" is solved by a vendor whose job that is. |
| **Every route is probed before it is admitted** | Same rule as manual-mode inference: validate before serving, refuse on mismatch. The gateway's capability tags describe the model, not the shim it is reached through — that is why `slot_model_smoke` exists. |
| **Probe what varies, and nothing else** | Where the *model* varies because the user picked it (Standard, Deep, Lite, Image), test behavior. Where only the *route* varies and the model is pinned (Omni), test transport. A probe that tests more than what varies gives false confidence: a clean fixture clip would pass on models that fall apart on in-pocket muffled audio, which is the only case that matters. False confidence is worse than no probe. |
| **Keep `None` distinct from `false`** | `supports_vision()` and `pricing()` already return `Option` with the argument that callers must distinguish *cannot* from *do not know*. Under BYO, unknown becomes the common case rather than a cold-boot edge. This is the rule most likely to get quietly dropped. |
| **BYO shows tokens, never dollars** | With no `usage.cost` we do not know the price. `providers.rs::calculate_cost` already leaves cost unknown rather than invent a rate; BYO usage must do the same. |
| **BYO is a setting, with no separate SKU** | One paid sub at $20/mo. BYO makes credits last longer and removes the need for top-ups; it is not a price discount. See the pricing decision — a cheap tier is a $0-credit price row, addable later in an afternoon, and not worth a permanent entitlement matrix now. |
| **Never claim BYO is more private** | Routing personal-life prompts through a work Bedrock account means the employer can read them. The accurate claim is "you control the vendor and the bill." Same class of rule as the backup-key rule — a claim about what Virtues cannot see must be true or not made. |
| **The wallet survives BYO** | Exa, Places, Unsplash and Plaid are per-user vendor bills that BYO does nothing about. They keep drawing from the wallet at cost; the wallet just goes mostly idle. |

## What must be built

### Phase 2 — The resolver

One function: `(slot) → (endpoint, credential, model_id)`.

- Model axis: user override → cloud `SlotMap` → compiled floor. Unchanged,
  except Omni ignores the first two by design.
- Route axis: per-slot BYO route → wallet. New.
- The two never consult each other.

Every AI call in the box goes through this. It is also the natural place to
tag which axis produced the answer, which the usage view needs.

**Plus a per-route audio encoder.** Vercel, OpenRouter and LiteLLM agree on
the OpenAI chat/completions shape, but *not* on how audio rides in it. The
transcription applet sends audio as `type: "image_url"` with a `data:audio/…` URI — a
Vercel-gateway quirk. OpenAI's spec, which OpenRouter follows, uses
`input_audio: {data, format}`. So the one call carrying the largest line item
is also the one most likely to 400 on a different gateway. A two-arm match on
route kind, ~60 lines, but it must exist before Omni can be routed anywhere
but Vercel.

### Phase 3b — Many credentials *(still deferred)*

Claim the migration number first (`make migration NAME=byo_slot_routes`), and
remember the placeholder is `.sql.pending` until the SQL is written.

One migration, all columns — there is no new table here.

- BYO credentials become **many, not one**. `key = "__byo_ai_key__"`
  becomes a family, keyed by a route name.

  **The reason is that Bedrock has no Gemini.** A user
  whose work gateway is Bedrock cannot route Omni through it at all — and
  Omni is the largest line item, so they need a second, personal Google
  credential. That user is the exact persona this feature exists for. Without
  that case, one credential with per-slot on/off would cover nearly
  everyone for much less code; this is the one fact that makes many-
  credentials worth its invasiveness (it touches `box_status.rs`,
  `billing_state.rs`, `credentials.rs`, and `cli/commands/status_json.rs`,
  all of which assume a single active row).
- **Routes are columns on an existing table.** `app_assistant_profile` already
  carries `lite_model_id`, `standard_model_id`, `deep_model_id`,
  `image_model_id`; five `*_route` columns (none exist yet) sit alongside them and skip a migration's worth of CRUD.
  A dedicated table for five fixed rows would be overengineering.
- Do **not** add `omni_model_id`.
- `SlotMap` grows nothing — Omni stays out of the cloud map by design.

### Phase 4 — The probes

The hard cases are already covered by tests. BYO should run those tests for
the user instead of expecting them to read a comment about `thought_signature`
and vercel/ai #11590. Surface as **"Test this slot,"** per slot, on demand and
on save.

- **Standard / Deep** — promote `slot_model_smoke` from an `#[ignore]`d test to
  a callable prober. Same four legs.
- **Lite** — answers at all; no runaway reasoning tokens (the GLM-5.1 failure
  mode: ~300–460 per turn, uncontrollable, stacking into 20s+ stalls).
- **Image** — prompt, assert bytes return and decode.
- **Omni** — **transport only.** Two questions, both of which the gateway
  answers for free: does this endpoint reach the pinned Omni id (a 404
  says no), and does it accept our audio part shape (a 400 says no). Roughly
  0.2s of *generated silence* carries both — no fixture, no recorded voice,
  no privacy question, and it makes no claim about quality. Silence is
  already a first-class concept in that pipeline.

  There is **no quality probe** here, by design. The model is pinned and
  already benched; a fixture clip would only prove the easy case. If skipping
  the save-time probe entirely is preferable, that is defensible too —
  transcription is a background queue job, so the next real chunk surfaces
  the provider's own 400 or 404 within the hour. The silence probe buys
  save-time feedback for ~30 lines. It is not a quality gate and must never
  be described as one.

A failed probe **blocks the route** for that slot and says which leg failed
in the provider's own words. It never silently falls back to the wallet —
that would spend the user's money to paper over their misconfiguration.

### Phase 6 — The UI

- **Example URLs go in help text, not in code.** An example URL that goes
  stale in help text is only wrong; one that goes stale as a shipped option
  breaks the feature. Name Vercel AI Gateway, OpenRouter, LiteLLM
  and a local Ollama, and state the contract in one sentence — we recommend
  gateways because one credential covers all five slots.
- Expose Image in the picker — `model_catalog.rs` still filters it out with
  Omni as a "system slot."
- Per-slot route selector, with the wallet as the visible default.

## Signing in with a ChatGPT plan (server side built, not released)

On 2026-11-18 the owner asked whether a person can bring their own OpenAI
account, and a spike the same day showed the mechanism works. This section
records what was measured, the design, what the server now does, and the
decisions still open.

### What is built (2026-11-23, on `wave`)

All of it is in `virtues-core/src/api/chatgpt_plan/` and tested against a
local stub of OpenAI's token, models and Responses endpoints. None of it has
been run against OpenAI.

- **Routes.** `POST /api/ai/chatgpt/start` returns `{auth_url, state}`;
  `POST /api/ai/chatgpt/finish` takes `{code, state, client_id?}`, or
  `{state, error, error_description?}` when OpenAI's callback carried an OAuth
  error, and returns `{connected, email, plan, confirmation_due}`;
  `GET /api/ai/chatgpt` returns
  `{connected, sign_in_ended, email, plan, models, slot_models, confirmation_due}`;
  `POST /api/ai/chatgpt/confirmation` records that the one-time confirmation
  was seen and returns `{}`, or 409 when no plan is signed in;
  `DELETE /api/ai/chatgpt` signs out and returns `{}`, or `{warning}` when
  OpenAI did not confirm it. Every write takes the owner proof, like the BYO
  key. `plan` is read from the ID token's `chatgpt_plan_type` claim and is
  often null, because OpenAI's published claims do not list it.
  `sign_in_ended` means text is refused until the person signs in again or
  signs out. `slot_models` maps `lite`, `standard` and `deep` to the plan's
  `{slug, name}` for that slot, so the model picker names the model that
  answers.
- **The one-time confirmation.** OpenAI's UI guidelines ask for a message
  after the first sign-in only, titled "You're using your ChatGPT plan" with
  a "Got it" action, saying that eligible requests use the plan and that
  usage is managed in ChatGPT's settings. They give no body text, so ours is
  "Your assistant's chat and background writing now use your ChatGPT plan
  and count against its limits. You can manage its usage in ChatGPT's
  settings." The server stores `confirmation_seen_at` in the plan row's
  metadata, and `confirmation_due` stays false while any plan row on the
  server, signed in or retired, carries it. So it shows once per server, on
  whichever device opens the page first, and a later sign-in does not show
  it again, even for another ChatGPT account. It sits inline in the
  component, not as a modal, so Setup's plain page and Settings style it like
  the rest.
- **A registration OpenAI no longer accepts.** The app relays a callback
  that carried `error=` to finish instead of ending there, and the server
  redeems the attempt, then words the refusal. For `invalid_client` or
  `unauthorized_client` on an attempt that reused a saved client, it removes
  that client id from every plan row, so the next start registers again. The
  sign-in pages name no code for this; `unauthorized_client` is RFC 6749's
  code for the authorize endpoint and `invalid_client` is the one OpenAI's
  refresh errors name. RFC 6749 also says an authorization server must not
  redirect for an unknown client at all. If OpenAI follows that, the person
  sees OpenAI's own error page and the app's wait times out after five
  minutes, with nothing forgotten. Only the first test with a real account
  can say which happens (step 2 below).
- **The issued client id has to reach the server.** A first registration's
  callback carries it, and the code cannot be exchanged without it, so the
  app relays `client_id` with `code` and `state`. A later sign-in reuses the
  saved one and needs nothing extra.
- **Sign-in.** Dynamic registration, PKCE S256, the `127.0.0.1:1455` callback,
  an `ext_agent_host_id` made once (`box` secret `chatgpt_plan_host_id`), and
  ID-token verification against OpenAI's JWKS (RS256, issuer, audience,
  expiry, nonce) with `ring`. Attempts live in memory for ten minutes and are
  redeemed once. A grant without `chatgpt.tokens.use.direct` stores nothing.
- **Storage.** One `credentials` row (`key = '__chatgpt_plan__'`). The tokens
  and the access token's expiry are sealed in the payload; `expires_at` and
  `next_refresh_at` stay empty so Attention and the credential-refresh applet
  leave the row alone. Sign-out revokes at OpenAI (three tries), then revokes
  the row and empties it; the row keeps the client id, so the next sign-in
  reuses the registration. The key is in `box_status::non_source_ids`, so it
  never counts as a data source. No migration.
- **One refresher.** `access_token` refreshes five minutes before expiry
  under a `FOR UPDATE` lock on the row, so any process (the server, an
  applet, transcription) that finds the token stale waits and reads the
  replacement. A refresh error that ends the session marks the row
  `reauth_required` and empties it; a network failure keeps the tokens.
  Sign-out takes the same lock and retires the row before it lets go: a
  refresh in flight finishes first, and the refresh token sign-out revokes is
  the one that refresh stored.
- **Routing.** At the door (`virtues_api/client.rs`), ahead of the BYO fork:
  a chat completion whose model fills Lite, Standard or Deep (by slot default
  or the owner's pin) and carries no audio goes to the plan. Image and Omni
  calls go to the BYO key, else the wallet, else a 402
  `chatgpt_plan_text_only`. `chatgpt_plan::answered_by_checked` gives the
  chat and headless recorders the same answer per model, from the model's
  slot and whether the turn's messages carried audio or video, so a turn with
  audio is labelled with the key or the wallet that answered it. app_ai_calls
  records `chatgpt_plan` with the plan's model, tokens, and cost 0.
  `route_for` still answers by slot alone for the agent loop's choice of
  gateway fields, so on a box with a signed-in plan a turn with audio reaches
  the wallet without them. Getting started counts a signed-in plan as
  `connect_ai` done (`via: "chatgpt_plan"`).
- **Models.** Read from `/v1/models` at sign-in and on each status read,
  keeping `visibility: "list"` in OpenAI's order. Each text slot keeps its
  pick while it is listed, else takes the catalog's own model for the slot
  when that is an `openai/` model the plan lists, else the first listed. The
  map is stored on the row; nothing in code names a plan model. There is no
  route yet for the person to change a pick.
- **Translation** (`responses.rs`), as proposed, with three differences:
  leading system messages become `instructions` and later ones become
  `developer` input items; function tools go at the top level, because the
  shape a namespaced call comes back in was not measured; and reasoning
  items are echoed without their `id`, since nothing is stored. Effort folds
  to `low`, `medium` or `high`, and thinking off becomes `low`. A
  non-streaming caller gets the stream collapsed into one chat completion.
- **Errors.** A 401 refreshes and asks once more; a second 401 ends the
  sign-in. The three error shapes become one sentence each. The usage limit
  is a 429 whose sentence links to ChatGPT's usage settings, with no reset
  time, percent or count. `system_completion` shows the plan's sentence
  instead of "virtues-api error".

The app's side is built on `wave` too and not run against OpenAI: the
desktop app's `chatgpt_sign_in` command (`apps/web/src-tauri/src/chatgpt_plan.rs`)
and the component Settings and Setup mount
(`apps/web/src/lib/components/ai/ChatGptPlan.svelte`), whose button reads
"Continue with ChatGPT" as OpenAI's guidelines ask. The model picker
(`settings/ModelRows.svelte`) shows "Using ChatGPT plan" under each text
role's plan model, with OpenAI's "Manage usage" link. The model catalog
(`components/ModelCatalog.svelte`) hides Virtues AI's retention and training
columns while a plan holds the text roles, signed in or ended, and while the
app cannot tell (`modelSlots.showsVirtuesPosture`). It says who answers those
roles instead.

Not built: the terminal sign-in path for a server with no app nearby, a
route to change the slot map, the probes on a plan's models,
`prompt_cache_key`, the Manage usage link on the Usage page, and the line on
a pricing page that says which of our plans support it.

OpenAI calls the feature Sign in with ChatGPT, with an optional capability
named ChatGPT plan usage. It is a preview. The docs are at
`https://developers.openai.com/siwc/token-sharing-open-source`, and every page
there is also served as markdown at the same URL with `.md` appended.
Anthropic's terms forbid the equivalent for Claude plans, so this section
covers OpenAI only.

### What blocks a release

Besides the first test below, a release needs OpenAI's permission, which no
code change can supply. OpenAI's docs describe the self-serve sign-in for "open-source and locally hosted
apps", and send a "paid or remotely hosted app" to an interest form
(`https://openai.com/form/sign-in-with-chatgpt-interest/`). Virtues runs on
the person's own server and charges a subscription, so only OpenAI can say
which side of that line it is on. A release that offers Continue with ChatGPT
needs OpenAI's go-ahead in writing first. This is decision 1 below, and it is
open. This plan records no submission of the form and no answer from OpenAI.

Until then the feature stays on `wave`. The manual page
[`docs/understand/byo-ai.md`](../../docs/understand/byo-ai.md) already
describes the ChatGPT sign-in, and the manual publishes from `main` and
claims only what ships, so those sections must not reach `main` before
OpenAI's go-ahead. The first test below can still run, since it uses the
owner's own account on his own server.

### First test with a real account

A checklist for the owner to run once, on a Mac app and a server built from
the same `wave` commit, with his own ChatGPT login. The account is his, so he
signs in himself; nothing here asks anyone else to enter it. Each step says
what should happen, what to read when it does not, and what to change. Run
it once with the server on a different machine from the Mac, because the
spike never exchanged the code anywhere but the computer the browser ran on.

Read the server's log while you go: on a server, `sudo journalctl -u virtues
-f`; in a dev checkout, the `make dev` output. This feature's lines start with
`ChatGPT sign-in:`, `ChatGPT plan status:`, `ChatGPT sign-out:` or name "the
ChatGPT plan". The row to look at is

```sql
SELECT status, status_reason, metadata->>'client_id' AS client,
       metadata->'scopes' AS scopes, metadata->>'email' AS email,
       metadata->>'plan' AS plan, metadata->'models' AS models,
       metadata->'slot_models' AS slots,
       metadata ? 'confirmation_seen_at' AS confirmed, updated_at
  FROM credentials WHERE key = '__chatgpt_plan__' ORDER BY created_at;
```

and the calls are in

```sql
SELECT created_at, feature, route, model, prompt_tokens,
       completion_tokens, cost_micros, status
  FROM app_ai_calls ORDER BY created_at DESC LIMIT 10;
```

Paste neither a token nor the sealed payload anywhere. Every value above is
safe to read on screen; the tokens are in `secrets_ciphertext` and stay
there.

1. **Sign-in round trip and the client id.** In Settings, open Models and
   spending, then Your own AI provider, and choose Continue with ChatGPT.
   OpenAI's page should suggest the name Virtues, then the browser should
   say "You can close this window and go back to Virtues", and the app
   should say Signed in as your email. The row should be `active`, its
   client should start `oaiapp_` and never be `dynamic_agent_client`, and
   its scopes should include `chatgpt.tokens.use.direct`.
   - "OpenAI's sign-in didn't return the client id your server needs": the
     callback names the issued id differently. Read the redirect address in
     the browser's address bar and change `judge` in
     `apps/web/src-tauri/src/chatgpt_plan.rs`, which reads `client_id`.
   - "OpenAI didn't accept that sign-in": the log line `ChatGPT sign-in: the
     code exchange was refused` carries OpenAI's code. `invalid_grant` from a
     server on another machine means the code cannot travel, and the terminal
     path and the plan's procedure for a remote host need rethinking.
   - Sign out and choose Continue with ChatGPT again. OpenAI should show an
     account choice with no consent screen, and the row should keep the same
     client. A second Virtues among the apps in ChatGPT's settings means the
     saved client was not reused.
2. **A registration OpenAI no longer accepts.** Run this last, after step 11.
   Disconnect Virtues in ChatGPT's settings, then choose Continue with
   ChatGPT. OpenAI's docs say revoking a session does not delete the client,
   and do not say what disconnecting does. Write down what happens:
   - The app says "OpenAI no longer accepts the registration your server
     saved…" and the log has `ChatGPT sign-in: OpenAI's callback carried an
     error` with the code. The client is gone from the row, and the next
     Continue with ChatGPT registers again. This is the case the code
     handles.
   - OpenAI shows its own error page and the app gives up after five
     minutes. Note the page's words and the address. The server then never
     hears the code, and needs another signal, such as forgetting a saved
     client after a timed-out sign-in that reused it.
   - The sign-in simply works with the old client. Disconnecting only ended
     the grant, and nothing needs to change.
3. **The ID token's claims.** The row's email should be the account's. Its
   plan may be null, since OpenAI's published claims do not list
   `chatgpt_plan_type`; a value there is a bonus. A failure reads "Your
   server couldn't verify OpenAI's sign-in", and the log line `ChatGPT
   sign-in: the ID token did not verify` names the check: the issuer
   (`Endpoints::openai().issuer`, `https://auth.openai.com`), the audience,
   the expiry or the nonce. Fix that check in `verify_with_keys` in
   `oauth.rs`.
4. **The one-time confirmation.** After the first sign-in the page shows
   "You're using your ChatGPT plan" with Got it. Choose Got it, and the row's
   `confirmed` turns true. Open the same page on the phone: it should not
   show again.
5. **`/v1/models` field names.** The row's models should list each model's
   `slug`, `display_name` and `context_window`, in OpenAI's order, and every
   text slot should name one of them. Models and spending should show the
   plan's model names with "Using ChatGPT plan" under each. An empty list
   with `ChatGPT sign-in: could not list the plan's models yet`, or slugs
   where names belong, means the fields differ from what `fetch_models` in
   `mod.rs` reads (`models[].slug`, `display_name`, `visibility`,
   `context_window`). Change it there.
6. **A streamed reply.** Start a chat and ask something short. The reply
   should stream in, and the newest call should read `route = chatgpt_plan`,
   the plan's model, real token counts and cost 0. "ChatGPT refused this
   request (400): …" names a field the route does not take; drop it in
   `to_responses_request` in `responses.rs`.
7. **A tool call.** Ask something only the record can answer, such as what
   you did yesterday, so the assistant runs a tool. The tool should run and
   the reply should use what it found. If OpenAI refuses the top-level
   function tools (a 400 with `subscription_sharing_unsupported_capability`
   and a `param` such as `tools[0]`, which reads "Your ChatGPT plan can't take
   part of this request (tools[0])"), switch to the namespace shape the
   preview limits ask for:
   - In `translate_tools`, send one tool
     `{"type": "namespace", "name": "virtues", "description": "…", "tools": [ … ]}`
     holding the function tools as they are translated now.
   - A namespaced call comes back with a `namespace` field on its
     `function_call` item. Keep it on the tool call the stream translator
     builds, and send it back on the `function_call` input item next turn.
   - Change the stub's `responses` handler in `stub.rs` and the tool
     round-trip test in `tests.rs` to the same shape.
8. **A JSON-schema background call.** No text job sends `response_format`
   today. The only caller is the transcription applet, which carries audio
   and never reaches the plan. The spike measured `text.format` with a JSON
   schema at 200 on 2026-11-18, and the translation is tested against the
   stub. So check that background writing runs on the plan instead: after a
   day's summary or thread suggestions run, the calls should include rows
   with those features and `route = chatgpt_plan`. When a text job first
   asks for a JSON schema, run it once here before release.
9. **Refresh after an hour.** Leave the server signed in for more than an
   hour, then send a message. It should answer, and the row's `updated_at`
   should move: the access token lasts an hour and renews five minutes
   before it ends. `could not refresh the ChatGPT plan's token` is a network
   or 5xx failure and keeps the tokens. `the ChatGPT plan's refresh token no
   longer works` ends the sign-in, with OpenAI's code in the line, and the
   next reply says to sign in again.
10. **The usage-limit sentence.** It cannot be forced from Virtues. To see it,
    set a small weekly limit for Virtues in ChatGPT's usage settings and use
    it up. The reply should be "You've reached your ChatGPT plan's usage
    limit for now. You can see your limits at
    https://chatgpt.com/settings/usage.", and no call in that minute should
    read `wallet`. Any other sentence names the code OpenAI sent; add it to
    `from_error_object` in `responses.rs`.
11. **Sign-out.** Choose Sign out. The page should say "Signed out. Your
    assistant no longer uses your ChatGPT plan." rather than the warning that
    OpenAI did not confirm it, and the row should be `revoked` with its
    client kept. The next chat call should read `wallet` or `byo`. `ChatGPT
    sign-out: OpenAI did not confirm the revocation` carries OpenAI's answer.

### What the app has today, the change, and why

**Today.** Bring your own AI is one form in Settings, under Billing: an
endpoint URL, an API key, and what the endpoint calls each model. A provider
bills an API key per token. A person who pays for ChatGPT Plus or Pro cannot
use that plan here. They would have to open an API account and pay a second
bill.

**The change.** A second way to fill the same setting: a button labeled
Continue with ChatGPT. The person signs in on OpenAI's page and allows Virtues
to use their plan. After that, chat and background writing are answered by the
models their plan includes and count against their plan's allowance.

**Why.** It moves the text share of the AI bill onto a plan the person already
pays for. It does not move audio, which this plan names as the largest line
item, so it adds to a key or the subscription and does not replace them.

**Who it serves.** The subscription stays the default, so nothing changes for
the narrative seeker or the quantified self unless they sign in. If they do,
replies come from a different model; tools, charts and structured output were
measured to work. The tech prosumer uses a plan they already pay for. The data
sovereign picks the vendor and the bill, and we make no privacy claim. For
someone in recovery, the usage-limit message carries no countdown, percent or
count.

### Measured against a live ChatGPT account, 2026-11-18

About twenty small requests from scripts kept outside the repo. The model slugs
are the ones the account listed that day.

| probe | result |
|---|---|
| sign-in with `client_id=dynamic_agent_client`, PKCE, and a callback on `http://127.0.0.1:1455/auth/callback` | A client id was issued with no waitlist, client secret or partner key. The request suggested the name Virtues, which the person can edit before approving. The plan-usage scope `chatgpt.tokens.use.direct` was granted. |
| `GET /v1/models` | 12 models under `models`, keyed by `slug`, 10 marked for display. Each entry lists the ChatGPT plans that may use it and its context window. |
| `POST /v1/responses`, plain text | 200 on `gpt-6.2-sol` and `gpt-6-luna`. Billed input tokens matched what was sent, so the route adds no prompt of its own. |
| function tools | 200 inside a `namespace` and at top level. The docs ask for namespaces. |
| a tool result sent back with the whole history in `input` | 200 and the right answer. `previous_response_id` is not allowed on this route and was not needed. |
| `text.format` with a JSON schema | 200, valid JSON |
| image input | 200 |
| OpenAI's hosted `web_search` tool | 200, with a citation |
| refresh grant | 200, a new access token and a replacement refresh token |
| `POST /v1/chat/completions` | 401 `rejected_by_access_enforcement` |
| `POST /v1/embeddings` | 401, the same |
| audio input | 400 "Audio input is not available", although the model's catalog entry lists audio as an input |
| `temperature` | 400 `{"detail":"Unsupported parameter: temperature"}`, a body with no `error` object |
| `max_output_tokens` | 200. The docs say to omit it. |
| `reasoning: {effort: "high", summary: "auto"}` | A reasoning item came back with encrypted content and an empty summary. |
| the same 5,776-token prefix sent twice | 0 cached tokens both times |

Not measured: exchanging the code from a different machine than the browser, a
usage-limit error, a long streamed turn, sign-in on a phone, and what the
server sees after a refresh token passes its 30 days. The docs list image
generation, audio and video input, file search and the Files API as
unsupported on this route.

### What the person sees

1. Bring your own AI offers two choices: Continue with ChatGPT, and the
   endpoint and key form that exists today.
2. The button opens OpenAI's sign-in page in the browser. The person signs in,
   names the app and approves.
3. Back in Virtues, one confirmation says that chat and background writing now
   use their ChatGPT plan. Below it are the models their plan offers, read
   from their account, with one picked for each of chat, deep research and
   background work. The first model in OpenAI's own order is picked to start
   with, and the person can change any of them. Nothing is typed.
4. Transcription and image generation carry on as they do today.
5. When the plan's allowance runs out, the reply says so in one sentence and
   links to ChatGPT's usage settings. Background writing waits and tries again
   later.
6. Disconnect, in the same place, ends the session with OpenAI and returns
   text work to the subscription.
7. If the session ends, the next reply says to sign in again. That happens
   when the person disconnects Virtues in ChatGPT's settings, or when the
   server has been off for more than 30 days. If OpenAI answers that the
   account or its workspace may not use plan usage, the page says so and does
   not send the person back through sign-in.

OpenAI's UI guidelines add requirements of their own: the button label, a
one-time confirmation after the first sign-in, the words "Using ChatGPT plan"
with a Manage usage link near the composer or the model selector, a Manage
usage link on our usage page, and a pricing page that says which of our plans
support it. Decision 4 below covers the one that conflicts with our own rules.

### What the server does

- **The server prepares and finishes the sign-in, and the app relays.** The
  server creates the attempt (state, nonce, PKCE verifier and its own host id)
  and returns the authorize URL. The app on the person's computer opens it,
  listens on `127.0.0.1` for the redirect, and posts the callback's `code`,
  `state` and `client_id` back. The server exchanges the code, verifies the ID
  token against OpenAI's published keys, and stores the tokens. The verifier
  and the tokens never pass through the app. Starting an attempt, finishing it
  and disconnecting each need owner proof, as saving and clearing a key do
  today. When the server and the browser are on one computer, the server
  listens on `127.0.0.1` itself.
- **A server with no app nearby uses the terminal.** `virtues` prints the URL.
  The person opens it on any computer, the redirect to `127.0.0.1` fails to
  load there, and they paste the address from the browser back into the
  terminal. It reaches the same server endpoint. OpenAI's docs describe a
  different procedure for a remote host: finish the sign-in on a local
  computer and copy the credential file across. Moving the code before the
  exchange keeps the tokens on the server, but it is our variant and it is not
  measured.
- **Tokens are one encrypted `credentials` row,** as the key is today. An
  access token lasts an hour. A refresh token lasts 30 days and is replaced on
  every refresh.
- **One process refreshes.** A refresh token works once. Applets and the
  transcription job run as separate processes that each build a
  `BearerClient`, so two of them refreshing at the same moment would spend the
  same token twice and end the session. The server refreshes under a lock, and
  every other process reads the current access token from the row.
- **Translation happens at the fork that exists.** `post_direct_upstream` and
  `stream_direct_upstream` in `virtues_api/client.rs` branch on the kind of
  credential. For a ChatGPT plan they turn the chat/completions body into a
  Responses body, send it to `/v1/responses` with `stream: true` and
  `store: false`, and turn the event stream back into the chat-completion
  chunks `agent/stream.rs` already reads. No caller changes. A non-streaming
  caller gets the stream collapsed into one chat-completion body.
- **What the translation covers.** System messages become `instructions`. Tool
  definitions lose their `function` wrapper. An assistant's tool calls become
  `function_call` items and tool results become `function_call_output` items.
  Image parts become `input_image`. `response_format` becomes `text.format`.
  `temperature` and `cache_control` are dropped. The reasoning item, with its
  encrypted content, rides in `reasoning_details` so the next step can send it
  back.
- **Routing is by slot.** This credential can serve the text slots (Standard,
  Deep and Lite) and nothing else. Under today's all-or-nothing fork it would
  also receive transcription and image generation, and refuse both. It needs
  the resolver from Phase 2: text slots go to the ChatGPT plan, and Image and
  Omni stay on the wallet, where web search already is. It is the first
  credential that cannot work without the route axis. A ChatGPT plan for text
  together with the person's own key for audio needs many credentials (Phase
  3b), because one credential is active at a time today.
- **Models come from the account.** The server reads `/v1/models` at sign-in
  and when the settings page opens, and the credential's slot map stores the
  person's picks. No model id is compiled in. Each entry carries a context
  window, which fills the number the key form asks the person to type.
- **Errors arrive in three shapes.** A request refused before it is admitted
  has `{"detail": "…"}`. One refused after has `{"error": {"code": …}}`. A
  failure after streaming starts is a `response.failed` event. Today a
  refusal from the owner's endpoint reaches the chat as the raw body, and
  `normalize_upstream_error` only rewrites a success status that carries
  `error`. The translation turns all three shapes into one sentence for the
  person. A usage limit is a 429 with
  `subscription_sharing_usage_limit_exceeded`. As with a key, a failed call
  never re-runs on the wallet.
- **Usage rows record tokens and no cost,** as for a key.

### How it fits the rest of this plan

- "Per-provider request translation" is listed under out of scope. This
  section proposes one exception to it (decision 2).
- The route axis becomes a prerequisite. A key can live without it; this
  credential cannot.
- A plan's models have not been through `slot_model_smoke`. Run it before the
  settings page recommends any of them.
- "Never claim BYO is more private" applies. The pages read do not say which
  data policy covers plan-usage requests, the person's ChatGPT data controls
  or the API's terms. Read that before writing the manual page or the entry in
  [`privacy-boundary.md`](../build/privacy-boundary.md), and until then say
  nothing about retention.
- The thinking display would be blank, because no summary text came back.
- No caching was measured, so a long chat may draw its whole history from the
  allowance again on every turn. A comment in `virtues_api/client.rs` records
  the chat's system prompt at about 15k tokens on 2026-09-24. Whether
  `prompt_cache_key` changes the caching is not measured.

### Slices

1. Sign-in on the server: the attempt, the exchange, ID-token verification,
   storage, the single refresher, disconnect, and the terminal path. This
   slice also answers whether the code can be exchanged from a different
   machine than the browser.
2. The translation, with fixture tests for the request and for the stream, and
   no network.
3. The resolver from Phase 2, with text slots on the ChatGPT plan and Image
   and Omni left where they are.
4. The settings page: the button, the confirmation, the model list, the
   usage-limit message, disconnect. The Mac app relays the callback.
5. The probes on a plan's models, then the manual page and the privacy
   boundary entry.

Slices 1 and 2 do not depend on each other. Nothing reaches a release before
decision 1 has an answer.

### Decisions still open

The build sends all text work to the plan (the second answer to decision 3)
and writes the translation (decision 2). Neither is recorded here as the
owner's decision.

1. **May a paid product use the self-serve sign-in?** This is what blocks a
   release (see "What blocks a release"). OpenAI's docs describe
   it for "open-source and locally hosted apps" and send "paid or remotely
   hosted" apps to an interest form. Virtues runs on the person's own server
   and charges a subscription. Example: Nick pays for Virtues and for ChatGPT
   Plus, and signs in with ChatGPT on the server in his closet. Only OpenAI
   can say which path that is. Submit the interest form and ask, and ask in
   the same message whether unattended background jobs are allowed.
2. **Do we write one provider translation after refusing two?** This plan
   turned down Anthropic-native and Google-native request shapes. The
   Responses translation is the same kind of work for one vendor. Example: a
   later change adds a field to the chat body; with a translator, that field
   has to be mapped a second time or it silently stops reaching ChatGPT-plan
   users.
3. **Which work runs on the plan by default?** OpenAI's docs say a Plus
   plan's five-hour limit is shared across every app that uses the plan, and
   that the person can cap one app's weekly share in ChatGPT's settings.
   Example: David Okafor has Plus. If day summaries and applets run on his
   plan overnight, his own morning session in ChatGPT could start at the
   limit. The choices are chat only with background work as an opt-in, or all
   text work.
4. **Where do the words "Using ChatGPT plan" go?** OpenAI asks for them near
   the composer or the model selector. Our rule is that nothing a person looks
   at marks where work runs. Proposed: inside the model picker beside the
   model's name, which already names the vendor, and nowhere on the chat
   itself.
5. **Is sign-in from the Mac app and the terminal enough for a first
   version?** Example: a person with a server and only an iPhone would use the
   terminal path until sign-in on the phone is measured.

## How much the gateways actually agree

Vercel, OpenRouter and LiteLLM are all OpenAI-shaped: same
endpoint, same message array, same SSE streaming, bearer auth. Bedrock agrees
on none of it (`Converse`/`InvokeModel`, SigV4, its own id namespace) and is
reached *through* one of the three, never directly.

Where the three diverge, costliest first:

| divergence | consequence |
|---|---|
| **Audio part shape** — `image_url` data-URI (Vercel) vs `input_audio` (OpenAI/OpenRouter) | The per-route encoder above. Hits Omni, i.e. the money. |
| **Model id namespace** — `xai/grok-4.5` vs `x-ai/grok-4.5` vs admin aliases | Each route carries its own ids; ours never resolve by assumption. |
| **Base path** — OpenRouter `/api/v1`, others `/v1` | Store the full endpoint URL, never construct it. The `custom` provider already does this correctly. |
| **Cost reporting** — Vercel `usage.cost`, OpenRouter opt-in, LiteLLM a response header | Cost is *sometimes* knowable on BYO. Show it opportunistically; never depend on it, never invent it. |
| **Param quirks** — reasoning params vary; the Vercel gateway rejects `response_format` for Gemini | Per-route, discovered by 400. Do not pre-model them. |

In practice, text chat/coding/lite is near-free to port. Audio is the
exception, and audio (Omni) is the cost that makes the feature worth building.

### Probed against live OpenRouter, 2026-08-05

The ids below are the slot defaults of that date; the current ones live in
`crates/virtues-registry/src/models.rs`.

We tested these with a free key:

| probe | result |
|---|---|
| our body shape + `x-ai/grok-4.5` | **200, `"OK"`** — the contract is right |
| `xai/grok-4.5` (our namespace) | 400 `is not a valid model ID` |
| `google/gemini-3-flash` (Omni's pin) | 400 — **OpenRouter does not carry it at all** |
| audio as `image_url` data-URI (ours) | **200** with `error.message = "Failed to load image from data:audio/wav…"` |
| audio as `input_audio` (OpenAI spec) | 402 — recognized *as audio*, gated on credit |

What the probes showed:

1. **The per-route audio encoder is required.** Our shape is not just
   unsupported — the upstream tries to decode audio as an *image*.
2. **The audio failure was the only quiet one.** Wrong model id,
   missing model, unfunded account all fail loudly. The audio rejection arrived
   at HTTP 200, passed `is_success()`, and would have surfaced as
   "missing choices[0].message.content" — the applet reporting a parse error for
   what was an upstream rejection, then retrying every cron tick and re-billing the
   user's key. Fixed by `normalize_upstream_error`: a 2xx carrying `error` and
   no `choices` becomes a 502 with the upstream's own message.
3. **The model-id differences go beyond spelling.** Of our five slot ids, one
   matches verbatim (`google/gemini-3-pro-image`), one is respelled
   (`xai/`→`x-ai/`), and two have **no equivalent** — `zai/glm-4.7-flash` and
   `google/gemini-3-flash`. So a BYO route needs its own model id per slot,
   and the Omni pinning rule needs a caveat: pinning the model means BYO Omni
   works only on routes that carry that exact id. OpenRouter users would need
   `google/gemini-3-flash-preview` or a Gemini 3.5/3.6 flash. Vercel and a
   direct Google AI Studio key are the clean paths.

## Traps

- **Only the chat-completions path diverts.** `diverts_to_byo` in
  `virtues_api/client.rs` matches `/v1/ai/chat/completions` and nothing else,
  because the owner's endpoint is one chat-completions URL. Web search
  (`/v1/ai/search`) stays on the subscription for that reason. A new route
  under `/v1/ai/` also stays on the subscription until someone adds it there,
  so adding one means deciding which side it belongs on and saying so on the
  settings page.
- **`image_gen.rs` posts to `/v1/ai/chat/completions`.** That works on
  Vercel, OpenRouter and LiteLLM; it does **not** work on raw OpenAI, where
  image generation lives at `/v1/images/generations`. Another reason to
  recommend gateways over raw provider keys.
- **A probe checks one moment, but bad transcription data stays stored
  permanently.** Keep the runtime
  silence/length post-check on transcription regardless of which model
  produced it.
- **Purpose tagging is vestigial.** `X-Virtues-Purpose` is telemetry only —
  do not build per-slot accounting on it.
- **Gateway capability tags describe the model, not the shim.** Gemini 3
  advertised `tool-use` and 400'd on parallel calls. Never admit a slot on a
  tag alone.

## Explicitly out of scope

- **Per-provider request translation.** If a user wants Anthropic-native or
  Google-native shapes, they point BYO at a gateway that speaks them. We have
  refused this twice and should keep refusing. The ChatGPT plan's Responses
  translation is built as one exception; this rule stands for every other
  provider until the owner decides otherwise.
- **Local chat models as a supported slot.** Enthusiast lane at most; tool
  calling through OpenAI-compat shims is exactly what `slot_model_smoke`
  exists to catch.
- **Local STT for Omni.** Tested and rejected — see above.
- **A Lite/cheap SKU.** Revisit only if BYO users measurably churn at $20.

## Open questions

- **Do we measure relay bytes per box?** Not needed for BYO itself, but it is
  the prerequisite for ever pricing a cheaper tier, and BYO users are the ones
  most likely to push data.
- **Should a BYO route be probed on a schedule, not just on save?** Keys get
  revoked and work gateways change policy. A silent 401 mid-day currently has
  nowhere to surface.
- **Does a failed BYO route degrade or stop?** Locked above as "stop, never
  silently fall back to the wallet" — worth re-testing against real user
  reaction, because the alternative is a broken app rather than a surprise
  charge.
