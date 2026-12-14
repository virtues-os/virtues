//! Skill views: the HTML a skill shows, served into a sandboxed iframe.
//!
//! A view is `view.html` inside the skill's folder, or `index.html` in the
//! folder's earlier `face/` directory. The web app renders it in an
//! `<iframe sandbox="allow-scripts">`. The sandbox (no
//! `allow-same-origin`) gives the document an **opaque origin**, so it holds
//! no cookies/storage and cannot read the parent. The box injects two
//! runtime files: `virtues.css` (theme variables) and `virtues.js` (a scoped
//! read-only `virtues.query(sql)` bridge; `virtues.open(route)`, which asks
//! the app around the frame to open one of its routes; and `virtues.browse(url)`
//! and `virtues.copy(text)`, which ask it to open a website the skill lists
//! under `links` and to copy text, while you are using the view).
//!
//! ## Trust model
//!
//! - Transport (proven iroh peer) is the outer wall, as for every route.
//! - The **inner wall is CORS**: only the routes in this module answer with
//!   `Access-Control-Allow-Origin: *`, so fetches from the opaque-origin
//!   iframe can read *these* responses and nothing else on the API.
//! - Data access needs a **view token** (minted by the authenticated app
//!   per iframe load, short-lived, bound to one skill) and executes logged
//!   in as the `virtues_view_reader` PG role (`database::restricted`) —
//!   default-deny, SELECT granted only on `data_*` / `wiki_*` tables and
//!   `skill_*` schemas — inside a READ ONLY transaction with a statement
//!   timeout.
//! - A view's documents get a strict CSP: no external hosts, ever.

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::api::ranged;
use super::webhook::AppState;

// ============================================================================
// View tokens
// ============================================================================

const TOKEN_TTL: Duration = Duration::from_secs(60 * 60); // one iframe session
const MAX_ROWS: usize = 5000;

struct ViewToken {
    skill_id: String,
    expires: Instant,
}

fn token_store() -> &'static Mutex<HashMap<String, ViewToken>> {
    static STORE: OnceLock<Mutex<HashMap<String, ViewToken>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mint_token(skill_id: &str) -> String {
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let mut store = token_store().lock().expect("view token lock poisoned");
    // Opportunistic GC so the map can't grow unboundedly.
    store.retain(|_, t| t.expires > Instant::now());
    store.insert(
        token.clone(),
        ViewToken {
            skill_id: skill_id.to_string(),
            expires: Instant::now() + TOKEN_TTL,
        },
    );
    token
}

fn validate_token(token: &str) -> Option<String> {
    let store = token_store().lock().expect("view token lock poisoned");
    store
        .get(token)
        .filter(|t| t.expires > Instant::now())
        .map(|t| t.skill_id.clone())
}

/// `GET /api/skills/:id/view-token`: minted by the authenticated app per
/// iframe load. (Reaching this route at all required the proven transport.)
/// It also says the skill's `links`, the websites its view may open with
/// `virtues.browse`: the app around the frame refuses every other address.
pub async fn mint_view_token_handler(
    State(state): State<AppState>,
    crate::server::api::skills::SkillIdPath(skill_id): crate::server::api::skills::SkillIdPath,
) -> Response {
    if view_for(&skill_id).is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "skill has no view" })),
        )
            .into_response();
    }
    // A view on disk whose skill has no row yet has no links.
    let links: Option<serde_json::Value> =
        match sqlx::query_scalar("SELECT config->'links' FROM app_skills WHERE id = $1")
            .bind(&skill_id)
            .fetch_optional(state.db.pool())
            .await
        {
            Ok(row) => row.flatten(),
            Err(e) => {
                tracing::error!(skill = %skill_id, error = %e, "reading a view's links failed");
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": "Your server couldn't read this skill. Try again." })),
                )
                    .into_response();
            }
        };
    let links: Vec<String> = links
        .as_ref()
        .and_then(serde_json::Value::as_array)
        .map(|a| a.iter().filter_map(serde_json::Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    let token = mint_token(&skill_id);
    Json(serde_json::json!({
        "token": token,
        "expires_in_seconds": TOKEN_TTL.as_secs(),
        "links": links,
    }))
    .into_response()
}

// ============================================================================
// Serving a view's files
// ============================================================================

/// Where a skill's view is: the folder's single `view.html`, or its earlier
/// `face/` directory. Never the folder root, so the manifest, the prompt and
/// the code are not exposed to the iframe.
#[derive(Debug, Clone)]
pub enum ViewFiles {
    /// `<skill folder>/face/`, served whole, with `index.html` as its page.
    Folder(std::path::PathBuf),
    /// `<skill folder>/view.html`, the only file served.
    File(std::path::PathBuf),
}

impl ViewFiles {
    /// The page itself.
    pub fn index(&self) -> std::path::PathBuf {
        match self {
            ViewFiles::Folder(dir) => dir.join("index.html"),
            ViewFiles::File(file) => file.clone(),
        }
    }
}

/// The view of a skill id, if it has one.
pub fn view_for(skill_id: &str) -> Option<ViewFiles> {
    let dir = crate::skill_templates::dir_for_skill_id(skill_id)?;
    view_in(&crate::skill_templates::resolve_skill_dir(&dir))
}

/// The view in a skill's folder, if it has one. `view.html` wins when a
/// folder has both, which only happens mid-conversion.
// TODO(2026-12-14): migrate each skill that still has a `face/` folder to
// `view.html`, then stop reading the folder. Reconcile logs every one
// (`skill_templates::reconcile_templates`).
pub fn view_in(folder: &std::path::Path) -> Option<ViewFiles> {
    let view = folder.join("view.html");
    if view.is_file() {
        return Some(ViewFiles::File(view));
    }
    let face = folder.join("face");
    face.join("index.html").is_file().then_some(ViewFiles::Folder(face))
}

fn cors_headers(headers: &mut HeaderMap) {
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization, content-type"),
    );
}

