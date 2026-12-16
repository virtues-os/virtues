//! Owner and box settings: profile, assistant profile, models, streams,
//! billing, keys, saved passwords, updates, and the places and Unsplash
//! proxies.

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json,
    Router,
};
use serde::Deserialize;

use super::{api_response, error_response};
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
pub fn routes() -> Router<AppState> {
    Router::new()
        // ─── Billing settings (BYO key) ───────────────────────────────
        // BYO routes inference around virtues-api entirely: box calls
        // upstream directly. Save and delete need the app's owner proof
        // (api/owner_proof.rs); status is a non-secret read for the Billing
        // page.
        .route("/api/settings/byo-key",   get(crate::api::settings_byo::status_handler)
                                          .post(crate::api::settings_byo::save_handler)
                                          .delete(crate::api::settings_byo::delete_handler))
        // ─── Use your ChatGPT plan (api/chatgpt_plan) ────────────────
        // The second kind of BYO credential: text goes to the person's plan
        // while they are signed in. Start, finish and sign-out need the
        // app's owner proof, as saving and clearing the BYO key do; the
        // status is a non-secret read.
        .route("/api/ai/chatgpt",         get(crate::api::chatgpt_plan::status_handler)
                                          .delete(crate::api::chatgpt_plan::delete_handler))
        .route("/api/ai/chatgpt/start",   post(crate::api::chatgpt_plan::start_handler))
        .route("/api/ai/chatgpt/finish",  post(crate::api::chatgpt_plan::finish_handler))
        .route("/api/ai/chatgpt/confirmation", post(crate::api::chatgpt_plan::confirmation_handler))
        // ─── Keys ─────────────────────────────────────────────────────
        // Names only, except `value`, which Settings calls when the owner
        // asks to see one, with the app's owner proof. No tool calls these
        // (api/keys.rs).
        .route("/api/keys", get(keys_overview_handler))
        .route("/api/keys/:name", put(set_key_handler).delete(delete_key_handler))
        .route("/api/keys/:name/value", get(reveal_key_handler))
        // ─── Passwords (Drive) ────────────────────────────────────────
        // Saved logins. The list carries no passwords; `secret` is what the
        // page calls when the owner opens one, with the app's owner proof.
        // No tool calls these (api/passwords.rs).
        .route("/api/passwords", get(list_passwords_handler).post(create_password_handler))
        .route("/api/passwords/:id", put(update_password_handler).delete(delete_password_handler))
        .route("/api/passwords/:id/secret", get(reveal_password_handler))
        // ─── Web bundle (the box IS the update server) ────────────────
        // What UI build this box serves, and the build itself. A client can
        // be AHEAD of its box: an app update bakes newer UI, and the client
        // refuses to downgrade to the box's older bundle — see
        // api/web_bundle.rs for what that leaves open.
        .route("/api/web-bundle/version", get(crate::api::web_bundle::version_handler))
        .route("/api/web-bundle/tarball", get(crate::api::web_bundle::tarball_handler))
        // ─── Billing-state aggregator (local view) ────────────────────
        .route("/api/billing/state",           get(crate::api::billing_state::state_handler))
        .route("/api/billing/auto-topup",      post(crate::api::billing_state::set_auto_topup_handler))
        // Setup wizard transitions (agents/build/onboarding.md) — session-authed; the
        // wizard reads progress from the public /api/setup/state.
        .route("/api/setup/login/start",       post(crate::api::setup::login_start_handler))
        .route("/api/setup/link/poll",         post(crate::api::setup::link_poll_handler))
        // Meet yourself, Setup's last step: start the one-time setup pass
        // (safe to call again) and read what it has made (api/setup_pass.rs).
        .route("/api/setup/pass",              post(crate::api::setup_pass::start_handler))
        .route("/api/setup/meet",              get(crate::api::setup_pass::meet_handler))
        .route("/api/setup/readiness",         get(crate::api::setup_ready::readiness_handler))
        // What Meet the assistant fills in first (api/setup_guess.rs).
        .route("/api/setup/guesses",           get(crate::api::setup_guess::guesses_handler))
        // Profile API
        .route(
            "/api/profile",
            get(get_profile_handler).put(update_profile_handler),
        )
        // Places API (Google Places proxy)
        .route(
            "/api/places/autocomplete",
            get(places_autocomplete_handler),
        )
        .route(
            "/api/places/details",
            get(places_details_handler),
        )
        // The composer's mic: a single-use token for one live dictation
        // session (api/dictation.rs).
        .route("/api/dictation/token", post(crate::api::dictation::token_handler))
        // Talking to the assistant out loud: one voice session's token,
        // instructions and tools (api/voice.rs).
        .route("/api/voice/session", post(crate::api::voice::session_handler))
        .route("/api/voice/ask", post(crate::api::voice::ask_handler))
        .route("/api/voice/wait", post(crate::api::voice::wait_handler))
        .route("/api/voice/steps", post(crate::api::voice::steps_handler))
        .route("/api/voice/voices", get(crate::api::voice::voices_handler))
        .route("/api/voice/transcript", post(crate::api::voice::transcript_handler))
        .route("/api/voice/greetings", get(crate::api::voice_greetings::greetings_handler))
        .route("/api/voice/greetings/:voice/:index", get(crate::api::voice_greetings::clip_handler))
        // Assistant Profile API
        .route(
            "/api/assistant-profile",
            get(get_assistant_profile_handler).put(update_assistant_profile_handler),
        )
        // Changed lately, at the top of the Settings page: what the owner
        // changed (recorded by the two profile saves above), pairings, and
        // what needs them (api/settings_changes.rs).
        .route("/api/settings/changes", get(settings_changes_handler))
        .route("/api/settings/changes/:id/undo", post(undo_settings_change_handler))
        // Return in the Settings search field: the assistant drafts changes,
        // and the owner applies the ones they accept.
        .route("/api/settings/draft", post(settings_draft_handler))
        .route("/api/settings/draft/apply", post(apply_settings_draft_handler))
        // What the assistant can do: one switch per capability.
        .route("/api/settings/capabilities", get(list_capabilities_handler))
        .route("/api/settings/capabilities/:id", put(set_capability_handler))
        // A sample reply in the style notes being typed.
        .route("/api/settings/style-preview", post(style_preview_handler))
        // Models API
        .route("/api/models", get(list_models_handler))
        .route(
            "/api/models/recommended",
            get(list_models_with_slots_handler),
        )
        .route("/api/models/:id", get(get_model_handler))
        // Per-stream ingest freshness — surfaces a stalled source instead of
        // letting it rot silently.
        .route("/api/streams/health", get(stream_health_handler))
        // Everything that needs the owner, in one list: the Mac app turns a
        // new item into a notification (api/attention.rs).
        .route("/api/attention", get(attention_handler))
        .route("/api/attention/hide", post(hide_attention_handler))
        .route("/api/streams/days", get(stream_days_handler))
        // Subscription & Billing API
        .route("/api/subscription", get(get_subscription_handler))
        .route(
            "/api/billing/portal",
            post(create_billing_portal_handler),
        )
        .route("/api/billing/subscribe", post(subscribe_billing_handler))
        // The servers on this account, and removing one (owner-proven).
        .route("/api/billing/servers", get(billing_servers_handler))
        .route("/api/billing/servers/remove", post(remove_billing_server_handler))
        // Delete the Virtues account this server is linked to (owner-proven).
        .route("/api/account/delete", post(delete_account_handler))
        // Wallet balance + recent ledger (proxied from virtues-api /v1/usage).
        .route("/api/billing/usage", get(billing_usage_handler))
        // Box-local AI spend breakdown (app_ai_calls) for the Usage tab.
        .route("/api/usage/summary", get(usage_summary_handler))
        // AI calls per model and role over the last N days, for the Data dashboard.
        .route("/api/usage/models", get(usage_models_handler))
        // Paged individual AI calls (app_ai_calls) for the Usage page's log.
        .route("/api/telemetry/ai-calls", get(ai_calls_handler))
        // Device-authorization link flow (web "Connect subscription").
        .route(
            "/api/billing/link/start",
            post(billing_link_start_handler),
        )
        .route(
            "/api/billing/link/status",
            get(billing_link_status_handler),
        )
        // Unsplash API (cover image search)
        .route("/api/unsplash/search", post(unsplash_search_handler))
        // Home backgrounds: the installed styles and their pictures, the ones
        // the catalog offers, and downloading one (api/backgrounds.rs). The
        // apps load pictures from this server only.
        .route("/api/backgrounds", get(backgrounds_handler))
        .route("/api/backgrounds/files/*path", get(background_file_handler))
        .route("/api/backgrounds/downloads", get(background_downloads_handler))
        .route("/api/backgrounds/install/:style", post(background_install_handler))
        // System (operator surface — apps + logs)
        // Live host snapshot + persisted history for the System/Telemetry views.
        .route(
            "/api/system/telemetry",
            get(crate::api::system_telemetry::telemetry_handler),
        )
        .route(
            "/api/system/history",
            get(crate::api::system_telemetry::history_handler),
        )
        // The rendezvous, named and switchable (agents/record/open-relay.md).
        .route(
            "/api/network/relay",
            get(crate::api::network::relay_status_handler)
                .put(crate::api::network::relay_toggle_handler),
        )
        // Settings → Search: where search runs and how much it covers.
        .route("/api/search/status", get(search_status_handler))
        // Box updates (Settings → Box)
        .route("/api/system/update", get(update_status_handler))
        .route(
            "/api/system/update/channel",
            put(set_channel_handler),
        )
        .route(
            "/api/system/update/apply",
            post(apply_update_handler),
        )
}


