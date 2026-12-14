//! `POST /api/settings/byo-key` + `DELETE /api/settings/byo-key`.
//!
//! BYO ("bring your own") provider key is the user's escape hatch from the
//! Virtues wallet: with one set, every chat completion leaves by their
//! endpoint and virtues-api is out of the inference path. Web search stays on
//! the subscription, because their endpoint cannot answer it.
//!
//! **This module is storage; the routing lives in one place —
//! `virtues_api/client.rs`.** Both `stream()` and `post_json()` call
//! `load_byo_credential` below and divert, gated on the same `diverts_to_byo`
//! predicate, so all seven AI callers are covered without opting in:
//! `agent/stream.rs`, `api/compaction.rs`, `api/day_summary.rs`,
//! `api/image_gen.rs`, `api/entity_article_gen.rs`,
//! `api/narrative_draft.rs`, `api/chats.rs`, plus the
//! `transcription_resolution` skill.
//!
//! Until 2026-08-05 only `stream()` honored the key and the other seven
//! quietly billed the wallet while the UI said "BYO active" — a claim false by
//! omission, which is the harder kind to notice. Two lessons worth keeping:
//!
//! - **Do not conclude from grepping `BYO_SOURCE_ID` that nothing reads the
//!   key.** The routing goes through `load_byo_credential` and never mentions
//!   the constant. The consumers that only *report* a key is present are
//!   `status_json.rs`, `box_status.rs`, `billing_state.rs`, `credentials.rs`.
//! - **The audit undercounted the leak at four paths; it was seven.** Keying
//!   the fork on the route rather than adding an opt-in `post_ai()` method is
//!   what caught the other three, and is why a new AI caller cannot regress
//!   this.
//!
//! **A BYO credential is a URL and a key.** There is no provider taxonomy:
//! `provider` never drove behavior, and as of 2026-08-05 it is a deprecated
//! input kept only so an un-updated client still saves. We speak exactly one
//! contract — OpenAI-style `/chat/completions` with a Bearer token — which is
//! what OpenAI, xAI, Groq, DeepSeek, Together and Mistral serve natively,
//! what Anthropic and Google serve on their compat endpoints, what every
//! gateway is, and what Ollama, LM Studio, vLLM and llama.cpp serve locally.
//! Bedrock alone is out, because SigV4 is not a bearer token; it is reached
//! through a gateway that fronts it.
//!
//! Request bodies name *our* gateway's ids, which another endpoint may spell
//! differently or not carry. The credential's slot map re-addresses them
//! (`apply_byo_model` in `virtues_api/client.rs` holds the rules). One gap
//! remains: audio rides as an `image_url` data-URI, which is a Vercel quirk
//! that OpenRouter will reject; a per-route audio encoder fixes it
//! (`agents/plan/byo-ai-plan.md` phase 3).
//!
//! The key is stored as a `credentials` row with `key = "__byo_ai_key__"`,
//! encrypted at rest via the same `TokenEncryptor` that protects every other
//! secret. It never lives in the chat request body or in the URL.
//!
//! Saving and clearing the key both need the app's owner proof
//! (`api::owner_proof`). Whoever sets this key receives every message the
//! assistant sends out, so a process on the owner's Mac must not be able to
//! point it elsewhere through the app's loopback port. The app signs the proof
//! natively, so the owner sees no extra step, during setup or after.

use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;

use crate::api::owner_proof::OwnerProven;
use crate::middleware::auth::AuthUser;

/// BYO credential's `source_id`. Stable string so the agent + the
/// settings handlers agree on the row to look up.
pub const BYO_SOURCE_ID: &str = "__byo_ai_key__";

