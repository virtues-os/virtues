//! The library: bookmarks, pins, projects, the lake, recently deleted and
//! the visits log.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
    Json,
    Router,
};
use serde::Deserialize;

use super::{api_response, error_response, success_message};
use crate::server::AppState;

/// This area's authenticated routes. Merged into the protected router, whose
/// `route_layer` requires a resolved `AuthUser`.
pub fn routes() -> Router<AppState> {
    Router::new()
        // Lake API
        .route("/api/lake/streams", get(list_lake_streams_handler))
        // Bookmarks API (saved web content — the manual capture door)
        .route(
            "/api/bookmarks",
            get(list_bookmarks_handler).post(save_bookmark_handler),
        )
        .route("/api/bookmarks/:id", get(get_bookmark_handler))
        // The note has its own route rather than a general PATCH: every other
        // column here belongs to a source or to the enrichment pass, and an
        // endpoint that could write them would eventually be used to.
        .route(
            "/api/bookmarks/:id/note",
            patch(update_bookmark_note_handler),
        )
        // Photo favorites, from the iPhone (`api::photos`).
        .route("/api/photos", get(list_photos_handler))
        .route("/api/photos/:id", get(get_photo_handler))
        .route("/api/photos/:id/note", patch(update_photo_note_handler))
        // A message's stored attachment (an iMessage photo the Mac sent),
        // addressed by the message row's id and the attachment's position in
        // `metadata.attachments`.
        .route(
            "/api/messages/:id/attachments/:index",
            get(get_message_attachment_handler),
        )
        // A message the assistant is sending as the owner (`outbox.rs`): where
        // it stands, for the chat's card, and the card's Cancel.
        .route("/api/messages/outbox/:id", get(get_outbox_message_handler))
        .route("/api/messages/outbox/:id/cancel", post(cancel_outbox_message_handler))
        // Sidebar pins API
        .route(
            "/api/pins",
            get(list_pins_handler).post(create_pin_handler),
        )
        .route("/api/pins/reorder", put(reorder_pins_handler))
        // What a URL's thing is called and wears now, for tabs and ref pills
        // pointing at things the client has not loaded.
        .route("/api/refs/resolve", post(resolve_refs_handler))
        .route(
            "/api/pins/:id",
            patch(update_pin_handler).delete(delete_pin_handler),
        )
        // Recently deleted: chats, pages and projects wait here 30 days.
        // Every chat, page and project DELETE lands a thing here; these are
        // the only doors to a hard delete.
        .route("/api/trash", get(list_trash_handler))
        .route("/api/trash/empty", post(empty_trash_handler))
        .route(
            "/api/trash/:kind/:id/restore",
            post(restore_trash_handler),
        )
        .route("/api/trash/:kind/:id", delete(purge_trash_handler))
        // The visits log: what the owner opens, for ⌘K's frecency prior.
        .route("/api/visits", post(record_visit_handler))
        .route("/api/visits/frecency", get(frecency_handler))
        .route("/api/visits/recent", get(recent_visits_handler))
        .route("/api/visits/picks", get(picks_handler).post(record_pick_handler))
        // The chats and pages related to the main item, which Recents lists
        // first (`api::related`).
        .route("/api/related", get(related_handler))
        // What the owner has shared through the door (`api::publications`).
        .route(
            "/api/publications",
            get(list_publications_handler).post(create_publication_handler),
        )
        .route("/api/publications/preview", get(preview_publication_handler))
        .route("/api/publications/:id/update", post(update_publication_handler))
        .route("/api/publications/:id", delete(revoke_publication_handler))
        // Projects (`api::projects`): a project, what has been added to it, and
        // its graph. Items come back inside GET /api/projects/:id.
        .route("/api/projects", get(list_projects_handler).post(create_project_handler))
        .route("/api/subjects/match", get(match_subject_handler))
        .route("/api/projects/week", get(project_week_handler))
        .route("/api/projects/reorder", put(reorder_projects_handler))
        .route("/api/notes", get(notes_handler))
        .route("/api/notes/:key", get(note_handler))
        .route("/api/notes/:key/dismiss", post(dismiss_note_handler).delete(restore_note_handler))
        .route("/api/notes/:key/mute", post(mute_note_handler).delete(unmute_note_handler))
        // What waits on you that has no row of its own (`api::inbox`):
        // messages, mail and invites, with Done, Later and the way back.
        .route("/api/inbox/waiting", get(inbox_waiting_handler))
        .route("/api/inbox/waiting/:key/done", post(inbox_done_handler))
        .route("/api/inbox/waiting/:key/later", post(inbox_later_handler))
        .route("/api/inbox/waiting/:key/mark", delete(inbox_unmark_handler))
        .route("/api/inbox/rules", get(inbox_rules_handler).post(add_inbox_rule_handler))
        .route("/api/inbox/rules/:id", delete(remove_inbox_rule_handler))
        .route("/api/inbox/notices", get(inbox_notices_handler))
        .route("/api/inbox/seen", get(inbox_seen_handler).put(mark_inbox_seen_handler))
        .route(
            "/api/projects/:id",
            get(get_project_handler)
                .put(update_project_handler)
                .delete(delete_project_handler),
        )
        .route("/api/projects/:id/archive", post(archive_project_handler))
        .route("/api/projects/:id/unarchive", post(unarchive_project_handler))
        .route("/api/projects/:id/seen", post(mark_project_seen_handler))
        .route(
            "/api/projects/:id/items",
            post(add_project_item_handler).delete(remove_project_item_handler),
        )
        .route("/api/projects/:id/items/reorder", put(reorder_project_items_handler))
        .route("/api/projects/:id/items/role", put(set_project_item_role_handler))
        .route("/api/projects/:id/graph", get(project_graph_handler))
        .route("/api/projects/:id/story", get(project_story_handler).post(write_project_story_handler))
        // Projects your server suggests after Setup (`api::project_suggestions`).
        // Saying yes makes the project; the open ones come back in GET /api/setup/meet.
        .route("/api/project-suggestions", get(list_project_suggestions_handler))
        .route("/api/project-suggestions/:id/accept", post(crate::api::project_suggestions::accept_handler))
        .route("/api/project-suggestions/:id", delete(crate::api::project_suggestions::delete_handler))
        .route("/api/project-suggestions/:id/dismiss", post(crate::api::project_suggestions::dismiss_handler))
}


