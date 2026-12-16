//! Conversations (message, email and AI chat): the conversation page, its
//! rename, the "Part of" line on a member, and a subject's conversations
//! with the links your server made to what they are about
//! (`api::conversations`). Runs of browsing open here too (`api::browsing`).

use axum::{
    extract::{Path, Query, State},
    response::Response,
    routing::{delete, get},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::api_response;
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/conversations/:id", get(get_handler).patch(rename_handler))
        .route("/api/conversations/of/:id", get(part_of_handler))
        .route("/api/wiki/person/:id/conversations", get(for_subject_handler))
        .route("/api/wiki/place/:id/conversations", get(for_subject_handler))
        .route("/api/wiki/organization/:id/conversations", get(for_subject_handler))
        .route("/api/wiki/object/:id/conversations", get(for_subject_handler))
        .route("/api/conversations/:id/about/:subject", delete(remove_about_handler))
        .route("/api/browsing/:id", get(get_browsing_handler).patch(rename_browsing_handler))
}

#[derive(Deserialize)]
struct Get {
    /// Shown outside its page, so it is not marked opened.
    #[serde(default)]
    peek: bool,
}

/// GET /api/conversations/:id — one conversation, whole. An id a re-cut
/// merged away answers with the conversation that holds its messages.
/// `?peek=true` reads it without marking it opened.
async fn get_handler(State(state): State<AppState>, Path(id): Path<String>, Query(q): Query<Get>) -> Response {
    let pool = state.db.pool();
    let c = if q.peek {
        crate::api::conversations::peek_conversation(pool, &id).await
    } else {
        crate::api::conversations::get_conversation(pool, &id).await
    };
    api_response(c)
}

#[derive(Deserialize)]
struct Rename {
    /// Your title, or null to give the conversation back to its label.
    title: Option<String>,
}

/// PATCH /api/conversations/:id — rename it. Clearing your title asks the
/// Lite slot for one again at once, in the background, whatever the
/// conversation's age; the page shows its label until it lands.
async fn rename_handler(State(state): State<AppState>, Path(id): Path<String>, Json(body): Json<Rename>) -> Response {
    let pool = state.db.pool();
    let result = crate::api::conversations::rename(pool, &id, body.title.as_deref()).await;
    if let Ok(c) = &result {
        if c.title.is_none() {
            let (pool, id) = (pool.clone(), c.id.clone());
            tokio::spawn(async move {
                if let Err(e) = crate::sessionize::summaries::title_again(&pool, &id).await {
                    tracing::warn!(session = %id, error = %e, "a cleared conversation was not titled again");
                }
            });
        }
    }
    api_response(result)
}

/// GET /api/conversations/of/:id — the conversation a message, an email or
/// an AI chat turn is part of, or null before it has been rolled into one.
async fn part_of_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::conversations::part_of(state.db.pool(), &id).await)
}

/// GET /api/browsing/:id — one run of browsing, its pages in order.
async fn get_browsing_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::browsing::get_browsing(state.db.pool(), &id).await)
}

/// PATCH /api/browsing/:id — name it, or give it back to its label.
async fn rename_browsing_handler(State(state): State<AppState>, Path(id): Path<String>, Json(body): Json<Rename>) -> Response {
    api_response(crate::api::browsing::rename(state.db.pool(), &id, body.title.as_deref()).await)
}

#[derive(Deserialize)]
struct Page {
    before: Option<DateTime<Utc>>,
    limit: Option<i64>,
}

/// GET /api/wiki/{person,place,organization,object}/:id/conversations — the
/// subject's conversations, newest first, each with the reason when your
/// server linked it as being about them; `before` pages back.
async fn for_subject_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(page): Query<Page>,
) -> Response {
    api_response(
        crate::api::conversations::for_subject(state.db.pool(), &id, page.before, page.limit.unwrap_or(20)).await,
    )
}

/// DELETE /api/conversations/:id/about/:subject — remove your server's link
/// from the conversation to that subject, for good.
async fn remove_about_handler(
    State(state): State<AppState>,
    Path((id, subject)): Path<(String, String)>,
) -> Response {
    api_response(crate::api::conversations::remove_about(state.db.pool(), &id, &subject).await)
}
