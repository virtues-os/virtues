//! Use your ChatGPT plan: the second kind of bring-your-own credential.
//!
//! A person who pays for ChatGPT signs in with OpenAI, and while they are
//! signed in every text job (chat, day pages, thread suggestions, the rest of
//! the Lite, Standard and Deep slots) is answered by their plan's models and
//! counts against their plan's limits. Image generation and audio cannot use a
//! plan (OpenAI lists both as unsupported on this route), so they take the
//! owner's own key if one is set, else the subscription, and are refused with
//! a sentence saying why when there is neither.
//!
//! The pieces:
//!
//! - [`oauth`]: the sign-in. Dynamic client registration, PKCE and the
//!   loopback callback the app relays.
//! - [`responses`]: the translation between the door's chat/completions shape
//!   and the Responses API, the only route a plan answers.
//! - This file: the credential row, the one refresher, the models the plan
//!   offers and which slot uses which, which calls the plan serves, and the
//!   five routes under `/api/ai/chatgpt`.
//!
//! **Storage.** One `credentials` row, `kind = 'source'` and
//! `key = '__chatgpt_plan__'`, like the BYO key: the tokens and the access
//! token's expiry sealed in `secrets_ciphertext`, and the registration
//! (issued client id, email, plan, models, the slot map) in `metadata`. The
//! row's own `expires_at` and `next_refresh_at` stay empty: Attention reads
//! `expires_at` as a sign-in about to end, and the credential-refresh applet
//! sweeps `next_refresh_at`, and an access token that lasts an hour and
//! renews itself here is neither. Signing out revokes the row and empties its
//! payload, and the revoked row keeps the client id, so the next sign-in
//! reuses the client instead of registering another, as OpenAI asks. The host
//! id OpenAI asks for is a `box` secret made once.
//!
//! **One refresh at a time.** A refresh token works once and each refresh
//! returns its replacement. Applets and the transcription job run as their
//! own processes with their own `BearerClient`, so [`access_token`] refreshes
//! under a row lock: whichever process takes the lock first refreshes, and
//! the rest wait and then read the new token.
//!
//! **No fallback.** A text call that the plan refuses (its usage limit, a
//! sign-in that ended) is not re-sent to the wallet. Spending the person's
//! subscription to cover their plan's limit is the surprise this rule exists
//! to prevent, as it does for the BYO key.
//!
//! Plan of record: `agents/plan/byo-ai-plan.md`, "Signing in with a ChatGPT
//! plan".

pub mod oauth;
pub mod responses;

use std::collections::BTreeMap;

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::api::ai_calls::Route;
use crate::api::owner_proof::OwnerProven;
use crate::middleware::auth::AuthUser;
pub use oauth::Endpoints;
pub use responses::Failure;

/// The credential row's `key`.
pub const SOURCE_KEY: &str = "__chatgpt_plan__";

/// The `box` secret holding this server's `ext_agent_host_id`.
const HOST_ID_KEY: &str = "chatgpt_plan_host_id";

/// Refresh this long before the access token expires. Tokens last an hour.
const REFRESH_MARGIN_SECS: i64 = 300;

/// Statuses a plan row can be in while it decides where text goes. A row
/// whose sign-in ended stays in charge of text, refusing it with a sentence,
/// until the person signs in again or disconnects.
const IN_CHARGE: &str = "('active', 'reauth_required')";

/// The text slots a plan can fill.
const TEXT_SLOTS: [ModelSlot; 3] = [ModelSlot::Standard, ModelSlot::Deep, ModelSlot::Lite];

// ─── The credential ─────────────────────────────────────────────────────────

/// One model the plan offers, from `GET /v1/models`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanModel {
    pub slug: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub context_window: Option<i64>,
}

/// The plan row as routing reads it: no tokens.
#[derive(Debug, Clone)]
pub struct Plan {
    pub id: String,
    /// False once a refresh or a request showed the sign-in ended. Text is
    /// refused until the person signs in again or disconnects.
    pub signed_in: bool,
    pub client_id: String,
    pub email: Option<String>,
    pub plan: Option<String>,
    /// In OpenAI's order, the models marked for display.
    pub models: Vec<PlanModel>,
    /// Slot name → the plan's model slug for it.
    pub slot_models: BTreeMap<String, String>,
}

impl Plan {
    fn from_row(id: String, status: &str, metadata: &Value) -> Self {
        let text = |key: &str| metadata.get(key).and_then(|v| v.as_str()).map(str::to_string);
        Self {
            id,
            signed_in: status == "active",
            client_id: text("client_id").unwrap_or_default(),
            email: text("email"),
            plan: text("plan"),
            models: metadata
                .get("models")
                .cloned()
                .and_then(|m| serde_json::from_value(m).ok())
                .unwrap_or_default(),
            slot_models: metadata
                .get("slot_models")
                .cloned()
                .and_then(|m| serde_json::from_value(m).ok())
                .unwrap_or_default(),
        }
    }

    /// The plan's model for a call whose model fills `role`. A body that
    /// already names one of the plan's models keeps it. A model in no slot
    /// (a pin the owner chose from the gateway's list) is chat, and takes
    /// Standard's.
    pub fn model_for(&self, role: Option<ModelSlot>, requested: &str) -> Option<String> {
        if self.models.iter().any(|m| m.slug == requested) {
            return Some(requested.to_string());
        }
        let slot = match role {
            Some(slot @ (ModelSlot::Lite | ModelSlot::Standard | ModelSlot::Deep)) => slot,
            _ => ModelSlot::Standard,
        };
        self.slot_models
            .get(slot.as_str())
            .or_else(|| self.slot_models.get(ModelSlot::Standard.as_str()))
            .cloned()
            .or_else(|| self.models.first().map(|m| m.slug.clone()))
    }