// ============================================================================
// Bookmarks Handlers (saved web content — data_content_bookmark)
// ============================================================================

/// GET /api/bookmarks — one page of saved bookmarks, newest first.
/// GET /api/bookmarks/:id — one bookmark, for its detail view.
pub async fn get_bookmark_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    api_response(crate::api::bookmarks::get_bookmark(state.db.pool(), &id).await)
}

/// GET /api/messages/:id/attachments/:index — the bytes a message carried.
///
/// 404 covers every "not here": no such message, a deleted one, an index past
/// the end, or an attachment the Mac has not sent yet (iCloud had not
/// downloaded it, or it is a video and never will be sent).
pub async fn get_message_attachment_handler(
    State(state): State<AppState>,
    Path((id, index)): Path<(String, usize)>,
) -> Response {
    match crate::storage::message_media::load_attachment(state.db.pool(), &state.storage, &id, index)
        .await
    {
        Ok((bytes, declared)) => attachment_response(bytes, &declared, index),
        Err(e) => error_response(e),
    }
}

/// An attachment's bytes as a response. Whoever sent the message chose the
/// bytes and the type, so they never act as the box's own page: an image,
/// audio or video displays inline under its own type, anything else
/// downloads as `application/octet-stream`, and both are sandboxed
/// (`middleware::security::inline_type`, `STORED_FILE_CSP`). Served as the
/// sender declared, an HTML file opened at the box's address could load a
/// second attachment as same-origin script and call every `/api` route as
/// the owner.
fn attachment_response(bytes: Vec<u8>, declared: &str, index: usize) -> Response {
    use crate::middleware::security::{inline_type, STORED_FILE_CSP};
    use axum::http::header;
    let (content_type, disposition) = match inline_type(declared) {
        Some(t) => (t.to_string(), "inline".to_string()),
        None => (
            "application/octet-stream".to_string(),
            format!(
                "attachment; filename=\"attachment-{index}.{}\"",
                crate::storage::message_media::extension_for(declared)
            ),
        ),
    };
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CONTENT_LENGTH, bytes.len().to_string()),
            (header::CONTENT_SECURITY_POLICY, STORED_FILE_CSP.to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            // The bytes behind an (id, index) never change; a deletion
            // makes the route 404 rather than serve different bytes.
            (header::CACHE_CONTROL, "private, max-age=86400".to_string()),
        ],
        bytes,
    )
        .into_response()
}

