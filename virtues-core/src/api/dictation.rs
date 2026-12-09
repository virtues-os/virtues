//! Live dictation in the chat composer: the token a browser streams on.
//!
//! The composer's mic sends microphone audio from the browser straight to the
//! Vercel AI Gateway's transcription WebSocket, which passes it to the
//! Dictation slot's model and returns words while you talk. The audio does
//! not pass through this server or `api.virtues.com`. This server asks
//! `api.virtues.com` for one token per session (`api::stream_token`) and hands
//! it to the page.

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde_json::json;
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::middleware::auth::AuthUser;

/// What the page sends the gateway: 16-bit little-endian mono PCM at this
/// rate. Sent with the token so the page and the model's route agree.
const SAMPLE_RATE: u32 = 24_000;

const NOT_STARTED: &str = "Dictation didn't start. Try again in a moment.";

/// `POST /api/dictation/token`: `{ token, url, model, sample_rate }`, or
/// `{ error }` with a sentence for the composer to show.
pub async fn token_handler(State(pool): State<PgPool>, _user: AuthUser) -> impl IntoResponse {
    let model = crate::api::model_catalog::model_for_slot(ModelSlot::Dictation);
    match crate::api::stream_token::request(&pool, "/v1/dictation/token", &model, "Dictation", NOT_STARTED).await {
        Ok(token) => (
            StatusCode::OK,
            Json(json!({ "token": token.token, "url": token.url, "model": model, "sample_rate": SAMPLE_RATE })),
        )
            .into_response(),
        Err(response) => response,
    }
}