    /// The context window of the plan's model for `role`, when its catalog
    /// entry gave one.
    pub fn context_window_for(&self, role: Option<ModelSlot>) -> Option<i64> {
        let slug = self.model_for(role, "")?;
        self.models
            .iter()
            .find(|m| m.slug == slug)?
            .context_window
            .filter(|w| *w > 0)
    }
}

/// The plan row in charge of text, if there is one.
pub async fn load(pool: &PgPool) -> Result<Option<Plan>, sqlx::Error> {
    let row: Option<(String, String, Value)> = sqlx::query_as(&format!(
        "SELECT id, status, metadata FROM credentials \
          WHERE kind = 'source' AND key = $1 AND status IN {IN_CHARGE} \
          ORDER BY created_at DESC LIMIT 1"
    ))
    .bind(SOURCE_KEY)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id, status, metadata)| Plan::from_row(id, &status, &metadata)))
}

/// Whether the person is signed in to a plan that can answer now. For
/// labels and for Setup's step; never for a decision that costs money.
pub async fn is_signed_in(pool: &PgPool) -> bool {
    match load(pool).await {
        Ok(plan) => plan.is_some_and(|p| p.signed_in),
        Err(e) => {
            // absent-ok for a label only: a failed read reads as "not signed
            // in", and the door, which decides, reads the error itself.
            tracing::warn!(error = %e, "could not read the ChatGPT plan; assuming none for this label");
            false
        }
    }
}

// ─── Which calls the plan serves ────────────────────────────────────────────

/// The slot a model id fills: the slot whose default it is, else the slot
/// the owner pinned it to. `None` for a model in neither.
pub async fn role_of(pool: &PgPool, model: &str) -> crate::Result<Option<ModelSlot>> {
    if let Some(slot) = crate::api::model_catalog::slot_for_model(model) {
        return Ok(Some(slot));
    }
    let profile = crate::api::assistant_profile::get_assistant_profile(pool).await?;
    let pinned = [
        (ModelSlot::Image, profile.image_model_id),
        (ModelSlot::Lite, profile.lite_model_id),
        (ModelSlot::Standard, profile.standard_model_id),
        (ModelSlot::Deep, profile.deep_model_id),
    ];
    Ok(pinned
        .into_iter()
        .find(|(_, id)| id.as_deref() == Some(model))
        .map(|(slot, _)| slot))
}

/// Whether a call in `slot` is text, which a plan can answer. Image and Omni
/// are the two slots a plan cannot fill.
pub fn is_text_slot(slot: Option<ModelSlot>) -> bool {
    !matches!(slot, Some(ModelSlot::Image | ModelSlot::Omni))
}

/// Whether a body carries audio or video, or asks for an image back. The
/// plan refuses all three, so such a body never takes this route, whatever
/// its model.
pub fn carries_media(body: &Value) -> bool {
    let asks_for_media = body
        .get("modalities")
        .and_then(|m| m.as_array())
        .is_some_and(|m| m.iter().any(|v| matches!(v.as_str(), Some("image" | "audio"))));
    let messages = body.get("messages").and_then(|m| m.as_array());
    asks_for_media || messages.is_some_and(|m| messages_carry_media(m))
}

/// Whether chat messages carry audio or video: an `input_audio` part, or a
/// data URI of either kind in an image or file part.
pub fn messages_carry_media(messages: &[Value]) -> bool {
    let media_uri = |v: Option<&Value>| {
        v.and_then(|v| v.as_str())
            .is_some_and(|s| s.starts_with("data:audio/") || s.starts_with("data:video/"))
    };
    messages
        .iter()
        .filter_map(|m| m.get("content").and_then(|c| c.as_array()))
        .flatten()
        .any(|part| match part.get("type").and_then(|t| t.as_str()) {
            Some("input_audio") => true,
            Some("image_url") => {
                let image = part.get("image_url");
                media_uri(image) || media_uri(image.and_then(|i| i.get("url")))
            }
            Some("file") => media_uri(part.get("file").and_then(|f| f.get("file_data"))),
            _ => false,
        })
}

/// Whether a plan in charge answers a chat completion for a model in `role`
/// whose body does (`media`) or does not carry media. The door's own test in
/// `virtues_api/client.rs` (`plan_route`), for code that labels or prices a
/// call after the fact.
pub fn plan_answers(role: Option<ModelSlot>, media: bool) -> bool {
    is_text_slot(role) && !media
}

/// Which purse answers a chat completion for a model in `slot` right now.
///
/// The same rule the door applies per call: text goes to a plan that is in
/// charge, anything else to the BYO key when one is set, else the wallet.
/// For the request builders that decide whether to send the gateway's
/// fields. A recorder that knows the call's model and messages uses
/// [`answered_by_checked`], which also looks at the media.
pub async fn route_for_checked(pool: &PgPool, slot: Option<ModelSlot>) -> Result<Route, sqlx::Error> {
    if is_text_slot(slot) && load(pool).await?.is_some() {
        return Ok(Route::ChatgptPlan);
    }
    off_the_plan(pool).await
}

/// Where a call goes when the plan does not answer it.
async fn off_the_plan(pool: &PgPool) -> Result<Route, sqlx::Error> {
    Ok(if crate::api::settings_byo::byo_is_active_checked(pool).await? {
        Route::Byo
    } else {
        Route::Wallet
    })
}

/// Who answered a chat completion, as its usage row names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    pub route: Route,
    /// The plan's model when the plan answered, else the model asked for.
    pub model: String,
}