// =============================================================================
// Profile API
// =============================================================================

/// Get user profile
pub async fn get_profile_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::profile::get_profile(state.db.pool()).await)
}

/// GET /api/keys — sign-ins and named keys, by name.
pub async fn keys_overview_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::keys::overview(state.db.pool()).await)
}

#[derive(Deserialize)]
pub struct SetKeyBody {
    value: String,
}

/// PUT /api/keys/:name — add or replace a key's value.
pub async fn set_key_handler(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<SetKeyBody>,
) -> Response {
    match crate::api::keys::set_key(state.db.pool(), &name, &body.value).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

/// DELETE /api/keys/:name
pub async fn delete_key_handler(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    match crate::api::keys::delete_key(state.db.pool(), &name).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

/// GET /api/keys/:name/value — the value, when the owner asks to see it.
/// Needs the app's owner proof, so a direct request from another process on
/// the owner's Mac, through the app's loopback port, cannot read it. Each reveal is a `key_revealed` row in
/// the auth log (`api::audit`).
pub async fn reveal_key_handler(
    State(state): State<AppState>,
    crate::api::owner_proof::OwnerProven(user): crate::api::owner_proof::OwnerProven,
    Path(name): Path<String>,
) -> Response {
    match crate::api::keys::reveal_key(state.db.pool(), &name).await {
        Ok(value) => {
            let detail = serde_json::json!({ "name": &name });
            crate::api::audit::record(state.db.pool(), Some(&user.device_id), "key_revealed", detail, None, None)
                .await;
            Json(serde_json::json!({ "value": value })).into_response()
        }
        Err(e) => error_response(e),
    }
}

/// GET /api/passwords — saved logins, without passwords.
pub async fn list_passwords_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::passwords::list(state.db.pool()).await)
}