/// The origin of the app's own copy of the web app in the Mac and phone apps:
/// the `virtues` scheme the shell registers (`apps/web/src-tauri`), always on
/// host `localhost`.
const APP_ORIGIN: &str = "virtues://localhost";

/// Strict CSP for a view's files: same-URL-origin subresources only, no
/// external hosts, and the document sandboxed as `SkillViewFrame`'s
/// `<iframe sandbox="allow-scripts">` sandboxes it. The route is public, so
/// a view can be loaded top-level too: a link to `/view/<id>/` in a page
/// (a file block's card, its Open), or a typed address. Unsandboxed there,
/// its script would run on the box's own origin, where every `/api` route
/// answers it as the owner. The CSP's sandbox gives it the frame's opaque
/// origin wherever it is loaded, and is sent with every file, since an SVG
/// opened on its own runs script too.
///
/// By CSP spec `'self'` matches nothing for an opaque origin. WebKit
/// enforces that literally: a CSP of `script-src 'self'` refuses the view's
/// own `virtues.js`, so the panel never runs the bridge (Chromium is lenient
/// here, which is how it went unnoticed). So the box's origin is named
/// explicitly on every directive, derived from the request's Host header so
/// it stays right on whichever hostname the box is reached by (`localhost`,
/// `.local`, Tailscale, LAN). Still no external hosts; CORS (absent
/// everywhere but this module) blocks reading anything else.
///
/// `frame-ancestors` names who may frame it: the box's own origin, and the
/// Mac and phone apps, which carry the app at [`APP_ORIGIN`] and load the
/// view from the box's address, so the two never share an origin. The
/// security layer's `X-Frame-Options: SAMEORIGIN` alone refuses that frame
/// in WebKit and leaves it empty; a browser that reads `frame-ancestors`
/// follows it in place of `X-Frame-Options`.
fn view_csp(req_headers: &HeaderMap) -> String {
    let host = req_headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost");
    let scheme = req_headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("http");
    let origin = format!("{scheme}://{host}");
    format!(
        "sandbox allow-scripts; \
         default-src 'none'; \
         script-src 'self' {origin} 'unsafe-inline'; \
         style-src 'self' {origin} 'unsafe-inline'; \
         img-src 'self' {origin} data: blob:; \
         media-src 'self' {origin} blob:; \
         font-src 'self' {origin} data:; \
         connect-src 'self' {origin}; \
         frame-ancestors {origin} {APP_ORIGIN}"
    )
}

/// `GET /view/:skill_id/` and `GET /view/:skill_id/*path` — static files
/// of the skill's view. `virtues.js` / `virtues.css` resolve
/// from the injected runtime, shadowing any local file of the same name.
pub async fn view_file_handler(
    Path((skill_id, path)): Path<(String, String)>,
    req_headers: HeaderMap,
) -> Response {
    serve_view_file(&skill_id, &path, &req_headers).await
}

pub async fn view_index_handler(
    crate::server::api::skills::SkillIdPath(skill_id): crate::server::api::skills::SkillIdPath,
    req_headers: HeaderMap,
) -> Response {
    serve_view_file(&skill_id, "index.html", &req_headers).await
}

