//! Feedback from the app's Feedback dialog, passed on to the intranet.
//!
//! A box posts the note its owner wrote, with whatever they chose to add (a
//! picture, their server's error log, an email address for a reply). This
//! service adds the account the box key belongs to and forwards the body to
//! the intranet's intake. It stores nothing and logs none of the body.

use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Json, Response},
    routing::post,
    Router,
};
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use crate::bearer_auth::BoxKey;
use crate::hourly_limit::HourlyLimit;
use crate::AppState;

/// A picture is the bulk of a note. The box holds it to 5 MB before base64,
/// which is under 7 MB of JSON; this leaves room for the log and the rest.
const MAX_FEEDBACK_BYTES: usize = 10 * 1024 * 1024;

/// Notes one account may send in an hour. The box holds each device to
/// fewer (`feedback_limiter`).
static NOTES_PER_HOUR: LazyLock<HourlyLimit> = LazyLock::new(|| HourlyLimit::new(20));

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/feedback", post(send).layer(DefaultBodyLimit::max(MAX_FEEDBACK_BYTES)))
}

async fn send(State(state): State<Arc<AppState>>, key: BoxKey, Json(mut body): Json<Value>) -> Response {
    let Some(token) = state.config.feedback_token.as_ref() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "service_not_configured", "Feedback intake is not set up");
    };
    if !NOTES_PER_HOUR.allow(&key.account_id, Instant::now()) {
        return err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many notes in the last hour");
    }
    let Some(fields) = body.as_object_mut() else {
        return err(StatusCode::BAD_REQUEST, "invalid_request", "Send a JSON object");
    };
    // The account is ours to state, never the box's.
    fields.insert("server_id".into(), json!(key.account_id));

    let url = format!("{}/api/feedback", state.config.intranet_url.trim_end_matches('/'));
    match state.http_client.post(url).bearer_auth(token).json(&body).send().await {
        Ok(resp) if resp.status().is_success() => (StatusCode::CREATED, Json(json!({ "ok": true }))).into_response(),
        // The intake's 400 says what was wrong with the note (too large a
        // picture, no text), so the box can show it.
        Ok(resp) if resp.status() == StatusCode::BAD_REQUEST => {
            let message = resp
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_else(|| "The note was refused".to_owned());
            err(StatusCode::BAD_REQUEST, "invalid_request", &message)
        }
        Ok(resp) => {
            tracing::error!(status = %resp.status(), "feedback intake refused a note");
            err(StatusCode::BAD_GATEWAY, "upstream_error", "The feedback intake did not accept the note")
        }
        Err(e) => {
            tracing::error!(error = %e.without_url(), "feedback intake unreachable");
            err(StatusCode::BAD_GATEWAY, "upstream_error", "The feedback intake could not be reached")
        }
    }
}

fn err(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}
