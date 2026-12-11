//! Tasks: the shared to-do list (`crate::api::tasks`). Every change made
//! here is signed by the owner; the assistant writes through its tools.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;

mod task_guess;
mod time_phrase;

use super::{api_response, error_response};
use crate::api::tasks::{self, ListFilter, NewTask, Origin, TaskPatch, Writer};
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list_tasks_handler).post(create_task_handler))
        .route("/api/tasks/read-time", post(read_time_handler))
        .route("/api/tasks/guess", post(guess_handler))
        .route("/api/tasks/:id", get(get_task_handler).patch(update_task_handler).delete(delete_task_handler))
        .route("/api/tasks/:id/notes", post(add_note_handler))
        .route("/api/tasks/:id/events", get(list_events_handler))
        .route("/api/tasks/:id/reminders", post(add_reminder_handler))
        .route("/api/tasks/:id/reminders/:reminder_id", delete(remove_reminder_handler))
        // TODO(2026-11-28): move to the project routes in library.rs, which
        // another session had open when this was added.
        .route("/api/projects/time", post(record_project_time_handler))
        .route("/api/projects/:id/previews", get(project_previews_handler))
}

/// GET /api/projects/:id/previews — the first words of each thing in the
/// project, keyed by its url (`api::projects::project_previews`).
async fn project_previews_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::projects::project_previews(state.db.pool(), &id).await)
}

/// POST /api/projects/time — spans of time spent in the app on projects'
/// tabs, which the week counts as time spent (`api::project_week::record_time`).
async fn record_project_time_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::project_week::RecordTimeRequest>,
) -> Response {
    api_response(crate::api::project_week::record_time(state.db.pool(), request).await.map(|stored| serde_json::json!({ "stored": stored })))
}

/// GET /api/tasks?status=open|closed|all&assignee=&project_id=
async fn list_tasks_handler(
    State(state): State<AppState>,
    Query(filter): Query<ListFilter>,
) -> Response {
    api_response(tasks::list_tasks(state.db.pool(), &filter).await)
}

/// POST /api/tasks — one task, typed into the list.
async fn create_task_handler(
    State(state): State<AppState>,
    Json(request): Json<NewTask>,
) -> Response {
    match tasks::create_tasks(state.db.pool(), vec![request], Origin::Owner, &Writer::owner()).await
    {
        Ok(mut created) => {
            tasks::estimate_durations_later(state.db.pool(), &created);
            (StatusCode::CREATED, Json(created.remove(0))).into_response()
        }
        Err(e) => error_response(e),
    }
}

async fn get_task_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(tasks::get_task(state.db.pool(), &id).await)
}

/// PATCH /api/tasks/:id — any field, including status.
async fn update_task_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(patch): Json<TaskPatch>,
) -> Response {
    api_response(tasks::update_task(state.db.pool(), &id, patch, &Writer::owner()).await)
}

/// DELETE /api/tasks/:id — delete a task for good (`tasks::delete_task`).
async fn delete_task_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match tasks::delete_task(state.db.pool(), &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

#[derive(Debug, Deserialize)]
struct NoteRequest {
    text: String,
}

async fn add_note_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<NoteRequest>,
) -> Response {
    match tasks::add_note(state.db.pool(), &id, &request.text, &Writer::owner()).await {
        Ok(event) => (StatusCode::CREATED, Json(event)).into_response(),
        Err(e) => error_response(e),
    }
}

#[derive(Debug, Deserialize)]
struct ReminderRequest {
    remind_at: crate::types::Timestamp,
}

/// POST /api/tasks/:id/reminders — remind the owner of the task at a time
/// still to come. Returns the task with its reminders.
async fn add_reminder_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ReminderRequest>,
) -> Response {
    api_response(tasks::add_reminder(state.db.pool(), &id, request.remind_at).await)
}

#[derive(Debug, Deserialize)]
struct ReadTimeRequest {
    text: String,
}

/// POST /api/tasks/read-time — read a day or time from a phrase the app's
/// own reader could not. Answers `{ "read": { due_on, planned_at } }` (a day alone is the due day, a time the planned time), or
/// `{ "read": null }` when the phrase is not a day or a time. One model call;
/// nothing is saved.
async fn read_time_handler(State(state): State<AppState>, Json(request): Json<ReadTimeRequest>) -> Response {
    api_response(
        time_phrase::read(state.db.pool(), &request.text)
            .await
            .map(|read| serde_json::json!({ "read": read })),
    )
}

/// POST /api/tasks/guess — guess, from a task the owner is typing, which of
/// their projects it belongs to, the person it names and how long it takes.
/// Answers `{ project_id, person_url, person_name, minutes }`, each null when
/// there is no guess. One lite-slot call; nothing is saved.
async fn guess_handler(State(state): State<AppState>, Json(request): Json<ReadTimeRequest>) -> Response {
    api_response(task_guess::guess(state.db.pool(), &request.text).await)
}

/// DELETE /api/tasks/:id/reminders/:reminder_id — take one reminder off.
async fn remove_reminder_handler(
    State(state): State<AppState>,
    Path((id, reminder_id)): Path<(String, String)>,
) -> Response {
    api_response(tasks::remove_reminder(state.db.pool(), &id, &reminder_id).await)
}

async fn list_events_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(tasks::list_events(state.db.pool(), &id).await)
}
