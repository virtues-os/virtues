//! Source-connect HTTP handlers.
//!
//! Three thin axum routes that drive the source catalog connect flows. Each
//! handler is ~30–50 lines: validate, call `virtues_helpers::auth::*`,
//! return JSON or 302. No subprocess spawn, no run-row writes.
//!
//! Routes (mounted in `core/src/server/mod.rs`):
//!
//! ```text
//! POST /api/connect/:source_id/start          oauth_start
//! GET  /oauth/callback                        oauth_callback
//! POST /api/connect/:source_id/complete       apikey_complete
//! ```
//!
//! Device pairing (iOS / Mac / sensor) lives at `/api/pair/*` — the unified
//! pair-only flow in `crate::api::pair`. The legacy `/api/pairing/initiate`
//! and `/api/pairing/complete/:id` endpoints were removed in v1; iOS now
//! pairs via `/api/pair/consume` with `kind = "mobile_app"`.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use virtues_helpers::auth::{
    finalize_apikey_credential, finalize_credential, mint_pending_credential, proxy_exchange,
    proxy_url, sign_oauth_state, vault, verify_oauth_state, AuthError, ProxyExchangeResponse,
};
use virtues_helpers::crypto::TokenEncryptor;

use crate::skill_templates::{lookup_source, reconcile_templates, SourceAuth};
use crate::server::webhook::AppState;

// ─────────────────────────────────────────────────────────────────────────────
// Error mapping
// ─────────────────────────────────────────────────────────────────────────────

fn auth_error_response(err: AuthError) -> Response {
    let status = StatusCode::from_u16(err.http_status())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    tracing::warn!(error = %err, status = err.http_status(), "auth handler error");
    (status, Json(serde_json::json!({ "error": err.to_string() }))).into_response()
}

fn bad_request(msg: impl Into<String>) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "error": msg.into() })),
    )
        .into_response()
}

fn not_found(msg: impl Into<String>) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({ "error": msg.into() })),
    )
        .into_response()
}

/// Check that `credential_id` is a sign-in of `source_id` that a reconnect
/// can repair. A disconnected (`revoked`) row cannot be repaired. The owner
/// removed it, the Sources list no longer shows it, and connecting the source
/// again adds a new sign-in. PATCH /api/credentials/:id refuses to re-activate
/// a revoked row by the same rule.
async fn reconnect_target(
    pool: &PgPool,
    credential_id: &str,
    source_id: &str,
) -> std::result::Result<(), Response> {
    let row: Option<(String, String)> = match sqlx::query_as(
        "SELECT key, status FROM credentials WHERE id = $1 AND kind = 'source'",
    )
    .bind(credential_id)
    .fetch_optional(pool)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "credential lookup failed");
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "credential lookup failed" })),
            )
                .into_response());
        }
    };
    match row {
        Some((key, status)) if key == source_id => {
            if status == "revoked" {
                return Err((
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({
                        "error": format!(
                            "This sign-in was disconnected. Connect {} again to add a new one.",
                            source_display_name(source_id)
                        )
                    })),
                )
                    .into_response());
            }
            Ok(())
        }
        _ => Err(not_found(format!("no {source_id} credential {credential_id}"))),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// oauth_start — POST /api/connect/:source_id/start
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct OauthStartRequest {
    /// Reconnecting: the callback repairs this credential in place instead
    /// of adding a second one, so its skills, sync cursors and name carry on.
    /// `None` for a fresh connect, which adds a new row.
    ///
    /// Named like `credential_id` on `/complete`. A released box reads only
    /// `existing_credential_id` and cannot finish a reconnect with it: its
    /// callback updates only a pending row, so it answers 409 for a broken row
    /// once the provider's code is spent, and drops the new tokens for an
    /// active one. The app sends this name instead, which such a box ignores,
    /// and that box adds a new row.
    #[serde(default)]
    pub credential_id: Option<String>,
    /// Where the proxy should send the user's browser after the dance.
    /// Defaults to the canonical `<self>/oauth/callback`.
    #[serde(default)]
    pub return_url: Option<String>,
    /// The Client ID of an app the person created at the vendor, for a source
    /// signed in that way (`own_app`: Spotify's recent plays).
    #[serde(default)]
    pub client_id: Option<String>,
}

/// A sign-in with the person's own app between its start and its callback:
/// the PKCE verifier and the Client ID, keyed by the signed state. Kept in
/// memory because the verifier must never travel with the browser; a server
/// restarted mid-sign-in asks the person to start again.
struct OwnAppPending {
    verifier: String,
    client_id: String,
    started: std::time::Instant,
}

/// How long a started own-app sign-in waits for its callback.
const OWN_APP_PENDING_TTL: std::time::Duration = std::time::Duration::from_secs(15 * 60);

fn own_app_pending() -> &'static std::sync::Mutex<std::collections::HashMap<String, OwnAppPending>> {
    static PENDING: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, OwnAppPending>>> =
        std::sync::OnceLock::new();
    PENDING.get_or_init(Default::default)
}

fn remember_own_app(state: &str, verifier: String, client_id: String) {
    let mut map = own_app_pending().lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, p| p.started.elapsed() < OWN_APP_PENDING_TTL);
    map.insert(state.to_string(), OwnAppPending { verifier, client_id, started: std::time::Instant::now() });
}

fn take_own_app(state: &str) -> Option<OwnAppPending> {
    let mut map = own_app_pending().lock().unwrap_or_else(|e| e.into_inner());
    map.remove(state).filter(|p| p.started.elapsed() < OWN_APP_PENDING_TTL)
}

/// Start a sign-in with the person's own app: remember the verifier and send
/// the browser to the vendor, which returns through virtues-api's bounce
/// route to this box's callback, marked `via=own_app`.
fn start_own_app(
    app: &virtues_helpers::auth::own_app::OwnApp,
    client_id: &str,
    return_url: &str,
    signed_state: &str,
) -> String {
    let (verifier, challenge) = virtues_helpers::auth::own_app::pkce_pair();
    remember_own_app(signed_state, verifier, client_id.to_string());
    let sep = if return_url.contains('?') { '&' } else { '?' };
    let back = format!("{return_url}{sep}via=own_app");
    app.authorize_url(client_id, &challenge, &virtues_helpers::auth::own_app::bounce_state(&back, signed_state))
}

#[derive(Debug, Serialize)]
pub struct OauthStartResponse {
    pub redirect_url: String,
}

pub async fn oauth_start_handler(
    State(state): State<AppState>,
    Path(source_id): Path<String>,
    Json(req): Json<OauthStartRequest>,
) -> Response {
    let Some(source) = lookup_source(&source_id) else {
        return not_found(format!("unknown source: {source_id}"));
    };

    // A source signed in with the person's own app (Spotify's recent plays)
    // goes to the vendor directly; the OAuth proxy is only the way back.
    if let Some(app) = virtues_helpers::auth::own_app::for_source(&source_id) {
        let Some(client_id) = req.client_id.as_deref().map(str::trim).filter(|c| !c.is_empty()) else {
            return bad_request(format!("Paste your {} app's Client ID, then continue.", source.display_name));
        };
        let Some(return_url) = req.return_url.as_deref().filter(|u| u.starts_with("http")) else {
            return bad_request("return_url must be this server's own /oauth/callback address");
        };
        if let Some(id) = &req.credential_id {
            if let Err(response) = reconnect_target(state.db.pool(), id, &source_id).await {
                return response;
            }
        }
        let signed_state = match sign_oauth_state(&source_id, req.credential_id.as_deref()) {
            Ok(s) => s,
            Err(e) => return auth_error_response(e),
        };
        let redirect_url = start_own_app(app, client_id, return_url, &signed_state);
        return (StatusCode::OK, Json(OauthStartResponse { redirect_url })).into_response();
    }

    let start_path = match &source.auth {
        SourceAuth::ViaProxy { start_path } => start_path.as_str(),
        other => {
            return bad_request(format!(
                "source '{source_id}' uses auth.kind = {} — oauth_start only applies to via_proxy",
                other.kind_str()
            ));
        }
    };

    // Check the row before sending the owner to the provider, so a reconnect
    // that cannot repair it fails here and not after they sign in.
    if let Some(id) = &req.credential_id {
        if let Err(response) = reconnect_target(state.db.pool(), id, &source_id).await {
            return response;
        }
    }

    // A new account past the source's limit is refused before any sign-in,
    // whichever way the sign-in would go.
    if let (None, Some(max)) = (&req.credential_id, super::vendor_api::account_limit(&source_id)) {
        let connected: i64 = match sqlx::query_scalar(
            "SELECT count(*) FROM credentials WHERE kind = 'source' AND key = $1 AND status NOT IN ('revoked', 'pending')",
        )
        .bind(&source_id)
        .fetch_one(state.db.pool())
        .await
        {
            Ok(n) => n,
            Err(e) => {
                tracing::error!(error = %e, "credential count failed");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": "credential count failed" })),
                )
                    .into_response();
            }
        };
        if connected >= max {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "error": super::vendor_api::at_limit_message(&source.display_name, max) })),
            )
                .into_response();
        }
    }

    let signed_state = match sign_oauth_state(&source_id, req.credential_id.as_deref()) {
        Ok(s) => s,
        Err(e) => return auth_error_response(e),
    };

    // Google and Outlook: when virtues-api offers its own sign-in, use it.
    // The browser comes back to the same callback, marked `via=api`, and the
    // credential then holds no vendor token (`api::vendor_api`). Otherwise a
    // Google sign-in runs the direct one below, as every other source does.
    // Outlook has no direct sign-in.
    if super::vendor_api::serves(&source_id) {
        if let Some(return_url) = req.return_url.as_deref().filter(|u| u.starts_with("http")) {
            let sep = if return_url.contains('?') { '&' } else { '?' };
            let redirect_uri = format!("{return_url}{sep}via=api&state={}", urlencoding::encode(&signed_state));
            let reconnecting = match &req.credential_id {
                Some(id) => match api_connection_of(state.db.pool(), id, &source_id).await {
                    Ok(connection) => connection,
                    Err(e) => return auth_error_response(e.into()),
                },
                None => None,
            };
            // Remove leftover connections first, so they free their place
            // under virtues-api's account limit and a fresh sign-in is never
            // handed one of them. This needs a live subscription, so during a
            // lapse they stay for a later try.
            if let Err(e) = super::vendor_api::release_stale(state.db.pool()).await {
                tracing::warn!(source_id, error = %e, "could not remove stale connections at virtues-api");
            }
            match super::vendor_api::sign_in_link(state.db.pool(), &source_id, &redirect_uri, reconnecting.as_deref()).await {
                super::vendor_api::SignIn::Link(redirect_url) => {
                    // A leftover connection this source could not remove is
                    // one Truto may hand this sign-in. The callback skips a
                    // stale connection, so the owner's new sign-in would store
                    // nothing, and the next release would delete it. Ask for a
                    // later try instead.
                    match super::vendor_api::stale_set(state.db.pool(), &source_id).await {
                        Ok(left) if left.is_empty() => {}
                        Ok(left) => {
                            tracing::warn!(source_id, left = left.len(), "a stale connection is still at virtues-api; not starting a sign-in");
                            return (
                                StatusCode::CONFLICT,
                                Json(serde_json::json!({
                                    "error": format!(
                                        "Your server is still removing an old {} connection. Try again in a few minutes.",
                                        source.display_name
                                    )
                                })),
                            )
                                .into_response();
                        }
                        Err(e) => return auth_error_response(e.into()),
                    }
                    return (StatusCode::OK, Json(OauthStartResponse { redirect_url })).into_response();
                }
                super::vendor_api::SignIn::Refused(message) => {
                    return (StatusCode::CONFLICT, Json(serde_json::json!({ "error": message }))).into_response();
                }
                super::vendor_api::SignIn::NeedsSubscription if super::vendor_api::only_through_api(&source_id) => {
                    return (
                        StatusCode::CONFLICT,
                        Json(serde_json::json!({
                            "error": format!(
                                "{} needs a Virtues subscription. Renew or start one, then sign in again.",
                                source.display_name
                            )
                        })),
                    )
                        .into_response();
                }
                super::vendor_api::SignIn::NeedsSubscription | super::vendor_api::SignIn::Unavailable => {}
            }
        }
        if super::vendor_api::only_through_api(&source_id) {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "error": format!(
                        "{} can't be connected right now. Check that this server is linked to your Virtues account, then try again.",
                        source.display_name
                    )
                })),
            )
                .into_response();
        }
    }

    // Default return_url: the caller's instance hits its own /oauth/callback.
    // The proxy round-trips it; we don't enforce it server-side because the
    // signed state is what authenticates the callback.
    let return_url = req
        .return_url
        .unwrap_or_else(|| "/oauth/callback".to_string());

    // The proxy hands a provider's tokens only to a server that sends its
    // Virtues key at `/exchange`, so a server that was never linked is
    // refused here, before the owner signs in at the provider for nothing.
    let api_key = match virtues_helpers::auth::read_box_api_key(state.db.pool()).await {
        Ok(Some(key)) => key,
        Ok(None) => {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": format!(
                        "Link this server to your Virtues account to connect {}.",
                        source.display_name
                    )
                })),
            )
                .into_response();
        }
        Err(e) => return auth_error_response(e),
    };
    // Register the connect with the proxy first, so the proxy hands the
    // provider's tokens only to this server (`register_connect`). The browser
    // then carries just the ticket. A proxy that predates `/sessions` answers
    // 404, and the connect falls back to the unregistered link, which the
    // proxy accepts until it sets `OAUTH_REQUIRE_REGISTERED`.
    let ticket = match register_connect(&proxy_url(), start_path, &return_url, &signed_state, &api_key).await {
        Ok(ticket) => Some(ticket),
        Err(e) => {
            tracing::warn!(source_id = %source_id, error = %e, "could not register the connect; using an unregistered link");
            None
        }
    };
    let redirect_url = match ticket {
        Some(ticket) => format!(
            "{proxy}{start}?ticket={ticket}",
            proxy = proxy_url(),
            start = start_path,
            ticket = urlencoding::encode(&ticket),
        ),
        None => format!(
            "{proxy}{start}?return_url={ret}&state={state}",
            proxy = proxy_url(),
            start = start_path,
            ret = urlencoding::encode(&return_url),
            state = urlencoding::encode(&signed_state),
        ),
    };

    (StatusCode::OK, Json(OauthStartResponse { redirect_url })).into_response()
}

