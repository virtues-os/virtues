# BYO AI plan

**Status:** Open. A BYO key (an endpoint URL and a key) is shipped and is all
or nothing: every chat completion goes to it. A second kind of credential, a
ChatGPT plan reached through OpenAI's sign-in, is built and merged to
`staging`, but the owner hid the sign-in on 2026-11-29
(`chatgptPlanOffer.shown = false`), and the built code has not been run
against OpenAI. Offering it needs OpenAI's go-ahead for a paid app (decision
1, open). Not built: the per-slot route axis (the Phase 2 resolver and audio
encoder), many credentials (3b), the "Test this slot" probes (4) and the route
UI (6).

## What is shipped for a BYO key

- Every chat completion forks at `BearerClient` (`diverts_to_byo` in
  `virtues_api/client.rs`), with no per-caller opt-in and no fallback to the
  wallet on failure. Web search stays on the subscription.
- `normalize_upstream_error` turns a 2xx that carries `error` and no `choices`
  into a 502 with the provider's message.
- The credential carries a model id per slot (`apply_byo_model`), because a
  model id is an address on one gateway.
- BYO usage shows tokens and never dollars, because with no `usage.cost` we
  do not know the price. `virtues_api/client.rs` cites this as phase 5.
- The form takes an endpoint URL in place of a provider, checks it with a
  one-token request before saving (`probe_endpoint` in `api/settings_byo.rs`),
  and warns that whoever runs the endpoint sees every call.

**BYO transcription does not work, and the manual says so.** The
`transcription_resolution` skill sends audio as an `image_url` data URI, the
Vercel gateway's shape. OpenAI-compatible endpoints want `input_audio`, which
chat attachments already send (`api/compaction.rs`). The fix is the per-route
audio encoder in Phase 2, which `api/settings_byo.rs` cites as phase 3.

## The two axes

A slot has two independent axes: which model fills it, and whose credential
pays for it. BYO moves only the second. For a key the route axis has one
position today: one active credential takes every AI call. Splitting the axes
per slot is the plan.

| Slot | Model axis | Admission check |
|---|---|---|
| Standard, Deep | you choose (shipped) | the `slot_model_smoke` legs |
| Lite | you choose (shipped) | it answers, with no runaway reasoning tokens |
| Image | overridable (`image_model_id`), not in the picker yet | a prompt returns bytes that decode as an image |
| Omni | pinned to the registry's default | transport only |

The names are the registry's (`ModelSlot::all`). Standard was spelled `chat`
before 2026-10-05, and a saved credential may still carry that key.

Omni's model stays pinned because one model family does the job today:
in-pocket, muffled audio needs multimodal understanding, local speech-to-text
was tested and rejected, and the gateway rejects every non-Gemini audio-in
model. Omni is also the largest line item, plausibly $10 to $20 a month, so a
BYO path that cannot move it saves about a third of the bill and is not worth
building. The person brings a Google AI Studio key, or a gateway that carries
Gemini.

## Locked decisions

The two axes above are locked, and so are these.

- **A gateway credential is the recommended path, and a raw provider key is
  secondary.** Our request body is the OpenAI chat/completions contract and
  our slot ids are `provider/model`, so one gateway credential fills all five
  slots.
- **Bedrock is reached through the person's gateway, never directly.** It
  signs with SigV4, so a pasted bearer key cannot work. Vercel AI Gateway and
  OpenRouter both take a person's own Bedrock keys.
- **Every route is probed before it is admitted, on what varies and nothing
  else.** Where the person picked the model, test behavior. Where only the
  route varies (Omni), test transport. A clean fixture clip would pass on
  models that fail on muffled in-pocket audio, so a quality probe for Omni
  gives false confidence.
- **Keep `None` distinct from `false`.** `supports_vision()` and `pricing()`
  return `Option` so callers can tell "cannot" from "do not know". Under BYO,
  unknown is the common case.
- **BYO is a setting with no separate price.** One subscription, $29 a month
  with a $20 monthly allotment (`agents/build/entitlement.md`). BYO makes the
  allotment last longer. A cheaper tier is a price row that can be added
  later.
- **Never claim BYO is more private.** Routing personal prompts through a work
  account means the employer can read them. The accurate claim is "you
  control the vendor and the bill."
- **The wallet survives BYO.** Exa, Places, Unsplash and Plaid are per-user
  vendor bills that keep drawing from the wallet at cost.

## What must be built