/// Who answers a chat completion for `model`, by the door's rule: the slot
/// the model fills (its default or the owner's pin, [`role_of`]) and whether
/// the call's messages carry audio or video (`media`, from
/// [`messages_carry_media`]). For the chat and headless recorders, which
/// label each row after the turn, far from the door.
pub async fn answered_by_checked(pool: &PgPool, model: &str, media: bool) -> crate::Result<Answered> {
    let role = role_of(pool, model).await?;
    if plan_answers(role, media) {
        if let Some(plan) = load(pool).await? {
            return Ok(Answered {
                route: Route::ChatgptPlan,
                model: plan.model_for(role, model).unwrap_or_else(|| model.to_string()),
            });
        }
    }
    Ok(Answered {
        route: off_the_plan(pool).await?,
        model: model.to_string(),
    })
}

/// [`route_for_checked`] for a label: a failed read reads as the wallet.
/// Never make a billing decision on it.
pub async fn route_for(pool: &PgPool, slot: Option<ModelSlot>) -> Route {
    match route_for_checked(pool, slot).await {
        Ok(route) => route,
        Err(e) => {
            tracing::warn!(error = %e, "could not read the AI route; labelling as the wallet");
            Route::Wallet
        }
    }
}

// ─── Tokens ─────────────────────────────────────────────────────────────────

/// What the sealed payload holds.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Secrets {
    access_token: String,
    /// When the access token stops working, in Unix seconds.
    access_expires_at: i64,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
}

fn expires_in(secs: i64) -> i64 {
    chrono::Utc::now().timestamp() + secs
}

/// Why a token could not be had.
#[derive(Debug)]
pub enum TokenError {
    /// The plan said no, or the sign-in ended: a sentence for the person.
    Plan(Failure),
    /// Our side failed: the database or the box key.
    Internal(String),
}

impl From<sqlx::Error> for TokenError {
    fn from(e: sqlx::Error) -> Self {
        TokenError::Internal(format!("ChatGPT plan credential: {e}"))
    }
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenError::Plan(failure) => f.write_str(&failure.message),
            TokenError::Internal(why) => f.write_str(why),
        }
    }
}

/// The refusal for a call while the plan's sign-in has ended.
pub fn sign_in_again() -> Failure {
    Failure {
        status: 401,
        code: "chatgpt_sign_in_ended".into(),
        message: responses::SIGN_IN_AGAIN.into(),
    }
}

fn open(sealed: &str) -> Result<Secrets, TokenError> {
    let enc = crate::crypto::TokenEncryptor::from_env()
        .map_err(|e| TokenError::Internal(format!("ChatGPT plan encryptor: {e}")))?;
    let plain = enc
        .decrypt(sealed)
        .map_err(|e| TokenError::Internal(format!("ChatGPT plan decrypt: {e}")))?;
    serde_json::from_str(&plain).map_err(|e| TokenError::Internal(format!("ChatGPT plan payload: {e}")))
}

fn seal(secrets: &Secrets) -> Result<String, TokenError> {
    let enc = crate::crypto::TokenEncryptor::from_env()
        .map_err(|e| TokenError::Internal(format!("ChatGPT plan encryptor: {e}")))?;
    let plain = serde_json::to_string(secrets).map_err(|e| TokenError::Internal(e.to_string()))?;
    enc.encrypt(&plain)
        .map_err(|e| TokenError::Internal(format!("ChatGPT plan encrypt: {e}")))
}

type TokenRow = (String, String, String, Value);

/// A usable access token: the stored one while it has more than five minutes
/// left, else a refreshed one.
///
/// `rejected` is a token the API just answered 401 to. It is never handed
/// back: if the row still holds it, the server refreshes now, whatever its
/// expiry says; if another process already replaced it, that one is used.
pub async fn access_token(
    pool: &PgPool,
    http: &reqwest::Client,
    endpoints: &Endpoints,
    rejected: Option<&str>,
) -> Result<String, TokenError> {
    let select = format!(
        "SELECT id, status, secrets_ciphertext, metadata FROM credentials \
          WHERE kind = 'source' AND key = $1 AND status IN {IN_CHARGE} \
          ORDER BY created_at DESC LIMIT 1"
    );
    // Whether the stored token can be handed out as it is: one with more than
    // the margin left and, after a 401, only one another process has renewed
    // since.
    let usable = |secrets: &Secrets| {
        rejected.is_none_or(|bad| secrets.access_token != bad)
            && secrets.access_expires_at > chrono::Utc::now().timestamp() + REFRESH_MARGIN_SECS
    };

    let row: Option<TokenRow> = sqlx::query_as(&select).bind(SOURCE_KEY).fetch_optional(pool).await?;
    let Some(row) = row else {
        return Err(TokenError::Plan(sign_in_again()));
    };
    if row.1 != "active" {
        return Err(TokenError::Plan(sign_in_again()));
    }
    let secrets = open(&row.2)?;
    if usable(&secrets) {
        return Ok(secrets.access_token);
    }

    // Refresh under the row's lock. A process that waited here reads the
    // token the first one stored, and does not spend the refresh token again.
    let mut tx = pool.begin().await?;
    let row: Option<TokenRow> = sqlx::query_as(&format!("{select} FOR UPDATE"))
        .bind(SOURCE_KEY)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(row) = row else {
        return Err(TokenError::Plan(sign_in_again()));
    };
    if row.1 != "active" {
        return Err(TokenError::Plan(sign_in_again()));
    }
    let secrets = open(&row.2)?;
    if usable(&secrets) {
        return Ok(secrets.access_token);
    }
    let client_id = row
        .3
        .get("client_id")
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .to_string();
    let Some(refresh_token) = secrets.refresh_token.clone() else {
        end_sign_in(&mut *tx, &row.0, "no_refresh_token").await?;
        tx.commit().await?;
        return Err(TokenError::Plan(sign_in_again()));
    };

    match oauth::refresh(http, endpoints, &client_id, &refresh_token).await {
        Ok(tokens) => {
            let renewed = Secrets {
                access_token: tokens.access_token.clone(),
                access_expires_at: expires_in(tokens.expires_in_secs),
                refresh_token: tokens.refresh_token.or(Some(refresh_token)),
                id_token: tokens.id_token.or(secrets.id_token),
            };
            // OpenAI asks that the granted scopes be replaced with the tokens.
            // A refresh that names none keeps the grant as it was.
            sqlx::query(
                "UPDATE credentials \
                    SET secrets_ciphertext = $2, \
                        metadata = CASE WHEN jsonb_array_length($3::jsonb) = 0 THEN metadata \
                                        ELSE metadata || jsonb_build_object('scopes', $3::jsonb) END, \
                        updated_at = now() \
                  WHERE id = $1",
            )
            .bind(&row.0)
            .bind(seal(&renewed)?)
            .bind(json!(tokens.scopes))
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(tokens.access_token)
        }
        Err(e) if e.ends_the_session() => {
            tracing::warn!(error = %e, "the ChatGPT plan's refresh token no longer works; the person must sign in again");
            end_sign_in(&mut *tx, &row.0, e.code()).await?;
            if e.code() == "invalid_client" {
                // The registration itself is gone, so the next sign-in
                // registers a new client instead of reusing this one.
                forget_registration(&mut *tx, &client_id).await?;
            }
            tx.commit().await?;
            Err(TokenError::Plan(sign_in_again()))
        }
        Err(e) => {
            // A network failure or a 5xx keeps the tokens: OpenAI asks that
            // a temporary failure never erase credentials.
            tracing::warn!(error = %e, "could not refresh the ChatGPT plan's token");
            Err(TokenError::Plan(Failure {
                status: 503,
                code: "chatgpt_refresh_unavailable".into(),
                message: "Your server couldn't renew your ChatGPT sign-in just now. Try again in a few minutes.".into(),
            }))
        }
    }
}