/// Register a connect with the OAuth proxy before the owner's browser starts
/// it, and return the ticket the browser carries to `/start`.
///
/// The call is server-to-server and carries the box's key. The proxy ties the
/// session to that key and answers `/exchange` only for it, so an exchange
/// token that reached any other address cannot be spent there. Without this,
/// anyone could send an owner a `/start` link naming their own address.
async fn register_connect(
    proxy: &str,
    start_path: &str,
    return_url: &str,
    signed_state: &str,
    api_key: &str,
) -> anyhow::Result<String> {
    let base = start_path
        .strip_suffix("/start")
        .ok_or_else(|| anyhow::anyhow!("start_path {start_path} does not end in /start"))?;
    let resp = crate::http_client::virtues_api_client()
        .post(format!("{proxy}{base}/sessions"))
        .header("X-Virtues-Api-Key", api_key)
        .timeout(std::time::Duration::from_secs(15))
        .json(&serde_json::json!({ "return_url": return_url, "state": signed_state }))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("proxy unreachable: {}", e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!("proxy answered {status}: {body}");
    }
    let body: serde_json::Value = resp.json().await?;
    body.get("ticket")
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
        .map(String::from)
        .ok_or_else(|| anyhow::anyhow!("proxy answered without a ticket"))
}

// ─────────────────────────────────────────────────────────────────────────────
// oauth_callback — GET /oauth/callback?state=...&exchange_token=...
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct OauthCallbackQuery {
    pub state: String,
    /// Absent whenever the proxy bounced back an `error` instead — a required
    /// field here used to turn every such bounce into an opaque 422 from the
    /// query extractor, before the handler could say what went wrong. Plaid's
    /// Hosted Link makes that a routine path (Plaid redirects on user-cancel
    /// exactly as it does on success), so the error leg has to be first-class.
    #[serde(default)]
    pub exchange_token: Option<String>,
    /// Proxy-side failure code: `connect_cancelled` when the user backed out of
    /// the provider's flow, `token_exchange_failed` / `provider_error` when the
    /// provider itself refused.
    #[serde(default)]
    pub error: Option<String>,
    /// `"native"` when the connect was started from a Tauri shell (Mac/iOS),
    /// where OAuth ran in the system browser. A 302 to `/sources` would strand
    /// the user on a second copy of the app in a browser tab, so we render a
    /// terminal "return to Virtues" page instead. Absent for browser connects.
    #[serde(default)]
    pub shell: Option<String>,
    /// `"1"` when the iOS app opened the sign-in in its sign-in sheet
    /// (`SignInSheet.swift`). The box then sends the sheet to
    /// [`CLOSE_SHEET`], which closes it, instead of showing a page in it.
    #[serde(default)]
    pub sheet: Option<String>,
    /// Where the browser leg's 302 should land instead of the default
    /// `/sources` — a connect started from onboarding must return to the
    /// onboarding screen it left, not dump the person into the app. Set by the
    /// SPA on the return_url; round-trips through the proxy like `shell`.
    /// Local paths only — anything else falls back to `/sources`.
    #[serde(default)]
    pub next: Option<String>,
    /// `"api"` when the sign-in was made through virtues-api
    /// (`api::vendor_api`): there is no exchange token, and the box asks
    /// virtues-api what was connected.
    #[serde(default)]
    pub via: Option<String>,
    /// The vendor's authorization code, for a sign-in made with the person's
    /// own app (`via=own_app`), which this box exchanges itself.
    #[serde(default)]
    pub code: Option<String>,
}

/// Accept only a same-origin absolute path: starts with exactly one `/`
/// (`//host` is scheme-relative and escapes the origin), no scheme, no
/// backslashes. Anything else gets the default.
fn safe_next(next: Option<&str>) -> Option<&str> {
    next.filter(|n| {
        n.starts_with('/') && !n.starts_with("//") && !n.contains('\\') && !n.contains("://")
    })
}

pub async fn oauth_callback_handler(
    State(state): State<AppState>,
    Query(q): Query<OauthCallbackQuery>,
) -> Response {
    let pool = state.db.pool();

    // 1. Verify the signed state (HMAC + expiry).
    let claims = match verify_oauth_state(&q.state) {
        Ok(c) => c,
        Err(e) => return auth_error_response(e),
    };

    let own_app = virtues_helpers::auth::own_app::for_source(&claims.source_id);
    if let (Some("own_app"), Some(app)) = (q.via.as_deref(), own_app) {
        // The person's own app returned through virtues-api's bounce route.
        // Exchange the code here with the verifier only this box holds.
        // The iOS sign-in sheet closes on every outcome, as it does for the
        // proxy's sign-ins; elsewhere the page says what happened.
        let incomplete = |reason: &str| {
            if q.sheet.as_deref() == Some("1") {
                return Redirect::to(CLOSE_SHEET).into_response();
            }
            oauth_incomplete_response(&claims.source_id, reason, q.shell.as_deref(), q.next.as_deref())
        };
        let Some(pending) = take_own_app(&q.state) else {
            return incomplete("sign_in_expired");
        };
        let Some(code) = q.code.as_deref().filter(|c| !c.is_empty()) else {
            let reason = q.error.as_deref().unwrap_or("no_code");
            tracing::info!(source_id = %claims.source_id, reason, "own-app sign-in returned without a code");
            return incomplete(reason);
        };
        let mut grant = match app.exchange_code(&pending.client_id, code, &pending.verifier).await {
            Ok(g) => g,
            Err(e) => {
                tracing::warn!(source_id = %claims.source_id, error = %e, "own-app code exchange failed");
                return incomplete("token_exchange_failed");
            }
        };
        name_the_account(&claims.source_id, &mut grant).await;
        if let Err(e) = store_grant(pool, &claims.source_id, claims.existing_credential_id.as_deref(), &grant).await {
            if q.sheet.as_deref() == Some("1") {
                tracing::warn!(source_id = %claims.source_id, error = %e, "own-app grant could not be stored");
                return Redirect::to(CLOSE_SHEET).into_response();
            }
            return auth_error_response(e);
        }
    } else if q.via.as_deref() == Some("api") && super::vendor_api::serves(&claims.source_id) {
        // The sign-in went through virtues-api. Store what it connected; a
        // sign-in the owner backed out of connected nothing, which is fine.
        if let Err(e) = store_api_connections(pool, &claims.source_id, claims.existing_credential_id.as_deref()).await {
            return auth_error_response(e);
        }
    } else {
        // 1b. The provider leg didn't produce a token. Cancelling is a normal thing
        //     to do, so hand the user back the same way a success does — no
        //     credential is written and nothing is logged as a fault.
        let exchange_token = match (&q.exchange_token, &q.error) {
            (Some(t), _) if !t.is_empty() => t.clone(),
            (_, reason) => {
                let code = reason.as_deref().unwrap_or("no_exchange_token");
                tracing::info!(
                    source_id = %claims.source_id,
                    reason = %code,
                    "oauth callback returned without an exchange token"
                );
                if q.sheet.as_deref() == Some("1") {
                    return Redirect::to(CLOSE_SHEET).into_response();
                }
                return oauth_incomplete_response(
                    &claims.source_id,
                    code,
                    q.shell.as_deref(),
                    q.next.as_deref(),
                );
            }
        };

        // 2. POST the exchange token to the proxy; receive normalized
        //    {secrets, metadata, expires_in, scopes}. The box identifies itself
        //    with its Virtues key, which the proxy requires. `oauth_start`
        //    refuses an unlinked box before the sign-in, so a missing key here
        //    means the box was unlinked mid-connect, and the proxy's 401 says
        //    so. A vault that cannot be read is logged, not treated as absence.
        let api_key = match virtues_helpers::auth::read_box_api_key(pool).await {
            Ok(k) => k,
            Err(e) => {
                tracing::warn!(error = %e, "could not read box api_key for proxy exchange");
                None
            }
        };
        let mut resp = match proxy_exchange(&claims.source_id, &exchange_token, api_key.as_deref()).await {
            Ok(r) => r,
            // The proxy refused the grant for a reason the owner can act on
            // (the plan's limit on linked banks): show it as a connect that
            // did not finish, with that reason, not as a raw error.
            Err(e) if virtues_helpers::auth::proxy_error_code(&e).as_deref() == Some("bank_limit") => {
                if q.sheet.as_deref() == Some("1") {
                    return Redirect::to(CLOSE_SHEET).into_response();
                }
                return oauth_incomplete_response(&claims.source_id, "bank_limit", q.shell.as_deref(), q.next.as_deref());
            }
            Err(e) => return auth_error_response(e),
        };

        // 3. Ask the provider which account the grant is for, when the grant
        //    does not say, so the next step can tell accounts apart.
        name_the_account(&claims.source_id, &mut resp).await;

        // 4. Seal the grant: into the row being reconnected, or a new one.
        if let Err(e) = store_grant(
            pool,
            &claims.source_id,
            claims.existing_credential_id.as_deref(),
            &resp,
        )
        .await
        {
            return auth_error_response(e);
        }
    }

    // 5. Reconcile so per-credential fan-out picks up.
    if let Err(e) = reconcile_templates(pool).await {
        tracing::error!(error = %e, "reconcile after oauth_callback failed");
        // Don't fail the user's redirect — the credential is active; the next
        // reconcile (startup or another callback) will catch up.
    }

    // 6. Hand the browser back. A native (Tauri) connect ran OAuth in the system
    //    browser, so a 302 into `/sources` would leave the user staring at a second
    //    copy of the app in a browser tab with no way back. Render a terminal
    //    success page instead; the app's own focus handler refreshes the source
    //    list when the user switches back to it. Browser connects keep the 302.
    if q.sheet.as_deref() == Some("1") {
        return Redirect::to(CLOSE_SHEET).into_response();
    }
    if claims_shell_is_native(q.shell.as_deref()) {
        return oauth_return_page(&claims.source_id).into_response();
    }
    let base = safe_next(q.next.as_deref()).unwrap_or("/sources");
    let sep = if base.contains('?') { '&' } else { '?' };
    let location = format!("{base}{sep}connected={}", claims.source_id);
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::LOCATION,
        HeaderValue::from_str(&location).unwrap_or(HeaderValue::from_static("/")),
    );
    (StatusCode::FOUND, headers).into_response()
}