/// GET /api/messages/outbox/:id — a sent or scheduled message, as it stands.
pub async fn get_outbox_message_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(outbox_row(crate::outbox::get(state.db.pool(), &id).await, &id))
}

/// POST /api/messages/outbox/:id/cancel — stop a message that has not gone.
/// Answers with the row: `cancelled` when it was stopped, its own state when
/// it had already gone.
pub async fn cancel_outbox_message_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(outbox_row(crate::outbox::cancel(state.db.pool(), &id).await, &id))
}

fn outbox_row(
    row: sqlx::Result<Option<crate::outbox::Outgoing>>,
    id: &str,
) -> crate::error::Result<crate::outbox::Outgoing> {
    row?.ok_or_else(|| crate::error::Error::NotFound(format!("no message {id}")))
}

/// PATCH /api/bookmarks/:id/note — write the user's marginalia.
pub async fn update_bookmark_note_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<crate::api::bookmarks::UpdateNoteRequest>,
) -> Response {
    api_response(crate::api::bookmarks::update_note(state.db.pool(), &id, req).await)
}

pub async fn list_bookmarks_handler(
    State(state): State<AppState>,
    Query(query): Query<crate::api::bookmarks::ListBookmarksQuery>,
) -> Response {
    api_response(crate::api::bookmarks::list_bookmarks(state.db.pool(), query).await)
}

/// POST /api/bookmarks — save a URL (idempotent on canonical URL). The manual
/// capture door; enrichment backfills titles/extraction later.
pub async fn save_bookmark_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::bookmarks::SaveBookmarkRequest>,
) -> Response {
    match crate::api::bookmarks::save_bookmark(state.db.pool(), request).await {
        Ok(saved) => (StatusCode::CREATED, Json(saved)).into_response(),
        Err(e) => error_response(e),
    }
}

// ============================================================================
// Photo favorites (data_content_photo)
// ============================================================================

/// GET /api/photos: one page of photo favorites, most recently taken first.
pub async fn list_photos_handler(
    State(state): State<AppState>,
    Query(query): Query<crate::api::photos::ListPhotosQuery>,
) -> Response {
    api_response(crate::api::photos::list_photos(state.db.pool(), query).await)
}

/// GET /api/photos/:id: one photo, for its page.
pub async fn get_photo_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::photos::get_photo(state.db.pool(), &id).await)
}

/// PATCH /api/photos/:id/note: write the owner's note.
pub async fn update_photo_note_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<crate::api::bookmarks::UpdateNoteRequest>,
) -> Response {
    api_response(crate::api::photos::update_note(state.db.pool(), &id, req).await)
}

// ============================================================================
// Pins Handlers (sidebar pinned URLs)
// ============================================================================

/// GET /api/pins — list all pins, ordered by `sort_order`.
pub async fn list_pins_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::pins::list_pins(state.db.pool()).await)
}

/// POST /api/pins — pin a URL (idempotent on URL).
pub async fn create_pin_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::pins::CreatePinRequest>,
) -> Response {
    match crate::api::pins::create_pin(state.db.pool(), request).await {
        Ok(pin) => (StatusCode::CREATED, Json(pin)).into_response(),
        Err(e) => error_response(e),
    }
}