### Phase 2: the resolver

One function, `(slot) → (endpoint, credential, model_id)`, that every AI call
goes through.

- Model axis: the person's override, then the cloud `SlotMap`, then the
  compiled floor. Unchanged, except that Omni ignores the first two.
- Route axis: the slot's BYO route, then the wallet. New.
- The two never consult each other. The resolver also tags which axis
  produced the answer, which the usage view needs.

It comes with a per-route audio encoder: a two-arm match on the route kind,
about 60 lines, that sends `image_url` with a `data:audio/…` URI to Vercel and
`input_audio: {data, format}` to endpoints that follow OpenAI's spec, as
OpenRouter does. It must exist before Omni can be routed anywhere but Vercel.

### Phase 3b: many credentials

Claim the migration number first (`make migration NAME=byo_slot_routes`). One
migration, columns only, no new table.

- `key = "__byo_ai_key__"` becomes a family keyed by a route name. The reason
  is that Bedrock has no Gemini: a person whose work gateway is Bedrock cannot
  route Omni through it and needs a second, personal Google credential.
  Without that case, one credential with per-slot on and off would do.
  `box_status.rs`, `billing_state.rs`, `credentials.rs` and
  `cli/commands/status_json.rs` all assume a single active row.
- Routes are five `*_route` columns on `app_assistant_profile`, beside
  `lite_model_id`, `standard_model_id`, `deep_model_id` and `image_model_id`.
  None exist yet.
- Do not add `omni_model_id`, and `SlotMap` grows nothing: Omni stays out of
  the cloud map.

### Phase 4: the probes

"Test this slot", per slot, on demand and on save.

- **Standard and Deep:** promote `slot_model_smoke` from an `#[ignore]`d test
  (`tools/mod.rs`) to a callable prober.
- **Lite:** it answers, with no runaway reasoning tokens. GLM-5.1 spent 300 to
  460 a turn, stacking into stalls of 20 seconds or more.
- **Image:** a prompt returns bytes that decode.
- **Omni:** transport only. About 0.2 s of generated silence answers both
  questions: a 404 means the endpoint does not reach the pinned id, and a 400
  means it does not accept our audio part. It uses no recorded voice, and it
  must never be described as a quality check.

A failed probe blocks the route for that slot and says which leg failed in the
provider's words. It never falls back to the wallet, which would spend the
person's money to cover their misconfiguration.

### Phase 6: the UI

- A route selector per slot, with the wallet as the visible default.
- Image in the picker. `api/model_catalog.rs` still filters it out with Omni
  as a system slot.
- Example URLs (Vercel AI Gateway, OpenRouter, LiteLLM, a local Ollama) go in
  help text and never in code, because a stale option breaks the feature.

## Signing in with a ChatGPT plan

On 2026-11-18 the owner asked whether a person can bring their own OpenAI
account, and a spike that day showed the mechanism works. OpenAI calls it Sign
in with ChatGPT, with an optional capability named ChatGPT plan usage. It is a
preview, documented at
`https://developers.openai.com/siwc/token-sharing-open-source` (each page is
also served as markdown with `.md` appended). Anthropic's terms forbid the
equivalent for Claude plans. It moves the text share of the AI bill onto a
plan the person already pays for. It does not move audio, the largest line
item, so it adds to a key or the subscription and replaces neither.

### What is built

None of it has been run against OpenAI. The server code is in
`virtues-core/src/api/chatgpt_plan/`, tested against a local stub (`stub.rs`,
`tests.rs`).

- **Sign-in** (`oauth.rs`): dynamic client registration, PKCE, the
  `127.0.0.1:1455` callback that the app relays, and ID-token verification.
  The verifier and the tokens never pass through the app. The app relays
  `client_id` with `code` and `state`, because a first registration's
  callback carries the issued id and the code cannot be exchanged without it.
- **The credential** (`mod.rs`): five routes under `/api/ai/chatgpt`, each
  write taking the owner proof; one `credentials` row
  (`key = '__chatgpt_plan__'`, no migration); and one refresher under a row
  lock, because a refresh token works once and skills run as separate
  processes. An access token lasts an hour and a refresh token 30 days.