/// The virtues-api connection behind a credential of this source, if it has one.
async fn api_connection_of(pool: &PgPool, credential_id: &str, source_id: &str) -> sqlx::Result<Option<String>> {
    let metadata: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT metadata FROM credentials WHERE id = $1 AND kind = 'source' AND key = $2")
            .bind(credential_id)
            .bind(source_id)
            .fetch_optional(pool)
            .await?;
    Ok(metadata.as_ref().and_then(super::vendor_api::connection_id).map(String::from))
}

/// Store what a sign-in through virtues-api connected, and return how many
/// credentials it added or repaired.
///
/// virtues-api lists this account's connections. One no credential names yet
/// is new: it becomes a credential that holds no Google token, only the
/// connection's id in its metadata. A reconnect repairs the row it started
/// from when the address matches, exactly as a direct sign-in does, and a
/// fresh sign-in for an address that already has a credential repairs that
/// one. Either way a credential that held Google's own tokens moves over
/// with its skills and sync cursors. A connection a credential already names is marked active
/// again, which is what reconnecting one that had ended asks for. A connection
/// a credential lists as stale (`vendor_api::STALE_KEY`) is skipped.
async fn store_api_connections(pool: &PgPool, source_id: &str, reconnecting: Option<&str>) -> virtues_helpers::auth::Result<usize> {
    let connections =
        super::vendor_api::connections(pool, source_id).await.map_err(|e| AuthError::Proxy(e.to_string()))?;
    store_connections(pool, source_id, reconnecting, &connections).await
}

/// [`store_api_connections`], given what virtues-api listed.
async fn store_connections(
    pool: &PgPool,
    source_id: &str,
    reconnecting: Option<&str>,
    connections: &[super::vendor_api::Connection],
) -> virtues_helpers::auth::Result<usize> {
    let known: Vec<(String, Option<String>, String, Option<String>)> = sqlx::query_as(
        "SELECT id, metadata->>'api_connection_id', status, metadata->>'email' FROM credentials \
          WHERE kind = 'source' AND key = $1 AND status <> 'revoked'",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    // A connection a credential left behind is not a new sign-in, even while
    // virtues-api still lists it as active.
    let stale = super::vendor_api::stale_set(pool, source_id).await?;
    let mut stored = 0;
    for c in connections.iter().filter(|c| c.status.as_deref() == Some("active") && !stale.contains(&c.id)) {
        let holder = known.iter().find(|(_, conn, _, _)| conn.as_deref() == Some(c.id.as_str()));
        // A credential for the same address that holds Google's own tokens:
        // the owner has signed this account in again, so it moves over
        // rather than gaining a twin that syncs the same mail twice.
        let same_address = || {
            let email = c.email.as_deref()?;
            known
                .iter()
                .find(|(_, conn, _, e)| conn.is_none() && e.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(email)))
                .map(|(id, _, _, _)| id.as_str())
        };
        let target = match holder {
            // Already stored and working: nothing to do.
            Some((_, _, status, _)) if status == "active" => continue,
            Some((id, _, _, _)) => Some(id.as_str()),
            None => reconnecting.or_else(same_address),
        };
        // The repair compares addresses exactly. Where the row's address is
        // this one in other letter case, keep the row's spelling.
        let email = target
            .and_then(|id| known.iter().find(|(k, _, _, _)| k == id))
            .and_then(|(_, _, _, e)| e.as_deref())
            .filter(|e| c.email.as_deref().is_some_and(|new| new.eq_ignore_ascii_case(e)))
            .or(c.email.as_deref());
        let grant = ProxyExchangeResponse {
            // No vendor token is kept here; virtues-api reaches the vendor.
            secrets: serde_json::json!({}),
            metadata: serde_json::json!({
                "email": email,
                super::vendor_api::CONNECTION_KEY: c.id,
                "granted_scopes": c.scope,
            }),
            expires_in: None,
            scopes: None,
        };
        store_grant(pool, source_id, target, &grant).await?;
        stored += 1;
    }
    Ok(stored)
}

/// Store the grant the proxy exchanged and return its credential id. A
/// reconnect repairs the row it was started from, and so does a fresh connect
/// to an account a row already holds ([`holder_of_account`]). Any other fresh
/// connect adds a new row. So does a reconnect whose row was deleted or
/// disconnected while the owner was at the provider, so the sign-in they just
/// finished is kept, and one where the owner signed in to a different account
/// than the row's.
async fn store_grant(
    pool: &PgPool,
    source_id: &str,
    reconnecting: Option<&str>,
    grant: &ProxyExchangeResponse,
) -> virtues_helpers::auth::Result<String> {
    let holder = match reconnecting {
        Some(_) => None,
        None => holder_of_account(pool, source_id, grant).await?,
    };
    if let Some(id) = reconnecting.or(holder.as_deref()) {
        if !same_account(pool, id, grant).await? {
            tracing::info!(
                credential_id = id,
                source_id,
                "the reconnect signed in to a different account; adding a new credential"
            );
        } else if vault::reauth_credential(
            pool,
            id,
            source_id,
            &grant.secrets,
            Some(&repair_metadata(pool, id, grant).await?),
            grant.expires_in,
        )
        .await?
        {
            return Ok(id.to_string());
        } else {
            tracing::info!(
                credential_id = id,
                source_id,
                "the credential being reconnected is gone or disconnected; adding a new one"
            );
        }
    }

    // Default name = whatever identifies this particular connection: the
    // account's email ([`name_the_account`]), or the proxy's `display_name`
    // (Plaid puts the bank's name there, because "Plaid account" tells the
    // user nothing once they've connected three of them).
    // Both keys are generic on purpose; core stays provider-agnostic.
    let default_name = grant
        .metadata
        .get("email")
        .or_else(|| grant.metadata.get("display_name"))
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            lookup_source(source_id)
                .map(|s| format!("{} account", s.display_name))
                .unwrap_or_else(|| "Connected account".to_string())
        });
    let id = mint_pending_credential(pool, source_id, &default_name).await?;
    // UPDATE … WHERE status = 'pending', so a second callback is a no-op.
    finalize_credential(pool, &id, &grant.secrets, &grant.metadata, grant.expires_in).await?;
    Ok(id)
}

/// The provider account a grant was made for, where it names one: a Strava
/// athlete, a Plaid item or a Notion workspace from the proxy, or the
/// account's `email`, which the box looks up for a Google grant
/// ([`name_the_account`]). A Google row stored without an address, before
/// the box looked addresses up or after a lookup failed, names no account.
fn grant_account(secrets: &serde_json::Value, metadata: &serde_json::Value) -> Option<String> {
    [
        metadata.pointer("/athlete/id"),
        metadata.pointer("/item_id"),
        secrets.pointer("/workspace_id"),
        metadata.pointer("/email"),
    ]
    .into_iter()
    .flatten()
    .find(|v| !v.is_null())
    .map(|v| v.to_string())
}

/// Whether a reconnect's grant is for the account the row already holds.
/// Repairing the row with another account's grant would sync that account's
/// data under the row's name and from its cursors, so that grant becomes a
/// sign-in of its own. When the grant or the row names no account, the grant
/// repairs the row.
async fn same_account(
    pool: &PgPool,
    credential_id: &str,
    grant: &ProxyExchangeResponse,
) -> virtues_helpers::auth::Result<bool> {
    let Some(new) = grant_account(&grant.secrets, &grant.metadata) else {
        return Ok(true);
    };
    // A row that is gone passes here and then fails the repair, which adds a
    // new row. A row that names no account is repaired.
    Ok(stored_account(pool, credential_id).await?.map_or(true, |old| old == new))
}