async fn serve_view_file(skill_id: &str, raw_path: &str, req_headers: &HeaderMap) -> Response {
    let rel = if raw_path.is_empty() { "index.html" } else { raw_path };

    // Injected runtime files shadow local ones.
    if rel == "virtues.js" {
        return static_lib(VIRTUES_JS, "application/javascript; charset=utf-8");
    }
    if rel == "virtues.css" {
        return static_lib(VIRTUES_CSS, "text/css; charset=utf-8");
    }

    match view_for(skill_id) {
        Some(view) => serve_from_view(view, rel, req_headers).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// One file of a view, streamed from disk in the byte ranges a video player
/// asks for ([`ranged::file_response`]). A `face/` folder serves every file in
/// it. `view.html` is the page, and beside it the view may load the
/// pictures, videos and fonts in its skill's `assets/` folder as
/// `assets/<file>`. Nothing else in that folder is served, because this
/// route answers anyone who can reach the server.
async fn serve_from_view(view: ViewFiles, rel: &str, req_headers: &HeaderMap) -> Response {
    let (folder, rel, media_only) = match view {
        ViewFiles::Folder(dir) => (dir, rel, false),
        ViewFiles::File(file) => {
            if rel == "index.html" {
                let headers = view_file_headers("text/html; charset=utf-8", req_headers);
                return ranged::file_response(&file, headers, req_headers).await;
            }
            match (rel.strip_prefix("assets/"), file.parent()) {
                (Some(asset), Some(skill)) => (skill.join("assets"), asset, true),
                _ => return StatusCode::NOT_FOUND.into_response(),
            }
        }
    };
    let full = match file_inside(&folder, rel) {
        Ok(full) => full,
        Err(status) => return status.into_response(),
    };
    let mime = view_file_type(&full);
    if media_only && !["image/", "video/", "font/"].iter().any(|kind| mime.starts_with(kind)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ranged::file_response(&full, view_file_headers(mime, req_headers), req_headers).await
}

/// `rel` inside `folder`, as a real path, or the status to answer with.
fn file_inside(folder: &std::path::Path, rel: &str) -> Result<std::path::PathBuf, StatusCode> {
    // Path-traversal guard: reject any segment that isn't a plain name.
    if rel
        .split('/')
        .any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.contains('\\'))
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Second pass, and the one that holds: resolve the real path and require
    // it to still be inside the view's folder. The segment check cannot see a
    // symlink whose target escapes — a package could ship
    // `face/env -> /var/lib/virtues/virtues.env`, and this route is public on
    // the LAN. Same guard as `api/skill_source.rs`.
    let candidate = folder.join(rel);
    let (Ok(full), Ok(real_dir)) = (candidate.canonicalize(), folder.canonicalize()) else {
        return Err(StatusCode::NOT_FOUND);
    };
    if !full.starts_with(&real_dir) || !full.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(full)
}

/// A view file's content type, by its extension.
fn view_file_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("woff2") => "font/woff2",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    }
}

/// The headers a view's file is served with: its type, CORS, and the view's
/// CSP ([`view_csp`]), on every file.
fn view_file_headers(mime: &str, req_headers: &HeaderMap) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    cors_headers(&mut headers);
    if let Ok(v) = HeaderValue::from_str(&view_csp(req_headers)) {
        headers.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    headers
}

fn static_lib(body: &'static str, mime: &'static str) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    cors_headers(&mut headers);
    (headers, body).into_response()
}

// ============================================================================
// The query bridge
// ============================================================================

#[derive(Deserialize)]
pub struct ViewQueryBody {
    pub sql: String,
}

#[derive(Deserialize)]
pub struct ViewQueryParams {
    pub vt: Option<String>,
}

/// `POST /api/view/query?vt=<token>` — the one data door for views.
///
/// Executes the SQL as `virtues_view_reader` (default-deny grants) inside a
/// READ ONLY, rolled-back transaction with a statement timeout, the session
/// timezone set to home_timezone, and a hard row cap. The result is
/// aggregated to JSON in SQL (`json_agg(row_to_json(...))`) so no generic
/// row decoding is needed.
pub async fn view_query_handler(
    State(state): State<AppState>,
    Query(params): Query<ViewQueryParams>,
    headers: HeaderMap,
    Json(body): Json<ViewQueryBody>,
) -> Response {
    // Token from ?vt= or Authorization: Bearer.
    let token = params.vt.or_else(|| {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|s| s.to_string())
    });
    let Some(skill_id) = token.as_deref().and_then(validate_token) else {
        return with_cors((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "invalid or expired view token" })),
        ));
    };

    let pool = state.db.pool();
    let schema = crate::scheduler::skills::skill_schema_name(&skill_id);
    match run_view_query(pool, &body.sql, schema.as_deref()).await {
        Ok(rows) => {
            note_query(&skill_id, &body.sql);
            with_cors((StatusCode::OK, Json(rows)))
        }
        Err(e) => {
            tracing::debug!(skill_id = %skill_id, error = %e, "view query failed");
            with_cors((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            ))
        }
    }
}

/// CORS preflight for the query endpoint (opaque-origin fetch sends one).
pub async fn view_query_preflight() -> Response {
    let mut headers = HeaderMap::new();
    cors_headers(&mut headers);
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("POST, OPTIONS"),
    );
    (headers, StatusCode::NO_CONTENT).into_response()
}