- **Routing** (`plan_route` in `virtues_api/client.rs`), ahead of the BYO
  fork. A chat completion whose model fills Lite, Standard or Deep and
  carries no audio goes to the plan. Image and Omni calls go to the BYO key,
  else the wallet, else a 402 `chatgpt_plan_text_only`. This is a fixed rule
  at the door, built without the Phase 2 resolver. `route_for_checked` answers
  by slot alone for the agent loop's choice of gateway fields, so a turn with
  audio reaches the wallet without them. A refused call never re-runs on the
  wallet.
- **Models:** read from `/v1/models`. Each text slot keeps its pick while it
  is listed, else takes the catalog's model when the plan lists it, else the
  first listed. Nothing in code names a plan model.
- **Translation** (`responses.rs`): chat/completions to the Responses API and
  back, with `store: false`. Function tools go at the top level, because the
  shape a namespaced call returns in was not measured. OpenAI's three error
  shapes (`{"detail": …}`, `{"error": {"code": …}}`, a `response.failed`
  event) become one sentence each.
- **The app:** `chatgpt_sign_in` in `apps/web/src-tauri/src/chatgpt_plan.rs`,
  `components/ai/ChatGptPlan.svelte` in Settings and Setup, and "Using ChatGPT
  plan" under each text role in `settings/ModelRows.svelte`.
- **Docs:** the manual page and the entry in
  [`privacy-boundary.md`](../build/privacy-boundary.md). The manual says
  requests go with `store: false` and are outside the subscription's zero
  data retention, and claims nothing more about OpenAI's retention.

Not built: the terminal sign-in for a server with no app nearby, a route to
change a slot's plan model, the probes on a plan's models, and
`prompt_cache_key`. OpenAI's UI guidelines ask for five things. Three are
built: the button label "Continue with ChatGPT", a one-time confirmation after
the first sign-in, and the words "Using ChatGPT plan" with a Manage usage
link by the model selector. Two are not: a Manage usage link on our Usage
page, and a pricing page that says which of our plans support it.

The terminal path, when built: `virtues` prints the URL, the person opens it
on any computer, the redirect to `127.0.0.1` fails to load there, and they
paste the address back into the terminal. OpenAI's docs say to finish on a
local computer and copy the credential file across. Ours keeps the tokens on
the server and is not measured.

### What blocks offering it

OpenAI's docs describe the self-serve sign-in for "open-source and locally
hosted apps" and send a "paid or remotely hosted app" to an interest form
(`https://openai.com/form/sign-in-with-chatgpt-interest/`). Virtues runs on
the person's own server and charges a subscription, so only OpenAI can say
which it is. Offering Continue with ChatGPT needs OpenAI's go-ahead in writing
first (decision 1). This plan records no submission of the form and no answer.

Until then the sign-in stays hidden: `chatgptPlanOffer.shown` in
`apps/web/src/lib/api/chatgptPlan.ts` is false, and the manual page
([`docs/understand/byo-ai.md`](../../docs/understand/byo-ai.md)) says the
sign-in is not offered for now. A server already signed in still shows the
plan, with Sign out. The flag and that sentence change together.

### First test with a real account

Owed, and the owner's to run once with his own ChatGPT login, on a Mac app and
a server built from one commit with `chatgptPlanOffer.shown` set to true. Run
it once with the server on a different machine from the Mac, because the spike
only exchanged the code on the computer the browser ran on.

Watch the server log (lines start with `ChatGPT sign-in:`, `ChatGPT plan
status:` or `ChatGPT sign-out:`), the `credentials` row with
`key = '__chatgpt_plan__'` (`status`, and in `metadata` the `client_id`,
`scopes`, `email`, `plan`, `models`, `slot_models` and
`confirmation_seen_at`), and the newest `app_ai_calls` rows (`route`, `model`,
tokens, `cost_micros`). Never paste a token or `secrets_ciphertext` anywhere.

1. **Sign-in and the client id.** Choose Continue with ChatGPT in Settings.
   Expect the row `active`, a client that starts `oaiapp_` and is never
   `dynamic_agent_client`, and `chatgpt.tokens.use.direct` among the scopes.
   If the client id did not arrive, the callback names it differently: fix
   `judge` in `apps/web/src-tauri/src/chatgpt_plan.rs`. `invalid_grant` from a
   server on another machine means the code cannot travel, and the terminal
   path needs rethinking. Sign out and in again: expect no consent screen and
   the same client.
2. **A registration OpenAI no longer accepts.** Run this last. Disconnect
   Virtues in ChatGPT's settings, sign in, and write down which happens. The
   app says OpenAI no longer accepts the saved registration and the row loses
   its client: the code handles this. OpenAI shows its own error page and the
   app gives up after five minutes: the server then needs another signal,
   such as forgetting a saved client after a timed-out sign-in that reused
   it. The sign-in works with the old client: nothing needs to change.
