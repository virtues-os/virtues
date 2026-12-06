//! OAuth proxy routes — the Rust port of the Node `apps/oauth-proxy` (WS-4).
//!
//! Folds the GitHub-less proxy (google / notion / strava / x / plaid) into
//! virtues-api. Contract is unchanged, so the home server just repoints
//! `VIRTUES_OAUTH_PROXY_URL` at virtues-api:
//!
//!   POST /{provider}/sessions         — the home server registers a connect,
//!                                       server-to-server with its key, and
//!                                       gets a one-time ticket
//!   GET  /{provider}/start            — kick off; redirect to the provider
//!   GET  /{provider}/callback         — exchange the code, sign a short-lived
//!                                       exchange_token, bounce to return_url
//!   POST /{provider}/exchange/{token} — home server pulls {secrets, metadata,
//!                                       expires_in, scopes} server-to-server
//!   POST /{provider}/refresh          — refresh access_token (no-op for
//!                                       notion/plaid; their tokens are permanent)
//!
//! Secrets never touch the home server's browser except inside the signed,
//! 5-minute exchange_token. The exchange-token HMAC lives in
//! `virtues_helpers::crypto` (the Lint-3 home), keyed by `OAUTH_PROXY_EXCHANGE_SECRET`.

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect},
    routing::{get, post},
    Json, Router,
};
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;

use crate::bearer_auth::{key_hash, resolve_box_key, BearerError};
use crate::blocklist::Blocklist;
use crate::entitlement;
use crate::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/:provider/sessions", post(register))
        .route("/:provider/start", get(start))
        .route("/:provider/callback", get(callback))
        .route("/:provider/exchange/:token", post(exchange))
        .route("/:provider/refresh", post(refresh))
        .route("/:provider/revoke", post(revoke))
}

// ─────────────────────────────────────────────────────────────────────────
// Provider config (from env, mirroring the Node oauthConfigs)
// ─────────────────────────────────────────────────────────────────────────

struct ProviderCfg {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    scopes: Vec<String>,
    auth_url: String,
    token_url: String,
}

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_default()
}
fn env_or(k: &str, default: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| default.to_string())
}

fn provider_cfg(p: &str) -> Option<ProviderCfg> {
    match p {
        "google" => Some(ProviderCfg {
            client_id: env("GOOGLE_CLIENT_ID"),
            client_secret: env("GOOGLE_CLIENT_SECRET"),
            redirect_uri: env_or("GOOGLE_REDIRECT_URI", "https://auth.virtues.com/google/callback"),
            scopes: vec![
                // `calendar.events` writes events but cannot list calendars
                // or read `calendars/primary`, which the sync and the account
                // lookup need, so `calendar.readonly` stays beside it.
                // `gmail.modify` reads mail, changes labels and writes drafts.
                "https://www.googleapis.com/auth/calendar.readonly".into(),
                "https://www.googleapis.com/auth/calendar.events".into(),
                "https://www.googleapis.com/auth/gmail.modify".into(),
            ],
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
        }),
        // YouTube: Google's own client, with its own sign-in and credential.
        // Keeping it apart from "google" means adding YouTube never asks every
        // mail and calendar account to sign in again, and a problem with this
        // scope cannot take mail and calendar down with it.
        "youtube" => Some(ProviderCfg {
            client_id: env("GOOGLE_CLIENT_ID"),
            client_secret: env("GOOGLE_CLIENT_SECRET"),
            redirect_uri: env_or("YOUTUBE_REDIRECT_URI", "https://auth.virtues.com/youtube/callback"),
            scopes: vec!["https://www.googleapis.com/auth/youtube.readonly".into()],
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
        }),
        "notion" => Some(ProviderCfg {
            client_id: env("NOTION_CLIENT_ID"),
            client_secret: env("NOTION_CLIENT_SECRET"),
            redirect_uri: env_or("NOTION_REDIRECT_URI", "https://auth.virtues.com/notion/callback"),
            scopes: vec![],
            auth_url: "https://api.notion.com/v1/oauth/authorize".into(),
            token_url: "https://api.notion.com/v1/oauth/token".into(),
        }),
        "strava" => Some(ProviderCfg {
            client_id: env("STRAVA_CLIENT_ID"),
            client_secret: env("STRAVA_CLIENT_SECRET"),
            redirect_uri: env_or("STRAVA_REDIRECT_URI", "https://auth.virtues.com/strava/callback"),
            scopes: vec!["read,activity:read_all".into()], // Strava: comma-separated
            auth_url: "https://www.strava.com/oauth/authorize".into(),
            token_url: "https://www.strava.com/oauth/token".into(),
        }),
        // X: a confidential client, so the token endpoint takes the secret
        // in a Basic header. X requires PKCE on every sign-in.
        // `offline.access` is what makes X issue a refresh token; without it
        // the sign-in ends when the two-hour access token does.
        "x" => Some(ProviderCfg {
            client_id: env("X_CLIENT_ID"),
            client_secret: env("X_CLIENT_SECRET"),
            redirect_uri: env_or("X_REDIRECT_URI", "https://auth.virtues.com/x/callback"),
            scopes: vec![
                "tweet.read".into(),
                "users.read".into(),
                "bookmark.read".into(),
                "offline.access".into(),
            ],
            auth_url: "https://x.com/i/oauth2/authorize".into(),
            token_url: "https://api.x.com/2/oauth2/token".into(),
        }),
        "plaid" => Some(ProviderCfg {
            client_id: env("PLAID_CLIENT_ID"),
            client_secret: env("PLAID_SECRET"),
            redirect_uri: env_or("PLAID_REDIRECT_URI", "https://auth.virtues.com/plaid/callback"),
            scopes: vec![],
            auth_url: String::new(), // Plaid uses Hosted Link, not an authorize URL
            token_url: String::new(),
        }),
        _ => None,
    }
}

fn exchange_secret() -> Result<String, String> {
    let s = env("OAUTH_PROXY_EXCHANGE_SECRET");
    if s.len() < 32 {
        return Err("OAUTH_PROXY_EXCHANGE_SECRET must be set to a >= 32 char value".into());
    }
    Ok(s)
}

// ─────────────────────────────────────────────────────────────────────────
// Helpers: state, return-url validation, redirects, errors
// ─────────────────────────────────────────────────────────────────────────

/// Open-redirect guard (port of url-validator.ts).
///
/// Checked once, at `/start`, on the address the browser asked us to return
/// to. It used to be the ONLY control on where an `exchange_token` got
/// delivered: the address rode inside the provider's `state` parameter as
/// base64(json), which anyone can craft, and the callback trusted it back. Now
/// `state` is an opaque session id and the callback reads `return_url` from
/// `oauth_session` — so this guard decides what may be *stored*, and nothing
/// the browser says later can change where the token goes.
///
/// It matches on the *shape* of an address, not on the identity of the box
/// that started the flow. The identity check is the ticket: a box registers
/// the connect at `/sessions` with its key, and `/exchange` then requires that
/// key (see [`register`]). This list should still be exactly as wide as the
/// deployments we actually ship, and no wider, because boxes that predate
/// tickets reach `/start` without one.
///
/// Only `http` and `https` pass. The address becomes a link on the LAN
/// continue page, and a `javascript:` address with a `.local` host would run
/// script on our page when the owner clicks it. That script could read the
/// exchange token out of the link.
///
/// Private IPv4/IPv6 is in the list because the box hands those out itself:
/// the pair QR carries the raw LAN IP on purpose (phones fumble mDNS), and
/// `virtues link` prints it as the `.local` fallback. Without
/// this, every OAuth connect from a phone that scanned the QR fails with a 400
/// raised on a host the box operator cannot see.
///
/// Public addresses stay rejected, which is what keeps an attacker's own server
/// out. Note the redirect is issued to the *browser* — the proxy never dials a
/// private address itself, so widening this opens no SSRF surface.
///
/// A server on a public name is the exception, and it is named exactly: the
/// hostnames in `OAUTH_RETURN_HOSTS` (comma-separated), over https only. A
/// suffix rule such as "any name under our domain" would also accept a name
/// someone else came to control, so there is none.
pub(crate) fn is_valid_return_url(url: &str) -> bool {
    return_url_allowed(url, &env("OAUTH_RETURN_HOSTS"))
}

/// [`is_valid_return_url`] with the listed public hostnames passed in.
fn return_url_allowed(url: &str, listed_hosts: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };

    // An IP literal is never a domain, so test it first. `host_str` brackets
    // IPv6; strip them before parsing. Userinfo tricks (`http://192.168.1.1@evil
    // .com`) never reach here as an IP — the parser already resolved the host to
    // `evil.com`, which then falls through to the domain arm and is rejected.
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(v4) = bare.parse::<std::net::Ipv4Addr>() {
        // RFC 1918 (10/8, 172.16/12, 192.168/16) plus loopback.
        return v4.is_private() || v4.is_loopback();
    }
    if let Ok(v6) = bare.parse::<std::net::Ipv6Addr>() {
        return is_private_v6(&v6);
    }

    host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || (parsed.scheme() == "https"
            && listed_hosts.split(',').map(str::trim).any(|h| !h.is_empty() && h.eq_ignore_ascii_case(host)))
}

/// IPv6 counterpart to `Ipv4Addr::is_private`: unique-local (`fc00::/7`) and
/// link-local unicast (`fe80::/10`), plus loopback. Hand-rolled because
/// `is_unique_local` / `is_unicast_link_local` are still unstable in std.
fn is_private_v6(ip: &std::net::Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
}

/// Whether this return_url is reachable only from the user's own network — an
/// mDNS name or a private address. Drives the "continue on your home network"
/// interstitial in `redirect_back`.
///
/// Loopback is deliberately excluded: `localhost` always resolves, so a box
/// serving its own browser needs the seamless 302, not a page telling it to go
/// somewhere it already is.
fn is_lan_only_host(u: &reqwest::Url) -> bool {
    let Some(host) = u.host_str() else {
        return false;
    };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(v4) = bare.parse::<std::net::Ipv4Addr>() {
        return v4.is_private();
    }
    if let Ok(v6) = bare.parse::<std::net::Ipv6Addr>() {
        return !v6.is_loopback() && is_private_v6(&v6);
    }
    host.ends_with(".local")
}

fn err(status: StatusCode, msg: &str) -> axum::response::Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

/// Bounce the browser back to the home server with the rust state + either the
/// exchange_token (success) or an error code.
fn redirect_back(return_url: &str, rust_state: &str, key: &str, val: &str) -> axum::response::Response {
    let mut u = match reqwest::Url::parse(return_url) {
        Ok(u) => u,
        Err(_) => return err(StatusCode::BAD_REQUEST, "invalid return_url"),
    };
    u.query_pairs_mut()
        .append_pair("state", rust_state)
        .append_pair(key, val);
    let target = u.as_str().to_string();

    // For LAN-hosted boxes, the final hop redirects the browser to an address
    // that only resolves — or only routes — on the user's home WiFi. If the
    // user is currently on a different network we can't deliver them to the
    // box, but we can stop dumping them into a blank page. Show an explanatory
    // "click to continue on your home network" page first; the click itself
    // still fails off-LAN, but the failure mode is explicit instead of
    // mysterious. For everything else (loopback, a listed public name) we
    // keep the seamless 302.
    //
    // A private IP needs this at least as much as `.local` does: off-network it
    // hangs on a TCP timeout rather than failing fast on DNS, so the unexplained
    // version of it is the slower and more confusing one.
    if is_lan_only_host(&u) {
        lan_continue_page(&target).into_response()
    } else {
        Redirect::to(&target).into_response()
    }
}

/// One of our own HTML pages, here and in `connections.rs`. They run no script
/// and load nothing but inline styles, and the continue page's link carries
/// the exchange token, so the policy also refuses framing, forms and a
/// changed base URL.
pub(super) fn html_page(status: StatusCode, body: impl Into<String>) -> axum::response::Response {
    use axum::http::header;
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body.into(),
    )
        .into_response()
}