/// Mark the sign-in ended and empty its tokens. Text stays with the plan row,
/// refused with [`responses::SIGN_IN_AGAIN`], until the person signs in again
/// or disconnects.
pub async fn end_sign_in<'e>(db: impl sqlx::PgExecutor<'e>, id: &str, reason: &str) -> Result<(), TokenError> {
    let emptied = crate::credentials::emptied_secrets().map_err(|e| TokenError::Internal(e.to_string()))?;
    sqlx::query(
        "UPDATE credentials SET status = 'reauth_required', status_reason = $2, secrets_ciphertext = $3, \
                                expires_at = NULL, next_refresh_at = NULL, updated_at = now() \
          WHERE id = $1",
    )
    .bind(id)
    .bind(reason)
    .bind(emptied)
    .execute(db)
    .await?;
    Ok(())
}

// ─── Models ─────────────────────────────────────────────────────────────────

/// The models the signed-in account may use, from `GET /v1/models`, in
/// OpenAI's order. Only entries marked for display are kept, as OpenAI's
/// model-picker example does.
pub async fn fetch_models(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    access_token: &str,
) -> Result<Vec<PlanModel>, Failure> {
    let resp = http
        .get(format!("{}/v1/models", endpoints.api))
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| Failure {
            status: 502,
            code: "chatgpt_unreachable".into(),
            message: format!("Your server couldn't reach ChatGPT: {e}"),
        })?;
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(Failure::from_http(status, &text));
    }
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok(body
        .get("models")
        .and_then(|m| m.as_array())
        .into_iter()
        .flatten()
        .filter(|m| m.get("visibility").and_then(|v| v.as_str()).is_none_or(|v| v == "list"))
        .filter_map(|m| {
            Some(PlanModel {
                slug: m
                    .get("slug")
                    .and_then(|s| s.as_str())
                    .filter(|s| !s.is_empty())?
                    .to_string(),
                display_name: m.get("display_name").and_then(|d| d.as_str()).map(str::to_string),
                context_window: m.get("context_window").and_then(|c| c.as_i64()),
            })
        })
        .collect())
}

/// Pick the plan's model for each text slot.
///
/// A pick still on the list is kept. Otherwise a slot takes the model our
/// catalog already gives it when that model is OpenAI's and the plan offers
/// it; the slot map is where a model is chosen for a role, so no id is named
/// here. Anything left takes the first model in OpenAI's order, which is the
/// one OpenAI puts forward.
pub fn choose_slot_models(models: &[PlanModel], kept: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let listed = |slug: &str| models.iter().any(|m| m.slug == slug);
    let mut out = BTreeMap::new();
    let Some(first) = models.first() else { return out };
    for slot in TEXT_SLOTS {
        let pick = kept
            .get(slot.as_str())
            .filter(|slug| listed(slug))
            .cloned()
            .or_else(|| {
                let ours = crate::api::model_catalog::model_for_slot(slot);
                ours.strip_prefix("openai/")
                    .filter(|slug| listed(slug))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| first.slug.clone());
        out.insert(slot.as_str().to_string(), pick);
    }
    out
}

/// Read the plan's models again and store them with the slot map.
pub async fn refresh_models(
    pool: &PgPool,
    http: &reqwest::Client,
    endpoints: &Endpoints,
    plan: &Plan,
) -> Result<Plan, TokenError> {
    let token = access_token(pool, http, endpoints, None).await?;
    let models = fetch_models(http, endpoints, &token).await.map_err(TokenError::Plan)?;
    let slot_models = choose_slot_models(&models, &plan.slot_models);
    sqlx::query(
        "UPDATE credentials \
            SET metadata = metadata || jsonb_build_object('models', $2::jsonb, 'slot_models', $3::jsonb), \
                updated_at = now() \
          WHERE id = $1",
    )
    .bind(&plan.id)
    .bind(json!(models))
    .bind(json!(slot_models))
    .execute(pool)
    .await?;
    Ok(Plan {
        models,
        slot_models,
        ..plan.clone()
    })
}

// ─── Sign-in ────────────────────────────────────────────────────────────────

/// This server's `ext_agent_host_id`, made once and kept. OpenAI asks for a
/// stable, opaque id per host, chosen before the first sign-in.
async fn host_id(pool: &PgPool) -> crate::Result<String> {
    if let Some((id, _)) = crate::secrets::get(pool, crate::secrets::Kind::Box, HOST_ID_KEY).await? {
        return Ok(id);
    }
    let id = format!("urn:uuid:{}", uuid::Uuid::new_v4());
    crate::secrets::put(pool, crate::secrets::Kind::Box, HOST_ID_KEY, &id, &json!({})).await?;
    Ok(id)
}

/// The client this server registered before, and its email, from the newest
/// plan row that still names one.
async fn saved_registration(pool: &PgPool) -> Result<Option<(String, Option<String>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT metadata->>'client_id', metadata->>'email' FROM credentials \
          WHERE kind = 'source' AND key = $1 AND metadata->>'client_id' IS NOT NULL \
          ORDER BY updated_at DESC LIMIT 1",
    )
    .bind(SOURCE_KEY)
    .fetch_optional(pool)
    .await
}

