//! api_key-authenticated client for the virtues-api routes.
//!
//! Attaches the box's device api_key (from the credential vault) on every call.
//! No renewal — the key is stable; the wallet behind it is credited
//! server-side. On a `wallet_empty` 402 it triggers one auto-top-up via atlas
//! (which charges the card + credits the wallet) and retries; other 402s
//! (wallet_expired) and 401 (unknown_key → re-link) surface to the caller.
//!
//! Use this for the proxy routes (`/v1/ai/*`, `/v1/places/*`,
//! `/v1/unsplash/*`).
//!
//! ## The BYO fork
//!
//! When the user has set a BYO provider key, **every chat completion** leaves
//! by the user's endpoint instead of ours — streaming via [`Self::stream`],
//! non-streaming via [`Self::post_json`]. Both consult
//! [`crate::api::settings_byo::load_byo_credential`] and divert before any
//! bearer is read, so virtues-api (wallet, markup, caps, auto-top-up) is out
//! of the inference path entirely. That is the whole point of BYO.
//!
//! The fork is keyed on the route ([`diverts_to_byo`]) rather than on a
//! separate `post_ai()` method, specifically so a new AI caller cannot forget
//! to opt in. That mattered: until 2026-08-05
//! only `stream()` honored the key, and compaction, day summaries, image
//! generation and transcription quietly billed the wallet while the UI said
//! "BYO active". Web search (`/v1/ai/search`) is a body the user's endpoint
//! cannot answer, and the non-AI routes (`/v1/places/*`, `/v1/unsplash/*`)
//! are per-user vendor bills that BYO says nothing about, so all of these
//! keep going through the wallet. Plan of record: `agents/plan/byo-ai-plan.md`.
//!
//! ## The ChatGPT plan fork
//!
//! Ahead of the BYO fork, on the same route: while the person is signed in to
//! a ChatGPT plan, a chat completion whose model fills a text slot goes to
//! their plan instead, translated to the Responses API
//! (`api/chatgpt_plan/responses.rs`) and recorded with route `chatgpt_plan`.
//! A plan cannot answer image generation or audio, so those fall through to
//! the BYO key or the wallet, and are refused with a sentence when there is
//! neither. Like a BYO failure, a plan's refusal is never re-sent to the
//! wallet.
//!
//! ## Purpose: who may start an auto top-up
//!
//! Calls carry an `X-Virtues-Purpose` header (`user`/`system`), which
//! virtues-api ignores: there is one wallet. On this server the purpose decides
//! one thing. Only a call the person makes (`Purpose::User`) may start an auto
//! top-up. Background work (`Purpose::System`: day pages, the setup pass,
//! transcription, headless runs) never charges the card. When the wallet is
//! empty it is refused with `background_paused` and waits for the next top-up.

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sqlx::PgPool;

use super::renew;

/// Is this one of the metered *inference* routes, as opposed to the fixed-cost
/// vendor proxies (`/v1/places/*`, `/v1/unsplash/*`)?
///
/// Decides the completion timeout and whether a response's `usage` block is
/// captured into `app_ai_calls`.
fn is_ai_path(path: &str) -> bool {
    path.starts_with("/v1/ai/")
}

/// May this call leave by the owner's BYO endpoint?
///
/// A BYO credential is one chat-completions URL, and the fork posts the body
/// there whatever path the caller named. So the chat-completions route is the
/// only one that diverts. Web search (`/v1/ai/search`) speaks the gateway's
/// own protocol, which an owner's endpoint cannot answer, and it stays on the
/// subscription as the settings page says.
///
/// Every caller of a chat model uses this one path, so a new caller diverts
/// without opting in. A route that diverts must also satisfy [`is_ai_path`],
/// or a BYO call would go unrecorded in `app_ai_calls`.
fn diverts_to_byo(path: &str) -> bool {
    path == "/v1/ai/chat/completions"
}

/// The code on the 402 for an image or audio call that a ChatGPT plan cannot
/// answer, on a server with neither a subscription nor a BYO key to send it
/// to instead. [`payment_required_message`] words it.
pub const CHATGPT_PLAN_TEXT_ONLY: &str = "chatgpt_plan_text_only";

/// Where a chat completion goes while a ChatGPT plan is in charge of text.
enum PlanRoute {
    /// To the plan, as this model.
    Plan { plan: crate::api::chatgpt_plan::Plan, model: String },
    /// Refused here, with this response.
    Refuse(ApiResponse),
    /// On to the BYO fork and the wallet, as if there were no plan.
    Elsewhere,
}

/// How many times a chat completion may come back empty before we give up.
///
/// A reasoning model can spend its entire output budget thinking and return a
/// message with no content at all. Measured on the box 2026-08-11, segmenting
/// 2026-08-09 on `xai/grok-4.5`: `completion_tokens = 1009`, of which
/// `reasoning_tokens = 1009` — zero content tokens, billed in full. The caller
/// saw "LLM returned empty summary" and that day's autobiography was lost with
/// no retry; 2026-08-03 died the same way on a different model. Raising
/// `max_tokens` does not fix it (the same run recorded 7214 completion tokens
/// against a 4000 cap, so reasoning is not bounded by it), and
/// `reasoning_effort` is a no-op on THAT model — a resend is the only lever
/// there. (Sonnet 5 honors it; `completion::system_completion` sends it.)
///
/// 3 attempts: empty output is sporadic rather than deterministic, so a couple
/// of resends is the difference between losing a day and not, while still
/// bounding the spend on a model that has genuinely stopped answering.
const EMPTY_COMPLETION_ATTEMPTS: u32 = 3;

/// A successful chat completion carrying no assistant text.
///
/// Gated on `choices` being present so it only judges chat-shaped responses,
/// and on success so a real error status falls through to the caller's own
/// handling untouched.
///
/// "No assistant text" is not "no answer". An image model answers with
/// `content: ""` and the picture in `message.images[]` (the shape
/// `image_gen.rs` parses), and a tool-calling model answers with
/// `tool_calls[]` and blank content. Measured on the box 2026-09-14: every
/// `generate_image` call came back in ~18s with a billed image, was judged
/// empty on its blank `content`, and was resent — and the 30s per-tool
/// timeout then killed the resend mid-flight. Three images paid for, none
/// shown. So a choice is empty only when it carries no text, no image, no
/// content parts, and no tool call.
fn is_empty_completion(resp: &ApiResponse) -> bool {
    if !resp.is_success() {
        return false;
    }
    let Some(choices) = resp.body["choices"].as_array() else {
        return false;
    };
    // An empty `choices` array is the same failure wearing a different shape.
    choices.iter().all(|c| {
        let message = &c["message"];
        let has_text = message["content"]
            .as_str()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let non_empty_array =
            |key: &str| message[key].as_array().is_some_and(|a| !a.is_empty());
        !(has_text
            || non_empty_array("content")
            || non_empty_array("images")
            || non_empty_array("tool_calls"))
    })
}

/// Turn an upstream's "HTTP 200, but actually an error" into a real error.
///
/// Some gateways answer a failed call with a 2xx whose body carries `error`
/// and no `choices`. **Verified against OpenRouter 2026-08-05**: sending audio
/// in our `image_url` data-URI shape returns HTTP 200 with
/// `error.message = "Failed to load image from data:audio/wav;base64,…"` —
/// the upstream tried to decode the audio as an image, failed, and said so at
/// status 200.
///
/// Left alone, that is the only *quiet* BYO failure. Every other one we probed
/// is loud: a wrong model id 400s, a missing model 400s, an unfunded account
/// 402s. This one passes `is_success()`, so callers fall through to parsing
/// and report something misleading — the transcription skill would raise
/// "missing choices[0].message.content", blaming its own parse for the
/// upstream's refusal, and then retry every cron tick, re-billing the user's
/// key for audio that can never succeed in that shape.
///
/// So: a 2xx carrying `error` and no `choices` becomes a 502 with the
/// upstream's own message preserved. The user reads why their provider said
/// no, which is the whole point of not translating provider errors.
fn normalize_upstream_error(resp: ApiResponse) -> ApiResponse {
    if !resp.is_success() || resp.body.get("choices").is_some() {
        return resp;
    }
    let Some(err) = resp.body.get("error") else {
        return resp;
    };
    let message = err
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("upstream reported an error without a message");
    tracing::warn!(
        upstream_status = resp.status,
        message,
        "BYO upstream returned an error body at a success status; treating as 502"
    );
    ApiResponse {
        status: 502,
        body: json!({
            "error": "byo_upstream_error",
            "message": message,
            "upstream_status": resp.status,
        }),
    }
}

/// Put the messages back into the plainest OpenAI-compatible shape before they
/// leave for someone else's server.
///
/// The box marks a prompt-cache breakpoint on the system message, which needs
/// block-shaped content (`[{type:"text", text, cache_control}]`) instead of a
/// bare string. Our gateway forwards that to Anthropic and it pays for itself.
/// A BYO endpoint is a different animal: it is llama.cpp or Ollama or vLLM or
/// LM Studio, it gains NOTHING from an Anthropic cache hint, and a strict body
/// parser is entitled to refuse both the unknown `cache_control` key and an
/// array where it wants a string. Sending it would be all risk and no benefit,
/// on the one route whose failures the owner has to debug themselves.
///
/// So: drop `cache_control` wherever it appears, and collapse a content array
/// back to a string when every part is text. Arrays that carry an image, a file
/// or audio stay arrays — that shape is the standard one for attachments and is
/// how a BYO endpoint expects to receive them.
fn plainest_messages(map: &mut serde_json::Map<String, Value>) {
    let Some(messages) = map.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return;
    };
    for message in messages.iter_mut() {
        let Some(parts) = message.get_mut("content").and_then(|c| c.as_array_mut()) else {
            continue;
        };
        for part in parts.iter_mut() {
            if let Some(obj) = part.as_object_mut() {
                obj.remove("cache_control");
            }
        }
        let all_text = parts.iter().all(|p| {
            p.get("type").and_then(|t| t.as_str()) == Some("text") && p.get("text").is_some()
        });
        if all_text {
            let joined: String = parts
                .iter()
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("");
            if let Some(obj) = message.as_object_mut() {
                obj.insert("content".into(), Value::String(joined));
            }
        }
    }
}