/// HTML intermediary page rendered between the provider callback and the
/// final `.local` redirect. Pure HTML, no JS dependencies — the page works
/// in any browser, including ones with strict CSP. Inline minimal styling
/// so this is one file with zero asset deps.
fn lan_continue_page(target: &str) -> axum::response::Response {
    // Escape the target href; it's already URL-encoded but we still need
    // to avoid injecting markup. Replacing the four characters that matter
    // in an attribute value is enough here.
    let safe_target = target
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    let body = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <meta name="referrer" content="no-referrer">
  <title>Almost done — Virtues</title>
  <style>
    body {{
      font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto,
                   "Helvetica Neue", Arial, sans-serif;
      max-width: 540px;
      margin: 0 auto;
      padding: 48px 24px;
      color: #1f2937;
      background: #f9fafb;
      line-height: 1.5;
    }}
    h1 {{ font-size: 22px; margin: 0 0 12px; }}
    p  {{ font-size: 15px; color: #4b5563; }}
    a.btn {{
      display: inline-block;
      margin-top: 18px;
      padding: 10px 18px;
      background: #111827;
      color: #ffffff;
      text-decoration: none;
      border-radius: 8px;
      font-weight: 500;
    }}
    .hint {{
      margin-top: 28px;
      padding: 12px 14px;
      background: #fff;
      border: 1px solid #e5e7eb;
      border-radius: 8px;
      font-size: 13px;
      color: #4b5563;
    }}
    code {{
      background: #f3f4f6;
      padding: 1px 5px;
      border-radius: 4px;
      font-size: 12px;
    }}
  </style>
</head>
<body>
  <h1>Almost done</h1>
  <p>
    Click below to finish connecting on your Virtues box. This only works
    when you're on the same home network as the box.
  </p>
  <p>
    <a class="btn" href="{safe_target}">Continue on my home network</a>
  </p>
  <div class="hint">
    If the button takes you to a blank page or a
    <code>DNS_PROBE_FINISHED_NXDOMAIN</code> error, your laptop is not on
    the home network where your box lives. Open this same email or browser
    tab from a device on your home WiFi and click again.
  </div>
</body>
</html>"#
    );

    html_page(StatusCode::OK, body)
}

// ─────────────────────────────────────────────────────────────────────────
// POST /{provider}/sessions
// ─────────────────────────────────────────────────────────────────────────

/// How long a registered connect waits for the owner's browser to reach
/// `/start`. The box opens the browser right after registering, so seconds are
/// normal. The window is short because a ticket link sent to someone else is
/// the one way left to misuse a ticket: an attacker with their own key could
/// register a connect to their own server and send the owner its link.
const OAUTH_TICKET_TTL_SECS: i64 = 300;

#[derive(serde::Deserialize)]
struct RegisterBody {
    return_url: String,
    state: String,
}

/// Register a connect before the owner's browser starts it. The box calls this
/// server-to-server with its key, then sends the browser to
/// `/{provider}/start?ticket=…`. The session that ticket opens remembers the
/// key, and `/exchange` serves only that key, so an exchange token that reached
/// someone else's address is worthless to them.
async fn register(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RegisterBody>,
) -> axum::response::Response {
    let refuse = |status: StatusCode, code: &str, msg: &str| {
        (status, Json(json!({ "error": msg, "code": code }))).into_response()
    };
    if provider_cfg(&provider).is_none() {
        return refuse(StatusCode::NOT_FOUND, "unknown_provider", "unknown provider");
    }
    if !is_valid_return_url(&body.return_url) {
        return refuse(StatusCode::BAD_REQUEST, "invalid_return_url", "invalid return_url");
    }
    if body.state.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "missing_state", "missing state");
    }
    let Some(key) = caller_api_key(&headers) else {
        use virtues_helpers::error::StructuredError;
        let e = BearerError::MissingHeader;
        return refuse(StatusCode::UNAUTHORIZED, e.code(), &e.message());
    };
    match resolve_box_key(&state.db, &state.blocklist, &key).await {
        Ok(_) => {}
        Err(BearerError::Internal(e)) => {
            tracing::error!(provider = %provider, error = %e, "oauth register key lookup failed");
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal", "key lookup failed");
        }
        Err(refused) => {
            use virtues_helpers::error::StructuredError;
            tracing::warn!(provider = %provider, code = refused.code(), "oauth register refused");
            let status = StatusCode::from_u16(refused.status()).unwrap_or(StatusCode::UNAUTHORIZED);
            return refuse(status, refused.code(), &refused.message());
        }
    }
    let ticket = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    if let Err(e) =
        put_oauth_ticket(&state.db, &ticket, &provider, &body.return_url, &body.state, &key_hash(&key)).await
    {
        tracing::error!(error = %e, "oauth ticket store failed");
        return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal", "could not register the connect");
    }
    Json(json!({ "ticket": ticket, "expires_in": OAUTH_TICKET_TTL_SECS })).into_response()
}

async fn put_oauth_ticket(
    db: &sqlx::PgPool,
    ticket: &str,
    provider: &str,
    return_url: &str,
    rust_state: &str,
    key_hash: &[u8],
) -> Result<(), sqlx::Error> {
    // This function is the table's only inserter, so it sweeps expired rows.
    let _ = sqlx::query("DELETE FROM oauth_ticket WHERE expires_at < now()")
        .execute(db)
        .await;
    sqlx::query(
        "INSERT INTO oauth_ticket (ticket, provider, return_url, rust_state, key_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(secs => $6))",
    )
    .bind(ticket)
    .bind(provider)
    .bind(return_url)
    .bind(rust_state)
    .bind(key_hash)
    .bind(OAUTH_TICKET_TTL_SECS as f64)
    .execute(db)
    .await
    .map(|_| ())
}

/// Single-use: the ticket is deleted as it is read, so a second visit to the
/// same `/start` link finds nothing.
async fn take_oauth_ticket(
    db: &sqlx::PgPool,
    ticket: &str,
    provider: &str,
) -> Result<Option<(String, String, Vec<u8>)>, sqlx::Error> {
    sqlx::query_as(
        "DELETE FROM oauth_ticket
          WHERE ticket = $1 AND provider = $2 AND expires_at > now()
          RETURNING return_url, rust_state, key_hash",
    )
    .bind(ticket)
    .bind(provider)
    .fetch_optional(db)
    .await
}

// ─────────────────────────────────────────────────────────────────────────
// GET /{provider}/start
// ─────────────────────────────────────────────────────────────────────────

async fn start(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> axum::response::Response {
    let Some(cfg) = provider_cfg(&provider) else {
        return err(StatusCode::NOT_FOUND, "unknown provider");
    };
    // A registered connect names only its ticket. Where to return, the box's
    // state and whose key registered it all come from the row `/sessions`
    // wrote. Without a ticket this is a box that predates `/sessions`.
    let (return_url, rust_state, key_hash) = if let Some(ticket) = q.get("ticket") {
        match take_oauth_ticket(&state.db, ticket, &provider).await {
            Ok(Some((return_url, rust_state, key_hash))) => (return_url, rust_state, Some(key_hash)),
            Ok(None) => {
                return err(
                    StatusCode::BAD_REQUEST,
                    "This connect link has expired or was already used. Start connecting again from Virtues.",
                )
            }
            Err(e) => {
                tracing::error!(error = %e, "oauth ticket lookup failed");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "could not start oauth session");
            }
        }
    } else {
        let (Some(return_url), Some(rust_state)) = (q.get("return_url"), q.get("state")) else {
            return err(StatusCode::BAD_REQUEST, "missing return_url or state");
        };
        if require_registered() {
            tracing::warn!(provider = %provider, code = "unregistered_start", "oauth start refused");
            return err(
                StatusCode::BAD_REQUEST,
                "Update your Virtues server to connect this source. It started this connect without registering it first.",
            );
        }
        // Counted so we can tell when the fleet has moved and the flag can flip.
        tracing::info!(provider = %provider, code = "unregistered_start", "oauth start without a ticket");
        (return_url.clone(), rust_state.clone(), None)
    };
    let (return_url, rust_state) = (return_url.as_str(), rust_state.as_str());
    if !is_valid_return_url(return_url) {
        return err(StatusCode::BAD_REQUEST, "invalid return_url");
    }
    // Plaid carries its session server-side (see the Hosted Link note below),
    // so it never gets a `state` blob to round-trip.
    if provider == "plaid" {
        return plaid_start(&state, &cfg, return_url, rust_state, key_hash.as_deref()).await;
    }
    // The session row IS the state. The provider echoes `session_id` back
    // verbatim; everything else — where to return, the box's own signed
    // state, the PKCE verifier — waits here where the browser cannot touch it.
    let session_id = uuid::Uuid::new_v4().to_string();
    let pkce = supports_pkce(&provider).then(pkce_pair);
    if let Err(e) = put_oauth_session(
        &state.db,
        &session_id,
        &provider,
        return_url,
        rust_state,
        pkce.as_ref().map(|(v, _)| v.as_str()),
        key_hash.as_deref(),
    )
    .await
    {
        tracing::error!(error = %e, "oauth session store failed");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "could not start oauth session");
    }
    let proxy_state = session_id;

    // Standard OAuth authorize redirect.
    let mut url = match reqwest::Url::parse(&cfg.auth_url) {
        Ok(u) => u,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "bad auth_url"),
    };
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("client_id", &cfg.client_id)
            .append_pair("redirect_uri", &cfg.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("state", &proxy_state);
        if !cfg.scopes.is_empty() {
            qp.append_pair("scope", &cfg.scopes.join(" "));
        }
        // PKCE (RFC 7636): the S256 challenge goes out here, the verifier at
        // the token exchange. RFC 9700 asks for it on every authorization-code
        // flow, confidential clients included — an intercepted code is
        // worthless without the verifier that only `oauth_session` holds.
        if let Some((_, challenge)) = &pkce {
            qp.append_pair("code_challenge", challenge)
                .append_pair("code_challenge_method", "S256");
        }
        match provider.as_str() {
            "google" => {
                // `include_granted_scopes` makes a reconnect add the new
                // scopes to an owner's existing grant, so a box signed in
                // before a scope was added gets it by reconnecting.
                qp.append_pair("access_type", "offline")
                    .append_pair("prompt", "consent")
                    .append_pair("include_granted_scopes", "true");
            }
            // No `include_granted_scopes`: with it, Google would add the
            // owner's mail and calendar grants to this token too.
            "youtube" => {
                qp.append_pair("access_type", "offline").append_pair("prompt", "consent");
            }
            "strava" => {
                qp.append_pair("approval_prompt", "auto");
            }
            "notion" => {
                qp.append_pair("owner", "user");
            }
            _ => {}
        }
    }
    Redirect::to(url.as_str()).into_response()
}

// ─────────────────────────────────────────────────────────────────────────
// Plaid Hosted Link
//
// Plaid is not an OAuth provider, so it does not fit the code/authorize shape
// the other three share. We use **Hosted Link**: Plaid hosts the whole Link
// flow (including each bank's own OAuth round-trip) at a URL it gives us, then
// redirects the browser to our `completion_redirect_uri` when the session ends.
//
// Two properties of that contract drive the design here:
//
//  1. The completion redirect carries NO result — not the public_token, not
//     even success-vs-exit. You learn the outcome by calling `/link/token/get`
//     with the *link_token*, which means the callback needs a link_token that
//     only `/plaid/start` ever saw.
//  2. The completion URI must be registered in the Plaid dashboard and is
//     matched exactly, so it cannot carry a per-session query param.
//
// Hence `plaid_link_session`: `/plaid/start` parks {link_token, return_url,
// rust_state} and hands the browser a first-party session cookie; the callback
// reads the cookie, polls Plaid, and bounces back to the box exactly like the
// OAuth providers do. Plaid owns the bank-OAuth leg end to end, so there is no
// `receivedRedirectUri` / `oauth_state_id` resume dance on our side at all.
// ─────────────────────────────────────────────────────────────────────────

/// Hosted Link URL lifetime, and therefore the session row + cookie lifetime.
/// Plaid's own default when it isn't delivering the URL itself is 30 minutes;
/// matching it keeps all three clocks the same.
const PLAID_LINK_TTL_SECS: i64 = 1800;