/// The credential of this source that already holds the account a fresh
/// sign-in is for, if one does. Signing in to an account the box has
/// connected repairs that row, keeping its skills and sync cursors, instead
/// of adding a twin that syncs the same data twice. The owner can reach a
/// fresh sign-in for an account they have: a Google account connected
/// through virtues-api still shows as working for a few days after a
/// subscription lapses (`vendor_api::MARK_AFTER_DAYS`), and the button the
/// Sources page offers then is the one that adds an account.
async fn holder_of_account(
    pool: &PgPool,
    source_id: &str,
    grant: &ProxyExchangeResponse,
) -> virtues_helpers::auth::Result<Option<String>> {
    let Some(new) = grant_account(&grant.secrets, &grant.metadata) else {
        return Ok(None);
    };
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM credentials \
          WHERE kind = 'source' AND key = $1 AND status NOT IN ('revoked', 'pending') \
          ORDER BY created_at",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    for id in ids {
        if stored_account(pool, &id).await?.is_some_and(|old| old == new) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// The account a stored credential names ([`grant_account`]), or `None` when
/// the row is gone or names none.
async fn stored_account(pool: &PgPool, credential_id: &str) -> virtues_helpers::auth::Result<Option<String>> {
    let row: Option<(serde_json::Value, String)> = sqlx::query_as(
        "SELECT metadata, secrets_ciphertext FROM credentials WHERE id = $1 AND kind = 'source'",
    )
    .bind(credential_id)
    .fetch_optional(pool)
    .await?;
    let Some((metadata, ciphertext)) = row else {
        return Ok(None);
    };
    // Decrypted here rather than through `read_credential_secrets`, because
    // this comparison is not a use and must not set `last_seen_at` on a row
    // that may stay broken.
    let opened: virtues_helpers::auth::Result<serde_json::Value> = TokenEncryptor::from_env()?
        .decrypt(&ciphertext)
        .map_err(AuthError::from)
        .and_then(|plaintext| Ok(serde_json::from_str(&plaintext)?));
    let secrets = match opened {
        Ok(secrets) => secrets,
        // Secrets that no longer open, such as ones sealed under another key
        // before a restore, are one thing a reconnect repairs. The metadata
        // decides alone.
        Err(e) => {
            tracing::warn!(credential_id, error = %e, "could not open a stored credential to read its account");
            serde_json::Value::Null
        }
    };
    Ok(grant_account(&secrets, &metadata))
}

/// The metadata a reconnect stores in the row it repairs. A grant replaces
/// the row's metadata, with two things carried over:
///
/// - A grant that names no account keeps the `email` the row had. A Google
///   grant names none when the box could not look its address up. Without
///   the address the row would name no account from then on, and every later
///   reconnect would repair it, whichever account the owner signed in to.
/// - A connection at virtues-api the row used, or listed as stale, and the
///   grant does not use is kept under `vendor_api::STALE_KEY`. A direct
///   sign-in after a lapse leaves the old connection's grant at virtues-api,
///   which removes it only for a live subscription.
async fn repair_metadata(
    pool: &PgPool,
    credential_id: &str,
    grant: &ProxyExchangeResponse,
) -> virtues_helpers::auth::Result<serde_json::Value> {
    let mut metadata = grant.metadata.clone();
    // `None` when the row is gone, which the repair then reports.
    let old: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT metadata FROM credentials WHERE id = $1 AND kind = 'source'")
            .bind(credential_id)
            .fetch_optional(pool)
            .await?;
    let Some(old) = old else { return Ok(metadata) };
    let stale = super::vendor_api::stale_after_repair(&old, &metadata);
    let email = old.get("email").filter(|e| !e.is_null()).cloned();
    let names_account = grant_account(&grant.secrets, &grant.metadata).is_some();
    if let Some(fields) = metadata.as_object_mut() {
        if let (false, Some(email)) = (names_account, email) {
            fields.insert("email".to_string(), email);
        }
        if !stale.is_empty() {
            fields.insert(super::vendor_api::STALE_KEY.to_string(), serde_json::json!(stale));
        }
    }
    Ok(metadata)
}

/// Name the account of a grant that arrives naming none, for a source that
/// has a way to ask. The proxy hands a Google grant over with its tokens and
/// scopes only, so the box asks Google for the account's address with the
/// grant's own access token. The address goes into the metadata as `email`,
/// where [`grant_account`] finds it: a reconnect to another account then
/// adds a row of its own, and a new row is named by the address. When every
/// lookup fails, the grant is stored as it arrived, naming no account, and a
/// reconnect repairs the row it was started from.
async fn name_the_account(source_id: &str, grant: &mut ProxyExchangeResponse) {
    let lookups = account_lookup::lookups_for(source_id);
    if lookups.is_empty() {
        return;
    }
    if let Some(client) = account_lookup::client() {
        name_the_account_with(client, lookups, grant).await;
    }
}

/// [`name_the_account`] with the client and lookups given.
async fn name_the_account_with(
    client: &reqwest::Client,
    lookups: &[account_lookup::Lookup<'_>],
    grant: &mut ProxyExchangeResponse,
) {
    if grant_account(&grant.secrets, &grant.metadata).is_some() {
        return;
    }
    let Some(access_token) = grant.secrets.get("access_token").and_then(|v| v.as_str()) else {
        return;
    };
    let Some(email) = account_lookup::account_email(client, lookups, access_token).await else {
        return;
    };
    if grant.metadata.is_null() {
        grant.metadata = serde_json::json!({});
    }
    if let Some(fields) = grant.metadata.as_object_mut() {
        fields.insert("email".to_string(), serde_json::Value::String(email));
    }
}

/// Asking a provider which account a grant was made for, when the grant does
/// not say. The proxy hands a Google grant to the box with its tokens and
/// scopes only, so the box asks Google for the account's address itself, with
/// the grant's own access token, and the read of the owner's mail profile
/// or calendar runs on the box.
mod account_lookup {
    use std::sync::OnceLock;
    use std::time::Duration;

    /// One place a provider answers with the account's address: a URL to GET
    /// with the grant's access token, a JSON pointer to the address in the
    /// answer, and what kind of name that is.
    #[derive(Debug, Clone, Copy)]
    pub(super) struct Lookup<'a> {
        pub url: &'a str,
        pub pointer: &'a str,
        pub shape: Shape,
    }

    /// What a lookup's answer names the account by.
    #[derive(Debug, Clone, Copy)]
    pub(super) enum Shape {
        /// An email address. A value without an `@` is not one, so the next
        /// lookup is tried. Lowercased, since providers ignore its case.
        Email,
        /// A handle, kept as `@handle` in lowercase, since providers ignore
        /// its case.
        Handle,
        /// An account id, kept as the provider wrote it.
        Id,
    }

    /// Google's lookups, in order, one under each scope the grant asks for:
    /// Gmail's profile under `gmail.modify`, and the primary calendar, whose
    /// id is the account's address, under `calendar.readonly`. The owner can
    /// untick either on the consent screen, and whichever scope they keep
    /// names the account.
    // TODO(2026-10-28): migrate these into the google [[source]] entry in
    // skills/sources.toml, so core reads them from the catalog and holds no
    // provider's URLs (tools/arch-lint.sh, lint 1).
    const GOOGLE: &[Lookup<'static>] = &[
        Lookup {
            url: "https://gmail.googleapis.com/gmail/v1/users/me/profile",
            pointer: "/emailAddress",
            shape: Shape::Email,
        },
        Lookup {
            url: "https://www.googleapis.com/calendar/v3/calendars/primary",
            pointer: "/id",
            shape: Shape::Email,
        },
    ];

    /// Spotify names the account by its user id, which `/me` returns without
    /// any scope beyond the sign-in itself.
    const SPOTIFY: &[Lookup<'static>] =
        &[Lookup { url: "https://api.spotify.com/v1/me", pointer: "/id", shape: Shape::Id }];

    /// X names the account by its handle, from `/2/users/me` under
    /// `users.read`. X bills reads to Virtues' app, and this is one read per
    /// sign-in.
    const X: &[Lookup<'static>] =
        &[Lookup { url: "https://api.x.com/2/users/me", pointer: "/data/username", shape: Shape::Handle }];

    /// The lookups for a source whose grants arrive naming no account. Empty
    /// for every other source.
    pub(super) fn lookups_for(source_id: &str) -> &'static [Lookup<'static>] {
        match source_id {
            "google" => GOOGLE,
            "spotify" => SPOTIFY,
            "x" => X,
            _ => &[],
        }
    }

    /// How long each lookup may take. The owner is waiting on the sign-in
    /// redirect while it runs, and the grant works without the address.
    const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

    /// The client the lookups use, built once from the box's rooted builder,
    /// which every outbound HTTPS client starts from. `None` when it cannot
    /// be built, which skips the lookups.
    pub(super) fn client() -> Option<&'static reqwest::Client> {
        static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
        CLIENT
            .get_or_init(|| {
                match crate::http_client::base_builder()
                    .connect_timeout(LOOKUP_TIMEOUT)
                    .timeout(LOOKUP_TIMEOUT)
                    .build()
                {
                    Ok(client) => Some(client),
                    Err(e) => {
                        tracing::warn!(error = %e, "could not build the account lookup client");
                        None
                    }
                }
            })
            .as_ref()
    }

    /// Why one lookup named no account.
    enum Failure {
        /// The provider answered without an address, usually by refusing a
        /// scope the owner unticked. The next lookup may still name it.
        NoAddress(String),
        /// The request got no answer: no connection, or the timeout ran out.
        /// The next lookup would wait on the same network.
        NoAnswer(String),
    }

    /// The name of the account `access_token` was granted for (an address,
    /// a handle or an id, by the lookup's [`Shape`]), from the first lookup
    /// that answers with one. The box compares it as a plain string, which is
    /// why addresses and handles are lowercased. A lookup that gets no answer stops the
    /// rest, so the owner waits on the redirect for one timeout at most.
    /// `None` leaves the grant naming no account. The log line names each
    /// lookup and its reason, never the token or the answer.
    pub(super) async fn account_email(
        client: &reqwest::Client,
        lookups: &[Lookup<'_>],
        access_token: &str,
    ) -> Option<String> {
        let mut failures = Vec::new();
        for lookup in lookups {
            match ask(client, lookup, access_token).await {
                Ok(email) => return Some(email),
                Err(Failure::NoAddress(reason)) => failures.push(format!("{}: {reason}", lookup.url)),
                Err(Failure::NoAnswer(reason)) => {
                    failures.push(format!("{}: {reason}", lookup.url));
                    break;
                }
            }
        }
        tracing::warn!(?failures, "no lookup named the grant's account; it is stored without an address");
        None
    }

    async fn ask(client: &reqwest::Client, lookup: &Lookup<'_>, access_token: &str) -> Result<String, Failure> {
        let resp = client
            .get(lookup.url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| Failure::NoAnswer(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Failure::NoAddress(format!("status {status}")));
        }
        let answer: serde_json::Value = resp
            .json()
            .await
            .map_err(|_| Failure::NoAddress("the answer was not JSON".to_string()))?;
        let raw = answer
            .pointer(lookup.pointer)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        name_from(raw, lookup.shape).ok_or_else(|| Failure::NoAddress("the answer had no address".to_string()))
    }

    /// The account name a lookup's raw answer gives, by its shape.
    pub(super) fn name_from(raw: Option<&str>, shape: Shape) -> Option<String> {
        let raw = raw?;
        match shape {
            Shape::Email => raw.contains('@').then(|| raw.to_lowercase()),
            Shape::Handle => {
                let handle = raw.trim_start_matches('@');
                (!handle.is_empty()).then(|| format!("@{}", handle.to_lowercase()))
            }
            Shape::Id => Some(raw.to_string()),
        }
    }
}

/// Sending the iOS app's sign-in sheet here closes it. Only the sheet
/// listens for this scheme, so it carries nothing; the app reloads its
/// sources when the sheet closes.
const CLOSE_SHEET: &str = "virtues-signin://done";

fn claims_shell_is_native(shell: Option<&str>) -> bool {
    shell == Some("native")
}

/// The connect ended without a credential. Mirrors the success path's two
/// shells: a terminal page for native (the system browser has nowhere to go),
/// a 302 back into the app for browser connects. Never an HTTP error — the
/// user didn't do anything wrong, and most of the time they simply cancelled.
fn oauth_incomplete_response(
    source_id: &str,
    reason: &str,
    shell: Option<&str>,
    next: Option<&str>,
) -> Response {
    if claims_shell_is_native(shell) {
        let source = source_display_name(source_id);
        let (heading, detail) = if reason == "connect_cancelled" {
            (
                format!("{source} wasn't connected"),
                "You closed the connection flow before it finished. You can close this tab and try again from Virtues.",
            )
        } else if reason == "bank_limit" {
            (
                "You've linked the most banks a subscription covers".to_string(),
                "A subscription covers 10 linked banks. Remove one in Sources, then add this one again.",
            )
        } else {
            (
                format!("Couldn't finish connecting {source}"),
                "Nothing was connected. You can close this tab and try again from Virtues.",
            )
        };
        return terminal_page("Not connected — Virtues", "—", &heading, detail);
    }
    let base = safe_next(next).unwrap_or("/sources");
    let sep = if base.contains('?') { '&' } else { '?' };
    let location = format!(
        "{base}{sep}source={}&error={}",
        urlencoding::encode(source_id),
        urlencoding::encode(reason)
    );
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::LOCATION,
        HeaderValue::from_str(&location).unwrap_or(HeaderValue::from_static("/sources")),
    );
    (StatusCode::FOUND, headers).into_response()
}

/// Terminal page shown after a native-shell OAuth connect finishes in the system
/// browser. Self-contained (no asset deps, CSP-safe) so it renders anywhere.
fn oauth_return_page(source_id: &str) -> Response {
    let heading = format!("{} connected", source_display_name(source_id));
    terminal_page(
        "Connected — Virtues",
        "✓",
        &heading,
        "You can close this tab and return to Virtues.",
    )
}

fn source_display_name(source_id: &str) -> String {
    lookup_source(source_id)
        .map(|s| s.display_name.to_string())
        .unwrap_or_else(|| "Your account".to_string())
}

fn terminal_page(title: &str, mark: &str, heading: &str, detail: &str) -> Response {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (title, heading, detail) = (esc(title), esc(heading), esc(detail));
    let body = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <meta name="referrer" content="no-referrer">
  <title>{title}</title>
  <style>
    body {{ font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto,
            "Helvetica Neue", Arial, sans-serif; max-width: 480px; margin: 0 auto;
            padding: 64px 24px; color: #1f2937; background: #f9fafb; line-height: 1.5;
            text-align: center; }}
    .mark {{ font-size: 40px; line-height: 1; margin-bottom: 16px; }}
    h1 {{ font-size: 22px; margin: 0 0 8px; }}
    p  {{ font-size: 15px; color: #4b5563; margin: 0; }}
  </style>
</head>
<body>
  <div class="mark">{mark}</div>
  <h1>{heading}</h1>
  <p>{detail}</p>
</body>
</html>"#,
    );
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        body,
    )
        .into_response()
}

// ─────────────────────────────────────────────────────────────────────────────
// apikey_complete — POST /api/connect/:source_id/complete
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ApiKeyCompleteRequest {
    pub name: String,
    /// Field values the form collected. `{"token": "..."}` for single-field;
    /// `{"key1": "...", "key2": "..."}` for multi-field connectors.
    pub fields: serde_json::Value,
    /// Reconnecting: replace this credential's secrets rather than add a
    /// second one, so its skills, history and name carry on and the broken
    /// row does not linger beside a new one.
    #[serde(default)]
    pub credential_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ApiKeyCompleteResponse {
    pub credential_id: String,
}

pub async fn apikey_complete_handler(
    State(state): State<AppState>,
    Path(source_id): Path<String>,
    Json(req): Json<ApiKeyCompleteRequest>,
) -> Response {
    let pool = state.db.pool();

    let Some(source) = lookup_source(&source_id) else {
        return not_found(format!("unknown source: {source_id}"));
    };

    store_key_credential(pool, &source, &req.name, req.fields, req.credential_id.as_deref()).await
}

/// Check the fields of an `api_key` source and keep them as a credential, a
/// new one or `credential_id`'s replacement. Answers 201 with its id.
async fn store_key_credential(
    pool: &PgPool,
    source: &crate::skill_templates::Source,
    name: &str,
    mut fields: serde_json::Value,
    credential_id: Option<&str>,
) -> Response {
    let source_id = source.id.as_str();
    let expected_fields = match &source.auth {
        SourceAuth::ApiKey { fields } => fields,
        other => {
            return bad_request(format!(
                "source '{source_id}' uses auth.kind = {} — apikey_complete only applies to api_key",
                other.kind_str()
            ));
        }
    };

    // Validate that every declared field has a non-empty string value.
    let Some(obj) = fields.as_object() else {
        return bad_request("`fields` must be a JSON object");
    };
    for field in expected_fields {
        match obj.get(field).and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => {}
            _ => {
                return bad_request(format!("missing or empty field: {field}"));
            }
        }
    }

    // A sign-in through the app also sends `jar`, the whole session.
    crate::credentials::jar::clean(&mut fields);
    let expires_at = source
        .login
        .as_ref()
        .and_then(|l| crate::credentials::jar::login_expiry(&fields, &l.cookies));

    let credential_id = match credential_id {
        Some(existing) => {
            if let Err(response) = reconnect_target(pool, existing, source_id).await {
                return response;
            }
            match vault::reauth_credential(pool, existing, source_id, &fields, None, None).await {
                Ok(true) => existing.to_string(),
                // Disconnected or removed since the check above.
                Ok(false) => {
                    return auth_error_response(AuthError::Conflict(format!(
                        "credential {existing} was disconnected"
                    )))
                }
                Err(e) => return auth_error_response(e),
            }
        }
        None => match finalize_apikey_credential(pool, source_id, name, &fields).await {
            Ok(id) => id,
            Err(e) => return auth_error_response(e),
        },
    };

    // Set or clear, so a reconnect without a date does not keep the old one.
    if let Err(e) = vault::set_credential_expiry(pool, &credential_id, expires_at).await {
        return auth_error_response(e);
    }

    // Reconcile so per-credential fan-out picks up (e.g. MCP server actions).
    if let Err(e) = reconcile_templates(pool).await {
        tracing::error!(error = %e, "reconcile after apikey_complete failed");
    }

    (
        StatusCode::CREATED,
        Json(ApiKeyCompleteResponse { credential_id }),
    )
        .into_response()
}

// ─────────────────────────────────────────────────────────────────────────────
// Sign-in in the server's browser — GET/POST /api/connect/:source_id/browser
// ─────────────────────────────────────────────────────────────────────────────
//
// A source that signs in on its website (`login` in the catalog: Instagram)
// can be signed in from the server's own browser, which the owner uses
// through the live view (`chromium::view`). The app opens the login page
// there and asks GET until `signed_in`, then POSTs, and the server keeps the
// browser's cookies as the credential. The cookies never reach the app.

#[derive(Debug, Serialize)]
pub struct BrowserSignInState {
    /// The server can show its browser, so the owner can sign in there.
    pub available: bool,
    /// Every cookie that means "logged in" is set in the browser.
    pub signed_in: bool,
}

#[derive(Debug, Deserialize, Default)]
pub struct BrowserSignInRequest {
    /// Signing in again for this credential: its secrets are replaced.
    #[serde(default)]
    pub credential_id: Option<String>,
}

fn browser_unavailable(msg: impl Into<String>) -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

/// Every cookie that means "logged in" is in `jar`, with a value.
fn jar_signed_in(jar: &[serde_json::Value], login_cookies: &[String]) -> bool {
    !login_cookies.is_empty()
        && login_cookies.iter().all(|n| {
            jar.iter().any(|c| c["name"].as_str() == Some(n) && c["value"].as_str().is_some_and(|v| !v.is_empty()))
        })
}

/// The `api_key` fields a sign-in fills, as the app's connect form fills them
/// from a login window (`fieldsFromJar` in ApiKeyConnectModal.svelte).
fn fields_from_jar(login: &crate::skill_templates::SourceLogin, jar: Vec<serde_json::Value>, user_agent: Option<String>) -> serde_json::Value {
    let value = |n: &str| jar.iter().find(|c| c["name"].as_str() == Some(n)).and_then(|c| c["value"].as_str()).unwrap_or("").to_string();
    let mut fields = serde_json::Map::new();
    match &login.jar_field {
        Some(field) => {
            let header = jar
                .iter()
                .filter_map(|c| Some(format!("{}={}", c["name"].as_str()?, c["value"].as_str()?)))
                .collect::<Vec<_>>()
                .join("; ");
            fields.insert(field.clone(), header.into());
        }
        None => {
            for n in &login.cookies {
                fields.insert(n.clone(), value(n).into());
            }
        }
    }
    if let Some(agent) = user_agent {
        fields.insert("user_agent".into(), agent.into());
    }
    fields.insert("jar".into(), jar.into());
    serde_json::Value::Object(fields)
}

fn login_of(source_id: &str) -> Result<(crate::skill_templates::Source, crate::skill_templates::SourceLogin), Response> {
    let Some(source) = lookup_source(source_id) else {
        return Err(not_found(format!("unknown source: {source_id}")));
    };
    let Some(login) = source.login.clone() else {
        return Err(bad_request(format!("{} does not sign in on its website.", source.display_name)));
    };
    Ok((source, login))
}

pub async fn browser_signin_state_handler(Path(source_id): Path<String>) -> Response {
    let (_, login) = match login_of(&source_id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if !crate::chromium::view::can_view() {
        return Json(BrowserSignInState { available: false, signed_in: false }).into_response();
    }
    match crate::chromium::site_session(&login.url, &login.domains).await {
        Ok((jar, _)) => Json(BrowserSignInState { available: true, signed_in: jar_signed_in(&jar, &login.cookies) }).into_response(),
        Err(e) => browser_unavailable(e),
    }
}

pub async fn browser_signin_handler(
    State(state): State<AppState>,
    Path(source_id): Path<String>,
    body: Option<Json<BrowserSignInRequest>>,
) -> Response {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let (source, login) = match login_of(&source_id) {
        Ok(found) => found,
        Err(response) => return response,
    };
    if !crate::chromium::view::can_view() {
        return browser_unavailable("This server cannot show its browser, so you can't sign in there.");
    }
    let (jar, agent) = match crate::chromium::site_session(&login.url, &login.domains).await {
        Ok(session) => session,
        Err(e) => return browser_unavailable(e),
    };
    if !jar_signed_in(&jar, &login.cookies) {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": format!("You aren't signed in to {} in your server's browser yet. Sign in there, then try again.", source.display_name)
            })),
        )
            .into_response();
    }
    let fields = fields_from_jar(&login, jar, agent);
    store_key_credential(state.db.pool(), &source, &source.display_name, fields, req.credential_id.as_deref()).await
}