3. **The ID token.** The row's email is the account's, and `plan` may be null.
   A failure logs which check failed. Fix it in `verify_with_keys`.
4. **The confirmation** shows once. After Got it, the phone does not show it.
5. **`/v1/models` fields.** The row lists each model's `slug`, `display_name`
   and `context_window`. If not, fix `fetch_models`.
6. **A streamed reply.** The newest call reads `route = chatgpt_plan`, the
   plan's model, real token counts and cost 0. A 400 names a field the route
   does not take: drop it in `to_responses_request`.
7. **A tool call.** Ask something only your records can answer. If OpenAI
   refuses top-level function tools (a 400 with
   `subscription_sharing_unsupported_capability` and a `param` such as
   `tools[0]`), make `translate_tools` send one `{"type": "namespace", "name":
   "virtues", "tools": […]}`, keep the `namespace` field a call comes back
   with and send it back on the `function_call` input item, and change
   `stub.rs` and the round-trip test to match.
8. **Background writing.** After a day's summary runs, its calls read
   `route = chatgpt_plan`. No text job sends `response_format` today. When
   one first does, run it here before release.
9. **Refresh after an hour.** A message sent after more than an hour is
   answered, and the row's `updated_at` moves.
10. **The usage limit.** Set a small weekly limit for Virtues in ChatGPT's
    usage settings and use it up. Expect the usage-limit sentence and no
    `wallet` call in that minute. Any other sentence names a code to add to
    `from_error_object`.
11. **Sign-out.** The row is `revoked` with its client kept, and the next chat
    call reads `wallet` or `byo`.

### Measured against a live ChatGPT account, 2026-11-18

About twenty small requests from scripts kept outside the repo.

- **Sign-in** with `client_id=dynamic_agent_client`, PKCE and the loopback
  callback issued a client id with no waitlist, client secret or partner key,
  and granted `chatgpt.tokens.use.direct`.
- **Worked (200):** plain text on `POST /v1/responses`, where billed input
  tokens matched what was sent, so the route adds no prompt of its own;
  function tools inside a `namespace` and at top level (the docs ask for
  namespaces); a tool result sent back with the whole history in `input`
  (`previous_response_id` is not allowed); `text.format` with a JSON schema;
  image input; the hosted `web_search` tool; and the refresh grant, which
  returns a replacement refresh token.
- **Refused:** `POST /v1/chat/completions` and `/v1/embeddings` (401
  `rejected_by_access_enforcement`); audio input (400, although the model's
  catalog entry lists audio); and `temperature` (400 with a `{"detail": …}`
  body).
- **Reasoning** with `summary: "auto"` returned encrypted content and an empty
  summary, so the thinking display would be blank.
- **Caching:** the same 5,776-token prefix sent twice gave 0 cached tokens
  both times, so a long chat may draw its whole history from the allowance on
  every turn.

Not measured: exchanging the code from a different machine than the browser, a
usage-limit error, a long streamed turn, sign-in on a phone, what the server
sees after a refresh token passes its 30 days, and whether `prompt_cache_key`
changes caching. A plan's models have not been through `slot_model_smoke`; run
it before the settings page recommends any of them.

### Who it serves

The subscription stays the default, so nothing changes for the narrative
seeker or the quantified self unless they sign in. If they do, a different
model replies, and tools, charts and structured output were measured to work.
The tech prosumer uses a plan they already pay for. For someone in recovery,
the usage-limit message carries no countdown, percent or count. The data
sovereign picks the vendor and the bill, and we make no privacy claim.

### Decisions still open

The build sends all text work to the plan (decision 3) and includes the
translation (decision 2). Neither is recorded here as the owner's decision.
The one recorded owner action is hiding the sign-in on 2026-11-29.

1. **May a paid product use the self-serve sign-in?** See "What blocks
   offering it". Example: Nick pays for Virtues and for ChatGPT Plus, and
   signs in with ChatGPT on the server in his closet. Submit the interest
   form and ask, and ask in the same message whether unattended background
   jobs are allowed.
2. **Do we keep one provider translation after refusing two?** This plan
   turned down Anthropic-native and Google-native request shapes. Example: a
   later change adds a field to the chat body, and it has to be mapped a
   second time or it silently stops reaching ChatGPT-plan users.