/// Session cookie name. Scoped to `/plaid` so it is never sent to the other
/// providers' routes.
const PLAID_SESSION_COOKIE: &str = "virtues_plaid_session";

/// `/link/token/create` body for a Hosted Link session. Pure so the shape is
/// unit-testable without a Plaid account.
fn plaid_link_token_body(cfg: &ProviderCfg, completion_redirect_uri: &str) -> Value {
    json!({
        "client_id": cfg.client_id,
        "secret": cfg.client_secret,
        "client_name": "Virtues",
        // TODO(2026-09-29): give each box its own `client_user_id`. One
        // constant for the fleet makes every box one user in Plaid's
        // dashboard; `/plaid/start` is an unauthenticated browser GET, so this
        // needs start to carry a bearer identity first.
        "user": { "client_user_id": "virtues-user" },
        "products": ["transactions"],
        // TODO(2026-09-29): add `optional_products: ["investments",
        // "liabilities"]` once the Plaid account is enabled for them. Until
        // then Plaid rejects the whole `link/token/create` with
        // INVALID_PRODUCT, breaking every connect. The plaid_investments_sync
        // and plaid_liabilities_sync actions no-op on PRODUCTS_NOT_SUPPORTED
        // until it is added. See agents/record/plaid.md.
        "country_codes": ["US"],
        "language": "en",
        // No top-level `redirect_uri`: that is the *self-hosted* Link OAuth
        // contract, where our own page has to relaunch Link with
        // `receivedRedirectUri` after the bank bounces back. Hosted Link keeps
        // that leg inside Plaid, and mixing the two is what hung the flow
        // before. `completion_redirect_uri` is the only redirect we own.
        "hosted_link": {
            "completion_redirect_uri": completion_redirect_uri,
            "url_lifetime_seconds": PLAID_LINK_TTL_SECS,
        },
    })
}

async fn plaid_start(
    state: &AppState,
    cfg: &ProviderCfg,
    return_url: &str,
    rust_state: &str,
    key_hash: Option<&[u8]>,
) -> axum::response::Response {
    let body = plaid_link_token_body(cfg, &cfg.redirect_uri);
    let resp = state
        .http_client
        .post(format!("{}/link/token/create", state.config.plaid_base_url))
        .json(&body)
        .send()
        .await;
    let v = match json_ok(resp).await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, &format!("plaid link_token failed: {e}")),
    };
    let (Some(link_token), Some(hosted_link_url)) = (
        v.get("link_token").and_then(|x| x.as_str()),
        v.get("hosted_link_url").and_then(|x| x.as_str()),
    ) else {
        // A link_token without a hosted_link_url means the `hosted_link` block
        // was rejected or ignored — fail loudly rather than falling back to the
        // self-hosted webview shape, which cannot complete (see module note).
        return err(
            StatusCode::BAD_GATEWAY,
            "plaid link/token/create returned no hosted_link_url",
        );
    };

    let session_id = uuid::Uuid::new_v4().to_string();
    if let Err(e) =
        put_link_session(&state.db, &session_id, link_token, return_url, rust_state, key_hash).await
    {
        tracing::error!(error = %e, "plaid link session store failed");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "could not start plaid session");
    }

    let mut headers = HeaderMap::new();
    headers.insert(header::LOCATION, match hosted_link_url.parse() {
        Ok(v) => v,
        Err(_) => return err(StatusCode::BAD_GATEWAY, "plaid returned an unusable hosted_link_url"),
    });
    if let Ok(c) = session_cookie(&session_id, &cfg.redirect_uri).parse() {
        headers.insert(header::SET_COOKIE, c);
    }
    (StatusCode::FOUND, headers).into_response()
}

/// Session cookie for the Hosted Link round-trip. `SameSite=Lax` is what makes
/// this work: Plaid's completion redirect is a top-level cross-site GET
/// navigation, which Lax still sends the cookie on (Strict would not).
/// `Secure` is conditional so a plain-http dev proxy can still round-trip.
fn session_cookie(session_id: &str, completion_uri: &str) -> String {
    let mut c = format!(
        "{PLAID_SESSION_COOKIE}={session_id}; Path=/plaid; Max-Age={PLAID_LINK_TTL_SECS}; HttpOnly; SameSite=Lax"
    );
    if completion_uri.starts_with("https://") {
        c.push_str("; Secure");
    }
    c
}

fn read_session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| k.trim() == PLAID_SESSION_COOKIE)
        .map(|(_, v)| v.trim().to_string())
}

async fn put_link_session(
    db: &sqlx::PgPool,
    session_id: &str,
    link_token: &str,
    return_url: &str,
    rust_state: &str,
    key_hash: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    // Opportunistic sweep: this table's only writer is this function, so
    // expired rows are collected here instead of by a cron nobody would own.
    let _ = sqlx::query("DELETE FROM plaid_link_session WHERE expires_at < now()")
        .execute(db)
        .await;
    sqlx::query(
        "INSERT INTO plaid_link_session (session_id, link_token, return_url, rust_state, key_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(secs => $6))",
    )
    .bind(session_id)
    .bind(link_token)
    .bind(return_url)
    .bind(rust_state)
    .bind(key_hash)
    .bind(PLAID_LINK_TTL_SECS as f64)
    .execute(db)
    .await
    .map(|_| ())
}

/// `(link_token, return_url, rust_state, key_hash)` from `plaid_link_session`.
type LinkSession = (String, String, String, Option<Vec<u8>>);

/// Single-use read: the row is deleted as it is returned, so a replayed
/// completion redirect can't re-exchange the session.
async fn take_link_session(
    db: &sqlx::PgPool,
    session_id: &str,
) -> Result<Option<LinkSession>, sqlx::Error> {
    sqlx::query_as(
        "DELETE FROM plaid_link_session
          WHERE session_id = $1 AND expires_at > now()
          RETURNING link_token, return_url, rust_state, key_hash",
    )
    .bind(session_id)
    .fetch_optional(db)
    .await
}

// ─────────────────────────────────────────────────────────────────────────
// oauth_session — server-side state for the authorize-code providers
// ─────────────────────────────────────────────────────────────────────────

/// How long an authorize round-trip may take. Google's consent screen plus a
/// 2FA prompt fits comfortably; a link left open overnight does not, and
/// should not.
const OAUTH_SESSION_TTL_SECS: i64 = 600;

/// Providers whose token endpoint honors `code_verifier`. Google documents
/// PKCE for web-server clients; Strava's authorize endpoint accepts it, and
/// X's refuses a sign-in without it. Notion's does not, and sending an
/// unknown parameter is not free — an authorize URL it rejects is a connect
/// that fails on a screen we do not own. Add a provider here only after a
/// successful round-trip against it, or when its docs require PKCE.
fn supports_pkce(provider: &str) -> bool {
    matches!(provider, "google" | "youtube" | "strava" | "x")
}

/// A PKCE `(verifier, S256 challenge)` pair. The verifier is 64 hex chars from
/// two v4 UUIDs — 244 bits of entropy, inside RFC 7636's 43–128 unreserved-
/// character window. The challenge is base64url(sha256(verifier)), unpadded,
/// as the RFC specifies.
fn pkce_pair() -> (String, String) {
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

async fn put_oauth_session(
    db: &sqlx::PgPool,
    session_id: &str,
    provider: &str,
    return_url: &str,
    rust_state: &str,
    code_verifier: Option<&str>,
    key_hash: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    // Opportunistic sweep, as for plaid_link_session: this is the table's
    // only inserter, so expired rows are collected here instead of by a cron
    // nobody would own. Consumed rows go with them once they age out.
    let _ = sqlx::query("DELETE FROM oauth_session WHERE expires_at < now()")
        .execute(db)
        .await;
    sqlx::query(
        "INSERT INTO oauth_session
            (session_id, provider, return_url, rust_state, code_verifier, key_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7))",
    )
    .bind(session_id)
    .bind(provider)
    .bind(return_url)
    .bind(rust_state)
    .bind(code_verifier)
    .bind(key_hash)
    .bind(OAUTH_SESSION_TTL_SECS as f64)
    .execute(db)
    .await
    .map(|_| ())
}

/// The row a callback may act on: this provider's, unexpired, and not yet
/// past the callback (`exchange_sig IS NULL`). A second callback for the same
/// session — a refreshed success page, a replayed URL — finds nothing.
async fn oauth_session_for_callback(
    db: &sqlx::PgPool,
    session_id: &str,
    provider: &str,
) -> Result<Option<(String, String, Option<String>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT return_url, rust_state, code_verifier FROM oauth_session
          WHERE session_id = $1 AND provider = $2
            AND expires_at > now() AND exchange_sig IS NULL",
    )
    .bind(session_id)
    .bind(provider)
    .fetch_optional(db)
    .await
}

/// Record which exchange_token this session minted, so `/exchange` can burn
/// it. Guarded on `exchange_sig IS NULL` so two callbacks racing on one
/// session cannot both mint — the loser's token was never bound to anything
/// and will fail at exchange.
async fn bind_exchange_sig(
    db: &sqlx::PgPool,
    session_id: &str,
    sig: &str,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE oauth_session SET exchange_sig = $2
          WHERE session_id = $1 AND exchange_sig IS NULL",
    )
    .bind(session_id)
    .bind(sig)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// Single-use: mark the session consumed by the token's signature. `false`
/// means the token was already spent, never bound, or its session expired —
/// all of which read the same to the caller, and should.
async fn consume_exchange(db: &sqlx::PgPool, sig: &str) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE oauth_session SET consumed_at = now()
          WHERE exchange_sig = $1 AND consumed_at IS NULL AND expires_at > now()",
    )
    .bind(sig)
    .execute(db)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// Whose key registered the session that minted this sig. The outer `None` is
/// a sig with no live, unspent session; `Some(None)` is a session started
/// without a ticket, by a box that predates `/sessions`.
async fn exchange_owner(db: &sqlx::PgPool, sig: &str) -> Result<Option<Option<Vec<u8>>>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT key_hash FROM oauth_session
          WHERE exchange_sig = $1 AND consumed_at IS NULL AND expires_at > now()",
    )
    .bind(sig)
    .fetch_optional(db)
    .await
}

/// Whether `/start` and `/exchange` refuse connects that no box registered.
/// Off while released boxes still start connects without a ticket; the
/// `unregistered_start` log line counts them. Turn it on with
/// `OAUTH_REQUIRE_REGISTERED=1` once that count is near zero.
fn require_registered() -> bool {
    matches!(env("OAUTH_REQUIRE_REGISTERED").as_str(), "1" | "true")
}

/// The caller's box key, if it sent one. Every box release since v0.1.1 sends
/// it on `/exchange` and `/refresh`. `/sessions` and `/refresh` require it
/// ([`check_caller_key`]), and so does `/exchange` ([`admit_exchange`]). The
/// browser routes (`/start`, `/callback`) cannot carry it.
fn caller_api_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("x-virtues-api-key")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Whether the caller sent a box key we issued. Only the key matters, not
/// the wallet: an owner who never paid, or whose subscription lapsed, keeps
/// their sources syncing. The error names no account, so nothing downstream
/// can log one.
async fn check_caller_key(
    db: &sqlx::PgPool,
    blocklist: &Blocklist,
    headers: &HeaderMap,
) -> Result<(), BearerError> {
    let key = caller_api_key(headers).ok_or(BearerError::MissingHeader)?;
    resolve_box_key(db, blocklist, &key).await.map(|_| ())
}

// ─────────────────────────────────────────────────────────────────────────
// GET /{provider}/callback
// ─────────────────────────────────────────────────────────────────────────

