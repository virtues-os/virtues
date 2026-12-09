//! Single-use gateway tokens for the WebSocket routes a device opens itself.
//!
//! Live dictation (`dictation.rs`) and the voice agent (`voice.rs`) stream
//! audio from the browser or phone straight to the Vercel AI Gateway. Neither
//! stream passes through this service or the box. What this service does is
//! mint the credential for one stream: a client secret that opens one
//! WebSocket for one model and expires in a minute if unused. The gateway key
//! stays here.
//!
//! Zero data retention is pinned into every token. The gateway refuses the
//! flag in a session's first frame ("pin it when minting the client secret"),
//! so the device can neither add nor drop it. The pin is the
//! `providerOptions.gateway.zeroDataRetention` field of the mint body. Vercel
//! does not document that field for this endpoint. Calls established it: on
//! 2026-12-03 a pinned transcription token did not open a model that retains,
//! and on 2026-12-09 a pinned realtime token was refused at the handshake by
//! `openai/gpt-realtime-2` (`zdr: none`) and opened
//! `spacexai/grok-voice-3.0`, while an unpinned one opened both. Each route
//! has an ignored test that repeats its check against the live gateway.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Json, Response},
};
use serde_json::{json, Value};

use crate::AppState;

/// Where the gateway mints client secrets for its WebSocket routes.
pub const MINT_PATH: &str = "/v1/realtime/client-secrets";

/// A minted token and when it stops opening a stream.
pub struct Minted {
    pub token: String,
    pub expires_at: Value,
}

/// Mint one token for `model`, zero retention pinned. `route_kind` names the
/// gateway route the token opens when the model has more than one
/// (`transcription`); `None` takes the model's realtime route.
///
/// `Err` is the response to send: the gateway was unreachable, refused, or
/// answered without a token.
pub async fn mint(state: &AppState, model: &str, route_kind: Option<&str>) -> Result<Minted, Response> {
    let upstream = state
        .http_client
        .post(format!("{}{MINT_PATH}", state.config.ai_gateway_url))
        .bearer_auth(&state.config.ai_gateway_api_key)
        .json(&mint_body(model, route_kind))
        .send()
        .await;
    let resp = match upstream {
        Ok(resp) => resp,
        Err(e) => return Err(err(StatusCode::BAD_GATEWAY, "upstream_error", &e.to_string())),
    };
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        tracing::warn!(%status, model, "the gateway refused a client secret");
        return Err(err(StatusCode::BAD_GATEWAY, "upstream_error", "the gateway did not issue a token"));
    }
    let Some(token) = body.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()) else {
        return Err(err(StatusCode::BAD_GATEWAY, "upstream_error", "the gateway answered without a token"));
    };
    Ok(Minted {
        token: token.to_string(),
        expires_at: body.get("expiresAt").cloned().unwrap_or(Value::Null),
    })
}

/// The mint request: a secret for one model, with zero data retention pinned.
pub fn mint_body(model: &str, route_kind: Option<&str>) -> Value {
    let mut body = json!({
        "model": model,
        "providerOptions": { "gateway": { "zeroDataRetention": true } },
    });
    if let Some(kind) = route_kind {
        body["routeKind"] = Value::String(kind.to_string());
    }
    body
}

/// The WebSocket address a device opens for `model` on the gateway route at
/// `path`. The model rides the query because a browser WebSocket cannot set
/// headers.
pub fn stream_url(gateway_url: &str, path: &str, model: &str) -> String {
    let base = gateway_url.trim_end_matches('/');
    let ws = match base.strip_prefix("http") {
        Some(rest) => format!("ws{rest}"),
        None => base.to_string(),
    };
    let model: String = model
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{ws}{path}?ai-model-id={model}")
}

/// The error body every route in this family answers with.
pub fn err(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_is_pinned_to_zero_retention() {
        for kind in [Some("transcription"), None] {
            let body = mint_body("example/model", kind);
            assert_eq!(body["providerOptions"]["gateway"]["zeroDataRetention"], true);
            assert_eq!(body["model"], "example/model");
        }
    }

    #[test]
    fn the_route_kind_is_sent_only_when_named() {
        assert_eq!(mint_body("example/model", Some("transcription"))["routeKind"], "transcription");
        assert!(mint_body("example/model", None).get("routeKind").is_none());
    }

    #[test]
    fn the_stream_address_is_the_gateway_as_a_websocket() {
        assert_eq!(
            stream_url("https://gateway.example.com/", "/v4/ai/transcription-model", "example/streaming-stt"),
            "wss://gateway.example.com/v4/ai/transcription-model?ai-model-id=example%2Fstreaming-stt"
        );
        assert_eq!(
            stream_url("http://localhost:9000", "/v4/ai/realtime-model", "example/voice"),
            "ws://localhost:9000/v4/ai/realtime-model?ai-model-id=example%2Fvoice"
        );
    }
}
