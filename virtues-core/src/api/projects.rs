//! Projects: something happening in the person's life that they are following.
//!
//! A project unfolds and is not settled: raising a round, getting back to the
//! gym, a birthday dinner, health. Some finish and some never do. The person
//! makes it; the server never makes one on its own. Its `state` is backlog
//! (not started), active, finished or archived (put away without finishing);
//! `archived_at` says when it ended, finished or archived, and a check keeps
//! the two in step.
//!
//! A project's `goal` is what it aims for, in the person's words, and is
//! optional. Only a project with a goal can be finished. `is_tracking` is
//! Virtues Tracking. It needs a goal and a target, turns on by itself when
//! a project first has both, and turns off when it loses either. Nothing
//! reads it yet: progress and insights are not built. One step is a task.
//!
//! A project's links are the subjects among its members: people, places,
//! organizations and objects. One of them is its main link, the subject it is
//! mainly about: the one the person chose (`main_subject_url`), or else the
//! first subject linked. A project with no links is mainly about the person,
//! and reads back no main link.
//!
//! A project gathers chats, pages, files and subjects as URL-native members
//! (`app_project_items`) and carries an icon, a color and a brief
//! (`instructions`), the sentence that says what belongs in it.
//!
//! Its status (`current_status`, with `current_status_at`) is one to three
//! sentences on where it stands. `current_status_by` says who wrote it, the
//! owner or the server, and `current_status_refs` what it cites. A status the
//! owner wrote is never rewritten by the server.
//!
//! A project can aim for a day, a week, a month or a season: `target_on` is the
//! first day of that span and `target_span` says which ([`target_start`]).
//! It is a date the owner set, shown as written and never as late.
//!
//! `answers_from` is how far a chat in the project reaches: 0 is only the
//! project's items, 1 is everything with no boost, 0.5 (the default) is
//! everything with the project's items ranked first.
//!
//! A chat lives in at most one project (`app_chats.project_id`). Entering a project
//! weights its members in retrieval; the chat is folded into the project's
//! corpus. Membership is manual for now. A project cannot be a member of a
//! project.
//!
//! `project_id` here is one of these projects. A message or email conversation
//! is `conversation_id` on `data_communication_message` and
//! `data_communication_email`.
//!
//! Ids keep the `nb_` prefix (`ids::PROJECT_PREFIX`) from when projects were
//! notebooks; a project's ref URL is `/project/{id}` (`refs::split_ref`).

use crate::error::{Error, Result};
use crate::ids::{generate_id, PROJECT_PREFIX};
use crate::types::Timestamp;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::PgPool;

/// Distinguishes a missing field from an explicit `null` for `Option<Option<T>>`:
/// missing → `None` (leave alone), `null` → `Some(None)` (clear), value → set.
/// Without this, serde folds an explicit `null` into `None`, so a field can be
/// set but never cleared — which is why "Remove icon" silently did nothing.
fn deserialize_double_option<'de, D, T>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(deserializer)?))
}

// ============================================================================
// Types
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    /// A cover picture's url, as a page has. None is no cover.
    #[serde(default)]
    pub cover_url: Option<String>,
    /// The brief: standing directions the assistant follows in every chat in
    /// this project. Written by the owner, never by the model.
    pub instructions: Option<String>,
    /// What the project aims for: the first day of a day, week, month or
    /// season ([`target_start`]). None is no target.
    #[serde(default)]
    pub target_on: Option<NaiveDate>,
    /// One of [`TARGET_SPANS`], set whenever `target_on` is.
    #[serde(default)]
    pub target_span: Option<String>,
    /// The main link: the subject the project is mainly about, as its ref
    /// url. It is the one the person chose, or else the first subject linked.
    /// None is a project with no links, which is mainly about the person.
    #[serde(default)]
    pub main_subject_url: Option<String>,
    pub sort_order: i32,
    /// When the project ended: kept, out of the working view. Distinct from
    /// `deleted_at` (the trash): an ended project is one the owner closed, a
    /// trashed one is one they removed. Ended projects leave the Home panel,
    /// the projects list and the "Add to project" submenu; their chats and
    /// pages stay filed in them, and the project reopens from the projects
    /// page.
    pub archived_at: Option<Timestamp>,
    /// `active`, `finished` or `archived`. The last two are set with
    /// `archived_at`.
    pub state: String,
    /// Worked out from `state` for apps older than API version 6, which read
    /// `outcome` and `is_backlog`. `outcome` says `dropped` for an archived
    /// project, the word those apps know. The API only grows (`crate::api_version`).
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub is_backlog: bool,
    /// Where it stands, in one to three sentences, and when that was last
    /// written.
    #[serde(default)]
    pub current_status: Option<String>,
    #[serde(default)]
    pub current_status_at: Option<Timestamp>,
    /// Who wrote the status: `you` or `server`.
    #[serde(default)]
    pub current_status_by: Option<String>,
    /// The refs the status cites (`/page/…`, `/chat/…`), in order.
    #[serde(default)]
    pub current_status_refs: serde_json::Value,
    /// How far a chat in this project reaches, 0 to 1 (see the module doc).
    #[serde(default)]
    pub answers_from: f32,
    /// What the project aims for, in the person's words. None is a project
    /// that keeps things together and never finishes.
    #[serde(default)]
    pub goal: Option<String>,
    /// Virtues Tracking. It is on only for a project with a goal and a
    /// target, and nothing reads it yet.
    #[serde(default)]
    pub is_tracking: bool,
    /// Nothing writes this.
    /// TODO(2026-12-02): drop `last_looked_at` in the next projects migration.
    #[serde(default)]
    pub last_looked_at: Option<Timestamp>,
    /// Adding is automatic: your server also files what it is sure belongs.
    /// False is manual, where only what the owner adds is filed.
    #[serde(default)]
    pub is_adding_automatic: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// List-view summary — adds member and chat counts.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    pub instructions: Option<String>,
    pub sort_order: i32,
    /// Members other than chats. Chats are counted in `chat_count` from the
    /// chat's own `project_id`, so counting their `/chat/` rows here as well
    /// made every filed chat show up twice on a project card.
    pub item_count: i64,
    pub chat_count: i64,
    pub archived_at: Option<Timestamp>,
    pub state: String,
    /// Worked out from `state` for apps older than API version 6.
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub is_backlog: bool,
    /// The main link, as [`Project::main_subject_url`] reads it.
    #[serde(default)]
    pub main_subject_url: Option<String>,
    /// Every subject linked, in the order added. A subject's page lists the
    /// projects that link it.
    #[serde(default)]
    pub link_urls: Vec<String>,
    #[serde(default)]
    pub current_status: Option<String>,
    #[serde(default)]
    pub current_status_at: Option<Timestamp>,
    #[serde(default)]
    pub current_status_by: Option<String>,
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default)]
    pub is_tracking: bool,
    #[serde(default)]
    pub is_adding_automatic: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A single URL-native member of a Project.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ProjectItem {
    pub url: String,
    pub sort_order: i32,
    /// `library` (grounds chat) | `manuscript` (yours to write; excluded from
    /// retrieval so a draft is never cited back at you) | `pin` (nav-only).
    pub role: String,
    pub added_at: Timestamp,
    /// `user` (you filed it), `magnet`, or `model` (the Lite slot filed a
    /// conversation into a project set to Adding: Automatic).
    pub added_by: String,
    /// Why the model filed it, one line, shown beside it. None for yours.
    pub reason: Option<String>,
    /// What the member is called and what it is, resolved in one batch by
    /// `get_project` (the same resolver the chat prompt uses). The page used
    /// to ask for each member's name itself, one request per member.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Drive files only: the extraction status, for the page's status column.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Records only: when it happened (`started_at` or `occurred_at`), so the
    /// project's line puts it on its own day, not the day it was added.
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurred_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectDetail {
    #[serde(flatten)]
    pub project: Project,
    pub items: Vec<ProjectItem>,
    /// Every live chat filed here, newest conversation first. The page used to
    /// list chats from the session list, which holds only the most recent
    /// chats across the whole box, so a project's older chats were counted on
    /// its card and missing from its page.
    pub chats: Vec<ProjectChat>,
    /// Its open tasks: the ones whose home it is.
    #[serde(default, skip_deserializing)]
    pub tasks: Vec<crate::api::tasks::Task>,
    /// Open tasks homed elsewhere that are also about this project.
    #[serde(default, skip_deserializing)]
    pub tasks_also_about: Vec<crate::api::tasks::Task>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ProjectChat {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub message_count: i64,
    pub last_message_at: Timestamp,
    /// When the chat began: its place on the project's Timeline.
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectListResponse {
    #[serde(rename = "threads")]
    pub projects: Vec<ProjectSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
    pub icon: Option<String>,
    pub accent_color: Option<String>,
    /// A subject to link it to from the start, as its ref url: the page it
    /// was made from, or the subject its name matched.
    #[serde(default)]
    pub main_subject_url: Option<String>,
    /// What it aims for. Blank is no goal.
    #[serde(default)]
    pub goal: Option<String>,
}

/// How a project ended. An app from before API version 7 sends `dropped` for
/// archived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Finished,
    #[serde(alias = "dropped")]
    Archived,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Finished => "finished",
            Outcome::Archived => "archived",
        }
    }
}

/// The four values of `app_projects.state`.
pub const STATES: [&str; 4] = ["backlog", "active", "finished", "archived"];

/// What a request to finish a project without a goal is told.
const NO_GOAL_TO_FINISH: &str = "This project has no goal, so it can be archived. Add a goal to finish it.";

/// The four values of `app_projects.target_span`.
pub const TARGET_SPANS: [&str; 4] = ["day", "week", "month", "season"];

/// The first day of the span that holds `day`: the day itself, its week's
/// Monday, the first of its month, or the first of its season. Seasons start
/// on the first of March, June, September and December, so January and
/// February belong to the season that began the December before. Which name
/// a season has depends on the hemisphere, so the app names it and the server
/// stores only where it starts.
pub fn target_start(day: NaiveDate, span: &str) -> NaiveDate {
    let first_of = |year: i32, month: u32| NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(day);
    match span {
        "week" => day - chrono::Duration::days(i64::from(day.weekday().num_days_from_monday())),
        "month" => first_of(day.year(), day.month()),
        "season" => match day.month() {
            1 | 2 => first_of(day.year() - 1, 12),
            m => first_of(day.year(), m - m % 3),
        },
        _ => day,
    }
}

