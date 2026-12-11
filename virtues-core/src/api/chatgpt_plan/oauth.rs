//! Sign in with ChatGPT, the open-source flow: dynamic client registration,
//! PKCE, a loopback callback, and OpenAI's token endpoint.
//!
//! The server makes every secret of an attempt (state, nonce, PKCE verifier)
//! and keeps them in memory for ten minutes, for one use. The app only opens
//! the URL and relays the callback's `code`, `state` and, on a first sign-in,
//! the issued `client_id`. The verifier and the tokens never pass through the
//! app. The procedure is OpenAI's
//! (`siwc/token-sharing-open-source/sign-in`), except that the code is
//! exchanged by the server, which may not be the computer the browser ran on.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use rand::RngCore;
use serde_json::Value;

/// The `client_id` that asks OpenAI to register a new client. It is never the
/// id to save or to exchange a code with: the callback carries the issued one.
pub const REGISTRATION_CLIENT_ID: &str = "dynamic_agent_client";

/// The callback the app listens on. Only the port may change between
/// sign-ins; the app binds this one.
pub const REDIRECT_URI: &str = "http://127.0.0.1:1455/auth/callback";

/// The API the tokens are for.
pub const RESOURCE: &str = "https://api.openai.com/v1";

/// Identity scopes plus the three that let the server use the plan.
pub const SCOPES: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

/// The scope that allows plan usage. A valid ID token without it does not.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";

/// The name OpenAI suggests for the client, which the person can edit before
/// approving. Sent on a first registration only.
pub const AGENT_NAME: &str = "Virtues";

/// How long a started sign-in stays redeemable.
const ATTEMPT_TTL: Duration = Duration::from_secs(10 * 60);

/// Clock skew allowed when checking an ID token's expiry.
const CLOCK_SKEW_SECS: i64 = 60;

/// Where OpenAI's sign-in and API live. Production values are OpenAI's
/// published discovery document; tests point every one at a local stub.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub jwks: String,
    /// The API base, without a trailing slash: `/v1/models` and
    /// `/v1/responses` hang off it.
    pub api: String,
}

impl Endpoints {
    /// OpenAI's production endpoints, from
    /// `https://auth.openai.com/.well-known/openid-configuration`.
    pub fn openai() -> Self {
        Self {
            issuer: "https://auth.openai.com".into(),
            authorize: "https://auth.openai.com/api/accounts/authorize".into(),
            token: "https://auth.openai.com/api/accounts/oauth/token".into(),
            revoke: "https://auth.openai.com/api/accounts/oauth/revoke".into(),
            jwks: "https://auth.openai.com/.well-known/jwks.json".into(),
            api: "https://api.openai.com".into(),
        }
    }

    /// Every endpoint on one local server, as the tests' stub serves them.
    #[cfg(test)]
    pub fn at(base: &str) -> Self {
        Self {
            issuer: base.into(),
            authorize: format!("{base}/api/accounts/authorize"),
            token: format!("{base}/api/accounts/oauth/token"),
            revoke: format!("{base}/api/accounts/oauth/revoke"),
            jwks: format!("{base}/.well-known/jwks.json"),
            api: base.into(),
        }
    }
}

// ─── Attempts ───────────────────────────────────────────────────────────────

/// One started sign-in, kept until its callback is redeemed or it expires.
#[derive(Debug, Clone)]
pub struct Attempt {
    pub verifier: String,
    pub nonce: String,
    /// The issued client this sign-in reuses, or `None` for a first
    /// registration, whose callback brings the issued id.
    pub client_id: Option<String>,
    created: Instant,
}

fn attempts() -> &'static Mutex<HashMap<String, Attempt>> {
    static ATTEMPTS: OnceLock<Mutex<HashMap<String, Attempt>>> = OnceLock::new();
    ATTEMPTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// What `start` hands back: the URL to open, and the state it carries.
#[derive(Debug, Clone)]
pub struct Started {
    pub auth_url: String,
    pub state: String,
}

