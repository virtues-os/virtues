//! A local stand-in for OpenAI's sign-in and API, for the tests: the token
//! endpoint (both grants, with a rotating refresh token), the signing keys,
//! revocation, `GET /v1/models` and a streaming `POST /v1/responses`. Every
//! account, token and answer here is invented.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Form, Json, Router,
};
use serde_json::{json, Value};

use super::oauth::{self, test_keys, Endpoints};

/// The client id the stub issues on registration.
pub const CLIENT_ID: &str = "oaiapp_test";
/// The one authorization code the stub accepts.
pub const CODE: &str = "code-ok";
/// The account that signs in.
pub const EMAIL: &str = "nick@example.com";

/// What the stub knows and what it saw.
pub struct StubState {
    /// The nonce of the sign-in under way, read off its authorize URL.
    pub nonce: String,
    /// The scopes the token endpoint grants.
    pub scope: String,
    issued: u32,
    /// The one access token the API accepts.
    pub access: String,
    /// The one refresh token the token endpoint accepts.
    pub refresh: String,
    pub refreshes: u32,
    /// Refresh requests the token endpoint has begun to answer, counted on
    /// arrival, before the slow part.
    pub refreshes_begun: u32,
    pub revoked: Vec<String>,
    /// Revocation answers 500.
    pub revoke_down: bool,
    /// Every `POST /v1/responses` body, in order.
    pub requests: Vec<Value>,
    /// The Responses API answers this usage-limit refusal.
    pub usage_limited: bool,
    /// The Responses API answers 401 to every token.
    pub refuse_every_token: bool,
    pub models: Value,
}

#[derive(Clone)]
pub struct Stub {
    pub base: String,
    state: Arc<Mutex<StubState>>,
}

impl Stub {
    pub async fn start() -> Stub {
        let state = Arc::new(Mutex::new(StubState {
            nonce: String::new(),
            scope: oauth::SCOPES.to_string(),
            issued: 0,
            access: String::new(),
            refresh: String::new(),
            refreshes: 0,
            refreshes_begun: 0,
            revoked: Vec::new(),
            revoke_down: false,
            requests: Vec::new(),
            usage_limited: false,
            refuse_every_token: false,
            models: json!({ "models": [
                { "slug": "plan-sol", "display_name": "Sol", "visibility": "list", "context_window": 272000 },
                { "slug": "plan-luna", "display_name": "Luna", "visibility": "list", "context_window": 128000 },
                { "slug": "plan-internal", "display_name": "Internal", "visibility": "hide" },
            ] }),
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/api/accounts/oauth/token", post(token))
            .route("/api/accounts/oauth/revoke", post(revoke))
            .route("/.well-known/jwks.json", get(|| async { Json(test_keys::jwks()) }))
            .route("/v1/models", get(models))
            .route("/v1/responses", post(responses))
            .with_state((state.clone(), base.clone()));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Stub { base, state }
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints::at(&self.base)
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut StubState) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }

    /// Read the nonce off a sign-in's authorize URL, as the browser would
    /// carry it to OpenAI.
    pub fn sign_in_started(&self, auth_url: &str) {
        let url = reqwest::Url::parse(auth_url).unwrap();
        let nonce = url.query_pairs().find(|(k, _)| k == "nonce").unwrap().1.into_owned();
        self.with(|s| s.nonce = nonce);
    }
}

type Shared = (Arc<Mutex<StubState>>, String);

fn mint(s: &mut StubState) -> (String, String) {
    s.issued += 1;
    s.access = format!("at-{}", s.issued);
    s.refresh = format!("rt-{}", s.issued);
    (s.access.clone(), s.refresh.clone())
}

async fn token(State((state, base)): State<Shared>, Form(form): Form<HashMap<String, String>>) -> Response {
    let grant = form.get("grant_type").map(String::as_str).unwrap_or_default();
    let client = form.get("client_id").map(String::as_str).unwrap_or_default();
    if client != CLIENT_ID {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid_client" }))).into_response();
    }
    if form.get("resource").map(String::as_str) != Some(oauth::RESOURCE) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_target" }))).into_response();
    }
    match grant {
        "authorization_code" => {
            let (nonce, scope, (access, refresh)) = {
                let mut s = state.lock().unwrap();
                if form.get("code").map(String::as_str) != Some(CODE)
                    || form.get("code_verifier").is_none_or(|v| v.len() < 43)
                    || form.get("redirect_uri").map(String::as_str) != Some(oauth::REDIRECT_URI)
                {
                    return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_grant" }))).into_response();
                }
                (s.nonce.clone(), s.scope.clone(), mint(&mut s))
            };
            let now = chrono::Utc::now().timestamp();
            let id_token = test_keys::sign(&json!({
                "iss": base,
                "sub": "subject-test-1",
                "aud": [CLIENT_ID],
                "nonce": nonce,
                "iat": now,
                "exp": now + 3600,
                "email": EMAIL,
                "https://api.openai.com/auth": { "chatgpt_plan_type": "plus" },
            }));
            Json(json!({
                "access_token": access, "refresh_token": refresh, "id_token": id_token,
                "token_type": "Bearer", "expires_in": 3600, "scope": scope,
            }))
            .into_response()
        }
        "refresh_token" => {
            state.lock().unwrap().refreshes_begun += 1;
            // Slow enough that two processes refreshing at once would both
            // be inside this handler.
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let mut s = state.lock().unwrap();
            if form.get("refresh_token") != Some(&s.refresh) {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "refresh_token_reused" })),
                )
                    .into_response();
            }
            s.refreshes += 1;
            let (access, refresh) = mint(&mut s);
            Json(json!({
                "access_token": access, "refresh_token": refresh, "token_type": "Bearer", "expires_in": 3600,
                "scope": s.scope,
            }))
            .into_response()
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "unsupported_grant_type" })),
        )
            .into_response(),
    }
}

