//! Apple push for the boxes. A box posts a notification for one of its
//! owner's phones, and this service signs it with the app's key and hands it
//! to Apple (agents/plan/reminders-plan.md, "Who signs").
//!
//! The key can reach every phone that runs the app, so it stays here and a
//! box never holds it. Per send this service sees the box's key, the phone's
//! push address, the notification's title and body, and the in-app page a
//! tap opens. It stores none of them and logs none of the text.
//!
//! - `GET /v1/apns`: `{ "ready": bool }`, whether this service can sign.
//! - `POST /v1/apns`: `{ address, title, body, id?, route? }`. A 200 carries Apple's
//!   answer as `{ status, reason, timestamp, environment }`, whatever Apple
//!   said; the box decides what a refusal means for the phone. Any other
//!   status is this service's own: 400 for a bad request, 429 over the
//!   hourly limit, 502 when Apple could not be reached, 503 with no key.

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Json, Response},
    routing::get,
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::bearer_auth::BoxKey;
use crate::hourly_limit::HourlyLimit;
use crate::AppState;
use virtues_helpers::crypto::apns::ApnsSigner;

const PRODUCTION: &str = "https://api.push.apple.com";
const SANDBOX: &str = "https://api.sandbox.push.apple.com";

/// Apple refuses a token older than an hour and pushes back on one made more
/// often than every 20 minutes.
const TOKEN_MAX_AGE: Duration = Duration::from_secs(50 * 60);

/// How long Apple keeps trying a phone that is off. The box lists a message
/// or a reminder as worth a notification for a day (`api::notices`), so a
/// notification that waits longer than that is stale.
const EXPIRES_AFTER_SECS: i64 = 24 * 3600;

/// Apple's own limits on the parts of a notification.
const ADDRESS_MAX: usize = 200;
const ID_MAX_BYTES: usize = 64;
/// Ours, well inside Apple's 4 KB payload.
const TITLE_MAX_BYTES: usize = 256;
const BODY_MAX_BYTES: usize = 1024;
const ROUTE_MAX_BYTES: usize = 256;

/// Notifications one account may send in an hour. A box sends a handful an
/// hour and folds more than three at once into one, so this only stops a
/// client that talks to this service directly with a box key.
static SENDS_PER_HOUR: LazyLock<HourlyLimit> = LazyLock::new(|| HourlyLimit::new(240));

/// The current provider token and when it was made.
static TOKEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// Apple speaks only HTTP/2.
static APPLE: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .http2_prior_knowledge()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .expect("build the Apple push client")
});

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/apns", get(ready).post(send))
}

async fn ready(State(state): State<Arc<AppState>>, _key: BoxKey) -> Response {
    Json(json!({ "ready": state.config.apns.is_some() })).into_response()
}

#[derive(Deserialize)]
struct Notification {
    /// The phone's APNs device token, in hex.
    address: String,
    title: String,
    body: String,
    /// Notifications with the same id replace each other on the phone.
    #[serde(default)]
    id: Option<String>,
    /// The in-app page a tap opens, such as `/task/task_1`. It goes beside
    /// `aps` as `route`, where the app reads it (`NotificationTaps.swift`).
    /// One that is not an in-app path is left out rather than refused: the
    /// notification still matters without it, and a tap then opens the app.
    #[serde(default)]
    route: Option<String>,
}

/// Apple's answer to one send.
#[derive(Debug, Serialize, PartialEq)]
struct Answer {
    status: u16,
    /// Apple's reason for a refusal, such as `Unregistered` or `BadDeviceToken`.
    reason: Option<String>,
    /// With a 410: when the address stopped working, in ms since the epoch.
    timestamp: Option<i64>,
    /// `production` or `sandbox`: the server that gave this answer.
    environment: &'static str,
}

async fn send(State(state): State<Arc<AppState>>, key: BoxKey, Json(n): Json<Notification>) -> Response {
    let Some(signer) = state.config.apns.as_ref() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "service_not_configured", "Apple push is not set up");
    };
    if let Err(message) = check(&n) {
        return err(StatusCode::BAD_REQUEST, "invalid_request", message);
    }
    if !SENDS_PER_HOUR.allow(&key.account_id, Instant::now()) {
        return err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many notifications in the last hour");
    }
    let servers = [(PRODUCTION, "production"), (SANDBOX, "sandbox")];
    match deliver(&APPLE, &servers, signer, &state.config.apns_topic, &n).await {
        Ok(answer) => Json(answer).into_response(),
        // `without_url`: the URL holds the phone's address.
        Err(Unsent::Unreachable(e)) => {
            tracing::warn!(error = %e.without_url(), "Apple push unreachable");
            err(StatusCode::BAD_GATEWAY, "upstream_error", "Apple's push service could not be reached")
        }
        Err(Unsent::Unsigned) => {
            tracing::error!("could not sign an Apple push token");
            err(StatusCode::INTERNAL_SERVER_ERROR, "signing_failed", "The push token could not be signed")
        }
    }
}