/// PATCH /api/pins/:id — update label / icon / sort_order.
pub async fn update_pin_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<crate::api::pins::UpdatePinRequest>,
) -> Response {
    api_response(crate::api::pins::update_pin(state.db.pool(), &id, request).await)
}

/// DELETE /api/pins/:id — unpin.
pub async fn delete_pin_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match crate::api::pins::delete_pin(state.db.pool(), &id).await {
        Ok(_) => success_message("Pin removed"),
        Err(e) => error_response(e),
    }
}

#[derive(serde::Deserialize)]
pub struct ReorderPinsRequest {
    pub urls: Vec<String>,
}

/// PUT /api/pins/reorder — reorder all pins to match the supplied URL list.
pub async fn reorder_pins_handler(
    State(state): State<AppState>,
    Json(request): Json<ReorderPinsRequest>,
) -> Response {
    match crate::api::pins::reorder_pins(state.db.pool(), &request.urls).await {
        Ok(_) => success_message("Pins reordered"),
        Err(e) => error_response(e),
    }
}

#[derive(serde::Deserialize)]
pub struct ResolveRefsRequest {
    pub urls: Vec<String>,
}

/// POST /api/refs/resolve — live identities for up to 200 URLs.
pub async fn resolve_refs_handler(
    State(state): State<AppState>,
    Json(request): Json<ResolveRefsRequest>,
) -> Response {
    let urls: Vec<String> = request.urls.into_iter().take(200).collect();
    match crate::api::refs::resolve_identities(state.db.pool(), &urls).await {
        Ok(map) => {
            let refs: Vec<_> = urls.iter().filter_map(|u| map.get(u)).collect();
            Json(serde_json::json!({ "refs": refs })).into_response()
        }
        Err(e) => error_response(e),
    }
}

// ============================================================================
// Projects Handlers
// ============================================================================

#[derive(Deserialize)]
pub struct MatchSubjectQuery {
    name: String,
}

/// GET /api/subjects/match?name= - The subjects a new project's name matches
pub async fn match_subject_handler(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<MatchSubjectQuery>,
) -> Response {
    api_response(crate::api::projects::match_subject_name(state.db.pool(), &q.name).await)
}

/// GET /api/projects - List the projects
pub async fn list_projects_handler(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<ListProjectsQuery>,
) -> Response {
    api_response(
        crate::api::projects::list_projects(
            state.db.pool(),
            q.include_archived.unwrap_or(false),
            q.member.as_deref(),
        )
        .await,
    )
}

#[derive(Deserialize)]
pub struct ListProjectsQuery {
    /// `?include_archived=true` — archived projects too, for the projects page,
    /// which folds them.
    pub include_archived: Option<bool>,
    /// `?member=/page/…` — only the projects holding that url.
    pub member: Option<String>,
}

/// POST /api/projects/:id/archive — archive a project (kept, out of the
/// working view). A body is not read: an older app sends how it ended, and a
/// project now only ends archived.
pub async fn archive_project_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match crate::api::projects::archive_project(state.db.pool(), &id).await {
        Ok(()) => success_message("Project archived"),
        Err(e) => error_response(e),
    }
}

/// POST /api/projects/:id/seen - You opened the project's page; its sidebar dot clears
pub async fn mark_project_seen_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::projects::mark_project_seen(state.db.pool(), &id).await)
}

/// POST /api/projects/:id/unarchive
pub async fn unarchive_project_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match crate::api::projects::unarchive_project(state.db.pool(), &id).await {
        Ok(()) => success_message("Project unarchived"),
        Err(e) => error_response(e),
    }
}

/// GET /api/projects/:id - Get a single project with its members
pub async fn get_project_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::projects::get_project(state.db.pool(), &id).await)
}

