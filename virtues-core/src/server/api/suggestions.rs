//! Suggestions from the morning pass (`crate::api::suggestions`): the Inbox
//! lists the open ones, and you accept one or set it aside.

use axum::{
    routing::{get, post},
    Router,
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
}