/// POST /api/passwords — save a login.
pub async fn create_password_handler(
    State(state): State<AppState>,
    Json(body): Json<crate::api::passwords::LoginInput>,
) -> Response {
    api_response(crate::api::passwords::create(state.db.pool(), body).await)
}

/// PUT /api/passwords/:id — edit a login.
pub async fn update_password_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<crate::api::passwords::LoginInput>,
) -> Response {
    api_response(crate::api::passwords::update(state.db.pool(), &id, body).await)
}

/// DELETE /api/passwords/:id
pub async fn delete_password_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match crate::api::passwords::delete(state.db.pool(), &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

/// GET /api/passwords/:id/secret — the password and notes, when the owner
/// opens a login. Needs the app's owner proof and writes a
/// `password_revealed` row, like a key's value.
pub async fn reveal_password_handler(
    State(state): State<AppState>,
    crate::api::owner_proof::OwnerProven(user): crate::api::owner_proof::OwnerProven,
    Path(id): Path<String>,
) -> Response {
    let revealed = crate::api::passwords::reveal(state.db.pool(), &id).await;
    if revealed.is_ok() {
        let detail = serde_json::json!({ "login_id": &id });
        crate::api::audit::record(state.db.pool(), Some(&user.device_id), "password_revealed", detail, None, None)
            .await;
    }
    api_response(revealed)
}

/// Update user profile
pub async fn update_profile_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::profile::UpdateProfileRequest>,
) -> Response {
    let pool = state.db.pool();
    let _saving = crate::api::settings_changes::saving().await;
    // The record before the save, for Changed lately. If it can't be read
    // there is nothing to compare against: the save goes ahead, unrecorded.
    let before = match crate::api::profile::get_profile(pool).await {
        Ok(p) => serde_json::to_value(p).ok(),
        Err(e) => {
            tracing::warn!("changed lately: profile unreadable before save: {e}");
            None
        }
    };
    let result = crate::api::profile::update_profile(pool, request).await;
    if let (Some(before), Ok(after)) = (&before, &result) {
        if let Ok(after) = serde_json::to_value(after) {
            crate::api::settings_changes::record_diff(pool, before, &after, crate::api::settings_changes::PROFILE_FIELDS).await;
        }
    }
    api_response(result)
}

// =============================================================================
// Assistant Profile API
// =============================================================================

/// Get assistant profile
pub async fn get_assistant_profile_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::assistant_profile::get_assistant_profile(state.db.pool()).await)
}

/// Update assistant profile
pub async fn update_assistant_profile_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::assistant_profile::UpdateAssistantProfileRequest>,
) -> Response {
    let pool = state.db.pool();
    let _saving = crate::api::settings_changes::saving().await;
    // The record before the save, for Changed lately. If it can't be read
    // there is nothing to compare against: the save goes ahead, unrecorded.
    let before = match crate::api::assistant_profile::get_assistant_profile(pool).await {
        Ok(p) => serde_json::to_value(p).ok(),
        Err(e) => {
            tracing::warn!("changed lately: assistant profile unreadable before save: {e}");
            None
        }
    };
    let result = crate::api::assistant_profile::update_assistant_profile(pool, request).await;
    if let (Some(before), Ok(after)) = (&before, &result) {
        if let Ok(after) = serde_json::to_value(after) {
            crate::api::settings_changes::record_diff(pool, before, &after, crate::api::settings_changes::ASSISTANT_FIELDS).await;
            crate::api::settings_changes::record_theme(pool, before, &after).await;
        }
    }
    api_response(result)
}

// =============================================================================
// Changed lately
// =============================================================================

/// GET /api/settings/changes — the settings changed and devices paired in the last four weeks.
pub async fn settings_changes_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::settings_changes::lately(&state.db).await)
}

#[derive(Deserialize)]
pub struct SettingsDraftBody {
    text: String,
    /// The appearance values the page has now, which live in the browser.
    #[serde(default)]
    app: serde_json::Value,
}

/// POST /api/settings/draft — the settings agent's card for what was typed. Saves nothing.
pub async fn settings_draft_handler(State(state): State<AppState>, Json(body): Json<SettingsDraftBody>) -> Response {
    api_response(crate::api::settings_draft::draft(state.db.pool(), &body.text, &body.app).await)
}

#[derive(Deserialize)]
pub struct ApplySettingsDraftBody {
    changes: Vec<crate::api::settings_draft::ApplyChange>,
}

/// POST /api/settings/draft/apply — save the drafted changes the owner accepted.
pub async fn apply_settings_draft_handler(
    State(state): State<AppState>,
    Json(body): Json<ApplySettingsDraftBody>,
) -> Response {
    api_response(
        crate::api::settings_draft::apply_draft(state.db.pool(), body.changes)
            .await
            .map(|()| serde_json::json!({ "ok": true })),
    )
}

/// GET /api/settings/capabilities — each thing the assistant can do, on or off.
pub async fn list_capabilities_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::capabilities::list(state.db.pool()).await)
}

#[derive(Deserialize)]
pub struct SetCapabilityBody {
    on: bool,
}

/// PUT /api/settings/capabilities/:id — turn one on or off. Returns them all.
pub async fn set_capability_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<SetCapabilityBody>,
) -> Response {
    api_response(crate::api::capabilities::set(state.db.pool(), &id, body.on).await)
}

#[derive(Deserialize)]
pub struct StylePreviewBody {
    notes: String,
}

