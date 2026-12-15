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
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;

/// The metadata key that marks a credential as one virtues-api serves.
pub const CONNECTION_KEY: &str = "api_connection_id";

/// The metadata key that lists connections at virtues-api a credential no
/// longer uses but whose vendor grant may still be kept there: the one it
/// used before a direct Google sign-in repaired it, or one virtues-api did
/// not remove when the credential was disconnected. Removing a connection
/// there needs a live subscription, so [`release_stale`] tries again later,
/// and [`store_connections`](crate::api::source_auth) skips these meanwhile
/// so a leftover grant never comes back as a credential on its own.
pub const STALE_KEY: &str = "stale_api_connections";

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
    /// The account has no live subscription. For Google the caller starts the
    /// direct sign-in; Outlook has none, so the caller says a subscription is
    /// needed.
    NeedsSubscription,
    /// virtues-api does not offer this: it has no such route, the route is
    /// switched off, or this box has no key. For Google the caller then
    /// starts the direct sign-in; Outlook has none.
    Unavailable,
}

/// Whether virtues-api refused a call because the account has no live
/// subscription: `wallet_expired`, or `wallet_empty` once a lapsed wallet is
/// swept or for an account that never paid.
fn needs_subscription(status: u16, body: &Value) -> bool {
    status == 402 && matches!(body["error"]["code"].as_str(), Some("wallet_expired" | "wallet_empty"))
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
        _ if needs_subscription(status, body) => Some(SignIn::NeedsSubscription),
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
    if needs_subscription(status, body) {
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
/// virtues-api stopped because the subscription ended. A renewal clears it
/// ([`after_renewal`]). Signing in again from the Sources page asks
/// virtues-api first, which refuses a lapsed account, so the box starts its
/// own Google sign-in and the credential then holds Google's tokens
/// (`api::source_auth::oauth_start`).
pub const SUBSCRIPTION_ENDED_REASON: &str =
    "Your Virtues subscription ended, so this account stopped syncing. Renew it, or sign in again, to keep it syncing.";

/// [`SUBSCRIPTION_ENDED_REASON`] for a source with no sign-in of its own
/// ([`only_through_api`]). Only a renewal brings it back, and it then syncs
/// again with no sign-in ([`after_renewal`]).
pub const SUBSCRIPTION_NEEDED_REASON: &str =
    "Your Virtues subscription ended, so this account stopped syncing. Renew it, and it syncs again on its own.";

/// How long the subscription must have been gone before a refused call marks
/// a credential. A renewal is charged after the old period ends, hours later
/// or days later when the card is retried, and virtues-api refuses calls in
/// that gap. Marking then would ask a paying owner to sign in again.
pub const MARK_AFTER_DAYS: i64 = 3;

/// Whether the subscription has been gone long enough to mark a credential.
/// `since` is the date the daily lapse check first saw no live subscription
/// (`credentials::lapse`). Without one nothing is marked: the check has not
/// seen the lapse yet, or it is off, as in a dev checkout.
fn lapsed_long_enough(since: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    since.is_some_and(|t| now - t >= Duration::days(MARK_AFTER_DAYS))
}

/// Why a credential's sign-in through virtues-api no longer works, from what
/// virtues-api listed and when the subscription lapsed, or `None` while it
/// still works or the lapse is too recent to mark.
fn ended_reason(
    source_id: &str,
    listing: &Listing,
    connection: &str,
    lapsed_since: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    match listing {
        Listing::NoSubscription if !lapsed_long_enough(lapsed_since, now) => None,
        Listing::NoSubscription if only_through_api(source_id) => Some(SUBSCRIPTION_NEEDED_REASON),
        Listing::NoSubscription => Some(SUBSCRIPTION_ENDED_REASON),
        Listing::Connections(listed) => sign_in_ended(listed, connection).then_some("the sign-in ended"),
    }
}

/// After a sync skill fails: if the credential is one virtues-api serves and
/// its sign-in has ended there, or virtues-api has refused it for
/// [`MARK_AFTER_DAYS`] because the subscription ended, mark it
/// `reauth_required` so the Sources page asks the owner to sign in again. The
/// box holds no token for such a credential, so nothing else on it can
/// notice. A renewal clears the subscription mark ([`after_renewal`]).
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
    let lapsed_since = match listed {
        Listing::NoSubscription => match crate::credentials::lapse::lapsed_since(pool).await {
            Ok(since) => since,
            Err(e) => {
                tracing::warn!(credential_id, source_id, error = %e, "could not read when the subscription lapsed");
                return;
            }
        },
        Listing::Connections(_) => None,
    };
    let Some(reason) = ended_reason(source_id, &listed, connection, lapsed_since, Utc::now()) else {
        if matches!(listed, Listing::NoSubscription) {
            tracing::info!(credential_id, source_id, "virtues-api refused the sign-in for a recent lapse; not marking it yet");
        }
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

/// The connections a credential's metadata lists under [`STALE_KEY`].
pub fn stale_connections(metadata: &Value) -> Vec<String> {
    metadata
        .get(STALE_KEY)
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|c| c.as_str()).filter(|c| !c.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

/// The stale list a credential keeps when a grant repairs it: the row's own
/// list, plus the connection the row used if the grant names another or
/// none, less the connection the grant names.
pub fn stale_after_repair(old: &Value, new: &Value) -> Vec<String> {
    let current = connection_id(new);
    let mut out = stale_connections(old);
    if let Some(previous) = connection_id(old) {
        if !out.iter().any(|c| c == previous) {
            out.push(previous.to_string());
        }
    }
    out.retain(|c| Some(c.as_str()) != current);
    out
}

/// Add a connection to a credential's stale list.
pub async fn keep_stale(pool: &PgPool, credential_id: &str, connection: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE credentials \
            SET metadata = jsonb_set(metadata, ARRAY[$3::text], COALESCE(metadata->$3, '[]'::jsonb) || to_jsonb($2::text)) \
          WHERE id = $1 AND kind = 'source' AND NOT COALESCE(metadata->$3, '[]'::jsonb) ? $2",
    )
    .bind(credential_id)
    .bind(connection)
    .bind(STALE_KEY)
    .execute(pool)
    .await?;
    Ok(())
}

/// Every stale connection of one source, from credentials in any state,
/// disconnected ones included.
pub async fn stale_set(pool: &PgPool, source_id: &str) -> sqlx::Result<std::collections::HashSet<String>> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT jsonb_array_elements_text(metadata->$2) FROM credentials \
          WHERE kind = 'source' AND key = $1 AND jsonb_typeof(metadata->$2) = 'array'",
    )
    .bind(source_id)
    .bind(STALE_KEY)
    .fetch_all(pool)
    .await?;
    Ok(ids.into_iter().collect())
}

/// Remove each stale connection at virtues-api, and drop it from its
/// credential's list once it is gone. A connection virtues-api will not remove
/// yet, such as while the subscription is lapsed, stays listed for the next
/// try. Returns how many were removed.
///
/// Run this before a sign-in through virtues-api starts, never after one:
/// Truto may hand a fresh sign-in of the same account the old connection.
pub async fn release_stale(pool: &PgPool) -> Result<usize> {
    let rows: Vec<(String, String, Value)> = sqlx::query_as(
        "SELECT id, key, metadata FROM credentials \
          WHERE kind = 'source' AND key = ANY($1) AND jsonb_typeof(metadata->$2) = 'array'",
    )
    .bind(&SOURCES[..])
    .bind(STALE_KEY)
    .fetch_all(pool)
    .await?;
    let mut released = 0;
    for (credential_id, source_id, metadata) in rows {
        for connection in stale_connections(&metadata) {
            if let Err(e) = disconnect(pool, &source_id, &connection).await {
                tracing::info!(credential_id, source_id, error = %e, "a stale connection stays at virtues-api for now");
                continue;
            }
            forget_stale(pool, &credential_id, &connection).await?;
            released += 1;
        }
    }
    Ok(released)
}

/// Drop a connection from a credential's stale list, and the list itself
/// once it is empty.
async fn forget_stale(pool: &PgPool, credential_id: &str, connection: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE credentials \
            SET metadata = CASE WHEN (metadata->$3) - $2 = '[]'::jsonb THEN metadata - $3 \
                                ELSE jsonb_set(metadata, ARRAY[$3::text], (metadata->$3) - $2) END \
          WHERE id = $1 AND jsonb_typeof(metadata->$3) = 'array'",
    )
    .bind(credential_id)
    .bind(connection)
    .bind(STALE_KEY)
    .execute(pool)
    .await?;
    Ok(())
}