#[cfg(test)]
mod browser_signin_tests {
    use super::*;
    use crate::skill_templates::SourceLogin;
    use serde_json::json;

    fn login(jar_field: Option<&str>) -> SourceLogin {
        SourceLogin {
            url: "https://www.example.com/login".into(),
            cookies: vec!["sessionid".into(), "ds_user_id".into()],
            jar_field: jar_field.map(str::to_string),
            domains: vec![],
        }
    }

    fn jar() -> Vec<serde_json::Value> {
        vec![
            json!({"name": "sessionid", "value": "s-example", "domain": "example.com"}),
            json!({"name": "ds_user_id", "value": "42", "domain": "example.com"}),
            json!({"name": "csrftoken", "value": "c-example", "domain": "example.com"}),
        ]
    }

    #[test]
    fn signed_in_needs_every_login_cookie_with_a_value() {
        let l = login(None);
        assert!(jar_signed_in(&jar(), &l.cookies));
        let mut partial = jar();
        partial[1]["value"] = json!("");
        assert!(!jar_signed_in(&partial, &l.cookies));
        assert!(!jar_signed_in(&jar()[2..], &l.cookies));
        assert!(!jar_signed_in(&jar(), &[]));
    }

    #[test]
    fn a_jar_field_gets_the_whole_jar_as_a_header() {
        let f = fields_from_jar(&login(Some("cookies")), jar(), Some("Agent/1".into()));
        assert_eq!(f["cookies"], "sessionid=s-example; ds_user_id=42; csrftoken=c-example");
        assert_eq!(f["user_agent"], "Agent/1");
        assert_eq!(f["jar"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn without_a_jar_field_each_login_cookie_is_a_field() {
        let f = fields_from_jar(&login(None), jar(), None);
        assert_eq!(f["sessionid"], "s-example");
        assert_eq!(f["ds_user_id"], "42");
        assert!(f.get("csrftoken").is_none());
        assert!(f.get("user_agent").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::ensure_test_key;
    use virtues_helpers::auth::{mark_credential_status, read_credential_secrets, CredentialStatus};

    fn grant(access_token: &str, expires_in: Option<i64>) -> ProxyExchangeResponse {
        ProxyExchangeResponse {
            secrets: serde_json::json!({ "access_token": access_token, "refresh_token": "rt-example" }),
            metadata: serde_json::json!({ "granted_scopes": "calendar.readonly" }),
            expires_in,
            scopes: None,
        }
    }

    /// A Strava grant, which names its athlete.
    fn athlete_grant(access_token: &str, athlete_id: i64) -> ProxyExchangeResponse {
        ProxyExchangeResponse {
            secrets: serde_json::json!({ "access_token": access_token, "refresh_token": "rt-example" }),
            metadata: serde_json::json!({ "athlete": { "id": athlete_id, "firstname": "Nick" } }),
            expires_in: Some(21600),
            scopes: None,
        }
    }

    /// A Google grant with the account address the box looked up, or none
    /// when its lookup failed.
    fn email_grant(access_token: &str, email: Option<&str>) -> ProxyExchangeResponse {
        let mut grant = grant(access_token, Some(3600));
        if let Some(email) = email {
            grant.metadata["email"] = serde_json::json!(email);
        }
        grant
    }

    /// A Notion grant, which names its workspace among the secrets.
    fn workspace_grant(access_token: &str, workspace_id: &str) -> ProxyExchangeResponse {
        ProxyExchangeResponse {
            secrets: serde_json::json!({ "access_token": access_token, "workspace_id": workspace_id }),
            metadata: serde_json::json!({ "workspace_name": "Notes" }),
            expires_in: None,
            scopes: None,
        }
    }

    async fn last_seen_recently(pool: &PgPool, id: &str) -> bool {
        sqlx::query_scalar(
            "SELECT coalesce(last_seen_at > now() - interval '1 minute', false) FROM credentials WHERE id = $1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    async fn row(pool: &PgPool, id: &str) -> (String, Option<String>) {
        sqlx::query_as("SELECT status, status_reason FROM credentials WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[test]
    fn an_own_app_sign_in_keeps_its_verifier_for_one_callback() {
        let url = start_own_app(
            &virtues_helpers::auth::own_app::SPOTIFY,
            "cid-7",
            "http://192.168.1.20:7117/oauth/callback",
            "state-own-app-1",
        );
        let parsed = reqwest::Url::parse(&url).unwrap();
        assert_eq!(parsed.host_str(), Some("accounts.spotify.com"));
        let pending = take_own_app("state-own-app-1").expect("remembered");
        assert_eq!(pending.client_id, "cid-7");
        assert_eq!(pending.verifier.len(), 64);
        assert!(take_own_app("state-own-app-1").is_none(), "a verifier is spent once");
        assert!(take_own_app("never-started").is_none());
    }

    async fn source_rows(pool: &PgPool, source_id: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM credentials WHERE kind = 'source' AND key = $1")
            .bind(source_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn disconnect(pool: &PgPool, id: &str) {
        sqlx::query("UPDATE credentials SET status = 'revoked', status_reason = 'user_revoked' WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    fn api_connection(id: &str, email: &str, status: &str) -> crate::api::vendor_api::Connection {
        crate::api::vendor_api::Connection {
            id: id.into(),
            email: Some(email.into()),
            status: Some(status.into()),
            scope: Some("gmail.modify calendar.events".into()),
        }
    }

    async fn api_row(pool: &PgPool, id: &str) -> (String, Option<String>, bool) {
        sqlx::query_as("SELECT status, metadata->>'api_connection_id', expires_at IS NULL FROM credentials WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// A sign-in through virtues-api becomes a credential with no Google
    /// token in it, and storing the same list again adds nothing.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_connection_from_virtues_api_becomes_a_credential_once(pool: PgPool) {
        ensure_test_key();
        let listed = [api_connection("c-1", "nick@example.com", "active"), api_connection("c-2", "david@example.com", "needs_reauth")];
        assert_eq!(store_connections(&pool, "google", None, &listed).await.unwrap(), 1, "only the active one");
        assert_eq!(source_rows(&pool, "google").await, 1);
        let id: String = sqlx::query_scalar("SELECT id FROM credentials WHERE kind = 'source' AND key = 'google'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(api_row(&pool, &id).await, ("active".to_string(), Some("c-1".to_string()), true));
        let secrets = read_credential_secrets(&pool, &id).await.unwrap();
        assert!(secrets.get("access_token").is_none(), "no Google token is kept: {secrets}");

        assert_eq!(store_connections(&pool, "google", None, &listed).await.unwrap(), 0);
        assert_eq!(source_rows(&pool, "google").await, 1);
    }

    /// An Outlook sign-in through virtues-api becomes an Outlook credential,
    /// and a Google credential for the same address is left alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_outlook_connection_is_stored_under_outlook(pool: PgPool) {
        ensure_test_key();
        let google = [api_connection("c-g", "nick@example.com", "active")];
        store_connections(&pool, "google", None, &google).await.unwrap();
        let outlook = [api_connection("c-o", "nick@example.com", "active")];
        assert_eq!(store_connections(&pool, "outlook", None, &outlook).await.unwrap(), 1);
        assert_eq!(source_rows(&pool, "google").await, 1);
        assert_eq!(source_rows(&pool, "outlook").await, 1);
        let id: String = sqlx::query_scalar("SELECT id FROM credentials WHERE kind = 'source' AND key = 'outlook'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(api_row(&pool, &id).await, ("active".to_string(), Some("c-o".to_string()), true));
        assert_eq!(api_connection_of(&pool, &id, "outlook").await.unwrap().as_deref(), Some("c-o"));
        assert_eq!(api_connection_of(&pool, &id, "google").await.unwrap(), None, "not a Google credential");
    }

    /// Signing in again to an address that already has a credential holding
    /// Google's own tokens moves that credential over, id and all, so its
    /// skills and cursors carry on. Another address gets its own row.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_direct_credential_for_the_same_address_moves_over(pool: PgPool) {
        ensure_test_key();
        let direct = store_grant(&pool, "google", None, &email_grant("at-direct", Some("nick@example.com"))).await.unwrap();
        let listed = [api_connection("c-1", "Nick@Example.com", "active"), api_connection("c-2", "david@example.com", "active")];
        assert_eq!(store_connections(&pool, "google", None, &listed).await.unwrap(), 2);
        assert_eq!(source_rows(&pool, "google").await, 2);
        assert_eq!(api_row(&pool, &direct).await, ("active".to_string(), Some("c-1".to_string()), true));
        let secrets = read_credential_secrets(&pool, &direct).await.unwrap();
        assert!(secrets.get("access_token").is_none(), "the old Google token is gone: {secrets}");
    }

    /// A fresh sign-in to an account the box already has repairs that
    /// credential, id and all. A Google account connected through virtues-api
    /// still shows as working early in a lapse, so the owner reaches the
    /// direct sign-in through the button that adds an account. Another
    /// address, or a grant that names no account, still adds a row.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_fresh_sign_in_to_a_held_account_repairs_it(pool: PgPool) {
        ensure_test_key();
        let listed = [api_connection("c-1", "nick@example.com", "active")];
        store_connections(&pool, "google", None, &listed).await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM credentials WHERE kind = 'source' AND key = 'google'")
            .fetch_one(&pool)
            .await
            .unwrap();

        let repaired = store_grant(&pool, "google", None, &email_grant("at-direct", Some("nick@example.com"))).await.unwrap();
        assert_eq!(repaired, id, "the same row, so its skills and cursors carry on");
        assert_eq!(source_rows(&pool, "google").await, 1);
        assert_eq!(api_row(&pool, &id).await.1, None, "calls now go to Google");
        let metadata: serde_json::Value = sqlx::query_scalar("SELECT metadata FROM credentials WHERE id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            crate::api::vendor_api::stale_connections(&metadata),
            vec!["c-1".to_string()],
            "the old connection is released once a subscription is live"
        );

        let david = store_grant(&pool, "google", None, &email_grant("at-david", Some("david@example.com"))).await.unwrap();
        assert_ne!(david, id);
        let unnamed = store_grant(&pool, "google", None, &grant("at-unnamed", Some(3600))).await.unwrap();
        assert_ne!(unnamed, id);
        assert_eq!(source_rows(&pool, "google").await, 3);

        // The same holds for any source whose grant names its account.
        let strava = store_grant(&pool, "strava", None, &athlete_grant("at-first", 101)).await.unwrap();
        let again = store_grant(&pool, "strava", None, &athlete_grant("at-second", 101)).await.unwrap();
        assert_eq!(again, strava);
        assert_eq!(source_rows(&pool, "strava").await, 1);

        // A disconnected account is not repaired: signing in again adds a row.
        disconnect(&pool, &strava).await;
        let fresh = store_grant(&pool, "strava", None, &athlete_grant("at-third", 101)).await.unwrap();
        assert_ne!(fresh, strava);
    }

    /// virtues-api lists every connection the Virtues account has made, so
    /// one sign-in can bring back several for one address: one per earlier
    /// sign-in, from this server or from another the owner ran. They become
    /// one credential on the last connection listed, with the others listed
    /// as stale. A credential for each would sync the same mailbox and
    /// calendars once per credential.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn several_connections_for_one_address_become_one_credential(pool: PgPool) {
        ensure_test_key();
        let listed = [
            api_connection("c-1", "nick@example.com", "active"),
            api_connection("c-2", "nick@example.com", "active"),
            api_connection("c-3", "nick@example.com", "active"),
            api_connection("c-4", "david@example.com", "active"),
        ];
        store_connections(&pool, "google", None, &listed).await.unwrap();
        assert_eq!(source_rows(&pool, "google").await, 2, "one row per address");
        let id: String = sqlx::query_scalar(
            "SELECT id FROM credentials WHERE kind = 'source' AND key = 'google' AND metadata->>'email' = 'nick@example.com'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(api_row(&pool, &id).await, ("active".to_string(), Some("c-3".to_string()), true));
        let mut stale = crate::api::vendor_api::stale_connections(&metadata(&pool, &id).await);
        stale.sort();
        assert_eq!(stale, vec!["c-1".to_string(), "c-2".to_string()]);

        // The next sign-in lists the same connections and changes nothing.
        assert_eq!(store_connections(&pool, "google", None, &listed).await.unwrap(), 0);
        assert_eq!(source_rows(&pool, "google").await, 2);
        assert_eq!(api_row(&pool, &id).await.1.as_deref(), Some("c-3"));
    }

    /// Reconnecting a connection whose sign-in had ended marks its
    /// credential active again without adding one.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn reconnecting_an_ended_connection_revives_its_credential(pool: PgPool) {
        ensure_test_key();
        let listed = [api_connection("c-1", "nick@example.com", "active")];
        store_connections(&pool, "google", None, &listed).await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM credentials WHERE kind = 'source' AND key = 'google'")
            .fetch_one(&pool)
            .await
            .unwrap();
        mark_credential_status(&pool, &id, CredentialStatus::ReauthRequired, Some("the Google sign-in ended"))
            .await
            .unwrap();

        assert_eq!(store_connections(&pool, "google", Some(&id), &listed).await.unwrap(), 1);
        assert_eq!(source_rows(&pool, "google").await, 1);
        assert_eq!(api_row(&pool, &id).await, ("active".to_string(), Some("c-1".to_string()), true));
    }

    /// After a lapse the owner signs in to Google directly. The connection the
    /// credential used stays at virtues-api until a subscription is live, so
    /// the credential remembers it, and a later listing that still shows it
    /// neither moves the credential back nor adds one.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_direct_sign_in_after_a_lapse_leaves_the_old_connection_alone(pool: PgPool) {
        ensure_test_key();
        let listed = [api_connection("c-1", "nick@example.com", "active")];
        store_connections(&pool, "google", None, &listed).await.unwrap();
        let id: String = sqlx::query_scalar("SELECT id FROM credentials WHERE kind = 'source' AND key = 'google'")
            .fetch_one(&pool)
            .await
            .unwrap();
        mark_credential_status(&pool, &id, CredentialStatus::ReauthRequired, Some(crate::api::vendor_api::SUBSCRIPTION_ENDED_REASON))
            .await
            .unwrap();

        let repaired = store_grant(&pool, "google", Some(&id), &email_grant("at-direct", Some("nick@example.com"))).await.unwrap();
        assert_eq!(repaired, id, "the direct sign-in repairs the same row");
        assert_eq!(api_row(&pool, &id).await.0, "active");
        assert_eq!(api_row(&pool, &id).await.1, None, "calls now go to Google");
        let metadata: serde_json::Value = sqlx::query_scalar("SELECT metadata FROM credentials WHERE id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(crate::api::vendor_api::stale_connections(&metadata), vec!["c-1".to_string()]);

        // A renewal, then a new account through virtues-api: c-1 is still listed.
        let listed = [api_connection("c-1", "nick@example.com", "active"), api_connection("c-2", "david@example.com", "active")];
        assert_eq!(store_connections(&pool, "google", None, &listed).await.unwrap(), 1, "only the new account");
        assert_eq!(source_rows(&pool, "google").await, 2);
        assert_eq!(api_row(&pool, &id).await.1, None, "the direct credential stays direct");
        let secrets = read_credential_secrets(&pool, &id).await.unwrap();
        assert_eq!(secrets["access_token"], "at-direct");

        // Signing the same account in through virtues-api again, with a new
        // connection, moves it over and still remembers c-1.
        let listed = [api_connection("c-1", "nick@example.com", "active"), api_connection("c-3", "nick@example.com", "active")];
        store_connections(&pool, "google", None, &listed).await.unwrap();
        assert_eq!(api_row(&pool, &id).await.1.as_deref(), Some("c-3"));
        let stale = crate::api::vendor_api::stale_set(&pool, "google").await.unwrap();
        assert!(stale.contains("c-1") && !stale.contains("c-3"), "{stale:?}");
    }

    /// A renewal undoes the subscription mark on a credential that still
    /// uses virtues-api, and leaves other marks alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_renewal_clears_the_subscription_mark(pool: PgPool) {
        ensure_test_key();
        let listed = [api_connection("c-1", "nick@example.com", "active"), api_connection("c-2", "david@example.com", "active")];
        store_connections(&pool, "google", None, &listed).await.unwrap();
        let ids: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, metadata->>'api_connection_id' FROM credentials WHERE kind = 'source' AND key = 'google' ORDER BY 2",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let (lapsed, ended) = (&ids[0].0, &ids[1].0);
        mark_credential_status(&pool, lapsed, CredentialStatus::ReauthRequired, Some(crate::api::vendor_api::SUBSCRIPTION_ENDED_REASON))
            .await
            .unwrap();
        mark_credential_status(&pool, ended, CredentialStatus::ReauthRequired, Some("the sign-in ended")).await.unwrap();

        // No stale connections, so nothing is sent to virtues-api.
        crate::api::vendor_api::after_renewal(&pool).await.unwrap();
        assert_eq!(api_row(&pool, lapsed).await.0, "active");
        assert_eq!(api_row(&pool, ended).await.0, "reauth_required");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_reconnect_repairs_the_row_it_was_started_from(pool: PgPool) {
        ensure_test_key();
        let id = store_grant(&pool, "google", None, &grant("at-first", Some(3600))).await.unwrap();
        mark_credential_status(&pool, &id, CredentialStatus::ReauthRequired, Some("token_rejected_by_provider"))
            .await
            .unwrap();
        sqlx::query("UPDATE credentials SET expires_at = now() - interval '1 day' WHERE id = $1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();

        let repaired = store_grant(&pool, "google", Some(&id), &grant("at-second", Some(3600)))
            .await
            .unwrap();

        assert_eq!(repaired, id, "the reconnect keeps the row's id");
        assert_eq!(source_rows(&pool, "google").await, 1, "no second row");
        assert_eq!(row(&pool, &id).await, ("active".to_string(), None));
        let secrets = read_credential_secrets(&pool, &id).await.unwrap();
        assert_eq!(secrets["access_token"], "at-second");
        let fresh: bool = sqlx::query_scalar(
            "SELECT expires_at > now() AND next_refresh_at > now() FROM credentials WHERE id = $1",
        )
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(fresh, "the expiry fields describe the new grant");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_disconnected_row_stays_disconnected(pool: PgPool) {
        ensure_test_key();
        let id = store_grant(&pool, "google", None, &grant("at-first", Some(3600))).await.unwrap();
        disconnect(&pool, &id).await;

        // Starting a reconnect, or pasting new fields, is refused up front.
        let refused = reconnect_target(&pool, &id, "google").await.unwrap_err();
        assert_eq!(refused.status(), StatusCode::CONFLICT);

        // A write that was already under way cannot bring it back, as active
        // or as needing a reconnect.
        let new_fields = serde_json::json!({ "token": "tok-example" });
        let repaired = vault::reauth_credential(&pool, &id, "google", &new_fields, None, None)
            .await
            .unwrap();
        assert!(!repaired);
        assert!(matches!(
            mark_credential_status(&pool, &id, CredentialStatus::ReauthRequired, None).await,
            Err(AuthError::Conflict(_))
        ));
        assert_eq!(row(&pool, &id).await.0, "revoked");

        // An OAuth reconnect that finishes after the disconnect keeps the
        // owner's new sign-in as a new row.
        let added = store_grant(&pool, "google", Some(&id), &grant("at-second", Some(3600)))
            .await
            .unwrap();
        assert_ne!(added, id);
        assert_eq!(row(&pool, &id).await.0, "revoked");
        assert_eq!(row(&pool, &added).await.0, "active");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_reconnect_stays_within_its_source(pool: PgPool) {
        ensure_test_key();
        let strava = store_grant(&pool, "strava", None, &grant("at-strava", Some(3600))).await.unwrap();

        let refused = reconnect_target(&pool, &strava, "google").await.unwrap_err();
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        let refused = reconnect_target(&pool, "cred_missing", "google").await.unwrap_err();
        assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        assert!(reconnect_target(&pool, &strava, "strava").await.is_ok());

        let google = store_grant(&pool, "google", Some(&strava), &grant("at-google", Some(3600)))
            .await
            .unwrap();
        assert_ne!(google, strava);
        let secrets = read_credential_secrets(&pool, &strava).await.unwrap();
        assert_eq!(secrets["access_token"], "at-strava", "the other source's row is untouched");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn connecting_and_new_secrets_count_as_a_use(pool: PgPool) {
        ensure_test_key();
        let oauth = store_grant(&pool, "google", None, &grant("at-first", Some(3600))).await.unwrap();
        assert!(last_seen_recently(&pool, &oauth).await, "an OAuth connect");
        let pasted = finalize_apikey_credential(
            &pool,
            "x",
            "X",
            &serde_json::json!({ "auth_token": "tok-example", "ct0": "csrf-example" }),
        )
        .await
        .unwrap();
        assert!(last_seen_recently(&pool, &pasted).await, "a pasted key");

        sqlx::query("UPDATE credentials SET last_seen_at = now() - interval '1 day'")
            .execute(&pool)
            .await
            .unwrap();
        vault::update_credential_secrets(&pool, &oauth, &grant("at-second", None).secrets, Some(3600))
            .await
            .unwrap();
        let fields = serde_json::json!({ "auth_token": "tok-second", "ct0": "csrf-second" });
        assert!(vault::reauth_credential(&pool, &pasted, "x", &fields, None, None)
            .await
            .unwrap());
        assert!(last_seen_recently(&pool, &oauth).await, "new secrets");
        assert!(last_seen_recently(&pool, &pasted).await, "a pasted reconnect");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_reconnect_to_another_account_adds_a_row(pool: PgPool) {
        ensure_test_key();
        let strava = store_grant(&pool, "strava", None, &athlete_grant("at-first", 101)).await.unwrap();
        mark_credential_status(&pool, &strava, CredentialStatus::ReauthRequired, None)
            .await
            .unwrap();
        sqlx::query("UPDATE credentials SET last_seen_at = now() - interval '1 day' WHERE id = $1")
            .bind(&strava)
            .execute(&pool)
            .await
            .unwrap();

        let other = store_grant(&pool, "strava", Some(&strava), &athlete_grant("at-other", 202))
            .await
            .unwrap();
        assert_ne!(other, strava, "another athlete is a sign-in of its own");
        assert_eq!(row(&pool, &strava).await.0, "reauth_required");
        assert!(!last_seen_recently(&pool, &strava).await, "comparing accounts is not a use");
        let secrets = read_credential_secrets(&pool, &strava).await.unwrap();
        assert_eq!(secrets["access_token"], "at-first", "the old row keeps its own grant");

        let same = store_grant(&pool, "strava", Some(&strava), &athlete_grant("at-second", 101))
            .await
            .unwrap();
        assert_eq!(same, strava, "the same athlete repairs the row");
        assert_eq!(row(&pool, &strava).await.0, "active");

        // Notion names its workspace among the secrets.
        let notion = store_grant(&pool, "notion", None, &workspace_grant("at-first", "ws-1")).await.unwrap();
        let other = store_grant(&pool, "notion", Some(&notion), &workspace_grant("at-other", "ws-2"))
            .await
            .unwrap();
        assert_ne!(other, notion);
        let same = store_grant(&pool, "notion", Some(&notion), &workspace_grant("at-second", "ws-1"))
            .await
            .unwrap();
        assert_eq!(same, notion);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_google_reconnect_to_another_address_adds_a_row(pool: PgPool) {
        ensure_test_key();
        let nick = store_grant(&pool, "google", None, &email_grant("at-first", Some("nick@example.com")))
            .await
            .unwrap();
        assert_eq!(name(&pool, &nick).await, "nick@example.com", "the address names the sign-in");
        mark_credential_status(&pool, &nick, CredentialStatus::ReauthRequired, None)
            .await
            .unwrap();

        let other = store_grant(&pool, "google", Some(&nick), &email_grant("at-other", Some("david@example.com")))
            .await
            .unwrap();
        assert_ne!(other, nick, "another Google account is a sign-in of its own");
        assert_eq!(row(&pool, &nick).await.0, "reauth_required");
        let secrets = read_credential_secrets(&pool, &nick).await.unwrap();
        assert_eq!(secrets["access_token"], "at-first", "the old row keeps its own grant");

        let same = store_grant(&pool, "google", Some(&nick), &email_grant("at-second", Some("nick@example.com")))
            .await
            .unwrap();
        assert_eq!(same, nick, "the same account repairs the row");
        assert_eq!(row(&pool, &nick).await.0, "active");

        // A grant whose lookup failed names no account, so it repairs the row,
        // and the row keeps its address for the next reconnect to compare.
        let repaired = store_grant(&pool, "google", Some(&nick), &email_grant("at-third", None))
            .await
            .unwrap();
        assert_eq!(repaired, nick);
        let secrets = read_credential_secrets(&pool, &nick).await.unwrap();
        assert_eq!(secrets["access_token"], "at-third");
        assert_eq!(metadata(&pool, &nick).await["email"], "nick@example.com");
        let after = store_grant(&pool, "google", Some(&nick), &email_grant("at-fourth", Some("david@example.com")))
            .await
            .unwrap();
        assert_ne!(after, nick, "the kept address still tells the accounts apart");

        // A row stored without an address is repaired, and keeps the address
        // from then on.
        let older = store_grant(&pool, "google", None, &grant("at-old", Some(3600))).await.unwrap();
        let repaired = store_grant(&pool, "google", Some(&older), &email_grant("at-new", Some("david@example.com")))
            .await
            .unwrap();
        assert_eq!(repaired, older);
        assert_eq!(metadata(&pool, &older).await["email"], "david@example.com");
    }

    async fn metadata(pool: &PgPool, id: &str) -> serde_json::Value {
        sqlx::query_scalar("SELECT metadata FROM credentials WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn name(pool: &PgPool, id: &str) -> String {
        sqlx::query_scalar("SELECT name FROM credentials WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    fn http() -> reqwest::Client {
        crate::http_client::ensure_crypto_provider();
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    fn answers(body: serde_json::Value) -> (StatusCode, serde_json::Value) {
        (StatusCode::OK, body)
    }

    /// Google's answer to a lookup under a scope the owner unticked.
    fn refused() -> (StatusCode, serde_json::Value) {
        (StatusCode::FORBIDDEN, serde_json::json!({ "error": { "code": 403 } }))
    }

    /// A stand-in for Google's two account lookups on a local port.
    /// `/gmail` and `/calendar` answer with the status and JSON
    /// given, and every request is recorded as "<path> <authorization header>".
    struct Google {
        gmail: String,
        calendar: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Google {
        async fn answering(
            gmail: (StatusCode, serde_json::Value),
            calendar: (StatusCode, serde_json::Value),
        ) -> Self {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let app = axum::Router::new()
                .route("/gmail", Self::route("/gmail", gmail, seen.clone()))
                .route("/calendar", Self::route("/calendar", calendar, seen.clone()));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            Self {
                gmail: format!("http://{addr}/gmail"),
                calendar: format!("http://{addr}/calendar"),
                seen,
            }
        }

        fn route(
            path: &'static str,
            (status, body): (StatusCode, serde_json::Value),
            seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        ) -> axum::routing::MethodRouter {
            axum::routing::get(move |headers: HeaderMap| {
                let authorization = headers
                    .get(axum::http::header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                seen.lock().unwrap().push(format!("{path} {authorization}"));
                let body = body.clone();
                async move { (status, Json(body)) }
            })
        }

        /// The box's Google lookups, in their order and with their pointers,
        /// with the URLs pointed here.
        fn lookups(&self) -> Vec<account_lookup::Lookup<'_>> {
            let here = [&self.gmail, &self.calendar];
            let google = account_lookup::lookups_for("google");
            assert_eq!(google.len(), here.len(), "a stand-in for each of Google's lookups");
            google
                .iter()
                .zip(here)
                .map(|(lookup, url)| account_lookup::Lookup { url, pointer: lookup.pointer, shape: lookup.shape })
                .collect()
        }

        fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    #[test]
    fn each_lookup_names_the_account_in_its_own_shape() {
        use account_lookup::{name_from, Shape};
        assert_eq!(name_from(Some("David@Example.com"), Shape::Email).as_deref(), Some("david@example.com"));
        assert_eq!(name_from(Some("primary"), Shape::Email), None, "a calendar id that is not an address");
        assert_eq!(name_from(Some("DavidOkafor"), Shape::Handle).as_deref(), Some("@davidokafor"));
        assert_eq!(name_from(Some("@nick"), Shape::Handle).as_deref(), Some("@nick"));
        assert_eq!(name_from(Some("@"), Shape::Handle), None);
        assert_eq!(name_from(Some("31abcXYZ"), Shape::Id).as_deref(), Some("31abcXYZ"));
        assert_eq!(name_from(None, Shape::Id), None);
    }

    #[test]
    fn only_grants_that_name_no_account_are_looked_up() {
        assert_eq!(account_lookup::lookups_for("google").len(), 2);
        let x = account_lookup::lookups_for("x");
        assert_eq!(x.len(), 1);
        assert_eq!((x[0].url, x[0].pointer), ("https://api.x.com/2/users/me", "/data/username"));
        assert_eq!(account_lookup::lookups_for("spotify").len(), 1);
        for source in ["strava", "notion", "plaid", "example_source"] {
            assert!(account_lookup::lookups_for(source).is_empty(), "{source}");
        }
    }

    #[tokio::test]
    async fn a_grant_that_names_its_account_is_not_looked_up() {
        let google = Google::answering(
            answers(serde_json::json!({ "emailAddress": "david@example.com" })),
            answers(serde_json::json!({ "id": "david@example.com" })),
        )
        .await;
        let mut named = email_grant("at-first", Some("nick@example.com"));
        name_the_account_with(&http(), &google.lookups(), &mut named).await;
        assert_eq!(named.metadata["email"], "nick@example.com");
        assert!(google.seen().is_empty(), "{:?}", google.seen());
    }

    #[tokio::test]
    async fn whichever_scope_the_owner_kept_names_the_account() {
        let gmail = answers(serde_json::json!({ "emailAddress": "nick@example.com", "messagesTotal": 3 }));
        let calendar = answers(serde_json::json!({ "id": "nick@example.com", "summary": "Nick" }));
        let kept = [
            ("/gmail", Google::answering(gmail, refused()).await),
            ("/calendar", Google::answering(refused(), calendar).await),
        ];
        for (scope, google) in kept {
            let mut grant = grant("at-first", Some(3600));
            name_the_account_with(&http(), &google.lookups(), &mut grant).await;
            assert_eq!(grant.metadata["email"], "nick@example.com", "{scope}");
            let seen = google.seen();
            assert_eq!(seen.last().map(String::as_str), Some(format!("{scope} Bearer at-first").as_str()));
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_looked_up_address_names_the_row_and_keeps_accounts_apart(pool: PgPool) {
        ensure_test_key();
        let google = Google::answering(
            answers(serde_json::json!({ "emailAddress": "Nick@Example.com", "messagesTotal": 3 })),
            answers(serde_json::json!({ "id": "nick@example.com" })),
        )
        .await;
        let mut first = grant("at-first", Some(3600));
        name_the_account_with(&http(), &google.lookups(), &mut first).await;
        assert_eq!(first.metadata["email"], "nick@example.com", "the address is lowercased");
        assert_eq!(
            google.seen(),
            ["/gmail Bearer at-first"],
            "the grant's own token, and no other lookup once Gmail answers"
        );
        let nick = store_grant(&pool, "google", None, &first).await.unwrap();
        assert_eq!(name(&pool, &nick).await, "nick@example.com", "the address names the sign-in");
        mark_credential_status(&pool, &nick, CredentialStatus::ReauthRequired, None)
            .await
            .unwrap();

        // The owner reconnects the row but signs in to another account.
        let other_account = Google::answering(
            answers(serde_json::json!({ "emailAddress": "david@example.com" })),
            answers(serde_json::json!({ "id": "david@example.com" })),
        )
        .await;
        let mut other = grant("at-other", Some(3600));
        name_the_account_with(&http(), &other_account.lookups(), &mut other).await;
        let added = store_grant(&pool, "google", Some(&nick), &other).await.unwrap();
        assert_ne!(added, nick, "another Google account is a sign-in of its own");
        assert_eq!(name(&pool, &added).await, "david@example.com");
        assert_eq!(row(&pool, &nick).await.0, "reauth_required");
        let secrets = read_credential_secrets(&pool, &nick).await.unwrap();
        assert_eq!(secrets["access_token"], "at-first", "the old row keeps its own grant");

        // An owner who unticked Gmail is named by the primary calendar, and
        // the same account repairs the row.
        let calendar_only = Google::answering(
            refused(),
            answers(serde_json::json!({ "id": "nick@example.com", "summary": "Nick" })),
        )
        .await;
        let mut again = grant("at-second", Some(3600));
        name_the_account_with(&http(), &calendar_only.lookups(), &mut again).await;
        assert_eq!(calendar_only.seen(), ["/gmail Bearer at-second", "/calendar Bearer at-second"]);
        let repaired = store_grant(&pool, "google", Some(&nick), &again).await.unwrap();
        assert_eq!(repaired, nick, "the same account repairs the row");
        assert_eq!(row(&pool, &nick).await.0, "active");
        let secrets = read_credential_secrets(&pool, &nick).await.unwrap();
        assert_eq!(secrets["access_token"], "at-second");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_failed_lookup_leaves_the_email_out_and_repairs_the_row(pool: PgPool) {
        ensure_test_key();
        let nick = store_grant(&pool, "google", None, &email_grant("at-first", Some("nick@example.com")))
            .await
            .unwrap();
        mark_credential_status(&pool, &nick, CredentialStatus::ReauthRequired, None)
            .await
            .unwrap();

        // Gmail refuses, and the calendar answers without an address.
        let google = Google::answering(
            refused(),
            answers(serde_json::json!({ "id": "primary-calendar" })),
        )
        .await;
        let mut regrant = grant("at-second", Some(3600));
        name_the_account_with(&http(), &google.lookups(), &mut regrant).await;
        assert_eq!(google.seen().len(), 2, "every lookup was asked");
        assert_eq!(
            regrant.metadata,
            grant("at-second", Some(3600)).metadata,
            "no `email` key, not even a null"
        );

        let repaired = store_grant(&pool, "google", Some(&nick), &regrant).await.unwrap();
        assert_eq!(repaired, nick, "a grant naming no account repairs the row it was started from");
        assert_eq!(row(&pool, &nick).await.0, "active");
        let secrets = read_credential_secrets(&pool, &nick).await.unwrap();
        assert_eq!(secrets["access_token"], "at-second");
        assert_eq!(metadata(&pool, &nick).await["email"], "nick@example.com", "the row keeps its address");

        // A fresh connect whose first lookup gets no answer asks no other,
        // and keeps the default name.
        let closed = {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            format!("http://{}/gmail", listener.local_addr().unwrap())
        };
        let next = Google::answering(
            answers(serde_json::json!({ "emailAddress": "david@example.com" })),
            refused(),
        )
        .await;
        let lookups = [
            account_lookup::Lookup { url: &closed, pointer: "/emailAddress", shape: account_lookup::Shape::Email },
            next.lookups()[0],
        ];
        let mut fresh = grant("at-fresh", Some(3600));
        name_the_account_with(&http(), &lookups, &mut fresh).await;
        assert!(fresh.metadata.get("email").is_none(), "{}", fresh.metadata);
        assert!(next.seen().is_empty(), "{:?}", next.seen());
        let added = store_grant(&pool, "google", None, &fresh).await.unwrap();
        let added_name = name(&pool, &added).await;
        assert!(added_name.ends_with(" account"), "{added_name}");
        assert!(metadata(&pool, &added).await.get("email").is_none());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn relinking_works_on_a_box_key_an_older_release_revoked(pool: PgPool) {
        ensure_test_key();
        let id = finalize_apikey_credential(
            &pool,
            "virtues_api",
            "Virtues API",
            &serde_json::json!({ "api_key": "vk-first" }),
        )
        .await
        .unwrap();
        disconnect(&pool, &id).await;

        let relinked = serde_json::json!({ "api_key": "vk-second" });
        vault::update_credential_secrets(&pool, &id, &relinked, None).await.unwrap();

        assert_eq!(row(&pool, &id).await, ("active".to_string(), None));
        assert_eq!(
            virtues_helpers::auth::read_box_api_key(&pool).await.unwrap().as_deref(),
            Some("vk-second")
        );
    }

    /// The box registers a connect with its key and the browser carries only
    /// the ticket. A proxy without `/sessions` is an error the caller falls
    /// back from.
    #[tokio::test]
    async fn register_connect_sends_the_key_and_returns_the_ticket() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = seen.clone();
        let app = axum::Router::new().route(
            "/google/sessions",
            axum::routing::post(move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let key = headers
                    .get("x-virtues-api-key")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                record.lock().unwrap().push((key, body));
                async { Json(serde_json::json!({ "ticket": "t-1", "expires_in": 300 })) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let ret = "http://192.168.1.40:7117/oauth/callback";
        let ticket = register_connect(&proxy, "/google/start", ret, "signed", "box-key").await.unwrap();
        assert_eq!(ticket, "t-1");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![(
                "box-key".to_string(),
                serde_json::json!({ "return_url": ret, "state": "signed" })
            )]
        );

        assert!(
            register_connect(&proxy, "/notion/start", ret, "signed", "box-key").await.is_err(),
            "a proxy without the route answers 404"
        );
    }
}
