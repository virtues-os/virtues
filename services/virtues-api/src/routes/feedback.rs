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
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::bearer_auth::BoxKey;
use crate::AppState;

/// A picture is the bulk of a note. The box holds it to 5 MB before base64,
/// which is under 7 MB of JSON; this leaves room for the log and the rest.
const MAX_FEEDBACK_BYTES: usize = 10 * 1024 * 1024;

/// Notes one account may send in an hour. The box holds each device to fewer
/// (`feedback_limiter`), so this only stops a client that talks to this
/// service directly with a box key. It counts in this process, which is
/// enough while one instance serves the API.
const MAX_PER_HOUR: usize = 20;
const WINDOW: Duration = Duration::from_secs(3600);
static RECENT: LazyLock<Mutex<HashMap<String, Vec<Instant>>>> = LazyLock::new(Default::default);

/// Records a note against `account` and says whether it is within the limit.
fn within_limit(account: &str, now: Instant) -> bool {
    let mut recent = RECENT.lock().expect("feedback limiter lock");
    recent.retain(|_, sent| {
        sent.retain(|t| now.duration_since(*t) < WINDOW);
        !sent.is_empty()
    });
    let sent = recent.entry(account.to_owned()).or_default();
    if sent.len() >= MAX_PER_HOUR {
        return false;
    }
    sent.push(now);
    true
}

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/feedback", post(send).layer(DefaultBodyLimit::max(MAX_FEEDBACK_BYTES)))
}

async fn send(State(state): State<Arc<AppState>>, key: BoxKey, Json(mut body): Json<Value>) -> Response {
    let Some(token) = state.config.feedback_token.as_ref() else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "service_not_configured", "Feedback intake is not set up");
    };
    if !within_limit(&key.account_id, Instant::now()) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_held_to_the_hourly_limit_and_others_are_not() {
        let now = Instant::now();
        for _ in 0..MAX_PER_HOUR {
            assert!(within_limit("acct_limit_test", now));
        }
        assert!(!within_limit("acct_limit_test", now));
        assert!(within_limit("acct_limit_other", now));
        assert!(within_limit("acct_limit_test", now + WINDOW));
    }
}