/// GET /api/projects/:id/story - The project's story, or null when it has
/// none, and whether a request for it is still being worked on (`asking`).
pub async fn project_story_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    use crate::api::wiki_maintainer::project_story;
    let pool = state.db.pool();
    let read = async {
        let story = project_story::read(pool, &id).await?;
        let asking = project_story::is_asking(pool, &id).await?;
        Ok::<_, crate::error::Error>(serde_json::json!({ "story": story, "asking": asking }))
    };
    api_response(read.await)
}

/// POST /api/projects/:id/story - Ask the wiki maintainer for the project's
/// story: its first, or a revision from what came in since it last looked.
///
/// The request is kept (`project_story::request_story`) and the skill
/// starts at once, as the Write button on a person's page does
/// (`wiki::write_article_handler`). The page asks for the story until the
/// request is done.
pub async fn write_project_story_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let pool = state.db.pool();
    if let Err(e) = crate::api::wiki_maintainer::project_story::request_story(pool, &id).await {
        return error_response(e);
    }
    match super::wiki::start_maintainer(&state).await {
        Ok(()) => (StatusCode::ACCEPTED, Json(serde_json::json!({ "requested": true }))).into_response(),
        Err(e) => error_response(e),
    }
}

/// POST /api/projects - Create a project
pub async fn create_project_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::projects::CreateProjectRequest>,
) -> Response {
    match crate::api::projects::create_project(state.db.pool(), request).await {
        Ok(project) => {
            // A new project gets its note of what belongs and one look
            // back over the last year, by itself.
            crate::api::project_records::start_for_new_in_background(state.db.pool().clone(), project.id.clone());
            (StatusCode::CREATED, Json(project)).into_response()
        }
        Err(e) => error_response(e),
    }
}

/// PUT /api/projects/:id - Update a project
pub async fn update_project_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<crate::api::projects::UpdateProjectRequest>,
) -> Response {
    api_response(crate::api::projects::update_project(state.db.pool(), &id, request).await)
}

/// DELETE /api/projects/:id - Delete a project
pub async fn delete_project_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match crate::api::projects::delete_project(state.db.pool(), &id).await {
        Ok(_) => success_message("Project deleted"),
        Err(e) => error_response(e),
    }
}

/// POST /api/projects/:id/items - Add a member URL to a project
pub async fn add_project_item_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<crate::api::projects::AddProjectItemRequest>,
) -> Response {
    match crate::api::projects::add_project_item(state.db.pool(), &id, request).await {
        Ok(item) => (StatusCode::CREATED, Json(item)).into_response(),
        Err(e) => error_response(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct RemoveProjectItemRequest {
    pub url: String,
}

/// DELETE /api/projects/:id/items - Remove a member URL from a project
pub async fn remove_project_item_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RemoveProjectItemRequest>,
) -> Response {
    match crate::api::projects::remove_project_item(state.db.pool(), &id, &request.url).await {
        Ok(_) => {
            // A few similar removals make one question in the Inbox. It
            // does nothing until enough removals wait.
            crate::api::project_records::ask_about_removals_in_background(state.db.pool().clone(), id);
            success_message("Item removed from project")
        }
        Err(e) => error_response(e),
    }
}

/// GET /api/project-suggestions — the open suggestions the Inbox lists.
pub async fn list_project_suggestions_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::project_suggestions::list_open(state.db.pool()).await)
}

/// PUT /api/projects/reorder — put projects in the order of the supplied ids.
pub async fn reorder_projects_handler(
    State(state): State<AppState>,
    Json(request): Json<crate::api::projects::ReorderProjectsRequest>,
) -> Response {
    match crate::api::projects::reorder_projects(state.db.pool(), &request.ids).await {
        Ok(_) => success_message("Projects reordered"),
        Err(e) => error_response(e),
    }
}

/// PUT /api/projects/:id/items/reorder - Reorder project members
pub async fn reorder_project_items_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<crate::api::projects::ReorderProjectItemsRequest>,
) -> Response {
    match crate::api::projects::reorder_project_items(state.db.pool(), &id, request).await {
        Ok(_) => success_message("Project items reordered"),
        Err(e) => error_response(e),
    }
}

