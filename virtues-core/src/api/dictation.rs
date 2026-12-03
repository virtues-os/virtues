//! Live dictation in the chat composer: the token a browser streams on.
//!
//! The composer's mic sends microphone audio from the browser straight to the
//! Vercel AI Gateway's transcription WebSocket, which passes it to the
//! Dictation slot's model and returns words while you talk. The audio does
//! not pass through this server or `api.virtues.com`. This server's part is
//! one request per session: it asks `api.virtues.com` for a single-use token
//! for the slot's model and hands it to the page. `api.virtues.com` keeps the
//! gateway key and pins zero data retention into the token
//! (`services/virtues-api/src/routes/dictation.rs`).
//! `agents/build/privacy-boundary.md` lists what leaves.

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde_json::{json, Value};
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::middleware::auth::AuthUser;
use crate::virtues_api::client::{payment_required_message, BearerClient};

/// What the page sends the gateway: 16-bit little-endian mono PCM at this
/// rate. Sent with the token so the page and the model's route agree.
const SAMPLE_RATE: u32 = 24_000;

const NOT_STARTED: &str = "Dictation didn't start. Try again in a moment.";

/// `POST /api/dictation/token`: `{ token, url, model, sample_rate }`, or
/// `{ error }` with a sentence for the composer to show.
pub async fn token_handler(State(pool): State<PgPool>, _user: AuthUser) -> impl IntoResponse {
    match crate::virtues_api::box_key(&pool).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return refuse(
                StatusCode::PAYMENT_REQUIRED,
                "Dictation needs a Virtues subscription. Subscribe in Settings, then try again.",
            )
        }
        Err(e) => {
            tracing::warn!("dictation: could not read this server's Virtues key: {e:#}");
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, NOT_STARTED);
        }
    }

    let model = crate::api::model_catalog::model_for_slot(ModelSlot::Dictation);
    let response = match BearerClient::from_env(pool)
        .post_json("/v1/dictation/token", &json!({ "model": model }))
        .await
    {
        Ok(response) => response,
        Err(e) => {
            tracing::warn!("dictation: the token request failed: {e:#}");
            return refuse(StatusCode::BAD_GATEWAY, NOT_STARTED);
        }
    };
    if response.status == 402 {
        return refuse(StatusCode::PAYMENT_REQUIRED, &payment_required_message(&response.body, "Dictation"));
    }
    match session(&response.body, response.is_success(), &model) {
        Some(session) => (StatusCode::OK, Json(session)).into_response(),
        None => {
            tracing::warn!(status = response.status, "dictation: no token came back");
            refuse(StatusCode::BAD_GATEWAY, NOT_STARTED)
        }
    }
}

/// What the page needs to open the stream, from the token response.
fn session(body: &Value, is_success: bool, model: &str) -> Option<Value> {
    if !is_success {
        return None;
    }
    let token = body.get("token")?.as_str().filter(|t| !t.is_empty())?;
    let url = body.get("url")?.as_str().filter(|u| u.starts_with("wss://"))?;
    Some(json!({ "token": token, "url": url, "model": model, "sample_rate": SAMPLE_RATE }))
}

fn refuse(status: StatusCode, sentence: &str) -> axum::response::Response {
    (status, Json(json!({ "error": sentence }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_response_becomes_what_the_page_opens() {
        let body = json!({ "token": "vcst_example", "url": "wss://gateway.example.com/v4/ai/transcription-model?ai-model-id=a%2Fb", "expires_at": 1 });
        let session = session(&body, true, "a/b").expect("a session");
        assert_eq!(session["token"], "vcst_example");
        assert_eq!(session["model"], "a/b");
        assert_eq!(session["sample_rate"], 24_000);
    }

    /// The page opens whatever address it is given with the token attached,
    /// so an answer without a token, or with an address that is not an
    /// encrypted WebSocket, starts nothing.
    #[test]
    fn a_bad_token_response_starts_nothing() {
        let good_url = "wss://gateway.example.com/x";
        assert!(session(&json!({ "url": good_url }), true, "a/b").is_none());
        assert!(session(&json!({ "token": "", "url": good_url }), true, "a/b").is_none());
        assert!(session(&json!({ "token": "t", "url": "ws://gateway.example.com/x" }), true, "a/b").is_none());
        assert!(session(&json!({ "token": "t", "url": "https://gateway.example.com/x" }), true, "a/b").is_none());
        assert!(session(&json!({ "token": "t", "url": good_url }), false, "a/b").is_none());
    }
}