/// Begin a sign-in: the authorize URL and its state.
pub async fn start_sign_in(pool: &PgPool, endpoints: &Endpoints) -> crate::Result<oauth::Started> {
    let host = host_id(pool).await?;
    let saved = saved_registration(pool).await?;
    oauth::start(
        endpoints,
        &host,
        saved.as_ref().map(|(client, _)| client.as_str()),
        saved.as_ref().and_then(|(_, email)| email.as_deref()),
    )
    .map_err(crate::Error::Other)
}

/// What the app relays from the callback: its `code`, or the OAuth `error`
/// OpenAI sent in place of one, with the `state` either way.
#[derive(Debug, Default, Deserialize)]
pub struct FinishRequest {
    #[serde(default)]
    pub code: String,
    pub state: String,
    /// The issued client id, which a first registration's callback carries
    /// and which the code cannot be exchanged without.
    #[serde(default)]
    pub client_id: Option<String>,
    /// OpenAI's OAuth error code, when the callback carried one.
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_description: Option<String>,
}

/// A finished sign-in, as the routes report it.
#[derive(Debug, Serialize, PartialEq)]
pub struct Connected {
    pub connected: bool,
    pub email: Option<String>,
    pub plan: Option<String>,
    /// The one-time "You're using your ChatGPT plan" confirmation has not
    /// been seen on this server yet ([`confirmation_due`]).
    pub confirmation_due: bool,
}

/// The authorize-step errors that mean OpenAI no longer accepts the client
/// this server saved. RFC 6749 names `unauthorized_client` for the authorize
/// endpoint, and OpenAI's refresh errors name `invalid_client` for a client
/// that is gone; OpenAI's sign-in pages name no other code for it.
const DEAD_REGISTRATION: [&str; 2] = ["invalid_client", "unauthorized_client"];

/// The most of OpenAI's error text a refusal repeats.
const MAX_ERROR_TEXT: usize = 300;

/// The refusal for a callback that carried an OAuth error. A dead
/// registration is forgotten, so the next sign-in registers again.
async fn refuse_callback_error(
    pool: &PgPool,
    attempt: &oauth::Attempt,
    error: &str,
    description: Option<&str>,
) -> Refused {
    tracing::warn!(error, description, "ChatGPT sign-in: OpenAI's callback carried an error");
    if DEAD_REGISTRATION.contains(&error) {
        if let Some(client_id) = attempt.client_id.as_deref() {
            if let Err(e) = forget_registration(pool, client_id).await {
                // The next sign-in then tries the dead client again and
                // ends here once more.
                tracing::warn!(error = %e, "ChatGPT sign-in: could not forget the dead registration");
                return refused(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "OpenAI no longer accepts your server's ChatGPT registration, and your server couldn't remove it. Try again.",
                );
            }
            return refused(
                StatusCode::BAD_REQUEST,
                "OpenAI no longer accepts the registration your server saved, so your server removed it. Choose Continue with ChatGPT to register again.",
            );
        }
    }
    if error == "access_denied" {
        return refused(
            StatusCode::BAD_REQUEST,
            "You didn't allow Virtues to use your ChatGPT plan, so nothing changed. Choose Continue with ChatGPT to try again.",
        );
    }
    let said: String = description
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .unwrap_or(error)
        .chars()
        .take(MAX_ERROR_TEXT)
        .collect();
    refused(
        StatusCode::BAD_REQUEST,
        format!("ChatGPT didn't sign you in. OpenAI said: {said}"),
    )
}

/// A sign-in that did not finish, with the status and the sentence to show.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub status: StatusCode,
    pub message: String,
}

fn refused(status: StatusCode, message: impl Into<String>) -> Refused {
    Refused {
        status,
        message: message.into(),
    }
}