/// A target in the words a model reads: "April 18, 2027", "the week of April
/// 12, 2027", "April 2027", "March to May 2027". A season is given by its
/// months, since its name depends on the hemisphere. `on` is the span's first
/// day, as stored.
pub fn target_words(on: NaiveDate, span: &str) -> String {
    match span {
        "week" => format!("the week of {}", on.format("%B %-d, %Y")),
        "month" => on.format("%B %Y").to_string(),
        "season" => {
            let last = on.checked_add_months(chrono::Months::new(2)).unwrap_or(on);
            if last.year() == on.year() {
                format!("{} to {}", on.format("%B"), last.format("%B %Y"))
            } else {
                format!("{} to {}", on.format("%B %Y"), last.format("%B %Y"))
            }
        }
        _ => on.format("%B %-d, %Y").to_string(),
    }
}

/// Update a Project. `Option<Option<T>>` fields are tri-state: absent = leave,
/// `Some(None)` = clear, `Some(Some(v))` = set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateProjectRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub icon: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub accent_color: Option<Option<String>>,
    /// The cover picture. `null` removes it.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub cover_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub instructions: Option<Option<String>>,
    /// A day inside the span the project aims for; it is stored as the span's
    /// first day. `null` removes the target. Sent without `target_span` it
    /// keeps the span the project has, or is a day.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub target_on: Option<Option<NaiveDate>>,
    /// One of [`TARGET_SPANS`]. Sent alone it widens or narrows the target
    /// the project already has, and does nothing to a project without one.
    pub target_span: Option<String>,
    /// The main link the person chooses (`/person/<id>`, `/place/`, `/org/`,
    /// `/object/`). It is linked to the project if it was not. `null` drops
    /// the choice, and the first subject linked is the main link again.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub main_subject_url: Option<Option<String>>,
    pub sort_order: Option<i32>,
    /// Where it stands, as the owner writes it. `null` or blank clears it.
    /// Writing it here marks it as the owner's and clears its refs.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub current_status: Option<Option<String>>,
    /// One of [`STATES`]. Moving to finished or archived stamps `archived_at`
    /// (kept if it was already ended); moving back to active or backlog
    /// clears it. Finished needs a goal.
    pub state: Option<String>,
    pub is_adding_automatic: Option<bool>,
    pub answers_from: Option<f32>,
    /// What it aims for. `null` or blank removes the goal, which also turns
    /// tracking off.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub goal: Option<Option<String>>,
    /// Virtues Tracking. Left out, the server sets it: on when the project
    /// first has a goal and a target, off when it loses either. True is
    /// refused for a project without both.
    pub is_tracking: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddProjectItemRequest {
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderProjectItemsRequest {
    pub urls: Vec<String>,
}

/// The owner's order of projects, most significant first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReorderProjectsRequest {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetProjectItemRoleRequest {
    pub url: String,
    /// `library` | `manuscript` | `pin`.
    pub role: String,
}

/// One entity referenced across a project's members.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectGraphNode {
    /// Ref URL for the entity, e.g. `/person/pe_abc` — also the node's identity.
    pub url: String,
    pub entity_type: String,
    pub name: String,
    /// Member urls that reference this entity. Drives click-to-filter.
    pub item_urls: Vec<String>,
}

/// Two entities that appear together in at least one member.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectGraphEdge {
    pub source: String,
    pub target: String,
    pub weight: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectGraph {
    pub nodes: Vec<ProjectGraphNode>,
    pub edges: Vec<ProjectGraphEdge>,
}

// ============================================================================
// Project CRUD
// ============================================================================

/// A project row as [`Project`] reads it, from `app_projects` unaliased. The
/// main link is worked out here, so every reader gets the same one: the
/// person's choice, or else the first subject linked.
const PROJECT_COLUMNS: &str = "id, name, icon, accent_color, cover_url, instructions, \
     target_on, target_span, \
     COALESCE(main_subject_url, (SELECT i.url FROM app_project_items i \
         WHERE i.project_id = app_projects.id AND i.url ~ '^/(person|place|org|object)/' \
         ORDER BY i.added_at, i.id LIMIT 1)) AS main_subject_url, \
     sort_order, archived_at, state, \
     CASE state WHEN 'finished' THEN 'finished' WHEN 'archived' THEN 'dropped' END AS outcome, \
     (state = 'backlog') AS is_backlog, \
     current_status, current_status_at, current_status_by, current_status_refs, \
     answers_from, goal, is_tracking, last_looked_at, is_adding_automatic, \
     created_at, updated_at";

/// List Projects, most-recently-active first, with member and chat counts.
/// Open ones only unless `include_archived` — the projects page asks for both
/// and folds the ended ones; every other reader (Home panel, ⌘K, the
/// "Add to project" submenu) wants the working set.
///
/// A trashed member keeps its membership row so a restore is whole (see
/// `api::trash`), which is why the counts and `get_project`'s member list
/// filter members through their own table's `deleted_at` rather than trusting
/// the row's existence.
///
/// `member` narrows the list to the projects that hold that url — a page
/// asking which projects it is in. A page can be in several, unlike a chat.
pub async fn list_projects(
    pool: &PgPool,
    include_archived: bool,
    member: Option<&str>,
) -> Result<ProjectListResponse> {
    let projects = sqlx::query_as::<_, ProjectSummary>(
        r#"
        SELECT
            s.id, s.name, s.icon, s.accent_color,
            s.instructions, s.sort_order, s.archived_at, s.state,
            CASE s.state WHEN 'finished' THEN 'finished' WHEN 'archived' THEN 'dropped' END AS outcome,
            (s.state = 'backlog') AS is_backlog, s.goal, s.is_tracking,
            COALESCE(s.main_subject_url, (SELECT i.url FROM app_project_items i
                WHERE i.project_id = s.id AND i.url ~ '^/(person|place|org|object)/'
                ORDER BY i.added_at, i.id LIMIT 1)) AS main_subject_url,
            COALESCE((SELECT array_agg(i.url ORDER BY i.added_at, i.id) FROM app_project_items i
                WHERE i.project_id = s.id AND i.url ~ '^/(person|place|org|object)/'), '{}') AS link_urls,
            COALESCE((SELECT COUNT(*) FROM app_project_items
                      WHERE project_id = s.id
              AND url NOT LIKE '/chat/%'
              AND NOT EXISTS (SELECT 1 FROM app_pages p WHERE url = '/page/' || p.id AND p.deleted_at IS NOT NULL)), 0) AS item_count,
            COALESCE((SELECT COUNT(*) FROM app_chats
                      WHERE project_id = s.id AND deleted_at IS NULL), 0) AS chat_count,
            s.current_status, s.current_status_at, s.current_status_by,
            s.is_adding_automatic, s.created_at, s.updated_at
        FROM app_projects s
        WHERE s.deleted_at IS NULL AND ($1 OR s.archived_at IS NULL)
          AND ($2::text IS NULL OR EXISTS (
              SELECT 1 FROM app_project_items i WHERE i.project_id = s.id AND i.url = $2
          ))
        ORDER BY s.sort_order ASC, s.updated_at DESC
        "#,
    )
    .bind(include_archived)
    .bind(member)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list projects: {}", e)))?;

    Ok(ProjectListResponse { projects })
}

/// Get a single Project with its ordered members.
pub async fn get_project(pool: &PgPool, id: &str) -> Result<ProjectDetail> {
    let project = sqlx::query_as::<_, Project>(&format!(
        "SELECT {PROJECT_COLUMNS} FROM app_projects WHERE id = $1 AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get project: {}", e)))?
    .ok_or_else(|| Error::NotFound(format!("Project not found: {}", id)))?;

    let mut items = sqlx::query_as::<_, ProjectItem>(
        r#"
        SELECT url, sort_order, role, added_at, added_by, reason
        FROM app_project_items
        WHERE project_id = $1
              AND NOT EXISTS (SELECT 1 FROM app_pages p WHERE url = '/page/' || p.id AND p.deleted_at IS NOT NULL)
              AND NOT EXISTS (SELECT 1 FROM app_chats c WHERE url = '/chat/' || c.id AND c.deleted_at IS NOT NULL)
        ORDER BY sort_order ASC, added_at ASC
        "#,
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get project items: {}", e)))?;

    name_items(pool, &mut items).await?;

    let chats = sqlx::query_as::<_, ProjectChat>(
        r#"
        SELECT id, title, icon, message_count::bigint AS message_count,
               COALESCE(
                   (SELECT MAX(m.created_at) FROM app_chat_messages m WHERE m.chat_id = c.id),
                   c.created_at
               ) AS last_message_at,
               c.created_at
        FROM app_chats c
        WHERE project_id = $1 AND deleted_at IS NULL
        ORDER BY last_message_at DESC
        "#,
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get project chats: {}", e)))?;

    let (tasks, tasks_also_about) =
        crate::api::tasks::open_tasks_about(pool, crate::api::tasks::Subject::Project, id).await?;

    Ok(ProjectDetail { project, items, chats, tasks, tasks_also_about })
}

/// Create a new Project.
pub async fn create_project(pool: &PgPool, req: CreateProjectRequest) -> Result<Project> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(Error::InvalidInput("Project name cannot be empty".into()));
    }

    let link = req.main_subject_url.as_deref().map(str::trim).filter(|u| !u.is_empty());
    if let Some(url) = link {
        if !subject_exists(pool, url).await? {
            return Err(Error::NotFound(format!("No person, place, organization or object at {url}")));
        }
    }

    let timestamp = chrono::Utc::now().to_rfc3339();
    let id = generate_id(PROJECT_PREFIX, &[name, &timestamp]);

    let project = sqlx::query_as::<_, Project>(&format!(
        "INSERT INTO app_projects (id, name, icon, accent_color, goal) \
         VALUES ($1, $2, $3, $4, $5) \
         RETURNING {PROJECT_COLUMNS}"
    ))
    .bind(&id)
    .bind(name)
    .bind(&req.icon)
    .bind(&req.accent_color)
    .bind(req.goal.as_deref().map(str::trim).filter(|g| !g.is_empty()))
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to create project: {}", e)))?;

    // The one subject linked is the main link by the rule, so nothing is
    // stored as the person's choice.
    let Some(url) = link else { return Ok(project) };
    add_project_item(pool, &project.id, AddProjectItemRequest { url: url.to_string() }).await?;
    Ok(get_project(pool, &project.id).await?.project)
}