fn with_cors(resp: impl IntoResponse) -> Response {
    let mut r = resp.into_response();
    cors_headers(r.headers_mut());
    r
}

/// How many distinct queries per skill [`seen_queries`] remembers.
const QUERIES_KEPT: usize = 32;

fn seen_store() -> &'static Mutex<HashMap<String, Vec<String>>> {
    static S: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn note_query(skill_id: &str, sql: &str) {
    let mut store = seen_store().lock().expect("view query store poisoned");
    let seen = store.entry(skill_id.to_string()).or_default();
    seen.retain(|q| q != sql);
    seen.push(sql.to_string());
    if seen.len() > QUERIES_KEPT {
        seen.remove(0);
    }
}

/// The queries this skill's view ran successfully since the server started,
/// oldest first. Sharing a view that reads data publishes exactly these
/// (`api::publications`): what the owner last saw is what the page shows.
pub(crate) fn seen_queries(skill_id: &str) -> Vec<String> {
    seen_store().lock().expect("view query store poisoned").get(skill_id).cloned().unwrap_or_default()
}

/// A read-only transaction on the reader login, with a statement timeout and
/// the owner's timezone, and the zone it was set to. View SQL and a skill's
/// `gate` both run in one.
/// A read-only transaction on the reader login, on the owner's clock.
/// `schema` is the skill the SQL belongs to: its schema goes first on the
/// search path, so the skill's own tables need no schema in its SQL.
pub(crate) async fn reader_transaction(
    pool: &sqlx::PgPool,
    timeout: &str,
    schema: Option<&str>,
) -> std::result::Result<(sqlx::Transaction<'static, sqlx::Postgres>, String), String> {
    // The zone comes from the profile, an app_* table the reader cannot see,
    // so it is read on the main pool before the reader's transaction.
    let zone = crate::timezone::resolve_timezone(pool, None)
        .await
        .map_err(|e| e.to_string())?;
    let mut tx = crate::database::restricted::begin(pool, crate::database::restricted::Login::Reader)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query(&format!("SET LOCAL statement_timeout = '{timeout}'"))
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    crate::timezone::apply_timezone(&mut tx, &zone)
        .await
        .map_err(|e| e.to_string())?;
    set_skill_search_path(&mut tx, schema, true).await?;
    Ok((tx, zone))
}

