//! Suggestions (`crate::api::suggestions`): the Inbox lists the open ones,
//! and you accept one, answer it, set it aside or delete it.

use axum::{
    routing::{delete, get, post},
    Router,
};

use crate::api::suggestions::{accept_handler, answer_handler, delete_handler, dismiss_handler, list_handler};
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/suggestions", get(list_handler))
        .route("/api/suggestions/:id/accept", post(accept_handler))
        .route("/api/suggestions/:id/dismiss", post(dismiss_handler))
        .route("/api/suggestions/:id", delete(delete_handler))
        .route("/api/suggestions/:id/answer", post(answer_handler))
}