/// Exchange the callback's code, verify who signed in, and store the plan.
pub async fn finish_sign_in(
    pool: &PgPool,
    http: &reqwest::Client,
    endpoints: &Endpoints,
    req: FinishRequest,
) -> Result<Connected, Refused> {
    let Some(attempt) = oauth::take(req.state.trim()) else {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "This sign-in expired or was already used. Start again.",
        ));
    };
    if let Some(error) = req.error.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        return Err(refuse_callback_error(pool, &attempt, error, req.error_description.as_deref()).await);
    }
    if req.code.trim().is_empty() {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "OpenAI's sign-in came back without a code. Start again.",
        ));
    }
    let from_callback = req
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != oauth::REGISTRATION_CLIENT_ID);
    let client_id = match (attempt.client_id.as_deref(), from_callback) {
        (Some(saved), Some(other)) if saved != other => {
            return Err(refused(
                StatusCode::BAD_REQUEST,
                "The sign-in came back for a different ChatGPT registration. Start again.",
            ))
        }
        (Some(saved), _) => saved.to_string(),
        (None, Some(issued)) => issued.to_string(),
        (None, None) => {
            return Err(refused(
                StatusCode::BAD_REQUEST,
                "OpenAI's sign-in didn't return the client id your server needs. Start again.",
            ))
        }
    };

    let tokens = match oauth::exchange_code(http, endpoints, &client_id, req.code.trim(), &attempt.verifier).await {
        Ok(tokens) => tokens,
        Err(oauth::OauthError::Unavailable(why)) => {
            tracing::warn!(why, "ChatGPT sign-in: the token endpoint did not answer");
            return Err(refused(
                StatusCode::BAD_GATEWAY,
                "Your server couldn't reach OpenAI's sign-in. Check its connection, then start again.",
            ));
        }
        Err(e) => {
            tracing::warn!(error = %e, "ChatGPT sign-in: the code exchange was refused");
            if e.code() == "invalid_client" {
                // The saved registration is gone on OpenAI's side, so the
                // next start registers a new client.
                if let Err(e) = forget_registration(pool, &client_id).await {
                    // A failed forget only costs one more refused sign-in.
                    tracing::warn!(error = %e, "ChatGPT sign-in: could not forget the old registration");
                }
            }
            return Err(refused(
                StatusCode::BAD_REQUEST,
                "OpenAI didn't accept that sign-in. Start again.",
            ));
        }
    };
    if !tokens.scopes.iter().any(|s| s == oauth::PLAN_SCOPE) {
        return Err(refused(
            StatusCode::BAD_REQUEST,
            "You signed in, but ChatGPT didn't allow Virtues to use your plan. Start again and allow it.",
        ));
    }
    let (Some(id_token), Some(_)) = (tokens.id_token.as_deref(), tokens.refresh_token.as_deref()) else {
        return Err(refused(
            StatusCode::BAD_GATEWAY,
            "OpenAI's sign-in came back without the tokens your server needs. Start again.",
        ));
    };
    let identity = oauth::verify_id_token(http, endpoints, id_token, &client_id, &attempt.nonce)
        .await
        .map_err(|why| {
            tracing::warn!(why, "ChatGPT sign-in: the ID token did not verify");
            refused(
                StatusCode::BAD_GATEWAY,
                "Your server couldn't verify OpenAI's sign-in. Start again.",
            )
        })?;

    // A failed list is not a failed sign-in: the tokens are good, and the
    // list is read again when Settings opens or a call needs it.
    let models = match fetch_models(http, endpoints, &tokens.access_token).await {
        Ok(models) => models,
        Err(failure) => {
            tracing::warn!(message = %failure.message, "ChatGPT sign-in: could not list the plan's models yet");
            Vec::new()
        }
    };
    let slot_models = choose_slot_models(&models, &BTreeMap::new());

    let secrets = Secrets {
        access_token: tokens.access_token.clone(),
        access_expires_at: expires_in(tokens.expires_in_secs),
        refresh_token: tokens.refresh_token.clone(),
        id_token: tokens.id_token.clone(),
    };
    let metadata = json!({
        "client_id": client_id,
        "subject": identity.subject,
        "email": identity.email,
        "plan": identity.plan,
        "scopes": tokens.scopes,
        "models": models,
        "slot_models": slot_models,
    });
    save(pool, &secrets, &metadata).await.map_err(|e| {
        tracing::warn!(error = %e, "ChatGPT sign-in: could not store the plan");
        refused(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Your server couldn't save your ChatGPT sign-in. Nothing changed. Try again.",
        )
    })?;
    let confirmation_due = match confirmation_due(pool).await {
        Ok(due) => due,
        Err(e) => {
            // absent-ok: the sign-in is stored; the page reads the status
            // again before it next opens, and that read reports the error.
            tracing::warn!(error = %e, "ChatGPT sign-in: could not read whether the confirmation was seen");
            false
        }
    };
    Ok(Connected {
        connected: true,
        email: identity.email,
        plan: identity.plan,
        confirmation_due,
    })
}

/// The metadata key that records when the one-time confirmation was seen.
const CONFIRMATION_SEEN: &str = "confirmation_seen_at";

/// Whether the one-time "You're using your ChatGPT plan" confirmation is
/// still to be shown. OpenAI's UI guidelines ask for it after the first
/// sign-in only, so it is due until any plan row on this server, signed in
/// or retired, records that it was seen: once per server, on whichever
/// device the person opens next.
pub async fn confirmation_due(pool: &PgPool) -> Result<bool, sqlx::Error> {
    let seen: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM credentials WHERE kind = 'source' AND key = $1 AND metadata ? $2)",
    )
    .bind(SOURCE_KEY)
    .bind(CONFIRMATION_SEEN)
    .fetch_one(pool)
    .await?;
    Ok(!seen)
}

/// Record that the person dismissed the confirmation, on the plan row in
/// charge. Returns whether there was one.
pub async fn record_confirmation(pool: &PgPool) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(&format!(
        "UPDATE credentials \
            SET metadata = metadata || jsonb_build_object($2::text, to_jsonb(now())), updated_at = now() \
          WHERE kind = 'source' AND key = $1 AND status IN {IN_CHARGE}"
    ))
    .bind(SOURCE_KEY)
    .bind(CONFIRMATION_SEEN)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(updated > 0)
}