/// Make a fresh attempt and its authorize URL.
///
/// `saved_client` is the client this server registered before, reused so a
/// second sign-in does not register a second client, as OpenAI asks.
/// `login_hint` is that registration's email, which preselects the account.
pub fn start(
    endpoints: &Endpoints,
    host_id: &str,
    saved_client: Option<&str>,
    login_hint: Option<&str>,
) -> Result<Started, String> {
    let (verifier, challenge) = virtues_helpers::auth::own_app::pkce_pair();
    let state = random_token();
    let nonce = random_token();

    let mut params: Vec<(&str, &str)> = vec![
        ("response_type", "code"),
        ("client_id", saved_client.unwrap_or(REGISTRATION_CLIENT_ID)),
        ("redirect_uri", REDIRECT_URI),
        ("scope", SCOPES),
        ("resource", RESOURCE),
        ("state", &state),
        ("nonce", &nonce),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("ext_agent_host_id", host_id),
    ];
    match saved_client {
        Some(_) => {
            if let Some(hint) = login_hint.filter(|h| !h.is_empty()) {
                params.push(("login_hint", hint));
            }
        }
        None => params.push(("agent_name_hint", AGENT_NAME)),
    }
    let auth_url = reqwest::Url::parse_with_params(&endpoints.authorize, &params)
        .map_err(|e| format!("authorize URL: {e}"))?
        .to_string();

    let mut held = attempts()
        .lock()
        .map_err(|_| "sign-in attempts lock poisoned".to_string())?;
    held.retain(|_, a| a.created.elapsed() < ATTEMPT_TTL);
    held.insert(
        state.clone(),
        Attempt {
            verifier,
            nonce,
            client_id: saved_client.map(str::to_string),
            created: Instant::now(),
        },
    );
    Ok(Started { auth_url, state })
}

/// Take the attempt `state` names, once. An expired, unknown or already
/// redeemed state is `None`.
pub fn take(state: &str) -> Option<Attempt> {
    let mut held = attempts().lock().ok()?;
    let attempt = held.remove(state)?;
    (attempt.created.elapsed() < ATTEMPT_TTL).then_some(attempt)
}

fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    base64url(&bytes)
}

fn base64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

// ─── Token endpoint ─────────────────────────────────────────────────────────

/// What the token endpoint returns, from a code exchange or a refresh.
#[derive(Debug, Clone)]
pub struct TokenSet {
    pub access_token: String,
    /// Replaced on every refresh. A refresh that returns none keeps the old.
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    pub expires_in_secs: i64,
    pub scopes: Vec<String>,
}

/// A refusal or failure from one of OpenAI's sign-in endpoints.
#[derive(Debug, Clone, PartialEq)]
pub enum OauthError {
    /// The endpoint answered and said no.
    Refused {
        status: u16,
        code: String,
        description: String,
    },
    /// Nothing usable came back: no connection, a timeout, or a 5xx.
    Unavailable(String),
}

impl OauthError {
    /// A refresh token that can never work again. The session is over and
    /// only a new sign-in brings it back (`errors-and-recovery`, "Refresh
    /// errors"). `invalid_client` is here too: the registration itself is
    /// gone.
    pub fn ends_the_session(&self) -> bool {
        matches!(self, OauthError::Refused { code, .. } if matches!(code.as_str(),
            "invalid_grant" | "invalid_refresh_token" | "token_expired" | "refresh_token_expired"
            | "refresh_token_invalidated" | "refresh_token_reused" | "invalid_client"))
    }

    pub fn code(&self) -> &str {
        match self {
            OauthError::Refused { code, .. } => code,
            OauthError::Unavailable(_) => "unavailable",
        }
    }
}

impl std::fmt::Display for OauthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OauthError::Refused {
                status,
                code,
                description,
            } => {
                write!(f, "OpenAI refused ({status} {code}): {description}")
            }
            OauthError::Unavailable(why) => write!(f, "OpenAI's sign-in did not answer: {why}"),
        }
    }
}

/// Exchange a callback's code for tokens.
pub async fn exchange_code(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    client_id: &str,
    code: &str,
    verifier: &str,
) -> Result<TokenSet, OauthError> {
    token_request(
        http,
        endpoints,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", REDIRECT_URI),
            ("resource", RESOURCE),
        ],
    )
    .await
}

/// Trade a refresh token for a new access token and its replacement. `scope`
/// is left out, which keeps the grant as it was.
pub async fn refresh(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    client_id: &str,
    refresh_token: &str,
) -> Result<TokenSet, OauthError> {
    token_request(
        http,
        endpoints,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("resource", RESOURCE),
        ],
    )
    .await
}