async fn callback(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> axum::response::Response {
    let Some(cfg) = provider_cfg(&provider) else {
        return err(StatusCode::NOT_FOUND, "unknown provider");
    };

    // Plaid's completion redirect carries nothing at all — no code, no state,
    // no outcome. Everything comes from the session cookie + `/link/token/get`.
    if provider == "plaid" {
        return plaid_callback(&state, &cfg, &headers).await;
    }

    // `state` is our session id and nothing else. Where to return, and the
    // box's own signed state, come from the row we wrote at `/start` — the
    // browser carried an opaque handle and gets no say in the destination.
    let Some(session_id) = q.get("state").filter(|s| !s.is_empty()) else {
        return err(StatusCode::BAD_REQUEST, "missing state");
    };
    let session = match oauth_session_for_callback(&state.db, session_id, &provider).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::BAD_REQUEST, "unknown or expired oauth session"),
        Err(e) => {
            tracing::error!(error = %e, "oauth session lookup failed");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "oauth session lookup failed");
        }
    };
    let (return_url, rust_state, code_verifier) = session;

    if q.get("error").is_some() {
        return redirect_back(&return_url, &rust_state, "error", "provider_error");
    }

    // Exchange the provider's code → {secrets, metadata, expires_in, scopes}.
    // (Plaid returned above; it has no authorization code to exchange.)
    let exchanged = match provider.as_str() {
        "google" | "youtube" | "strava" | "notion" | "x" => {
            exchange_oauth_code(&state, &provider, &cfg, &q, code_verifier.as_deref()).await
        }
        _ => Err("unknown provider".into()),
    };
    let payload = match exchanged {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("oauth {provider} callback exchange failed: {e}");
            return redirect_back(&return_url, &rust_state, "error", "token_exchange_failed");
        }
    };

    let secret = match exchange_secret() {
        Ok(s) => s,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let token = match virtues_helpers::crypto::sign_exchange_token(
        &secret,
        &provider,
        payload.secrets,
        payload.metadata,
        payload.expires_in,
        payload.scopes,
    ) {
        Ok(t) => t,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("sign failed: {e}")),
    };
    // Bind the token to its session before the browser ever sees it, so the
    // box's `/exchange` can spend it exactly once.
    let sig = token.rsplit('.').next().unwrap_or_default();
    match bind_exchange_sig(&state.db, session_id, sig).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::BAD_REQUEST, "oauth session already completed"),
        Err(e) => {
            tracing::error!(error = %e, "oauth session bind failed");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "oauth session bind failed");
        }
    }
    redirect_back(&return_url, &rust_state, "exchange_token", &token)
}

/// Providers whose token endpoint takes the client secret in a Basic header
/// instead of the form body.
fn uses_basic_auth(provider: &str) -> bool {
    matches!(provider, "notion" | "x")
}

/// The Basic header for `cfg`'s client id and secret.
fn basic_auth(cfg: &ProviderCfg) -> String {
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", cfg.client_id, cfg.client_secret));
    format!("Basic {basic}")
}

/// Normalized payload before signing / on exchange-out.
struct Normalized {
    secrets: Value,
    metadata: Value,
    expires_in: Option<i64>,
    scopes: Option<Vec<String>>,
}

async fn exchange_oauth_code(
    state: &AppState,
    provider: &str,
    cfg: &ProviderCfg,
    q: &HashMap<String, String>,
    code_verifier: Option<&str>,
) -> Result<Normalized, String> {
    let code = q.get("code").ok_or("missing code")?;

    // Build the token request (Notion and X use Basic auth + omit the secret
    // in the body; Google includes redirect_uri; Strava omits it).
    let mut form: Vec<(&str, &str)> = vec![("grant_type", "authorization_code"), ("code", code)];
    // The PKCE half the session held back. Only present for providers we
    // sent a challenge to (`supports_pkce`).
    if let Some(v) = code_verifier {
        form.push(("code_verifier", v));
    }
    let mut req = state.http_client.post(&cfg.token_url);
    if uses_basic_auth(provider) {
        req = req.header(header::AUTHORIZATION, basic_auth(cfg));
        form.push(("redirect_uri", &cfg.redirect_uri));
    } else {
        form.push(("client_id", &cfg.client_id));
        form.push(("client_secret", &cfg.client_secret));
        if matches!(provider, "google" | "youtube") {
            form.push(("redirect_uri", &cfg.redirect_uri));
        }
    }
    let v = send_form(req, &form).await?;

    let access = v.get("access_token").and_then(|x| x.as_str()).ok_or("no access_token")?.to_string();
    match provider {
        "google" | "youtube" | "x" => {
            let scope = v.get("scope").and_then(|x| x.as_str()).map(String::from);
            Ok(Normalized {
                secrets: json!({ "access_token": access, "refresh_token": v.get("refresh_token") }),
                metadata: json!({ "granted_scopes": scope }),
                expires_in: v.get("expires_in").and_then(|x| x.as_i64()),
                scopes: scope.map(|s| s.split(' ').map(String::from).collect()),
            })
        }
        "strava" => Ok(Normalized {
            secrets: json!({
                "access_token": access,
                "refresh_token": v.get("refresh_token"),
                "expires_at": v.get("expires_at"),
            }),
            metadata: json!({ "athlete": v.get("athlete") }),
            expires_in: v.get("expires_in").and_then(|x| x.as_i64()),
            scopes: None,
        }),
        "notion" => Ok(Normalized {
            secrets: json!({
                "access_token": access,
                "bot_id": v.get("bot_id"),
                "workspace_id": v.get("workspace_id"),
            }),
            metadata: json!({
                "workspace_name": v.get("workspace_name"),
                "workspace_icon": v.get("workspace_icon"),
                "owner": v.get("owner"),
            }),
            expires_in: None,
            scopes: None,
        }),
        _ => Err("unknown provider".into()),
    }
}

/// The Hosted Link return leg. Reached with an empty query string, so the whole
/// session comes from the cookie: link_token to ask Plaid what happened, plus
/// the box's return_url + state to bounce back to.
async fn plaid_callback(
    state: &AppState,
    cfg: &ProviderCfg,
    headers: &HeaderMap,
) -> axum::response::Response {
    let session = match read_session_cookie(headers) {
        Some(id) => match take_link_session(&state.db, &id).await {
            Ok(session) => session.map(|row| (id, row)),
            Err(e) => {
                tracing::error!(error = %e, "plaid link session lookup failed");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "plaid session lookup failed");
            }
        },
        None => None,
    };
    // No cookie or no live row: we don't know which box started this, so there
    // is nowhere to bounce back to. Explain it instead of 400-ing into a blank
    // page — the user is sitting in front of this.
    let Some((session_id, (link_token, return_url, rust_state, key_hash))) = session else {
        return plaid_session_lost_page();
    };
    if !is_valid_return_url(&return_url) {
        return err(StatusCode::BAD_REQUEST, "invalid return_url in session");
    }

    // Hosted Link reports the outcome only through `/link/token/get`.
    let body = json!({
        "client_id": cfg.client_id,
        "secret": cfg.client_secret,
        "link_token": link_token,
    });
    let resp = state
        .http_client
        .post(format!("{}/link/token/get", state.config.plaid_base_url))
        .json(&body)
        .send()
        .await;
    let session_info = match json_ok(resp).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("plaid link/token/get failed: {e}");
            return finish_plaid(&return_url, &rust_state, "error", "token_exchange_failed", cfg);
        }
    };

    // Plaid fires the completion redirect whether the user linked an account or
    // backed out, so "no public_token" is the ordinary cancel path — not an
    // error to show. It is ALSO what a response-shape drift would look like,
    // though, and those two must not be indistinguishable: log the session's
    // key set (keys only — these payloads carry tokens) so a first live run can
    // tell "the user cancelled" from "Plaid renamed a field on us".
    let Some(public_token) = extract_public_token(&session_info) else {
        tracing::info!(
            sessions = session_info
                .get("link_sessions")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0),
            shape = %describe_session_shape(&session_info),
            "plaid hosted link finished without a public_token"
        );
        return finish_plaid(&return_url, &rust_state, "error", "connect_cancelled", cfg);
    };

    let exchanged = exchange_plaid_public_token(
        state,
        cfg,
        &public_token,
        extract_institution(&session_info),
    )
    .await;
    let payload = match exchanged {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("plaid public_token exchange failed: {e}");
            return finish_plaid(&return_url, &rust_state, "error", "token_exchange_failed", cfg);
        }
    };

    let secret = match exchange_secret() {
        Ok(s) => s,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let token = match virtues_helpers::crypto::sign_exchange_token(
        &secret,
        "plaid",
        payload.secrets,
        payload.metadata,
        payload.expires_in,
        payload.scopes,
    ) {
        Ok(t) => t,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("sign failed: {e}")),
    };
    // Record the sig before the browser sees the token, as the authorize-code
    // callback does — otherwise `/exchange` has nothing to burn and refuses a
    // token that was never spent. If we cannot record it, the token is already
    // unspendable: bounce as a failure rather than hand over a dead token and
    // let the box discover it one HTTP call later.
    let sig = token.rsplit('.').next().unwrap_or_default();
    if let Err(e) = put_plaid_exchange_session(
        &state.db,
        &session_id,
        &return_url,
        &rust_state,
        sig,
        key_hash.as_deref(),
    )
    .await
    {
        tracing::error!(error = %e, "plaid exchange session store failed");
        return finish_plaid(&return_url, &rust_state, "error", "token_exchange_failed", cfg);
    }
    finish_plaid(&return_url, &rust_state, "exchange_token", &token, cfg)
}

/// Make a minted Plaid exchange_token spendable, exactly once.
///
/// The authorize-code providers already have their `oauth_session` row open at
/// the callback, so they only UPDATE it with the sig. Plaid's session lives in
/// `plaid_link_session` and is DELETED as it is read, so there is no row to
/// update and nothing carries the sig — `consume_exchange` then matches
/// nothing and every Plaid connect dies at the box's `/exchange` with
/// "already used or unknown", with the provider credential already minted and
/// now unreachable. The failure class: adding a single-use ledger keyed on one
/// table, while a second flow mints tokens without ever writing to it.
///
/// So insert the finished row here — the same shape the authorize-code path
/// leaves behind after its callback, differing only in that Plaid never had a
/// code_verifier and the row is born already past the callback.
async fn put_plaid_exchange_session(
    db: &sqlx::PgPool,
    session_id: &str,
    return_url: &str,
    rust_state: &str,
    sig: &str,
    key_hash: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    // Second inserter into this table, so it sweeps too: a fleet that only
    // ever connects banks would otherwise never collect its own expired rows.
    let _ = sqlx::query("DELETE FROM oauth_session WHERE expires_at < now()")
        .execute(db)
        .await;
    sqlx::query(
        "INSERT INTO oauth_session
            (session_id, provider, return_url, rust_state, exchange_sig, key_hash, expires_at)
         VALUES ($1, 'plaid', $2, $3, $4, $5, now() + make_interval(secs => $6))",
    )
    .bind(session_id)
    .bind(return_url)
    .bind(rust_state)
    .bind(sig)
    .bind(key_hash)
    .bind(OAUTH_SESSION_TTL_SECS as f64)
    .execute(db)
    .await
    .map(|_| ())
}

/// `redirect_back` plus expiry of the session cookie — the row is already gone,
/// so leaving the cookie behind would only produce a confusing second attempt.
fn finish_plaid(
    return_url: &str,
    rust_state: &str,
    key: &str,
    val: &str,
    cfg: &ProviderCfg,
) -> axum::response::Response {
    let mut resp = redirect_back(return_url, rust_state, key, val);
    let cleared = format!(
        "{PLAID_SESSION_COOKIE}=; Path=/plaid; Max-Age=0; HttpOnly; SameSite=Lax{}",
        if cfg.redirect_uri.starts_with("https://") { "; Secure" } else { "" }
    );
    if let Ok(v) = cleared.parse() {
        resp.headers_mut().insert(header::SET_COOKIE, v);
    }
    resp
}