/// The save body. Released apps also send a `sudo_request_id`, which serde
/// ignores as an unknown field; keep it that way (no `deny_unknown_fields`).
#[derive(Debug, Deserialize)]
pub struct SaveRequest {
    /// The endpoint to POST to. **This is the field that matters** — any URL
    /// speaking OpenAI-style `/chat/completions` with a Bearer token.
    #[serde(default)]
    pub endpoint_url: Option<String>,
    /// Raw API key as the user copied it from their provider's dashboard.
    pub api_key: String,
    /// **Deprecated.** A provider slug used to look up a hardcoded URL. Kept
    /// only so a client that has not moved to `endpoint_url` keeps working;
    /// see [`legacy_preset_endpoint`] for why the table is going away.
    #[serde(default)]
    pub provider: Option<String>,
    /// What the user's endpoint calls each of our slots: `{"standard":
    /// "x-ai/grok-4.5", "omni": "google/gemini-3.5-flash", …}`. Keys are slot
    /// names, the legacy `chat` included (see [`normalize_slot_keys`]); every
    /// one is optional.
    ///
    /// This is the field that makes a non-Vercel route work. See
    /// [`ByoCredential::models`].
    #[serde(default)]
    pub models: Option<std::collections::BTreeMap<String, String>>,
    /// **Deprecated by `models`.** One id for every slot, applied only when a
    /// request body named no model — which no caller does, so it never fired.
    #[serde(default)]
    pub default_model: Option<String>,
    /// The endpoint's context window in tokens, when the owner knows it is
    /// small (a local model). Blank means "look it up by model id, assume
    /// when unknown" — see `chat_usage::turn_context_window`.
    #[serde(default)]
    pub context_window: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ByoStatus {
    pub configured: bool,
    pub provider: Option<String>,
    pub models: std::collections::BTreeMap<String, String>,
    pub default_model: Option<String>,
    pub endpoint_url: Option<String>,
    pub context_window: Option<i64>,
    pub created_at: Option<String>,
}

/// `GET /api/settings/byo-key` — status read, no proof needed. Returns the
/// provider + model + endpoint metadata so the UI can render "BYO active
/// (Anthropic)" or "Using Virtues subscription"; never returns the key
/// itself.
pub async fn status_handler(State(pool): State<PgPool>, _user: AuthUser) -> impl IntoResponse {
    let row: Option<(serde_json::Value, chrono::DateTime<chrono::Utc>)> = match sqlx::query_as(
        "SELECT metadata, created_at FROM credentials \
         WHERE kind = 'source' AND key = $1 AND status = 'active' \
         LIMIT 1",
    )
    .bind(BYO_SOURCE_ID)
    .fetch_optional(&pool)
    .await
    {
        Ok(row) => row,
        // A failed read is not "no key". Answering `configured: false` here
        // would tell the owner their calls use the subscription while they
        // may still be going to their own endpoint.
        Err(e) => {
            tracing::warn!("BYO key status: read failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "status_read_failed" })),
            )
                .into_response();
        }
    };

    match row {
        Some((metadata, created_at)) => {
            let provider = metadata.get("provider").and_then(|v| v.as_str()).map(String::from);
            let models = read_models(&metadata);
            let default_model = metadata
                .get("default_model")
                .and_then(|v| v.as_str())
                .map(String::from);
            let endpoint_url = metadata
                .get("endpoint_url")
                .and_then(|v| v.as_str())
                .map(String::from);
            (
                StatusCode::OK,
                Json(ByoStatus {
                    configured: true,
                    provider,
                    models,
                    default_model,
                    endpoint_url,
                    context_window: read_context_window(&metadata),
                    created_at: Some(created_at.to_rfc3339()),
                }),
            )
                .into_response()
        }
        None => (
            StatusCode::OK,
            Json(ByoStatus {
                configured: false,
                provider: None,
                models: Default::default(),
                default_model: None,
                endpoint_url: None,
                context_window: None,
                created_at: None,
            }),
        )
            .into_response(),
    }
}

/// `POST /api/settings/byo-key` — save a BYO provider key. Needs the app's
/// owner proof.
pub async fn save_handler(
    State(pool): State<PgPool>,
    OwnerProven(user): OwnerProven,
    Json(req): Json<SaveRequest>,
) -> impl IntoResponse {
    let endpoint_url = match resolve_endpoint(req.endpoint_url.as_deref(), req.provider.as_deref())
    {
        Ok(url) => url,
        Err(msg) => {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response()
        }
    };
    // A window outside this range is a typo, not a model: "32k" parsed as 32
    // would compact on every turn, and 10^10 never. Bounded here, where the
    // number is stored, whatever the client checked.
    if let Some(w) = req.context_window {
        if !(1_000..=10_000_000).contains(&w) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "context_window must be between 1,000 and 10,000,000 tokens" })),
            )
                .into_response();
        }
    }
    if req.api_key.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "api_key required" })),
        )
            .into_response();
    }

    /* ASK THE ENDPOINT BEFORE BELIEVING IT.
     *
     * Until now this handler checked the URL's SHAPE and nothing else, and a
     * well-formed wrong URL — or a key with a character missing — saved
     * clean. `byo_is_active` is `EXISTS(… status = 'active')`, so the row
     * alone made getting-started's `connect_ai` read done, the room said
     * "your assistant can answer now", the composer unlocked, and every turn
     * after that failed with nothing on the surface able to say why. The
     * room's own conduct rule is "say what the server sees"; what the server saw
     * was wrong.
     *
     * `validate_endpoint` reasons that a wrong path "fails loudly on first
     * use with the provider's own 404, which is a better teacher than our
     * guess". That was true when the first use was a chat someone was
     * watching. It stopped being true when a step in a setup walk started
     * reading this row as an answer.
     *
     * It is one request to a host they just named, under the scheme rules
     * `validate_endpoint` already enforced.
     */
    let probe_model = probe_model(req.models.as_ref());
    let probe = probe_endpoint(&endpoint_url, req.api_key.trim(), &probe_model).await;
    let host = endpoint_host(&endpoint_url).unwrap_or_else(|| "that endpoint".to_string());
    if let Some(refusal) = probe_refusal(&probe, &host, &probe_model) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": refusal }))).into_response();
    }

    // Encrypt the key + assemble the credential row.
    let encryptor = match crate::crypto::TokenEncryptor::from_env() {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!("BYO key save: encryptor init failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "encryption_unavailable" })),
            )
                .into_response();
        }
    };
    let ciphertext = match encryptor.encrypt(&json!({ "api_key": req.api_key.trim() }).to_string()) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("BYO key save: encrypt failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "encrypt_failed" })),
            )
                .into_response();
        }
    };

    let credential_id = crate::ids::generate_id(
        crate::ids::AUTH_TOKEN_PREFIX,
        &[BYO_SOURCE_ID, &chrono::Utc::now().to_rfc3339()],
    );
    // `endpoint_url` is always written now, even when it came from a legacy
    // preset — so a row saved today never depends on the preset table still
    // existing tomorrow. `provider` is recorded only as the label the user
    // chose, never read back for routing.
    let mut metadata = json!({
        "endpoint_url": endpoint_url,
        "default_model": req.default_model,
    });
    if let Some(models) = req.models.as_ref().filter(|m| !m.is_empty()) {
        metadata["models"] = json!(normalize_slot_keys(models));
    }
    if let Some(w) = req.context_window.filter(|w| *w > 0) {
        metadata["context_window"] = json!(w);
    }
    if let Some(p) = req.provider.as_deref() {
        metadata["provider"] = json!(p);
    }

    // Replace any existing BYO credential in one transaction, so old and new
    // are never live at the same time. The owner expects "I pasted a new key,
    // the old one is gone", so the old row's sealed key is replaced with an
    // empty payload as it is revoked. The row itself stays as the record that
    // a key was set.
    let emptied = match crate::credentials::emptied_secrets() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("BYO key save: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "encrypt_failed" })),
            )
                .into_response();
        }
    };
    let mut tx = match pool.begin().await {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!("BYO key save: tx begin failed: {e:#}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal" })),
            )
                .into_response();
        }
    };
    if let Err(e) = revoke_active_key(&mut *tx, "replaced_by_user", &emptied).await {
        tracing::warn!("BYO key save: revoking the old key failed: {e:#}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "internal" })),
        )
            .into_response();
    }

    if let Err(e) = sqlx::query(
        "INSERT INTO credentials \
         (id, key, name, status, secrets_ciphertext, metadata) \
         VALUES ($1, $2, $3, 'active', $4, $5)",
    )
    .bind(&credential_id)
    .bind(BYO_SOURCE_ID)
    .bind(format!(
        "BYO {}",
        endpoint_host(&endpoint_url).unwrap_or_else(|| "endpoint".to_string())
    ))
    .bind(&ciphertext)
    .bind(&metadata)
    .execute(&mut *tx)
    .await
    {
        tracing::warn!("BYO key save: insert failed: {e:#}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "insert_failed" })),
        )
            .into_response();
    }

    if let Err(e) = tx.commit().await {
        tracing::warn!("BYO key save: tx commit failed: {e:#}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "internal" })),
        )
            .into_response();
    }

    // Audit log, readable at GET /api/audit/auth.
    crate::api::audit::record(
        &pool,
        Some(&user.device_id),
        "byo_key_set",
        json!({ "provider": req.provider }),
        None,
        None,
    )
    .await;

    /* A non-2xx that is not an auth rejection is REPORTED, never blocking.
     * A 404 is a wrong path or a model id this gateway spells differently —
     * both real, neither ours to judge (the whole argument in
     * `validate_endpoint`), and a rule we cannot state correctly would refuse
     * working setups. The key is saved; the sentence rides along. */
    let mut ok = json!({ "ok": true });
    if let Some(warning) = probe_warning(&probe, &host, &probe_model) {
        ok["warning"] = json!(warning);
    }
    (StatusCode::OK, Json(ok)).into_response()
}