/// Put a skill's own schema on a transaction's search path, with `public`
/// after it when `public` is true. The name comes from
/// `scheduler::skills::skill_schema_name`, which only makes `skill_`
/// and lowercase letters, digits and underscores; anything else is refused
/// rather than written into SQL.
pub(crate) async fn set_skill_search_path(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    schema: Option<&str>,
    public: bool,
) -> std::result::Result<(), String> {
    let Some(schema) = schema else { return Ok(()) };
    let safe = schema.starts_with(crate::scheduler::skills::SKILL_SCHEMA_PREFIX)
        && schema.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !safe {
        return Err(format!("`{schema}` is not a skill's schema"));
    }
    let path = if public { format!("{schema}, public") } else { schema.to_string() };
    sqlx::query(&format!("SET LOCAL search_path = {path}"))
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Run a view's SQL. `schema` is its skill's, whose tables the SQL may name
/// without one.
pub(crate) async fn run_view_query(pool: &sqlx::PgPool, sql: &str, schema: Option<&str>) -> std::result::Result<serde_json::Value, String> {
    if sql.len() > 20_000 {
        return Err("query too long".into());
    }
    let (mut tx, _) = reader_transaction(pool, "5s", schema).await?;

    let wrapped = format!(
        "SELECT COALESCE(json_agg(row_to_json(q)), '[]'::json) FROM \
         (SELECT * FROM ({sql}) qq LIMIT {MAX_ROWS}) q"
    );
    let value: serde_json::Value = sqlx::query_scalar(&wrapped)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.rollback().await.ok();
    Ok(value)
}

/// Idempotent grants for the two skill DB roles. Called at server boot and
/// after each skill setup's schema apply.
///
/// - `virtues_view_reader`: SELECT on `data_*` / `wiki_*` tables, every
///   `skill_*` schema (the views' read-only bridge), pages, tasks and
///   projects; on the columns of
///   `app_skill_runs` that say when each skill ran, which a skill's
///   `gate` reads to wait between runs; and on the columns of
///   `app_chats` and `app_chat_messages` that say who wrote what, in which
///   chat and project and when.
/// - `virtues_skill_writer`: DML strictly inside `skill_*` schemas (the
///   `sql_write` tool) — the write scope is PG grants, not SQL parsing.
pub async fn ensure_skill_db_grants(pool: &sqlx::PgPool) -> crate::error::Result<()> {
    // Role MEMBERSHIP must hold for the *connected* login role, or SET LOCAL
    // ROLE fails ("permission denied to set role") and every view query and
    // skill write breaks. The installer grants membership to `virtues`, which
    // on a cloud or externally managed database may not be the app's pool
    // role. Re-establish it here, at boot, as the pool role itself.
    sqlx::query("GRANT virtues_view_reader, virtues_skill_writer TO current_user")
    .execute(pool)
    .await
    .map_err(|e| crate::error::Error::Database(format!("skill role membership grant failed: {e}")))?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::error::Error::Database(format!("skill db grants failed: {e}")))?;

    sqlx::query(
        r#"
        DO $$
        DECLARE t record;
        BEGIN
            -- pg_class, not pg_tables: `wiki_day_prose` is a VIEW, and so is
            -- anything else the record grows as one. list_tables deliberately
            -- shows the model every view, and wiki_days' join hint sends it
            -- straight at that one, so a table-only grant made the box answer
            -- `permission denied` to every question about a day. relkind
            -- covers ordinary tables, views, materialized views, foreign
            -- tables and partitions.
            --
            -- app_pages is named explicitly because it is neither data_ nor
            -- wiki_ and the wiki_articles join hint points at it: an article's
            -- prose lives there, so without it the hint the model is given
            -- cannot be followed either. app_tasks and app_task_links are
            -- named for the same reason: the task tools send the model to
            -- sql_query to read the list, and this is the role it reads as.
            -- app_projects and app_project_items are the owner's projects and
            -- what is filed in each, which the SQL catalog describes.
            FOR t IN
                SELECT n.nspname AS schemaname, c.relname AS tablename
                FROM pg_class c
                JOIN pg_namespace n ON n.oid = c.relnamespace
                WHERE c.relkind IN ('r', 'v', 'm', 'f', 'p')
                  AND ((n.nspname = 'public'
                        AND (c.relname LIKE 'data\_%'
                             OR c.relname LIKE 'wiki\_%'
                             OR c.relname IN ('app_pages', 'app_tasks', 'app_task_links',
                                             'app_projects', 'app_project_items')))
                       OR n.nspname LIKE 'skill\_%')
            LOOP
                EXECUTE format('GRANT SELECT ON %I.%I TO virtues_view_reader',
                               t.schemaname, t.tablename);
            END LOOP;
            FOR t IN
                SELECT schemaname, tablename FROM pg_tables
                WHERE schemaname LIKE 'skill\_%'
            LOOP
                EXECUTE format(
                    'GRANT SELECT, INSERT, UPDATE, DELETE ON %I.%I TO virtues_skill_writer',
                    t.schemaname, t.tablename);
            END LOOP;
            FOR t IN
                SELECT nspname AS schemaname, NULL::text AS tablename
                FROM pg_namespace WHERE nspname LIKE 'skill\_%'
            LOOP
                EXECUTE format('GRANT USAGE ON SCHEMA %I TO virtues_view_reader',
                               t.schemaname);
                EXECUTE format('GRANT USAGE ON SCHEMA %I TO virtues_skill_writer',
                               t.schemaname);
                EXECUTE format(
                    'GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA %I TO virtues_skill_writer',
                    t.schemaname);
            END LOOP;
        END $$
        "#,
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::error::Error::Database(format!("skill db grants failed: {e}")))?;

    // A run's `gate` runs as the reader, and the cooldown that
    // skills/AGENTS.md recommends asks when this skill last succeeded. Only
    // those columns: a run's error and summary text stay the server's.
    sqlx::query(
        "GRANT SELECT (id, skill_id, status, trigger, started_at, completed_at) \
         ON public.app_skill_runs TO virtues_view_reader",
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::error::Error::Database(format!("grant on app_skill_runs failed: {e}")))?;
    // No gate reads the owner's profile, so the reader holds no column of it.
    // The revoke takes back the one column a server granted while a gate read it.
    sqlx::query("REVOKE SELECT (is_suggesting) ON public.app_assistant_profile FROM virtues_view_reader")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::error::Error::Database(format!("revoke on app_assistant_profile failed: {e}")))?;
    // Chats with Virtues, readable as chats with other AI apps already are in
    // `data_content_conversation`, so a skill can read a day of both
    // (`clarity-review`). Only who wrote what, in which chat and project and
    // when: tool calls, their results and reasoning stay the server's.
    for grant in [
        "GRANT SELECT (id, title, project_id, created_at, updated_at, deleted_at) ON public.app_chats TO virtues_view_reader",
        "GRANT SELECT (id, chat_id, role, content, subject, sequence_num, created_at) \
         ON public.app_chat_messages TO virtues_view_reader",
    ] {
        sqlx::query(grant)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::error::Error::Database(format!("grant on chats failed: {e}")))?;
    }
    tx.commit()
        .await
        .map_err(|e| crate::error::Error::Database(format!("skill db grants failed: {e}")))?;
    Ok(())
}