/// POST /api/settings/style-preview — a sample reply in these notes' style. Saves nothing.
pub async fn style_preview_handler(State(state): State<AppState>, Json(body): Json<StylePreviewBody>) -> Response {
    api_response(crate::api::style_preview::preview(state.db.pool(), &body.notes).await)
}

/// POST /api/settings/changes/:id/undo — write a change's old value back.
pub async fn undo_settings_change_handler(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    api_response(crate::api::settings_changes::undo(state.db.pool(), id).await.map(|()| serde_json::json!({ "ok": true })))
}

// =============================================================================
// Models API
// =============================================================================

/// List all available models
pub async fn list_models_handler() -> Response {
    api_response(crate::api::models::list_models().await)
}

/// Get a specific model by ID
pub async fn get_model_handler(Path(model_id): Path<String>) -> Response {
    api_response(crate::api::models::get_model(&model_id).await)
}

/// The picker plus the live slot map — what "Virtues default · <model>" needs.
///
/// `/api/models` stays a bare array (the picker's existing contract); this
/// route adds `slots`, so the settings UI can name the model a slot currently
/// resolves to without a second round trip.
pub async fn list_models_with_slots_handler() -> Response {
    api_response(crate::api::models::list_models_with_slots().await)
}

/// Per-stream ingest freshness, worst-first. The signal that was missing when
/// messages, the calendar sync, and finance each went dark unnoticed.
pub async fn stream_health_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::stream_health::stream_health(&state.db).await)
}

pub async fn attention_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::attention::listed(&state.db).await)
}

#[derive(Debug, Deserialize)]
pub struct HideAttention {
    pub key: String,
    /// `later` or `off` (`api::attention::hide_choices`).
    pub how: String,
}

pub async fn hide_attention_handler(
    State(state): State<AppState>,
    Json(req): Json<HideAttention>,
) -> Response {
    api_response(crate::api::attention::hide(&state.db, &req.key, &req.how).await)
}

#[derive(Debug, Deserialize)]
pub struct StreamDaysQuery {
    /// Window length. Twelve weeks by default — long enough to show a rhythm
    /// and a stoppage without the cells becoming unreadably thin.
    #[serde(default)]
    pub days: Option<i64>,
    /// Cut each day in the server's home timezone. Without it days are UTC.
    #[serde(default)]
    pub home: Option<bool>,
}

pub async fn stream_days_handler(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<StreamDaysQuery>,
) -> Response {
    let days = q.days.unwrap_or(84);
    if !q.home.unwrap_or(false) {
        return api_response(crate::api::stream_health::stream_days(&state.db, days).await);
    }
    let zone = home_zone(state.db.pool()).await;
    api_response(crate::api::stream_health::stream_days_in(&state.db, days, zone).await)
}

/// The server's home timezone, or UTC when it is unset or not a zone chrono
/// knows. The same fallback as [`crate::timezone::home_today`].
async fn home_zone(pool: &sqlx::PgPool) -> chrono_tz::Tz {
    crate::timezone::home_timezone_or_utc(pool, chrono::Utc::now().date_naive())
        .await
        .parse()
        .unwrap_or(chrono_tz::UTC)
}

// =============================================================================
// Places API Handlers (Google Places proxy)
// =============================================================================

/// Resolve an autocomplete prediction to coordinates (the phone's "mute a
/// place I have never been" door creates the place from this).
pub async fn places_details_handler(
    State(state): State<AppState>,
    Query(request): Query<crate::api::places::PlaceDetailsRequest>,
) -> Response {
    api_response(crate::api::places::get_place_details(state.db.pool(), request).await)
}

/// Get autocomplete predictions for an address query
pub async fn places_autocomplete_handler(
    State(state): State<AppState>,
    Query(request): Query<crate::api::places::AutocompleteRequest>,
) -> Response {
    match crate::api::places::autocomplete(state.db.pool(), request).await {
        Ok(response) => {
            (StatusCode::OK, Json(response)).into_response()
        }
        Err(e) => error_response(e),
    }
}

// =============================================================================
// Subscription & Billing API Handlers
// =============================================================================

/// GET /api/subscription - Local subscription signal (api_key present?).
///
/// Derived from the credential vault: reports whether an api_key has
/// been claimed on this box. Gating itself is by bearer expiry, not this
/// endpoint — see `crate::api::subscription`.
pub async fn get_subscription_handler(
    State(pool): State<sqlx::PgPool>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Response {
    // `?fresh=1` bypasses the entitlement cache — the UI polls with it while
    // a checkout the owner just opened is in flight.
    let fresh = q.get("fresh").is_some_and(|v| v == "1" || v == "true");
    match crate::api::subscription::get_subscription_status(&pool, fresh).await {
        Ok(data) => (StatusCode::OK, Json(data)).into_response(),
        Err(e) => {
            // NOT a fallback to `active`. It was one, and that turned a blipped
            // vault read into a subscription the owner does not have — the
            // banned "broken query becomes a plausible value" (CLAUDE.md), on
            // the one endpoint whose whole job is to say where they stand.
            // Unknown is a state the UI can render; a lie is not.
            tracing::warn!("subscription status check failed: {e}");
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "unknown",
                    "linked": false,
                    "subscribed": false,
                    "entitlement_known": false,
                    "is_active": false
                })),
            )
                .into_response()
        }
    }
}