/// Undo [`mark_if_ended`]'s subscription mark on credentials that still use
/// virtues-api. The daily lapse check calls this, with [`release_stale`],
/// when it finds the subscription live. A connection whose sign-in also
/// ended there is marked again after its next failed sync.
pub async fn after_renewal(pool: &PgPool) -> Result<()> {
    let revived = sqlx::query(
        "UPDATE credentials SET status = 'active', status_reason = NULL, updated_at = now() \
          WHERE kind = 'source' AND key = ANY($1) AND status = 'reauth_required' \
            AND status_reason = ANY($2) AND metadata ? $3",
    )
    .bind(&SOURCES[..])
    .bind(&[SUBSCRIPTION_ENDED_REASON, SUBSCRIPTION_NEEDED_REASON][..])
    .bind(CONNECTION_KEY)
    .execute(pool)
    .await?
    .rows_affected();
    if revived > 0 {
        tracing::info!(revived, "the subscription is live again; sign-ins through virtues-api resume");
    }
    release_stale(pool).await?;
    Ok(())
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
        // A lapsed account is told apart, so Outlook can say why.
        assert_eq!(sign_in_answer(402, &json!({ "error": { "code": "wallet_expired" } })), Some(SignIn::NeedsSubscription));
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
        let now = Utc::now();
        let long_ago = Some(now - Duration::days(MARK_AFTER_DAYS));
        for code in ["wallet_expired", "wallet_empty"] {
            let refused = json!({ "error": { "code": code, "message": "no active subscription" } });
            let l = listing("google", 402, &refused).unwrap();
            assert!(matches!(l, Listing::NoSubscription), "{code}");
            assert_eq!(ended_reason("google", &l, "c-1", long_ago, now), Some(SUBSCRIPTION_ENDED_REASON));
            // Outlook has no sign-in of its own, so it asks for a renewal first.
            assert_eq!(ended_reason("outlook", &l, "c-1", long_ago, now), Some(SUBSCRIPTION_NEEDED_REASON));
        }
        // Any other refusal says nothing about the sign-in, so nothing is marked.
        assert!(listing("google", 402, &json!({ "error": { "code": "other" } })).is_err());
        assert!(listing("google", 401, &json!({ "error": { "code": "unknown_key" } })).is_err());
        assert!(listing("google", 503, &Value::Null).is_err());
        // A live subscription with an active connection marks nothing.
        let ok = listing("google", 200, &json!({ "connections": [{ "id": "c-1", "status": "active" }] })).unwrap();
        assert_eq!(ended_reason("google", &ok, "c-1", None, now), None);
        assert_eq!(ended_reason("google", &ok, "c-2", None, now), Some("the sign-in ended"));
        // The Sources page shows a sentence, and drops a bare code.
        assert!(SUBSCRIPTION_ENDED_REASON.contains(' '));
    }

    /// A renewal is charged after the period ends, so a refusal in that gap
    /// marks nothing. Neither does a lapse the daily check has not seen yet.
    #[test]
    fn a_short_payment_gap_marks_nothing() {
        let now = Utc::now();
        let refused = listing("google", 402, &json!({ "error": { "code": "wallet_expired" } })).unwrap();
        assert_eq!(ended_reason("google", &refused, "c-1", None, now), None, "the lapse check has not seen it");
        let recent = Some(now - Duration::days(MARK_AFTER_DAYS) + Duration::hours(1));
        assert_eq!(ended_reason("google", &refused, "c-1", recent, now), None, "inside the grace");
        assert_eq!(ended_reason("outlook", &refused, "c-1", recent, now), None);
        let past = Some(now - Duration::days(MARK_AFTER_DAYS) - Duration::hours(1));
        assert_eq!(ended_reason("google", &refused, "c-1", past, now), Some(SUBSCRIPTION_ENDED_REASON));
    }

    #[test]
    fn a_repair_remembers_the_connection_it_left() {
        // A direct sign-in repairs a credential that used c-1.
        let api = json!({ "email": "nick@example.com", "api_connection_id": "c-1" });
        let direct = json!({ "email": "nick@example.com" });
        assert_eq!(stale_after_repair(&api, &direct), vec!["c-1".to_string()]);
        // A later repair keeps the list, and drops the one the grant uses again.
        let left = json!({ "email": "nick@example.com", STALE_KEY: ["c-1"] });
        assert_eq!(stale_after_repair(&left, &direct), vec!["c-1".to_string()]);
        assert_eq!(stale_after_repair(&left, &json!({ "api_connection_id": "c-2" })), vec!["c-1".to_string()]);
        assert!(stale_after_repair(&left, &json!({ "api_connection_id": "c-1" })).is_empty());
        // Repairing with the same connection leaves nothing behind.
        assert!(stale_after_repair(&api, &api).is_empty());
        assert!(stale_connections(&json!({ STALE_KEY: ["", 7] })).is_empty());
    }

    async fn seed(pool: &PgPool, id: &str, key: &str, status: &str, reason: Option<&str>, metadata: Value) {
        sqlx::query(
            "INSERT INTO credentials (id, kind, key, name, status, status_reason, secrets_ciphertext, metadata) \
             VALUES ($1, 'source', $2, $1, $3, $4, 'x', $5)",
        )
        .bind(id)
        .bind(key)
        .bind(status)
        .bind(reason)
        .bind(metadata)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn row(pool: &PgPool, id: &str) -> (String, Option<String>, Value) {
        sqlx::query_as("SELECT status, status_reason, metadata FROM credentials WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// The stale list is added to once per connection, read across every
    /// credential of a source whatever its state, and dropped once empty.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_stale_list_adds_once_and_empties_cleanly(pool: PgPool) {
        seed(&pool, "cred_a", "google", "active", None, json!({ "email": "nick@example.com" })).await;
        seed(&pool, "cred_b", "google", "revoked", None, json!({ STALE_KEY: ["c-9"] })).await;
        seed(&pool, "cred_o", "outlook", "active", None, json!({ STALE_KEY: ["c-o"] })).await;

        keep_stale(&pool, "cred_a", "c-1").await.unwrap();
        keep_stale(&pool, "cred_a", "c-1").await.unwrap();
        keep_stale(&pool, "cred_a", "c-2").await.unwrap();
        assert_eq!(stale_connections(&row(&pool, "cred_a").await.2), vec!["c-1".to_string(), "c-2".to_string()]);
        assert_eq!(row(&pool, "cred_a").await.2["email"], "nick@example.com", "the rest of the metadata stays");

        let google = stale_set(&pool, "google").await.unwrap();
        let want: std::collections::HashSet<String> = ["c-1", "c-2", "c-9"].into_iter().map(String::from).collect();
        assert_eq!(google, want, "a revoked row's list counts");
        assert_eq!(stale_set(&pool, "outlook").await.unwrap().len(), 1);

        forget_stale(&pool, "cred_a", "c-1").await.unwrap();
        assert_eq!(stale_connections(&row(&pool, "cred_a").await.2), vec!["c-2".to_string()]);
        forget_stale(&pool, "cred_a", "c-2").await.unwrap();
        let metadata = row(&pool, "cred_a").await.2;
        assert!(metadata.get(STALE_KEY).is_none(), "an empty list goes: {metadata}");
        assert_eq!(metadata["email"], "nick@example.com");
    }

    /// A renewal clears only the subscription mark, and only on a credential
    /// that still uses virtues-api. A sign-in that ended for another reason,
    /// or a direct credential, keeps its mark.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_renewal_clears_only_the_subscription_mark(pool: PgPool) {
        let api = || json!({ CONNECTION_KEY: "c-1" });
        seed(&pool, "cred_lapsed", "google", "reauth_required", Some(SUBSCRIPTION_ENDED_REASON), api()).await;
        seed(&pool, "cred_outlook", "outlook", "reauth_required", Some(SUBSCRIPTION_NEEDED_REASON), api()).await;
        seed(&pool, "cred_ended", "google", "reauth_required", Some("the sign-in ended"), api()).await;
        seed(&pool, "cred_direct", "google", "reauth_required", Some(SUBSCRIPTION_ENDED_REASON), json!({})).await;

        after_renewal(&pool).await.unwrap();

        assert_eq!(row(&pool, "cred_lapsed").await.0, "active");
        assert_eq!(row(&pool, "cred_lapsed").await.1, None);
        assert_eq!(row(&pool, "cred_outlook").await.0, "active");
        assert_eq!(row(&pool, "cred_ended").await.0, "reauth_required");
        assert_eq!(row(&pool, "cred_direct").await.0, "reauth_required");
    }

    #[test]
    fn only_a_named_connection_marks_a_credential() {
        assert_eq!(connection_id(&json!({ "api_connection_id": "c-1" })), Some("c-1"));
        assert_eq!(connection_id(&json!({ "api_connection_id": "" })), None);
        assert_eq!(connection_id(&json!({ "email": "nick@example.com" })), None);
    }
}
