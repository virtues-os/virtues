//! Google and Outlook sign-ins that go through virtues-api.
//!
//! The sign-in is made through a vendor's verified app that virtues-api
//! reaches (its `routes/vendor.rs` says which and why), the credential holds
//! no vendor token at all, and every call goes to a virtues-api route that
//! answers as the vendor's API would.
//!
//! A Google account can also be connected the older way, which keeps
//! Google's own tokens in the credential so the box calls Google directly.
//! Outlook has only the way through virtues-api.
//!
//! This module is the box's side of that. A credential made this way carries
//! `api_connection_id` in its metadata. For Google, [`Route`] turns either
//! kind of credential into where to send a Gmail or Calendar call and what to
//! send as the bearer, so the sync skills and the assistant's Google tools
//! make the same requests either way.

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sqlx::PgPool;

/// The metadata key that marks a credential as one virtues-api serves.
pub const CONNECTION_KEY: &str = "api_connection_id";

/// The sources whose sign-in virtues-api can make. Each name is also the
/// route's segment there (`/v1/<source>/...`).
pub const SOURCES: [&str; 2] = ["google", "outlook"];

/// Whether virtues-api can make this source's sign-in.
pub fn serves(source_id: &str) -> bool {
    SOURCES.contains(&source_id)
}

/// How many accounts of a source one server may connect. virtues-api refuses
/// a fourth Google account too; this check also covers the direct Google
/// sign-in, which virtues-api never sees.
pub fn account_limit(source_id: &str) -> Option<i64> {
    (source_id == "google").then_some(3)
}

/// The message for a sign-in past [`account_limit`].
pub fn at_limit_message(display_name: &str, max: i64) -> String {
    format!("You can connect up to {max} {display_name} accounts. Remove one on the Sources page to add another.")
}

/// Whether a source can only be signed in through virtues-api. A Google
/// sign-in falls back to the direct one when virtues-api offers none.
pub fn only_through_api(source_id: &str) -> bool {
    source_id == "outlook"
}

const GMAIL_DIRECT: &str = "https://gmail.googleapis.com";
const CALENDAR_DIRECT: &str = "https://www.googleapis.com";

/// Where one Google sign-in's calls go.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Sent as `Authorization: Bearer`: Google's access token, or this box's
    /// Virtues key when the call goes to virtues-api.
    pub token: String,
    /// Gmail's API for the signed-in user, up to and including `users/me`.
    pub gmail: String,
    /// Calendar's API root, up to and including `calendar/v3`.
    pub calendar: String,
}

impl Route {
    /// The route for a credential that holds Google's own tokens.
    pub fn direct(access_token: &str) -> Route {
        Route::at(access_token, GMAIL_DIRECT, CALENDAR_DIRECT)
    }

    /// The route for a connection virtues-api serves.
    fn through_api(box_key: &str, api_url: &str, connection_id: &str) -> Route {
        let base = api_base(api_url, "google", connection_id);
        Route::at(box_key, &base, &base)
    }

    fn at(token: &str, gmail_host: &str, calendar_host: &str) -> Route {
        Route {
            token: token.to_string(),
            gmail: format!("{gmail_host}/gmail/v1/users/me"),
            calendar: format!("{calendar_host}/calendar/v3"),
        }
    }
}

/// The virtues-api address that stands in for the vendor's hosts for one connection.
fn api_base(api_url: &str, source_id: &str, connection_id: &str) -> String {
    format!("{}/v1/{source_id}/c/{}", api_url.trim_end_matches('/'), urlencoding::encode(connection_id))
}

/// The connection id of a credential virtues-api serves, from its metadata.
pub fn connection_id(metadata: &Value) -> Option<&str> {
    metadata.get(CONNECTION_KEY).and_then(|v| v.as_str()).filter(|s| !s.is_empty())
}

/// This box's Virtues key: the dev override, else the linked key.
async fn box_key(pool: &PgPool) -> Result<String> {
    crate::virtues_api::box_key(pool)
        .await?
        .ok_or_else(|| anyhow!("this server is not linked to a Virtues account"))
}

/// Where a Google credential's calls go, from its metadata and its secrets.
pub async fn route(pool: &PgPool, metadata: &Value, secrets: &Value) -> Result<Route> {
    if let Some(id) = connection_id(metadata) {
        return Ok(Route::through_api(&box_key(pool).await?, &crate::virtues_api::api_url(), id));
    }
    secrets
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(Route::direct)
        .ok_or_else(|| anyhow!("the Google sign-in has no access token"))
}