3. **Which work runs on the plan by default?** A Plus plan's five-hour limit
   is shared across every app that uses the plan, and the person can cap one
   app's weekly share in ChatGPT's settings. Example: David Okafor has Plus.
   If day summaries and skills run on his plan overnight, his own morning
   session in ChatGPT could start at the limit. The choices are chat only
   with background work as an opt-in, or all text work, which is what is
   built.
4. **Where do the words "Using ChatGPT plan" go?** OpenAI asks for them near
   the composer or the model selector, and our rule is that nothing a person
   looks at marks where work runs. Built as proposed: in the model picker
   under the model's name, and nowhere on the chat.
5. **Is sign-in from the Mac app and the terminal enough for a first
   version?** The terminal path is not built. Example: a person with a server
   and only an iPhone would use the terminal until sign-in on the phone is
   measured.

## How much the gateways agree

Vercel, OpenRouter and LiteLLM are OpenAI-shaped: the same endpoint, message
array, SSE streaming and bearer auth. Text is near-free to port. Where the
three diverge, costliest first:

| Divergence | Consequence |
|---|---|
| Audio part shape | The per-route encoder. It hits Omni, the largest cost. |
| Model id namespace (`xai/…`, `x-ai/…`, admin aliases) and base path (`/api/v1` or `/v1`) | Each route carries its own ids, and the full endpoint URL is stored, never constructed. |
| Cost reporting: Vercel `usage.cost`, OpenRouter opt-in, LiteLLM a response header | Show cost when it is known. Never depend on it and never invent it. |
| Parameter quirks: reasoning params vary, and the Vercel gateway rejects `response_format` for Gemini | Per route, discovered by a 400. Do not pre-model them. |

### Probed against live OpenRouter, 2026-08-05

With a free key and that date's slot defaults:

- Our body shape returned 200 once the model id used OpenRouter's spelling.
  Of the five slot ids, one matched verbatim, one was respelled and two had
  no equivalent, so a BYO route needs its own model id per slot.
- OpenRouter does not carry Omni's pinned id, so BYO Omni works only on routes
  that carry that exact id. Vercel and a direct Google AI Studio key are the
  clean paths.
- Audio as an `image_url` data URI returned 200 with an `error` body: the
  upstream tried to decode it as an image. The skill would have reported a
  parse error, retried every cron tick and re-billed the person's key.
  `normalize_upstream_error` exists because of it. Audio as `input_audio`
  returned 402, recognized as audio and gated on credit.

## Traps

- **Only the chat-completions path diverts.** `diverts_to_byo` matches
  `/v1/ai/chat/completions` and nothing else. A new route under `/v1/ai/`
  stays on the subscription until someone adds it there, so adding one means
  deciding which side it belongs on and saying so on the settings page.
- **`api/image_gen.rs` posts to `/v1/ai/chat/completions`.** That works on
  Vercel, OpenRouter and LiteLLM. On raw OpenAI, image generation is at
  `/v1/images/generations`.
- **A probe checks one moment, and a bad transcript stays stored.** Keep the
  runtime silence and length check on transcription whichever model produced
  it.
- **`X-Virtues-Purpose` is not accounting.** virtues-api ignores it, and on
  the server it only decides whether a call may start an auto top-up. Do not
  build per-slot accounting on it.
- **Gateway capability tags describe the model.** Gemini 3 advertised
  `tool-use` and returned 400 on parallel calls. Never admit a slot on a tag
  alone.

## Out of scope

- **Per-provider request translation.** A person who wants Anthropic-native or
  Google-native shapes points BYO at a gateway that speaks them. Refused
  twice. The ChatGPT plan's Responses translation is the one exception built
  (decision 2, open).
- **Local chat models as a supported slot.** Tool calling through
  OpenAI-compatible shims is what `slot_model_smoke` exists to catch.
- **A cheaper tier.** Revisit only if BYO users measurably churn at the
  subscription price.

## Open questions

- **Do we measure relay bytes per server?** It is the prerequisite for ever
  pricing a cheaper tier.
- **Should a BYO route be probed on a schedule?** Keys get revoked and work
  gateways change policy, and a 401 mid-day has nowhere to surface.
- **Does a failed BYO route stop or degrade?** Locked above as stop, with no
  fallback to the wallet. Worth re-testing against real reactions, because
  the alternative to a surprise charge is a broken app.