async fn token_request(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    form: &[(&str, &str)],
) -> Result<TokenSet, OauthError> {
    let resp = http
        .post(&endpoints.token)
        .form(form)
        .send()
        .await
        .map_err(|e| OauthError::Unavailable(e.to_string()))?;
    let status = resp.status().as_u16();
    let text = resp.text().await.map_err(|e| OauthError::Unavailable(e.to_string()))?;
    if status >= 500 {
        return Err(OauthError::Unavailable(format!("{status}")));
    }
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return Err(refusal(status, &body));
    }
    let access_token = body
        .get("access_token")
        .and_then(|t| t.as_str())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| OauthError::Refused {
            status,
            code: "no_access_token".into(),
            description: "the token response carried no access token".into(),
        })?
        .to_string();
    let text_field = |key: &str| {
        body.get(key)
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    Ok(TokenSet {
        access_token,
        refresh_token: text_field("refresh_token"),
        id_token: text_field("id_token"),
        expires_in_secs: body.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600),
        scopes: text_field("scope")
            .map(|s| s.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default(),
    })
}

/// The OAuth error in either shape OpenAI uses: the standard
/// `{"error": "invalid_grant", "error_description": …}`, or an
/// `{"error": {"code": …, "message": …}}` object.
fn refusal(status: u16, body: &Value) -> OauthError {
    let (code, description) = match body.get("error") {
        Some(Value::String(code)) => (
            code.clone(),
            body.get("error_description")
                .and_then(|d| d.as_str())
                .unwrap_or_default()
                .to_string(),
        ),
        Some(Value::Object(e)) => (
            e.get("code")
                .and_then(|c| c.as_str())
                .unwrap_or("unknown_error")
                .to_string(),
            e.get("message")
                .and_then(|m| m.as_str())
                .unwrap_or_default()
                .to_string(),
        ),
        _ => (
            format!("http_{status}"),
            body.get("detail")
                .and_then(|d| d.as_str())
                .unwrap_or_default()
                .to_string(),
        ),
    };
    OauthError::Refused {
        status,
        code,
        description,
    }
}

/// End the renewable session. An empty 200 is success, also for a token that
/// was already invalid.
pub async fn revoke(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    client_id: &str,
    refresh_token: &str,
) -> Result<(), OauthError> {
    let resp = http
        .post(&endpoints.revoke)
        .form(&[
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ])
        .send()
        .await
        .map_err(|e| OauthError::Unavailable(e.to_string()))?;
    let status = resp.status().as_u16();
    match status {
        200..=299 => Ok(()),
        500.. => Err(OauthError::Unavailable(format!("{status}"))),
        _ => {
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            Err(refusal(status, &body))
        }
    }
}

// ─── ID token ───────────────────────────────────────────────────────────────

/// What the server keeps from a verified ID token.
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    pub subject: String,
    pub email: Option<String>,
    /// The ChatGPT plan's name, when the token carries one. OpenAI's
    /// published claims do not list it, so it is often absent.
    pub plan: Option<String>,
}

/// Verify an ID token as OpenAI asks: an RS256 signature by a key in its
/// JWKS, then the issuer, the audience (the issued client), the expiry and
/// the nonce saved for this attempt.
pub async fn verify_id_token(
    http: &reqwest::Client,
    endpoints: &Endpoints,
    id_token: &str,
    client_id: &str,
    nonce: &str,
) -> Result<Identity, String> {
    let jwks: Value = http
        .get(&endpoints.jwks)
        .send()
        .await
        .map_err(|e| format!("fetch OpenAI's signing keys: {e}"))?
        .json()
        .await
        .map_err(|e| format!("read OpenAI's signing keys: {e}"))?;
    verify_with_keys(
        id_token,
        &jwks,
        &endpoints.issuer,
        client_id,
        nonce,
        chrono::Utc::now().timestamp(),
    )
}