/// Update a Project. Only provided fields change.
pub async fn update_project(pool: &PgPool, id: &str, req: UpdateProjectRequest) -> Result<Project> {
    let existing = sqlx::query_as::<_, Project>(&format!(
        "SELECT {PROJECT_COLUMNS} FROM app_projects WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to get project: {}", e)))?
    .ok_or_else(|| Error::NotFound(format!("Project not found: {}", id)))?;

    let name = req.name.as_deref().unwrap_or(&existing.name).trim().to_string();
    if name.is_empty() {
        return Err(Error::InvalidInput("Project name cannot be empty".into()));
    }

    let icon = match req.icon {
        Some(val) => val,
        None => existing.icon,
    };
    let accent_color = match req.accent_color {
        Some(val) => val,
        None => existing.accent_color,
    };
    let cover_url = match req.cover_url {
        Some(val) => val.filter(|u| !u.trim().is_empty()),
        None => existing.cover_url,
    };
    let sort_order = req.sort_order.unwrap_or(existing.sort_order);
    let instructions = match req.instructions {
        Some(val) => val,
        None => existing.instructions,
    };
    let state = req.state.unwrap_or_else(|| existing.state.clone());
    if !STATES.contains(&state.as_str()) {
        return Err(Error::InvalidInput(format!("A project's state is one of {}", STATES.join(", "))));
    }
    let goal = match req.goal {
        Some(val) => val.map(|g| g.trim().to_string()).filter(|g| !g.is_empty()),
        None => existing.goal.clone(),
    };
    // Refused when a project becomes finished without a goal, and when a
    // finished project's goal is taken away.
    if state == "finished" && goal.is_none() && (existing.state != "finished" || existing.goal.is_some()) {
        return Err(Error::InvalidInput(NO_GOAL_TO_FINISH.into()));
    }
    let answers_from = req.answers_from.unwrap_or(existing.answers_from);
    if !(0.0..=1.0).contains(&answers_from) {
        return Err(Error::InvalidInput("answers_from runs from 0 to 1".into()));
    }
    let status = match req.current_status {
        Some(value) => Some(value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())),
        None => None,
    };
    if let Some(span) = req.target_span.as_deref().filter(|s| !TARGET_SPANS.contains(s)) {
        return Err(Error::InvalidInput(format!(
            "A target is one of {}, not {span}",
            TARGET_SPANS.join(", ")
        )));
    }
    // `Some` is a choice to store (or `Some(None)` to drop the choice); `None`
    // leaves the stored choice alone. `existing.main_subject_url` is the main
    // link as worked out, so it is never written back.
    let main_choice = match req.main_subject_url {
        Some(Some(url)) => {
            let url = url.trim().to_string();
            if !subject_exists(pool, &url).await? {
                return Err(Error::InvalidInput(
                    "A project's main link is a person, place, organization or object you have".into(),
                ));
            }
            let linked: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_project_items WHERE project_id = $1 AND url = $2)")
                    .bind(id)
                    .bind(&url)
                    .fetch_one(pool)
                    .await
                    .map_err(|e| Error::Database(format!("Failed to read the project's links: {e}")))?;
            if !linked {
                add_project_item(pool, id, AddProjectItemRequest { url: url.clone() }).await?;
            }
            Some(Some(url))
        }
        other => other,
    };
    let target_day = match req.target_on {
        Some(day) => day,
        None => existing.target_on,
    };
    let target = target_day.map(|day| {
        let span = req.target_span.or(existing.target_span).unwrap_or_else(|| "day".to_string());
        (target_start(day, &span), span)
    });
    let has_end = goal.is_some() && target.is_some();
    let had_end = existing.goal.is_some() && existing.target_on.is_some();
    let is_tracking = match req.is_tracking {
        Some(true) if !has_end => {
            return Err(Error::InvalidInput(
                "Virtues Tracking needs a goal and a date. Add both, then turn it on.".into(),
            ));
        }
        Some(on) => on,
        None => has_end && (existing.is_tracking || !had_end),
    };

    let project = sqlx::query_as::<_, Project>(&format!(
        "UPDATE app_projects \
         SET name = $2, icon = $3, accent_color = $4, sort_order = $5, \
             instructions = $6, is_adding_automatic = $9, \
             state = $8, \
             archived_at = CASE WHEN $8 IN ('finished', 'archived') THEN COALESCE(archived_at, now()) \
                                ELSE NULL END, \
             answers_from = $11, is_tracking = $12, cover_url = $14, \
             target_on = $15, target_span = $16, goal = $18, \
             main_subject_url = CASE WHEN $7 THEN $17 ELSE main_subject_url END, \
             current_status = CASE WHEN $13 THEN $10 ELSE current_status END, \
             current_status_at = CASE WHEN $13 AND current_status IS DISTINCT FROM $10 THEN now() \
                                      ELSE current_status_at END, \
             current_status_by = CASE WHEN $13 AND current_status IS DISTINCT FROM $10 \
                                      THEN CASE WHEN $10 IS NULL THEN NULL ELSE 'you' END \
                                      ELSE current_status_by END, \
             current_status_refs = CASE WHEN $13 AND current_status IS DISTINCT FROM $10 \
                                        THEN '[]'::jsonb ELSE current_status_refs END \
         WHERE id = $1 \
         RETURNING {PROJECT_COLUMNS}"
    ))
    .bind(id)
    .bind(&name)
    .bind(&icon)
    .bind(&accent_color)
    .bind(sort_order)
    .bind(&instructions)
    .bind(main_choice.is_some())
    .bind(&state)
    .bind(req.is_adding_automatic.unwrap_or(existing.is_adding_automatic))
    .bind(status.clone().flatten())
    .bind(answers_from)
    .bind(is_tracking)
    .bind(status.is_some())
    .bind(&cover_url)
    .bind(target.as_ref().map(|(day, _)| *day))
    .bind(target.as_ref().map(|(_, span)| span.as_str()))
    .bind(main_choice.flatten())
    .bind(&goal)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to update project: {}", e)))?;

    Ok(project)
}

/// End a project as finished or archived: it leaves the working surfaces and
/// keeps everything. Ending an ended project again changes only how it ended
/// and keeps the day it ended, so "finished" can be corrected to "archived"
/// without reopening it.
pub async fn archive_project(pool: &PgPool, id: &str, outcome: Outcome) -> Result<()> {
    if outcome == Outcome::Finished {
        let has_goal: Option<bool> =
            sqlx::query_scalar("SELECT goal IS NOT NULL FROM app_projects WHERE id = $1 AND deleted_at IS NULL")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|e| Error::Database(format!("Failed to read project {id}: {e}")))?;
        if has_goal == Some(false) {
            return Err(Error::InvalidInput(NO_GOAL_TO_FINISH.into()));
        }
    }
    let hit: Option<String> = sqlx::query_scalar(
        "UPDATE app_projects SET archived_at = COALESCE(archived_at, now()), state = $2 \
         WHERE id = $1 AND deleted_at IS NULL RETURNING id",
    )
    .bind(id)
    .bind(outcome.as_str())
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to end project {id}: {e}")))?;
    hit.map(|_| ()).ok_or_else(|| Error::NotFound(format!("Project not found: {id}")))
}