/// POST /api/billing/portal - Stripe billing portal.
///
/// The portal belongs to Atlas (which holds the Stripe customer). We read the
/// api_key from the local vault, ask Atlas to mint a Stripe-hosted
/// Customer Portal session, and return its `url` for BillingView to open.
/// Any failure (no api_key yet, inactive subscription, Stripe hiccup)
/// returns a clean `{error, code}` the button renders inline — never a 500.
///
/// `code` exists because the prose cannot carry the branch: three unrelated
/// conditions printed "Couldn't open the billing portal. Try again.", so a
/// screenshot from an owner told us nothing about which one to go fix. The
/// vocabulary is atlas's own codes passed through (`no_subscription`,
/// `subscription_inactive`, `stripe_error`, `invalid_api_key`, `internal`)
/// plus the three failures that never reach atlas:
/// `not_linked`, `vault_unreadable`, `atlas_unreachable`.
pub async fn create_billing_portal_handler(State(pool): State<sqlx::PgPool>) -> Response {
    /// Every refusal is a 200 with prose for the owner and a code for us.
    fn refuse(code: &str, message: &str) -> Response {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "error": message, "code": code })),
        )
            .into_response()
    }
    // The sentence the owner sees when the failure is ours, not theirs — the
    // code beside it is what says which "ours".
    const TRY_AGAIN: &str = "Couldn't open the billing portal. Try again.";

    let api_key = match crate::virtues_api::renew::read_api_key(&pool).await {
        Ok(Some(t)) => t,
        Ok(None) => {
            return refuse(
                "not_linked",
                "Connect your subscription first, then you can manage billing here.",
            );
        }
        Err(e) => {
            tracing::warn!("billing portal [vault_unreadable]: {e}");
            return refuse("vault_unreadable", TRY_AGAIN);
        }
    };

    let atlas_url =
        crate::virtues_api::atlas_url();
    // The box has no stable public URL, so we don't supply a return_url —
    // Atlas defaults it to its own public billing page (where Stripe sends the
    // customer after they click "Return to Virtues").
    let http = crate::http_client::virtues_api_client();

    match crate::virtues_api::renew::fetch_portal_session(&http, &atlas_url, &api_key, "")
        .await
    {
        Ok(crate::virtues_api::renew::PortalSession::Url(url)) => {
            (StatusCode::OK, Json(serde_json::json!({ "url": url }))).into_response()
        }
        // A linked account with no active subscription (free, or lapsed):
        // valid key, nothing to open. Permanent until they subscribe —
        // "try again" would be a lie.
        Ok(crate::virtues_api::renew::PortalSession::NoSubscription { code }) => refuse(
            &code,
            "No active subscription on this account - start one and you can manage billing here.",
        ),
        // atlas answered and refused for its own reason. Its code is the one
        // worth showing: it is the one their logs are keyed on too.
        Ok(crate::virtues_api::renew::PortalSession::Failed { code, status }) => {
            tracing::warn!("billing portal [{code}]: atlas answered {status}");
            refuse(&code, TRY_AGAIN)
        }
        // Never got an answer: DNS, TLS, timeout, or a body we couldn't read.
        Err(e) => {
            tracing::warn!("billing portal [atlas_unreachable]: {e}");
            refuse("atlas_unreachable", TRY_AGAIN)
        }
    }
}

/// GET /api/billing/servers — the servers on this box's account. Same
/// 200-with-`{error, code}` contract as the other billing doors.
pub async fn billing_servers_handler(State(pool): State<sqlx::PgPool>) -> Response {
    let api_key = match crate::virtues_api::renew::read_api_key(&pool).await {
        Ok(Some(t)) => t,
        Ok(None) => {
            return (StatusCode::OK, Json(serde_json::json!({ "servers": [], "unlinked": true }))).into_response()
        }
        Err(e) => {
            tracing::warn!("billing servers [vault_unreadable]: {e}");
            return (StatusCode::OK, Json(serde_json::json!({ "error": "Couldn't list your servers. Try again.", "code": "vault_unreadable" }))).into_response();
        }
    };
    let http = crate::http_client::virtues_api_client();
    match crate::virtues_api::renew::fetch_servers(&http, &crate::virtues_api::atlas_url(), &api_key).await {
        Ok((200, body)) => (StatusCode::OK, Json(body)).into_response(),
        Ok((status, body)) => {
            let code = body["error"]["code"].as_str().unwrap_or("unknown").to_string();
            tracing::warn!("billing servers [{code}]: atlas answered {status}");
            (StatusCode::OK, Json(serde_json::json!({ "error": "Couldn't list your servers. Try again.", "code": code }))).into_response()
        }
        Err(e) => {
            tracing::warn!("billing servers [atlas_unreachable]: {e}");
            (StatusCode::OK, Json(serde_json::json!({ "error": "Couldn't reach the Virtues billing service. Try again.", "code": "atlas_unreachable" }))).into_response()
        }
    }
}

#[derive(serde::Deserialize)]
pub struct RemoveServerBody {
    pub id: String,
}