/// Re-address a request body for the user's endpoint.
///
/// **A model id is an address on one gateway, not a portable name.** Callers
/// build bodies with ours (`spacexai/grok-4.5` is where Vercel keeps the chat
/// model), and every caller names one explicitly. OpenRouter spells that same
/// model `x-ai/grok-4.5` and does not carry `google/gemini-3-flash` at all, and
/// a provider's own API (OpenAI direct) carries none of them.
///
/// So the address belongs to the route and the slot keeps only the role. We
/// turn the body's model back into the slot it stands for, then look up what
/// the user calls that slot:
///
/// - **The slot is in the user's map:** their id goes.
/// - **The map is empty:** their endpoint uses our ids (Vercel does; a LiteLLM
///   can be aliased to), and the body passes through.
/// - **A text slot (Lite, Deep) is not in a map that names Standard:** the
///   Standard model goes. Setup asks for one model, and a credential saved
///   there names only Standard; Lite and Deep work runs on any chat model,
///   and the one they named is one their endpoint serves.
/// - **Omni or Image is not in a map that names anything:** the call is
///   refused with a sentence naming the row to fill. A map that names any
///   model says the endpoint does not use our ids, and those two slots need a
///   model that takes audio or draws pictures, which a chat model may not.
///
/// Two cases pass through untouched: a body whose model is not a slot default
/// (the user pinned it from the picker; their choice stands), and a body that
/// names no model, which the legacy `default_model` fills if set.
fn apply_byo_model(body: &Value, byo: &crate::api::settings_byo::ByoCredential) -> Result<Value> {
    use virtues_registry::models::ModelSlot;
    let mut body = body.clone();
    let Value::Object(map) = &mut body else {
        return Ok(body);
    };
    plainest_messages(map);

    let ours = map.get("model").and_then(|m| m.as_str()).map(String::from);
    let Some(ours) = ours else {
        // Unpinned body: the legacy single-model field is the only thing that
        // can speak to it, since we have no slot to look up.
        if let Some(fallback) = byo.default_model.as_deref() {
            map.insert("model".into(), Value::String(fallback.into()));
        }
        return Ok(body);
    };

    let Some(slot) = crate::api::model_catalog::slot_for_model(&ours) else {
        return Ok(body);
    };
    let theirs = match byo.models.get(slot.as_str()) {
        Some(theirs) => Some(theirs),
        None if byo.models.is_empty() => None,
        None => match slot {
            ModelSlot::Lite | ModelSlot::Deep => byo.models.get(ModelSlot::Standard.as_str()),
            ModelSlot::Standard => None,
            ModelSlot::Omni => return Err(anyhow!(byo_slot_unset("audio and photos", "Audio"))),
            ModelSlot::Image => return Err(anyhow!(byo_slot_unset("pictures", "Pictures"))),
            // Dictation never posts a chat body: the browser streams to the
            // gateway on a token (`api::dictation`), which a BYO endpoint
            // cannot mint. Nothing to re-address.
            ModelSlot::Dictation => None,
            // Voice is the same: the phone streams to the gateway on a token
            // (`api::voice`), so no body goes through a BYO endpoint.
            ModelSlot::Voice => None,
            // Speech goes through `api.virtues.com`'s speech route
            // (`api::voice_greetings`), never a BYO endpoint.
            ModelSlot::Speech => None,
        },
    };
    if let Some(theirs) = theirs {
        tracing::debug!(slot = slot.as_str(), ours = %ours, theirs = %theirs, "re-addressed for BYO route");
        map.insert("model".into(), Value::String(theirs.clone()));
    }
    Ok(body)
}

/// What a call says when the person's own AI names models but none for the
/// work this call does. `row` is the row's name on Settings → Models → Your
/// own AI provider (`ByoPage.svelte`).
fn byo_slot_unset(what: &str, row: &str) -> String {
    format!(
        "Your own AI has no model set for {what}, so nothing was sent. Enter one under {row} in Settings → Models → Your own AI provider."
    )
}

/// The skill run a subprocess's calls belong to. The runner sets it for
/// each command skill (`skill_runner::run_subprocess`); the box's own
/// process never has it.
pub const SKILL_RUN_ENV: &str = "VIRTUES_SKILL_RUN_ID";

/// The run this process is part of. `None` outside a run.
pub fn skill_run_id() -> Option<String> {
    std::env::var(SKILL_RUN_ENV).ok().filter(|v| !v.is_empty())
}

/// The error code of a model call refused because the program's skill lists
/// no `models:`.
pub const SKILL_MODEL_UNDECLARED: &str = "skill_model_undeclared";

/// The error code of a model call refused because the run reached its
/// per-run spending limit.
pub const SKILL_RUN_LIMIT: &str = "skill_run_limit";

/// [`BearerClient::post_json`]'s check for a call made inside `run_id`: a
/// refusal to return in place of the call, or `None` to make it.
async fn refusal_for(pool: &PgPool, run_id: &str, body: &Value) -> Result<Option<ApiResponse>> {
    let row: Option<(String, Value)> = sqlx::query_as(
        "SELECT a.id, a.config FROM app_skill_runs r JOIN app_skills a ON a.id = r.skill_id WHERE r.id = $1",
    )
    .bind(run_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| anyhow!("reading the run's skill: {e}"))?;
    let refuse = |code: &str, message: String| {
        Ok(Some(ApiResponse { status: 403, body: json!({ "error": { "code": code, "message": message } }) }))
    };
    let Some((skill, config)) = row else {
        return refuse(SKILL_MODEL_UNDECLARED, format!("Run {run_id} belongs to no skill, so it cannot call a model."));
    };
    let declared: Vec<&str> = config
        .get("models")
        .and_then(|m| m.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    if declared.is_empty() {
        return refuse(
            SKILL_MODEL_UNDECLARED,
            format!("{skill}'s program called a model, and its SKILL.md lists no `models:`. Add the slots it calls, such as `models: lite`."),
        );
    }
    let requested = body.get("model").and_then(|m| m.as_str()).unwrap_or_default();
    if let Some(slot) = crate::api::model_catalog::slot_for_model(requested) {
        if !declared.contains(&slot.as_str()) {
            tracing::warn!(skill, model = requested, slot = slot.as_str(), "a program called a model in a slot its `models:` does not list");
        }
    }
    if let Some(cap) = crate::skill_runner::limits::Limits::from_config(&config).max_llm_cost_micros {
        let spent: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(cost_micros), 0)::bigint FROM app_ai_calls WHERE skill_run_id = $1")
                .bind(run_id)
                .fetch_one(pool)
                .await
                .map_err(|e| anyhow!("reading the run's spend: {e}"))?;
        if spent >= cap {
            return refuse(
                SKILL_RUN_LIMIT,
                format!("{skill} reached its limit of ${:.2} for one run, so this run makes no more model calls.", cap as f64 / 1_000_000.0),
            );
        }
    }
    Ok(None)
}

/// The person's own AI key, when one is saved and active. A saved key that
/// can't be read (it fails to decrypt after a restore onto another server, the
/// row is missing a field, the read fails) refuses the call. Sending the call
/// to the wallet instead would move the person's data to Virtues' gateway, and
/// bill them, when they chose their own AI so that it would not.
async fn byo_or_refuse(pool: &PgPool) -> Result<Option<crate::api::settings_byo::ByoCredential>> {
    crate::api::settings_byo::load_byo_credential(pool).await.map_err(|e| {
        tracing::error!(error = %e, "the saved AI key could not be read; the call was not sent");
        anyhow!(BYO_UNREADABLE)
    })
}

/// What a call says when the person's own AI key can't be read.
pub const BYO_UNREADABLE: &str =
    "Your own AI's key couldn't be read, so nothing was sent. Save the key again in Settings → Models → Your own AI provider.";

/// The sentence for a metered 402, with its code — prose for the owner, code
/// for the support conversation, in one string because every caller here
/// surfaces a single `Error::ExternalApi(String)`.
///
/// Reads the box's last-known entitlement to tell two states apart that the
/// wire cannot: virtues-api answers `wallet_empty` to a never-subscribed
/// account and to a paying one whose balance ran out, and "Usage limit
/// reached" / "add credits" is the wrong instruction to the first. Someone who
/// never subscribed has not hit a limit; they need a subscription. This is the
/// moment-of-need — the one place the offer is honest — so the sentence must
/// name the right door.
pub fn payment_required_message(body: &Value, feature: &str) -> String {
    let code = body["error"]["code"].as_str().unwrap_or("payment_required");
    let what = feature.replace('_', " ");
    let free = matches!(
        crate::api::subscription::last_known_entitlement(),
        Some(crate::virtues_api::renew::Entitlement::Free)
    );
    let msg = match code {
        "wallet_empty" | "insufficient_budget" | "wallet_expired" if free => format!(
            "{what} needs a Virtues subscription — there is no wallet behind this server yet. Subscribe in Settings → Billing, or bring your own AI key."
        ),
        "wallet_empty" | "insufficient_budget" => format!(
            "Wallet empty — {what} is paused until it is topped up (Settings → Billing)."
        ),
        "background_paused" => format!(
            "Wallet empty. {what} waits until the wallet is topped up. Work your server does on its own never charges your card."
        ),
        "topup_disabled" => format!(
            "Wallet empty and auto top-up is off — {what} is paused. Top up in Settings → Billing."
        ),
        "card_declined" | "authentication_required" => format!(
            "Auto top-up failed (card) — {what} is paused. Update your card through Stripe in Settings → Billing."
        ),
        "monthly_cap_reached" => format!(
            "Monthly spending cap reached — {what} is paused until next month, or raise the cap in Settings → Billing."
        ),
        "subscription_inactive" | "wallet_expired" => format!(
            "Your subscription has lapsed — {what} is paused until it renews."
        ),
        "unknown_key" | "invalid_api_key" => format!(
            "This server's Virtues key is not recognized — reconnect your account in Settings → Billing. {what} is paused."
        ),
        "call_too_expensive" => format!("{what} was refused: the call would exceed the wallet."),
        CHATGPT_PLAN_TEXT_ONLY => format!(
            "{what} can't use a ChatGPT plan, which covers text only. Subscribe in Settings → Billing, or bring your own AI key, to turn it on."
        ),
        _ => format!("Payment required — {what} is paused."),
    };
    format!("{msg} [{code}]")
}