/// PUT /api/projects/:id/items/role - Set a member's role
pub async fn set_project_item_role_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<crate::api::projects::SetProjectItemRoleRequest>,
) -> Response {
    match crate::api::projects::set_project_item_role(state.db.pool(), &id, request).await {
        Ok(item) => Json(item).into_response(),
        Err(e) => error_response(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ProjectWeekQuery {
    /// The week's first day, `YYYY-MM-DD`. Absent: the Monday of the owner's
    /// current week.
    pub start: Option<chrono::NaiveDate>,
}

/// GET /api/projects/week - Each active project's time by day, spent and ahead
pub async fn project_week_handler(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<ProjectWeekQuery>,
) -> Response {
    use chrono::Datelike;
    let pool = state.db.pool();
    let start = match q.start {
        Some(start) => start,
        None => {
            let today = crate::timezone::home_today(pool).await;
            today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64)
        }
    };
    api_response(crate::api::project_week::week(pool, start).await)
}

/// GET /api/inbox/waiting - Messages, mail and invites that wait on you
pub async fn inbox_waiting_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::inbox::waiting(state.db.pool()).await)
}

/// GET /api/inbox/notices - What is worth a notification on your Mac and phone
pub async fn inbox_notices_handler(State(state): State<AppState>, user: crate::middleware::auth::AuthUser) -> Response {
    api_response(crate::api::notices::for_device(&state.db, &user.device_id).await)
}

/// POST /api/inbox/waiting/:key/done - You answered it where your server cannot see
pub async fn inbox_done_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::inbox::done(state.db.pool(), &key).await)
}

#[derive(Debug, serde::Deserialize)]
pub struct InboxLaterBody {
    pub remind_at: chrono::DateTime<chrono::Utc>,
}

/// POST /api/inbox/waiting/:key/later - Out of the Inbox until `remind_at`
pub async fn inbox_later_handler(
    State(state): State<AppState>,
    Path(key): Path<String>,
    Json(body): Json<InboxLaterBody>,
) -> Response {
    api_response(crate::api::inbox::later(state.db.pool(), &key, body.remind_at).await)
}

/// GET /api/inbox/seen - Your server's Inbox items seen at the last look, or null
pub async fn inbox_seen_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::inbox::seen(state.db.pool()).await)
}

#[derive(serde::Deserialize)]
pub struct InboxSeenBody {
    pub keys: Vec<String>,
}

/// PUT /api/inbox/seen - You opened the Inbox: these keys are what showed
pub async fn mark_inbox_seen_handler(State(state): State<AppState>, Json(body): Json<InboxSeenBody>) -> Response {
    api_response(crate::api::inbox::mark_seen(state.db.pool(), &body.keys).await)
}

/// DELETE /api/inbox/waiting/:key/mark - Undo Done or Later
pub async fn inbox_unmark_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::inbox::unmark(state.db.pool(), &key).await)
}

/// GET /api/inbox/rules - What you told your Inbox, newest first
pub async fn inbox_rules_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::inbox::rules(state.db.pool()).await)
}

/// POST /api/inbox/rules - Don't bring this kind, from this person or sender, or for this project
pub async fn add_inbox_rule_handler(State(state): State<AppState>, Json(body): Json<crate::api::inbox::NewRule>) -> Response {
    api_response(crate::api::inbox::add_rule(state.db.pool(), body).await)
}

/// DELETE /api/inbox/rules/:id - Undo a rule
pub async fn remove_inbox_rule_handler(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    api_response(crate::api::inbox::remove_rule(state.db.pool(), &id).await)
}

#[derive(Debug, serde::Deserialize)]
pub struct NotesQuery {
    /// `true` lists the notes set aside with "Not now" instead.
    #[serde(default)]
    pub set_aside: bool,
}

/// GET /api/notes - What your server noticed about your tasks and projects.
/// `?set_aside=true` lists the ones set aside, to bring one back.
pub async fn notes_handler(State(state): State<AppState>, Query(q): Query<NotesQuery>) -> Response {
    if q.set_aside {
        api_response(crate::api::notes::set_aside(state.db.pool()).await)
    } else {
        api_response(crate::api::notes::notes(state.db.pool()).await)
    }
}