/// POST /api/billing/servers/remove — stop another server on this account
/// from using it. Owner-proven: it takes a server offline from Virtues AI.
pub async fn remove_billing_server_handler(
    State(state): State<AppState>,
    crate::api::owner_proof::OwnerProven(user): crate::api::owner_proof::OwnerProven,
    Json(body): Json<RemoveServerBody>,
) -> Response {
    let pool = state.db.pool();
    let refuse = |code: &str, message: &str| {
        (StatusCode::OK, Json(serde_json::json!({ "error": message, "code": code }))).into_response()
    };
    let api_key = match crate::virtues_api::renew::read_api_key(pool).await {
        Ok(Some(t)) => t,
        Ok(None) => return refuse("not_linked", "Connect your Virtues account first."),
        Err(e) => {
            tracing::warn!("remove server [vault_unreadable]: {e}");
            return refuse("vault_unreadable", "Couldn't remove that server. Try again.");
        }
    };
    let http = crate::http_client::virtues_api_client();
    match crate::virtues_api::renew::remove_server(&http, &crate::virtues_api::atlas_url(), &api_key, &body.id).await {
        Ok((200, _)) => {
            let detail = serde_json::json!({ "server": body.id.chars().take(12).collect::<String>() });
            crate::api::audit::record(pool, Some(&user.device_id), "server_removed", detail, None, None).await;
            (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response()
        }
        Ok((status, body)) => {
            let code = body["error"]["code"].as_str().unwrap_or("unknown").to_string();
            tracing::warn!("remove server [{code}]: atlas answered {status}");
            let message = if code == "this_server" {
                "That is this server, and a server can't remove itself."
            } else {
                "Couldn't remove that server. Try again."
            };
            refuse(&code, message)
        }
        Err(e) => {
            tracing::warn!("remove server [atlas_unreachable]: {e}");
            refuse("atlas_unreachable", "Couldn't reach the Virtues billing service. Try again.")
        }
    }
}

/// POST /api/account/delete — delete the Virtues account this server is
/// linked to (`virtues_api::delete_account`). Owner-proven: it cancels the
/// subscription and cannot be undone. Same 200-with-`{error, code}` contract
/// as the billing doors.
#[derive(serde::Deserialize, Default)]
pub struct DeleteAccountBody {
    /// The owner chose to delete although banks are connected elsewhere.
    #[serde(default)]
    pub allow_banks: bool,
}

pub async fn delete_account_handler(
    State(state): State<AppState>,
    crate::api::owner_proof::OwnerProven(user): crate::api::owner_proof::OwnerProven,
    body: Option<Json<DeleteAccountBody>>,
) -> Response {
    let allow_banks = body.map(|Json(b)| b.allow_banks).unwrap_or_default();
    use crate::virtues_api::delete_account::{delete, Outcome};
    let pool = state.db.pool();
    let refuse = |code: &str, message: &str| {
        (StatusCode::OK, Json(serde_json::json!({ "error": message, "code": code }))).into_response()
    };
    match delete(pool, allow_banks).await {
        Ok(Outcome::Deleted) => {
            crate::api::audit::record(pool, Some(&user.device_id), "account_deleted", serde_json::json!({}), None, None).await;
            (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response()
        }
        Ok(Outcome::NotLinked) => refuse("not_linked", "This server isn't connected to a Virtues account."),
        Ok(Outcome::BanksKept) => refuse(
            "banks_kept",
            "A bank couldn't be removed yet, so your account wasn't deleted. Try again in a few minutes.",
        ),
        // The app asks whether to delete anyway, naming the count.
        Ok(Outcome::BanksElsewhere(banks)) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "error": "Banks are still connected on another server, so your account wasn't deleted.",
                "code": "banks_elsewhere",
                "banks": banks,
            })),
        )
            .into_response(),
        Ok(Outcome::Failed(code)) if code == "atlas_unreachable" => {
            refuse(&code, "Couldn't reach the Virtues billing service. Try again.")
        }
        Ok(Outcome::Failed(code)) => refuse(&code, "Couldn't delete your account. Try again."),
        Err(e) => {
            tracing::warn!("account deletion failed: {e:#}");
            refuse("internal", "Couldn't delete your account. Try again.")
        }
    }
}

/// POST /api/billing/subscribe — a Stripe Checkout URL for the account this
/// box is linked to. The door for a linked FREE account (0017): the connect
/// flow would start a new device link and mint a second account, and the
/// portal has nothing to open. Same `{url}` / `{error, code}` contract as the
/// portal, for the same reason.
pub async fn subscribe_billing_handler(State(pool): State<sqlx::PgPool>) -> Response {
    fn refuse(code: &str, message: &str) -> Response {
        (StatusCode::OK, Json(serde_json::json!({ "error": message, "code": code }))).into_response()
    }
    const TRY_AGAIN: &str = "Couldn't open checkout. Try again.";

    let api_key = match crate::virtues_api::renew::read_api_key(&pool).await {
        Ok(Some(t)) => t,
        Ok(None) => return refuse("not_linked", "Connect your Virtues account first."),
        Err(e) => {
            tracing::warn!("billing subscribe [vault_unreadable]: {e}");
            return refuse("vault_unreadable", TRY_AGAIN);
        }
    };
    let atlas_url = crate::virtues_api::atlas_url();
    let http = crate::http_client::virtues_api_client();
    match crate::virtues_api::renew::fetch_checkout_session(&http, &atlas_url, &api_key).await {
        Ok(crate::virtues_api::renew::CheckoutSession::Url(url)) => {
            // Whatever we cached is about to be stale; the UI polls fresh.
            crate::api::subscription::invalidate();
            (StatusCode::OK, Json(serde_json::json!({ "url": url }))).into_response()
        }
        Ok(crate::virtues_api::renew::CheckoutSession::AlreadySubscribed) => {
            crate::api::subscription::invalidate();
            refuse("already_subscribed", "This account already has an active subscription.")
        }
        Ok(crate::virtues_api::renew::CheckoutSession::Failed { code, status }) => {
            tracing::warn!("billing subscribe [{code}]: atlas answered {status}");
            refuse(&code, TRY_AGAIN)
        }
        Err(e) => {
            tracing::warn!("billing subscribe [atlas_unreachable]: {e}");
            refuse("atlas_unreachable", TRY_AGAIN)
        }
    }
}