/// Whether `error` is a metered call's 402, as [`payment_required_message`]
/// words it: an `Error::ExternalApi` whose sentence ends in the gateway's
/// code in brackets. For a caller that reports "billing stopped this"
/// differently from any other failure. Read here, beside the one function
/// that writes the shape.
pub fn is_payment_refusal(error: &crate::error::Error) -> bool {
    let crate::error::Error::ExternalApi(message) = error else {
        return false;
    };
    message
        .strip_suffix(']')
        .and_then(|m| m.rsplit_once(" ["))
        .is_some_and(|(_, code)| {
            !code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// Convert an `AutoTopupOutcome` non-Funded variant into the same 402
/// error shape virtues-api would have returned. Lets iOS handle every
/// error via one contract regardless of whether the box did recovery.
fn synthesize_topup_failure(outcome: renew::AutoTopupOutcome) -> ApiResponse {
    let (code, extra) = match &outcome {
        renew::AutoTopupOutcome::CardDeclined { stripe_code, message } => (
            "card_declined",
            json!({ "stripe_code": stripe_code, "message": message }),
        ),
        renew::AutoTopupOutcome::AuthenticationRequired { payment_intent } => (
            "authentication_required",
            json!({ "payment_intent": payment_intent }),
        ),
        renew::AutoTopupOutcome::MonthlyCapReached { cap_micros, charged_micros } => (
            "monthly_cap_reached",
            json!({
                "monthly_cap_micros": cap_micros,
                "monthly_charges_micros": charged_micros,
            }),
        ),
        renew::AutoTopupOutcome::SubscriptionInactive => (
            "subscription_inactive",
            json!({ "message": "subscription is not active" }),
        ),
        // Funded shouldn't reach here.
        renew::AutoTopupOutcome::Funded { .. } => (
            "internal",
            json!({ "message": "unexpected Funded in synthesize" }),
        ),
    };
    let mut error = json!({ "code": code });
    if let Some(obj) = extra.as_object() {
        for (k, v) in obj {
            error[k] = v.clone();
        }
    }
    ApiResponse {
        status: 402,
        body: json!({ "error": error }),
    }
}

/// Synthesize the same 402 shape used for top-up failures, but with code
/// `topup_disabled`. Bubbles up when the user has turned auto-top-up off
/// or the breaker tripped after 3 consecutive failures in 24h.
/// The 402 a background call gets on an empty wallet, instead of a top-up.
fn synthesize_background_paused() -> ApiResponse {
    ApiResponse {
        status: 402,
        body: json!({
            "error": {
                "code": "background_paused",
                "message": "the wallet is empty, and background work never starts a top-up.",
            }
        }),
    }
}

fn synthesize_topup_disabled() -> ApiResponse {
    ApiResponse {
        status: 402,
        body: json!({
            "error": {
                "code": "topup_disabled",
                "message":
                    "auto-top-up is disabled (either by you or by the \
                     3-failure circuit breaker). Top up manually from \
                     Settings → Billing, or set a BYO provider key.",
            }
        }),
    }
}

/// Check whether the box should attempt auto-top-up for the next 402.
/// False when the user has explicitly disabled it, or when the
/// `auto_topup_failures_24h` counter has reached the breaker threshold.
async fn auto_topup_allowed(pool: &sqlx::PgPool) -> bool {
    let row: Option<(bool, i32)> = sqlx::query_as(
        "SELECT auto_topup_enabled, auto_topup_failures_24h \
         FROM app_user_profile \
         WHERE id = '00000000-0000-0000-0000-000000000001'",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    match row {
        Some((enabled, failures)) => enabled && failures < AUTO_TOPUP_FAILURE_THRESHOLD,
        // Singleton row should always exist; if it somehow doesn't, default
        // to allowed (matches the column default).
        None => true,
    }
}

/// Record a successful top-up: reset the failure counter, and enforce the
/// RATE guard. Counts auto-top-ups within a rolling 24h window; if the count
/// exceeds `AUTO_TOPUP_MAX_PER_WINDOW`, trip the breaker
/// (`auto_topup_enabled = FALSE`) so a runaway loop can't keep charging the
/// card unboundedly (the failure breaker only catches *failed* charges). The
/// monthly cap bounds total spend; this bounds the velocity.
async fn record_topup_success(pool: &sqlx::PgPool) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now();
    let row: Option<(i32, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT auto_topup_count_window, auto_topup_window_start \
         FROM app_user_profile \
         WHERE id = '00000000-0000-0000-0000-000000000001'",
    )
    .fetch_optional(pool)
    .await?;
    // Roll the window if it's stale (or unset); otherwise increment within it.
    let (count, window_start) = match row {
        Some((c, Some(start))) if now.signed_duration_since(start).num_seconds() < AUTO_TOPUP_WINDOW_SECS => {
            (c + 1, start)
        }
        _ => (1, now),
    };
    let tripped = count > AUTO_TOPUP_MAX_PER_WINDOW;
    if tripped {
        tracing::warn!(
            count,
            "auto-top-up rate guard tripped — disabling auto-top-up (too many refills in 24h)"
        );
    }
    sqlx::query(
        "UPDATE app_user_profile \
         SET auto_topup_failures_24h = 0, \
             auto_topup_count_window = $1, \
             auto_topup_window_start = $2, \
             auto_topup_enabled = CASE WHEN $3 THEN FALSE ELSE auto_topup_enabled END, \
             auto_topup_disabled_at = CASE WHEN $3 THEN now() ELSE NULL END \
         WHERE id = '00000000-0000-0000-0000-000000000001'",
    )
    .bind(count)
    .bind(window_start)
    .bind(tripped)
    .execute(pool)
    .await
    .map(|_| ())
}

/// Increment the failure counter; if we hit the breaker threshold, flip
/// `auto_topup_enabled = FALSE` and record the timestamp. The user can
/// re-enable from `/settings/billing` after fixing whatever was wrong
/// (declined card, payment method, etc).
async fn record_topup_failure(pool: &sqlx::PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE app_user_profile \
         SET auto_topup_failures_24h = auto_topup_failures_24h + 1, \
             auto_topup_enabled = CASE \
                 WHEN auto_topup_failures_24h + 1 >= $1 THEN FALSE \
                 ELSE auto_topup_enabled \
             END, \
             auto_topup_disabled_at = CASE \
                 WHEN auto_topup_failures_24h + 1 >= $1 THEN now() \
                 ELSE auto_topup_disabled_at \
             END \
         WHERE id = '00000000-0000-0000-0000-000000000001'",
    )
    .bind(AUTO_TOPUP_FAILURE_THRESHOLD)
    .execute(pool)
    .await
    .map(|_| ())
}

/// How many consecutive auto-top-up failures we tolerate before the
/// breaker trips and auto-top-up is disabled. The counter is reset by a
/// successful top-up OR by the sweeper rolling the daily window.
const AUTO_TOPUP_FAILURE_THRESHOLD: i32 = 3;

/// Rolling window for the success-rate guard, and the max auto-top-ups allowed
/// within it before the breaker trips. At the $20 default that's ~$100/24h of
/// auto-refills before the box stops charging the card and asks the user to
/// intervene — a velocity bound on runaway loops, complementing the monthly cap.
const AUTO_TOPUP_WINDOW_SECS: i64 = 24 * 60 * 60;
const AUTO_TOPUP_MAX_PER_WINDOW: i32 = 5;

/// A fully-read virtues-api response: status + parsed JSON body.
pub struct ApiResponse {
    pub status: u16,
    pub body: Value,
}

impl ApiResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Outcome of opening a streaming request. On success the body is left
/// untouched so the caller can read the SSE stream; on a non-2xx the error
/// body is already drained into `body` (we can't both peek and stream).
pub enum StreamOutcome {
    Stream(reqwest::Response),
    Error { status: u16, body: String },
}

/// What the call is for: whether it may start an auto top-up (see the
/// module docs). Also sent as the `X-Virtues-Purpose` header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// User-initiated work (chat, agent loops, on-demand search).
    User,
    /// Work the server does with nobody waiting on it (transcription, ER,
    /// summaries, day pages, the setup pass, headless runs). It is billed
    /// like `User`, but never starts an auto top-up.
    System,
}

impl Purpose {
    fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BearerClient {
    http: reqwest::Client,
    /// For non-streaming `/v1/ai/*` POSTs. Nothing arrives until the model
    /// finishes the whole generation, so these get the completion timeout
    /// rather than the 60s request timeout — the nightly day-summary
    /// segmentation died at exactly 60s for three days straight (2026-08-09..11)
    /// before this split existed. Keyed on [`is_ai_path`], like cost capture.
    completion_http: reqwest::Client,
    stream_http: reqwest::Client,
    pool: PgPool,
    api_url: String,
    atlas_url: String,
    purpose: Purpose,
    /// Feature bucket for box-local cost capture (`app_ai_calls`). Set by
    /// background callers (e.g. "transcription", "day_summary"); falls back to
    /// the purpose tag. The streaming chat path records its own row (cost only
    /// arrives in the SSE trailer), so this drives the non-streaming `post_json`
    /// capture.
    feature: Option<String>,
    /// The role this client's calls are made for, when its caller asks by
    /// slot. Recorded on each `app_ai_calls` row; without it the row's role
    /// is read off the model asked for (`ai_calls::slot_of`).
    slot: Option<virtues_registry::models::ModelSlot>,
    /// Where a ChatGPT plan's sign-in and API live: OpenAI's, except in tests.
    chatgpt: crate::api::chatgpt_plan::Endpoints,
}

impl BearerClient {
    pub fn from_env(pool: PgPool) -> Self {
        let api_url = super::api_url();
        let atlas_url = super::atlas_url();
        Self {
            http: crate::http_client::virtues_api_client(),
            completion_http: crate::http_client::virtues_api_completion_client(),
            stream_http: crate::http_client::virtues_api_streaming_client(),
            pool,
            api_url,
            atlas_url,
            // No-op now (single wallet); just the default telemetry tag.
            purpose: Purpose::User,
            feature: None,
            slot: None,
            chatgpt: crate::api::chatgpt_plan::Endpoints::openai(),
        }
    }

    /// A client whose virtues-api and ChatGPT endpoints are local stubs, with
    /// no proxy, for tests that drive the forks end to end.
    #[cfg(test)]
    pub(crate) fn for_tests(pool: PgPool, api_url: &str, chatgpt: crate::api::chatgpt_plan::Endpoints) -> Self {
        let http = reqwest::Client::builder().no_proxy().build().expect("test HTTP client");
        Self {
            http: http.clone(),
            completion_http: http.clone(),
            stream_http: http,
            pool,
            api_url: api_url.to_string(),
            atlas_url: String::new(),
            purpose: Purpose::User,
            feature: None,
            slot: None,
            chatgpt,
        }
    }

    /// Whether this call may start an auto top-up: only one the person makes.
    fn may_top_up(&self) -> bool {
        self.purpose == Purpose::User
    }

    /// Override the call purpose. Background callers tag `Purpose::System`,
    /// which never starts an auto top-up (see [`Purpose`]).
    pub fn with_purpose(mut self, purpose: Purpose) -> Self {
        self.purpose = purpose;
        self
    }

    /// Tag the cost bucket recorded into `app_ai_calls` for this client's
    /// `post_json` calls to `/v1/ai/*` (e.g. "transcription", "day_summary").
    pub fn with_feature(mut self, feature: impl Into<String>) -> Self {
        self.feature = Some(feature.into());
        self
    }

    /// Name the role this client's calls are made for (see the `slot` field).
    pub fn with_slot(mut self, slot: virtues_registry::models::ModelSlot) -> Self {
        self.slot = Some(slot);
        self
    }

    /// The role a call with `body` is made for: this client's slot, else the
    /// one slot using the model the body asks for. Read from the body as the
    /// caller built it, before a fork swaps in another address for the model.
    async fn slot_asked(&self, path: &str, body: &Value) -> Option<virtues_registry::models::ModelSlot> {
        if self.slot.is_some() || !is_ai_path(path) {
            return self.slot;
        }
        let model = body.get("model").and_then(|m| m.as_str())?;
        crate::api::ai_calls::slot_of(&self.pool, model).await
    }

    /// POST JSON to a virtues-api route, attaching the api_key. On a
    /// `wallet_empty`/`insufficient_budget` 402 it triggers one auto-top-up via
    /// atlas (`/credits/auto-topup`) and retries once; typed errors
    /// (`card_declined`, `monthly_cap_reached`, …) and other 402s surface to the
    /// caller. A 401 (`unknown_key`) means the box must re-link.
    ///
    /// For `/v1/ai/*` calls, the authoritative `usage.cost` in the response is
    /// captured into `app_ai_calls` here — the single chokepoint, so every
    /// non-streaming AI feature (compaction, day summaries, transcription, …)
    /// is accounted for without per-caller bookkeeping.
    ///
    /// **BYO fork.** A configured BYO key diverts a chat completion to the
    /// user's own endpoint before any bearer is read — see the module docs.
    /// Web search and the non-AI routes never divert.
    pub async fn post_json(&self, path: &str, body: &Value) -> Result<ApiResponse> {
        if let Some(refused) = self.refusal_for_run(path, body).await? {
            return Ok(refused);
        }
        if diverts_to_byo(path) {
            match self.plan_route(body).await? {
                PlanRoute::Plan { plan, model } => return self.post_chatgpt_plan(path, body, &plan, &model).await,
                PlanRoute::Refuse(resp) => return Ok(resp),
                PlanRoute::Elsewhere => {}
            }
            if let Some(byo) = byo_or_refuse(&self.pool).await? {
                return self.post_direct_upstream(path, body, &byo).await;
            }
        }
        let bearer = self.ensure_bearer().await?;
        let slot = self.slot_asked(path, body).await;
        let mut attempt = 0;
        loop {
            attempt += 1;
            let resp = self.send(path, body, &bearer).await?;
            let resp = self.handle_402_and_retry_post(path, body, resp).await?;
            // Every attempt is billed, so every attempt is recorded — a retry
            // that vanished from `app_ai_calls` would make the wallet lie.
            self.record_ai_usage(path, body, &resp, crate::api::ai_calls::Route::Wallet, slot)
                .await;
            if attempt < EMPTY_COMPLETION_ATTEMPTS && is_empty_completion(&resp) {
                tracing::warn!(
                    path,
                    attempt,
                    "completion came back with no content (all output spent on \
                     reasoning) — retrying"
                );
                continue;
            }
            return Ok(resp);
        }
    }

    /// Whether a model call from a skill's program may go out. A program gets
    /// its run's id as [`SKILL_RUN_ENV`]; the server's own calls have none
    /// and are never refused here. The program's skill must list the slots it
    /// calls in `models:` (agents/build/skill-shape.md, rule 2), and
    /// the run must be under its per-run spending limit, which nothing else
    /// checks for a program.
    ///
    /// The slot is not enforced, only logged: one model can fill several
    /// slots, so a call's model does not say which slot the program asked for.
    async fn refusal_for_run(&self, path: &str, body: &Value) -> Result<Option<ApiResponse>> {
        if !is_ai_path(path) {
            return Ok(None);
        }
        // absent-ok: only a skill's program has a run.
        let Some(run_id) = skill_run_id() else {
            return Ok(None);
        };
        refusal_for(&self.pool, &run_id, body).await
    }

    /// BYO path for non-streaming AI calls — the `post_json` twin of
    /// [`Self::stream_direct_upstream`].
    ///
    /// Deliberately has **no 402 handling**: auto-top-up exists to refill our
    /// wallet, and this call never touches it. Whatever the user's provider
    /// says — 401 on a revoked key, 404 on a model their gateway does not
    /// carry, 429 on their own rate limit — is returned verbatim, because
    /// translating it would only obscure whose limit was hit. There is also no
    /// silent fallback to the wallet: spending the user's Virtues balance to
    /// paper over their misconfiguration is exactly the surprise BYO exists to
    /// prevent.
    async fn post_direct_upstream(
        &self,
        path: &str,
        body: &Value,
        byo: &crate::api::settings_byo::ByoCredential,
    ) -> Result<ApiResponse> {
        let slot = self.slot_asked(path, body).await;
        let body = apply_byo_model(body, byo)?;
        // Always a chat completion (only `diverts_to_byo` routes reach here),
        // so it gets the completion timeout like the wallet path in `send`.
        let resp = self
            .completion_http
            .post(&byo.endpoint_url)
            .header("Authorization", format!("Bearer {}", byo.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            // `without_url`: an endpoint may carry its key in the query string.
            .map_err(|e| anyhow!("BYO upstream request failed: {}", e.without_url()))?;
        let status = resp.status().as_u16();
        let resp = normalize_upstream_error(ApiResponse {
            status,
            body: resp.json::<Value>().await.unwrap_or_else(|_| json!({})),
        });
        // Still recorded, still keyed on the model actually sent. The row's
        // `cost_micros` lands at 0 because no upstream but our own gateway
        // reports `usage.cost` — and 0 is the honest number here, since
        // `app_ai_calls` measures what the *wallet* spent, which for a BYO call
        // is nothing. Presenting that as the user's total AI cost would be the
        // lie; showing tokens instead is `agents/plan/byo-ai-plan.md` phase 5.
        self.record_ai_usage(path, &body, &resp, crate::api::ai_calls::Route::Byo, slot)
            .await;
        Ok(resp)
    }

    /// Decide whether a chat completion goes to the person's ChatGPT plan.
    ///
    /// A failed read is an error, not "no plan": answering "no plan" would
    /// send the person's text to their subscription without asking.
    async fn plan_route(&self, body: &Value) -> Result<PlanRoute> {
        use crate::api::chatgpt_plan;
        let Some(plan) = chatgpt_plan::load(&self.pool)
            .await
            .map_err(|e| anyhow!("ChatGPT plan lookup: {e}"))?
        else {
            return Ok(PlanRoute::Elsewhere);
        };
        let requested = body.get("model").and_then(|m| m.as_str()).unwrap_or_default();
        let role = chatgpt_plan::role_of(&self.pool, requested)
            .await
            .map_err(|e| anyhow!("ChatGPT plan routing: {e}"))?;
        if chatgpt_plan::is_text_slot(role) && !chatgpt_plan::carries_media(body) {
            if !plan.signed_in {
                let failure = chatgpt_plan::sign_in_again();
                return Ok(PlanRoute::Refuse(ApiResponse { status: failure.status, body: failure.body() }));
            }
            let plan = if plan.models.is_empty() {
                // The list could not be read at sign-in. Read it now, and let
                // the call fail with the plan's own reason if it still cannot.
                match chatgpt_plan::refresh_models(&self.pool, &self.http, &self.chatgpt, &plan).await {
                    Ok(fresh) => fresh,
                    Err(chatgpt_plan::TokenError::Plan(failure)) => {
                        return Ok(PlanRoute::Refuse(ApiResponse { status: failure.status, body: failure.body() }))
                    }
                    Err(e) => return Err(anyhow!("{e}")),
                }
            } else {
                plan
            };
            let Some(model) = plan.model_for(role, requested) else {
                let failure = chatgpt_plan::Failure {
                    status: 503,
                    code: "chatgpt_plan_no_models".into(),
                    message: "Your ChatGPT plan didn't list a model your server can use. Try again in a few minutes.".into(),
                };
                return Ok(PlanRoute::Refuse(ApiResponse { status: failure.status, body: failure.body() }));
            };
            return Ok(PlanRoute::Plan { plan, model });
        }

        // Image or audio: the plan cannot answer it, so it goes where it
        // would without a plan, when there is somewhere for it to go.
        let byo = crate::api::settings_byo::byo_is_active_checked(&self.pool)
            .await
            .map_err(|e| anyhow!("BYO lookup: {e}"))?;
        if byo || super::box_key(&self.pool).await?.is_some() {
            return Ok(PlanRoute::Elsewhere);
        }
        Ok(PlanRoute::Refuse(ApiResponse {
            status: 402,
            body: json!({ "error": {
                "code": CHATGPT_PLAN_TEXT_ONLY,
                "message": "Image generation and audio can't use a ChatGPT plan. Subscribe in Settings → Billing, or bring your own AI key, to turn them on.",
            } }),
        }))
    }

    /// POST a translated request to the plan's Responses API, refreshing the
    /// token and asking once more on a 401.
    async fn send_to_plan(
        &self,
        http: &reqwest::Client,
        request: &Value,
        plan: &crate::api::chatgpt_plan::Plan,
    ) -> Result<std::result::Result<reqwest::Response, ApiResponse>> {
        use crate::api::chatgpt_plan::{self, TokenError};
        let refused = |failure: chatgpt_plan::Failure| Ok(Err(ApiResponse { status: failure.status, body: failure.body() }));
        let url = format!("{}/v1/responses", self.chatgpt.api);
        let mut rejected: Option<String> = None;
        loop {
            let token = match chatgpt_plan::access_token(&self.pool, &self.http, &self.chatgpt, rejected.as_deref()).await {
                Ok(token) => token,
                Err(TokenError::Plan(failure)) => return refused(failure),
                Err(TokenError::Internal(why)) => return Err(anyhow!(why)),
            };
            let resp = http
                .post(&url)
                .bearer_auth(&token)
                .header("Accept", "text/event-stream")
                .json(request)
                .send()
                .await
                .map_err(|e| anyhow!("ChatGPT request failed: {e}"))?;
            let status = resp.status().as_u16();
            if (200..300).contains(&status) {
                return Ok(Ok(resp));
            }
            if status == 401 && rejected.is_none() {
                rejected = Some(token);
                continue;
            }
            let text = resp.text().await.unwrap_or_default();
            if status == 401 {
                // Refused again with a token renewed for this call: the
                // sign-in itself has ended.
                if let Err(e) = chatgpt_plan::end_sign_in(&self.pool, &plan.id, "rejected_after_refresh").await {
                    tracing::warn!(error = %e, "could not mark the ChatGPT sign-in ended");
                }
            }
            return refused(chatgpt_plan::Failure::from_http(status, &text));
        }
    }

    /// The plan path for non-streaming calls: the plan streams every answer,
    /// so the stream is read whole and collapsed into one chat completion.
    async fn post_chatgpt_plan(
        &self,
        path: &str,
        body: &Value,
        plan: &crate::api::chatgpt_plan::Plan,
        model: &str,
    ) -> Result<ApiResponse> {
        let request = crate::api::chatgpt_plan::responses::to_responses_request(body, model);
        let resp = match self.send_to_plan(&self.completion_http, &request, plan).await? {
            Ok(resp) => {
                let text = resp.text().await.map_err(|e| anyhow!("ChatGPT reply: {e}"))?;
                let collapsed = crate::api::chatgpt_plan::responses::collapse(&text, model);
                ApiResponse { status: collapsed.status, body: collapsed.body }
            }
            Err(refused) => refused,
        };
        // Tokens, the plan's model, and a cost of 0 meaning unknown: the
        // plan reports none, and this call spent nothing from the wallet.
        let slot = self.slot_asked(path, body).await;
        self.record_ai_usage(path, &json!({ "model": model }), &resp, crate::api::ai_calls::Route::ChatgptPlan, slot)
            .await;
        Ok(resp)
    }

    /// The plan path for streaming calls. The caller reads chat-completion
    /// chunks as it does from every other route.
    async fn stream_chatgpt_plan(
        &self,
        body: &Value,
        plan: &crate::api::chatgpt_plan::Plan,
        model: &str,
    ) -> Result<StreamOutcome> {
        let request = crate::api::chatgpt_plan::responses::to_responses_request(body, model);
        Ok(match self.send_to_plan(&self.stream_http, &request, plan).await? {
            Ok(resp) => StreamOutcome::Stream(translated_stream(resp, model)),
            Err(refused) => StreamOutcome::Error { status: refused.status, body: refused.body.to_string() },
        })
    }

    /// Best-effort: record one `app_ai_calls` row for a successful `/v1/ai/*`
    /// response that carries a `usage` block. Never fails the request.
    async fn record_ai_usage(
        &self,
        path: &str,
        req_body: &Value,
        resp: &ApiResponse,
        route: crate::api::ai_calls::Route,
        slot: Option<virtues_registry::models::ModelSlot>,
    ) {
        if !is_ai_path(path) || !resp.is_success() {
            return;
        }
        let Some(usage) = resp.body.get("usage") else { return };
        let as_i64 = |k: &str| usage.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
        // The images route reports its cost under `providerMetadata`, as a
        // string, instead of in `usage`.
        let cost_micros = usage
            .get("cost")
            .and_then(|c| c.as_f64())
            .or_else(|| {
                resp.body
                    .pointer("/providerMetadata/gateway/cost")
                    .and_then(|c| c.as_f64().or_else(|| c.as_str().and_then(|s| s.parse().ok())))
            })
            .map(|c| (c * 1_000_000.0).round() as i64)
            .unwrap_or(0);
        let reasoning = usage
            .get("completion_tokens_details")
            .and_then(|d| d.get("reasoning_tokens"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let feature = self
            .feature
            .clone()
            .unwrap_or_else(|| self.purpose.as_str().to_string());
        let call = crate::api::ai_calls::AiCall {
            feature,
            model: req_body
                .get("model")
                .and_then(|m| m.as_str())
                .unwrap_or_default()
                .to_string(),
            prompt_tokens: as_i64("prompt_tokens"),
            completion_tokens: as_i64("completion_tokens"),
            reasoning_tokens: reasoning,
            cost_micros,
            route,
            slot,
            chat_id: None,
            // absent-ok: only a skill subprocess has a run; the server has none.
            skill_run_id: skill_run_id(),
        };
        if let Err(e) = crate::api::ai_calls::record_ai_call(&self.pool, &call).await {
            tracing::warn!(error = %e, "failed to record ai_call (post_json)");
        }
    }

    /// GET a virtues-api route (api_key attached). Same recovery as `post_json`.
    pub async fn get_json(&self, path: &str) -> Result<ApiResponse> {
        let bearer = self.ensure_bearer().await?;
        let resp = self.send_get(path, &bearer).await?;
        self.handle_402_and_retry_get(path, resp).await
    }

    /// GET a virtues-api route that must work before linking (the model
    /// catalog). Attaches the api_key when the box has one, sends bare
    /// otherwise — `get_json` refuses outright when unlinked, which is
    /// exactly right for billable routes and wrong for public ones. No 402
    /// recovery: public routes never charge.
    pub async fn get_json_public(&self, path: &str) -> Result<ApiResponse> {
        let mut req = self
            .http
            .get(format!("{}{}", self.api_url.trim_end_matches('/'), path))
            .header("X-Virtues-Purpose", self.purpose.as_str());
        if let Ok(bearer) = self.ensure_bearer().await {
            req = req.header("Authorization", format!("Bearer {}", bearer));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| anyhow!("virtues-api request failed: {e}"))?;
        let status = resp.status().as_u16();
        let body = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
        Ok(ApiResponse { status, body })
    }

    async fn handle_402_and_retry_post(
        &self,
        path: &str,
        body: &Value,
        resp: ApiResponse,
    ) -> Result<ApiResponse> {
        if resp.status != 402 {
            return Ok(resp);
        }
        let code = resp.body["error"]["code"].as_str().unwrap_or("");
        match code {
            "insufficient_budget" | "wallet_empty" => {
                self.auto_topup_and_retry_post(path, body).await
            }
            // wallet_expired (sub lapsed), call_too_expensive,
            // unknown_key (re-link) — not recoverable from the box; surface.
            _ => Ok(resp),
        }
    }

    async fn handle_402_and_retry_get(
        &self,
        path: &str,
        resp: ApiResponse,
    ) -> Result<ApiResponse> {
        if resp.status != 402 {
            return Ok(resp);
        }
        let code = resp.body["error"]["code"].as_str().unwrap_or("");
        match code {
            "insufficient_budget" | "wallet_empty" => {
                self.auto_topup_and_retry_get(path).await
            }
            _ => Ok(resp),
        }
    }

    /// Trigger auto-top-up via atlas, then retry the failed POST. On a
    /// non-`Funded` outcome (card declined, monthly cap reached, etc) we
    /// return a synthetic 402 response with the same shape virtues-api
    /// would have returned, so the iOS app gets a unified error contract.
    ///
    /// **Circuit breaker:** if auto-top-up is disabled by the user OR has
    /// failed 3 times in the last 24h (counter persisted on
    /// `app_user_profile`), we skip the call entirely and bubble the
    /// original 402. The user must intervene (top up manually, fix card,
    /// or switch to BYO key).
    async fn auto_topup_and_retry_post(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<ApiResponse> {
        if !self.may_top_up() {
            return Ok(synthesize_background_paused());
        }
        if !auto_topup_allowed(&self.pool).await {
            return Ok(synthesize_topup_disabled());
        }
        match renew::auto_topup(&self.pool, &self.http, &self.atlas_url).await? {
            renew::AutoTopupOutcome::Funded { amount_micros } => {
                let _ = record_topup_success(&self.pool).await;
                tracing::info!(amount_micros, "auto-top-up funded; retrying request");
                let bearer = self.ensure_bearer().await?;
                self.send(path, body, &bearer).await
            }
            other => {
                let _ = record_topup_failure(&self.pool).await;
                Ok(synthesize_topup_failure(other))
            }
        }
    }

    async fn auto_topup_and_retry_get(&self, path: &str) -> Result<ApiResponse> {
        if !self.may_top_up() {
            return Ok(synthesize_background_paused());
        }
        if !auto_topup_allowed(&self.pool).await {
            return Ok(synthesize_topup_disabled());
        }
        match renew::auto_topup(&self.pool, &self.http, &self.atlas_url).await? {
            renew::AutoTopupOutcome::Funded { amount_micros } => {
                let _ = record_topup_success(&self.pool).await;
                tracing::info!(amount_micros, "auto-top-up funded; retrying GET");
                let bearer = self.ensure_bearer().await?;
                self.send_get(path, &bearer).await
            }
            other => {
                let _ = record_topup_failure(&self.pool).await;
                Ok(synthesize_topup_failure(other))
            }
        }
    }

    /// Open a streaming POST to a virtues-api route. Auto-top-up can only
    /// happen *before* the body starts flowing (mid-stream recovery is
    /// impossible), so on a `wallet_empty` 402 at connect time we top up and
    /// retry once. On success the response body is returned untouched for the
    /// caller to stream; non-recoverable 402s (card_declined, wallet_expired, …)
    /// come back as `StreamOutcome::Error` with the drained body.
    pub async fn stream(&self, path: &str, body: &Value) -> Result<StreamOutcome> {
        self.stream_affine(path, body, None).await
    }

    /// [`Self::stream`], naming the conversation the call belongs to.
    ///
    /// Providers keep a prompt's cache on the server that computed it. xAI
    /// says requests without a routing key are spread across servers and
    /// miss often. That fits a real chat on 2026-09-24 that read 43% of its
    /// prompt from cache, and a new chat's first call that read 128 tokens of
    /// a 15k system prompt. The key rides as `X-Virtues-Session`. virtues-api
    /// hashes it with the account before forwarding it to the gateway as
    /// `x-session-affinity`, so the raw chat id never leaves. A proxy that
    /// predates this ignores the header, and the call works as before.
    ///
    /// Not sent on the BYO path: the header means something only to our
    /// proxy, and a BYO endpoint is not our proxy.
    pub async fn stream_affine(
        &self,
        path: &str,
        body: &Value,
        session_affinity: Option<&str>,
    ) -> Result<StreamOutcome> {
        // The plan and BYO forks, the streaming twins of the ones in
        // `post_json`. Gated on the same `diverts_to_byo` predicate so the
        // two cannot drift.
        if diverts_to_byo(path) {
            match self.plan_route(body).await? {
                PlanRoute::Plan { plan, model } => return self.stream_chatgpt_plan(body, &plan, &model).await,
                PlanRoute::Refuse(resp) => {
                    return Ok(StreamOutcome::Error { status: resp.status, body: resp.body.to_string() })
                }
                PlanRoute::Elsewhere => {}
            }
            if let Some(byo) = byo_or_refuse(&self.pool).await? {
                return self.stream_direct_upstream(body, &byo).await;
            }
        }

        let bearer = self.ensure_bearer().await?;
        let resp = self.send_stream(path, body, &bearer, session_affinity).await?;

        if resp.status().as_u16() == 402 {
            let err_body = resp.text().await.unwrap_or_default();
            if err_body.contains("insufficient_budget") || err_body.contains("wallet_empty") {
                // The same gate the two non-streaming paths take, for the same
                // reason. `renew::auto_topup` does no local checking — it POSTs
                // to atlas, which charges the card — so a path that reaches it
                // without asking charges someone who switched auto top-up OFF.
                // This is the STREAMING path, which is every chat turn, so the
                // setting held everywhere except where it mattered. Recording
                // the outcome is half the gate: the 3-failure breaker arms off
                // `record_topup_failure` and the velocity guard off
                // `record_topup_success`, and neither ever saw a chat top-up,
                // so a declined card was retried on every message forever.
                if !self.may_top_up() {
                    let synth = synthesize_background_paused();
                    return Ok(StreamOutcome::Error {
                        status: synth.status,
                        body: synth.body.to_string(),
                    });
                }
                if !auto_topup_allowed(&self.pool).await {
                    let synth = synthesize_topup_disabled();
                    return Ok(StreamOutcome::Error {
                        status: synth.status,
                        body: synth.body.to_string(),
                    });
                }
                match renew::auto_topup(&self.pool, &self.http, &self.atlas_url).await? {
                    renew::AutoTopupOutcome::Funded { amount_micros } => {
                        let _ = record_topup_success(&self.pool).await;
                        tracing::info!(amount_micros, "auto-top-up funded; retrying stream");
                        let bearer = self.ensure_bearer().await?;
                        let retry = self.send_stream(path, body, &bearer, session_affinity).await?;
                        return Ok(Self::classify_stream(retry).await);
                    }
                    other => {
                        let _ = record_topup_failure(&self.pool).await;
                        let synth = synthesize_topup_failure(other);
                        return Ok(StreamOutcome::Error {
                            status: synth.status,
                            body: synth.body.to_string(),
                        });
                    }
                }
            }
            return Ok(StreamOutcome::Error { status: 402, body: err_body });
        }
        Ok(Self::classify_stream(resp).await)
    }

    async fn classify_stream(resp: reqwest::Response) -> StreamOutcome {
        let status = resp.status().as_u16();
        if (200..300).contains(&status) {
            StreamOutcome::Stream(resp)
        } else {
            let body = resp.text().await.unwrap_or_default();
            StreamOutcome::Error { status, body }
        }
    }

    async fn send_stream(
        &self,
        path: &str,
        body: &Value,
        bearer: &str,
        session_affinity: Option<&str>,
    ) -> Result<reqwest::Response> {
        let mut request = self
            .stream_http
            .post(format!("{}{}", self.api_url.trim_end_matches('/'), path))
            .header("Authorization", format!("Bearer {}", bearer))
            .header("X-Virtues-Purpose", self.purpose.as_str())
            .header("Content-Type", "application/json");
        // A value reqwest cannot put in a header fails the whole send, and the
        // key only ever buys a cache hit, so anything unusual is left off.
        if let Some(session) = session_affinity
            .filter(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic()))
        {
            request = request.header("X-Virtues-Session", session);
        }
        request
            .json(body)
            .send()
            .await
            .map_err(|e| anyhow!("virtues-api stream request failed: {e}"))
    }

    /// BYO path: POST the chat body to the user's configured upstream
    /// endpoint with their API key. v1 supports OpenAI-compatible APIs
    /// (OpenAI, xAI, OpenRouter, LiteLLM, custom proxies). For
    /// Anthropic-native or Google-native body shapes the user points BYO
    /// at a translation proxy (LiteLLM / OpenRouter) — keeps the per-
    /// provider request-shape mess out of our codebase.
    ///
    /// Model selection follows [`apply_byo_model`]. Same no-fallback rule as
    /// [`Self::post_direct_upstream`]: a failure here surfaces as the
    /// provider's own error, never as a quiet wallet charge.
    async fn stream_direct_upstream(
        &self,
        body: &Value,
        byo: &crate::api::settings_byo::ByoCredential,
    ) -> Result<StreamOutcome> {
        let body = apply_byo_model(body, byo)?;
        let resp = self
            .stream_http
            .post(&byo.endpoint_url)
            .header("Authorization", format!("Bearer {}", byo.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            // `without_url`: an endpoint may carry its key in the query string.
            .map_err(|e| anyhow!("BYO upstream request failed: {}", e.without_url()))?;
        Ok(Self::classify_stream(resp).await)
    }

    /// Return the device api_key to authenticate with (`virtues_api::box_key`,
    /// which honors the dev override). No renewal: the key is stable; the
    /// wallet behind it is credited server-side.
    async fn ensure_bearer(&self) -> Result<String> {
        super::box_key(&self.pool)
            .await?
            .ok_or_else(|| anyhow!("no virtues_api key — link a subscription first"))
    }

    async fn send(&self, path: &str, body: &Value, bearer: &str) -> Result<ApiResponse> {
        // AI completions block until the model finishes generating; everything
        // else answers in request time. See `completion_http` on the struct.
        let http = if is_ai_path(path) { &self.completion_http } else { &self.http };
        let resp = http
            .post(format!("{}{}", self.api_url.trim_end_matches('/'), path))
            .header("Authorization", format!("Bearer {}", bearer))
            .header("X-Virtues-Purpose", self.purpose.as_str())
            .json(body)
            .send()
            .await
            .map_err(|e| anyhow!("virtues-api request failed: {e}"))?;
        let status = resp.status().as_u16();
        let body = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
        Ok(ApiResponse { status, body })
    }

    async fn send_get(&self, path: &str, bearer: &str) -> Result<ApiResponse> {
        let resp = self
            .http
            .get(format!("{}{}", self.api_url.trim_end_matches('/'), path))
            .header("Authorization", format!("Bearer {}", bearer))
            .header("X-Virtues-Purpose", self.purpose.as_str())
            .send()
            .await
            .map_err(|e| anyhow!("virtues-api request failed: {e}"))?;
        let status = resp.status().as_u16();
        let body = resp.json::<Value>().await.unwrap_or_else(|_| json!({}));
        Ok(ApiResponse { status, body })
    }
}

/// A plan's Responses stream, read through the translator, as a response
/// whose body is chat-completion SSE. An upstream read error ends the body
/// with that error, which the reader reports as a dropped connection.
fn translated_stream(upstream: reqwest::Response, model: &str) -> reqwest::Response {
    use futures::StreamExt;
    let model = model.to_string();
    let body = async_stream::stream! {
        let mut bytes = upstream.bytes_stream();
        let mut translator = crate::api::chatgpt_plan::responses::StreamTranslator::new(&model);
        while let Some(chunk) = bytes.next().await {
            match chunk {
                Ok(chunk) => {
                    let out = translator.feed(&chunk);
                    if !out.is_empty() {
                        yield Ok::<Vec<u8>, std::io::Error>(out);
                    }
                    if translator.is_done() {
                        return;
                    }
                }
                Err(e) => {
                    yield Err(std::io::Error::other(e.to_string()));
                    return;
                }
            }
        }
        let tail = translator.finish();
        if !tail.is_empty() {
            yield Ok(tail);
        }
    };
    let response = axum::http::Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .body(reqwest::Body::wrap_stream(body))
        .expect("a status and one static header always build");
    reqwest::Response::from(response)
}

#[cfg(test)]
mod byo_fork_tests {
    use super::*;

    #[test]
    fn only_chat_completions_fork_to_byo() {
        assert!(diverts_to_byo("/v1/ai/chat/completions"));
        // A BYO call is recorded only if its route is also a metered one.
        assert!(is_ai_path("/v1/ai/chat/completions"));
        // Web search is metered inference in the gateway's own protocol. An
        // owner's chat endpoint cannot answer it.
        assert!(is_ai_path("/v1/ai/search"));
        assert!(!diverts_to_byo("/v1/ai/search"), "web search must not divert to BYO");
        // Fixed-cost vendor proxies are per-user bills a provider key cannot
        // pay; they must keep going through the wallet.
        for path in ["/v1/places/autocomplete", "/v1/unsplash/search", "/v1/usage"] {
            assert!(!is_ai_path(path), "{path} is not a metered inference route");
            assert!(!diverts_to_byo(path), "{path} must not divert to BYO");
        }
    }

    /// A local server that answers any request with its own name, the path it
    /// was asked for and the bearer it was sent.
    async fn answering_as(name: &'static str) -> String {
        use axum::http::{HeaderMap, Uri};
        let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap| async move {
            let bearer = headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            axum::Json(json!({
                "served_by": name,
                "path": uri.path(),
                "bearer": bearer,
                "choices": [{ "message": { "content": "ok" } }],
            }))
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    /// Runs the fork itself against two local servers, one standing in for
    /// the owner's endpoint and one for virtues-api.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn web_search_stays_on_the_subscription_when_a_byo_key_is_set(pool: PgPool) {
        crate::credentials::ensure_test_key();
        let owner = answering_as("owner").await;
        let ours = answering_as("virtues-api").await;

        let sealed = crate::crypto::TokenEncryptor::from_env()
            .unwrap()
            .encrypt(r#"{"api_key":"sk-example"}"#)
            .unwrap();
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext, metadata) \
             VALUES ('cred_byo', $1, 'BYO example', 'active', $2, $3)",
        )
        .bind(crate::api::settings_byo::BYO_SOURCE_ID)
        .bind(&sealed)
        .bind(json!({ "endpoint_url": format!("{owner}/v1/chat/completions") }))
        .execute(&pool)
        .await
        .unwrap();
        renew::store_api_key(&pool, "vk-example").await.unwrap();

        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let client = BearerClient {
            http: http.clone(),
            completion_http: http.clone(),
            stream_http: http,
            pool,
            api_url: ours,
            atlas_url: String::new(),
            purpose: Purpose::User,
            feature: None,
            slot: None,
            chatgpt: crate::api::chatgpt_plan::Endpoints::openai(),
        };

        let chat = client
            .post_json("/v1/ai/chat/completions", &json!({ "model": "m", "messages": [] }))
            .await
            .unwrap();
        assert_eq!(chat.body["served_by"], "owner");
        assert_eq!(chat.body["bearer"], "Bearer sk-example");

        let search = client.post_json("/v1/ai/search", &json!({ "model": "m" })).await.unwrap();
        assert_eq!(search.body["served_by"], "virtues-api", "the search went to the owner's endpoint");
        assert_eq!(search.body["path"], "/v1/ai/search");
        assert_ne!(search.body["bearer"], "Bearer sk-example", "the owner's key went to virtues-api");
    }

    /// A saved key that can't be read refuses the call. Falling through to
    /// the wallet would send the owner's chat to virtues-api.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_unreadable_byo_key_refuses_and_never_reaches_the_wallet(pool: PgPool) {
        crate::credentials::ensure_test_key();
        let ours = answering_as("virtues-api").await;
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext, metadata) \
             VALUES ('cred_byo', $1, 'BYO example', 'active', 'not a sealed key', $2)",
        )
        .bind(crate::api::settings_byo::BYO_SOURCE_ID)
        .bind(json!({ "endpoint_url": "http://127.0.0.1:9/v1/chat/completions" }))
        .execute(&pool)
        .await
        .unwrap();
        renew::store_api_key(&pool, "vk-example").await.unwrap();

        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let client = BearerClient {
            http: http.clone(),
            completion_http: http.clone(),
            stream_http: http,
            pool,
            api_url: ours,
            atlas_url: String::new(),
            purpose: Purpose::User,
            feature: None,
            slot: None,
            chatgpt: crate::api::chatgpt_plan::Endpoints::openai(),
        };

        let Err(err) = client.post_json("/v1/ai/chat/completions", &json!({ "model": "m", "messages": [] })).await
        else {
            panic!("the call went somewhere");
        };
        assert_eq!(err.to_string(), BYO_UNREADABLE);
        let err = client
            .stream("/v1/ai/chat/completions", &json!({ "model": "m", "messages": [], "stream": true }))
            .await
            .err()
            .expect("the stream went somewhere");
        assert_eq!(err.to_string(), BYO_UNREADABLE);
    }

    fn completion(status: u16, body: Value) -> ApiResponse {
        ApiResponse { status, body }
    }

    #[test]
    fn a_reasoning_only_completion_reads_as_empty() {
        // The shape measured on the box: content present but blank, every
        // output token spent on reasoning.
        assert!(is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {"content": ""}}],
                   "usage": {"completion_tokens": 1009, "reasoning_tokens": 1009}}),
        )));
        // Whitespace-only is the same nothing.
        assert!(is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {"content": "  \n "}}]}),
        )));
        // No content key at all.
        assert!(is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {}}]}),
        )));
        // No choices to speak of.
        assert!(is_empty_completion(&completion(200, json!({"choices": []}))));
    }

    #[test]
    fn real_answers_and_real_errors_are_not_retried_as_empty() {
        assert!(!is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {"content": "the day began early"}}]}),
        )));
        // A non-2xx keeps its own error handling — retrying it here would
        // resend a call the caller is about to be told failed.
        assert!(!is_empty_completion(&completion(
            429,
            json!({"choices": [{"message": {"content": ""}}]}),
        )));
        // Non-chat AI responses have no `choices`; never judged empty.
        assert!(!is_empty_completion(&completion(
            200,
            json!({"data": [{"embedding": [0.1, 0.2]}]}),
        )));
    }

    #[test]
    fn an_answer_that_is_not_text_is_not_empty() {
        // An image model's answer: blank content, the picture in images[].
        // This was resent (and billed again) as "empty" on 2026-09-14.
        assert!(!is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {
                "content": "",
                "images": [{"image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}]
            }}]}),
        )));
        // A tool call with no prose around it.
        assert!(!is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {
                "content": null,
                "tool_calls": [{"id": "c1", "type": "function",
                                "function": {"name": "f", "arguments": "{}"}}]
            }}]}),
        )));
        // Multimodal content parts.
        assert!(!is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {
                "content": [{"type": "text", "text": "hi"}]
            }}]}),
        )));
        // But empty arrays are still nothing.
        assert!(is_empty_completion(&completion(
            200,
            json!({"choices": [{"message": {"content": "", "images": [], "tool_calls": []}}]}),
        )));
    }

    fn byo(default_model: Option<&str>) -> crate::api::settings_byo::ByoCredential {
        byo_with(default_model, &[])
    }

    fn byo_with(
        default_model: Option<&str>,
        models: &[(&str, &str)],
    ) -> crate::api::settings_byo::ByoCredential {
        crate::api::settings_byo::ByoCredential {
            provider: "openrouter.ai".into(),
            api_key: "k".into(),
            endpoint_url: "https://openrouter.ai/api/v1/chat/completions".into(),
            models: models
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            default_model: default_model.map(String::from),
            context_window: None,
        }
    }

    fn model_of(v: &Value) -> &str {
        v["model"].as_str().unwrap_or_default()
    }

    /// The box's prompt-cache breakpoint must not reach someone else's server:
    /// it gains them nothing and a strict parser may refuse the shape outright.
    #[test]
    fn the_cache_breakpoint_does_not_leave_for_a_byo_endpoint() {
        let body = json!({
            "model": "anthropic/claude-sonnet-5",
            "messages": [{
                "role": "system",
                "content": [{
                    "type": "text",
                    "text": "You are a careful assistant.",
                    "cache_control": { "type": "ephemeral" }
                }]
            }]
        });
        let out = apply_byo_model(&body, &byo(Some("x-ai/grok-4.5"))).unwrap();
        let content = &out["messages"][0]["content"];
        assert_eq!(
            content.as_str(),
            Some("You are a careful assistant."),
            "an all-text content array collapses back to a plain string"
        );
        assert!(
            !out.to_string().contains("cache_control"),
            "no cache_control key survives the trip to a BYO endpoint"
        );
    }

    /// The other half of that rule: an attachment is ALSO an array, and that
    /// array is the standard shape a BYO endpoint expects. Flattening it would
    /// destroy the image.
    #[test]
    fn an_attachment_keeps_its_array_shape() {
        let body = json!({
            "model": "anthropic/claude-sonnet-5",
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": "what is this?" },
                    { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
                ]
            }]
        });
        let out = apply_byo_model(&body, &byo(Some("x-ai/grok-4.5"))).unwrap();
        let content = &out["messages"][0]["content"];
        assert!(content.is_array(), "a multimodal message stays an array");
        assert_eq!(content.as_array().unwrap().len(), 2, "the image survives");
    }

    /// The whole point: our address in, theirs out. Verified against real
    /// OpenRouter spellings — it calls our `xai/…` chat model `x-ai/…`.
    #[test]
    fn our_address_is_swapped_for_theirs() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let ours = default_model_for_slot(ModelSlot::Standard);
        let body = json!({"model": ours, "messages": []});
        let out = apply_byo_model(&body, &byo_with(None, &[("standard", "x-ai/grok-4.5")])).unwrap();
        assert_eq!(model_of(&out), "x-ai/grok-4.5");
    }

    /// No entry for Standard means the route is assumed to use our id for it,
    /// which is true for Vercel.
    #[test]
    fn an_unmapped_slot_passes_through_untouched() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let ours = default_model_for_slot(ModelSlot::Standard);
        let body = json!({"model": ours, "messages": []});
        let out = apply_byo_model(&body, &byo_with(None, &[("omni", "google/gemini-3.5-flash")])).unwrap();
        assert_eq!(model_of(&out), ours);
    }

    /// With no map at all, every slot keeps our id: the endpoint uses them.
    #[test]
    fn an_empty_map_passes_every_slot_through() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        for slot in ModelSlot::all() {
            let ours = default_model_for_slot(slot);
            let body = json!({"model": ours, "messages": []});
            let out = apply_byo_model(&body, &byo_with(None, &[])).unwrap();
            assert_eq!(model_of(&out), ours, "slot {}", slot.as_str());
        }
    }

    /// Setup asks for one model and saves it as Standard. Lite and Deep calls
    /// (day pages, suggestions, the setup pass) used to send our ids to a
    /// provider's own API, which refused every one with a 400.
    #[test]
    fn text_slots_use_the_chat_model_when_only_it_is_named() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let mine = byo_with(None, &[("standard", "gpt-example")]);
        for slot in [ModelSlot::Lite, ModelSlot::Standard, ModelSlot::Deep] {
            let body = json!({"model": default_model_for_slot(slot), "messages": []});
            assert_eq!(model_of(&apply_byo_model(&body, &mine).unwrap()), "gpt-example", "slot {}", slot.as_str());
        }
        // A slot named on its own keeps its own model.
        let both = byo_with(None, &[("standard", "gpt-example"), ("lite", "gpt-example-mini")]);
        let body = json!({"model": default_model_for_slot(ModelSlot::Lite), "messages": []});
        assert_eq!(model_of(&apply_byo_model(&body, &both).unwrap()), "gpt-example-mini");
    }

    /// Audio and pictures need a model that takes audio or draws, so a chat
    /// model is not substituted. The call is refused with the row to fill.
    #[test]
    fn audio_and_pictures_are_refused_without_a_model_of_their_own() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let mine = byo_with(None, &[("standard", "gpt-example")]);
        for (slot, row) in [(ModelSlot::Omni, "under Audio"), (ModelSlot::Image, "under Pictures")] {
            let body = json!({"model": default_model_for_slot(slot), "messages": []});
            let err = apply_byo_model(&body, &mine).unwrap_err().to_string();
            assert!(err.contains(row) && err.contains("nothing was sent"), "{err}");
        }
    }

    /// A model the user pinned from the picker is not a slot default, so there
    /// is no role to look up. Their choice stands.
    #[test]
    fn a_hand_picked_model_is_never_rewritten() {
        let body = json!({"model": "some/exotic-model", "messages": []});
        let out = apply_byo_model(&body, &byo_with(None, &[("standard", "x-ai/grok-4.5")])).unwrap();
        assert_eq!(model_of(&out), "some/exotic-model");
    }

    /// Nothing in the mapping knows which slot is which. Omni is re-addressed
    /// by exactly the same path as Standard — the "which model suits audio"
    /// judgment lives in the UI, not here.
    #[test]
    fn every_slot_maps_by_the_same_rule_including_omni() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        for (slot, theirs) in [
            (ModelSlot::Omni, "google/gemini-3.5-flash"),
            (ModelSlot::Image, "google/gemini-3-pro-image"),
            (ModelSlot::Lite, "z-ai/glm-4.7"),
            (ModelSlot::Deep, "anthropic/claude-opus-5.5"),
        ] {
            let ours = default_model_for_slot(slot);
            let body = json!({"model": ours, "messages": []});
            let out = apply_byo_model(&body, &byo_with(None, &[(slot.as_str(), theirs)])).unwrap();
            assert_eq!(model_of(&out), theirs, "slot {} did not re-address", slot.as_str());
        }
    }

    /// The legacy `default_model` never clobbers a pinned model, because it
    /// cannot know which role that model was filling. Only the slot map may
    /// re-address a pinned body.
    #[test]
    fn the_legacy_default_model_never_clobbers_a_pinned_one() {
        let body = json!({"model": "google/gemini-3-flash", "messages": []});
        let out = apply_byo_model(&body, &byo(Some("x-ai/grok-4.5"))).unwrap();
        assert_eq!(out["model"], "google/gemini-3-flash");
    }

    #[test]
    fn the_default_model_fills_an_unpinned_body() {
        let body = json!({"messages": []});
        let out = apply_byo_model(&body, &byo(Some("x-ai/grok-4.5"))).unwrap();
        assert_eq!(out["model"], "x-ai/grok-4.5");
    }

    #[test]
    fn no_default_model_leaves_the_body_alone() {
        let body = json!({"messages": []});
        let out = apply_byo_model(&body, &byo(None)).unwrap();
        assert!(out.get("model").is_none());
    }

    /// The OpenRouter shape observed on 2026-08-05: HTTP 200, an `error`
    /// object, no `choices`. It must not read as success.
    #[test]
    fn an_error_body_at_200_becomes_a_502() {
        let resp = normalize_upstream_error(ApiResponse {
            status: 200,
            body: json!({"error": {"message": "Failed to load image from data:audio/wav;base64,…"}}),
        });
        assert_eq!(resp.status, 502);
        assert!(!resp.is_success());
        assert!(resp.body["message"].as_str().unwrap().contains("Failed to load image"));
    }

    #[test]
    fn a_real_completion_is_untouched() {
        let body = json!({"choices": [{"message": {"content": "hi"}}], "usage": {"cost": 0.01}});
        let resp = normalize_upstream_error(ApiResponse { status: 200, body: body.clone() });
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, body);
    }

    /// Some upstreams return both a completion and a non-fatal `error`. A
    /// present `choices` means we got what we asked for; don't discard it.
    #[test]
    fn choices_win_over_a_stray_error_field() {
        let resp = normalize_upstream_error(ApiResponse {
            status: 200,
            body: json!({"choices": [{"message": {"content": "hi"}}], "error": {"message": "warn"}}),
        });
        assert_eq!(resp.status, 200);
    }

    /// A genuine 4xx already carries the provider's message; normalizing would
    /// only bury it.
    #[test]
    fn real_error_statuses_pass_through_verbatim() {
        let body = json!({"error": {"message": "xai/grok-4.5 is not a valid model ID", "code": 400}});
        let resp = normalize_upstream_error(ApiResponse { status: 400, body: body.clone() });
        assert_eq!(resp.status, 400);
        assert_eq!(resp.body, body);
    }
}