/// GET /api/notes/:key - One note and what it rests on
pub async fn note_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::notes::note(state.db.pool(), &key).await)
}

/// POST /api/notes/:key/dismiss - Not now
pub async fn dismiss_note_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::notes::dismiss(state.db.pool(), &key).await)
}

/// DELETE /api/notes/:key/dismiss - Bring a set-aside note back
pub async fn restore_note_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::notes::restore(state.db.pool(), &key).await)
}

/// POST /api/notes/:key/mute - Fewer like this
pub async fn mute_note_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::notes::set_muted(state.db.pool(), &key, true).await)
}

/// DELETE /api/notes/:key/mute - Raise this kind of note again
pub async fn unmute_note_handler(State(state): State<AppState>, Path(key): Path<String>) -> Response {
    api_response(crate::api::notes::set_muted(state.db.pool(), &key, false).await)
}

/// GET /api/projects/:id/graph - Entities referenced across the members
pub async fn project_graph_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match crate::api::projects::project_graph(state.db.pool(), &id).await {
        Ok(graph) => Json(graph).into_response(),
        Err(e) => error_response(e),
    }
}

// ============================================================================
// Lake API handlers
// ============================================================================

/// GET /api/lake/streams - List all streams in the lake
pub async fn list_lake_streams_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::lake::list_lake_streams(state.db.pool()).await)
}

// ============================================================================
// Recently deleted — the trash for chats, pages and projects (`api::trash`)
// ============================================================================

/// GET /api/trash — everything in the trash, all kinds, newest deletion first.
pub async fn list_trash_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::trash::list_trash(state.db.pool()).await)
}

/// POST /api/trash/:kind/:id/restore
pub async fn restore_trash_handler(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
) -> Response {
    let kind = match crate::api::trash::TrashKind::parse(&kind) {
        Ok(k) => k,
        Err(e) => return error_response(e),
    };
    match crate::api::trash::restore(state.db.pool(), kind, &id).await {
        Ok(()) => success_message("Restored"),
        Err(e) => error_response(e),
    }
}

/// DELETE /api/trash/:kind/:id — delete forever. Refuses anything not in the
/// trash; the 30 days cannot be skipped from here.
pub async fn purge_trash_handler(
    State(state): State<AppState>,
    Path((kind, id)): Path<(String, String)>,
) -> Response {
    let kind = match crate::api::trash::TrashKind::parse(&kind) {
        Ok(k) => k,
        Err(e) => return error_response(e),
    };
    match crate::api::trash::purge_trashed(state.db.pool(), kind, &id).await {
        Ok(()) => success_message("Deleted forever"),
        Err(e) => error_response(e),
    }
}

/// POST /api/trash/empty
pub async fn empty_trash_handler(State(state): State<AppState>) -> Response {
    api_response(
        crate::api::trash::empty_trash(state.db.pool())
            .await
            .map(|deleted_count| serde_json::json!({ "deleted_count": deleted_count })),
    )
}

// ============================================================================
// Visits — the frecency log behind ⌘K (`api::visits`)
// ============================================================================

/// POST /api/visits — the owner opened something ⌘K finds themselves.
pub async fn record_visit_handler(
    State(state): State<AppState>,
    Json(req): Json<crate::api::visits::RecordVisitRequest>,
) -> Response {
    match crate::api::visits::record_visit(state.db.pool(), req).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

/// GET /api/visits/recent — each record's last visit, newest first.
pub async fn recent_visits_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::visits::recent(state.db.pool()).await)
}

#[derive(Debug, Deserialize)]
pub struct RelatedQuery {
    /// The main item's route, such as `/chat/<id>`.
    pub route: String,
}

/// GET /api/related?route=… — the chats and pages related to one item.
pub async fn related_handler(State(state): State<AppState>, Query(q): Query<RelatedQuery>) -> Response {
    api_response(crate::api::related::related(state.db.pool(), &q.route).await)
}