/// GET /api/billing/usage — wallet balance + recent ledger for BillingView.
///
/// Proxies virtues-api `GET /v1/usage` (authenticated with the box's device
/// api_key). Returns `{ balance_micros, month_to_date_micros, expires_at,
/// entries: [{ ts, micros, kind, real_micros }] }`, or a clean `{error}`
/// (never a 500) when not linked / the proxy is unreachable.
pub async fn billing_usage_handler(State(pool): State<sqlx::PgPool>) -> Response {
    // Fully local dev presents `VIRTUES_API_KEY` verbatim (virtues_api::client)
    // and reports itself subscribed (api::subscription), so it counts as linked
    // here too.
    let dev_key = crate::middleware::auth::is_dev()
        && std::env::var("VIRTUES_API_KEY").is_ok_and(|k| !k.is_empty());
    // absent-ok: a vault read that fails is treated as not linked, which shows
    // the connect prompt instead of a balance; the handler never 500s.
    if !dev_key && !crate::virtues_api::renew::has_api_key(&pool).await.unwrap_or(false) {
        return (
            StatusCode::OK,
            Json(serde_json::json!({ "unlinked": true, "error": "Connect your Virtues account to see your balance." })),
        )
            .into_response();
    }
    let client = crate::virtues_api::client::BearerClient::from_env(pool);
    match client.get_json("/v1/usage").await {
        Ok(resp) if resp.is_success() => (StatusCode::OK, Json(resp.body)).into_response(),
        Ok(resp) => {
            tracing::warn!("billing usage: proxy returned {}", resp.status);
            (StatusCode::OK, Json(serde_json::json!({ "error": "Couldn't load your balance. Try again." }))).into_response()
        }
        Err(e) => {
            tracing::warn!("billing usage: proxy call failed: {e}");
            (StatusCode::OK, Json(serde_json::json!({ "error": "Couldn't load your balance. Try again." }))).into_response()
        }
    }
}

/// GET /api/usage/summary — what AI has cost this month, from the box's own
/// call log (`app_ai_calls`, each call priced by the gateway's `usage.cost`).
///
/// Spend since the start of the current UTC month by feature, by model and
/// by day, plus last month to the same point. The cost page adds its month
/// total from these rows, so the total, the chart, the kinds and the call
/// list all come from one log and agree. The balance is the wallet's
/// (`/api/billing/usage`). No egress.
pub async fn usage_summary_handler(State(state): State<AppState>) -> Response {
    use chrono::Datelike;
    let now = chrono::Utc::now();
    let month_start = chrono::NaiveDate::from_ymd_opt(now.year(), now.month(), 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc())
        .unwrap_or(now);

    let pool = state.db.pool();
    // Errors surface. `.unwrap_or_default()` here rendered a broken query as
    // an empty month — a wallet with no spend is a real state, and this made
    // a failure indistinguishable from it (CLAUDE.md, "Do not swallow").
    let by_feature = match crate::api::ai_calls::spend_by_feature(pool, month_start).await {
        Ok(v) => v,
        Err(e) => return error_response(e.into()),
    };
    let by_model = match crate::api::ai_calls::spend_by_model(pool, month_start).await {
        Ok(v) => v,
        Err(e) => return error_response(e.into()),
    };
    // The cost page's chart: each UTC day of this month so far, the same
    // span as the month's total and its kinds. Days with no calls are absent
    // from the rows; the client fills the run.
    let by_day = match crate::api::ai_calls::spend_by_day(pool, month_start).await {
        Ok(v) => v,
        Err(e) => return error_response(e.into()),
    };
    // Last month, to the same point: the fair comparison on the 4th. None
    // when the calendar cannot supply it (the 31st of a month after a 30-day
    // one) — the client then shows no delta rather than a wrong one.
    let prev_start = month_start
        .date_naive()
        .checked_sub_months(chrono::Months::new(1))
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc());
    let prev_same_point = prev_start.and_then(|ps| ps.checked_add_signed(now - month_start));
    let last_month_to_date_micros = match (prev_start, prev_same_point) {
        (Some(a), Some(b)) => match crate::api::ai_calls::wallet_spend_between(pool, a, b).await {
            Ok(v) => Some(v),
            Err(e) => return error_response(e.into()),
        },
        _ => None,
    };

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "month_start": month_start,
            "by_feature": by_feature,
            "by_model": by_model,
            "by_day": by_day,
            "last_month_to_date_micros": last_month_to_date_micros,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct UsageModelsQuery {
    /// How many days, ending with today. One by default.
    #[serde(default)]
    pub days: Option<i64>,
}

/// GET /api/usage/models?days=N: calls per model and role over the last N
/// days, today included, with each day cut in the server's home timezone.
/// That is the span `/api/streams/days?home=true` counts arrivals over, so
/// the Data dashboard's two "today" numbers cover the same hours.
/// `/api/usage/summary` has spend per model for the calendar month, which is
/// the billing page's span.
pub async fn usage_models_handler(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<UsageModelsQuery>,
) -> Response {
    let days = q.days.unwrap_or(1).clamp(1, 365);
    let zone = home_zone(state.db.pool()).await;
    let first = chrono::Utc::now().with_timezone(&zone).date_naive() - chrono::Duration::days(days - 1);
    let (since, _) = crate::api::day_summary::day_bounds(first, Some(zone.name()));
    match crate::api::ai_calls::calls_by_role(state.db.pool(), since).await {
        Ok(v) => (StatusCode::OK, Json(v)).into_response(),
        Err(e) => error_response(e.into()),
    }
}

/// GET /api/telemetry/ai-calls — one page of the AI-call log for the Usage page
/// (the window that was missing when the transcription runaway burned the
/// wallet invisibly). Box-local `app_ai_calls`, newest first.
pub async fn ai_calls_handler(
    State(state): State<AppState>,
    Query(query): Query<crate::api::ai_calls::AiCallsQuery>,
) -> Response {
    match crate::api::ai_calls::list_calls(state.db.pool(), query).await {
        Ok(page) => (StatusCode::OK, Json(page)).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "ai_calls query failed");
            (
                StatusCode::OK,
                Json(crate::api::ai_calls::AiCallPage {
                    items: Vec::new(),
                    total: 0,
                }),
            )
                .into_response()
        }
    }
}