/// Pull the public_token out of a `/link/token/get` response.
///
/// `results.item_add_results[].public_token` is the current shape;
/// `on_success.public_token` is the legacy one and still populated for
/// single-Item sessions. Sessions are ordered oldest-first, so scan from the
/// back: a user who exited once and retried in the same Hosted Link URL has
/// several, and the last successful one is the one they meant.
fn extract_public_token(session_info: &Value) -> Option<String> {
    let sessions = session_info.get("link_sessions")?.as_array()?;
    sessions.iter().rev().find_map(|s| {
        let from_results = s
            .get("results")
            .and_then(|r| r.get("item_add_results"))
            .and_then(|r| r.as_array())
            .and_then(|arr| {
                arr.iter()
                    .find_map(|i| i.get("public_token").and_then(|t| t.as_str()))
            });
        from_results
            .or_else(|| {
                s.get("on_success")
                    .and_then(|o| o.get("public_token"))
                    .and_then(|t| t.as_str())
            })
            .map(String::from)
    })
}

/// Key names only, never values — a `/link/token/get` response carries
/// public_tokens. Enough to tell a genuine user-exit (`exit` populated,
/// `item_add_results` empty) from a schema that moved under us (neither key
/// present at all).
fn describe_session_shape(session_info: &Value) -> String {
    let Some(sessions) = session_info.get("link_sessions").and_then(|v| v.as_array()) else {
        let top: Vec<&str> = session_info
            .as_object()
            .map(|o| o.keys().map(String::as_str).collect())
            .unwrap_or_default();
        return format!("no link_sessions; top-level keys: {top:?}");
    };
    sessions
        .iter()
        .map(|s| {
            let keys: Vec<&str> = s
                .as_object()
                .map(|o| o.keys().map(String::as_str).collect())
                .unwrap_or_default();
            let adds = s
                .get("results")
                .and_then(|r| r.get("item_add_results"))
                .and_then(|r| r.as_array())
                .map(|a| a.len());
            format!("{{keys: {keys:?}, item_add_results: {adds:?}}}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Institution `(id, name)` from the same response, when Plaid included it.
/// Best-effort: it is a display label, and `plaid_accounts_sync` falls back to
/// "Unknown" without it.
fn extract_institution(session_info: &Value) -> Option<(String, String)> {
    let sessions = session_info.get("link_sessions")?.as_array()?;
    sessions.iter().rev().find_map(|s| {
        let inst = s
            .get("results")
            .and_then(|r| r.get("item_add_results"))
            .and_then(|r| r.as_array())
            .and_then(|arr| arr.iter().find_map(|i| i.get("institution")))
            .or_else(|| {
                s.get("on_success")
                    .and_then(|o| o.get("metadata"))
                    .and_then(|m| m.get("institution"))
            })?;
        let name = inst.get("name").and_then(|v| v.as_str())?.to_string();
        let id = inst
            .get("institution_id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        Some((id, name))
    })
}

async fn exchange_plaid_public_token(
    state: &AppState,
    cfg: &ProviderCfg,
    public_token: &str,
    institution: Option<(String, String)>,
) -> Result<Normalized, String> {
    let body = json!({
        "client_id": cfg.client_id,
        "secret": cfg.client_secret,
        "public_token": public_token,
    });
    let resp = state
        .http_client
        .post(format!(
            "{}/item/public_token/exchange",
            state.config.plaid_base_url
        ))
        .json(&body)
        .send()
        .await;
    let v = json_ok(resp).await?;
    let access = v.get("access_token").and_then(|x| x.as_str()).ok_or("no access_token")?;

    // `institution_name` is what `plaid_accounts_sync` stamps on every account
    // row and what names the credential in the UI; without it every connected
    // bank reads "Unknown". Prefer what the Link session already told us, and
    // only fall back to the two-call lookup if it didn't.
    let institution = match institution {
        Some(i) => Some(i),
        None => plaid_lookup_institution(state, cfg, access).await,
    };
    let (institution_id, institution_name) = match institution {
        Some((id, name)) => (Value::String(id), Value::String(name)),
        None => (Value::Null, Value::Null),
    };

    Ok(Normalized {
        secrets: json!({ "access_token": access }),
        metadata: json!({
            "item_id": v.get("item_id"),
            "institution_id": institution_id,
            // `institution_name` is the Plaid-shaped key `plaid_accounts_sync`
            // reads; `display_name` is the provider-agnostic one the box uses to
            // title a credential, so core never has to know what an institution
            // is. Same string, two audiences.
            "institution_name": institution_name.clone(),
            "display_name": institution_name,
        }),
        expires_in: None,
        scopes: None,
    })
}

/// `/item/get` → institution_id → `/institutions/get_by_id` → name. Two extra
/// calls, once per connect, and entirely best-effort: any failure just leaves
/// the label unset rather than failing a connect that otherwise succeeded.
async fn plaid_lookup_institution(
    state: &AppState,
    cfg: &ProviderCfg,
    access_token: &str,
) -> Option<(String, String)> {
    let item = json_ok(
        state
            .http_client
            .post(format!("{}/item/get", state.config.plaid_base_url))
            .json(&json!({
                "client_id": cfg.client_id,
                "secret": cfg.client_secret,
                "access_token": access_token,
            }))
            .send()
            .await,
    )
    .await
    .ok()?;
    let institution_id = item
        .get("item")
        .and_then(|i| i.get("institution_id"))
        .and_then(|v| v.as_str())?
        .to_string();

    let inst = json_ok(
        state
            .http_client
            .post(format!("{}/institutions/get_by_id", state.config.plaid_base_url))
            .json(&json!({
                "client_id": cfg.client_id,
                "secret": cfg.client_secret,
                "institution_id": institution_id,
                "country_codes": ["US"],
            }))
            .send()
            .await,
    )
    .await
    .ok()?;
    let name = inst
        .get("institution")
        .and_then(|i| i.get("name"))
        .and_then(|v| v.as_str())?
        .to_string();
    Some((institution_id, name))
}

/// Shown when the completion redirect arrives without a usable session — the
/// cookie was cleared, blocked, or the 30-minute window lapsed. We genuinely
/// cannot route the user onward here (the return_url lived in that row), so the
/// only honest move is to say what happened and send them back to the app.
fn plaid_session_lost_page() -> axum::response::Response {
    let body = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <meta name="referrer" content="no-referrer">
  <title>Session expired — Virtues</title>
  <style>
    body { font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto,
           "Helvetica Neue", Arial, sans-serif; max-width: 480px; margin: 0 auto;
           padding: 64px 24px; color: #1f2937; background: #f9fafb; line-height: 1.5;
           text-align: center; }
    h1 { font-size: 22px; margin: 0 0 8px; }
    p  { font-size: 15px; color: #4b5563; margin: 0; }
  </style>
</head>
<body>
  <h1>This connection attempt expired</h1>
  <p>Nothing was connected. Open Virtues and start the bank connection again.</p>
</body>
</html>"#;
    html_page(StatusCode::OK, body)
}

// ─────────────────────────────────────────────────────────────────────────
// POST /{provider}/exchange/{token}
// ─────────────────────────────────────────────────────────────────────────

async fn exchange(
    State(state): State<Arc<AppState>>,
    Path((provider, token)): Path<(String, String)>,
    headers: HeaderMap,
) -> axum::response::Response {
    if provider_cfg(&provider).is_none() {
        return err(StatusCode::NOT_FOUND, "unknown provider");
    }
    let secret = match exchange_secret() {
        Ok(s) => s,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let claims = match virtues_helpers::crypto::verify_exchange_token(&secret, &token, &provider) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(provider = %provider, code = "invalid_exchange_token", "oauth exchange refused");
            return err(StatusCode::BAD_REQUEST, &format!("invalid exchange_token: {e}"));
        }
    };
    // Signature verified; now spend it. The HMAC alone made a token
    // *unforgeable*; this makes it *single-use* — the five-minute window was
    // wide enough for anything that saw the redirect URL to replay it.
    let sig = token.rsplit('.').next().unwrap_or_default();
    if let Some(refused) = admit_exchange(&state.db, &state.blocklist, &headers, &provider, sig).await {
        return refused;
    }
    match consume_exchange(&state.db, sig).await {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!(provider = %provider, code = "spent_exchange_token", "oauth exchange refused");
            return err(StatusCode::BAD_REQUEST, "exchange_token already used or unknown");
        }
        Err(e) => {
            tracing::error!(error = %e, "oauth exchange consume failed");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "exchange bookkeeping failed");
        }
    }
    if provider == "plaid" {
        if let Some(refused) = admit_bank(&state, &headers, &claims.secrets, &claims.metadata).await {
            return refused;
        }
    }
    Json(json!({
        "secrets": claims.secrets,
        "metadata": claims.metadata,
        "expires_in": claims.expires_in,
        "scopes": claims.scopes,
    }))
    .into_response()
}

/// Whether this caller may spend the exchange token whose signature is `sig`.
/// `Some` is the refusal to return. `/exchange` asks before the spend, so a
/// refused caller does not burn the owner's token.
///
/// The token travels through the browser and can reach whatever address the
/// browser was sent to, so holding it proves nothing. Every caller needs a
/// server key we issued and have not blocked. A registered connect needs the
/// key that registered it. A connect started without a ticket, by a server
/// that predates `/sessions`, accepts any such key until
/// `OAUTH_REQUIRE_REGISTERED` refuses it outright. Linked servers on every
/// release send their key here, so a caller with no key is either a server
/// that was never linked or someone who caught a token on its way to another
/// server.
async fn admit_exchange(
    db: &sqlx::PgPool,
    blocklist: &Blocklist,
    headers: &HeaderMap,
    provider: &str,
    sig: &str,
) -> Option<axum::response::Response> {
    let refuse = |status: StatusCode, code: &str, msg: &str| {
        tracing::warn!(provider = %provider, code, "oauth exchange refused");
        Some((status, Json(json!({ "error": msg, "code": code }))).into_response())
    };
    let registered_by = match exchange_owner(db, sig).await {
        Ok(Some(registered_by)) => registered_by,
        // Spent, expired or never bound: `consume_exchange` refuses it with
        // the usual answer.
        Ok(None) => return None,
        Err(e) => {
            tracing::error!(error = %e, "oauth exchange owner lookup failed");
            return Some(err(StatusCode::INTERNAL_SERVER_ERROR, "exchange bookkeeping failed"));
        }
    };
    if registered_by.is_none() && require_registered() {
        return refuse(
            StatusCode::FORBIDDEN,
            "unregistered_exchange",
            "This connect was not registered by a server. Update your Virtues server, then connect again.",
        );
    }
    let Some(key) = caller_api_key(headers) else {
        return refuse(
            StatusCode::UNAUTHORIZED,
            "missing_key",
            "This server is not linked to a Virtues account. Link it, then connect again.",
        );
    };
    match resolve_box_key(db, blocklist, &key).await {
        Ok(_) => {}
        Err(BearerError::Internal(e)) => {
            tracing::error!(provider = %provider, error = %e, "oauth exchange key lookup failed");
            return Some(err(StatusCode::INTERNAL_SERVER_ERROR, "key lookup failed"));
        }
        Err(refused) => {
            use virtues_helpers::error::StructuredError;
            let status = StatusCode::from_u16(refused.status()).unwrap_or(StatusCode::UNAUTHORIZED);
            return refuse(status, refused.code(), &refused.message());
        }
    }
    match registered_by {
        Some(expected) if key_hash(&key) != expected => refuse(
            StatusCode::FORBIDDEN,
            "wrong_box_key",
            "this exchange_token belongs to the server that registered the connect",
        ),
        _ => None,
    }
}

/// Count a newly linked bank against the account's limit (`crate::banks`).
/// `Some` is the refusal to return: the account is at the limit, and the bank
/// has been removed from Plaid so it never bills. `None` lets the exchange
/// finish.
///
/// A box that sent no key, or a key we did not issue, is not counted: every
/// box release since v0.1.1 sends one, and a box without a live subscription
/// cannot read bank data through `routes/plaid.rs` anyway. A failed lookup or
/// insert also lets the bank through, because refusing would lose a bank the
/// owner just linked over a fault of ours; it is logged. A bank that was not
/// recorded here is recorded by its first data call (`banks::claim`).
async fn admit_bank(
    state: &AppState,
    headers: &HeaderMap,
    secrets: &Value,
    metadata: &Value,
) -> Option<axum::response::Response> {
    let key = caller_api_key(headers)?;
    let account = match resolve_box_key(&state.db, &state.blocklist, &key).await {
        Ok(k) => k.account_id,
        Err(BearerError::Internal(e)) => {
            tracing::error!(error = %e, "plaid exchange key lookup failed; bank not counted");
            return None;
        }
        Err(_) => return None,
    };
    let Some(item_id) = metadata.get("item_id").and_then(|v| v.as_str()) else {
        tracing::warn!("plaid exchange without an item_id; bank not counted");
        return None;
    };
    let token = secrets.get("access_token").and_then(|v| v.as_str()).unwrap_or_default();
    match crate::banks::admit(&state.db, &account, item_id, token, crate::banks::max_banks()).await {
        Ok(crate::banks::Admit::Admitted) => None,
        Ok(crate::banks::Admit::AtLimit { max }) => {
            if !super::plaid::remove_refused(state, token).await {
                tracing::error!("bank refused at the limit, but Plaid did not confirm removing it");
            }
            Some(
                (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": format!("This account already has {max} linked banks, the most a subscription covers."),
                        "code": "bank_limit",
                    })),
                )
                    .into_response(),
            )
        }
        Err(e) => {
            tracing::error!(error = %e, "counting a linked bank failed; bank not counted");
            None
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// POST /{provider}/revoke
// ─────────────────────────────────────────────────────────────────────────

#[derive(serde::Deserialize)]
struct RevokeBody {
    #[serde(default)]
    secrets: Value,
}

/// The box lets go of a grant it got through this proxy: its owner
/// disconnected the source, or the box released it after a lapsed
/// subscription. The box calls this for every proxied source and knows
/// nothing about which providers need it; the provider's quirk lives here.
///
/// - plaid: remove the bank from Plaid, which ends its monthly fee, and free
///   its place under the account's bank limit.
/// - every other provider: nothing is held here, so there is nothing to do.
///
/// Needs only a box key we issued, not a live wallet, so a lapsed box can
/// still clean up.
async fn revoke(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RevokeBody>,
) -> axum::response::Response {
    if provider_cfg(&provider).is_none() {
        return err(StatusCode::NOT_FOUND, "unknown provider");
    }
    let Some(key) = caller_api_key(&headers) else {
        return refresh_err(StatusCode::UNAUTHORIZED, "missing_key", "box key required");
    };
    let account = match resolve_box_key(&state.db, &state.blocklist, &key).await {
        Ok(k) => k.account_id,
        Err(BearerError::Internal(e)) => {
            tracing::error!(provider = %provider, error = %e, "oauth revoke key lookup failed");
            return refresh_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "key lookup failed");
        }
        Err(e) => {
            use virtues_helpers::error::StructuredError;
            tracing::warn!(provider = %provider, code = e.code(), "oauth revoke refused");
            return refresh_err(StatusCode::UNAUTHORIZED, e.code(), "box key not recognized");
        }
    };
    match provider.as_str() {
        "plaid" => {
            let token = body.secrets.get("access_token").and_then(|v| v.as_str()).unwrap_or_default();
            super::plaid::remove_item(&state, &account, token).await
        }
        _ => StatusCode::NO_CONTENT.into_response(),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// POST /{provider}/refresh
// ─────────────────────────────────────────────────────────────────────────

#[derive(serde::Deserialize)]
struct RefreshBody {
    refresh_token: Option<String>,
}

async fn refresh(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RefreshBody>,
) -> axum::response::Response {
    let Some(cfg) = provider_cfg(&provider) else {
        return refresh_err(StatusCode::NOT_FOUND, "unknown_provider", "unknown provider");
    };
    // This route runs the refresh grant with our client_secret, and the secret
    // is what makes a stolen refresh token useless to anyone else. So it
    // serves only a linked box. Every box release since v0.1.1 sends its key
    // here. A released box reads any 4xx here as a refused grant and asks its
    // owner to reconnect, which does not help an unlinked box; a box that
    // reads `code` sees `missing_key` or `unknown_key` and does not ask.
    // The refusal is logged without the account: failed authentication is
    // logged, ordinary use is not.
    match check_caller_key(&state.db, &state.blocklist, &headers).await {
        Ok(()) => {}
        Err(BearerError::Internal(e)) => {
            tracing::error!(provider = %provider, error = %e, "oauth refresh key lookup failed");
            return refresh_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "key lookup failed");
        }
        Err(refused) => {
            use virtues_helpers::error::StructuredError;
            tracing::warn!(provider = %provider, code = refused.code(), "oauth refresh refused");
            let status = StatusCode::from_u16(refused.status()).unwrap_or(StatusCode::UNAUTHORIZED);
            return refresh_err(status, refused.code(), &refused.message());
        }
    }
    let Some(refresh_token) = body.refresh_token.filter(|s| !s.is_empty()) else {
        return refresh_err(StatusCode::BAD_REQUEST, "missing_refresh_token", "missing refresh_token");
    };

    // Notion + Plaid tokens are permanent — echo back in the canonical shape so
    // the credential-refresh cron is a no-op success.
    if provider == "notion" || provider == "plaid" {
        return Json(json!({
            "secrets": { "access_token": refresh_token },
            "metadata": {},
            "expires_in": Value::Null,
            "scopes": Value::Null,
        }))
        .into_response();
    }

    // Google / Strava / X: real refresh-token grant. X takes the secret in a
    // Basic header.
    let mut form: Vec<(&str, &str)> = vec![("grant_type", "refresh_token"), ("refresh_token", &refresh_token)];
    let mut req = state.http_client.post(&cfg.token_url);
    if uses_basic_auth(&provider) {
        req = req.header(header::AUTHORIZATION, basic_auth(&cfg));
    } else {
        form.push(("client_id", &cfg.client_id));
        form.push(("client_secret", &cfg.client_secret));
    }
    let v = match send_form(req, &form).await {
        Ok(v) => v,
        Err(e) => {
            let (status, body) = refresh_failure(&e);
            return (status, Json(body)).into_response();
        }
    };
    let Some(access) = v.get("access_token").and_then(|x| x.as_str()) else {
        return refresh_err(
            StatusCode::BAD_GATEWAY,
            "upstream_error",
            "no access_token in refresh response",
        );
    };
    // Google may omit a new refresh_token — preserve the old one.
    let new_refresh = v
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or(&refresh_token);

    let (secrets, expires_in, scopes) = if provider == "strava" {
        (
            json!({ "access_token": access, "refresh_token": new_refresh, "expires_at": v.get("expires_at") }),
            v.get("expires_in").and_then(|x| x.as_i64()).or(Some(21600)),
            Value::Null,
        )
    } else {
        let scope = v.get("scope").and_then(|x| x.as_str());
        (
            json!({ "access_token": access, "refresh_token": new_refresh }),
            v.get("expires_in").and_then(|x| x.as_i64()),
            scope.map(|s| json!(s.split(' ').collect::<Vec<_>>())).unwrap_or(Value::Null),
        )
    };
    let metadata = if provider == "strava" {
        json!({})
    } else {
        json!({ "granted_scopes": v.get("scope") })
    };
    Json(json!({ "secrets": secrets, "metadata": metadata, "expires_in": expires_in, "scopes": scopes }))
        .into_response()
}

// ─────────────────────────────────────────────────────────────────────────
// Small HTTP helpers
// ─────────────────────────────────────────────────────────────────────────

async fn send_form(
    req: reqwest::RequestBuilder,
    form: &[(&str, &str)],
) -> Result<Value, UpstreamError> {
    let resp = req.form(form).send().await;
    json_ok(resp).await
}

/// Why a call to a provider failed, kept to fields that cannot carry a secret.
///
/// F5: the upstream body never leaves `json_ok`. OAuth and Plaid error
/// responses can echo back caller-supplied secrets (notably Plaid
/// `public_token` on exchange failures), and these errors flow into
/// `tracing::warn!` and into answers to the box. What survives is the status
/// and an OAuth error code from [`OAUTH_ERROR_CODES`].
#[derive(Debug)]
enum UpstreamError {
    /// No usable answer: the request failed, or a success body was not JSON.
    NoAnswer(String),
    /// The provider answered with an error status.
    Refused { status: u16, code: Option<&'static str> },
}

impl std::fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAnswer(msg) => f.write_str(msg),
            Self::Refused { status, code: Some(code) } => write!(f, "upstream status {status} ({code})"),
            Self::Refused { status, code: None } => write!(f, "upstream status {status}"),
        }
    }
}

impl From<UpstreamError> for String {
    fn from(e: UpstreamError) -> Self {
        e.to_string()
    }
}

async fn json_ok(resp: reqwest::Result<reqwest::Response>) -> Result<Value, UpstreamError> {
    let resp = resp.map_err(|e| UpstreamError::NoAnswer(e.to_string()))?;
    let status = resp.status();
    if !status.is_success() {
        // An unreadable error body only means there is no code to report.
        let body = resp.text().await.unwrap_or_default();
        return Err(UpstreamError::Refused {
            status: status.as_u16(),
            code: oauth_error_code(&body),
        });
    }
    let body = resp.text().await.map_err(|e| UpstreamError::NoAnswer(e.to_string()))?;
    serde_json::from_str::<Value>(&body).map_err(|e| UpstreamError::NoAnswer(format!("bad json: {e}")))
}

/// The error codes an OAuth token endpoint answers with (RFC 6749, section 5.2).
const OAUTH_ERROR_CODES: [&str; 6] = [
    "invalid_request",
    "invalid_client",
    "invalid_grant",
    "unauthorized_client",
    "unsupported_grant_type",
    "invalid_scope",
];

/// The OAuth error code in a token endpoint's error body, when it is one of
/// [`OAUTH_ERROR_CODES`]. The result is always one of this file's own strings,
/// so nothing the provider or the caller wrote passes through it.
///
/// Strava answers with its own fault shape instead of `error`, for example
/// `{"message": "Bad Request", "errors": [{"resource": "RefreshToken",
/// "field": "refresh_token", "code": "invalid"}]}`. A fault on the refresh
/// token or the authorization code is a refused grant; a fault on the
/// application is a refused client. Other faults, such as a rate limit, have
/// no OAuth code.
fn oauth_error_code(body: &str) -> Option<&'static str> {
    let v: Value = serde_json::from_str(body).ok()?;
    if let Some(code) = v.get("error").and_then(|e| e.as_str()) {
        return OAUTH_ERROR_CODES.iter().copied().find(|known| *known == code);
    }
    v.get("errors")?.as_array()?.iter().find_map(|fault| {
        let field = |k: &str| fault.get(k).and_then(|x| x.as_str());
        match (field("resource")?, field("code")?) {
            ("RefreshToken" | "AuthorizationCode", "invalid") => Some("invalid_grant"),
            ("Application", "invalid") => Some("invalid_client"),
            _ => None,
        }
    })
}