/// Revoke the active BYO row and replace its sealed key with `emptied` (a
/// sealed `{}`) in the same statement, so a revoked row never keeps a key the
/// owner removed or replaced.
async fn revoke_active_key<'e>(
    db: impl sqlx::PgExecutor<'e>,
    reason: &str,
    emptied: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE credentials SET status = 'revoked', status_reason = $2, \
                                 secrets_ciphertext = $3, expires_at = NULL, \
                                 next_refresh_at = NULL, updated_at = now() \
         WHERE kind = 'source' AND key = $1 AND status = 'active'",
    )
    .bind(BYO_SOURCE_ID)
    .bind(reason)
    .bind(emptied)
    .execute(db)
    .await
    .map(|_| ())
}

/// `DELETE /api/settings/byo-key` — clear the BYO key. Needs the app's owner
/// proof. Released apps send a JSON body with a `sudo_request_id`; nothing
/// reads the body.
pub async fn delete_handler(
    State(pool): State<PgPool>,
    OwnerProven(user): OwnerProven,
) -> impl IntoResponse {
    let emptied = match crate::credentials::emptied_secrets() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("BYO key delete: {e}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Your server couldn't remove the key because its encryption key is missing from virtues.env. Put the key back in that file, then restart the server." })),
            )
                .into_response();
        }
    };

    // A failed write is reported. Answering ok would show "Key removed" while
    // every AI call kept going to the owner's endpoint.
    if let Err(e) = revoke_active_key(&pool, "user_deleted", &emptied).await {
        tracing::warn!("BYO key delete: revoke failed: {e:#}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "Your server couldn't remove the key. Nothing changed. Try again." })),
        )
            .into_response();
    }

    crate::api::audit::record(&pool, Some(&user.device_id), "byo_key_cleared", json!({}), None, None).await;

    (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
}

/// Is a BYO credential active right now?
///
/// For the *streaming* recorders (`api/chat.rs`, `agent/skill_runner.rs`)
/// which build their own `AiCall` rows far from the fork in `client.rs` and so
/// cannot see which way the call went. One indexed `EXISTS` and no decryption,
/// which is nothing beside the LLM call it is labelling.
///
/// Prefer plumbing the actual route through where you can — this answers "is
/// BYO on now", not "did *that* call take it", so flipping BYO mid-call could
/// mislabel one row. Harmless for a usage breakdown; never make a billing
/// decision on it.
pub async fn byo_is_active(pool: &PgPool) -> bool {
    match byo_is_active_checked(pool).await {
        Ok(active) => active,
        Err(e) => {
            // Was a bare `.unwrap_or(false)`. A failed read is not "BYO is
            // off", and saying so silently is how a broken query becomes a
            // plausible answer — `.claude/rules/query-errors.md`. Callers that
            // only LABEL a row can live with the false; the one that prices a
            // turn must not, and uses the checked form below.
            tracing::warn!(error = %e, "could not read BYO status; assuming off for labelling");
            false
        }
    }
}

/// The same question, with the failure left visible.
///
/// Anything making a decision that costs money reads THIS. `byo_is_active`
/// cannot tell "no BYO credential" apart from "the database did not answer",
/// and those two must not lead to the same row.
pub async fn byo_is_active_checked(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM credentials \
          WHERE kind = 'source' AND key = $1 AND status = 'active')",
    )
    .bind(BYO_SOURCE_ID)
    .fetch_one(pool)
    .await
}

/// How long to wait for the endpoint to say anything at all.
///
/// Generous, because a cold local llama.cpp loading a model off disk is a
/// legitimate slow answer and refusing it would be the "rejects working
/// setups" failure this module already warns about once. Short enough that a
/// black-holed address does not hang the save behind it.
const PROBE_TIMEOUT_SECS: u64 = 20;