/// GET /api/visits/frecency — every visited record's score, highest first.
pub async fn frecency_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::visits::frecency(state.db.pool()).await)
}

/// POST /api/visits/picks — the owner chose a row in ⌘K after typing `query`.
pub async fn record_pick_handler(
    State(state): State<AppState>,
    Json(req): Json<crate::api::visits::RecordPickRequest>,
) -> Response {
    match crate::api::visits::record_pick(state.db.pool(), req).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error_response(e),
    }
}

/// GET /api/visits/picks — every typed text and choice, scored, highest first.
pub async fn picks_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::visits::picks(state.db.pool()).await)
}

// ============================================================================
// Publications — what the owner has shared (`api::publications`)
// ============================================================================

/// GET /api/publications — every link the owner has made, revoked ones too.
pub async fn list_publications_handler(State(state): State<AppState>) -> Response {
    api_response(crate::api::publications::list(state.db.pool()).await)
}

/// POST /api/publications — share a skill's face.
pub async fn create_publication_handler(
    State(state): State<AppState>,
    Json(req): Json<crate::api::publications::CreateRequest>,
) -> Response {
    api_response(crate::api::publications::create(state.db.pool(), &state.drive_config, req).await)
}

#[derive(Debug, Deserialize)]
pub struct PreviewQuery {
    pub skill_id: Option<String>,
    pub page_id: Option<String>,
    pub chat_id: Option<String>,
}

/// GET /api/publications/preview?skill_id= | ?page_id= | ?chat_id= — what sharing would send.
pub async fn preview_publication_handler(
    State(state): State<AppState>,
    Query(q): Query<PreviewQuery>,
) -> Response {
    let producer = match crate::api::publications::Producer::from_ids(q.skill_id, q.page_id, q.chat_id) {
        Ok(p) => p,
        Err(e) => return error_response(e),
    };
    api_response(crate::api::publications::preview(state.db.pool(), &state.drive_config, &producer).await)
}

/// POST /api/publications/:id/update — re-freeze the face under the same link.
pub async fn update_publication_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    api_response(crate::api::publications::update(state.db.pool(), &state.drive_config, &id).await)
}

/// DELETE /api/publications/:id — stop serving the link.
pub async fn revoke_publication_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    api_response(crate::api::publications::revoke(state.db.pool(), &id).await)
}

#[cfg(test)]
mod tests {
    use super::attachment_response;
    use crate::middleware::security::STORED_FILE_CSP;
    use axum::http::header;

    fn served(declared: &str) -> axum::http::HeaderMap {
        attachment_response(b"bytes".to_vec(), declared, 1).headers().clone()
    }

    /// A file a stranger sent opens as a download under a type no browser
    /// runs, and sandboxed even then.
    #[test]
    fn an_attachment_that_could_run_script_downloads() {
        for (declared, filename) in [
            ("text/html", "attachment-1.bin"),
            ("image/svg+xml", "attachment-1.bin"),
            ("text/javascript", "attachment-1.bin"),
            ("application/pdf", "attachment-1.pdf"),
            ("text/plain", "attachment-1.txt"),
        ] {
            let h = served(declared);
            assert_eq!(h[header::CONTENT_TYPE], "application/octet-stream", "{declared}");
            assert_eq!(h[header::CONTENT_DISPOSITION], format!("attachment; filename=\"{filename}\"").as_str());
            assert_eq!(h[header::CONTENT_SECURITY_POLICY], STORED_FILE_CSP, "{declared}");
            assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{declared}");
        }
    }

    /// A photo still displays where the app draws it.
    #[test]
    fn an_image_attachment_displays_inline() {
        let h = served("image/jpeg");
        assert_eq!(h[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(h[header::CONTENT_DISPOSITION], "inline");
        assert_eq!(h[header::CONTENT_SECURITY_POLICY], STORED_FILE_CSP);
        assert_eq!(h[header::CONTENT_LENGTH], "5");
    }
}