/// Reopen an ended project.
pub async fn unarchive_project(pool: &PgPool, id: &str) -> Result<()> {
    let hit: Option<String> = sqlx::query_scalar(
        "UPDATE app_projects SET archived_at = NULL, state = 'active' \
         WHERE id = $1 AND deleted_at IS NULL RETURNING id",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to reopen project {id}: {e}")))?;
    hit.map(|_| ()).ok_or_else(|| Error::NotFound(format!("Project not found: {id}")))
}

/// Delete a Project — into the trash. Members and the chats' `project_id`
/// stay on the row so a restore brings the project back whole; the FK
/// cascade and SET NULL only fire on `trash::purge`, the hard delete the
/// trash and the sweeper reach after `TRASH_RETENTION_DAYS`.
pub async fn delete_project(pool: &PgPool, id: &str) -> Result<()> {
    crate::api::trash::trash(pool, crate::api::trash::TrashKind::Project, id).await
}

/// Touch a Project's updated_at to reflect activity.
pub async fn touch_project(pool: &PgPool, id: &str) -> Result<()> {
    sqlx::query(r#"UPDATE app_projects SET updated_at = now() WHERE id = $1"#)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to touch project: {}", e)))?;
    Ok(())
}

// ============================================================================
// Membership
// ============================================================================

/// Add a member URL to a Project. Idempotent on (project_id, url).
/// File a conversation (or one exchange of it) into a project as the Lite slot
/// read it: `added_by = 'model'`, with the model's one-line reason. Only into
/// an active project set to Adding: Automatic, and never over something
/// already there, yours or the model's. Returns whether it was filed.
pub async fn file_by_model(pool: &PgPool, project_id: &str, url: &str, reason: &str) -> Result<bool> {
    let mut tx = pool.begin().await?;
    crate::api::suggestions::lock_filing(&mut tx, project_id).await?;
    // You took it out of this project before, or a suggestion to file it was
    // already made: the model does not put it back.
    if crate::api::suggestions::filing_seen(&mut tx, project_id, url).await? {
        return Ok(false);
    }
    let filed = sqlx::query(
        "INSERT INTO app_project_items (project_id, url, sort_order, role, added_by, reason) \
         SELECT t.id, $2, (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_project_items WHERE project_id = t.id), \
                'library', 'model', $3 \
         FROM app_projects t \
         WHERE t.id = $1 AND t.is_adding_automatic AND t.deleted_at IS NULL AND t.archived_at IS NULL \
         ON CONFLICT (project_id, url) DO NOTHING",
    )
    .bind(project_id)
    .bind(url)
    .bind(reason)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if filed.rows_affected() == 0 {
        return Ok(false);
    }
    if let Err(e) = touch_project(pool, project_id).await {
        tracing::warn!(project = %project_id, error = %e, "could not mark the project as changed");
    }
    Ok(true)
}

pub async fn add_project_item(pool: &PgPool, project_id: &str, req: AddProjectItemRequest) -> Result<ProjectItem> {
    let url = req.url.trim();
    if url.is_empty() {
        return Err(Error::InvalidInput("Member url cannot be empty".into()));
    }

    // A project cannot be a member of a project. A nested one would be a cycle
    // in scope resolution, and this keeps those rows from being written.
    if url.starts_with("/project/") {
        return Err(Error::InvalidInput(
            "You can't put a project inside another project.".into(),
        ));
    }

    let found: Option<Option<Timestamp>> = sqlx::query_scalar(
        r#"SELECT archived_at FROM app_projects WHERE id = $1 AND deleted_at IS NULL"#,
    )
    .bind(project_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to verify project: {}", e)))?;
    let Some(archived_at) = found else {
        return Err(Error::NotFound(format!("Project not found: {}", project_id)));
    };
    // An ended project does not take new members; reopen it first.
    if archived_at.is_some() {
        return Err(Error::InvalidInput("this project has ended".into()));
    }

    // A chat is filed by its own `project_id`, not by a member row: the
    // project view lists chats from the session list and ignores `/chat/`
    // member rows, so a bare row here was an add that did nothing (VIR-359).
    // Bind the chat; the insert below then keeps the membership row in step.
    if let Some(chat_id) = url.strip_prefix("/chat/") {
        refuse_reserved_chat(chat_id)?;
        set_chat_project(pool, chat_id, Some(project_id)).await?;
    }

    // role='library' = grounds chat, which is what membership means. (The old
    // nav-only 'pin' role for a nested notebook is gone with nesting itself;
    // 'pin' survives only as a role the user can set explicitly.)
    let item = sqlx::query_as::<_, ProjectItem>(
        r#"
        INSERT INTO app_project_items (project_id, url, sort_order, role)
        VALUES (
            $1, $2,
            (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_project_items WHERE project_id = $1),
            'library'
        )
        -- Re-adding an existing member upgrades a legacy nav-only 'pin' to
        -- 'library', but must not demote a 'manuscript' back to source material.
        ON CONFLICT (project_id, url) DO UPDATE SET
            role = CASE
                WHEN app_project_items.role = 'pin' THEN 'library'
                ELSE app_project_items.role
            END
        RETURNING url, sort_order, role, added_at, added_by, reason
        "#,
    )
    .bind(project_id)
    .bind(url)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to add project item: {}", e)))?;

    // A link is saved as a bookmark too, so it is fetched and indexed and a
    // chat in the project can search it (`search::query::resolve_project_scope`).
    // The link is filed either way; a bookmark that fails is logged.
    if url.starts_with("https://") || url.starts_with("http://") {
        let req = crate::api::bookmarks::SaveBookmarkRequest { url: url.to_string(), note: None, tags: None };
        if let Err(e) = crate::api::bookmarks::save_bookmark(pool, req).await {
            tracing::warn!(project = %project_id, error = %e, "a link filed in a project could not be saved as a bookmark");
        }
    }

    // The item is filed; a project whose last-changed time did not move is
    // logged rather than turned into a failed add.
    if let Err(e) = touch_project(pool, project_id).await {
        tracing::warn!(project = %project_id, error = %e, "could not mark the project as changed");
    }
    // The app puts this answer straight into the project it is showing, so it
    // carries the item's name and kind as the project's own read does.
    let mut named = [item];
    name_items(pool, &mut named).await?;
    let [item] = named;
    Ok(item)
}

/// Fill in what each item is called, what kind of thing it is, a file's
/// extraction status and a record's time, in one batch
/// (`refs::resolve_refs`). Every answer that carries items goes through
/// this, so an item is never shown by its kind alone.
async fn name_items(pool: &PgPool, items: &mut [ProjectItem]) -> Result<()> {
    let urls: Vec<String> = items.iter().map(|i| i.url.clone()).collect();
    let mut resolved = crate::api::refs::resolve_refs(pool, &urls).await;
    let record_keys: Vec<(String, String)> =
        urls.iter().filter_map(|u| crate::api::record_refs::record_table(u)).collect();
    let record_times = crate::api::record_refs::record_facts(pool, &record_keys).await?;
    for item in items.iter_mut() {
        if let Some(at) = crate::api::record_refs::record_table(&item.url)
            .and_then(|key| record_times.get(&key))
            .and_then(|facts| facts.at)
        {
            item.occurred_at = Some(Timestamp::from(at));
        }
        if let Some(r) = resolved.remove(&item.url) {
            item.title = Some(r.title);
            item.kind = Some(r.kind);
            item.status = r.status;
        }
    }
    Ok(())
}

/// Setup and the interview are rooms of their own, and the interview is the
/// most private text on the box: neither is ever filed, so a project's brief
/// and members can't reach them and their words can't reach a project.
fn refuse_reserved_chat(chat_id: &str) -> Result<()> {
    if chat_id == crate::api::getting_started::GETTING_STARTED_CHAT_ID
        || chat_id == crate::api::narrative_draft::INTERVIEW_CHAT_ID
    {
        return Err(Error::InvalidInput(
            "You can't file Setup or the interview in a project.".into(),
        ));
    }
    Ok(())
}

/// Remove a member URL from a Project.
pub async fn remove_project_item(pool: &PgPool, project_id: &str, url: &str) -> Result<()> {
    // The mirror of the add: a chat leaves by its `project_id`, which is what
    // the project view lists it by. Deleting only the row left the chat
    // filed, so "Remove from project" on a chat did nothing you could see.
    // Guarded on this project so a stale remove cannot unfile a chat that has
    // since moved elsewhere.
    if let Some(chat_id) = url.strip_prefix("/chat/") {
        sqlx::query(r#"UPDATE app_chats SET project_id = NULL WHERE id = $1 AND project_id = $2"#)
            .bind(chat_id)
            .bind(project_id)
            .execute(pool)
            .await
            .map_err(|e| Error::Database(format!("Failed to detach chat from project: {}", e)))?;
    }

    // Removing and setting aside commit together, under the lock the model's
    // filing takes.
    let mut tx = pool.begin().await?;
    crate::api::suggestions::lock_filing(&mut tx, project_id).await?;
    let removed: Option<String> =
        sqlx::query_scalar(r#"DELETE FROM app_project_items WHERE project_id = $1 AND url = $2 RETURNING added_by"#)
            .bind(project_id)
            .bind(url)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| Error::Database(format!("Failed to remove project item: {}", e)))?;

    let Some(added_by) = removed else {
        return Err(Error::NotFound(format!(
            "Member not found in project: {} / {}",
            project_id, url
        )));
    };
    // A conversation the model filed is titled again after a re-cut, and that
    // call would file it here again. Setting the filing aside stops it.
    if added_by == "model" {
        crate::api::suggestions::set_aside_filing(&mut tx, project_id, url).await?;
    }
    // A subject no longer linked cannot stay the chosen main link.
    sqlx::query("UPDATE app_projects SET main_subject_url = NULL WHERE id = $1 AND main_subject_url = $2")
        .bind(project_id)
        .bind(url)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to clear the main link: {e}")))?;
    tx.commit().await?;

    if let Err(e) = touch_project(pool, project_id).await {
        tracing::warn!(project = %project_id, error = %e, "could not mark the project as changed");
    }
    Ok(())
}

/// Remove all membership entries for a given URL across every Project.
/// Called when the underlying entity (chat/page/...) is deleted.
pub async fn remove_items_by_url(pool: &PgPool, url: &str) -> Result<i64> {
    let result = sqlx::query(r#"DELETE FROM app_project_items WHERE url = $1"#)
        .bind(url)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to remove items by URL: {}", e)))?;
    sqlx::query("UPDATE app_projects SET main_subject_url = NULL WHERE main_subject_url = $1")
        .bind(url)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to clear the main link: {e}")))?;

    Ok(result.rows_affected() as i64)
}

/// Put projects in the order given: each one's `sort_order` becomes its place
/// in `ids`. The owner sets this order by hand, and it says which projects
/// matter most to them. A project left out keeps its place, an id that names
/// no project is ignored, and `updated_at` does not move, since changing the
/// order is not activity in the project.
pub async fn reorder_projects(pool: &PgPool, ids: &[String]) -> Result<()> {
    sqlx::query(
        "UPDATE app_projects t SET sort_order = (o.ord - 1)::int \
         FROM unnest($1::text[]) WITH ORDINALITY AS o(id, ord) \
         WHERE t.id = o.id AND t.deleted_at IS NULL",
    )
    .bind(ids)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to reorder projects: {}", e)))?;
    Ok(())
}

/// Reorder a Project's members. Unknown URLs are ignored.
pub async fn reorder_project_items(
    pool: &PgPool,
    project_id: &str,
    req: ReorderProjectItemsRequest,
) -> Result<()> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("Failed to start transaction: {}", e)))?;

    for (idx, url) in req.urls.iter().enumerate() {
        sqlx::query(
            r#"UPDATE app_project_items SET sort_order = $1 WHERE project_id = $2 AND url = $3"#,
        )
        .bind(idx as i64)
        .bind(project_id)
        .bind(url)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to reorder project items: {}", e)))?;
    }

    sqlx::query(r#"UPDATE app_projects SET updated_at = now() WHERE id = $1"#)
        .bind(project_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to touch project: {}", e)))?;

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("Failed to commit reorder: {}", e)))?;

    Ok(())
}

// ============================================================================
// Previews: the first words of each thing in a project
// ============================================================================

/// The first words of one thing in a project, for its sheet in the icons view
/// and for the preview beside the list.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemPreview {
    /// A link's own title, when the bookmark has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A chat's first question.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    /// The opening text: a page's first lines, a file's first extracted
    /// text, a link's description, a chat's first reply.
    pub text: String,
}

/// How much opening text a preview carries.
const PREVIEW_CHARS: i32 = 900;

/// Markdown marks off the front of each line, so a preview reads as text.
fn plain(text: &str) -> String {
    text.lines()
        .map(|l| l.trim_start_matches(|c: char| c == '#' || c == '>' || c == '-' || c == '*' || c.is_whitespace()))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .replace("**", "")
        .replace('`', "")
}

/// The previews of a project's pages, files, links and chats, keyed by the
/// item's url. A thing with no text (a record, a person, a file not yet read)
/// has no entry.
pub async fn project_previews(pool: &PgPool, project_id: &str) -> Result<std::collections::HashMap<String, ItemPreview>> {
    let detail = get_project(pool, project_id).await?;
    let urls: Vec<String> = detail.items.iter().map(|i| i.url.clone()).collect();
    let ids = |prefix: &str| -> Vec<String> {
        urls.iter().filter_map(|u| u.strip_prefix(prefix)).map(|s| s.split(['?', '#']).next().unwrap_or(s).to_string()).collect()
    };
    let mut out = std::collections::HashMap::new();
    let db = |what: &'static str| move |e: sqlx::Error| Error::Database(format!("Failed to read {what} previews: {e}"));

    let pages: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, left(content, $2) FROM app_pages WHERE id = ANY($1) AND deleted_at IS NULL",
    )
    .bind(ids("/page/"))
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("page"))?;
    for (id, text) in pages {
        let text = plain(&text);
        if !text.is_empty() {
            out.insert(format!("/page/{id}"), ItemPreview { text, ..Default::default() });
        }
    }

    let files: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (file_id) file_id, left(text, $2) FROM extracted_document_chunks
         WHERE file_id = ANY($1) ORDER BY file_id, chunk_index",
    )
    .bind(ids("/drive/"))
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("file"))?;
    for (id, text) in files {
        out.insert(format!("/drive/{id}"), ItemPreview { text: text.trim().to_string(), ..Default::default() });
    }

    let links: Vec<String> = urls.iter().filter(|u| u.starts_with("http://") || u.starts_with("https://")).cloned().collect();
    let saved: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT url, title, left(description, $2) FROM data_content_bookmark WHERE url = ANY($1)",
    )
    .bind(&links)
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("link"))?;
    for (url, title, description) in saved {
        let title = title.filter(|t| !t.trim().is_empty());
        // absent-ok: a saved link with no description still previews by its title.
        let text = description.unwrap_or_default().trim().to_string();
        if title.is_some() || !text.is_empty() {
            out.insert(url, ItemPreview { title, text, ..Default::default() });
        }
    }

    let chats: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (chat_id, role) chat_id, role, left(content, $2) FROM app_chat_messages
         WHERE chat_id = ANY($1) AND role IN ('user', 'assistant') AND content <> ''
         ORDER BY chat_id, role, sequence_num",
    )
    .bind(ids("/chat/"))
    .bind(PREVIEW_CHARS)
    .fetch_all(pool)
    .await
    .map_err(db("chat"))?;
    for (id, role, content) in chats {
        let entry = out.entry(format!("/chat/{id}")).or_insert_with(ItemPreview::default);
        if role == "user" {
            entry.question = Some(content.trim().to_string());
        } else {
            entry.text = plain(&content);
        }
    }
    Ok(out)
}