// ============================================================================
// Injected runtime
// ============================================================================

const VIRTUES_JS: &str = r#"// virtues.js: a view's bridge to the server (read-only).
(function () {
  const params = new URL(location.href).searchParams;
  const token = params.get('vt') || '';
  const theme = params.get('theme') || 'light';
  document.documentElement.dataset.theme = theme;
  // Where this view is showing: '' in the app's pane, 'panel' on the box's
  // 585x329 non-interactive screen, 'background' behind a new chat. Exposed
  // so a view MAY adapt; nothing requires it to.
  const surface = params.get('surface') || '';
  if (surface) document.documentElement.dataset.surface = surface;

  async function query(sql) {
    const res = await fetch(`/api/view/query?vt=${encodeURIComponent(token)}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ sql }),
    });
    const body = await res.json();
    if (!res.ok) throw new Error(body.error || `query failed (${res.status})`);
    return body;
  }

  // Ask the app around the frame to open one of its own routes ('/page/…',
  // '/tasks', '/' for a new chat). The view cannot navigate the app itself:
  // its origin is opaque. SkillViewFrame decides whether to honor the request;
  // loaded top-level or on the panel there is no app, and nothing happens.
  function open(route) {
    if (window.parent !== window) {
      window.parent.postMessage({ type: 'virtues:open', route: String(route) }, '*');
    }
  }

  // Requests the app answers: whether it opened the page or copied the
  // text. Resolves false with no app around the frame, or with an app too
  // old to know the request, so a view can offer another way.
  let asked = 0;
  const waiting = new Map();
  window.addEventListener('message', (e) => {
    const d = e.data;
    if (e.source !== window.parent || !d || d.type !== 'virtues:answer') return;
    const done = waiting.get(d.id);
    if (done) { waiting.delete(d.id); done(d.ok === true); }
  });
  function ask(type, fields) {
    if (window.parent === window) return Promise.resolve(false);
    const id = ++asked;
    return new Promise((resolve) => {
      waiting.set(id, resolve);
      window.parent.postMessage(Object.assign({ type, id }, fields), '*');
      setTimeout(() => { if (waiting.delete(id)) resolve(false); }, 2000);
    });
  }

  // Open a website beside the view: one the skill lists under `links`, and
  // only while you are using the view.
  function browse(url) { return ask('virtues:browse', { url: String(url) }); }
  // Copy text to your clipboard, which the frame cannot reach itself.
  function copy(text) { return ask('virtues:copy', { text: String(text) }); }

  window.virtues = { query, open, browse, copy, theme, surface };
})();
"#;

pub(crate) const VIRTUES_CSS: &str = r#"/* virtues.css: theme variables and a minimal base for a view. */
/* The app's two themes (agents/build/design.md, "Themes"): Light is
   Oxford and Dark is Asgard, with their values copied from
   apps/web/src/themes.css. --color-accent is the app's --color-primary,
   kept under the name skills already use. */
:root {
  --color-surface: #ffffff;
  --color-surface-elevated: #f3f3f3;
  --color-foreground: #1a2030;
  --color-foreground-subtle: #626779;
  --color-border: #e1e1e1;
  --color-accent: #1d4572;
  --color-primary: #1d4572;
  --color-success: #2e6b43;
  --color-error: #b42318;
  color-scheme: light;
}
:root[data-theme="dark"] {
  --color-surface: #141416;
  --color-surface-elevated: #1b1c1f;
  --color-foreground: #ededef;
  --color-foreground-subtle: #86878d;
  --color-border: #26272b;
  --color-accent: #88c0d0;
  --color-primary: #88c0d0;
  --color-success: #3fa266;
  --color-error: #e34671;
  color-scheme: dark;
}
html, body {
  margin: 0;
  padding: 0;
  background: var(--color-surface);
  color: var(--color-foreground);
  font: 14px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A view loaded top-level (a link to it in a page, a typed address)
    /// runs sandboxed as it does in its frame: an opaque origin, never the
    /// box's own, where every `/api` route would answer it as the owner.
    /// An SVG or a page among its files is sandboxed alike.
    #[test]
    fn every_view_file_is_sandboxed_wherever_it_is_loaded() {
        let mut req = HeaderMap::new();
        req.insert(header::HOST, HeaderValue::from_static("127.0.0.1:7117"));
        for mime in ["text/html; charset=utf-8", "image/svg+xml", "application/javascript; charset=utf-8"] {
            let headers = view_file_headers(mime, &req);
            let csp = headers
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            assert!(csp.starts_with("sandbox allow-scripts;"), "{mime}: {csp}");
            assert!(!csp.contains("allow-same-origin"), "{mime}: {csp}");
            assert!(csp.contains("script-src 'self' http://127.0.0.1:7117"), "{mime}: {csp}");
        }
    }

    /// The Mac and phone apps frame a view from `virtues://localhost`, a
    /// different origin from the box's, so the view names both as the only
    /// pages that may frame it. Any other site still may not.
    #[test]
    fn a_view_may_be_framed_by_the_box_and_the_app_only() {
        let mut req = HeaderMap::new();
        req.insert(header::HOST, HeaderValue::from_static("127.0.0.1:7117"));
        let csp = view_csp(&req);
        let ancestors = csp
            .split(';')
            .map(str::trim)
            .find_map(|d| d.strip_prefix("frame-ancestors "))
            .expect("a frame-ancestors directive");
        assert_eq!(ancestors, "http://127.0.0.1:7117 virtues://localhost");
    }

    /// `view.html` is the view, and a folder that has only the earlier
    /// `face/` directory is still served from it. With both, `view.html`
    /// wins.
    #[test]
    fn a_view_is_view_html_or_the_earlier_face_folder() {
        let folder = tempfile::tempdir().unwrap();
        assert!(view_in(folder.path()).is_none());

        std::fs::create_dir(folder.path().join("face")).unwrap();
        assert!(view_in(folder.path()).is_none(), "an empty face/ is not a view");
        std::fs::write(folder.path().join("face/index.html"), "<p>tides</p>").unwrap();
        let earlier = view_in(folder.path()).expect("face/index.html is a view");
        assert!(matches!(earlier, ViewFiles::Folder(_)));
        assert_eq!(earlier.index(), folder.path().join("face/index.html"));

        std::fs::write(folder.path().join("view.html"), "<p>tides</p>").unwrap();
        let current = view_in(folder.path()).expect("view.html is a view");
        assert!(matches!(current, ViewFiles::File(_)));
        assert_eq!(current.index(), folder.path().join("view.html"));
    }

    /// A browser asks for a video in byte ranges. A view's video is answered
    /// with 206 and only the bytes asked for, typed as video, with the
    /// view's sandbox kept, and its CSP lets the page play media from the
    /// server.
    #[tokio::test]
    async fn a_views_video_is_served_in_ranges_inside_its_sandbox() {
        let skill = tempfile::tempdir().unwrap();
        std::fs::write(skill.path().join("view.html"), "<video src=assets/loop.mp4></video>").unwrap();
        std::fs::create_dir(skill.path().join("assets")).unwrap();
        std::fs::write(skill.path().join("assets/loop.mp4"), b"0123456789").unwrap();
        std::fs::write(skill.path().join("assets/loop.webm"), b"0123456789").unwrap();
        let mut req = HeaderMap::new();
        req.insert(header::HOST, HeaderValue::from_static("127.0.0.1:7117"));
        req.insert(header::RANGE, HeaderValue::from_static("bytes=0-1"));
        for (rel, mime) in [("assets/loop.mp4", "video/mp4"), ("assets/loop.webm", "video/webm")] {
            let res = serve_from_view(view_in(skill.path()).unwrap(), rel, &req).await;
            assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT, "{rel}");
            let headers = res.headers();
            assert_eq!(headers[header::CONTENT_TYPE], mime);
            assert_eq!(headers[header::CONTENT_RANGE], "bytes 0-1/10");
            assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
            let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
            assert!(csp.starts_with("sandbox allow-scripts;"), "{csp}");
            assert!(csp.contains("media-src 'self' http://127.0.0.1:7117"), "{csp}");
        }
    }

    /// Beside `view.html`, a view loads only the pictures, videos and fonts
    /// in its skill's `assets/` folder: not the skill's other files, not
    /// data in `assets/`, and not a link that leads out of it.
    #[tokio::test]
    async fn beside_view_html_only_media_in_assets_is_served() {
        let skill = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let assets = skill.path().join("assets");
        std::fs::write(skill.path().join("view.html"), "<p>tides</p>").unwrap();
        std::fs::write(skill.path().join("SKILL.md"), "---\nname: tides\n---\n").unwrap();
        std::fs::create_dir(&assets).unwrap();
        std::fs::write(assets.join("still.avif"), b"avif").unwrap();
        std::fs::write(assets.join("serif.woff2"), b"woff2").unwrap();
        std::fs::write(assets.join("log.csv"), b"when,ml").unwrap();
        std::fs::write(assets.join("notes.json"), b"{}").unwrap();
        std::fs::write(outside.path().join("elsewhere.mp4"), b"elsewhere").unwrap();
        std::os::unix::fs::symlink(outside.path().join("elsewhere.mp4"), assets.join("away.mp4")).unwrap();
        std::os::unix::fs::symlink(assets.join("log.csv"), assets.join("log.mp4")).unwrap();
        let req = HeaderMap::new();
        for (rel, status) in [
            ("index.html", StatusCode::OK),
            ("assets/still.avif", StatusCode::OK),
            ("assets/serif.woff2", StatusCode::OK),
            ("assets/log.csv", StatusCode::NOT_FOUND),
            ("assets/notes.json", StatusCode::NOT_FOUND),
            ("assets/away.mp4", StatusCode::NOT_FOUND),
            ("assets/log.mp4", StatusCode::NOT_FOUND),
            ("assets/missing.mp4", StatusCode::NOT_FOUND),
            ("SKILL.md", StatusCode::NOT_FOUND),
            ("view.html", StatusCode::NOT_FOUND),
            ("assets/../SKILL.md", StatusCode::BAD_REQUEST),
        ] {
            let res = serve_from_view(view_in(skill.path()).unwrap(), rel, &req).await;
            assert_eq!(res.status(), status, "{rel}");
        }
    }

    /// The assistant reads the record as `virtues_view_reader`. Every
    /// `data_*` and `wiki_*` relation must be readable to it after the boot
    /// sweep, and after a second sweep, which is what every later boot runs.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn every_record_table_is_readable_after_the_grant_sweep(pool: sqlx::PgPool) {
        for _ in 0..2 {
            ensure_skill_db_grants(&pool).await.expect("grant sweep");
        }
        let unreadable: Vec<String> = sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'public' AND c.relkind IN ('r', 'v', 'm', 'f', 'p') \
               AND (c.relname LIKE 'data\\_%' OR c.relname LIKE 'wiki\\_%') \
               AND NOT has_table_privilege('virtues_view_reader', c.oid, 'SELECT') \
             ORDER BY 1",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert!(unreadable.is_empty(), "unreadable by the assistant: {unreadable:?}");
        let can_read = |table: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, bool>(
                    "SELECT has_table_privilege('virtues_view_reader', $1, 'SELECT')",
                )
                .bind(format!("public.{table}"))
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        assert!(can_read("data_health_cycle_log").await, "cycle data is unreadable by the assistant");
        // The task tools send the model to sql_query for the list.
        assert!(can_read("app_tasks").await, "the assistant cannot read its task list");
        let can_read_column = |table: &'static str, column: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, bool>(
                    "SELECT has_column_privilege('virtues_view_reader', $1, $2, 'SELECT')",
                )
                .bind(format!("public.{table}"))
                .bind(column)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        assert!(can_read_column("app_skill_runs", "started_at").await, "a run's SQL cannot see when the skill last ran");
        assert!(!can_read_column("app_skill_runs", "error").await, "a run's error text is readable");
        assert!(can_read_column("app_chat_messages", "content").await, "a skill cannot read a chat");
        assert!(!can_read_column("app_chat_messages", "tool_calls").await, "a chat's tool results are readable");
        assert!(!can_read_column("app_chat_messages", "reasoning").await, "a chat's reasoning is readable");
    }

    /// A view's SQL cannot return to the server's role. Under a `SET ROLE`
    /// drop, `set_config('role', session_user, true)` inside the query
    /// switched back, and the rest of the query read `app_*` tables.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn view_sql_cannot_return_to_the_server_role(pool: sqlx::PgPool) {
        ensure_skill_db_grants(&pool).await.expect("grant sweep");
        crate::database::restricted::ensure_logins(&pool).await;
        let escape = "SELECT set_config('role', session_user, true) AS r, \
                      query_to_xml('select count(*) as n from app_skills', true, false, '') AS x";
        let err = run_view_query(&pool, escape, None).await.expect_err("the escape must be refused");
        assert!(err.contains("permission denied"), "{err}");
    }

    /// A view names its own skill's tables without the schema, and still
    /// reads the record's tables, which are in `public`.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_view_names_its_own_tables_without_the_schema(pool: sqlx::PgPool) {
        sqlx::query("CREATE SCHEMA skill_water_log").execute(&pool).await.unwrap();
        sqlx::query("CREATE TABLE skill_water_log.drinks (ml integer)").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO skill_water_log.drinks VALUES (250), (500)").execute(&pool).await.unwrap();
        ensure_skill_db_grants(&pool).await.expect("grant sweep");
        crate::database::restricted::ensure_logins(&pool).await;
        let sql = "SELECT sum(ml)::int AS ml, (SELECT count(*) FROM data_calendar_event)::int AS events FROM drinks";
        let rows = run_view_query(&pool, sql, Some("skill_water_log")).await.unwrap();
        assert_eq!(rows, serde_json::json!([{ "ml": 750, "events": 0 }]));
        assert!(run_view_query(&pool, sql, None).await.is_err(), "without its schema `drinks` is unknown");
        assert!(run_view_query(&pool, sql, Some("public; drop table x")).await.is_err());
    }
}