async fn revoke(State((state, _)): State<Shared>, Form(form): Form<HashMap<String, String>>) -> Response {
    let mut s = state.lock().unwrap();
    if s.revoke_down {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if let Some(token) = form.get("token") {
        s.revoked.push(token.clone());
    }
    StatusCode::OK.into_response()
}

fn bearer(headers: &HeaderMap) -> String {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string()
}

async fn models(State((state, _)): State<Shared>, headers: HeaderMap) -> Response {
    let s = state.lock().unwrap();
    if bearer(&headers) != s.access {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "detail": "Unauthorized" }))).into_response();
    }
    Json(s.models.clone()).into_response()
}

fn event(out: &mut String, event: Value) {
    out.push_str(&format!(
        "event: {}\ndata: {}\n\n",
        event["type"].as_str().unwrap_or_default(),
        event
    ));
}

/// Answers as the plan would: a tool call when tools are offered and no
/// result has come back yet, prose once one has, JSON when a schema is asked
/// for, and a plain line otherwise.
async fn responses(State((state, _)): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let mut s = state.lock().unwrap();
    if s.refuse_every_token || bearer(&headers) != s.access {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "subscription_sharing_invalid_user", "message": "invalid user" } })),
        )
            .into_response();
    }
    s.requests.push(body.clone());
    if s.usage_limited {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(
                json!({ "error": { "code": "subscription_sharing_usage_limit_exceeded", "message": "limit reached" } }),
            ),
        )
            .into_response();
    }
    drop(s);

    let input = body["input"].as_array().cloned().unwrap_or_default();
    let has_result = input.iter().any(|i| i["type"] == "function_call_output");
    let offers_tools = body["tools"].as_array().is_some_and(|t| !t.is_empty());
    let mut out = String::new();
    event(
        &mut out,
        json!({ "type": "response.created", "response": { "id": "resp_test" } }),
    );
    event(
        &mut out,
        json!({ "type": "response.output_item.done", "output_index": 0,
                "item": { "type": "reasoning", "id": "rs_test", "summary": [], "encrypted_content": "enc-test" } }),
    );
    let mut output =
        vec![json!({ "type": "reasoning", "id": "rs_test", "summary": [], "encrypted_content": "enc-test" })];
    if offers_tools && !has_result {
        let call = json!({ "type": "function_call", "id": "fc_test", "call_id": "call_test", "name": "sql_query", "arguments": "" });
        event(
            &mut out,
            json!({ "type": "response.output_item.added", "output_index": 1, "item": call }),
        );
        for piece in ["{\"q\":", "\"steps\"}"] {
            event(
                &mut out,
                json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "delta": piece }),
            );
        }
        let done = json!({ "type": "function_call", "id": "fc_test", "call_id": "call_test", "name": "sql_query", "arguments": "{\"q\":\"steps\"}" });
        event(
            &mut out,
            json!({ "type": "response.output_item.done", "output_index": 1, "item": done }),
        );
        output.push(done);
    } else {
        let text = if has_result {
            "You walked 4 km."
        } else if body["text"]["format"]["type"] == "json_schema" {
            "{\"title\":\"A quiet day\"}"
        } else {
            "Hello from the plan."
        };
        let (first, rest) = text.split_at(text.len() / 2);
        for piece in [first, rest] {
            event(
                &mut out,
                json!({ "type": "response.output_text.delta", "output_index": 1, "delta": piece }),
            );
        }
        output.push(
            json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] }),
        );
    }
    event(
        &mut out,
        json!({ "type": "response.completed", "response": {
            "id": "resp_test", "status": "completed", "output": output,
            "usage": { "input_tokens": 100, "output_tokens": 7, "output_tokens_details": { "reasoning_tokens": 2 } },
        } }),
    );
    ([("content-type", "text/event-stream")], out).into_response()
}