/// Store a new sign-in, retiring any earlier plan row in the same
/// transaction so two are never in charge at once.
async fn save(pool: &PgPool, secrets: &Secrets, metadata: &Value) -> Result<(), TokenError> {
    let sealed = seal(secrets)?;
    let emptied = crate::credentials::emptied_secrets().map_err(|e| TokenError::Internal(e.to_string()))?;
    let id = crate::ids::generate_id(
        crate::ids::AUTH_TOKEN_PREFIX,
        &[SOURCE_KEY, &chrono::Utc::now().to_rfc3339()],
    );
    let mut tx = pool.begin().await?;
    retire(&mut *tx, "replaced_by_user", &emptied).await?;
    sqlx::query(
        "INSERT INTO credentials (id, key, name, status, secrets_ciphertext, metadata) \
         VALUES ($1, $2, 'ChatGPT plan', 'active', $3, $4)",
    )
    .bind(&id)
    .bind(SOURCE_KEY)
    .bind(&sealed)
    .bind(metadata)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Revoke every plan row in charge and empty its payload. The rows keep
/// their metadata, so the registration is remembered.
async fn retire<'e>(db: impl sqlx::PgExecutor<'e>, reason: &str, emptied: &str) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(&format!(
        "UPDATE credentials SET status = 'revoked', status_reason = $2, secrets_ciphertext = $3, \
                                expires_at = NULL, next_refresh_at = NULL, updated_at = now() \
          WHERE kind = 'source' AND key = $1 AND status IN {IN_CHARGE}"
    ))
    .bind(SOURCE_KEY)
    .bind(reason)
    .bind(emptied)
    .execute(db)
    .await?
    .rows_affected())
}

/// Forget a client OpenAI no longer accepts, on every plan row that names
/// it, so the next sign-in registers a new one.
async fn forget_registration<'e>(db: impl sqlx::PgExecutor<'e>, client_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE credentials SET metadata = metadata - 'client_id' \
          WHERE kind = 'source' AND key = $1 AND metadata->>'client_id' = $2",
    )
    .bind(SOURCE_KEY)
    .bind(client_id)
    .execute(db)
    .await
    .map(|_| ())
}

/// How many times to ask OpenAI to end the session before giving up.
const REVOKE_ATTEMPTS: u32 = 3;

/// Sign out: end the session at OpenAI, then revoke the row and empty its
/// tokens. Returns whether OpenAI confirmed the revocation; the tokens are
/// gone from the server either way.
///
/// The row is read under the lock [`access_token`] refreshes under, and
/// retired before the lock is let go. A refresh in flight therefore finishes
/// first, and the refresh token revoked here is the one it stored, never the
/// one it spent. No refresh can start after: the row is no longer in charge.
pub async fn sign_out(pool: &PgPool, http: &reqwest::Client, endpoints: &Endpoints) -> Result<bool, TokenError> {
    let emptied = crate::credentials::emptied_secrets().map_err(|e| TokenError::Internal(e.to_string()))?;
    let mut tx = pool.begin().await?;
    let row: Option<(String, String, Value)> = sqlx::query_as(&format!(
        "SELECT status, secrets_ciphertext, metadata FROM credentials \
          WHERE kind = 'source' AND key = $1 AND status IN {IN_CHARGE} \
          ORDER BY created_at DESC LIMIT 1 FOR UPDATE"
    ))
    .bind(SOURCE_KEY)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((status, sealed, metadata)) = row else {
        return Ok(true);
    };
    retire(&mut *tx, "user_signed_out", &emptied).await?;
    tx.commit().await?;

    // A row whose sign-in already ended holds no tokens, and has nothing left
    // at OpenAI to end. A signed-in row whose payload does not open still
    // signs out here, unconfirmed.
    let mut confirmed = status != "active";
    let refresh_token = if confirmed {
        None
    } else {
        match open(&sealed) {
            Ok(secrets) => secrets.refresh_token,
            Err(e) => {
                tracing::warn!(error = %e, "ChatGPT sign-out: the stored tokens do not open, so OpenAI can't be asked to end the session");
                None
            }
        }
    };
    let client_id = metadata.get("client_id").and_then(|c| c.as_str());
    if let (Some(token), Some(client_id)) = (refresh_token, client_id) {
        for attempt in 1..=REVOKE_ATTEMPTS {
            match oauth::revoke(http, endpoints, client_id, &token).await {
                Ok(()) => {
                    confirmed = true;
                    break;
                }
                Err(oauth::OauthError::Unavailable(why)) if attempt < REVOKE_ATTEMPTS => {
                    tracing::warn!(
                        why,
                        attempt,
                        "ChatGPT sign-out: revocation did not answer; trying again"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(250 * u64::from(attempt))).await;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "ChatGPT sign-out: OpenAI did not confirm the revocation");
                    break;
                }
            }
        }
    }
    Ok(confirmed)
}

// ─── Routes ─────────────────────────────────────────────────────────────────

fn error_json(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// `POST /api/ai/chatgpt/start`, with the app's owner proof: whoever finishes
/// a sign-in decides which account receives every text request.
pub async fn start_handler(State(pool): State<PgPool>, OwnerProven(_user): OwnerProven) -> impl IntoResponse {
    match start_sign_in(&pool, &Endpoints::openai()).await {
        Ok(started) => Json(json!({ "auth_url": started.auth_url, "state": started.state })).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "ChatGPT sign-in: could not start");
            error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Your server couldn't start the sign-in. Try again.",
            )
        }
    }
}

/// `POST /api/ai/chatgpt/finish`, with the app's owner proof, for the same
/// reason as start: the callback's code connects an account.
pub async fn finish_handler(
    State(pool): State<PgPool>,
    OwnerProven(user): OwnerProven,
    Json(req): Json<FinishRequest>,
) -> impl IntoResponse {
    let http = crate::http_client::virtues_api_client();
    match finish_sign_in(&pool, &http, &Endpoints::openai(), req).await {
        Ok(connected) => {
            crate::api::audit::record(
                &pool,
                Some(&user.device_id),
                "chatgpt_plan_connected",
                json!({}),
                None,
                None,
            )
            .await;
            Json(connected).into_response()
        }
        Err(Refused { status, message }) => error_json(status, &message),
    }
}