/// What came back when we asked the endpoint whether it is there.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Probe {
    /// Something HTTP answered, with this status, and it was not a 401 or 403.
    Answered(u16),
    /// The endpoint answered 401 or 403. `said` is the provider's own error
    /// message, when its reply carried one we could read.
    ///
    /// The status alone does not say what was refused. A gateway answers 403
    /// both for a bad key and for a model the account may not use (the
    /// Vercel AI Gateway does the second for some accounts on our default
    /// model), so the message is what tells them apart.
    Refused { status: u16, said: Option<String> },
    /// Nothing answered: DNS, TLS, refused, timed out.
    Unreachable(&'static str),
    /// We never asked — our own HTTP client would not build. Reads as a pass,
    /// because a failure on our side is not evidence about their URL.
    NotRun,
}

/// One tiny completion against the URL we would really use, with the key we
/// are really about to store.
///
/// **It judges two things only: did anything answer, and was the key
/// refused.** Not the path, not the model id, not the response shape. That
/// restraint is the point — the module's own rule is that a wrong path "fails
/// loudly on first use", and a probe that ruled on paths would start
/// rejecting Azure's deployment URLs and every gateway that spells a model
/// differently. Those come back as [`Probe::Answered`] with a non-2xx and are
/// reported, not blocked.
///
/// `max_tokens: 1` so a provider that does answer is charged for a syllable.
///
/// It sends `model`, the id a chat turn would send ([`probe_model`]), so a 400
/// or 404 here is what every turn would get, and the warning says so.
async fn probe_endpoint(endpoint_url: &str, api_key: &str, model: &str) -> Probe {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(PROBE_TIMEOUT_SECS))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("BYO probe: client build failed, saving unprobed: {e:#}");
            return Probe::NotRun;
        }
    };

    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": "ping" }],
        "max_tokens": 1,
    });

    match client
        .post(endpoint_url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
    {
        Ok(resp) => match resp.status().as_u16() {
            status @ (401 | 403) => {
                // A reply we cannot read leaves `said` empty and the refusal
                // unclassified, which still blocks the save.
                let body = resp.text().await.unwrap_or_default();
                Probe::Refused { status, said: provider_message(&body, api_key) }
            }
            status => Probe::Answered(status),
        },
        // The person reads this sentence, so it says what to go and look at,
        // never `reqwest::Error`'s chain of middle names.
        Err(e) if e.is_timeout() => Probe::Unreachable("it didn't answer in time"),
        Err(e) if e.is_connect() => Probe::Unreachable("nothing is listening there"),
        Err(e) => {
            // `without_url`: an endpoint may carry its key in the query string
            // (`?key=` for Google, `api-key=` on some Azure setups), and the
            // URL would put it in the log.
            tracing::warn!("BYO probe: request failed: {:#}", e.without_url());
            Probe::Unreachable("the address didn't resolve, or the connection failed")
        }
    }
}

/// The provider's own error message out of a refusal's body, short enough to
/// show in a sentence. OpenAI-style gateways send `{"error": {"message"}}`;
/// some send `{"error": "..."}` or `{"message": "..."}`; anything else is
/// taken as plain text. The key is cut out in case a provider echoes it.
fn provider_message(body: &str, api_key: &str) -> Option<String> {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let text = parsed
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("error").filter(|e| e.is_string()))
                .or_else(|| v.get("message"))
                .or_else(|| v.get("detail"))
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| if parsed.is_some() { String::new() } else { body.to_string() });
    let key = api_key.trim();
    let text = if key.len() >= 8 { text.replace(key, "[key]") } else { text };
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    const MAX_CHARS: usize = 200;
    Some(if line.chars().count() > MAX_CHARS {
        format!("{}…", line.chars().take(MAX_CHARS).collect::<String>())
    } else {
        line
    })
}

/// What a 401 or 403 refused, read from the provider's message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    Key,
    Model,
    /// No message, or one that names neither.
    Unclear,
}

/// A message that talks about the model and not the key is a refused model.
/// One that talks about the key, a token or authorization is a refused key.
/// The model is checked first only when the key is not also named, because
/// "invalid API key for model access" is a key problem.
fn refused_what(said: Option<&str>, model: &str) -> Refused {
    let Some(said) = said else { return Refused::Unclear };
    let s = said.to_lowercase();
    let names_key = ["key", "token", "credential", "unauthori", "authenticat"]
        .iter()
        .any(|w| s.contains(w));
    let names_model = s.contains("model") || (!model.is_empty() && s.contains(&model.to_lowercase()));
    match (names_key, names_model) {
        (false, true) => Refused::Model,
        (true, _) => Refused::Key,
        (false, false) => Refused::Unclear,
    }
}

/// The model a chat turn would send this endpoint: what the owner calls the
/// Standard slot, or our own id when they named none (their endpoint is then
/// taken to use our ids).
fn probe_model(models: Option<&std::collections::BTreeMap<String, String>>) -> String {
    use virtues_registry::models::ModelSlot;
    models
        .map(normalize_slot_keys)
        .and_then(|m| m.get(ModelSlot::Standard.as_str()).map(|v| v.trim().to_string()))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| crate::api::model_catalog::model_for_slot(ModelSlot::Standard))
}

/// What the save says when the endpoint answered the test call with an error
/// that does not block it. `None` for a success or no answer to judge.
fn probe_warning(probe: &Probe, host: &str, model: &str) -> Option<String> {
    match *probe {
        Probe::Answered(status) if !(200..300).contains(&status) => Some(format!(
            "Your server saved the key, but {host} answered a test call for the model {model} with error {status}. If replies fail, check the address and the model names."
        )),
        _ => None,
    }
}