#[cfg(test)]
mod payment_refusal_tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn every_402_reads_as_a_payment_refusal() {
        for code in ["wallet_empty", "monthly_cap_reached", "card_declined", "call_too_expensive", "something_new"] {
            let msg = payment_required_message(&json!({"error": {"code": code}}), "day_article");
            assert!(is_payment_refusal(&Error::ExternalApi(msg.clone())), "{msg}");
        }
        let unknown = payment_required_message(&json!({}), "day_article");
        assert!(is_payment_refusal(&Error::ExternalApi(unknown)));
    }

    #[test]
    fn a_paused_background_call_reads_as_a_payment_refusal_and_says_so() {
        let msg = payment_required_message(&json!({"error": {"code": "background_paused"}}), "day_article");
        assert!(is_payment_refusal(&Error::ExternalApi(msg.clone())), "{msg}");
        assert!(msg.contains("never charges your card"), "{msg}");
        assert!(msg.ends_with("[background_paused]"), "{msg}");
    }

    /// A background call that meets an empty wallet is refused with
    /// `background_paused`, and the account service, which charges the
    /// card, is never asked. A call the person makes is still let through
    /// to the top-up path.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn background_work_never_starts_a_top_up(pool: PgPool) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        crate::credentials::ensure_test_key();
        let wallet = axum::Router::new().fallback(|| async {
            (axum::http::StatusCode::PAYMENT_REQUIRED, axum::Json(json!({"error": {"code": "wallet_empty"}})))
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, wallet).await.unwrap() });

        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        let atlas = axum::Router::new().fallback(move || {
            let counter = counter.clone();
            async move {
                counter.fetch_add(1, Ordering::SeqCst);
                (axum::http::StatusCode::SERVICE_UNAVAILABLE, "no")
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let atlas_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, atlas).await.unwrap() });

        renew::store_api_key(&pool, "vk-example").await.unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let client = |purpose| BearerClient {
            http: http.clone(),
            completion_http: http.clone(),
            stream_http: http.clone(),
            pool: pool.clone(),
            api_url: api_url.clone(),
            atlas_url: atlas_url.clone(),
            purpose,
            feature: None,
            slot: None,
            chatgpt: crate::api::chatgpt_plan::Endpoints::openai(),
        };

        let body = json!({ "model": "m", "messages": [] });
        let resp = client(Purpose::System).post_json("/v1/ai/chat/completions", &body).await.unwrap();
        assert_eq!(resp.status, 402);
        assert_eq!(resp.body["error"]["code"], "background_paused");
        match client(Purpose::System).stream("/v1/ai/chat/completions", &body).await.unwrap() {
            StreamOutcome::Error { status, body } => {
                assert_eq!(status, 402);
                assert!(body.contains("background_paused"), "{body}");
            }
            _ => panic!("the background stream was not refused"),
        }
        assert_eq!(asked.load(Ordering::SeqCst), 0, "background work asked the account service for a top-up");

        // The person's own call goes on to the top-up path.
        let _ = client(Purpose::User).post_json("/v1/ai/chat/completions", &body).await;
        assert!(asked.load(Ordering::SeqCst) > 0, "a call the person made never reached the top-up path");
    }

    #[test]
    fn other_failures_are_not_payment_refusals() {
        for msg in [
            "Rate limited. Please try again later.",
            "virtues-api error 500: [1,2]",
            "virtues-api error 503: [\"down\"]",
            "empty completion from some-model (day_article)",
            "day_article: some-model ran out of room before it finished (finish_reason=length, 12 chars arrived)",
        ] {
            assert!(!is_payment_refusal(&Error::ExternalApi(msg.to_string())), "{msg}");
        }
        assert!(!is_payment_refusal(&Error::Network("[wallet_empty]".to_string())));
    }
}