/// What `GET /api/ai/chatgpt` answers: whether a plan is connected, whose,
/// the models it offers, and the one each text slot uses. Reads the model
/// list again when it can, as OpenAI asks a model picker to; a failed read
/// answers from the stored list.
///
/// `sign_in_ended` is true while a plan whose sign-in ended still holds text
/// (refusing it), so the page can offer to sign in again or sign out.
/// `slot_models` maps a slot (`lite`, `standard`, `deep`) to the plan's
/// model for it, so the model picker names the model that answers.
/// `confirmation_due` is true while the person is signed in and the
/// one-time confirmation has not been seen on this server.
pub async fn status(pool: &PgPool, http: &reqwest::Client, endpoints: &Endpoints) -> Result<Value, sqlx::Error> {
    let none = || {
        json!({
            "connected": false,
            "sign_in_ended": false,
            "email": null,
            "plan": null,
            "models": [],
            "slot_models": {},
            "confirmation_due": false,
        })
    };
    let Some(mut plan) = load(pool).await? else {
        return Ok(none());
    };
    if plan.signed_in {
        match refresh_models(pool, http, endpoints, &plan).await {
            Ok(fresh) => plan = fresh,
            Err(e) => {
                tracing::warn!(error = %e, "ChatGPT plan status: answering from the stored model list");
                // The refresh on the way may have ended the sign-in, so the
                // row is read again rather than trusted from before.
                match load(pool).await? {
                    Some(now) => plan = now,
                    None => return Ok(none()),
                }
            }
        }
    }
    let (models, slot_models) = if plan.signed_in {
        let slot_models: Map<String, Value> = TEXT_SLOTS
            .iter()
            .filter_map(|slot| {
                let slug = plan.slot_models.get(slot.as_str())?;
                let name = plan
                    .models
                    .iter()
                    .find(|m| &m.slug == slug)
                    .and_then(|m| m.display_name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| slug.clone());
                Some((slot.as_str().to_string(), json!({ "slug": slug, "name": name })))
            })
            .collect();
        (plan.models.iter().map(|m| m.slug.as_str()).collect::<Vec<_>>(), slot_models)
    } else {
        (Vec::new(), Map::new())
    };
    let confirmation_due = plan.signed_in && confirmation_due(pool).await?;
    Ok(json!({
        "connected": plan.signed_in,
        "sign_in_ended": !plan.signed_in,
        "email": plan.email,
        "plan": plan.plan,
        "models": models,
        "slot_models": slot_models,
        "confirmation_due": confirmation_due,
    }))
}

/// `GET /api/ai/chatgpt`: [`status`].
pub async fn status_handler(State(pool): State<PgPool>, _user: AuthUser) -> impl IntoResponse {
    let http = crate::http_client::virtues_api_client();
    match status(&pool, &http, &Endpoints::openai()).await {
        Ok(body) => Json(body).into_response(),
        // A failed read is not "not connected": answering false would say text
        // uses the subscription while it may be going to the plan.
        Err(e) => {
            tracing::warn!(error = %e, "ChatGPT plan status: read failed");
            error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Your server couldn't read your ChatGPT sign-in. Try again.",
            )
        }
    }
}

/// `DELETE /api/ai/chatgpt`, with the app's owner proof, like clearing the
/// BYO key: sign out, and text goes back to the BYO key or the subscription.
pub async fn delete_handler(State(pool): State<PgPool>, OwnerProven(user): OwnerProven) -> impl IntoResponse {
    let http = crate::http_client::virtues_api_client();
    match sign_out(&pool, &http, &Endpoints::openai()).await {
        Ok(confirmed) => {
            crate::api::audit::record(
                &pool,
                Some(&user.device_id),
                "chatgpt_plan_disconnected",
                json!({}),
                None,
                None,
            )
            .await;
            if confirmed {
                Json(json!({})).into_response()
            } else {
                Json(json!({
                    "warning": "Your server signed out, but OpenAI didn't confirm it. You can also disconnect Virtues in ChatGPT's settings."
                }))
                .into_response()
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, "ChatGPT sign-out failed");
            error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Your server couldn't sign out. Nothing changed. Try again.",
            )
        }
    }
}

/// `POST /api/ai/chatgpt/confirmation`, with the app's owner proof like the
/// other writes here: the person chose Got it on the one-time "You're using
/// your ChatGPT plan" confirmation, so no device shows it again. Answers `{}`,
/// or 409 when no plan is signed in to record it on.
pub async fn confirmation_handler(State(pool): State<PgPool>, OwnerProven(_user): OwnerProven) -> impl IntoResponse {
    match record_confirmation(&pool).await {
        Ok(true) => Json(json!({})).into_response(),
        Ok(false) => error_json(
            StatusCode::CONFLICT,
            "Your server isn't signed in to a ChatGPT plan, so there was nothing to confirm.",
        ),
        Err(e) => {
            tracing::warn!(error = %e, "ChatGPT plan: could not record the confirmation");
            error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Your server couldn't save that, so this message may show again.",
            )
        }
    }
}

/// Store a signed-in plan without a sign-in, for tests outside this module:
/// one model, `plan-sol`, fills every text slot. Call
/// `credentials::ensure_test_key` first.
#[cfg(test)]
pub(crate) async fn sign_in_for_tests(pool: &PgPool) {
    let secrets = Secrets {
        access_token: "at-test".into(),
        access_expires_at: expires_in(3600),
        refresh_token: Some("rt-test".into()),
        id_token: None,
    };
    let models = vec![PlanModel {
        slug: "plan-sol".into(),
        display_name: Some("Sol".into()),
        context_window: None,
    }];
    let slot_models = choose_slot_models(&models, &BTreeMap::new());
    let metadata = json!({ "client_id": "oaiapp_test", "models": models, "slot_models": slot_models });
    save(pool, &secrets, &metadata).await.expect("store the test plan");
}

#[cfg(test)]
pub(crate) mod stub;

#[cfg(test)]
mod tests;