fn verify_with_keys(
    id_token: &str,
    jwks: &Value,
    issuer: &str,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Result<Identity, String> {
    let mut parts = id_token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(signature_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("the ID token is not a JWT".into());
    };
    let decode = |part: &str| {
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(part.trim_end_matches('='))
            .map_err(|e| format!("ID token encoding: {e}"))
    };
    let header: Value = serde_json::from_slice(&decode(header_b64)?).map_err(|e| format!("ID token header: {e}"))?;
    if header.get("alg").and_then(|a| a.as_str()) != Some("RS256") {
        return Err("the ID token is not signed with RS256".into());
    }
    let kid = header.get("kid").and_then(|k| k.as_str());
    let signed = format!("{header_b64}.{payload_b64}");
    let signature = decode(signature_b64)?;

    let keys = jwks
        .get("keys")
        .and_then(|k| k.as_array())
        .ok_or("OpenAI's key set has no keys")?;
    let verified = keys
        .iter()
        .filter(|k| k.get("kty").and_then(|t| t.as_str()) == Some("RSA"))
        .filter(|k| kid.is_none() || k.get("kid").and_then(|v| v.as_str()) == kid)
        .any(|k| {
            let component = |name: &str| k.get(name).and_then(|v| v.as_str()).and_then(|v| decode(v).ok());
            let (Some(n), Some(e)) = (component("n"), component("e")) else {
                return false;
            };
            ring::signature::RsaPublicKeyComponents { n, e }
                .verify(
                    &ring::signature::RSA_PKCS1_2048_8192_SHA256,
                    signed.as_bytes(),
                    &signature,
                )
                .is_ok()
        });
    if !verified {
        return Err("the ID token's signature does not match OpenAI's keys".into());
    }

    let claims: Value = serde_json::from_slice(&decode(payload_b64)?).map_err(|e| format!("ID token claims: {e}"))?;
    if claims.get("iss").and_then(|i| i.as_str()) != Some(issuer) {
        return Err("the ID token is from a different issuer".into());
    }
    let audience_ok = match claims.get("aud") {
        Some(Value::String(aud)) => aud == client_id,
        Some(Value::Array(auds)) => auds.iter().any(|a| a.as_str() == Some(client_id)),
        _ => false,
    };
    if !audience_ok {
        return Err("the ID token is for a different client".into());
    }
    let exp = claims
        .get("exp")
        .and_then(|e| e.as_i64())
        .ok_or("the ID token has no expiry")?;
    if exp + CLOCK_SKEW_SECS < now {
        return Err("the ID token has expired".into());
    }
    if claims.get("iat").and_then(|i| i.as_i64()).is_none() {
        return Err("the ID token has no issue time".into());
    }
    if claims.get("nonce").and_then(|n| n.as_str()) != Some(nonce) {
        return Err("the ID token's nonce does not match this sign-in".into());
    }
    let subject = claims
        .get("sub")
        .and_then(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("the ID token has no subject")?
        .to_string();
    let email = claims
        .get("email")
        .and_then(|e| e.as_str())
        .filter(|e| !e.is_empty())
        .map(str::to_string);
    let plan = claims
        .get("https://api.openai.com/auth")
        .and_then(|a| a.get("chatgpt_plan_type"))
        .and_then(|p| p.as_str())
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    Ok(Identity { subject, email, plan })
}

/// A signing key for the tests' stub: an RSA key made for these tests only,
/// which signs nothing outside them.
#[cfg(test)]
pub mod test_keys {
    use base64::Engine;
    use serde_json::{json, Value};

    /// PKCS#8, base64. Generated for these tests with `openssl genpkey`.
    const PKCS8_B64: &str = concat!(
        "MIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQCYPDa3p+ZYvmsxeYMvOsHGmaE9bPR8ONuqtWmD",
        "YBUsYf4/rIcb6SpD+j67lKUPQpRBCj3p8GJwVuMqTI0sCk7Gmm62jgulWQzUJEpUmmwdyzhhDGZK4esvfRkP1uFZ",
        "FwN9cUms5uut1nMFmVZIXQq/WnPu4TdtxMPkmVd/vo2qNdUmccIBrd/7n2b2dI9JPqkqAY7g24A/XQzrZlNfrjPy",
        "D9O4QDfAd9czdBDCB8RK42pyO1Wm4ECuL/RIuFjE9YxSgYJlkxm2vC2bUiGmEZvJ6GiQ18tbnpHlq+MJBY20mxVz",
        "pPMnDegBKtzKShpuG5BKg2sOoNTEg2qXI3pBJI2/AgMBAAECggEABawotcsx0Bi4Uc2fT8E2uzm6Qlmu+nn75W6B",
        "Ef4gi9jS6nh5SFb11jaa4850IA9xCsNg7zif0mPKbycPE5cGvGvAuFiuomihC76WbnSalrmdzi/yF9Q3OTvGFUsC",
        "dple7eusvR6VpZKaEplWF7gv0FWEgGAv+o0cZ4Y3NnFZQgBUy4Ukwiv5dVPG4365IzuaCZwaM2bigxJv+Pjar6c9",
        "PCcG462DEZwUD/09OJp0XMsj5agm2mTD+gmVXja1BF3IEwoXpbwW1X1V9XLmBefg5Xw2F1GrltBimlU01si+O9IS",
        "ypd3zypQQcNFlqLHdUv8fydQ2eoZpCsYEYYa6QLL0QKBgQDKR1ihh/RyLDxZTAWgiPHO3xqprx+InAee2QokyoAb",
        "+11pKw3mplN7lWc5DgAMqxwvpJBEFe6yQ46j1YvjPufRjTWQukyQYgru/Z/AtOM3TKXjd6ppAhMowUBCemzYHSQh",
        "ulCOU8/cKGf+i7NCnBtmwnAMX/Rc89iSLxsEuRDnhQKBgQDAqnqXbUb9toReCyEUtHtD1hqzw/dPs5aGqhH/JTop",
        "OEtco8xXe+9Y4nlSX5HI5TquqgUrt4/QYGcXBe5E+osQBJkHSFd1qqMLldlufGiYV9LQNRZvggMwqtXN2HEvjqBm",
        "wocXLtpOgw7VqG5eNQU3P/iIRspJc3/W37utL2tpcwKBgQCZA++gAeCAncXpJwD6t510CIF66ubHyIBbQYPS4PyY",
        "LkYzUEZrvFZanmI/Xr/a1XW09J/NYWn3n/M/LENt3CAw/MkQel2AuynaMDGw7SUUp/61W8ilNtSXd9jMcR/1O9Yh",
        "TXeysuQCfu5sN/Ga6cwwp9VrBwsrZarmqoudvwFyoQKBgA/NK5bFyJ/AW2TXJtRq5P0wTypVNTBdO0g6JJW3eOiu",
        "jEfBy12VdZDlqiueWPeQDVsL6LaoLGxbq7jQrLUNk2Ax8FcPkNS+tPabSKTuISn1cf3PjNKCaD6SlEx4pvfOi8tB",
        "wxCcsBzmVM4jLUIeuRnJ7llG7QpPJbn6yYqvq/CPAoGBAJdPRDkr4XHp5lL5SJhJlZjJKZ1N5UdimGjCKc8bhxst",
        "0ZGjUPefoE9Q2AGBa5s9+aNyXsNtHyfZMXEJDjhhvYR2/E6Fsh4nsn1d2CIhQYIHvGpZdaLjrSgywvZwuOUcjqIL",
        "P1OGjjkLO8p2p0h+L77118XuKzIIYCwOKT2eZMXr",
    );

    fn key_pair() -> ring::signature::RsaKeyPair {
        let der = base64::engine::general_purpose::STANDARD
            .decode(PKCS8_B64)
            .expect("test key base64");
        ring::signature::RsaKeyPair::from_pkcs8(&der).expect("test key")
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    }

    pub const KID: &str = "test-key-1";

    /// The JWKS the stub serves.
    pub fn jwks() -> Value {
        let pair = key_pair();
        let public = ring::signature::RsaPublicKeyComponents::<Vec<u8>>::from(pair.public());
        json!({ "keys": [{ "kty": "RSA", "alg": "RS256", "use": "sig", "kid": KID, "n": b64(&public.n), "e": b64(&public.e) }] })
    }

    /// An RS256 JWT over `claims`, signed with the test key.
    pub fn sign(claims: &Value) -> String {
        let header = b64(json!({ "alg": "RS256", "kid": KID, "typ": "JWT" })
            .to_string()
            .as_bytes());
        let payload = b64(claims.to_string().as_bytes());
        let signed = format!("{header}.{payload}");
        let pair = key_pair();
        let mut signature = vec![0u8; pair.public().modulus_len()];
        pair.sign(
            &ring::signature::RSA_PKCS1_SHA256,
            &ring::rand::SystemRandom::new(),
            signed.as_bytes(),
            &mut signature,
        )
        .expect("sign");
        format!("{signed}.{}", b64(&signature))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::Digest;

    fn claims(nonce: &str, now: i64) -> Value {
        json!({
            "iss": "https://issuer.example",
            "sub": "user-subject-1",
            "aud": ["oaiapp_test"],
            "nonce": nonce,
            "iat": now,
            "exp": now + 3600,
            "email": "nick@example.com",
            "https://api.openai.com/auth": { "chatgpt_plan_type": "plus" },
        })
    }

    #[test]
    fn a_signed_token_verifies_and_yields_the_identity() {
        let now = 1_900_000_000;
        let token = test_keys::sign(&claims("n-1", now));
        let identity = verify_with_keys(
            &token,
            &test_keys::jwks(),
            "https://issuer.example",
            "oaiapp_test",
            "n-1",
            now,
        )
        .unwrap();
        assert_eq!(identity.subject, "user-subject-1");
        assert_eq!(identity.email.as_deref(), Some("nick@example.com"));
        assert_eq!(identity.plan.as_deref(), Some("plus"));
    }

    #[test]
    fn every_check_refuses_on_its_own() {
        let now = 1_900_000_000;
        let jwks = test_keys::jwks();
        let good = test_keys::sign(&claims("n-1", now));
        let check = |token: &str, issuer: &str, client: &str, nonce: &str, at: i64| {
            verify_with_keys(token, &jwks, issuer, client, nonce, at)
        };
        assert!(
            check(&good, "https://other.example", "oaiapp_test", "n-1", now).is_err(),
            "issuer"
        );
        assert!(
            check(&good, "https://issuer.example", "oaiapp_other", "n-1", now).is_err(),
            "audience"
        );
        assert!(
            check(&good, "https://issuer.example", "oaiapp_test", "n-2", now).is_err(),
            "nonce"
        );
        assert!(
            check(&good, "https://issuer.example", "oaiapp_test", "n-1", now + 7200).is_err(),
            "expiry"
        );

        // A payload changed after signing.
        let mut parts: Vec<String> = good.split('.').map(str::to_string).collect();
        let mut forged = claims("n-1", now);
        forged["sub"] = json!("someone-else");
        parts[1] = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(forged.to_string());
        assert!(
            check(&parts.join("."), "https://issuer.example", "oaiapp_test", "n-1", now).is_err(),
            "signature"
        );

        // An unsigned token.
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"none"}"#);
        let unsigned = format!("{header}.{}.", parts[1]);
        assert!(
            check(&unsigned, "https://issuer.example", "oaiapp_test", "n-1", now).is_err(),
            "alg none"
        );
    }

    #[test]
    fn a_first_sign_in_registers_and_a_later_one_reuses_the_client() {
        let endpoints = Endpoints::at("http://127.0.0.1:9");
        let first = start(&endpoints, "urn:uuid:00000000-0000-4000-8000-000000000001", None, None).unwrap();
        let url = reqwest::Url::parse(&first.auth_url).unwrap();
        let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], REGISTRATION_CLIENT_ID);
        assert_eq!(q["agent_name_hint"], AGENT_NAME);
        assert_eq!(q["redirect_uri"], REDIRECT_URI);
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["state"], first.state);
        assert!(q["scope"].contains(PLAN_SCOPE));
        assert_eq!(q["resource"], RESOURCE);

        let attempt = take(&first.state).expect("the attempt is held");
        assert_eq!(
            q["code_challenge"],
            base64url(&sha2::Sha256::digest(attempt.verifier.as_bytes()))
        );
        assert_eq!(q["nonce"], attempt.nonce);
        assert!(take(&first.state).is_none(), "an attempt is redeemed once");

        let again = start(
            &endpoints,
            "urn:uuid:00000000-0000-4000-8000-000000000001",
            Some("oaiapp_saved"),
            Some("nick@example.com"),
        )
        .unwrap();
        let q: HashMap<String, String> = reqwest::Url::parse(&again.auth_url)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect();
        assert_eq!(q["client_id"], "oaiapp_saved");
        assert!(
            !q.contains_key("agent_name_hint"),
            "the name hint is for a first registration only"
        );
        assert_eq!(q["login_hint"], "nick@example.com");
        assert_eq!(take(&again.state).unwrap().client_id.as_deref(), Some("oaiapp_saved"));
    }

    #[test]
    fn the_refresh_errors_that_end_a_session() {
        let refused = |code: &str| OauthError::Refused {
            status: 400,
            code: code.into(),
            description: String::new(),
        };
        for code in [
            "invalid_grant",
            "refresh_token_reused",
            "refresh_token_expired",
            "invalid_client",
        ] {
            assert!(refused(code).ends_the_session(), "{code}");
        }
        assert!(!refused("slow_down").ends_the_session());
        assert!(!OauthError::Unavailable("timeout".into()).ends_the_session());
    }
}