// ============================================================================
// Chat ↔ Project binding (one active Project per chat)
// ============================================================================

/// Set or clear a chat's Project. Passing `Some(project_id)` also folds the chat
/// into that Project's membership (idempotent); passing `None` detaches it. A
/// chat lives in one project, so its `/chat/<id>` row in any other project goes
/// in the same transaction — the chat's `project_id` and its membership rows
/// can never diverge.
pub async fn set_chat_project(pool: &PgPool, chat_id: &str, project_id: Option<&str>) -> Result<()> {
    if project_id.is_some() {
        refuse_reserved_chat(chat_id)?;
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("Failed to start transaction: {}", e)))?;

    // Filing the chat, or taking it out, answers any open suggestion.
    sqlx::query(r#"UPDATE app_chats SET project_id = $2, suggested_project_id = NULL WHERE id = $1"#)
        .bind(chat_id)
        .bind(project_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to set chat project: {}", e)))?;

    sqlx::query(r#"DELETE FROM app_project_items WHERE url = $1 AND project_id IS DISTINCT FROM $2"#)
        .bind(format!("/chat/{}", chat_id))
        .bind(project_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to clear chat's old membership: {}", e)))?;

    if let Some(project_id) = project_id {
        sqlx::query(
            r#"
            INSERT INTO app_project_items (project_id, url, sort_order)
            VALUES (
                $1, $2,
                (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_project_items WHERE project_id = $1)
            )
            ON CONFLICT (project_id, url) DO NOTHING
            "#,
        )
        .bind(project_id)
        .bind(format!("/chat/{}", chat_id))
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("Failed to fold chat into project: {}", e)))?;

        sqlx::query(r#"UPDATE app_projects SET updated_at = now() WHERE id = $1"#)
            .bind(project_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| Error::Database(format!("Failed to touch project: {}", e)))?;
    }

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("Failed to commit chat project binding: {}", e)))?;

    Ok(())
}

/// Set a member's role. `library` grounds chat, `manuscript` is yours to write
/// (kept out of retrieval), `pin` is nav-only.
pub async fn set_project_item_role(
    pool: &PgPool,
    project_id: &str,
    req: SetProjectItemRoleRequest,
) -> Result<ProjectItem> {
    if !matches!(req.role.as_str(), "library" | "manuscript" | "pin") {
        return Err(Error::InvalidInput(format!(
            "Unknown project item role: {}",
            req.role
        )));
    }

    let item = sqlx::query_as::<_, ProjectItem>(
        r#"
        UPDATE app_project_items SET role = $3
        WHERE project_id = $1 AND url = $2
        RETURNING url, sort_order, role, added_at, added_by, reason
        "#,
    )
    .bind(project_id)
    .bind(&req.url)
    .bind(&req.role)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to set project item role: {}", e)))?
    .ok_or_else(|| Error::NotFound(format!("Project member not found: {}", req.url)))?;

    if let Err(e) = touch_project(pool, project_id).await {
        tracing::warn!(project = %project_id, error = %e, "could not mark the project as changed");
    }
    Ok(item)
}

/// Entity ref-URL prefixes that can appear as a project member or inside a
/// page's markdown. Kept in sync with the frontend's ref routes.
const ENTITY_PREFIXES: [&str; 4] = ["/person/", "/place/", "/org/", "/object/"];

/// A subject whose name a new project's name matched.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct SubjectMatch {
    /// The subject's ref url, e.g. `/place/place_ab12`.
    pub url: String,
    /// `person`, `place`, `organization` or `object`.
    pub kind: String,
    pub name: String,
}

/// The subjects the person already has under this name: a person by name
/// or alias, a place or organization by name or alias, an object by
/// title. The match is the whole name, ignoring case, and no model is asked,
/// so a name that matches nothing gets no hint. The new-project dialog offers
/// to link the project to what this returns.
pub async fn match_subject_name(pool: &PgPool, name: &str) -> Result<Vec<SubjectMatch>> {
    let name = name.trim();
    if name.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let alias = |table: &str| crate::api::aliases::match_sql(&format!("{table}.id"), "$1");
    sqlx::query_as::<_, SubjectMatch>(&format!(
        "SELECT '/person/' || id AS url, 'person' AS kind, name FROM wiki_people \
          WHERE lower(name) = lower($1) OR {people} \
         UNION ALL \
         SELECT '/place/' || id, 'place', name FROM wiki_places WHERE lower(name) = lower($1) OR {places} \
         UNION ALL \
         SELECT '/org/' || id, 'organization', name FROM wiki_orgs WHERE lower(name) = lower($1) OR {orgs} \
         UNION ALL \
         SELECT '/object/' || id, 'object', title FROM wiki_objects WHERE lower(title) = lower($1) \
         LIMIT 3",
        people = alias("wiki_people"),
        places = alias("wiki_places"),
        orgs = alias("wiki_orgs"),
    ))
    .bind(name)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to match the name against your subjects: {e}")))
}

/// Whether a subject's ref url names a row that exists.
async fn subject_exists(pool: &PgPool, url: &str) -> Result<bool> {
    let table = match url.split('/').nth(1) {
        Some("person") => "wiki_people",
        Some("place") => "wiki_places",
        Some("org") => "wiki_orgs",
        Some("object") => "wiki_objects",
        _ => return Ok(false),
    };
    // A ref is `/kind/id` and nothing more: a longer path or a viewer's query
    // is not a subject, and the column's check would refuse it.
    let mut parts = url.split('/').skip(2);
    let (Some(id), None) = (parts.next().filter(|id| !id.is_empty() && !id.contains(['?', '#'])), parts.next()) else {
        return Ok(false);
    };
    sqlx::query_scalar(&format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1)"))
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to look up {url}: {e}")))
}

/// Pull entity ref URLs out of markdown. Refs are stored inline as
/// `[@Label](/person/pe_x)` — there is no link table — so this scans for the
/// closing `](` of a link and reads the URL, mirroring `get_page_backlinks`.
pub(crate) fn extract_entity_urls(content: &str) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for prefix in ENTITY_PREFIXES {
        let needle = format!("]({}", prefix);
        let mut from = 0usize;
        while let Some(hit) = content[from..].find(&needle) {
            let start = from + hit + 2; // skip "]("
            let rest = &content[start..];
            match rest.find(')') {
                Some(end) => {
                    let url = &rest[..end];
                    // Ignore anything with a fragment/query — a ref is a bare route.
                    if !url.is_empty() && !url.contains(['#', '?', ' ']) {
                        out.insert(url.to_string());
                    }
                    from = start + end;
                }
                None => break,
            }
        }
    }
    out
}

