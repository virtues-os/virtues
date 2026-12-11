//! Feedback: the note a person writes in the app's Feedback dialog, sent to
//! the Virtues team through `/v1/feedback` on virtues-api.
//!
//! The note carries only what the person put in it. The log excerpt goes
//! only when they tick it, and `GET /api/feedback/log` shows them the same
//! text first: the lines the crash beacon's filter keeps (errors and panics),
//! never the INFO and WARN records that describe what the person did.

use axum::{
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;

use crate::server::AppState;

const KINDS: [&str; 4] = ["broke", "stuck", "idea", "other"];
const PICTURE_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];
const MAX_NOTE_CHARS: usize = 10_000;
/// 5 MB of picture is about 6.7 MB of base64.
const MAX_PICTURE_BASE64: usize = 7 * 1024 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
const LOG_LINES: usize = 200;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/feedback", post(send_handler).layer(DefaultBodyLimit::max(MAX_BODY_BYTES)))
        .route("/api/feedback/log", get(log_handler))
}

#[derive(Debug, Deserialize)]
pub struct Picture {
    mime: String,
    base64: String,
}

#[derive(Debug, Deserialize)]
pub struct FeedbackRequest {
    kind: String,
    note: String,
    /// Where the team may reply. Empty means no reply was asked for.
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    picture: Option<Picture>,
    /// Attach the excerpt `GET /api/feedback/log` shows.
    #[serde(default)]
    include_log: bool,
    #[serde(default)]
    app_version: Option<String>,
    /// The kind of page the person was on ("Inbox"), never a title.
    #[serde(default)]
    page: Option<String>,
    #[serde(default)]
    user_agent: Option<String>,
}

/// What is wrong with a request, in words the dialog can show, or `None`.
fn problem(req: &FeedbackRequest) -> Option<&'static str> {
    if req.note.trim().is_empty() {
        return Some("Write a note before you send.");
    }
    if req.note.chars().count() > MAX_NOTE_CHARS {
        return Some("The note is too long. Shorten it and send again.");
    }
    if !KINDS.contains(&req.kind.as_str()) {
        return Some("Choose what kind of note this is.");
    }
    if let Some(p) = &req.picture {
        if !PICTURE_TYPES.contains(&p.mime.as_str()) {
            return Some("The picture must be a PNG, JPEG or WebP image.");
        }
        if p.base64.len() > MAX_PICTURE_BASE64 {
            return Some("The picture is larger than 5 MB. Choose a smaller one.");
        }
    }
    None
}

fn message(status: StatusCode, text: &str) -> Response {
    (status, Json(json!({ "error": text }))).into_response()
}

/// `GET /api/feedback/log`: the log excerpt a note would carry.
pub async fn log_handler() -> Response {
    // The read shells out to journalctl or reads a file.
    let log = tokio::task::spawn_blocking(|| crate::cli::report_crash::error_log_excerpt(LOG_LINES))
        .await
        .unwrap_or_default();
    Json(json!({ "log": log })).into_response()
}

/// `POST /api/feedback`
pub async fn send_handler(
    State(state): State<AppState>,
    user: crate::middleware::auth::AuthUser,
    Json(req): Json<FeedbackRequest>,
) -> Response {
    if !crate::middleware::rate_limit::feedback_limiter().check_and_record(&user.device_id) {
        return message(
            StatusCode::TOO_MANY_REQUESTS,
            "You have sent several notes in the last hour. Wait a while, then send again.",
        );
    }
    if let Some(text) = problem(&req) {
        return message(StatusCode::BAD_REQUEST, text);
    }
    let pool = state.db.pool().clone();
    let dev_key = crate::middleware::auth::is_dev() && std::env::var("VIRTUES_API_KEY").is_ok_and(|k| !k.is_empty());
    // absent-ok: a vault read that fails is treated as not linked, and the
    // person is told what to do about that instead of seeing a 500.
    if !dev_key && !crate::virtues_api::renew::has_api_key(&pool).await.unwrap_or(false) {
        return message(
            StatusCode::CONFLICT,
            "This server is not connected to a Virtues account, so it cannot send feedback. Connect it in Settings, then send again.",
        );
    }

    let log = if req.include_log {
        tokio::task::spawn_blocking(|| crate::cli::report_crash::error_log_excerpt(LOG_LINES))
            .await
            .ok()
            .filter(|l| !l.is_empty())
    } else {
        None
    };
    let email = req.email.as_deref().map(str::trim).filter(|e| !e.is_empty());
    let body = json!({
        "kind": req.kind,
        "note": req.note.trim(),
        "may_email": email.is_some(),
        "email": email,
        "screenshot": req.picture.as_ref().map(|p| json!({ "mime": p.mime, "base64": p.base64 })),
        "log": log,
        "app_version": req.app_version,
        "page": req.page,
        "user_agent": req.user_agent,
    });

    let client = crate::virtues_api::client::BearerClient::from_env(pool)
        .with_purpose(crate::virtues_api::client::Purpose::User);
    match client.post_json("/v1/feedback", &body).await {
        Ok(resp) if resp.is_success() => (StatusCode::CREATED, Json(json!({ "ok": true }))).into_response(),
        Ok(resp) => {
            tracing::warn!("feedback: virtues-api returned {}", resp.status);
            if resp.status == 429 {
                return message(StatusCode::TOO_MANY_REQUESTS, "You have sent several notes in the last hour. Wait a while, then send again.");
            }
            message(StatusCode::BAD_GATEWAY, "Your note was not sent. Try again in a minute.")
        }
        Err(e) => {
            tracing::warn!("feedback: virtues-api call failed: {e}");
            message(StatusCode::BAD_GATEWAY, "Your note was not sent. Check that your server is online, then try again.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: &str, note: &str, picture: Option<Picture>) -> FeedbackRequest {
        FeedbackRequest {
            kind: kind.into(),
            note: note.into(),
            email: None,
            picture,
            include_log: false,
            app_version: None,
            page: None,
            user_agent: None,
        }
    }

    #[test]
    fn a_plain_note_is_accepted() {
        assert_eq!(problem(&request("idea", "A darker sidebar would help.", None)), None);
    }

    #[test]
    fn an_empty_note_an_unknown_kind_and_a_wrong_picture_are_refused() {
        assert!(problem(&request("idea", "   ", None)).is_some());
        assert!(problem(&request("praise", "Hello", None)).is_some());
        let gif = Picture { mime: "image/gif".into(), base64: "AAAA".into() };
        assert!(problem(&request("broke", "It broke", Some(gif))).is_some());
        let huge = Picture { mime: "image/png".into(), base64: "A".repeat(MAX_PICTURE_BASE64 + 1) };
        assert!(problem(&request("broke", "It broke", Some(huge))).is_some());
    }
}