/// Why a notification never reached Apple.
enum Unsent {
    Unreachable(reqwest::Error),
    /// The key loaded at boot, so this is the system's random source failing.
    Unsigned,
}

fn check(n: &Notification) -> Result<(), &'static str> {
    if n.address.is_empty() || n.address.len() > ADDRESS_MAX || !n.address.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("address must be the phone's push token in hex");
    }
    if n.title.trim().is_empty() || n.title.len() > TITLE_MAX_BYTES {
        return Err("title must be 1 to 256 bytes");
    }
    if n.body.len() > BODY_MAX_BYTES {
        return Err("body must be at most 1024 bytes");
    }
    if n.id.as_deref().is_some_and(|id| id.is_empty() || id.len() > ID_MAX_BYTES) {
        return Err("id must be 1 to 64 bytes");
    }
    Ok(())
}

/// A path inside the app: one leading slash, then printable ASCII with no
/// spaces. `//` would be a link to another host.
fn is_route(r: &str) -> bool {
    r.len() <= ROUTE_MAX_BYTES && r.starts_with('/') && !r.starts_with("//") && r.bytes().all(|b| b.is_ascii_graphic())
}

/// Sends `n` to the first server, and to the next only when the first says
/// the address is not its own. Apple keeps separate servers for builds run
/// from Xcode (sandbox) and for TestFlight and App Store builds (production),
/// and a phone's address works on one of them. Production answers a sandbox
/// address with `400 BadDeviceToken`, so that answer alone moves on.
async fn deliver(
    client: &reqwest::Client,
    servers: &[(&str, &'static str)],
    signer: &ApnsSigner,
    topic: &str,
    n: &Notification,
) -> Result<Answer, Unsent> {
    let mut payload = json!({
        "aps": { "alert": { "title": n.title, "body": n.body }, "sound": "default" },
    });
    if let Some(route) = n.route.as_deref().filter(|r| is_route(r)) {
        payload["route"] = json!(route);
    }
    let expires = chrono::Utc::now().timestamp() + EXPIRES_AFTER_SECS;
    let mut answer = None;
    for &(base, environment) in servers {
        let mut fresh_token = false;
        let a = loop {
            let token = provider_token(signer, fresh_token).map_err(|_| Unsent::Unsigned)?;
            let mut req = client
                .post(format!("{base}/3/device/{}", n.address))
                // Written as Apple's documentation writes it.
                .header("authorization", format!("bearer {token}"))
                .header("apns-topic", topic)
                .header("apns-push-type", "alert")
                .header("apns-priority", "10")
                .header("apns-expiration", expires.to_string())
                .json(&payload);
            if let Some(id) = &n.id {
                req = req.header("apns-collapse-id", id);
            }
            let resp = req.send().await.map_err(Unsent::Unreachable)?;
            let status = resp.status().as_u16();
            // A body cut off on the way loses only Apple's reason; the
            // status already says whether it was delivered.
            let body = resp.bytes().await.unwrap_or_default();
            let a = answer_from(status, &body, environment);
            // A token Apple calls expired is remade once. Any other 403 is
            // the key or the team, which a new token does not fix.
            if a.status == 403 && a.reason.as_deref() == Some("ExpiredProviderToken") && !fresh_token {
                fresh_token = true;
                continue;
            }
            break a;
        };
        let other_server = a.status == 400 && a.reason.as_deref() == Some("BadDeviceToken");
        answer = Some(a);
        if !other_server {
            break;
        }
    }
    Ok(answer.expect("at least one server"))
}

/// Apple's answer from its status and body. A success has an empty body; a
/// refusal has `{"reason": …}`, and a 410 adds `"timestamp"`.
fn answer_from(status: u16, body: &[u8], environment: &'static str) -> Answer {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    Answer {
        status,
        reason: v.get("reason").and_then(Value::as_str).map(str::to_owned),
        timestamp: v.get("timestamp").and_then(Value::as_i64),
        environment,
    }
}

/// The token to send with, made anew when it is old or when `renew`.
fn provider_token(signer: &ApnsSigner, renew: bool) -> Result<String, virtues_helpers::crypto::CryptoError> {
    let mut held = TOKEN.lock().expect("apns token lock");
    if let Some((token, made)) = held.as_ref() {
        if !renew && made.elapsed() < TOKEN_MAX_AGE {
            return Ok(token.clone());
        }
    }
    let token = signer.token(chrono::Utc::now().timestamp())?;
    *held = Some((token.clone(), Instant::now()));
    Ok(token)
}

fn err(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Path, http::HeaderMap, routing::post};
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn signer() -> ApnsSigner {
        use base64::Engine;
        let rng = ring::rand::SystemRandom::new();
        let der = ring::signature::EcdsaKeyPair::generate_pkcs8(&ring::signature::ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .unwrap();
        let p8 = base64::engine::general_purpose::STANDARD.encode(der.as_ref());
        ApnsSigner::from_p8(&p8, "ABC123DEFG", "TEAM456789").unwrap()
    }

    fn note(address: &str) -> Notification {
        Notification {
            address: address.into(),
            title: "Buy stamps".into(),
            body: "You asked to be reminded.".into(),
            id: Some("notice:reminder:r1".into()),
            route: Some("/task/task_stamps".into()),
        }
    }

    /// A stand-in for one Apple server. It answers each address as `answers`
    /// says and counts the requests it saw.
    async fn fake_apple(answers: &'static [(&'static str, u16, &'static str)]) -> (String, Arc<AtomicUsize>) {
        let seen = Arc::new(AtomicUsize::new(0));
        let count = seen.clone();
        let app = Router::new().route(
            "/3/device/:address",
            post(move |Path(address): Path<String>, headers: HeaderMap, body: String| {
                let count = count.clone();
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(headers["apns-topic"], "com.virtues.app");
                    assert_eq!(headers["apns-push-type"], "alert");
                    assert_eq!(headers["apns-collapse-id"], "notice:reminder:r1");
                    assert!(headers["authorization"].to_str().unwrap().starts_with("bearer "));
                    let v: Value = serde_json::from_str(&body).unwrap();
                    assert_eq!(v["aps"]["alert"]["title"], "Buy stamps");
                    assert_eq!(v["route"], "/task/task_stamps");
                    let (_, status, reply) = answers.iter().find(|(a, _, _)| *a == address).copied().unwrap_or(("", 200, ""));
                    (StatusCode::from_u16(status).unwrap(), reply.to_string())
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, seen)
    }

    #[tokio::test]
    async fn a_production_address_stops_at_production_and_a_sandbox_one_moves_on() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (prod, prod_seen) = fake_apple(&[("bb", 400, r#"{"reason":"BadDeviceToken"}"#)]).await;
        let (sandbox, sandbox_seen) = fake_apple(&[]).await;
        let servers = [(prod.as_str(), "production"), (sandbox.as_str(), "sandbox")];
        let s = signer();

        let a = deliver(&client, &servers, &s, "com.virtues.app", &note("aa")).await.ok().unwrap();
        assert_eq!(a, Answer { status: 200, reason: None, timestamp: None, environment: "production" });
        assert_eq!((prod_seen.load(Ordering::SeqCst), sandbox_seen.load(Ordering::SeqCst)), (1, 0));

        let a = deliver(&client, &servers, &s, "com.virtues.app", &note("bb")).await.ok().unwrap();
        assert_eq!(a, Answer { status: 200, reason: None, timestamp: None, environment: "sandbox" });
        assert_eq!((prod_seen.load(Ordering::SeqCst), sandbox_seen.load(Ordering::SeqCst)), (2, 1));
    }

    #[tokio::test]
    async fn a_dead_address_comes_back_with_its_time_and_goes_no_further() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (prod, _) = fake_apple(&[("dd", 410, r#"{"reason":"Unregistered","timestamp":1900000000000}"#)]).await;
        let (sandbox, sandbox_seen) = fake_apple(&[]).await;
        let servers = [(prod.as_str(), "production"), (sandbox.as_str(), "sandbox")];
        let a = deliver(&client, &servers, &signer(), "com.virtues.app", &note("dd")).await.ok().unwrap();
        assert_eq!(a.status, 410);
        assert_eq!(a.reason.as_deref(), Some("Unregistered"));
        assert_eq!(a.timestamp, Some(1_900_000_000_000));
        assert_eq!(sandbox_seen.load(Ordering::SeqCst), 0, "a 410 is the address's own answer");
    }

    #[tokio::test]
    async fn an_expired_token_is_remade_once() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (prod, seen) = fake_apple(&[("ee", 403, r#"{"reason":"ExpiredProviderToken"}"#)]).await;
        let servers = [(prod.as_str(), "production")];
        let a = deliver(&client, &servers, &signer(), "com.virtues.app", &note("ee")).await.ok().unwrap();
        assert_eq!((a.status, seen.load(Ordering::SeqCst)), (403, 2), "one retry, then Apple's answer");
    }

    #[test]
    fn a_bad_notification_is_refused_before_apple() {
        assert!(check(&note("a1b2")).is_ok());
        assert!(check(&note("not hex")).is_err());
        assert!(check(&note(&"a".repeat(201))).is_err());
        assert!(check(&Notification { title: " ".into(), ..note("aa") }).is_err());
        assert!(check(&Notification { body: "x".repeat(1025), ..note("aa") }).is_err());
        assert!(check(&Notification { id: Some("x".repeat(65)), ..note("aa") }).is_err());
    }

    #[test]
    fn only_an_in_app_path_is_a_route() {
        assert!(is_route("/task/task_1") && is_route("/inbox"));
        for bad in ["task/t1", "//evil.example.com", "/a b", "/\u{e9}", ""] {
            assert!(!is_route(bad), "{bad:?}");
        }
        assert!(!is_route(&format!("/{}", "x".repeat(256))));
    }
}