/// The secrets a sync skill is given for a credential virtues-api serves:
/// the bearer to send and the address that stands in for the vendor's hosts.
/// `None` for a credential that holds Google's own tokens, which a skill
/// is given as they are, and for a source virtues-api does not serve.
pub async fn skill_secrets(pool: &PgPool, source_id: &str, metadata: &Value) -> Result<Option<Value>> {
    if !serves(source_id) {
        return Ok(None);
    }
    let Some(id) = connection_id(metadata) else { return Ok(None) };
    Ok(Some(json!({
        "access_token": box_key(pool).await?,
        "api_base": api_base(&crate::virtues_api::api_url(), source_id, id),
    })))
}

/// One connection as virtues-api lists it.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Connection {
    pub id: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
}

async fn send(pool: &PgPool, method: reqwest::Method, path: &str, body: Option<&Value>) -> Result<(u16, Value)> {
    let key = box_key(pool).await?;
    let url = format!("{}{}", crate::virtues_api::api_url().trim_end_matches('/'), path);
    let mut req = crate::http_client::virtues_api_client().request(method, url).bearer_auth(key);
    if let Some(b) = body {
        req = req.json(b);
    }
    let resp = req.send().await.map_err(|e| anyhow!("virtues-api request failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    Ok((status, resp.json().await.unwrap_or(Value::Null)))
}

/// What virtues-api answered when asked for a sign-in link.
#[derive(Debug, PartialEq)]
pub enum SignIn {
    /// Send the person here.
    Link(String),
    /// virtues-api said no for a reason the person should read, such as the
    /// account limit. The caller shows the message and starts nothing else.
    Refused(String),
    /// virtues-api does not offer this: it has no such route, the route is
    /// switched off, or this box has no key or no plan for it. For Google the
    /// caller then starts the direct sign-in; Outlook has none.
    Unavailable,
}

/// A sign-in link from virtues-api, for a new account or (with `reconnecting`,
/// a connection id) to repair one.
pub async fn sign_in_link(pool: &PgPool, source_id: &str, redirect_uri: &str, reconnecting: Option<&str>) -> SignIn {
    let path = match reconnecting {
        Some(id) => format!("/v1/{source_id}/connections/{}/reconnect", urlencoding::encode(id)),
        None => format!("/v1/{source_id}/connect"),
    };
    match send(pool, reqwest::Method::POST, &path, Some(&json!({ "redirect_uri": redirect_uri }))).await {
        Ok((status, body)) => sign_in_answer(status, &body).unwrap_or_else(|| {
            tracing::info!(status, source_id, "virtues-api offers no sign-in for this source");
            SignIn::Unavailable
        }),
        Err(e) => {
            tracing::info!(error = %e, source_id, "could not ask virtues-api for a sign-in");
            SignIn::Unavailable
        }
    }
}

fn sign_in_answer(status: u16, body: &Value) -> Option<SignIn> {
    match status {
        200 => body.get("url").and_then(|v| v.as_str()).map(|u| SignIn::Link(u.to_string())),
        409 if body["error"]["code"] == "account_limit" => body["error"]["message"].as_str().map(|m| SignIn::Refused(m.to_string())),
        _ => None,
    }
}

/// What virtues-api answered when asked for an account's connections.
#[derive(Debug)]
enum Listing {
    Connections(Vec<Connection>),
    /// The account has no live subscription (`wallet_expired`, or
    /// `wallet_empty` once a lapsed wallet is swept). virtues-api refuses
    /// every call for its connections then, including each Gmail and Calendar
    /// call, so none of them can sync until the owner signs in again.
    NoSubscription,
}

fn listing(source_id: &str, status: u16, body: &Value) -> Result<Listing> {
    if status == 402 && matches!(body["error"]["code"].as_str(), Some("wallet_expired" | "wallet_empty")) {
        return Ok(Listing::NoSubscription);
    }
    if status != 200 {
        return Err(anyhow!("virtues-api answered {status} for the {source_id} connections"));
    }
    Ok(Listing::Connections(serde_json::from_value(body.get("connections").cloned().unwrap_or_else(|| json!([])))?))
}

async fn list(pool: &PgPool, source_id: &str) -> Result<Listing> {
    let (status, body) = send(pool, reqwest::Method::GET, &format!("/v1/{source_id}/connections"), None).await?;
    listing(source_id, status, &body)
}

/// This account's connections to one source at virtues-api.
pub async fn connections(pool: &PgPool, source_id: &str) -> Result<Vec<Connection>> {
    match list(pool, source_id).await? {
        Listing::Connections(c) => Ok(c),
        Listing::NoSubscription => Err(anyhow!("virtues-api refused the {source_id} connections: no live subscription")),
    }
}

/// The reason shown under a Google credential whose sign-in through
/// virtues-api stopped because the subscription ended. Signing in again from
/// the Sources page asks virtues-api first, which refuses a lapsed account,
/// so the box starts its own Google sign-in and the credential then holds
/// Google's tokens (`api::source_auth::oauth_start`).
pub const SUBSCRIPTION_ENDED_REASON: &str =
    "Your Virtues subscription ended, so this account stopped syncing. Sign in again to keep it syncing.";

/// [`SUBSCRIPTION_ENDED_REASON`] for a source with no sign-in of its own
/// ([`only_through_api`]), where signing in again needs a subscription.
pub const SUBSCRIPTION_NEEDED_REASON: &str =
    "Your Virtues subscription ended, so this account stopped syncing. Renew it, then sign in again.";

/// Why a credential's sign-in through virtues-api no longer works, from what
/// virtues-api listed, or `None` while it still works.
fn ended_reason(source_id: &str, listing: &Listing, connection: &str) -> Option<&'static str> {
    match listing {
        Listing::NoSubscription if only_through_api(source_id) => Some(SUBSCRIPTION_NEEDED_REASON),
        Listing::NoSubscription => Some(SUBSCRIPTION_ENDED_REASON),
        Listing::Connections(listed) => sign_in_ended(listed, connection).then_some("the sign-in ended"),
    }
}

/// After a sync skill fails: if the credential is one virtues-api serves and
/// its sign-in has ended there, or virtues-api refuses it because the
/// subscription ended, mark it `reauth_required` so the Sources page asks the
/// owner to sign in again. The box holds no token for such a credential, so
/// nothing else on it can notice.
/// `credentials` is what the skill was given (`id`, `source_id`, `metadata`).
pub async fn mark_if_ended(pool: &PgPool, credentials: &Value) {
    let Some(source_id) = credentials.get("source_id").and_then(|v| v.as_str()).filter(|s| serves(s)) else {
        return;
    };
    let (Some(credential_id), Some(connection)) = (
        credentials.get("id").and_then(|v| v.as_str()),
        credentials.get("metadata").and_then(connection_id),
    ) else {
        return;
    };
    let listed = match list(pool, source_id).await {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!(credential_id, source_id, error = %e, "could not ask virtues-api whether the sign-in ended");
            return;
        }
    };
    let Some(reason) = ended_reason(source_id, &listed, connection) else {
        return;
    };
    match virtues_helpers::auth::mark_credential_status(
        pool,
        credential_id,
        virtues_helpers::auth::CredentialStatus::ReauthRequired,
        Some(reason),
    )
    .await
    {
        Ok(()) => tracing::info!(credential_id, source_id, reason, "the sign-in ended; marked reauth_required"),
        Err(e) => tracing::warn!(credential_id, source_id, error = %e, "could not mark the sign-in as ended"),
    }
}