/// The whole blocking rule, in one place: **nothing answered**, or **the key
/// was refused**. Everything else is reported and saved.
///
/// Kept as its own function because the temptation to add a case here is the
/// hazard. A 404 is a wrong path OR a model id this gateway spells
/// differently OR an Azure deployment name — indistinguishable from outside,
/// and `validate_endpoint` already argues at length that a rule we cannot
/// state correctly refuses working setups to no benefit. Adding `404` to this
/// list would break Azure and every gateway with its own model names.
///
/// A 401 or 403 blocks whatever it refused, but the sentence says which: a
/// refused model told as a refused key sends people to make new keys that
/// can never work. The web app's setup step matches these sentences
/// (`StepAi.svelte`, `byoError`), so change both together.
fn probe_refusal(probe: &Probe, host: &str, model: &str) -> Option<String> {
    match probe {
        Probe::Unreachable(why) => {
            Some(format!("Your server couldn't reach {host}: {why}. Nothing was saved."))
        }
        Probe::Refused { status, said } => {
            let they_said = said
                .as_deref()
                .map(|s| format!(" {host} said: {s}"))
                .unwrap_or_default();
            Some(match refused_what(said.as_deref(), model) {
                Refused::Key => format!(
                    "{host} answered, but wouldn't take that key. Nothing was saved.{they_said}"
                ),
                Refused::Model => format!(
                    "{host} refused the model {model} for this key. Enter a model your account can use, then try again. Nothing was saved.{they_said}"
                ),
                Refused::Unclear => format!(
                    "{host} refused a test call for the model {model} with error {status}. Either the key or the model isn't allowed for this account. Nothing was saved.{they_said}"
                ),
            })
        }
        Probe::Answered(_) | Probe::NotRun => None,
    }
}

/// Settle on the URL to POST to: the user's, or a legacy preset.
///
/// The user's `endpoint_url` always wins. `provider` is consulted only when no
/// URL was sent, which happens for clients that predate this change.
fn resolve_endpoint(
    endpoint_url: Option<&str>,
    provider: Option<&str>,
) -> Result<String, &'static str> {
    if let Some(url) = endpoint_url.map(str::trim).filter(|u| !u.is_empty()) {
        validate_endpoint(url)?;
        return Ok(url.to_string());
    }
    match provider.map(str::trim).map(legacy_preset_endpoint) {
        Some(Some(url)) => Ok(url.to_string()),
        _ => Err("endpoint_url required"),
    }
}

/// Is this a URL we can actually POST to?
///
/// Deliberately shallow. We check the scheme and that a host exists, and stop
/// — not the path, because gateway layouts vary too much to predict (Azure
/// OpenAI buries a deployment name and an `api-version` query param in
/// theirs), and a rule we cannot state correctly would reject working setups
/// to no benefit. A wrong path fails loudly on first use with the provider's
/// own 404, which is a better teacher than our guess.
///
/// `http` is allowed **only for loopback**, so that Ollama, LM Studio, vLLM
/// and llama.cpp — none of which serve TLS by default — work without making
/// plaintext keys over a network the easy path.
fn validate_endpoint(url: &str) -> Result<(), &'static str> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or("endpoint_url must be an absolute http(s) URL")?;
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let hostname = host.rsplit_once(':').map_or(host, |(h, _)| h);
    if hostname.is_empty() {
        return Err("endpoint_url has no host");
    }
    match scheme {
        "https" => Ok(()),
        "http" if is_loopback(hostname) => Ok(()),
        "http" => Err("Your server can only reach that address over https. Change it to start with https://, or use http only for a model on this server."),
        _ => Err("Enter the full address of your model, starting with https://."),
    }
}

fn is_loopback(hostname: &str) -> bool {
    matches!(hostname, "localhost" | "127.0.0.1" | "::1" | "[::1]")
        || hostname.ends_with(".localhost")
}

/// The host of an endpoint, for labelling. `None` if it cannot be parsed.
fn endpoint_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_string())
}

/// **Deprecated: resolves old rows and old clients only. Do not add to it.**
///
/// This table was a false taxonomy. `provider` never drove any behavior —
/// nothing in the routing path branches on it, because there is nothing to
/// branch on: one contract, always Bearer. All it ever did was pick a URL,
/// and a hardcoded URL rots. Two of the four entries were wrong for months in
/// a user-facing dropdown: `anthropic` pointed at `/v1/messages`, which wants
/// different headers, a top-level `system`, and returns `content[].text`; and
/// `google` at a bare `/v1beta`, which is not a callable path at all. Both
/// were fixed to the vendors' OpenAI-compat URLs before this function was
/// demoted — the demotion is the actual fix, because it removes the class.
///
/// The user brings a URL. Example URLs belong in help text, where going stale
/// makes a doc wrong instead of a shipped option broken.
fn legacy_preset_endpoint(provider: &str) -> Option<&'static str> {
    match provider {
        "openai" => Some("https://api.openai.com/v1/chat/completions"),
        "anthropic" => Some("https://api.anthropic.com/v1/chat/completions"),
        "xai" => Some("https://api.x.ai/v1/chat/completions"),
        "google" => Some("https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"),
        // `custom` never had a preset; it always carried its own URL.
        _ => None,
    }
}

// ─── Direct-upstream resolution ────────────────────────────────────────────

/// What the agent module gets back from `load_byo_credential` — the
/// decrypted key + the routing metadata. Returned only when an active BYO
/// credential exists; otherwise `None` and the agent uses the wallet path.
#[derive(Debug)]
pub struct ByoCredential {
    pub provider: String,
    pub api_key: String,
    pub endpoint_url: String,
    /// Slot name → the model id **on the user's endpoint**.
    ///
    /// A model id is an address on one gateway, not a portable name. Ours are
    /// Vercel's (`spacexai/grok-4.5`, `google/gemini-3-flash`); OpenRouter
    /// spells the first `x-ai/grok-4.5` and does not carry the second at all. So the
    /// address has to belong to the route, and the slot keeps only the role.
    ///
    /// Empty is fine and means "your endpoint uses the same ids we do", which
    /// is true for Vercel and for a LiteLLM aliased to match.
    pub models: std::collections::BTreeMap<String, String>,
    /// Legacy single-model field. Superseded by `models`; still honored for a
    /// body that names no model, which is no caller today.
    pub default_model: Option<String>,
    /// The endpoint's context window in tokens, if the owner set one. The
    /// compaction threshold is measured against it (`turn_context_window`).
    pub context_window: Option<i64>,
}

