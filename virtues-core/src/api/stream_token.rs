//! A single-use gateway token for a stream a device opens itself.
//!
//! Live dictation (`api::dictation`) and the voice agent (`api::voice`) stream
//! audio from the browser or phone straight to the Vercel AI Gateway. This
//! server's part is one request per stream: it asks `api.virtues.com` for a
//! token for the model and hands it to the device. `api.virtues.com` keeps the
//! gateway key and pins zero data retention into the token
//! (`services/virtues-api/src/routes/client_secret.rs`).
//! `agents/build/privacy-boundary.md` lists what leaves.

use axum::{http::StatusCode, response::IntoResponse, response::Response, Json};
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::virtues_api::client::{payment_required_message, BearerClient};

/// The token and the address it opens.
#[derive(Debug)]
pub struct StreamToken {
    pub token: String,
    pub url: String,
}

/// Ask `api.virtues.com` at `path` for a token for `model`. `feature` names the
/// feature in the sentences a person sees ("Dictation", "Voice"), and
/// `not_started` is the sentence for every failure that is not theirs to fix.
///
/// `Err` is the response to send: `{ error }` with a sentence.
pub async fn request(
    pool: &PgPool,
    path: &str,
    model: &str,
    feature: &str,
    not_started: &str,
) -> Result<StreamToken, Response> {
    match crate::virtues_api::box_key(pool).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return Err(refuse(
                StatusCode::PAYMENT_REQUIRED,
                &format!("{feature} needs a Virtues subscription. Subscribe in Settings, then try again."),
            ))
        }
        Err(e) => {
            tracing::warn!("{feature}: could not read this server's Virtues key: {e:#}");
            return Err(refuse(StatusCode::INTERNAL_SERVER_ERROR, not_started));
        }
    }

    let response = match BearerClient::from_env(pool.clone()).post_json(path, &json!({ "model": model })).await {
        Ok(response) => response,
        Err(e) => {
            tracing::warn!("{feature}: the token request failed: {e:#}");
            return Err(refuse(StatusCode::BAD_GATEWAY, not_started));
        }
    };
    if response.status == 402 {
        return Err(refuse(StatusCode::PAYMENT_REQUIRED, &payment_required_message(&response.body, feature)));
    }
    parse(&response.body, response.is_success()).ok_or_else(|| {
        tracing::warn!(status = response.status, "{feature}: no token came back");
        refuse(StatusCode::BAD_GATEWAY, not_started)
    })
}

/// The token and address from `api.virtues.com`'s answer. The device opens
/// whatever address it is given with the token attached, so an answer without
/// a token, or with an address that is not an encrypted WebSocket, gives
/// nothing.
fn parse(body: &Value, is_success: bool) -> Option<StreamToken> {
    if !is_success {
        return None;
    }
    let token = body.get("token")?.as_str().filter(|t| !t.is_empty())?;
    let url = body.get("url")?.as_str().filter(|u| u.starts_with("wss://"))?;
    Some(StreamToken { token: token.to_string(), url: url.to_string() })
}

/// `{ error }` with a sentence for the person.
pub fn refuse(status: StatusCode, sentence: &str) -> Response {
    (status, Json(json!({ "error": sentence }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_response_becomes_a_stream_token() {
        let body = json!({ "token": "vcst_example", "url": "wss://gateway.example.com/v4/ai/realtime-model?ai-model-id=a%2Fb", "expires_at": 1 });
        let token = parse(&body, true).expect("a token");
        assert_eq!(token.token, "vcst_example");
        assert!(token.url.starts_with("wss://gateway.example.com/"));
    }

    #[test]
    fn a_bad_token_response_gives_nothing() {
        let good_url = "wss://gateway.example.com/x";
        assert!(parse(&json!({ "url": good_url }), true).is_none());
        assert!(parse(&json!({ "token": "", "url": good_url }), true).is_none());
        assert!(parse(&json!({ "token": "t", "url": "ws://gateway.example.com/x" }), true).is_none());
        assert!(parse(&json!({ "token": "t", "url": "https://gateway.example.com/x" }), true).is_none());
        assert!(parse(&json!({ "token": "t", "url": good_url }), false).is_none());
    }
}