/// Whether a connection's sign-in has ended: it is listed and not active, or
/// it is no longer listed at all.
fn sign_in_ended(listed: &[Connection], connection: &str) -> bool {
    match listed.iter().find(|c| c.id == connection) {
        Some(c) => c.status.as_deref() != Some("active"),
        None => true,
    }
}

/// Remove a connection at virtues-api, which removes the vendor's grant
/// where it is kept. A connection already gone is the outcome asked for.
pub async fn disconnect(pool: &PgPool, source_id: &str, connection_id: &str) -> Result<()> {
    let path = format!("/v1/{source_id}/connections/{}", urlencoding::encode(connection_id));
    match send(pool, reqwest::Method::DELETE, &path, None).await? {
        (200..=299, _) | (404, _) => Ok(()),
        (status, _) => Err(anyhow!("virtues-api answered {status} when removing the {source_id} connection")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_account_limit_is_shown_and_not_routed_around() {
        let refused = json!({ "error": { "code": "account_limit", "message": "You can connect up to 3 Google accounts." } });
        assert_eq!(sign_in_answer(409, &refused), Some(SignIn::Refused("You can connect up to 3 Google accounts.".into())));
        assert_eq!(sign_in_answer(200, &json!({ "url": "https://example.com/connect" })), Some(SignIn::Link("https://example.com/connect".into())));
        // Any other refusal leaves the direct Google sign-in to the caller.
        assert_eq!(sign_in_answer(409, &json!({ "error": { "code": "other" } })), None);
        assert_eq!(sign_in_answer(503, &json!({})), None);
        assert_eq!(account_limit("google"), Some(3));
        assert_eq!(account_limit("outlook"), None);
    }

    use super::*;

    #[test]
    fn a_direct_route_names_googles_own_hosts() {
        let r = Route::direct("ya29.token");
        assert_eq!(r.token, "ya29.token");
        assert_eq!(r.gmail, "https://gmail.googleapis.com/gmail/v1/users/me");
        assert_eq!(r.calendar, "https://www.googleapis.com/calendar/v3");
    }

    #[test]
    fn an_api_route_puts_both_apis_under_the_connection() {
        let r = Route::through_api("box-key", "https://api.example.com/", "c-1");
        assert_eq!(r.token, "box-key");
        assert_eq!(r.gmail, "https://api.example.com/v1/google/c/c-1/gmail/v1/users/me");
        assert_eq!(r.calendar, "https://api.example.com/v1/google/c/c-1/calendar/v3");
    }

    #[test]
    fn an_outlook_skill_is_sent_to_its_own_route() {
        assert_eq!(api_base("https://api.example.com/", "outlook", "c 1"), "https://api.example.com/v1/outlook/c/c%201");
        assert!(serves("outlook") && serves("google") && !serves("notion"));
        assert!(only_through_api("outlook") && !only_through_api("google"));
    }

    #[test]
    fn a_sign_in_has_ended_when_it_is_not_active_or_not_listed() {
        let c = |id: &str, status: &str| Connection { id: id.into(), email: None, status: Some(status.into()), scope: None };
        let listed = [c("c-1", "active"), c("c-2", "needs_reauth")];
        assert!(!sign_in_ended(&listed, "c-1"));
        assert!(sign_in_ended(&listed, "c-2"));
        assert!(sign_in_ended(&listed, "c-3"));
    }

    #[test]
    fn a_lapsed_subscription_asks_the_owner_to_sign_in_again() {
        for code in ["wallet_expired", "wallet_empty"] {
            let refused = json!({ "error": { "code": code, "message": "no active subscription" } });
            let l = listing("google", 402, &refused).unwrap();
            assert!(matches!(l, Listing::NoSubscription), "{code}");
            assert_eq!(ended_reason("google", &l, "c-1"), Some(SUBSCRIPTION_ENDED_REASON));
            // Outlook has no sign-in of its own, so it asks for a renewal first.
            assert_eq!(ended_reason("outlook", &l, "c-1"), Some(SUBSCRIPTION_NEEDED_REASON));
        }
        // Any other refusal says nothing about the sign-in, so nothing is marked.
        assert!(listing("google", 402, &json!({ "error": { "code": "other" } })).is_err());
        assert!(listing("google", 401, &json!({ "error": { "code": "unknown_key" } })).is_err());
        assert!(listing("google", 503, &Value::Null).is_err());
        // A live subscription with an active connection marks nothing.
        let ok = listing("google", 200, &json!({ "connections": [{ "id": "c-1", "status": "active" }] })).unwrap();
        assert_eq!(ended_reason("google", &ok, "c-1"), None);
        assert_eq!(ended_reason("google", &ok, "c-2"), Some("the sign-in ended"));
        // The Sources page shows a sentence, and drops a bare code.
        assert!(SUBSCRIPTION_ENDED_REASON.contains(' '));
    }

    #[test]
    fn only_a_named_connection_marks_a_credential() {
        assert_eq!(connection_id(&json!({ "api_connection_id": "c-1" })), Some("c-1"));
        assert_eq!(connection_id(&json!({ "api_connection_id": "" })), None);
        assert_eq!(connection_id(&json!({ "email": "nick@example.com" })), None);
    }
}