/// An error answer from `/refresh`. `error` is the message every box reads.
/// `code` and `upstream_status` let a box tell a refused grant from every
/// other failure (`virtues_helpers::auth::proxy::is_refused_grant`); a box
/// released before them ignores both.
fn refresh_error_body(code: &str, upstream_status: Option<u16>, msg: &str) -> Value {
    json!({ "error": msg, "code": code, "upstream_status": upstream_status })
}

fn refresh_err(status: StatusCode, code: &str, msg: &str) -> axum::response::Response {
    (status, Json(refresh_error_body(code, None, msg))).into_response()
}

/// The answer when the provider fails a refresh: always 502, with the reason
/// in `code`. A box that reads `code` marks a refused grant (`invalid_grant`:
/// the owner revoked access, or the grant expired) for reconnecting, whatever
/// the status. A box released before `code` reads any 4xx from this route as
/// a refused grant and has no lock across its processes, so a 4xx here would
/// let one refresh mark a credential that another refresh had just renewed.
/// To those boxes a 502 is a failure worth retrying, which keeps the proxy
/// safe to deploy before or after any box release.
fn refresh_failure(e: &UpstreamError) -> (StatusCode, Value) {
    let (code, upstream_status) = match e {
        UpstreamError::Refused { status, code } => (code.unwrap_or("upstream_error"), Some(*status)),
        UpstreamError::NoAnswer(_) => ("upstream_error", None),
    };
    (
        StatusCode::BAD_GATEWAY,
        refresh_error_body(code, upstream_status, &format!("refresh failed: {e}")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_addresses_the_box_hands_out() {
        // The pair QR and `virtues link` print these; a connect started from one
        // must not die on the proxy.
        for url in [
            "http://192.168.1.40:7117/oauth/callback",
            "http://10.0.0.7:7117/oauth/callback",
            "http://172.16.5.2:7117/oauth/callback",
            "http://172.31.255.254:7117/oauth/callback",
            "http://virtues.local:7117/oauth/callback",
            "http://localhost:7117/oauth/callback",
            "http://127.0.0.1:7117/oauth/callback",
        ] {
            assert!(return_url_allowed(url, ""), "should accept {url}");
        }
    }

    #[test]
    fn a_public_name_passes_only_when_listed_and_over_https() {
        let listed = " demo.example.com ,Second.Example.com,";
        assert!(return_url_allowed("https://demo.example.com/oauth/callback", listed));
        assert!(return_url_allowed("https://second.example.com:8443/oauth/callback", listed));
        for url in [
            // Plain http would carry the exchange token in the clear.
            "http://demo.example.com/oauth/callback",
            // The list holds exact names: no subdomain, no suffix, no prefix.
            "https://a.demo.example.com/oauth/callback",
            "https://demo.example.com.evil.example/oauth/callback",
            "https://notdemo.example.com/oauth/callback",
            "https://example.com/oauth/callback",
        ] {
            assert!(!return_url_allowed(url, listed), "should reject {url}");
        }
        // With nothing listed no public name passes, our own domain included.
        for listed in ["", ",", " "] {
            assert!(!return_url_allowed("https://demo.example.com/oauth/callback", listed));
            assert!(!return_url_allowed("https://app.virtues.com/oauth/callback", listed));
        }
    }

    #[test]
    fn the_pages_refuse_script_framing_and_forms() {
        for page in [lan_continue_page("http://virtues.local:7117/oauth/callback?exchange_token=t"), plaid_session_lost_page()] {
            let csp = page.headers().get("content-security-policy").unwrap().to_str().unwrap();
            for part in ["default-src 'none'", "frame-ancestors 'none'", "form-action 'none'", "base-uri 'none'"] {
                assert!(csp.contains(part), "{csp}");
            }
            assert!(!csp.contains("script-src"), "{csp}");
        }
    }

    #[test]
    fn rejects_public_and_near_miss_addresses() {
        for url in [
            // An attacker's own server is the whole threat model.
            "https://evil.com/oauth/callback",
            "http://8.8.8.8/oauth/callback",
            // 172.15 and 172.32 sit just outside RFC 1918's 172.16/12.
            "http://172.15.0.1/oauth/callback",
            "http://172.32.0.1/oauth/callback",
            // 169.254/16 is link-local, not a LAN the box is served on.
            "http://169.254.1.1/oauth/callback",
            // Our own domain is not accepted on its own: a public name passes
            // only when `OAUTH_RETURN_HOSTS` lists it.
            "https://app.virtues.com/oauth/callback",
            "https://virtues.com.evil.com/oauth/callback",
            "https://notvirtues.com/oauth/callback",
            "not a url",
        ] {
            assert!(!return_url_allowed(url, ""), "should reject {url}");
        }
    }

    #[test]
    fn rejects_every_scheme_but_http_and_https() {
        // The return address becomes a link on the LAN continue page. A
        // `javascript:` address with an allowed host would run on our page
        // and could read the exchange token out of that link.
        for url in [
            "javascript://evil.local/%0afetch('https://example.com/'+document.links[0].href)",
            "javascript://localhost/%0aalert(1)",
            "javascript://192.168.1.40/%0aalert(1)",
            "data://virtues.local/text/html,hi",
            "file://localhost/etc/passwd",
            "ftp://virtues.local/oauth/callback",
            "virtues://localhost/oauth/callback",
        ] {
            assert!(!return_url_allowed(url, ""), "should reject {url}");
        }
    }

    #[test]
    fn ip_encoding_tricks_do_not_bypass_the_guard() {
        // Userinfo: the host is `evil.com`, not the private-looking prefix.
        assert!(!return_url_allowed("http://192.168.1.1@evil.com/oauth/callback", ""));
        // Integer-encoded IPv4 normalizes to 192.168.1.1 — an alias for an
        // address we deliberately allow, so accepting it is correct, not a hole.
        assert!(return_url_allowed("http://3232235777/oauth/callback", ""));
        // ...and the same encoding of a public address stays rejected.
        assert!(!return_url_allowed("http://134744072/oauth/callback", "")); // 8.8.8.8
    }

    #[test]
    fn lan_only_hosts_get_the_interstitial() {
        let lan = |s: &str| is_lan_only_host(&reqwest::Url::parse(s).unwrap());
        // Off-network these hang or fail to resolve; explain rather than 302.
        assert!(lan("http://virtues.local:7117/oauth/callback"));
        assert!(lan("http://192.168.1.40:7117/oauth/callback"));
        assert!(lan("http://[fd00::1]:7117/oauth/callback"));
        // Loopback and public hosts always work where the browser already is.
        assert!(!lan("http://localhost:7117/oauth/callback"));
        assert!(!lan("http://127.0.0.1:7117/oauth/callback"));
        assert!(!lan("https://demo.example.com/oauth/callback"));
    }

    #[test]
    fn ipv6_private_ranges_only() {
        assert!(return_url_allowed("http://[::1]:7117/oauth/callback", ""));
        assert!(return_url_allowed("http://[fd00::1]:7117/oauth/callback", "")); // unique-local
        assert!(return_url_allowed("http://[fe80::1]:7117/oauth/callback", "")); // link-local
        assert!(!return_url_allowed("http://[2001:4860:4860::8888]/oauth/callback", ""));
    }

    fn plaid_cfg() -> ProviderCfg {
        ProviderCfg {
            client_id: "cid".into(),
            client_secret: "sec".into(),
            redirect_uri: "https://auth.virtues.com/plaid/callback".into(),
            scopes: vec![],
            auth_url: String::new(),
            token_url: String::new(),
        }
    }

    #[test]
    fn link_token_body_requests_hosted_link_and_no_redirect_uri() {
        let body = plaid_link_token_body(&plaid_cfg(), "https://auth.virtues.com/plaid/callback");
        assert_eq!(
            body["hosted_link"]["completion_redirect_uri"],
            json!("https://auth.virtues.com/plaid/callback")
        );
        assert_eq!(body["products"], json!(["transactions"]));
        // A top-level `redirect_uri` is the self-hosted-Link contract. Setting it
        // alongside hosted_link is what put the old flow into an OAuth-resume
        // state it could never satisfy, so it must stay absent.
        assert!(body.get("redirect_uri").is_none());
        // Likewise: optional_products triggers INVALID_PRODUCT on an account that
        // isn't enabled for them, which kills the whole connect.
        assert!(body.get("optional_products").is_none());
    }

    #[test]
    fn session_cookie_survives_plaids_cross_site_redirect() {
        let c = session_cookie("sess-1", "https://auth.virtues.com/plaid/callback");
        // Lax (not Strict) is the load-bearing bit: Plaid's completion redirect
        // is a top-level cross-site navigation.
        assert!(c.contains("SameSite=Lax"));
        assert!(c.contains("HttpOnly"));
        assert!(c.contains("Secure"));
        assert!(c.contains("Path=/plaid"));
        // http dev proxy: Secure would make the cookie undeliverable.
        assert!(!session_cookie("s", "http://localhost:8080/plaid/callback").contains("Secure"));
    }

    #[test]
    fn reads_session_cookie_among_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            "other=1; virtues_plaid_session=sess-42; another=2".parse().unwrap(),
        );
        assert_eq!(read_session_cookie(&h).as_deref(), Some("sess-42"));
        assert_eq!(read_session_cookie(&HeaderMap::new()), None);
    }

    #[test]
    fn extracts_public_token_from_item_add_results() {
        let v = json!({
            "link_sessions": [{
                "results": { "item_add_results": [{
                    "public_token": "public-sandbox-1",
                    "institution": { "institution_id": "ins_1", "name": "Chase" }
                }]}
            }]
        });
        assert_eq!(extract_public_token(&v).as_deref(), Some("public-sandbox-1"));
        assert_eq!(
            extract_institution(&v),
            Some(("ins_1".to_string(), "Chase".to_string()))
        );
    }

    #[test]
    fn extracts_public_token_from_legacy_on_success() {
        let v = json!({
            "link_sessions": [{
                "on_success": {
                    "public_token": "public-legacy",
                    "metadata": { "institution": { "institution_id": "ins_2", "name": "Ally" } }
                }
            }]
        });
        assert_eq!(extract_public_token(&v).as_deref(), Some("public-legacy"));
        assert_eq!(
            extract_institution(&v),
            Some(("ins_2".to_string(), "Ally".to_string()))
        );
    }

    #[test]
    fn prefers_the_last_successful_session() {
        // Exited once, retried on the same Hosted Link URL: take the retry.
        let v = json!({
            "link_sessions": [
                { "exit": { "error": { "error_code": "INVALID_CREDENTIALS" } } },
                { "results": { "item_add_results": [{ "public_token": "public-second" }] } }
            ]
        });
        assert_eq!(extract_public_token(&v).as_deref(), Some("public-second"));
    }

    #[test]
    fn user_exit_yields_no_public_token() {
        // Plaid fires the completion redirect on exit too — this is the cancel
        // path, and it must be distinguishable from a failure.
        let v = json!({
            "link_sessions": [{
                "exit": { "institution": null, "error": null },
                "results": { "item_add_results": [] }
            }]
        });
        assert_eq!(extract_public_token(&v), None);
        assert_eq!(extract_institution(&v), None);
    }

    #[test]
    fn session_shape_distinguishes_cancel_from_drift() {
        // Genuine exit: the keys we expect are there, the results are just empty.
        let cancelled = json!({
            "link_sessions": [{ "exit": {}, "results": { "item_add_results": [] } }]
        });
        let s = describe_session_shape(&cancelled);
        assert!(s.contains("exit"), "{s}");
        assert!(s.contains("item_add_results: Some(0)"), "{s}");

        // Drift: Plaid answered, but nothing we know how to read is present.
        let drifted = json!({ "sessions": [{ "token": "p" }] });
        let s = describe_session_shape(&drifted);
        assert!(s.contains("no link_sessions"), "{s}");
        assert!(s.contains("sessions"), "{s}");

        // Never leak a token into the log line.
        let with_token = json!({
            "link_sessions": [{ "results": { "item_add_results": [{ "public_token": "public-secret" }] } }]
        });
        assert!(!describe_session_shape(&with_token).contains("public-secret"));
    }

    #[test]
    fn missing_institution_is_tolerated() {
        let v = json!({
            "link_sessions": [{ "results": { "item_add_results": [{ "public_token": "p" }] } }]
        });
        assert_eq!(extract_public_token(&v).as_deref(), Some("p"));
        assert_eq!(extract_institution(&v), None);
    }

    #[test]
    fn reads_the_oauth_error_code_and_nothing_else() {
        let google = r#"{"error": "invalid_grant", "error_description": "Token has been expired or revoked."}"#;
        assert_eq!(oauth_error_code(google), Some("invalid_grant"));
        assert_eq!(oauth_error_code(r#"{"error": "invalid_client"}"#), Some("invalid_client"));

        // A code this file does not name is dropped, so a body that echoes
        // what the caller sent cannot pass it through.
        assert_eq!(oauth_error_code(r#"{"error": "1//refresh-token-echo"}"#), None);
        // Plaid's error shape carries no OAuth code.
        assert_eq!(
            oauth_error_code(r#"{"error_code": "INVALID_PUBLIC_TOKEN", "error_type": "INVALID_INPUT"}"#),
            None
        );
        assert_eq!(oauth_error_code("<html>Bad Gateway</html>"), None);
        assert_eq!(oauth_error_code(""), None);
    }

    #[test]
    fn x_signs_in_with_pkce_a_basic_header_and_a_refresh_token() {
        let cfg = provider_cfg("x").expect("x is a provider");
        assert!(supports_pkce("x"), "X refuses a sign-in without PKCE");
        assert!(uses_basic_auth("x"));
        assert!(cfg.scopes.iter().any(|s| s == "bookmark.read"));
        assert!(cfg.scopes.iter().any(|s| s == "offline.access"), "without it X issues no refresh token");
        assert_eq!(cfg.token_url, "https://api.x.com/2/oauth2/token");
        assert!(!uses_basic_auth("strava") && !uses_basic_auth("google"));
    }

    #[test]
    fn the_youtube_sign_in_asks_only_to_read_youtube() {
        let cfg = provider_cfg("youtube").expect("youtube is a provider");
        assert_eq!(cfg.scopes, vec!["https://www.googleapis.com/auth/youtube.readonly".to_string()]);
        assert_eq!(cfg.token_url, provider_cfg("google").unwrap().token_url, "Google's own client");
        assert!(cfg.redirect_uri.ends_with("/youtube/callback"));
        assert!(supports_pkce("youtube") && !uses_basic_auth("youtube"));
    }

    #[test]
    fn reads_stravas_fault_shape() {
        let refused = r#"{"message": "Bad Request", "errors": [{"resource": "RefreshToken", "field": "refresh_token", "code": "invalid"}]}"#;
        assert_eq!(oauth_error_code(refused), Some("invalid_grant"));
        let bad_code = r#"{"message": "Bad Request", "errors": [{"resource": "AuthorizationCode", "field": "code", "code": "invalid"}]}"#;
        assert_eq!(oauth_error_code(bad_code), Some("invalid_grant"));
        let bad_client = r#"{"message": "Bad Request", "errors": [{"resource": "Application", "field": "client_id", "code": "invalid"}]}"#;
        assert_eq!(oauth_error_code(bad_client), Some("invalid_client"));
        let limited = r#"{"message": "Rate Limit Exceeded", "errors": [{"resource": "Application", "field": "rate limit", "code": "exceeded"}]}"#;
        assert_eq!(oauth_error_code(limited), None);
        assert_eq!(oauth_error_code(r#"{"message": "Bad Request", "errors": []}"#), None);
    }

    #[test]
    fn a_refused_grant_is_502_with_its_code() {
        let (status, body) = refresh_failure(&UpstreamError::Refused {
            status: 400,
            code: Some("invalid_grant"),
        });
        // A box that reads `code` marks it for reconnecting; a box released
        // before `code` retries it, as it did before the code existed.
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body["code"], json!("invalid_grant"));
        assert_eq!(body["upstream_status"], json!(400));
        // The message released boxes log keeps its old form, plus the code.
        assert_eq!(body["error"], json!("refresh failed: upstream status 400 (invalid_grant)"));
        assert!(!body.to_string().contains("upstream 4"), "{body}");
    }

    #[test]
    fn other_refresh_failures_are_502() {
        let (status, body) = refresh_failure(&UpstreamError::Refused {
            status: 401,
            code: Some("invalid_client"),
        });
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body["code"], json!("invalid_client"));
        // A released box marks a credential for reconnect on "upstream 4" in
        // its error, which it builds from this answer's status and body. No
        // provider failure may match it.
        assert!(!body.to_string().contains("upstream 4"), "{body}");

        let (status, body) = refresh_failure(&UpstreamError::Refused { status: 503, code: None });
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body["code"], json!("upstream_error"));
        assert_eq!(body["upstream_status"], json!(503));

        let (status, body) = refresh_failure(&UpstreamError::NoAnswer("bad json: eof".into()));
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body["code"], json!("upstream_error"));
        assert_eq!(body["upstream_status"], Value::Null);
    }

    /// `/refresh` tells a missing key, an unknown key and a blocked key apart,
    /// and serves a known key whether or not its account has a wallet: an
    /// owner who never paid keeps their sources syncing.
    #[sqlx::test]
    async fn refresh_needs_a_known_key_and_no_wallet(pool: sqlx::PgPool) {
        let blocklist = Blocklist::from_env();
        let header = |key: &str| {
            let mut h = HeaderMap::new();
            h.insert("x-virtues-api-key", key.parse().unwrap());
            h
        };
        entitlement::register_device(&pool, &key_hash("box-key-1"), "acct-refresh-1", None)
            .await
            .expect("register the box key");

        let none = check_caller_key(&pool, &blocklist, &HeaderMap::new()).await;
        assert!(matches!(none, Err(BearerError::MissingHeader)), "{none:?}");

        let unknown = check_caller_key(&pool, &blocklist, &header("box-key-2")).await;
        assert!(matches!(unknown, Err(BearerError::NotFound)), "{unknown:?}");

        assert!(entitlement::get_wallet(&pool, "acct-refresh-1").await.unwrap().is_none());
        let known = check_caller_key(&pool, &blocklist, &header("box-key-1")).await;
        assert!(known.is_ok(), "{known:?}");

        blocklist
            .block(&pool, &key_hash("box-key-1"), crate::blocklist::REASON_RATE_ABUSE, None)
            .await;
        let blocked = check_caller_key(&pool, &blocklist, &header("box-key-1")).await;
        assert!(matches!(blocked, Err(BearerError::Blocked)), "{blocked:?}");
    }

    /// A Plaid exchange_token is spendable exactly once — the property the
    /// authorize-code path gets from `bind_exchange_sig` and Plaid had from
    /// nothing at all, so every bank connect died at the box's `/exchange`
    /// with "already used or unknown".
    #[sqlx::test]
    async fn plaid_exchange_sig_is_spendable_once(pool: sqlx::PgPool) {
        let sig = "plaid-sig-1";
        put_plaid_exchange_session(
            &pool,
            "sess-plaid-1",
            "http://192.168.1.40:7117/oauth/callback",
            "rust-state",
            sig,
            None,
        )
        .await
        .expect("record the sig");

        assert!(consume_exchange(&pool, sig).await.unwrap(), "first spend must succeed");
        assert!(!consume_exchange(&pool, sig).await.unwrap(), "replay must not");
        assert!(
            !consume_exchange(&pool, "never-minted").await.unwrap(),
            "a sig that was never bound must not spend"
        );
    }
    /// A ticket opens one `/start`, for its own provider, and carries the
    /// registering key onto the session, which `/exchange` then checks.
    #[sqlx::test]
    async fn a_ticket_binds_the_session_to_the_registering_key(pool: sqlx::PgPool) {
        let ret = "http://192.168.1.40:7117/oauth/callback";
        let hash = key_hash("box-key-ticket");
        put_oauth_ticket(&pool, "ticket-1", "google", ret, "rust-state", &hash)
            .await
            .expect("store the ticket");

        assert!(
            take_oauth_ticket(&pool, "ticket-1", "notion").await.unwrap().is_none(),
            "a ticket must not open another provider's connect"
        );
        let (return_url, rust_state, key) = take_oauth_ticket(&pool, "ticket-1", "google")
            .await
            .unwrap()
            .expect("the ticket opens its own provider's connect");
        assert_eq!((return_url.as_str(), rust_state.as_str()), (ret, "rust-state"));
        assert_eq!(key, hash);
        assert!(
            take_oauth_ticket(&pool, "ticket-1", "google").await.unwrap().is_none(),
            "a ticket opens one connect"
        );

        put_oauth_session(&pool, "sess-reg", "google", ret, "rust-state", None, Some(&key))
            .await
            .expect("open the session");
        assert!(bind_exchange_sig(&pool, "sess-reg", "sig-reg").await.unwrap());
        assert_eq!(exchange_owner(&pool, "sig-reg").await.unwrap(), Some(Some(hash)));

        // A box that predates `/sessions`: the session has no owner.
        put_oauth_session(&pool, "sess-old", "google", ret, "rust-state", None, None)
            .await
            .expect("open the session");
        assert!(bind_exchange_sig(&pool, "sess-old", "sig-old").await.unwrap());
        assert_eq!(exchange_owner(&pool, "sig-old").await.unwrap(), Some(None));

        // A spent token has no owner to check; `consume_exchange` refuses it.
        assert!(consume_exchange(&pool, "sig-reg").await.unwrap());
        assert_eq!(exchange_owner(&pool, "sig-reg").await.unwrap(), None);
    }

    /// `/exchange` serves a registered connect only to the key that registered
    /// it, and any other connect only to a key we issued and have not
    /// blocked. A refusal leaves the owner's token unspent.
    #[sqlx::test]
    async fn exchange_needs_a_known_key_and_the_registering_one(pool: sqlx::PgPool) {
        let blocklist = Blocklist::from_env();
        let header = |key: &str| {
            let mut h = HeaderMap::new();
            h.insert("x-virtues-api-key", key.parse().unwrap());
            h
        };
        let admit = |headers: HeaderMap, sig: &'static str| {
            let (pool, blocklist) = (pool.clone(), &blocklist);
            async move {
                admit_exchange(&pool, blocklist, &headers, "google", sig)
                    .await
                    .map(|refused| refused.status())
            }
        };
        let ret = "http://192.168.1.40:7117/oauth/callback";
        for (key, account) in [("box-key-owner", "acct-owner"), ("box-key-other", "acct-other")] {
            entitlement::register_device(&pool, &key_hash(key), account, None)
                .await
                .expect("register the box key");
        }

        let owner = key_hash("box-key-owner");
        put_oauth_session(&pool, "sess-reg", "google", ret, "rust-state", None, Some(&owner))
            .await
            .expect("open the registered session");
        assert!(bind_exchange_sig(&pool, "sess-reg", "sig-reg").await.unwrap());
        assert_eq!(admit(HeaderMap::new(), "sig-reg").await, Some(StatusCode::UNAUTHORIZED));
        assert_eq!(admit(header("box-key-other"), "sig-reg").await, Some(StatusCode::FORBIDDEN));
        assert_eq!(admit(header("box-key-owner"), "sig-reg").await, None);

        // Started without a ticket, by a server that predates `/sessions`.
        put_oauth_session(&pool, "sess-old", "google", ret, "rust-state", None, None)
            .await
            .expect("open the unregistered session");
        assert!(bind_exchange_sig(&pool, "sess-old", "sig-old").await.unwrap());
        assert_eq!(admit(HeaderMap::new(), "sig-old").await, Some(StatusCode::UNAUTHORIZED));
        assert_eq!(admit(header("box-key-stranger"), "sig-old").await, Some(StatusCode::UNAUTHORIZED));
        assert_eq!(admit(header("box-key-other"), "sig-old").await, None);

        assert!(consume_exchange(&pool, "sig-old").await.unwrap(), "refusals must not spend the token");

        blocklist
            .block(&pool, &owner, crate::blocklist::REASON_RATE_ABUSE, None)
            .await;
        assert_eq!(admit(header("box-key-owner"), "sig-reg").await, Some(StatusCode::FORBIDDEN));
    }

    /// Plaid carries the key through `plaid_link_session` to the row its
    /// callback writes.
    #[sqlx::test]
    async fn plaid_carries_the_registering_key(pool: sqlx::PgPool) {
        let ret = "http://192.168.1.40:7117/oauth/callback";
        let hash = key_hash("box-key-plaid");
        put_link_session(&pool, "sess-link", "link-token", ret, "rust-state", Some(&hash))
            .await
            .expect("store the link session");
        let (_, _, _, key) = take_link_session(&pool, "sess-link")
            .await
            .unwrap()
            .expect("the link session is there");
        assert_eq!(key.as_deref(), Some(hash.as_slice()));
        put_plaid_exchange_session(&pool, "sess-link", ret, "rust-state", "sig-plaid", key.as_deref())
            .await
            .expect("record the sig");
        assert_eq!(exchange_owner(&pool, "sig-plaid").await.unwrap(), Some(Some(hash)));
    }
}
