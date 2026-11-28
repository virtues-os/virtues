//! Suggestions from the morning pass (`crate::api::suggestions`): the Inbox
//! lists the open ones, and you accept one or set it aside. On a development
//! server, one thread's pass can also be run now.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};

use crate::api::suggestions::{accept_handler, dismiss_handler, list_handler};
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/suggestions", get(list_handler))
        .route("/api/suggestions/:id/accept", post(accept_handler))
        .route("/api/suggestions/:id/dismiss", post(dismiss_handler))
        .route("/api/threads/:id/pass", post(run_pass_handler))
}

/// POST /api/threads/:id/pass: run one thread's morning pass now and answer
/// with what it did and the pack it read (`thread_pass::run_now`). Only on a
/// development server (`ENVIRONMENT=dev`): on a real box the pass runs once a
/// morning and its cost stays inside the day's ceiling.
async fn run_pass_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if !crate::middleware::auth::is_dev() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Running the pass on demand works only on a development server." })),
        )
            .into_response();
    }
    match crate::thread_pass::run_now(state.db.pool(), &state.yjs_state, &id).await {
        Ok(report) => Json(report).into_response(),
        Err(e) => e.into_response(),
    }
}