#[cfg(test)]
mod skill_model_tests {
    use super::*;

    async fn skill(pool: &PgPool, id: &str, config: Value) {
        sqlx::query("INSERT INTO app_skills (id, name, owner, config) VALUES ($1, $1, 'system', $2)")
            .bind(id)
            .bind(config)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_skill_runs (id, skill_id, trigger) VALUES ($1, $2, 'cron')")
            .bind(format!("run_{id}"))
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    fn code(r: &Option<ApiResponse>) -> Option<&str> {
        r.as_ref().and_then(|r| r.body["error"]["code"].as_str())
    }

    /// A program whose skill lists no `models:` is refused; one that lists
    /// them may call; a run past its per-run limit is refused; a run with no
    /// skill is refused.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_programs_model_call_needs_models_and_room_under_its_limit(pool: PgPool) {
        let body = json!({ "model": "example/model" });
        skill(&pool, "quiet", json!({})).await;
        assert_eq!(code(&refusal_for(&pool, "run_quiet", &body).await.unwrap()), Some(SKILL_MODEL_UNDECLARED));

        skill(&pool, "reader", json!({ "models": ["lite"], "limits": { "max_llm_cost": 0.05 } })).await;
        assert!(refusal_for(&pool, "run_reader", &body).await.unwrap().is_none());
        sqlx::query(
            "INSERT INTO app_ai_calls (id, feature, model, prompt_tokens, completion_tokens, reasoning_tokens, cost_micros, route, skill_run_id) \
             VALUES ('call_1', 'test', 'example/model', 1, 1, 0, 50000, 'wallet', 'run_reader')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(code(&refusal_for(&pool, "run_reader", &body).await.unwrap()), Some(SKILL_RUN_LIMIT));

        assert_eq!(code(&refusal_for(&pool, "run_nobody", &body).await.unwrap()), Some(SKILL_MODEL_UNDECLARED));
    }
}
