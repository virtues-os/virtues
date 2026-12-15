//! REST API handlers.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

use crate::error::Error;

// One file per area of the app, each with the handlers and the
// authenticated `routes()` for that area.
pub mod skills;
pub mod chat;
pub mod connections;
pub mod conversations;
pub mod console;
pub mod deletions;
pub mod drive;
pub mod feedback;
pub mod imports;
pub mod library;
pub mod mcp;
pub mod morning;
pub mod pages;
pub(crate) mod ranged;
pub mod tasks;
pub mod things;
pub mod settings;
pub mod suggestions;
pub mod wiki;

/// Sanitize a filename for use in Content-Disposition headers.
/// Removes characters that could cause header injection or parsing issues.
fn sanitize_content_disposition(filename: &str) -> String {
    filename
        .replace('"', "'")
        .replace('\\', "_")
        .replace('\r', "")
        .replace('\n', "")
}

/// Helper to convert Result to Response with proper status code
fn api_response<T: Serialize>(result: crate::error::Result<T>) -> Response {
    result.map(Json).into_response()
}

/// Helper to convert Error to Response with appropriate status code
fn error_response(error: Error) -> Response {
    error.into_response()
}

/// Helper to create a success message response
fn success_message(message: &str) -> Response {
    (
        StatusCode::OK,
        Json(serde_json::json!({ "message": message })),
    )
        .into_response()
}