/// Read the slot→model map out of credential metadata, ignoring malformed
/// entries rather than failing the call: a bad map should cost the user a
/// wrong-model error they can read, not a dead box.
fn read_context_window(metadata: &serde_json::Value) -> Option<i64> {
    metadata
        .get("context_window")
        .and_then(|v| v.as_i64())
        .filter(|w| *w > 0)
}

fn read_models(metadata: &serde_json::Value) -> std::collections::BTreeMap<String, String> {
    let raw: std::collections::BTreeMap<String, String> = metadata
        .get("models")
        .and_then(|v| v.as_object())
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .filter(|(_, v)| !v.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();
    normalize_slot_keys(&raw)
}

/// Spell every slot key the current way. Credentials saved before the
/// 2026-10-05 rename say `chat` for the Standard slot, and an older client
/// still sends it; every lookup is by `ModelSlot::as_str`, so the map is
/// rewritten once at each edge rather than every reader trying both. A key
/// already spelled the current way wins over its legacy twin. Keys that are
/// not a slot pass through untouched.
fn normalize_slot_keys(
    models: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, String> {
    use virtues_registry::models::ModelSlot;
    let mut out = std::collections::BTreeMap::new();
    for (k, v) in models {
        let key = ModelSlot::from_name(k).map(|s| s.as_str().to_string()).unwrap_or_else(|| k.clone());
        let is_current = ModelSlot::all().iter().any(|s| s.as_str() == k);
        if is_current || !out.contains_key(&key) {
            out.insert(key, v.clone());
        }
    }
    out
}

/// Look up the active BYO credential, decrypt the key, and return the
/// upstream-routing tuple the agent needs. None when the user is on the
/// wallet path.
pub async fn load_byo_credential(pool: &PgPool) -> Result<Option<ByoCredential>, crate::Error> {
    let row: Option<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT secrets_ciphertext, metadata FROM credentials \
         WHERE kind = 'source' AND key = $1 AND status = 'active' \
         LIMIT 1",
    )
    .bind(BYO_SOURCE_ID)
    .fetch_optional(pool)
    .await
    .map_err(|e| crate::Error::Database(format!("BYO lookup: {e}")))?;
    let Some((ciphertext, metadata)) = row else {
        return Ok(None);
    };

    let encryptor = crate::crypto::TokenEncryptor::from_env()
        .map_err(|e| crate::Error::Other(format!("BYO encryptor init: {e}")))?;
    let decrypted = encryptor
        .decrypt(&ciphertext)
        .map_err(|e| crate::Error::Other(format!("BYO decrypt: {e}")))?;
    let parsed: serde_json::Value = serde_json::from_str(&decrypted)
        .map_err(|e| crate::Error::Other(format!("BYO json: {e}")))?;
    let api_key = parsed["api_key"]
        .as_str()
        .ok_or_else(|| crate::Error::Other("BYO credential missing api_key".to_string()))?
        .to_string();
    let stored_provider = metadata.get("provider").and_then(|v| v.as_str());
    // Rows saved from now on always carry `endpoint_url`. Older ones may have
    // only a provider slug, so the legacy table resolves those — which is why
    // dropping the concept needs no migration.
    let endpoint_url = match metadata.get("endpoint_url").and_then(|v| v.as_str()) {
        Some(url) => url.to_string(),
        None => stored_provider
            .and_then(legacy_preset_endpoint)
            .ok_or_else(|| {
                crate::Error::Other(
                    "BYO credential has neither endpoint_url nor a known provider".to_string(),
                )
            })?
            .to_string(),
    };
    // Label only. Nothing downstream branches on it — see `resolve_endpoint`.
    let provider = stored_provider
        .map(String::from)
        .or_else(|| endpoint_host(&endpoint_url))
        .unwrap_or_else(|| "custom".to_string());
    let default_model = metadata
        .get("default_model")
        .and_then(|v| v.as_str())
        .map(String::from);

    Ok(Some(ByoCredential {
        provider,
        api_key,
        endpoint_url,
        models: read_models(&metadata),
        default_model,
        context_window: read_context_window(&metadata),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::ensure_test_key;

    /// A credential saved before the Standard/Deep rename keys its chat model
    /// as `chat`. Every lookup is by the current name, so an unnormalized map
    /// would silently send our gateway's address to the person's endpoint.
    #[test]
    fn a_stored_chat_key_reads_as_standard() {
        let stored = json!({ "models": { "chat": "their/chat", "omni": "their/omni" } });
        let models = read_models(&stored);
        assert_eq!(models.get("standard").map(String::as_str), Some("their/chat"));
        assert_eq!(models.get("omni").map(String::as_str), Some("their/omni"));
        assert!(!models.contains_key("chat"));

        let both = json!({ "models": { "chat": "old", "standard": "new" } });
        assert_eq!(read_models(&both).get("standard").map(String::as_str), Some("new"));
    }

    /// THE REGRESSION THIS GUARDS. The save used to check the URL's shape and
    /// nothing else, so a wrong endpoint or a mistyped key stored clean and
    /// getting-started's `connect_ai` read done over a route that could not
    /// answer. The probe fixes that — and the way to break it again is to
    /// "improve" it by refusing more statuses.
    #[test]
    fn only_silence_and_a_refused_key_block_the_save() {
        let refuse = |p: Probe| probe_refusal(&p, "gw.example", "m");
        let refused = |status| Probe::Refused { status, said: None };
        assert!(refuse(Probe::Unreachable("nothing is listening there")).is_some());
        assert!(refuse(refused(401)).is_some());
        assert!(refuse(refused(403)).is_some());

        // A wrong path, a model name this gateway spells differently, an
        // Azure deployment — all 404, all indistinguishable from here, none
        // of them ours to refuse.
        assert!(refuse(Probe::Answered(404)).is_none());
        assert!(refuse(Probe::Answered(400)).is_none());
        // Their rate limit is not our verdict on their key.
        assert!(refuse(Probe::Answered(429)).is_none());
        assert!(refuse(Probe::Answered(500)).is_none());
        assert!(refuse(Probe::Answered(200)).is_none());
        // Our own HTTP client failing to build says nothing about their URL.
        assert!(refuse(Probe::NotRun).is_none());
    }

    /// The test call sends the model a chat turn would send, so a 400 from a
    /// provider that does not know our ids is reported, not hidden behind a
    /// request that named no model at all.
    #[test]
    fn the_probe_asks_for_the_model_a_turn_would_send() {
        use std::collections::BTreeMap;
        use virtues_registry::models::ModelSlot;
        let theirs: BTreeMap<String, String> = [("chat".to_string(), "gpt-example".to_string())].into();
        assert_eq!(probe_model(Some(&theirs)), "gpt-example", "the legacy `chat` key is Standard");
        let ours = crate::api::model_catalog::model_for_slot(ModelSlot::Standard);
        assert_eq!(probe_model(None), ours);
        let blank: BTreeMap<String, String> = [("standard".to_string(), "  ".to_string())].into();
        assert_eq!(probe_model(Some(&blank)), ours);

        let warning = probe_warning(&Probe::Answered(400), "api.example.com", "gpt-example").unwrap();
        assert!(warning.contains("api.example.com") && warning.contains("gpt-example") && warning.contains("400"));
        assert!(!warning.contains('—'), "UI strings use no em dashes");
        assert!(probe_warning(&Probe::Answered(200), "api.example.com", "gpt-example").is_none());
        assert!(probe_warning(&Probe::NotRun, "api.example.com", "gpt-example").is_none());
    }

    /// A failed probe's log line carries no URL, so a key in the query string
    /// stays out of the log.
    #[tokio::test]
    async fn a_failed_probe_logs_no_url() {
        let err = reqwest::Client::new()
            .post("http://127.0.0.1:1/v1/chat/completions?key=sk-example")
            .send()
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("sk-example"), "reqwest's own message names the URL");
        assert!(!format!("{:#}", err.without_url()).contains("sk-example"));
    }

    /// The person reads the refusal, so it names the host and says the key
    /// was not stored — the two things they need to act.
    #[test]
    fn a_refusal_names_the_host_and_says_nothing_was_saved() {
        let msg = probe_refusal(&Probe::Refused { status: 401, said: None }, "api.openai.com", "m").unwrap();
        assert!(msg.contains("api.openai.com"));
        assert!(msg.contains("Nothing was saved"));
    }

    /// A 403 that names the model is a refused model, and the sentence says
    /// so and names it. Telling it as a refused key sends people to make new
    /// keys that can never work.
    #[test]
    fn a_refused_model_is_not_told_as_a_refused_key() {
        let probe = Probe::Refused {
            status: 403,
            said: provider_message(
                r#"{"error":{"message":"The model example/model-x is not available for this account.","type":"forbidden"}}"#,
                "sk-test-0000",
            ),
        };
        let msg = probe_refusal(&probe, "gw.example", "example/model-x").unwrap();
        assert!(msg.contains("refused the model example/model-x"), "{msg}");
        assert!(!msg.contains("wouldn't take that key"), "{msg}");
        assert!(msg.contains("gw.example said: The model example/model-x is not available"), "{msg}");
        assert!(!msg.contains('—'), "UI strings use no em dashes");

        let key = Probe::Refused { status: 401, said: provider_message(r#"{"error":"Invalid API key"}"#, "sk-x") };
        assert!(probe_refusal(&key, "gw.example", "m").unwrap().contains("wouldn't take that key"));
        // Names both: the key is the problem.
        assert_eq!(refused_what(Some("Invalid API key for model access"), "m"), Refused::Key);
        // Names the model id only.
        assert_eq!(refused_what(Some("example/model-x is restricted"), "example/model-x"), Refused::Model);
        assert_eq!(refused_what(Some("Forbidden"), "m"), Refused::Unclear);

        let unclear = Probe::Refused { status: 403, said: None };
        let msg = probe_refusal(&unclear, "gw.example", "m").unwrap();
        assert!(msg.contains("Either the key or the model"), "{msg}");
    }

    /// The two 403 shapes the Vercel AI Gateway documents or is reported to
    /// send. Its model allowlist puts the message in a string `error` and
    /// runs past the 200-character cut, so the model has to be named early.
    /// Its free-credit restriction names neither a key nor a model, and must
    /// not be told as a refused key.
    #[test]
    fn vercel_refusals_are_told_apart() {
        let allowlist = provider_message(
            r#"{"error":"Your team has restricted access to this model. Team owners can edit AI Gateway Settings (https://vercel.com/d?to=%2F%5Bteam%5D%2F%7E%2Fai-gateway%2Fsettings&title=AI+Gateway+Settings) to enable this model in Model Allowlist. Model: example/model-name","type":"no_providers_available","statusCode":403}"#,
            "vck_test_0000",
        );
        assert_eq!(refused_what(allowlist.as_deref(), "example/model-name"), Refused::Model);

        let credits = provider_message(
            r#"{"error":{"message":"Free credits temporarily have restricted access. Paid credits continue to have unrestricted access.","type":"no_providers_available","param":{"statusCode":403,"name":"RestrictedModelsError"}}}"#,
            "vck_test_0000",
        );
        assert_eq!(refused_what(credits.as_deref(), "example/model-name"), Refused::Unclear);
    }

    /// The provider's message rides into a sentence a person reads, so it is
    /// one short line and never carries the key back.
    #[test]
    fn the_provider_message_is_short_and_keyless() {
        let echoed = provider_message(r#"{"message":"bad key sk-test-0000-abcd"}"#, "sk-test-0000-abcd").unwrap();
        assert_eq!(echoed, "bad key [key]");
        assert_eq!(provider_message("  Forbidden\n ", "k").as_deref(), Some("Forbidden"));
        assert_eq!(provider_message("{}", "k"), None);
        assert_eq!(provider_message("", "k"), None);
        assert!(provider_message(&"x ".repeat(500), "k").unwrap().chars().count() <= 201);
    }

    /// The legacy table resolves old rows and old clients; it must still be
    /// callable and must still speak the one contract. `anthropic` pointed at
    /// `/v1/messages` and `google` at a bare `/v1beta` for months in a
    /// user-facing dropdown, because nothing asserted this.
    #[test]
    fn legacy_presets_still_speak_the_one_contract() {
        for provider in ["openai", "anthropic", "xai", "google"] {
            let url = legacy_preset_endpoint(provider).expect("legacy preset missing");
            assert!(url.starts_with("https://"), "`{provider}` is not https: {url}");
            assert!(
                url.ends_with("/chat/completions"),
                "`{provider}` is not an OpenAI-style chat/completions URL: {url}"
            );
        }
        assert!(legacy_preset_endpoint("custom").is_none());
        assert!(legacy_preset_endpoint("bedrock").is_none());
    }

    /// The user's URL always wins; the slug is consulted only in its absence.
    #[test]
    fn the_users_endpoint_beats_the_legacy_slug() {
        let mine = "https://gateway.example/v1/chat/completions";
        assert_eq!(resolve_endpoint(Some(mine), Some("openai")).unwrap(), mine);
        assert_eq!(
            resolve_endpoint(None, Some("openai")).unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(resolve_endpoint(Some("   "), Some("xai")).unwrap(), "https://api.x.ai/v1/chat/completions");
    }

    /// Neither a URL nor a resolvable slug is a rejection, never a default.
    /// Silently posting a user's key at an endpoint they did not name would be
    /// worse than failing.
    #[test]
    fn nothing_usable_is_an_error_not_a_fallback() {
        assert!(resolve_endpoint(None, None).is_err());
        assert!(resolve_endpoint(None, Some("bedrock")).is_err());
        assert!(resolve_endpoint(Some(""), Some("")).is_err());
    }

    /// https anywhere; http only for loopback, so a local Ollama or LM Studio
    /// works without making plaintext keys over a network the easy path.
    #[test]
    fn http_is_loopback_only() {
        assert!(validate_endpoint("https://api.openai.com/v1/chat/completions").is_ok());
        assert!(validate_endpoint("http://localhost:11434/v1/chat/completions").is_ok());
        assert!(validate_endpoint("http://127.0.0.1:1234/v1/chat/completions").is_ok());
        assert!(validate_endpoint("http://[::1]:8080/v1/chat/completions").is_ok());
        assert!(validate_endpoint("http://gateway.example/v1/chat/completions").is_err());
        assert!(validate_endpoint("ftp://gateway.example/v1").is_err());
        assert!(validate_endpoint("api.openai.com/v1/chat/completions").is_err());
        assert!(validate_endpoint("https:///v1/chat/completions").is_err());
    }

    /// Paths are deliberately unchecked — Azure OpenAI buries a deployment
    /// name and an `api-version` query param in its own, and a rule we cannot
    /// state correctly would reject working setups to no benefit.
    #[test]
    fn unusual_paths_are_accepted() {
        assert!(validate_endpoint(
            "https://res.openai.azure.com/openai/deployments/gpt4/chat/completions?api-version=2024-02-01"
        )
        .is_ok());
        assert!(validate_endpoint("https://gw.example/").is_ok());
    }

    #[test]
    fn host_is_extracted_for_labelling() {
        assert_eq!(
            endpoint_host("https://openrouter.ai/api/v1/chat/completions").as_deref(),
            Some("openrouter.ai")
        );
        assert_eq!(
            endpoint_host("http://localhost:11434/v1/chat/completions").as_deref(),
            Some("localhost:11434")
        );
        assert_eq!(endpoint_host("not-a-url").as_deref(), None);
    }

    /// Removing or replacing the key revokes the row and wipes the sealed key
    /// in one statement. The revoked row stays.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_removed_key_is_wiped(pool: PgPool) {
        ensure_test_key();
        let enc = crate::crypto::TokenEncryptor::from_env().unwrap();
        let sealed = enc.encrypt(r#"{"api_key":"sk-example"}"#).unwrap();
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext, metadata) \
             VALUES ('cred_byo', $1, 'BYO gw.example', 'active', $2, $3)",
        )
        .bind(BYO_SOURCE_ID)
        .bind(&sealed)
        .bind(json!({ "endpoint_url": "https://gw.example/v1/chat/completions" }))
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            load_byo_credential(&pool).await.unwrap().map(|c| c.api_key).as_deref(),
            Some("sk-example")
        );

        let emptied = crate::credentials::emptied_secrets().unwrap();
        revoke_active_key(&pool, "user_deleted", &emptied).await.unwrap();

        let (status, reason, ciphertext): (String, Option<String>, String) = sqlx::query_as(
            "SELECT status, status_reason, secrets_ciphertext FROM credentials WHERE id = 'cred_byo'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((status.as_str(), reason.as_deref()), ("revoked", Some("user_deleted")));
        assert_eq!(enc.decrypt(&ciphertext).unwrap(), "{}", "the removed key is gone");
        assert!(!byo_is_active_checked(&pool).await.unwrap());
        assert!(load_byo_credential(&pool).await.unwrap().is_none());

        // Removing again, with no active key, is not an error.
        revoke_active_key(&pool, "user_deleted", &emptied).await.unwrap();

        let (had_key,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM credentials WHERE kind = 'source' AND key = $1)")
                .bind(BYO_SOURCE_ID)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(had_key, "the revoked row stays");
    }
}