/// The entities referenced across a project's members, with co-occurrence
/// edges. Nodes come only from things the user explicitly wrote or filed —
/// entity members, and `[@ref]` links inside member pages. Nothing is inferred:
/// there is no NER over free text, so an entity that is merely *mentioned* in a
/// PDF does not appear here.
pub async fn project_graph(pool: &PgPool, project_id: &str) -> Result<ProjectGraph> {
    use std::collections::{HashMap, HashSet};

    // Nav-only pins are excluded: they are shortcuts, not content.
    let members: Vec<String> = sqlx::query_scalar(
        r#"
        SELECT url FROM app_project_items
        WHERE project_id = $1 AND role <> 'pin'
        ORDER BY sort_order ASC, added_at ASC
        "#,
    )
    .bind(project_id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to load project members: {}", e)))?;

    if members.is_empty() {
        return Ok(ProjectGraph { nodes: Vec::new(), edges: Vec::new() });
    }

    // item url -> the entity urls it references.
    let mut per_item: Vec<(String, HashSet<String>)> = Vec::new();

    // Page members contribute whatever they link to; fetch their content in one go.
    let page_ids: Vec<String> = members
        .iter()
        .filter_map(|u| u.strip_prefix("/page/").map(str::to_string))
        .collect();
    let mut page_content: HashMap<String, String> = HashMap::new();
    if !page_ids.is_empty() {
        let rows: Vec<(String, String)> =
            sqlx::query_as(r#"SELECT id, content FROM app_pages WHERE id = ANY($1) AND deleted_at IS NULL"#)
                .bind(&page_ids)
                .fetch_all(pool)
                .await
                .map_err(|e| Error::Database(format!("Failed to load member pages: {}", e)))?;
        page_content.extend(rows);
    }

    for url in &members {
        let mut refs = HashSet::new();
        if ENTITY_PREFIXES.iter().any(|p| url.starts_with(p)) {
            // An entity filed directly in the project is a node in its own right.
            refs.insert(url.clone());
        } else if let Some(pid) = url.strip_prefix("/page/") {
            if let Some(content) = page_content.get(pid) {
                refs = extract_entity_urls(content);
            }
        }
        if !refs.is_empty() {
            per_item.push((url.clone(), refs));
        }
    }

    // Resolve display names. Ids are prefixed and unique across types, so one
    // id array filters every table.
    let entity_ids: Vec<String> = per_item
        .iter()
        .flat_map(|(_, refs)| refs.iter())
        .filter_map(|u| u.rsplit('/').next().map(str::to_string))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut names: HashMap<String, String> = HashMap::new();
    if !entity_ids.is_empty() {
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"
            SELECT id, name AS name FROM wiki_people WHERE id = ANY($1)
            UNION ALL SELECT id, name FROM wiki_places WHERE id = ANY($1)
            UNION ALL SELECT id, name AS name FROM wiki_orgs WHERE id = ANY($1)
            UNION ALL SELECT id, title AS name FROM wiki_objects WHERE id = ANY($1)
            "#,
        )
        .bind(&entity_ids)
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to resolve entity names: {}", e)))?;
        names.extend(rows);
    }

    // Nodes, in descending reference count so the caller can size them.
    let mut node_items: HashMap<String, Vec<String>> = HashMap::new();
    for (item_url, refs) in &per_item {
        for ent in refs {
            node_items.entry(ent.clone()).or_default().push(item_url.clone());
        }
    }

    let mut nodes: Vec<ProjectGraphNode> = node_items
        .into_iter()
        .filter_map(|(url, item_urls)| {
            let mut parts = url.trim_start_matches('/').splitn(2, '/');
            let entity_type = parts.next()?.to_string();
            let id = parts.next()?.to_string();
            // An unresolvable id is a dangling ref (entity deleted, stale link).
            // Drop it rather than render a node with no name.
            let name = names.get(&id)?.clone();
            Some(ProjectGraphNode { url, entity_type, name, item_urls })
        })
        .collect();
    nodes.sort_by(|a, b| {
        b.item_urls
            .len()
            .cmp(&a.item_urls.len())
            .then_with(|| a.name.cmp(&b.name))
    });

    let live: HashSet<&str> = nodes.iter().map(|n| n.url.as_str()).collect();

    // Edges: entities sharing a member. Undirected, deduped by sorted pair.
    let mut pair_weight: HashMap<(String, String), i64> = HashMap::new();
    for (_, refs) in &per_item {
        let mut present: Vec<&str> = refs
            .iter()
            .map(String::as_str)
            .filter(|u| live.contains(u))
            .collect();
        present.sort_unstable();
        for i in 0..present.len() {
            for j in (i + 1)..present.len() {
                *pair_weight
                    .entry((present[i].to_string(), present[j].to_string()))
                    .or_insert(0) += 1;
            }
        }
    }

    let mut edges: Vec<ProjectGraphEdge> = pair_weight
        .into_iter()
        .map(|((source, target), weight)| ProjectGraphEdge { source, target, weight })
        .collect();
    edges.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.source.cmp(&b.source)));

    Ok(ProjectGraph { nodes, edges })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn seed_chat(pool: &PgPool, id: &str) {
        sqlx::query("INSERT INTO app_chats (id, title, message_count) VALUES ($1, 'Chat', 0)")
            .bind(id)
            .execute(pool)
            .await
            .expect("seed a chat");
    }

    async fn chat_rows(pool: &PgPool, chat_id: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT project_id FROM app_project_items WHERE url = $1 ORDER BY project_id")
            .bind(format!("/chat/{chat_id}"))
            .fetch_all(pool)
            .await
            .expect("read membership")
    }

    async fn chat_project(pool: &PgPool, chat_id: &str) -> Option<String> {
        sqlx::query_scalar("SELECT project_id FROM app_chats WHERE id = $1")
            .bind(chat_id)
            .fetch_one(pool)
            .await
            .expect("read chat")
    }

    fn named(name: &str) -> CreateProjectRequest {
        CreateProjectRequest { name: name.into(), icon: None, accent_color: None, main_subject_url: None, goal: None }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_chat_moved_between_projects_leaves_the_first(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        let b = create_project(&pool, named("B")).await.expect("create B");
        seed_chat(&pool, "chat_move").await;

        set_chat_project(&pool, "chat_move", Some(&a.id)).await.expect("file in A");
        set_chat_project(&pool, "chat_move", Some(&b.id)).await.expect("move to B");

        assert_eq!(chat_project(&pool, "chat_move").await.as_deref(), Some(b.id.as_str()));
        assert_eq!(chat_rows(&pool, "chat_move").await, vec![b.id.clone()]);

        set_chat_project(&pool, "chat_move", None).await.expect("unfile");
        assert_eq!(chat_project(&pool, "chat_move").await, None);
        assert!(chat_rows(&pool, "chat_move").await.is_empty());
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn removing_a_chat_from_its_project_unfiles_it(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        seed_chat(&pool, "chat_rm").await;
        add_project_item(&pool, &a.id, AddProjectItemRequest { url: "/chat/chat_rm".into() })
            .await
            .expect("add chat");
        assert_eq!(chat_project(&pool, "chat_rm").await.as_deref(), Some(a.id.as_str()));

        remove_project_item(&pool, &a.id, "/chat/chat_rm").await.expect("remove chat");
        assert_eq!(chat_project(&pool, "chat_rm").await, None);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_detail_lists_every_chat_filed_there(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        for i in 0..30 {
            let id = format!("chat_many_{i}");
            seed_chat(&pool, &id).await;
            set_chat_project(&pool, &id, Some(&a.id)).await.expect("file chat");
        }
        let detail = get_project(&pool, &a.id).await.expect("detail");
        assert_eq!(detail.chats.len(), 30);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn setup_and_the_interview_are_never_filed(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        for id in [
            crate::api::getting_started::GETTING_STARTED_CHAT_ID,
            crate::api::narrative_draft::INTERVIEW_CHAT_ID,
        ] {
            seed_chat(&pool, id).await;
            let url = format!("/chat/{id}");
            assert!(add_project_item(&pool, &a.id, AddProjectItemRequest { url }).await.is_err());
            assert!(set_chat_project(&pool, id, Some(&a.id)).await.is_err());
            assert_eq!(chat_project(&pool, id).await, None);
        }
    }

    /// The app shows an added item from the add's own answer, so that answer
    /// names it. Without the name the list showed "Person" until a reload.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_added_item_comes_back_named(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_1', 'Nick')")
            .execute(&pool)
            .await
            .expect("seed a person");
        let a = create_project(&pool, named("A")).await.expect("create A");
        let added = add_project_item(&pool, &a.id, AddProjectItemRequest { url: "/person/person_1".into() })
            .await
            .expect("add a person");
        assert_eq!((added.title.as_deref(), added.kind.as_deref()), (Some("Nick"), Some("person")));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_detail_names_its_members(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        add_project_item(&pool, &a.id, AddProjectItemRequest { url: "https://www.example.com/quotes".into() })
            .await
            .expect("add link");
        let detail = get_project(&pool, &a.id).await.expect("detail");
        let item = &detail.items[0];
        assert_eq!(item.title.as_deref(), Some("example.com/quotes"), "host and path until the page's title is known");
        assert_eq!(item.kind.as_deref(), Some("web"));

        // Filing the link saved it as a bookmark; once its page has been
        // fetched, the link is called by the page's title.
        sqlx::query("UPDATE data_content_bookmark SET title = 'Quotes worth keeping' WHERE url = 'https://www.example.com/quotes'")
            .execute(&pool)
            .await
            .expect("title the bookmark");
        let detail = get_project(&pool, &a.id).await.expect("detail");
        assert_eq!(detail.items[0].title.as_deref(), Some("Quotes worth keeping"));
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_page_lists_the_projects_it_is_in(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        let b = create_project(&pool, named("B")).await.expect("create B");
        create_project(&pool, named("C")).await.expect("create C");
        for p in [&a, &b] {
            add_project_item(&pool, &p.id, AddProjectItemRequest { url: "/page/page_x".into() })
                .await
                .expect("file page");
        }
        let listed = list_projects(&pool, false, Some("/page/page_x")).await.expect("list");
        let mut ids: Vec<String> = listed.projects.into_iter().map(|p| p.id).collect();
        ids.sort();
        let mut want = vec![a.id, b.id];
        want.sort();
        assert_eq!(ids, want);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn item_count_does_not_count_chats_twice(pool: PgPool) {
        let a = create_project(&pool, named("A")).await.expect("create A");
        seed_chat(&pool, "chat_count").await;
        set_chat_project(&pool, "chat_count", Some(&a.id)).await.expect("file chat");
        add_project_item(&pool, &a.id, AddProjectItemRequest { url: "https://example.com".into() })
            .await
            .expect("add link");

        let listed = list_projects(&pool, false, None).await.expect("list");
        let row = listed.projects.iter().find(|p| p.id == a.id).expect("project listed");
        assert_eq!((row.chat_count, row.item_count), (1, 1));
    }

    /// A block page's `content` is its export, and a mention exports as the
    /// ref the graph reads, so a person a block page mentions is on the
    /// graph of a project the page is in.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_block_page_puts_who_it_mentions_on_the_graph(pool: PgPool) {
        use crate::api::pages::{create_page_as, CreatePageRequest, PageFormat};
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_1', 'Nick')")
            .execute(&pool)
            .await
            .expect("seed a person");
        let a = create_project(&pool, named("Trip")).await.expect("create");
        let page = create_page_as(
            &pool,
            CreatePageRequest {
                title: "Plan".into(),
                content: "## Plan\n\nLunch with [@Nick](/person/person_1).\n".into(),
                project_id: Some(a.id.clone()),
                icon: None,
                icon_color: None,
                cover_url: None,
                tags: None,
                format: Some(crate::api::pages::PageFormat::Markdown),
            },
            PageFormat::Tree,
        )
        .await
        .expect("create a block page")
        .page;

        let graph = project_graph(&pool, &a.id).await.expect("graph");
        assert_eq!(graph.nodes.len(), 1, "{:?}", graph.nodes.iter().map(|n| &n.url).collect::<Vec<_>>());
        let nick = &graph.nodes[0];
        assert_eq!((nick.url.as_str(), nick.name.as_str()), ("/person/person_1", "Nick"));
        assert_eq!(nick.item_urls, [format!("/page/{}", page.id)]);
    }

    /// The owner's order is the order projects list in. A project left out of
    /// a reorder keeps its place, and an unknown id changes nothing.
    #[sqlx::test(migrations = "./migrations")]
    async fn projects_list_in_the_order_the_owner_gives(pool: PgPool) {
        let hall = create_project(&pool, named("Repaint the hallway")).await.unwrap();
        let bike = create_project(&pool, named("Fix the bike")).await.unwrap();
        let garden = create_project(&pool, named("Plan the garden")).await.unwrap();
        let order = |list: ProjectListResponse| list.projects.into_iter().map(|t| t.id).collect::<Vec<_>>();

        let ids = vec![garden.id.clone(), "project_missing".to_string(), hall.id.clone(), bike.id.clone()];
        reorder_projects(&pool, &ids).await.unwrap();
        assert_eq!(order(list_projects(&pool, false, None).await.unwrap()), [garden.id.clone(), hall.id.clone(), bike.id.clone()]);

        // Two of the three change places. The one left out keeps its number.
        reorder_projects(&pool, &[bike.id.clone(), hall.id.clone()]).await.unwrap();
        let after = list_projects(&pool, false, None).await.unwrap();
        let hall_at = after.projects.iter().find(|t| t.id == hall.id).unwrap().sort_order;
        let bike_at = after.projects.iter().find(|t| t.id == bike.id).unwrap().sort_order;
        assert!(bike_at < hall_at, "the two named projects take the order given");
        assert_eq!(after.projects.iter().find(|t| t.id == garden.id).unwrap().sort_order, 0);
    }

    /// The status the owner writes: writing it stamps when and marks it as
    /// theirs, a blank clears it, and leaving it out of an edit keeps it. The
    /// state is kept the same way.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_status_and_state_are_kept(pool: PgPool) {
        let p = create_project(&pool, named("Repaint the hallway")).await.unwrap();
        assert!(p.current_status.is_none() && p.state == "active" && !p.is_adding_automatic);
        assert!(!p.is_tracking && p.goal.is_none() && (p.answers_from - 0.5).abs() < f32::EPSILON);

        // Backlog is a project not started. It is open, so it has no end day.
        let set = UpdateProjectRequest {
            current_status: Some(Some("  Waiting on the paint samples. ".into())),
            state: Some("backlog".into()),
            ..Default::default()
        };
        let t = update_project(&pool, &p.id, set).await.unwrap();
        assert_eq!(t.current_status.as_deref(), Some("Waiting on the paint samples."));
        assert_eq!(t.current_status_by.as_deref(), Some("you"));
        assert!(t.current_status_at.is_some() && t.state == "backlog" && t.is_backlog && t.archived_at.is_none());
        let start = UpdateProjectRequest { state: Some("active".into()), ..Default::default() };
        assert_eq!(update_project(&pool, &p.id, start).await.unwrap().state, "active");

        let rename = UpdateProjectRequest { name: Some("Repaint the hall".into()), ..Default::default() };
        let kept = update_project(&pool, &p.id, rename).await.unwrap();
        assert_eq!(kept.current_status, t.current_status);
        assert_eq!(kept.current_status_at, t.current_status_at);
        assert_eq!(kept.state, "active");

        let clear = UpdateProjectRequest { current_status: Some(Some(" ".into())), ..Default::default() };
        let cleared = update_project(&pool, &p.id, clear).await.unwrap();
        assert!(cleared.current_status.is_none() && cleared.current_status_by.is_none());

        let bad = UpdateProjectRequest { state: Some("background".into()), ..Default::default() };
        assert!(update_project(&pool, &p.id, bad).await.is_err());
        let far = UpdateProjectRequest { answers_from: Some(1.5), ..Default::default() };
        assert!(update_project(&pool, &p.id, far).await.is_err());
    }

    /// Virtues Tracking starts off, turns on by itself when a project first
    /// has both a goal and a target, stays off once the person turns it off,
    /// and turns off when the goal or the target goes.
    #[sqlx::test(migrations = "./migrations")]
    async fn tracking_follows_the_goal_and_the_target(pool: PgPool) {
        let made = CreateProjectRequest { goal: Some("  Hold a ten minute conversation  ".into()), ..named("Spanish lessons") };
        let p = create_project(&pool, made).await.unwrap();
        assert_eq!(p.goal.as_deref(), Some("Hold a ten minute conversation"));
        assert!(!p.is_tracking, "a goal with no end is not tracked");

        let on = || UpdateProjectRequest { is_tracking: Some(true), ..Default::default() };
        assert!(update_project(&pool, &p.id, on()).await.is_err(), "tracking needs an end");

        let day = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
        let end = UpdateProjectRequest { target_on: Some(Some(day)), target_span: Some("month".into()), ..Default::default() };
        assert!(update_project(&pool, &p.id, end).await.unwrap().is_tracking, "the end turns it on");

        let off = UpdateProjectRequest { is_tracking: Some(false), ..Default::default() };
        assert!(!update_project(&pool, &p.id, off).await.unwrap().is_tracking);
        let rename = UpdateProjectRequest { name: Some("Spanish".into()), ..Default::default() };
        assert!(!update_project(&pool, &p.id, rename).await.unwrap().is_tracking, "an edit leaves it off");
        assert!(update_project(&pool, &p.id, on()).await.unwrap().is_tracking);

        let no_goal = UpdateProjectRequest { goal: Some(None), ..Default::default() };
        let t = update_project(&pool, &p.id, no_goal).await.unwrap();
        assert!(t.goal.is_none() && !t.is_tracking, "no goal, no tracking");
    }

    /// Setting the state to finished or archived through an edit ends the
    /// project and stamps when; setting it open again reopens it.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_state_pill_ends_and_reopens(pool: PgPool) {
        let p = create_project(&pool, named("Repaint the hallway")).await.unwrap();
        let end = || UpdateProjectRequest { state: Some("finished".into()), ..Default::default() };
        assert!(update_project(&pool, &p.id, end()).await.is_err(), "a project with no goal cannot finish");
        let goal = UpdateProjectRequest { goal: Some(Some("Both coats on before the guests come".into())), ..Default::default() };
        update_project(&pool, &p.id, goal).await.unwrap();
        let ended = update_project(&pool, &p.id, end()).await.unwrap();
        assert!(ended.archived_at.is_some() && ended.state == "finished");
        let back = UpdateProjectRequest { state: Some("active".into()), ..Default::default() };
        let open = update_project(&pool, &p.id, back).await.unwrap();
        assert!(open.archived_at.is_none() && open.state == "active");
    }

    /// A project ends finished or archived and leaves the working list. An app
    /// from before the rename still sends and reads `dropped`.
    /// Correcting how it ended keeps the day it ended, and reopening clears
    /// both.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_project_ends_finished_or_archived(pool: PgPool) {
        let p = create_project(&pool, named("Repaint the hallway")).await.unwrap();
        assert!(p.archived_at.is_none() && p.state == "active");

        assert!(archive_project(&pool, &p.id, Outcome::Finished).await.is_err(), "no goal, so it cannot finish");
        sqlx::query("UPDATE app_projects SET goal = 'Both coats on' WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        archive_project(&pool, &p.id, Outcome::Finished).await.unwrap();
        let ended = get_project(&pool, &p.id).await.unwrap().project;
        assert_eq!(ended.state, "finished");
        let ended_at = ended.archived_at.expect("an ended project says when");
        assert!(list_projects(&pool, false, None).await.unwrap().projects.is_empty());
        assert_eq!(list_projects(&pool, true, None).await.unwrap().projects[0].state, "finished");

        let sent_by_an_older_app: Outcome = serde_json::from_str("\"dropped\"").unwrap();
        assert_eq!(sent_by_an_older_app, Outcome::Archived);
        archive_project(&pool, &p.id, Outcome::Archived).await.unwrap();
        let corrected = get_project(&pool, &p.id).await.unwrap().project;
        assert_eq!(corrected.state, "archived");
        assert_eq!(corrected.outcome.as_deref(), Some("dropped"), "older apps read the old word");
        assert_eq!(corrected.archived_at, Some(ended_at), "correcting how it ended keeps when");

        unarchive_project(&pool, &p.id).await.unwrap();
        let open = get_project(&pool, &p.id).await.unwrap().project;
        assert!(open.archived_at.is_none() && open.state == "active");
        assert!(archive_project(&pool, "nb_missing", Outcome::Finished).await.is_err());
    }

    /// A cover is set and removed through an edit, and a page in the project
    /// previews with its first words, its markdown marks left off.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_cover_and_a_preview(pool: PgPool) {
        let t = create_project(&pool, named("Read about tides")).await.unwrap();
        let set = UpdateProjectRequest { cover_url: Some(Some("/api/drive/files/file_tide/download".into())), ..Default::default() };
        assert!(update_project(&pool, &t.id, set).await.unwrap().cover_url.is_some());
        let rename = UpdateProjectRequest { name: Some("Tides".into()), ..Default::default() };
        assert!(update_project(&pool, &t.id, rename).await.unwrap().cover_url.is_some(), "an edit that leaves it out keeps it");
        let clear = UpdateProjectRequest { cover_url: Some(None), ..Default::default() };
        assert!(update_project(&pool, &t.id, clear).await.unwrap().cover_url.is_none());

        sqlx::query("INSERT INTO app_pages (id, title, content) VALUES ('page_tide', 'Tide notes', '# Spring tides\n\nThey come at **new** and full moon.')")
            .execute(&pool)
            .await
            .unwrap();
        add_project_item(&pool, &t.id, AddProjectItemRequest { url: "/page/page_tide".into() }).await.unwrap();
        let previews = project_previews(&pool, &t.id).await.unwrap();
        assert_eq!(previews["/page/page_tide"].text, "Spring tides\nThey come at new and full moon.");
    }

    #[test]
    fn a_target_is_stored_as_the_first_day_of_its_span() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        // 2027-04-18 is a Sunday, so its week began on Monday the 12th.
        let on = day(2027, 4, 18);
        assert_eq!(target_start(on, "day"), on);
        assert_eq!(target_start(on, "week"), day(2027, 4, 12));
        assert_eq!(target_start(on, "month"), day(2027, 4, 1));
        assert_eq!(target_start(on, "season"), day(2027, 3, 1));
        assert_eq!(target_start(day(2027, 12, 31), "season"), day(2027, 12, 1));
        assert_eq!(target_start(day(2027, 1, 9), "season"), day(2026, 12, 1), "January belongs to the season December began");
        assert_eq!(target_start(day(2027, 3, 1), "week"), day(2027, 3, 1), "a Monday is its own week's start");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_main_subject_is_set_kept_and_taken_away(pool: PgPool) {
        let t = create_project(&pool, named("Garden")).await.expect("create");
        sqlx::query("INSERT INTO wiki_places (id, name) VALUES ('place_1', 'The allotment')").execute(&pool).await.unwrap();
        assert!(t.main_subject_url.is_none());
        let set = UpdateProjectRequest { main_subject_url: Some(Some("/place/place_1".into())), ..Default::default() };
        assert_eq!(update_project(&pool, &t.id, set).await.unwrap().main_subject_url.as_deref(), Some("/place/place_1"));
        let rename = UpdateProjectRequest { name: Some("Garden plan".into()), ..Default::default() };
        assert_eq!(update_project(&pool, &t.id, rename).await.unwrap().main_subject_url.as_deref(), Some("/place/place_1"));
        let wrong = UpdateProjectRequest { main_subject_url: Some(Some("/page/page_1".into())), ..Default::default() };
        assert!(update_project(&pool, &t.id, wrong).await.is_err());
        let clear = UpdateProjectRequest { main_subject_url: Some(None), ..Default::default() };
        let fell_back = update_project(&pool, &t.id, clear).await.unwrap();
        assert_eq!(fell_back.main_subject_url.as_deref(), Some("/place/place_1"), "still its only link, so still the main one");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_thing_filed_in_a_project_is_on_its_graph(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_objects (id, title) VALUES ('thing_1', 'The old greenhouse')")
            .execute(&pool)
            .await
            .expect("seed a thing");
        let t = create_project(&pool, named("Garden")).await.expect("create");
        add_project_item(&pool, &t.id, AddProjectItemRequest { url: "/object/thing_1".into() }).await.expect("add");
        let graph = project_graph(&pool, &t.id).await.expect("graph");
        assert_eq!(graph.nodes.iter().map(|n| (n.entity_type.as_str(), n.name.as_str())).collect::<Vec<_>>(), [("object", "The old greenhouse")]);
    }

    #[test]
    fn a_target_is_put_in_words_for_a_model() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(target_words(day(2027, 4, 18), "day"), "April 18, 2027");
        assert_eq!(target_words(day(2027, 4, 12), "week"), "the week of April 12, 2027");
        assert_eq!(target_words(day(2027, 4, 1), "month"), "April 2027");
        assert_eq!(target_words(day(2027, 3, 1), "season"), "March to May 2027");
        assert_eq!(target_words(day(2026, 12, 1), "season"), "December 2026 to February 2027");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_target_is_set_widened_kept_and_removed(pool: PgPool) {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let t = create_project(&pool, named("Race")).await.expect("create");
        assert!(t.target_on.is_none() && t.target_span.is_none());

        let set = UpdateProjectRequest { target_on: Some(Some(day(2027, 4, 18))), ..Default::default() };
        let got = update_project(&pool, &t.id, set).await.unwrap();
        assert_eq!((got.target_on, got.target_span.as_deref()), (Some(day(2027, 4, 18)), Some("day")), "a date alone is a day");

        let widen = UpdateProjectRequest { target_span: Some("month".into()), ..Default::default() };
        let got = update_project(&pool, &t.id, widen).await.unwrap();
        assert_eq!((got.target_on, got.target_span.as_deref()), (Some(day(2027, 4, 1)), Some("month")));

        let rename = UpdateProjectRequest { name: Some("Spring race".into()), ..Default::default() };
        let got = update_project(&pool, &t.id, rename).await.unwrap();
        assert_eq!(got.target_on, Some(day(2027, 4, 1)), "an edit that leaves it out keeps it");

        let wrong = UpdateProjectRequest { target_span: Some("year".into()), ..Default::default() };
        assert!(update_project(&pool, &t.id, wrong).await.is_err());

        let clear = UpdateProjectRequest { target_on: Some(None), ..Default::default() };
        let got = update_project(&pool, &t.id, clear).await.unwrap();
        assert!(got.target_on.is_none() && got.target_span.is_none());

        let span_only = UpdateProjectRequest { target_span: Some("week".into()), ..Default::default() };
        let got = update_project(&pool, &t.id, span_only).await.unwrap();
        assert!(got.target_span.is_none(), "a span with no date sets nothing");
    }

    /// A link filed in a project is saved as a bookmark, so it gets indexed
    /// and the project's chats can search it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_filed_link_is_saved_as_a_bookmark(pool: PgPool) {
        let t = create_project(&pool, named("Read about tides")).await.unwrap();
        let url = "https://example.com/tides";
        add_project_item(&pool, &t.id, AddProjectItemRequest { url: url.into() }).await.unwrap();
        let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM data_content_bookmark WHERE url = $1")
            .bind(url)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(saved, 1);
    }

    /// A new project's name is matched against the names the wiki already
    /// has, whole and ignoring case, and against nothing else.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_project_name_matches_a_subject_by_its_whole_name(pool: PgPool) {
        let house = crate::api::things::create_thing(&pool, "The house").await.unwrap();
        sqlx::query("INSERT INTO wiki_places (id, name) VALUES ('place_lake', 'Lake cabin')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO wiki_aliases (id, entity_type, entity_id, alias, made_by) VALUES ('alias_cabin', 'place', 'place_lake', 'The cabin', 'you')")
            .execute(&pool)
            .await
            .unwrap();
        let hit = match_subject_name(&pool, " the HOUSE ").await.unwrap();
        assert_eq!(hit.len(), 1);
        assert_eq!((hit[0].url.as_str(), hit[0].kind.as_str()), (format!("/object/{}", house.id).as_str(), "object"));
        assert_eq!(match_subject_name(&pool, "the cabin").await.unwrap()[0].url, "/place/place_lake");
        assert!(match_subject_name(&pool, "House").await.unwrap().is_empty(), "part of a name is not a match");
        assert!(match_subject_name(&pool, "Model trains").await.unwrap().is_empty());
    }

    /// The main link follows the rule: none with no links, the one subject
    /// linked, the first of several until the person chooses, and the first
    /// again when the chosen one is removed.
    #[sqlx::test(migrations = "./migrations")]
    async fn the_main_link_follows_the_links(pool: PgPool) {
        let house = crate::api::things::create_thing(&pool, "The house").await.unwrap();
        let house_url = format!("/object/{}", house.id);
        let linked = CreateProjectRequest { main_subject_url: Some(house_url.clone()), ..named("Repaint the hallway") };
        let p = create_project(&pool, linked).await.unwrap();
        assert_eq!(p.main_subject_url.as_deref(), Some(house_url.as_str()), "the one link is the main link");
        let listed = list_projects(&pool, false, None).await.unwrap().projects.remove(0);
        assert_eq!(listed.main_subject_url.as_deref(), Some(house_url.as_str()));
        assert_eq!(listed.link_urls, [house_url.clone()]);

        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_maya', 'Maya')").execute(&pool).await.unwrap();
        let add = |url: &str| AddProjectItemRequest { url: url.to_string() };
        add_project_item(&pool, &p.id, add("/person/person_maya")).await.unwrap();
        // An edit that says nothing about the main link leaves it where it is.
        let renamed = UpdateProjectRequest { name: Some("Repaint the hall".into()), ..Default::default() };
        let t = update_project(&pool, &p.id, renamed).await.unwrap();
        assert_eq!(t.main_subject_url.as_deref(), Some(house_url.as_str()), "the first added stays the main link");

        let choose = UpdateProjectRequest { main_subject_url: Some(Some("/person/person_maya".into())), ..Default::default() };
        assert_eq!(update_project(&pool, &p.id, choose).await.unwrap().main_subject_url.as_deref(), Some("/person/person_maya"));
        remove_project_item(&pool, &p.id, "/person/person_maya").await.unwrap();
        let back = get_project(&pool, &p.id).await.unwrap().project;
        assert_eq!(back.main_subject_url.as_deref(), Some(house_url.as_str()), "removing the chosen one falls back");

        remove_project_item(&pool, &p.id, &house_url).await.unwrap();
        assert!(get_project(&pool, &p.id).await.unwrap().project.main_subject_url.is_none(), "no links, so it is about you");

        let orphan = CreateProjectRequest { main_subject_url: Some("/object/thing_missing".into()), ..named("Fix the gate") };
        assert!(create_project(&pool, orphan).await.is_err());
    }
}