/// POST /api/billing/link/start — begin the device-authorization link flow.
///
/// The web "Connect subscription" button calls this, then opens the returned
/// `verification_uri_complete` and polls `link/status`. The secret device_code
/// stays box-side; only the user-facing bits are returned to the browser.
pub async fn billing_link_start_handler(State(pool): State<sqlx::PgPool>) -> Response {
    let atlas_url =
        crate::virtues_api::atlas_url();
    let http = crate::http_client::virtues_api_client();
    match crate::virtues_api::link::start(&pool, &http, &atlas_url).await {
        Ok(s) => (StatusCode::OK, Json(serde_json::json!(s))).into_response(),
        Err(e) => {
            tracing::warn!("billing link start failed: {e}");
            (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    }
}

/// GET /api/billing/link/status — poll the in-flight link. On `ready` this
/// stores the api_key (atlas registers the device + funds the wallet).
pub async fn billing_link_status_handler(State(pool): State<sqlx::PgPool>) -> Response {
    let atlas_url =
        crate::virtues_api::atlas_url();
    let http = crate::http_client::virtues_api_client();
    match crate::virtues_api::link::poll(&pool, &http, &atlas_url).await {
        Ok(status) => {
            // A fresh link is a new key and possibly a new subscription; the
            // cached entitlement is now about the previous account.
            if status == crate::virtues_api::link::LinkStatus::Ready {
                crate::api::subscription::invalidate();
            }
            (StatusCode::OK, Json(serde_json::json!({ "status": status }))).into_response()
        }
        Err(e) => {
            tracing::warn!("billing link status failed: {e}");
            (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    }
}

// =============================================================================
// Unsplash API Handler
// =============================================================================

/// Search Unsplash photos for cover images
pub async fn unsplash_search_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::unsplash::SearchRequest>,
) -> Response {
    api_response(crate::api::unsplash::search(state.db.pool(), request).await)
}

// ============================================================================
// Update Handlers (Settings → Box)
// ============================================================================

/// GET /api/search/status — Settings → Search.
pub async fn search_status_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::search_status::status(state.db.pool()).await)
}

/// GET /api/system/update — current version, channel, and what's available.
pub async fn update_status_handler() -> Response {
    (StatusCode::OK, Json(crate::api::updates::status().await)).into_response()
}

/// PUT /api/system/update/channel — follow stable or prerelease.
pub async fn set_channel_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::updates::SetChannelRequest>,
) -> Response {
    // Read both before and after the call, not from its result: the channel
    // can change even when the auto-install part then fails.
    let (channel_before, auto_before) = (crate::api::updates::channel_name(), crate::cli::auto_update::enabled());
    let result = crate::api::updates::set_channel(request);
    let (channel_after, auto_after) = (crate::api::updates::channel_name(), crate::cli::auto_update::enabled());
    let pool = state.db.pool();
    if channel_after != channel_before {
        crate::api::settings_changes::record(pool, "update-channel", "update_channel", &serde_json::json!(channel_before), &serde_json::json!(channel_after)).await;
    }
    if auto_after != auto_before {
        crate::api::settings_changes::record(pool, "auto-install", "auto_update", &serde_json::json!(auto_before), &serde_json::json!(auto_after)).await;
    }
    api_response(result)
}

/// POST /api/system/update/apply — start an upgrade.
///
/// 202, not 200: the work has been handed to a transient systemd unit and is
/// still running when this returns. It cannot be otherwise — the upgrade
/// restarts this very process, so a handler that waited for the result would be
/// killed before it could report one. The client's next signal is the
/// connection dropping and coming back.
///
/// Runs it detached and answers immediately for the same reason.
pub async fn apply_update_handler() -> Response {
    match crate::api::updates::apply() {
        Ok(body) => (StatusCode::ACCEPTED, Json(body)).into_response(),
        Err(e) => api_response::<crate::api::updates::ApplyResponse>(Err(e)),
    }
}

/// GET /api/backgrounds — the installed styles, the ones the catalog offers,
/// and any download in progress or failed.
pub async fn backgrounds_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::backgrounds::list(state.db.pool()).await)
}

/// GET /api/backgrounds/downloads — downloads in progress and failed, without
/// the manifests and previews, for a picker following a download.
pub async fn background_downloads_handler() -> Response {
    Json(crate::api::backgrounds::downloads()).into_response()
}

/// POST /api/backgrounds/install/:style — start downloading a style from the
/// catalog. Returns at once; GET /api/backgrounds reports the progress.
pub async fn background_install_handler(State(state): State<AppState>, Path(style): Path<String>) -> Response {
    match crate::api::backgrounds::install(state.db.pool(), &style).await {
        Ok(()) => (StatusCode::ACCEPTED, Json(serde_json::json!({ "style": style }))).into_response(),
        Err(e) => error_response(e),
    }
}

/// GET /api/backgrounds/files/*path — one picture of an installed style, or
/// its loop, streamed in byte ranges (`ranged::file_response`).
/// Cached for a day: a rebuild of a style can rewrite a file in place.
pub async fn background_file_handler(Path(path): Path<String>, req_headers: HeaderMap) -> Response {
    match crate::api::backgrounds::file(&path).await {
        Ok(file) => {
            let headers = HeaderMap::from_iter([
                (header::CONTENT_TYPE, HeaderValue::from_static(file.content_type)),
                (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=86400")),
            ]);
            super::ranged::file_response(&file.path, headers, &req_headers).await
        }
        Err(e) => error_response(e),
    }
}
