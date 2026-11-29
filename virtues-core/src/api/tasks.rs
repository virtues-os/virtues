//! Tasks: one to-do list the owner and the assistant share.
//!
//! Every write goes through this module, which changes the row and appends
//! its `app_task_events` entry in one transaction. The HTTP handlers, the
//! chat tools and the request worker (`crate::task_runner`) all call it, so a
//! task's history is complete whoever acted. See agents/plan/tasks-plan.md.
//!
//! A task assigned to the assistant is a request. Whenever a write leaves a
//! request open, `queue_time` decides when the worker may run it.
//!
//! A task is one step. It has one home at most: the thread it moves forward,
//! or else the person, place, organization or thing it concerns. It can also
//! be about other threads and subjects (`app_task_links`), and it shows on
//! each of them. A task saved with no home waits for one. The
//! owner's own task can recur: finishing it opens the next occurrence, due
//! `recur_every` `recur_unit`s after the day it was finished, so one
//! occurrence is open at a time and a missed one never piles up.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::{PgPool, Postgres, Transaction};

use crate::error::{Error, Result};
use crate::ids::{generate_id, TASK_PREFIX};
use crate::types::Timestamp;

const TASK_COLUMNS: &str = "id, title, notes, assignee, status, due_on, planned_at, thread_id, \
     thing_id, person_id, place_id, org_id, recur_every, recur_unit, recurred_from_id, \
     origin, source_url, sort_order, closed_at, created_at, updated_at, result, result_url, \
     chat_id, next_run_at, attempts, applet_id, duration_minutes, is_duration_estimated, \
     is_triaged";

/// What a task can have as its home, or be also about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Subject {
    Thread,
    Person,
    Place,
    Org,
    Thing,
}

impl Subject {
    pub const ALL: [Subject; 5] =
        [Subject::Thread, Subject::Person, Subject::Place, Subject::Org, Subject::Thing];

    /// Its column on `app_tasks` and `app_task_links`.
    fn column(self) -> &'static str {
        match self {
            Subject::Thread => "thread_id",
            Subject::Person => "person_id",
            Subject::Place => "place_id",
            Subject::Org => "org_id",
            Subject::Thing => "thing_id",
        }
    }

    fn exists_sql(self) -> &'static str {
        match self {
            Subject::Thread => "SELECT id FROM app_threads WHERE id = $1 AND deleted_at IS NULL",
            Subject::Person => "SELECT id FROM wiki_people WHERE id = $1",
            Subject::Place => "SELECT id FROM wiki_places WHERE id = $1",
            Subject::Org => "SELECT id FROM wiki_orgs WHERE id = $1",
            Subject::Thing => "SELECT id FROM wiki_things WHERE id = $1",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Subject::Thread => "thread",
            Subject::Person => "person",
            Subject::Place => "place",
            Subject::Org => "organization",
            Subject::Thing => "thing",
        }
    }
}

/// Something a task is also about, besides its home.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TaskLink {
    pub kind: Subject,
    pub id: String,
}

/// The units a task can recur in.
const RECUR_UNITS: [&str; 4] = ["day", "week", "month", "year"];

/// What a request's runs used, read from its work chat's AI calls: the
/// model and purse of the latest call, and the wallet spend across all of
/// them. Only reads return these; a write's `RETURNING` leaves them empty.
const RUN_COLUMNS: &str = "\
     (SELECT c.model FROM app_ai_calls c WHERE c.chat_id = app_tasks.chat_id \
      ORDER BY c.created_at DESC LIMIT 1) AS run_model, \
     (SELECT c.route FROM app_ai_calls c WHERE c.chat_id = app_tasks.chat_id \
      ORDER BY c.created_at DESC LIMIT 1) AS run_route, \
     (SELECT SUM(c.cost_micros)::bigint FROM app_ai_calls c \
      WHERE c.chat_id = app_tasks.chat_id AND c.route = 'wallet') AS spent_micros";

/// Failed runs in a row before the worker stops retrying and hands the
/// request back to the owner as ready, with the failure as its result.
pub const MAX_ATTEMPTS: i32 = 3;

/// Who acted: signs every history entry, and is who a task is assigned to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Actor {
    Owner,
    Assistant,
}

impl Actor {
    fn as_str(self) -> &'static str {
        match self {
            Actor::Owner => "owner",
            Actor::Assistant => "assistant",
        }
    }
}

/// Where a task came from: typed into the list, asked for in chat, or added
/// by the assistant for something it committed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Owner,
    Chat,
    Assistant,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::Owner => "owner",
            Origin::Chat => "chat",
            Origin::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Open,
    Active,
    /// A request's run finished and its result waits for the owner.
    Ready,
    Done,
    Dismissed,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Active => "active",
            Status::Ready => "ready",
            Status::Done => "done",
            Status::Dismissed => "dismissed",
        }
    }

    fn is_closed(self) -> bool {
        matches!(self, Status::Done | Status::Dismissed)
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub notes: Option<String>,
    pub assignee: String,
    pub status: String,
    /// The deadline, a day.
    pub due_on: Option<NaiveDate>,
    /// When it is planned to start, on the calendar; with `duration_minutes`
    /// it is the block the task fills. Independent of `due_on`.
    pub planned_at: Option<Timestamp>,
    /// Its home: at most one of `thread_id`, `thing_id`, `person_id`,
    /// `place_id` and `org_id` is set.
    pub thread_id: Option<String>,
    pub thing_id: Option<String>,
    pub person_id: Option<String>,
    pub place_id: Option<String>,
    pub org_id: Option<String>,
    /// It recurs every `recur_every` `recur_unit`s (`day`, `week`, `month` or
    /// `year`), counted from the day the owner finishes it. Both null: once.
    pub recur_every: Option<i32>,
    pub recur_unit: Option<String>,
    /// The occurrence this one followed, for a task that recurred.
    pub recurred_from_id: Option<String>,
    pub origin: String,
    pub source_url: Option<String>,
    pub sort_order: f64,
    pub closed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// What a request's run produced, as markdown.
    pub result: Option<String>,
    /// A page or other app URL the run made.
    pub result_url: Option<String>,
    /// The request's own work chat.
    pub chat_id: Option<String>,
    /// When the worker may run the request. Null: it does not run on its own.
    pub next_run_at: Option<Timestamp>,
    /// Failed runs in a row.
    pub attempts: i32,
    /// Set on the one row that stands for an applet: a task of the
    /// assistant's that repeats. The applet runner runs it, never the
    /// request worker. See "A task that repeats" below.
    pub applet_id: Option<String>,
    /// How long it takes, in minutes. Null until the owner says or the
    /// server estimates.
    pub duration_minutes: Option<i32>,
    /// The server filled `duration_minutes` in (`estimate_duration`). False
    /// once the owner sets it.
    pub is_duration_estimated: bool,
    /// The owner said the task is fine with no thread and no day, so the
    /// Inbox's Triage section leaves it out.
    pub is_triaged: bool,
    /// The model the latest run used. See `RUN_COLUMNS`.
    #[sqlx(default)]
    pub run_model: Option<String>,
    /// Who paid for the latest run's calls: `wallet` or `byo`.
    #[sqlx(default)]
    pub run_route: Option<String>,
    /// Wallet spend across the request's runs, in micros-USD. BYO calls
    /// report no cost, so they are not in it.
    #[sqlx(default)]
    pub spent_micros: Option<i64>,
    /// What else it is about, besides its home. Filled after the row is read.
    #[sqlx(skip)]
    pub also_about: Vec<TaskLink>,
    /// The times the owner asked to be reminded of it, earliest first, past
    /// ones included. Filled after the row is read.
    #[sqlx(skip)]
    pub reminders: Vec<TaskReminder>,
}

/// A time the owner asked to be reminded of a task. The Inbox leaves the task
/// out until then. `created_at` is when the owner asked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct TaskReminder {
    pub id: String,
    pub remind_at: Timestamp,
    pub created_at: Timestamp,
}

impl Task {
    /// Whether the request worker may run it: an open request. A task that
    /// repeats is never queued, because its applet runs it.
    fn is_queued(&self) -> bool {
        self.assignee == "assistant" && self.status == "open" && self.applet_id.is_none()
    }

    pub fn home(&self, kind: Subject) -> Option<&str> {
        match kind {
            Subject::Thread => self.thread_id.as_deref(),
            Subject::Person => self.person_id.as_deref(),
            Subject::Place => self.place_id.as_deref(),
            Subject::Org => self.org_id.as_deref(),
            Subject::Thing => self.thing_id.as_deref(),
        }
    }

    fn home_slot(&mut self, kind: Subject) -> &mut Option<String> {
        match kind {
            Subject::Thread => &mut self.thread_id,
            Subject::Person => &mut self.person_id,
            Subject::Place => &mut self.place_id,
            Subject::Org => &mut self.org_id,
            Subject::Thing => &mut self.thing_id,
        }
    }

    fn home_count(&self) -> usize {
        Subject::ALL.iter().filter(|k| self.home(**k).is_some()).count()
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct TaskEvent {
    pub id: i64,
    pub task_id: String,
    pub author: String,
    pub kind: String,
    pub body: Value,
    pub chat_id: Option<String>,
    pub created_at: Timestamp,
}

/// Who is writing, and from where. `chat_id` is set when the change came
/// from a chat, so the history can link back to it.
#[derive(Debug, Clone)]
pub struct Writer {
    pub author: Actor,
    pub chat_id: Option<String>,
    /// Set when the write comes from a request's own run. A run may not
    /// create or hand over requests, or one request could start another
    /// without end.
    pub from_request: bool,
}

impl Writer {
    pub fn owner() -> Self {
        Self { author: Actor::Owner, chat_id: None, from_request: false }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListFilter {
    /// `open` (open, active and ready, the default), `closed` (done and
    /// dismissed) or `all`.
    pub status: Option<String>,
    pub assignee: Option<Actor>,
    pub thread_id: Option<String>,
    pub thing_id: Option<String>,
    pub person_id: Option<String>,
    pub place_id: Option<String>,
    pub org_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewTask {
    pub title: String,
    pub notes: Option<String>,
    pub assignee: Option<Actor>,
    pub due_on: Option<NaiveDate>,
    /// Apps older than API version 12 send the planned time as `due_at`.
    #[serde(alias = "due_at")]
    pub planned_at: Option<Timestamp>,
    /// Its home, one at most.
    pub thread_id: Option<String>,
    pub thing_id: Option<String>,
    pub person_id: Option<String>,
    pub place_id: Option<String>,
    pub org_id: Option<String>,
    #[serde(default)]
    pub also_about: Vec<TaskLink>,
    /// Recurrence, as a pair: both or neither.
    pub recur_every: Option<i32>,
    pub recur_unit: Option<String>,
    pub source_url: Option<String>,
    /// How long it takes, in minutes, when the writer says.
    pub duration_minutes: Option<i32>,
    /// Set by the assistant's tool when the number is its own guess. A
    /// request over HTTP is the owner's hand and cannot set it.
    #[serde(skip)]
    pub is_duration_estimated: bool,
}

/// A partial edit. `Some(None)` clears a nullable field; `None` leaves it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskPatch {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub notes: Option<Option<String>>,
    pub assignee: Option<Actor>,
    pub status: Option<Status>,
    #[serde(default, deserialize_with = "double_option")]
    pub due_on: Option<Option<NaiveDate>>,
    /// Apps older than API version 12 send the planned time as `due_at`.
    #[serde(default, deserialize_with = "double_option", alias = "due_at")]
    pub planned_at: Option<Option<Timestamp>>,
    /// Its home. Giving it one new home takes it out of the old one.
    #[serde(default, deserialize_with = "double_option")]
    pub thread_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub thing_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub person_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub place_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub org_id: Option<Option<String>>,
    /// The whole set of what else it is about, replacing the old set.
    pub also_about: Option<Vec<TaskLink>>,
    /// Recurrence, set or cleared as a pair.
    #[serde(default, deserialize_with = "double_option")]
    pub recur_every: Option<Option<i32>>,
    #[serde(default, deserialize_with = "double_option")]
    pub recur_unit: Option<Option<String>>,
    pub sort_order: Option<f64>,
    /// How long it takes, in minutes. A number is the owner's and clears
    /// the estimate flag. Null clears the time.
    #[serde(default, deserialize_with = "double_option")]
    pub duration_minutes: Option<Option<i32>>,
    /// True keeps the task out of the Inbox's Triage section.
    pub is_triaged: Option<bool>,
    /// Only the assistant writes a result, when it marks a request ready.
    #[serde(skip)]
    pub result: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub result_url: Option<Option<String>>,
}

/// Lets a JSON `null` mean "clear" while an absent key means "leave".
fn double_option<'de, T, D>(de: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

pub async fn list_tasks(pool: &PgPool, filter: &ListFilter) -> Result<Vec<Task>> {
    let statuses: &[&str] = match filter.status.as_deref().unwrap_or("open") {
        "open" => &["open", "active", "ready"],
        "closed" => &["done", "dismissed"],
        "all" => &["open", "active", "ready", "done", "dismissed"],
        other => {
            return Err(Error::InvalidInput(format!(
                "unknown status filter '{other}' (open | closed | all)"
            )))
        }
    };
    let statuses: Vec<String> = statuses.iter().map(|s| s.to_string()).collect();
    let sql = format!(
        "SELECT {TASK_COLUMNS}, {RUN_COLUMNS} FROM app_tasks
         WHERE status = ANY($1)
           AND ($2::text IS NULL OR assignee = $2)
           AND ($3::text IS NULL OR thread_id = $3)
           AND ($4::text IS NULL OR thing_id = $4)
           AND ($5::text IS NULL OR person_id = $5)
           AND ($6::text IS NULL OR place_id = $6)
           AND ($7::text IS NULL OR org_id = $7)
         ORDER BY closed_at DESC NULLS FIRST, coalesce(planned_at::date, due_on) ASC NULLS LAST,
                  planned_at ASC NULLS LAST, sort_order ASC, created_at DESC
         LIMIT 1000"
    );
    let mut tasks = sqlx::query_as::<_, Task>(&sql)
        .bind(&statuses)
        .bind(filter.assignee.map(Actor::as_str))
        .bind(&filter.thread_id)
        .bind(&filter.thing_id)
        .bind(&filter.person_id)
        .bind(&filter.place_id)
        .bind(&filter.org_id)
        .fetch_all(pool)
        .await?;
    attach_links(pool, &mut tasks).await?;
    attach_reminders(pool, &mut tasks).await?;
    Ok(tasks)
}

pub async fn get_task(pool: &PgPool, id: &str) -> Result<Task> {
    let sql = format!("SELECT {TASK_COLUMNS}, {RUN_COLUMNS} FROM app_tasks WHERE id = $1");
    let task = sqlx::query_as::<_, Task>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| Error::NotFound(format!("task not found: {id}")))?;
    let mut tasks = vec![task];
    attach_links(pool, &mut tasks).await?;
    attach_reminders(pool, &mut tasks).await?;
    Ok(tasks.remove(0))
}

/// The open tasks on a subject's page: the ones whose home it is, and the
/// ones homed elsewhere that are also about it.
pub async fn open_tasks_about(pool: &PgPool, kind: Subject, id: &str) -> Result<(Vec<Task>, Vec<Task>)> {
    let column = kind.column();
    let order = "ORDER BY coalesce(planned_at::date, due_on) ASC NULLS LAST, planned_at ASC NULLS LAST, sort_order ASC, created_at DESC";
    let open = "status IN ('open', 'active', 'ready')";
    let mut home = sqlx::query_as::<_, Task>(&format!(
        "SELECT {TASK_COLUMNS}, {RUN_COLUMNS} FROM app_tasks WHERE {column} = $1 AND {open} {order}"
    ))
    .bind(id)
    .fetch_all(pool)
    .await?;
    let mut also = sqlx::query_as::<_, Task>(&format!(
        "SELECT {TASK_COLUMNS}, {RUN_COLUMNS} FROM app_tasks
         WHERE id IN (SELECT task_id FROM app_task_links WHERE {column} = $1) AND {open} {order}"
    ))
    .bind(id)
    .fetch_all(pool)
    .await?;
    attach_links(pool, &mut home).await?;
    attach_links(pool, &mut also).await?;
    attach_reminders(pool, &mut home).await?;
    attach_reminders(pool, &mut also).await?;
    Ok((home, also))
}

/// Fill each task's `also_about` from `app_task_links`.
async fn attach_links<'e, E>(executor: E, tasks: &mut [Task]) -> Result<()>
where
    E: sqlx::PgExecutor<'e>,
{
    if tasks.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = tasks.iter().map(|t| t.id.clone()).collect();
    let rows: Vec<(String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as(
            "SELECT task_id, thread_id, person_id, place_id, org_id, thing_id
             FROM app_task_links WHERE task_id = ANY($1) ORDER BY id",
        )
        .bind(&ids)
        .fetch_all(executor)
        .await?;
    let mut by_task: HashMap<String, Vec<TaskLink>> = HashMap::new();
    for (task_id, thread, person, place, org, thing) in rows {
        let target = [
            (Subject::Thread, thread),
            (Subject::Person, person),
            (Subject::Place, place),
            (Subject::Org, org),
            (Subject::Thing, thing),
        ]
        .into_iter()
        .find_map(|(kind, id)| id.map(|id| TaskLink { kind, id }));
        if let Some(link) = target {
            by_task.entry(task_id).or_default().push(link);
        }
    }
    for task in tasks {
        task.also_about = by_task.remove(&task.id).unwrap_or_default();
    }
    Ok(())
}

/// Fill in each task's reminders, earliest first.
async fn attach_reminders<'e, E>(executor: E, tasks: &mut [Task]) -> Result<()>
where
    E: sqlx::PgExecutor<'e>,
{
    if tasks.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = tasks.iter().map(|t| t.id.clone()).collect();
    let rows: Vec<(String, String, Timestamp, Timestamp)> = sqlx::query_as(
        "SELECT task_id, id, remind_at, created_at FROM app_task_reminders
         WHERE task_id = ANY($1) ORDER BY remind_at",
    )
    .bind(&ids)
    .fetch_all(executor)
    .await?;
    let mut by_task: HashMap<String, Vec<TaskReminder>> = HashMap::new();
    for (task_id, id, remind_at, created_at) in rows {
        by_task.entry(task_id).or_default().push(TaskReminder { id, remind_at, created_at });
    }
    for task in tasks {
        task.reminders = by_task.remove(&task.id).unwrap_or_default();
    }
    Ok(())
}

/// Remind the owner of an open task at `remind_at`, which must be still to
/// come. A task takes any number of reminders, and asking twice for the same
/// time keeps one. Returns the task with its reminders.
pub async fn add_reminder(pool: &PgPool, task_id: &str, remind_at: Timestamp) -> Result<Task> {
    let task = get_task(pool, task_id).await?;
    if task.closed_at.is_some() {
        return Err(Error::InvalidInput("a task that is finished or put away takes no reminders".into()));
    }
    // The clock that decides "still to come" is the database's, the same one
    // every later read compares against.
    let ahead: bool = sqlx::query_scalar("SELECT $1 > now()").bind(remind_at).fetch_one(pool).await?;
    if !ahead {
        return Err(Error::InvalidInput("a reminder is for a time still to come".into()));
    }
    let id = generate_id("reminder", &[&uuid::Uuid::new_v4().to_string()]);
    sqlx::query(
        "INSERT INTO app_task_reminders (id, task_id, remind_at) VALUES ($1, $2, $3)
         ON CONFLICT (task_id, remind_at) DO NOTHING",
    )
    .bind(&id)
    .bind(task_id)
    .bind(remind_at)
    .execute(pool)
    .await?;
    get_task(pool, task_id).await
}

/// Take one reminder off a task. Returns the task with the ones that are left.
pub async fn remove_reminder(pool: &PgPool, task_id: &str, reminder_id: &str) -> Result<Task> {
    let removed = sqlx::query("DELETE FROM app_task_reminders WHERE id = $1 AND task_id = $2")
        .bind(reminder_id)
        .bind(task_id)
        .execute(pool)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(Error::NotFound(format!("reminder not found: {reminder_id}")));
    }
    get_task(pool, task_id).await
}

/// Check a set of links and drop repeats and the one naming the task's home.
async fn clean_links(
    tx: &mut Transaction<'_, Postgres>,
    task: &Task,
    links: Vec<TaskLink>,
    known: &[TaskLink],
) -> Result<Vec<TaskLink>> {
    let mut out: Vec<TaskLink> = Vec::with_capacity(links.len());
    for link in links {
        let id = link.id.trim().to_string();
        if id.is_empty() || task.home(link.kind) == Some(id.as_str()) {
            continue;
        }
        let link = TaskLink { kind: link.kind, id };
        if out.contains(&link) {
            continue;
        }
        if !known.contains(&link) {
            require_subject(tx, link.kind, &link.id).await?;
        }
        out.push(link);
    }
    Ok(out)
}

/// Replace a task's links with `links`.
async fn write_links(tx: &mut Transaction<'_, Postgres>, task_id: &str, links: &[TaskLink]) -> Result<()> {
    sqlx::query("DELETE FROM app_task_links WHERE task_id = $1")
        .bind(task_id)
        .execute(&mut **tx)
        .await?;
    for link in links {
        let column = link.kind.column();
        sqlx::query(&format!("INSERT INTO app_task_links (task_id, {column}) VALUES ($1, $2)"))
            .bind(task_id)
            .bind(&link.id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// Create one or more tasks in one transaction: all of them or none.
pub async fn create_tasks(
    pool: &PgPool,
    tasks: Vec<NewTask>,
    origin: Origin,
    writer: &Writer,
) -> Result<Vec<Task>> {
    if tasks.is_empty() {
        return Err(Error::InvalidInput("no tasks to create".into()));
    }
    let mut tx = pool.begin().await?;
    // New tasks go to the top of their group.
    let top: f64 = sqlx::query_scalar("SELECT COALESCE(MIN(sort_order), 0) FROM app_tasks")
        .fetch_one(&mut *tx)
        .await?;

    let mut out = Vec::with_capacity(tasks.len());
    let count = tasks.len();
    for (i, new) in tasks.into_iter().enumerate() {
        let title = clean_title(&new.title)?;
        let due_on = new.due_on;
        let id = generate_id(TASK_PREFIX, &[&uuid::Uuid::new_v4().to_string()]);
        let assignee = new.assignee.unwrap_or(Actor::Owner);
        if assignee == Actor::Assistant && writer.from_request {
            return Err(Error::InvalidInput(
                "a request's run can add tasks for the owner only, not new requests".into(),
            ));
        }
        let next_run_at = (assignee == Actor::Assistant).then(|| queue_time(new.planned_at));
        let thread_id = clean_text(new.thread_id);
        let thing_id = clean_text(new.thing_id);
        let person_id = clean_text(new.person_id);
        let place_id = clean_text(new.place_id);
        let org_id = clean_text(new.org_id);
        let homes = [
            (Subject::Thread, &thread_id),
            (Subject::Thing, &thing_id),
            (Subject::Person, &person_id),
            (Subject::Place, &place_id),
            (Subject::Org, &org_id),
        ];
        if homes.iter().filter(|(_, id)| id.is_some()).count() > 1 {
            return Err(one_home());
        }
        for (kind, id) in homes {
            if let Some(id) = id {
                require_subject(&mut tx, kind, id).await?;
            }
        }
        let (recur_every, recur_unit) = clean_recurrence(new.recur_every, new.recur_unit)?;
        if recur_every.is_some() && assignee == Actor::Assistant {
            return Err(requests_run_once());
        }
        let duration_minutes = clean_duration(new.duration_minutes)?;
        // Keep the order they were given: the first ends up on top.
        let sort_order = top - (count - i) as f64;
        let sql = format!(
            "INSERT INTO app_tasks (id, title, notes, assignee, due_on, planned_at, thread_id,
                                    origin, source_url, sort_order, next_run_at,
                                    thing_id, recur_every, recur_unit,
                                    person_id, place_id, org_id,
                                    duration_minutes, is_duration_estimated)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                     $18, $19)
             RETURNING {TASK_COLUMNS}"
        );
        let mut task = sqlx::query_as::<_, Task>(&sql)
            .bind(&id)
            .bind(&title)
            .bind(clean_text(new.notes))
            .bind(assignee.as_str())
            .bind(due_on)
            .bind(new.planned_at)
            .bind(&thread_id)
            .bind(origin.as_str())
            .bind(clean_text(new.source_url))
            .bind(sort_order)
            .bind(next_run_at)
            .bind(&thing_id)
            .bind(recur_every)
            .bind(&recur_unit)
            .bind(&person_id)
            .bind(&place_id)
            .bind(&org_id)
            .bind(duration_minutes)
            .bind(duration_minutes.is_some() && new.is_duration_estimated)
            .fetch_one(&mut *tx)
            .await?;
        task.also_about = clean_links(&mut tx, &task, new.also_about, &[]).await?;
        write_links(&mut tx, &task.id, &task.also_about).await?;
        append_event(&mut tx, &task.id, writer, "created", json!({ "title": title })).await?;
        out.push(task);
    }
    tx.commit().await?;
    Ok(out)
}

pub async fn update_task(
    pool: &PgPool,
    id: &str,
    patch: TaskPatch,
    writer: &Writer,
) -> Result<Task> {
    let mut tx = pool.begin().await?;
    let sql = format!("SELECT {TASK_COLUMNS} FROM app_tasks WHERE id = $1 FOR UPDATE");
    let before = sqlx::query_as::<_, Task>(&sql)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::NotFound(format!("task not found: {id}")))?;
    let before = {
        let mut one = vec![before];
        attach_links(&mut *tx, &mut one).await?;
        attach_reminders(&mut *tx, &mut one).await?;
        one.remove(0)
    };

    // A row that stands for an applet is the assistant's for good, and no
    // status ends it: its applet is turned off or deleted. Opening it again
    // is the one status change.
    if before.applet_id.is_some() {
        if patch.assignee.is_some_and(|a| a != Actor::Assistant) {
            return Err(Error::InvalidInput(
                "a task that repeats stays with the assistant. Turn it off or delete it from its page.".into(),
            ));
        }
        if patch.status.is_some_and(|s| s != Status::Open) {
            return Err(Error::InvalidInput(
                "a task that repeats has no end to mark. Turn it off or delete it from its page.".into(),
            ));
        }
        // A closed row is closed because its task has no more runs. Opening
        // it by hand would leave an open row nothing can end; it opens again
        // by itself when the task is given a schedule again.
        if patch.status == Some(Status::Open) && before.closed_at.is_some() {
            return Err(Error::InvalidInput(
                "this task has finished. Give it a schedule again from its options and it opens by itself.".into(),
            ));
        }
        // The row is named after its applet, and the next run would put the
        // applet's name back.
        if patch.title.as_deref().is_some_and(|t| !clean_title(t).is_ok_and(|c| c == before.title)) {
            return Err(Error::InvalidInput(
                "a task that repeats is named by what was set up. Rename it from its options.".into(),
            ));
        }
    }

    // Handing over a request that is open but not queued (one from before
    // requests ran on their own) is how the owner starts it.
    let start = patch.assignee == Some(Actor::Assistant) && before.is_queued() && before.next_run_at.is_none();
    let mut next = before.clone();
    if let Some(title) = &patch.title {
        next.title = clean_title(title)?;
    }
    if let Some(notes) = patch.notes {
        next.notes = clean_text(notes);
    }
    if let Some(assignee) = patch.assignee {
        if assignee == Actor::Assistant && writer.from_request && before.assignee != "assistant" {
            return Err(Error::InvalidInput(
                "a request's run cannot hand a task to the assistant".into(),
            ));
        }
        next.assignee = assignee.as_str().into();
    }
    // The deadline and the planned time are set apart: one never moves the other.
    if let Some(planned_at) = patch.planned_at {
        next.planned_at = planned_at;
    }
    if let Some(due_on) = patch.due_on {
        next.due_on = due_on;
    }
    let home_patches = [
        (Subject::Thread, patch.thread_id),
        (Subject::Thing, patch.thing_id),
        (Subject::Person, patch.person_id),
        (Subject::Place, patch.place_id),
        (Subject::Org, patch.org_id),
    ];
    let mut moved_to = Vec::new();
    for (kind, value) in home_patches {
        if let Some(value) = value {
            let value = clean_text(value);
            if value.is_some() {
                moved_to.push(kind);
            }
            *next.home_slot(kind) = value;
        }
    }
    // One new home replaces the old one. Two at once is a mistake.
    if next.home_count() > 1 {
        match moved_to.as_slice() {
            [only] => {
                for kind in Subject::ALL.into_iter().filter(|k| k != only) {
                    *next.home_slot(kind) = None;
                }
            }
            _ => return Err(one_home()),
        }
    }
    for kind in Subject::ALL {
        if let Some(home) = next.home(kind).filter(|h| before.home(kind) != Some(*h)) {
            let home = home.to_string();
            require_subject(&mut tx, kind, &home).await?;
        }
    }
    let links = patch.also_about.unwrap_or_else(|| before.also_about.clone());
    next.also_about = clean_links(&mut tx, &next, links, &before.also_about).await?;
    if patch.recur_every.is_some() || patch.recur_unit.is_some() {
        let every = patch.recur_every.unwrap_or(before.recur_every);
        let unit = patch.recur_unit.clone().unwrap_or_else(|| before.recur_unit.clone());
        (next.recur_every, next.recur_unit) = clean_recurrence(every, unit)?;
    }
    if let Some(sort_order) = patch.sort_order {
        next.sort_order = sort_order;
    }
    if let Some(minutes) = patch.duration_minutes {
        next.duration_minutes = clean_duration(minutes)?;
        next.is_duration_estimated = false;
    }
    if let Some(is_triaged) = patch.is_triaged {
        next.is_triaged = is_triaged;
    }
    if let Some(status) = patch.status {
        check_status(status, &before, patch.result.as_deref(), writer)?;
        next.status = status.as_str().into();
        next.closed_at = match (status.is_closed(), before.closed_at) {
            (true, Some(at)) => Some(at),
            (true, None) => Some(Timestamp::now()),
            (false, _) => None,
        };
    }

    if let Some(result) = &patch.result {
        next.result = clean_text(Some(result.clone()));
    }
    if let Some(result_url) = patch.result_url {
        next.result_url = clean_text(result_url);
    }
    // A result waits for the owner only while the task is the assistant's.
    // Taking a task back makes it an ordinary open task of the owner's, so
    // its result stops waiting to be accepted.
    if before.assignee == "assistant" && next.assignee == "owner" && next.status == "ready" {
        next.status = Status::Open.as_str().into();
    }
    if next.recur_every.is_some() && next.assignee == "assistant" {
        return Err(requests_run_once());
    }
    // A request queues when a write leaves it open and it was not already
    // waiting on the same time. A request that is not open never runs.
    if next.is_queued() {
        if !before.is_queued() || before.planned_at != next.planned_at || start {
            next.next_run_at = Some(queue_time(next.planned_at));
            next.attempts = 0;
        }
    } else {
        next.next_run_at = None;
    }

    let changes = edited_fields(&before, &next);
    let status_changed = before.status != next.status;
    let quiet_change = before.sort_order != next.sort_order
        || before.duration_minutes != next.duration_minutes
        || before.is_duration_estimated != next.is_duration_estimated
        || before.is_triaged != next.is_triaged
        || before.result != next.result
        || before.next_run_at != next.next_run_at;
    if changes.is_empty() && !status_changed && !quiet_change {
        tx.commit().await?;
        return Ok(before);
    }

    let sql = format!(
        "UPDATE app_tasks
         SET title = $2, notes = $3, assignee = $4, status = $5, due_on = $6, planned_at = $7,
             thread_id = $8, sort_order = $9, closed_at = $10, result = $11,
             result_url = $12, next_run_at = $13, attempts = $14,
             thing_id = $15, recur_every = $16, recur_unit = $17,
             person_id = $18, place_id = $19, org_id = $20,
             duration_minutes = $21, is_duration_estimated = $22, is_triaged = $23,
             updated_at = now()
         WHERE id = $1
         RETURNING {TASK_COLUMNS}"
    );
    let mut task = sqlx::query_as::<_, Task>(&sql)
        .bind(id)
        .bind(&next.title)
        .bind(&next.notes)
        .bind(&next.assignee)
        .bind(&next.status)
        .bind(next.due_on)
        .bind(next.planned_at)
        .bind(&next.thread_id)
        .bind(next.sort_order)
        .bind(next.closed_at)
        .bind(&next.result)
        .bind(&next.result_url)
        .bind(next.next_run_at)
        .bind(next.attempts)
        .bind(&next.thing_id)
        .bind(next.recur_every)
        .bind(&next.recur_unit)
        .bind(&next.person_id)
        .bind(&next.place_id)
        .bind(&next.org_id)
        .bind(next.duration_minutes)
        .bind(next.is_duration_estimated)
        .bind(next.is_triaged)
        .fetch_one(&mut *tx)
        .await?;
    if next.also_about != before.also_about {
        write_links(&mut tx, id, &next.also_about).await?;
    }
    task.also_about = next.also_about.clone();
    task.reminders = before.reminders.clone();

    // Finishing a recurring task opens the next occurrence. Dismissing one
    // ends the recurrence. Reopening a finished one takes back the occurrence
    // that finishing it opened, so undo leaves one task and not two.
    if status_changed && next.status == "done" {
        open_next_occurrence(&mut tx, pool, &task, writer).await?;
    } else if status_changed && before.status == "done" {
        take_back_next_occurrence(&mut tx, id).await?;
    }

    // Reordering and queueing alone are not history. A result shows in the
    // status event that marks the request ready.
    if !changes.is_empty() && !extend_description_edit(&mut tx, id, writer, &changes).await? {
        append_event(&mut tx, id, writer, "edited", Value::Object(changes)).await?;
    }
    if status_changed {
        append_event(
            &mut tx,
            id,
            writer,
            "status",
            json!({ "from": before.status, "to": next.status }),
        )
        .await?;
    }
    tx.commit().await?;
    // Read back with the run columns, so the list keeps showing where the
    // request ran after the owner edits it.
    if task.chat_id.is_some() {
        return get_task(pool, id).await;
    }
    Ok(task)
}

/// The status changes only some writers may make. `ready` belongs to the
/// assistant and always carries a result. The assistant never closes its own
/// request as done: it marks it ready, and the owner accepts it.
fn check_status(status: Status, before: &Task, result: Option<&str>, writer: &Writer) -> Result<()> {
    let request = before.assignee == "assistant";
    match status {
        Status::Ready if writer.author != Actor::Assistant || !request => Err(Error::InvalidInput(
            "only the assistant marks a request ready".into(),
        )),
        Status::Ready if result.map_or(true, |r| r.trim().is_empty()) => {
            Err(Error::InvalidInput("marking a request ready needs a `result`".into()))
        }
        Status::Done if writer.author == Actor::Assistant && request => Err(Error::InvalidInput(
            "mark the request ready with a result; the owner closes it".into(),
        )),
        _ => Ok(()),
    }
}

fn one_home() -> Error {
    Error::InvalidInput(
        "a task has one home: a thread, person, place, organization or thing. Pick one.".into(),
    )
}

fn requests_run_once() -> Error {
    Error::InvalidInput(
        "a recurring task stays with the owner. Clear its recurrence to hand it to the assistant."
            .into(),
    )
}

async fn require_subject(tx: &mut Transaction<'_, Postgres>, kind: Subject, id: &str) -> Result<()> {
    let found: Option<String> = sqlx::query_scalar(kind.exists_sql())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    found.map(|_| ()).ok_or_else(|| Error::NotFound(format!("No {}: {id}", kind.noun())))
}

/// A recurrence as a checked pair, or none.
fn clean_recurrence(
    every: Option<i32>,
    unit: Option<String>,
) -> Result<(Option<i32>, Option<String>)> {
    let unit = unit.map(|u| u.trim().to_lowercase()).filter(|u| !u.is_empty());
    match (every, unit) {
        (None, None) => Ok((None, None)),
        (Some(every), Some(unit)) => {
            if !RECUR_UNITS.contains(&unit.as_str()) {
                return Err(Error::InvalidInput(
                    "a task recurs in days, weeks, months or years".into(),
                ));
            }
            if !(1..=999).contains(&every) {
                return Err(Error::InvalidInput(
                    "a task recurs every 1 to 999 days, weeks, months or years".into(),
                ));
            }
            Ok((Some(every), Some(unit)))
        }
        _ => Err(Error::InvalidInput(
            "a recurrence needs both `recur_every` and `recur_unit`".into(),
        )),
    }
}

/// The day a recurring task comes back: `every` units after the day it was
/// finished. A month that lacks the day (January 31 plus one month) gives
/// that month's last day.
fn next_due(done_on: NaiveDate, every: i32, unit: &str) -> Option<NaiveDate> {
    let n = u32::try_from(every).ok()?;
    match unit {
        "day" => done_on.checked_add_days(chrono::Days::new(n.into())),
        "week" => done_on.checked_add_days(chrono::Days::new(u64::from(n) * 7)),
        "month" => done_on.checked_add_months(chrono::Months::new(n)),
        "year" => done_on.checked_add_months(chrono::Months::new(n.checked_mul(12)?)),
        _ => None,
    }
}

/// Open the occurrence after a recurring task that was just finished: the
/// same task, due `recur_every` `recur_unit`s after the owner's today. A
/// date with a time recurs as a date only. Nothing happens for a task that
/// does not recur, or when the occurrence after it is already open (the
/// owner reopened this one, changed the next, and finished this one again).
async fn open_next_occurrence(
    tx: &mut Transaction<'_, Postgres>,
    pool: &PgPool,
    done: &Task,
    writer: &Writer,
) -> Result<()> {
    let (Some(every), Some(unit)) = (done.recur_every, done.recur_unit.as_deref()) else {
        return Ok(());
    };
    let open: Option<String> = sqlx::query_scalar(
        "SELECT id FROM app_tasks
         WHERE recurred_from_id = $1 AND status IN ('open', 'active') LIMIT 1",
    )
    .bind(&done.id)
    .fetch_optional(&mut **tx)
    .await?;
    if open.is_some() {
        return Ok(());
    }
    let done_on = crate::timezone::home_today(pool).await;
    let due_on = next_due(done_on, every, unit)
        .ok_or_else(|| Error::InvalidInput("that recurrence runs past the calendar".into()))?;
    let id = generate_id(TASK_PREFIX, &[&uuid::Uuid::new_v4().to_string()]);
    sqlx::query(
        "INSERT INTO app_tasks (id, title, notes, assignee, due_on, thread_id, thing_id,
                                recur_every, recur_unit, recurred_from_id, origin, sort_order,
                                person_id, place_id, org_id,
                                duration_minutes, is_duration_estimated)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)",
    )
    .bind(&id)
    .bind(&done.title)
    .bind(&done.notes)
    .bind(&done.assignee)
    .bind(due_on)
    .bind(&done.thread_id)
    .bind(&done.thing_id)
    .bind(every)
    .bind(unit)
    .bind(&done.id)
    .bind(&done.origin)
    .bind(done.sort_order)
    .bind(&done.person_id)
    .bind(&done.place_id)
    .bind(&done.org_id)
    .bind(done.duration_minutes)
    .bind(done.is_duration_estimated)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO app_task_links (task_id, thread_id, person_id, place_id, org_id, thing_id)
         SELECT $1, thread_id, person_id, place_id, org_id, thing_id
         FROM app_task_links WHERE task_id = $2 ORDER BY id",
    )
    .bind(&id)
    .bind(&done.id)
    .execute(&mut **tx)
    .await?;
    append_event(
        tx,
        &id,
        writer,
        "created",
        json!({ "title": done.title, "recurred_from": done.id }),
    )
    .await?;
    Ok(())
}

/// Undo `open_next_occurrence` when a finished task is reopened: remove the
/// occurrence after it if nobody has touched that one. This is the one place
/// a task row is deleted, and it deletes only a row the same click created.
/// An occurrence that was edited, noted, worked or closed stays.
async fn take_back_next_occurrence(tx: &mut Transaction<'_, Postgres>, id: &str) -> Result<()> {
    sqlx::query(
        "DELETE FROM app_tasks
         WHERE recurred_from_id = $1 AND status = 'open' AND updated_at = created_at",
    )
    .bind(id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// When a newly queued request may run: at its planned time when it has one
/// still ahead, otherwise now. A due day says when the owner wants the
/// answer, not when to start.
fn queue_time(planned_at: Option<Timestamp>) -> Timestamp {
    let now = Timestamp::now();
    planned_at.filter(|at| *at > now).unwrap_or(now)
}

// ── the request worker's writes ─────────────────────────────────────────────

/// Take the next request that is due to run and mark it active, or `None`
/// when nothing is due. `SKIP LOCKED` keeps two workers from taking the same
/// request, though the box runs one.
pub async fn claim_next_request(pool: &PgPool) -> Result<Option<Task>> {
    let mut tx = pool.begin().await?;
    let sql = format!(
        "UPDATE app_tasks SET status = 'active', next_run_at = NULL, updated_at = now()
         WHERE id = (
             SELECT id FROM app_tasks
             WHERE assignee = 'assistant' AND status = 'open' AND next_run_at <= now()
               AND applet_id IS NULL
             ORDER BY next_run_at
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING {TASK_COLUMNS}"
    );
    let Some(task) = sqlx::query_as::<_, Task>(&sql).fetch_optional(&mut *tx).await? else {
        tx.commit().await?;
        return Ok(None);
    };
    let writer = Writer { author: Actor::Assistant, chat_id: task.chat_id.clone(), from_request: true };
    append_event(&mut tx, &task.id, &writer, "status", json!({ "from": "open", "to": "active" })).await?;
    tx.commit().await?;
    Ok(Some(task))
}

/// Give a request its work chat on its first run.
pub async fn set_request_chat(pool: &PgPool, id: &str, chat_id: &str) -> Result<()> {
    sqlx::query("UPDATE app_tasks SET chat_id = $2 WHERE id = $1")
        .bind(id)
        .bind(chat_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// End a run with its answer: the request becomes ready with `result`. When
/// the owner changed the request during the run (dismissed it, took it back),
/// their change stands and the answer is only noted. When the run already
/// marked it ready through `update_task`, that result stands.
pub async fn finish_request_run(pool: &PgPool, id: &str, result: &str, writer: &Writer) -> Result<Task> {
    let current = get_task(pool, id).await?;
    if current.status == "active" && current.assignee == "assistant" {
        let patch = TaskPatch {
            status: Some(Status::Ready),
            result: Some(result.to_string()),
            ..Default::default()
        };
        let task = update_task(pool, id, patch, writer).await?;
        sqlx::query("UPDATE app_tasks SET attempts = 0 WHERE id = $1")
            .bind(id)
            .execute(pool)
            .await?;
        return Ok(task);
    }
    // A request the run gave back already says why in its history; the
    // run's closing words would only repeat it.
    if current.status != "ready" && !given_back_last(pool, id).await? {
        add_note(pool, id, result, writer).await?;
    }
    get_task(pool, id).await
}

/// Whether the newest entry in a task's history is the assistant giving it back.
async fn given_back_last(pool: &PgPool, id: &str) -> Result<bool> {
    let given_back: Option<bool> = sqlx::query_scalar(
        "SELECT kind = 'note' AND COALESCE((body->>'given_back')::boolean, false)
         FROM app_task_events WHERE task_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    // absent-ok: a task with no history has nothing given back; a failed
    // query already returned through `?` above.
    Ok(given_back.unwrap_or(false))
}

/// The assistant hands a request it cannot do back to the owner, from inside
/// the request's own run: an errand in person, a call only they can make.
/// The task becomes the owner's again and opens, out of the queue, and its
/// history says why in the assistant's words. A task that repeats is never
/// given back, since it belongs to the site that runs it.
pub async fn give_back_request(pool: &PgPool, id: &str, reason: &str, writer: &Writer) -> Result<Task> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::InvalidInput("say in one sentence why the owner has to do this".into()));
    }
    let mut tx = pool.begin().await?;
    let sql = format!(
        "UPDATE app_tasks
         SET assignee = 'owner', status = 'open', next_run_at = NULL, attempts = 0, updated_at = now()
         WHERE id = $1 AND assignee = 'assistant' AND status = 'active' AND applet_id IS NULL
         RETURNING {TASK_COLUMNS}"
    );
    let Some(task) = sqlx::query_as::<_, Task>(&sql).bind(id).fetch_optional(&mut *tx).await? else {
        return Err(Error::InvalidInput(
            "only a request the assistant is working on now can be given back".into(),
        ));
    };
    // One entry says it all: the task is the owner's again, open, and why.
    // It is a note marked `given_back`, so the history shows it as such.
    append_event(&mut tx, id, writer, "note", json!({ "text": reason, "given_back": true })).await?;
    tx.commit().await?;
    get_task(pool, &task.id).await
}

/// End a run that failed. The request goes back in the queue after a
/// backoff, or, once it has failed `MAX_ATTEMPTS` times in a row, comes back
/// to the owner as ready with what went wrong.
pub async fn fail_request_run(pool: &PgPool, id: &str, error: &str, writer: &Writer) -> Result<Task> {
    let current = get_task(pool, id).await?;
    if current.status != "active" || current.assignee != "assistant" {
        return Ok(current);
    }
    let attempts = current.attempts + 1;
    if attempts >= MAX_ATTEMPTS {
        let result = format!(
            "I couldn't finish this. The last attempt failed with: {error}\n\n\
             Reply to try again, or check the model settings if this keeps happening."
        );
        let task = finish_request_run(pool, id, &result, writer).await?;
        sqlx::query("UPDATE app_tasks SET attempts = $2 WHERE id = $1")
            .bind(id)
            .bind(attempts)
            .execute(pool)
            .await?;
        return Ok(task);
    }

    let mut tx = pool.begin().await?;
    // 5 minutes, then 20: long enough for a provider outage to pass.
    let backoff_minutes = 5 * i64::from(attempts).pow(2);
    let sql = format!(
        "UPDATE app_tasks
         SET status = 'open', attempts = $2,
             next_run_at = now() + make_interval(mins => $3), updated_at = now()
         WHERE id = $1
         RETURNING {TASK_COLUMNS}"
    );
    let task = sqlx::query_as::<_, Task>(&sql)
        .bind(id)
        .bind(attempts)
        .bind(backoff_minutes as i32)
        .fetch_one(&mut *tx)
        .await?;
    append_event(&mut tx, id, writer, "note", json!({ "text": format!("This run failed: {error}") })).await?;
    append_event(&mut tx, id, writer, "status", json!({ "from": "active", "to": "open" })).await?;
    tx.commit().await?;
    Ok(task)
}

/// Requests left active when the server stopped mid-run go back in the
/// queue. Only requests with a work chat are the worker's; a chat may have
/// marked another request active and still be working on it.
pub async fn requeue_interrupted_requests(pool: &PgPool) -> Result<u64> {
    let done = sqlx::query(
        "UPDATE app_tasks SET status = 'open', next_run_at = now(), updated_at = now()
         WHERE assignee = 'assistant' AND status = 'active' AND chat_id IS NOT NULL
           AND applet_id IS NULL",
    )
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

// ---- A task that repeats ----------------------------------------------------
//
// "Write my week in review every Sunday" is an applet with a prompt and a
// trigger, and the applet runner keeps running it: tasks cannot start on a
// clock time or on new data, and have no memory, tables or limit of their
// own. One row here stands for the whole of it, so it sits in the task list
// beside the owner's own tasks. Its `applet_id` names the applet.
//
// The row is never a request to the worker. Its `next_run_at` stays null,
// `is_queued` is false for it, and `claim_next_request` skips it. Each run's
// result replaces the last, so a task ignored for a week is still one row.
// Opening it clears it, and nothing has to be accepted.

/// Open the row that stands for an applet, or return the one it has. A setup
/// that renamed the applet renames the task. `thread_id` is the row's home
/// when it is first opened and is left alone after that.
pub async fn open_standing_task(
    pool: &PgPool,
    applet_id: &str,
    title: &str,
    notes: Option<&str>,
    thread_id: Option<&str>,
) -> Result<Task> {
    let title = clean_title(title)?;
    let notes = clean_text(notes.map(str::to_string));
    let mut tx = pool.begin().await?;
    // A thread that has been deleted is no home. The row opens without one.
    let thread_id: Option<String> = match thread_id {
        Some(id) => sqlx::query_scalar(Subject::Thread.exists_sql())
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?,
        None => None,
    };
    let top: f64 = sqlx::query_scalar("SELECT COALESCE(MIN(sort_order), 0) FROM app_tasks")
        .fetch_one(&mut *tx)
        .await?;
    let id = generate_id(TASK_PREFIX, &[&uuid::Uuid::new_v4().to_string()]);
    let sql = format!(
        "INSERT INTO app_tasks (id, title, notes, assignee, origin, sort_order, thread_id, applet_id)
         VALUES ($1, $2, $3, 'assistant', 'assistant', $4, $5, $6)
         ON CONFLICT (applet_id) WHERE applet_id IS NOT NULL DO NOTHING
         RETURNING {TASK_COLUMNS}"
    );
    let made = sqlx::query_as::<_, Task>(&sql)
        .bind(&id)
        .bind(&title)
        .bind(&notes)
        .bind(top - 1.0)
        .bind(thread_id)
        .bind(applet_id)
        .fetch_optional(&mut *tx)
        .await?;
    let task = match made {
        Some(task) => {
            let writer = Writer { author: Actor::Assistant, chat_id: None, from_request: false };
            append_event(&mut tx, &task.id, &writer, "created", json!({ "title": title })).await?;
            task
        }
        None => {
            // The row is named after its applet. Its notes are the owner's
            // once the row exists, so they are left alone. A row that was
            // closed when its applet finished opens again.
            let sql = format!(
                "UPDATE app_tasks
                 SET title = $2,
                     status = CASE WHEN status = 'done' THEN 'open' ELSE status END,
                     closed_at = CASE WHEN status = 'done' THEN NULL ELSE closed_at END,
                     updated_at = CASE WHEN title = $2 AND status <> 'done' THEN updated_at ELSE now() END
                 WHERE applet_id = $1
                 RETURNING {TASK_COLUMNS}"
            );
            sqlx::query_as::<_, Task>(&sql)
                .bind(applet_id)
                .bind(&title)
                .fetch_one(&mut *tx)
                .await?
        }
    };
    tx.commit().await?;
    Ok(task)
}

/// The id of the row that stands for an applet, when it has one.
pub async fn standing_task_id(pool: &PgPool, applet_id: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT id FROM app_tasks WHERE applet_id = $1")
        .bind(applet_id)
        .fetch_optional(pool)
        .await?)
}

/// The applet behind a row finished, lost its schedule or gained a view, so
/// the row has nothing more to wait for. It closes as done and keeps its last
/// result. A row with a result the owner has not opened stays as it is, and
/// closes when they open it (`repeating_tasks::settle`).
pub async fn close_standing_task(pool: &PgPool, applet_id: &str) -> Result<()> {
    sqlx::query(
        "UPDATE app_tasks SET status = 'done', closed_at = now(), updated_at = now()
         WHERE applet_id = $1 AND status = 'open'",
    )
    .bind(applet_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// A run of the applet finished with something to read. Its result replaces
/// the one the row had. When `new` is true the row waits as `ready` until the
/// owner opens it; a run the owner started themselves is not new to them, so
/// the row keeps its status. False when the applet has no row, or its row is
/// closed.
pub async fn file_standing_result(
    pool: &PgPool,
    applet_id: &str,
    result: &str,
    result_url: Option<&str>,
    new: bool,
) -> Result<bool> {
    let Some(result) = clean_text(Some(result.to_string())) else {
        return Ok(false);
    };
    let filed = sqlx::query(
        "UPDATE app_tasks
         SET result = $2, result_url = $3,
             status = CASE WHEN $4 THEN 'ready' ELSE status END, updated_at = now()
         WHERE applet_id = $1 AND status IN ('open', 'active', 'ready')",
    )
    .bind(applet_id)
    .bind(result)
    .bind(result_url)
    .bind(new)
    .execute(pool)
    .await?;
    Ok(filed.rows_affected() > 0)
}

/// The owner opened a task that repeats, which is all its result asks of
/// them. It goes back to `open` and keeps the result. Any other task is
/// returned as it is.
pub async fn mark_standing_seen(pool: &PgPool, id: &str) -> Result<Task> {
    sqlx::query("UPDATE app_tasks SET status = 'open' WHERE id = $1 AND applet_id IS NOT NULL AND status = 'ready'")
        .bind(id)
        .execute(pool)
        .await?;
    get_task(pool, id).await
}

pub async fn add_note(pool: &PgPool, id: &str, text: &str, writer: &Writer) -> Result<TaskEvent> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::InvalidInput("a note needs some text".into()));
    }
    let mut tx = pool.begin().await?;
    let touched = sqlx::query("UPDATE app_tasks SET updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if touched.rows_affected() == 0 {
        return Err(Error::NotFound(format!("task not found: {id}")));
    }
    let event = append_event(&mut tx, id, writer, "note", json!({ "text": text })).await?;
    tx.commit().await?;
    Ok(event)
}

pub async fn list_events(pool: &PgPool, id: &str) -> Result<Vec<TaskEvent>> {
    Ok(sqlx::query_as::<_, TaskEvent>(
        "SELECT id, task_id, author, kind, body, chat_id, created_at
         FROM app_task_events WHERE task_id = $1
         ORDER BY created_at ASC, id ASC",
    )
    .bind(id)
    .fetch_all(pool)
    .await?)
}

async fn append_event(
    tx: &mut Transaction<'_, Postgres>,
    task_id: &str,
    writer: &Writer,
    kind: &str,
    body: Value,
) -> Result<TaskEvent> {
    Ok(sqlx::query_as::<_, TaskEvent>(
        "INSERT INTO app_task_events (task_id, author, kind, body, chat_id)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING id, task_id, author, kind, body, chat_id, created_at",
    )
    .bind(task_id)
    .bind(writer.author.as_str())
    .bind(kind)
    .bind(body)
    .bind(&writer.chat_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// A description is saved as it is written, every few seconds. To the person
/// a run of those saves is one edit. So when the task's newest event is this
/// writer's own description edit from the last ten minutes, that event takes
/// the new text and the new time, and no second line is written. Answers
/// whether it did.
async fn extend_description_edit(
    tx: &mut Transaction<'_, Postgres>,
    task_id: &str,
    writer: &Writer,
    changes: &Map<String, Value>,
) -> Result<bool> {
    if changes.len() != 1 || !changes.contains_key("notes") {
        return Ok(false);
    }
    let extended = sqlx::query(
        "UPDATE app_task_events
         SET body = $3, created_at = now()
         WHERE id = (SELECT id FROM app_task_events WHERE task_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1)
           AND author = $2
           AND chat_id IS NOT DISTINCT FROM $4
           AND kind = 'edited'
           AND body ? 'notes'
           AND (SELECT count(*) FROM jsonb_object_keys(body)) = 1
           AND created_at > now() - interval '10 minutes'",
    )
    .bind(task_id)
    .bind(writer.author.as_str())
    .bind(Value::Object(changes.clone()))
    .bind(&writer.chat_id)
    .execute(&mut **tx)
    .await?;
    Ok(extended.rows_affected() > 0)
}

/// The fields an edit changed, each with its new value, for the history.
fn edited_fields(before: &Task, after: &Task) -> Map<String, Value> {
    let mut out = Map::new();
    let mut put = |key: &str, a: Value, b: Value| {
        if a != b {
            out.insert(key.into(), b);
        }
    };
    put("title", json!(before.title), json!(after.title));
    put("notes", json!(before.notes), json!(after.notes));
    put("assignee", json!(before.assignee), json!(after.assignee));
    put("due_on", json!(before.due_on), json!(after.due_on));
    put("planned_at", json!(before.planned_at), json!(after.planned_at));
    put("thread_id", json!(before.thread_id), json!(after.thread_id));
    put("thing_id", json!(before.thing_id), json!(after.thing_id));
    put("person_id", json!(before.person_id), json!(after.person_id));
    put("place_id", json!(before.place_id), json!(after.place_id));
    put("org_id", json!(before.org_id), json!(after.org_id));
    put("also_about", json!(before.also_about), json!(after.also_about));
    put("recur_every", json!(before.recur_every), json!(after.recur_every));
    put("recur_unit", json!(before.recur_unit), json!(after.recur_unit));
    put("result_url", json!(before.result_url), json!(after.result_url));
    out
}

/// The shortest and longest time the server will estimate for a task.
const ESTIMATE_MINUTES: std::ops::RangeInclusive<i32> = 5..=480;

/// Your server's estimate of how long a task takes, written onto a task of
/// the owner's that was made without a time. It is one call to the Lite
/// slot with the task's title and notes, and the row is marked as an
/// estimate. Nothing is written when the owner has turned estimates off,
/// when the task has a time by the time the model answers, or when the
/// model cannot tell. Returns the minutes it wrote.
pub async fn estimate_duration(pool: &PgPool, task_id: &str) -> Result<Option<i32>> {
    // The first migration makes the profile's one row, so it is always there.
    let on: bool = sqlx::query_scalar("SELECT is_estimating_task_time FROM app_assistant_profile LIMIT 1")
        .fetch_one(pool)
        .await?;
    if !on {
        return Ok(None);
    }
    let task: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT title, notes FROM app_tasks
         WHERE id = $1 AND duration_minutes IS NULL AND assignee = 'owner' AND status = 'open'",
    )
    .bind(task_id)
    .fetch_optional(pool)
    .await?;
    let Some((title, notes)) = task else {
        return Ok(None);
    };
    let answer = crate::virtues_api::completion::system_completion(
        pool,
        virtues_registry::models::ModelSlot::Lite,
        "task_duration",
        "",
        &duration_prompt(&title, notes.as_deref()),
        crate::virtues_api::request::Thinking::Off,
        0.2,
    )
    .await?;
    let Some(minutes) = read_minutes(&answer) else {
        return Ok(None);
    };
    // Only onto a task that still has no time: the owner may have set one
    // while the model answered.
    let written = sqlx::query(
        "UPDATE app_tasks SET duration_minutes = $2, is_duration_estimated = true
         WHERE id = $1 AND duration_minutes IS NULL",
    )
    .bind(task_id)
    .bind(minutes)
    .execute(pool)
    .await?;
    Ok((written.rows_affected() > 0).then_some(minutes))
}

/// Estimate each of these tasks that has no time, in the background. A
/// failed estimate is logged and the task keeps no time.
pub fn estimate_durations_later(pool: &PgPool, tasks: &[Task]) {
    for task in tasks.iter().filter(|t| t.duration_minutes.is_none() && t.assignee == "owner") {
        let pool = pool.clone();
        let id = task.id.clone();
        tokio::spawn(async move {
            if let Err(e) = estimate_duration(&pool, &id).await {
                tracing::warn!(task_id = %id, error = %e, "could not estimate how long a task takes");
            }
        });
    }
}

fn duration_prompt(title: &str, notes: Option<&str>) -> String {
    let notes = notes.map(|n| format!("\nNotes: {n}")).unwrap_or_default();
    format!(
        "How many minutes does this to-do take one person to do, start to finish?\n\n\
         To-do: {title}{notes}\n\n\
         Answer with one whole number of minutes and nothing else. \
         If the to-do does not say enough to tell, answer 0."
    )
}

/// The minutes in the model's answer: its first whole number, held to what
/// an estimate may be. Zero or no number means the model could not tell.
fn read_minutes(answer: &str) -> Option<i32> {
    let digits: String = answer.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    let minutes: i32 = digits.parse().ok()?;
    (minutes > 0).then(|| minutes.clamp(*ESTIMATE_MINUTES.start(), *ESTIMATE_MINUTES.end()))
}

/// The longest a task may be said to take: a week of minutes.
const LONGEST_DURATION_MINUTES: i32 = 7 * 24 * 60;

/// A task's time in whole minutes, from one to a week. None is no time.
fn clean_duration(minutes: Option<i32>) -> Result<Option<i32>> {
    match minutes {
        Some(m) if !(1..=LONGEST_DURATION_MINUTES).contains(&m) => {
            Err(Error::InvalidInput("a task's time is between one minute and a week".into()))
        }
        other => Ok(other),
    }
}

fn clean_title(title: &str) -> Result<String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(Error::InvalidInput("a task needs a title".into()));
    }
    Ok(title)
}

fn clean_text(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(title: &str) -> NewTask {
        NewTask { title: title.into(), ..Default::default() }
    }

    /// A task's whole life: created in order, edited, closed and reopened,
    /// with every change in its history and `closed_at` tracking the status.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_keeps_its_history(pool: PgPool) {
        let made = create_tasks(&pool, vec![new("Renew passport"), new("  Book   the dentist ")], Origin::Chat, &Writer::owner())
            .await
            .unwrap();
        assert_eq!(made[1].title, "Book the dentist");
        let open = list_tasks(&pool, &ListFilter::default()).await.unwrap();
        assert_eq!(open.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Renew passport", "Book the dentist"]);

        let id = &made[0].id;
        let assistant = Writer { author: Actor::Assistant, chat_id: Some("chat_x".into()), from_request: false };
        let edited = update_task(
            &pool,
            id,
            TaskPatch { due_on: Some(NaiveDate::from_ymd_opt(2030, 1, 4)), status: Some(Status::Done), ..Default::default() },
            &assistant,
        )
        .await
        .unwrap();
        assert!(edited.closed_at.is_some());
        assert_eq!(list_tasks(&pool, &ListFilter::default()).await.unwrap().len(), 1);

        let reopened = update_task(&pool, id, TaskPatch { status: Some(Status::Open), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(reopened.closed_at.is_none());

        // Saving what is already there writes nothing.
        update_task(&pool, id, TaskPatch { title: Some("Renew passport".into()), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        add_note(&pool, id, "Form is in the drawer.", &assistant).await.unwrap();

        let events = list_events(&pool, id).await.unwrap();
        let kinds: Vec<_> = events.iter().map(|e| (e.kind.as_str(), e.author.as_str())).collect();
        assert_eq!(
            kinds,
            [("created", "owner"), ("edited", "assistant"), ("status", "assistant"), ("status", "owner"), ("note", "assistant")]
        );
        assert_eq!(events[1].chat_id.as_deref(), Some("chat_x"));
    }

    /// A task's time is the owner's to set and to clear. A number the server
    /// wrote is marked as an estimate until the owner sets one by hand.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_keeps_the_time_it_takes(pool: PgPool) {
        let owner = Writer::owner();
        let timed = NewTask { duration_minutes: Some(30), ..new("Sand the door") };
        let made = create_tasks(&pool, vec![timed, new("Buy tape")], Origin::Owner, &owner).await.unwrap();
        assert_eq!((made[0].duration_minutes, made[0].is_duration_estimated), (Some(30), false));
        assert_eq!((made[1].duration_minutes, made[1].is_duration_estimated), (None, false));

        // The server's number is an estimate, and the owner's replaces it.
        sqlx::query("UPDATE app_tasks SET duration_minutes = 10, is_duration_estimated = true WHERE id = $1")
            .bind(&made[1].id)
            .execute(&pool)
            .await
            .unwrap();
        let set = TaskPatch { duration_minutes: Some(Some(15)), ..Default::default() };
        let by_hand = update_task(&pool, &made[1].id, set, &owner).await.unwrap();
        assert_eq!((by_hand.duration_minutes, by_hand.is_duration_estimated), (Some(15), false));

        let clear = TaskPatch { duration_minutes: Some(None), ..Default::default() };
        assert_eq!(update_task(&pool, &made[1].id, clear, &owner).await.unwrap().duration_minutes, None);

        let never = TaskPatch { duration_minutes: Some(Some(0)), ..Default::default() };
        assert!(update_task(&pool, &made[0].id, never, &owner).await.is_err(), "no time is null, never zero");
        let none = NewTask { duration_minutes: Some(-5), ..new("Paint") };
        assert!(create_tasks(&pool, vec![none], Origin::Owner, &owner).await.is_err());
    }

    /// Taking a task back from the assistant opens it, even when a result
    /// was waiting, and a task kept as it is stays out of Triage.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_taken_back_is_open_and_one_kept_stays_kept(pool: PgPool) {
        let owner = Writer::owner();
        let ask = NewTask { assignee: Some(Actor::Assistant), ..new("Compare two chain brands") };
        let task = create_tasks(&pool, vec![ask], Origin::Owner, &owner).await.unwrap().remove(0);
        sqlx::query("UPDATE app_tasks SET status = 'ready', next_run_at = NULL WHERE id = $1")
            .bind(&task.id)
            .execute(&pool)
            .await
            .unwrap();
        let back = update_task(&pool, &task.id, TaskPatch { assignee: Some(Actor::Owner), ..Default::default() }, &owner).await.unwrap();
        assert_eq!((back.assignee.as_str(), back.status.as_str()), ("owner", "open"));

        let loose = create_tasks(&pool, vec![new("Oil the hinges")], Origin::Owner, &owner).await.unwrap().remove(0);
        assert!(!loose.is_triaged, "a new task waits to be sorted");
        let kept = update_task(&pool, &loose.id, TaskPatch { is_triaged: Some(true), ..Default::default() }, &owner).await.unwrap();
        assert!(kept.is_triaged);
    }

    /// A description saved several times in a row is one line of history,
    /// with the last text. An edit to anything else starts a new line.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_run_of_description_saves_is_one_line_of_history(pool: PgPool) {
        let owner = Writer::owner();
        let task = create_tasks(&pool, vec![new("Buy seed trays")], Origin::Owner, &owner).await.unwrap().remove(0);
        let describe = |text: &str| TaskPatch { notes: Some(Some(text.to_string())), ..Default::default() };
        let kinds = |events: &[TaskEvent]| events.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();

        update_task(&pool, &task.id, describe("Two trays"), &owner).await.unwrap();
        update_task(&pool, &task.id, describe("Two trays, the deep kind"), &owner).await.unwrap();
        let events = list_events(&pool, &task.id).await.unwrap();
        assert_eq!(kinds(&events), ["created", "edited"]);
        assert_eq!(events[1].body["notes"], "Two trays, the deep kind");

        // A rename is its own line, and so is the description edit after it.
        update_task(&pool, &task.id, TaskPatch { title: Some("Buy deep seed trays".into()), ..Default::default() }, &owner).await.unwrap();
        update_task(&pool, &task.id, describe("Two trays, the deep kind, from the garden center"), &owner).await.unwrap();
        assert_eq!(kinds(&list_events(&pool, &task.id).await.unwrap()), ["created", "edited", "edited", "edited"]);

        // The assistant's edit does not fold into yours.
        update_task(&pool, &task.id, describe("Three trays"), &Writer { author: Actor::Assistant, chat_id: None, from_request: false }).await.unwrap();
        assert_eq!(list_events(&pool, &task.id).await.unwrap().len(), 5);

        // An older description edit is left as it was.
        sqlx::query("UPDATE app_task_events SET created_at = now() - interval '1 hour' WHERE task_id = $1")
            .bind(&task.id)
            .execute(&pool)
            .await
            .unwrap();
        update_task(&pool, &task.id, describe("Four trays"), &Writer { author: Actor::Assistant, chat_id: None, from_request: false }).await.unwrap();
        assert_eq!(list_events(&pool, &task.id).await.unwrap().len(), 6);
    }

    /// A task takes any number of reminders, each for a time still to come.
    /// They read back earliest first, and one can be taken off.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_takes_reminders(pool: PgPool) {
        let owner = Writer::owner();
        let task = create_tasks(&pool, vec![new("Call the plumber")], Origin::Owner, &owner).await.unwrap().remove(0);
        assert!(task.reminders.is_empty());
        let at = |hours: i64| Timestamp::from_utc(chrono::Utc::now() + chrono::Duration::hours(hours));

        let later = at(48);
        let sooner = at(2);
        add_reminder(&pool, &task.id, later).await.unwrap();
        let both = add_reminder(&pool, &task.id, sooner).await.unwrap();
        assert_eq!(both.reminders.len(), 2);
        assert!(both.reminders[0].remind_at < both.reminders[1].remind_at, "earliest first");
        // Asking for the same time again keeps one.
        assert_eq!(add_reminder(&pool, &task.id, later).await.unwrap().reminders.len(), 2);
        // Every read carries them.
        let listed = list_tasks(&pool, &ListFilter::default()).await.unwrap();
        assert_eq!(listed.iter().find(|t| t.id == task.id).unwrap().reminders.len(), 2);

        assert!(add_reminder(&pool, &task.id, at(-1)).await.is_err(), "a time that has passed is refused");
        assert!(add_reminder(&pool, "task_missing", at(1)).await.is_err());

        let one = remove_reminder(&pool, &task.id, &both.reminders[0].id).await.unwrap();
        assert_eq!(one.reminders.len(), 1);
        assert!(remove_reminder(&pool, &task.id, "reminder_missing").await.is_err());

        // An edit keeps them, and a finished task takes no more.
        let edited = update_task(&pool, &task.id, TaskPatch { title: Some("Call a plumber".into()), ..Default::default() }, &owner).await.unwrap();
        assert_eq!(edited.reminders.len(), 1);
        update_task(&pool, &task.id, TaskPatch { status: Some(Status::Done), ..Default::default() }, &owner).await.unwrap();
        assert!(add_reminder(&pool, &task.id, at(1)).await.is_err());
    }

    #[test]
    fn the_estimate_is_the_first_number_in_the_answer() {
        assert_eq!(read_minutes("20"), Some(20));
        assert_eq!(read_minutes("About 45 minutes."), Some(45));
        // Held to what an estimate may be.
        assert_eq!(read_minutes("2"), Some(5));
        assert_eq!(read_minutes("3000"), Some(480));
        // The model could not tell.
        assert_eq!(read_minutes("0"), None);
        assert_eq!(read_minutes("It depends."), None);
    }

    fn request(title: &str) -> NewTask {
        NewTask { assignee: Some(Actor::Assistant), ..new(title) }
    }

    /// An applet for a task that repeats to stand for.
    async fn applet(pool: &PgPool, id: &str, name: &str) {
        sqlx::query("INSERT INTO app_applets (id, name, owner) VALUES ($1, $2, 'ai')")
            .bind(id)
            .bind(name)
            .execute(pool)
            .await
            .unwrap();
    }

    /// A task that repeats is one row for its applet. The request worker
    /// never takes it, each result replaces the last, and opening it clears
    /// it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_that_repeats_is_one_row_the_worker_never_runs(pool: PgPool) {
        applet(&pool, "applet_user__week_in_review", "Week in review").await;
        let task = open_standing_task(&pool, "applet_user__week_in_review", "Week in review", Some("Looks back over your week."), None)
            .await
            .unwrap();
        assert_eq!((task.assignee.as_str(), task.status.as_str()), ("assistant", "open"));
        assert!(task.next_run_at.is_none());
        assert!(claim_next_request(&pool).await.unwrap().is_none(), "its applet runs it, the worker does not");

        // Opening it again renames it and makes no second row.
        let again = open_standing_task(&pool, "applet_user__week_in_review", "Sunday review", None, None).await.unwrap();
        assert_eq!((again.id.as_str(), again.title.as_str()), (task.id.as_str(), "Sunday review"));
        assert_eq!(again.notes.as_deref(), Some("Looks back over your week."));
        assert_eq!(standing_task_id(&pool, "applet_user__week_in_review").await.unwrap().as_deref(), Some(task.id.as_str()));

        // Two results before the owner looks are still one row with the newer one.
        assert!(file_standing_result(&pool, "applet_user__week_in_review", "A quiet week.", None, true).await.unwrap());
        assert!(file_standing_result(&pool, "applet_user__week_in_review", "A full week.", Some("/page/page_1"), true).await.unwrap());
        let ready = get_task(&pool, &task.id).await.unwrap();
        assert_eq!((ready.status.as_str(), ready.result.as_deref(), ready.result_url.as_deref()), ("ready", Some("A full week."), Some("/page/page_1")));
        assert_eq!(list_tasks(&pool, &ListFilter::default()).await.unwrap().len(), 1);

        // Opening it clears it and keeps the result. It is still not queued.
        let seen = mark_standing_seen(&pool, &task.id).await.unwrap();
        assert_eq!((seen.status.as_str(), seen.result.as_deref()), ("open", Some("A full week.")));
        assert!(seen.next_run_at.is_none());
        assert!(claim_next_request(&pool).await.unwrap().is_none());

        // Even a row with a time on it is not the worker's.
        sqlx::query("UPDATE app_tasks SET next_run_at = now() WHERE id = $1").bind(&task.id).execute(&pool).await.unwrap();
        assert!(claim_next_request(&pool).await.unwrap().is_none());

        // An empty result, and an applet with no row, file nothing.
        assert!(!file_standing_result(&pool, "applet_user__week_in_review", "  ", None, true).await.unwrap());
        assert!(!file_standing_result(&pool, "applet_user__nothing", "Hello.", None, true).await.unwrap());
    }

    /// The owner cannot take a task that repeats, or end it by a status. An
    /// edit that leaves it open does not queue it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_that_repeats_is_not_taken_ended_or_queued_by_an_edit(pool: PgPool) {
        applet(&pool, "applet_user__week_in_review", "Week in review").await;
        let id = open_standing_task(&pool, "applet_user__week_in_review", "Week in review", None, None).await.unwrap().id;
        file_standing_result(&pool, "applet_user__week_in_review", "A full week.", None, true).await.unwrap();

        let take = update_task(&pool, &id, TaskPatch { assignee: Some(Actor::Owner), ..Default::default() }, &Writer::owner()).await;
        assert!(take.unwrap_err().to_string().contains("stays with the assistant"));
        let end = update_task(&pool, &id, TaskPatch { status: Some(Status::Done), ..Default::default() }, &Writer::owner()).await;
        assert!(end.unwrap_err().to_string().contains("no end to mark"));

        // Its name is its applet's, and its notes are the owner's to keep.
        let rename = update_task(&pool, &id, TaskPatch { title: Some("My review".into()), ..Default::default() }, &Writer::owner()).await;
        assert!(rename.unwrap_err().to_string().contains("Rename it from its options"));
        let noted = update_task(&pool, &id, TaskPatch { notes: Some(Some("Read it on Monday.".into())), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert_eq!(noted.notes.as_deref(), Some("Read it on Monday."));
        let reopened = open_standing_task(&pool, "applet_user__week_in_review", "Week in review", Some("Looks back over your week."), None)
            .await
            .unwrap();
        assert_eq!(reopened.notes.as_deref(), Some("Read it on Monday."), "the applet's description does not replace them");

        // Ready to open is the path that queues a one-time request. Not this one.
        let opened = update_task(&pool, &id, TaskPatch { status: Some(Status::Open), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert_eq!(opened.status, "open");
        assert!(opened.next_run_at.is_none());
        assert!(claim_next_request(&pool).await.unwrap().is_none());

        // Deleting the applet deletes its row.
        sqlx::query("DELETE FROM app_applets WHERE id = 'applet_user__week_in_review'").execute(&pool).await.unwrap();
        assert!(get_task(&pool, &id).await.is_err());
    }

    fn run_writer() -> Writer {
        Writer { author: Actor::Assistant, chat_id: None, from_request: true }
    }

    /// A request queues when it is created or handed over, runs when the
    /// worker claims it, and waits as ready with its result. Replying puts it
    /// back in the queue; accepting closes it.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_request_runs_and_waits_for_the_owner(pool: PgPool) {
        let made = create_tasks(&pool, vec![request("Compare the two quotes"), new("Water the plants")], Origin::Owner, &Writer::owner())
            .await
            .unwrap();
        assert!(made[0].next_run_at.is_some(), "a new request is queued");
        assert!(made[1].next_run_at.is_none(), "a to-do never runs");

        let claimed = claim_next_request(&pool).await.unwrap().expect("the request is due");
        assert_eq!(claimed.id, made[0].id);
        assert_eq!(claimed.status, "active");
        assert!(claim_next_request(&pool).await.unwrap().is_none(), "one run per request");

        let ready = finish_request_run(&pool, &claimed.id, "The second quote is cheaper.", &run_writer()).await.unwrap();
        assert_eq!(ready.status, "ready");
        assert_eq!(ready.result.as_deref(), Some("The second quote is cheaper."));
        assert!(ready.closed_at.is_none(), "ready is not closed");
        assert_eq!(list_tasks(&pool, &ListFilter::default()).await.unwrap().len(), 2, "ready stays on the list");

        // The owner replies: a note, and the request goes back in the queue.
        add_note(&pool, &claimed.id, "Include delivery costs.", &Writer::owner()).await.unwrap();
        let again = update_task(&pool, &claimed.id, TaskPatch { status: Some(Status::Open), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(again.next_run_at.is_some());
        claim_next_request(&pool).await.unwrap().expect("queued again");
        finish_request_run(&pool, &claimed.id, "With delivery, the first is cheaper.", &run_writer()).await.unwrap();

        let done = update_task(&pool, &claimed.id, TaskPatch { status: Some(Status::Done), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(done.closed_at.is_some());

        // Handing a to-do over queues it; taking it back takes it out.
        let handed = update_task(&pool, &made[1].id, TaskPatch { assignee: Some(Actor::Assistant), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(handed.next_run_at.is_some());
        let back = update_task(&pool, &made[1].id, TaskPatch { assignee: Some(Actor::Owner), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(back.next_run_at.is_none());
    }

    /// A request due at a time waits for it, and one with a date only runs
    /// now: the date says when the answer is wanted.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_request_with_a_time_waits_for_it(pool: PgPool) {
        let later = Timestamp::from_utc(chrono::Utc::now() + chrono::Duration::hours(3));
        let timed = NewTask { planned_at: Some(later), ..request("Check whether the reply came in") };
        let dated = NewTask { due_on: NaiveDate::from_ymd_opt(2030, 1, 4), ..request("Plan the trip") };
        create_tasks(&pool, vec![timed, dated], Origin::Owner, &Writer::owner()).await.unwrap();
        let first = claim_next_request(&pool).await.unwrap().unwrap();
        assert_eq!(first.title, "Plan the trip");
        assert!(claim_next_request(&pool).await.unwrap().is_none(), "the timed request is not due yet");
    }

    /// A failed run retries after a backoff, and the third failure in a row
    /// hands the request back as ready with what went wrong.
    #[sqlx::test(migrations = "./migrations")]
    async fn failed_runs_back_off_then_come_back_to_the_owner(pool: PgPool) {
        let id = create_tasks(&pool, vec![request("Summarize the week")], Origin::Owner, &Writer::owner())
            .await
            .unwrap()
            .remove(0)
            .id;
        for attempt in 1..MAX_ATTEMPTS {
            claim_next_request(&pool).await.unwrap().expect("due");
            let failed = fail_request_run(&pool, &id, "upstream timeout", &run_writer()).await.unwrap();
            assert_eq!(failed.status, "open");
            assert_eq!(failed.attempts, attempt);
            assert!(failed.next_run_at.unwrap() > Timestamp::now(), "it waits before trying again");
            assert!(claim_next_request(&pool).await.unwrap().is_none());
            sqlx::query("UPDATE app_tasks SET next_run_at = now() WHERE id = $1").bind(&id).execute(&pool).await.unwrap();
        }
        claim_next_request(&pool).await.unwrap().expect("due");
        let last = fail_request_run(&pool, &id, "upstream timeout", &run_writer()).await.unwrap();
        assert_eq!(last.status, "ready");
        assert!(last.result.unwrap().contains("upstream timeout"));
    }

    /// The owner's change during a run stands: a request they dismissed
    /// while it ran is not brought back by the run's answer.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_run_does_not_undo_the_owner(pool: PgPool) {
        let id = create_tasks(&pool, vec![request("Find a plumber")], Origin::Owner, &Writer::owner())
            .await
            .unwrap()
            .remove(0)
            .id;
        claim_next_request(&pool).await.unwrap().unwrap();
        update_task(&pool, &id, TaskPatch { status: Some(Status::Dismissed), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        let after = finish_request_run(&pool, &id, "Here are three.", &run_writer()).await.unwrap();
        assert_eq!(after.status, "dismissed");
        assert!(after.result.is_none());
    }

    /// Only the assistant marks a request ready, and never closes it itself.
    #[sqlx::test(migrations = "./migrations")]
    async fn ready_belongs_to_the_assistant(pool: PgPool) {
        let id = create_tasks(&pool, vec![request("Draft the note")], Origin::Owner, &Writer::owner())
            .await
            .unwrap()
            .remove(0)
            .id;
        let by_owner = TaskPatch { status: Some(Status::Ready), result: Some("x".into()), ..Default::default() };
        assert!(update_task(&pool, &id, by_owner, &Writer::owner()).await.is_err());
        let done = TaskPatch { status: Some(Status::Done), ..Default::default() };
        assert!(update_task(&pool, &id, done, &run_writer()).await.is_err());
    }

    /// Existing assistant tasks are not queued by the migration, and an edit
    /// that leaves them where they are does not queue them either.
    #[sqlx::test(migrations = "./migrations")]
    async fn an_unqueued_request_stays_unqueued_until_handed_over(pool: PgPool) {
        let id = create_tasks(&pool, vec![request("Old request")], Origin::Owner, &Writer::owner())
            .await
            .unwrap()
            .remove(0)
            .id;
        sqlx::query("UPDATE app_tasks SET next_run_at = NULL WHERE id = $1").bind(&id).execute(&pool).await.unwrap();
        let edited = update_task(&pool, &id, TaskPatch { title: Some("Old request, renamed".into()), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(edited.next_run_at.is_none());
        assert!(claim_next_request(&pool).await.unwrap().is_none());

        let started = update_task(&pool, &id, TaskPatch { assignee: Some(Actor::Assistant), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert!(started.next_run_at.is_some(), "handing it over again starts it");
    }

    /// A request's reads say which model its latest run used, who paid, and
    /// what the wallet spent across its runs. BYO calls add no cost.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_request_says_where_it_ran(pool: PgPool) {
        use crate::api::ai_calls::{record_ai_call, AiCall, Route};
        let id = create_tasks(&pool, vec![request("Sort the receipts")], Origin::Owner, &Writer::owner())
            .await
            .unwrap()
            .remove(0)
            .id;
        let chat = crate::api::chats::create_chat(&pool, "Sort the receipts", Vec::new()).await.unwrap();
        set_request_chat(&pool, &id, &chat.id).await.unwrap();
        assert!(get_task(&pool, &id).await.unwrap().run_model.is_none(), "no run yet");

        for (model, route, cost) in [("m/one", Route::Wallet, 3_000), ("m/two", Route::Byo, 0)] {
            let call = AiCall {
                feature: "task".into(),
                model: model.into(),
                prompt_tokens: 10,
                completion_tokens: 10,
                reasoning_tokens: 0,
                cost_micros: cost,
                route,
                chat_id: Some(chat.id.clone()),
                applet_run_id: None,
            };
            record_ai_call(&pool, &call).await.unwrap();
        }
        let task = get_task(&pool, &id).await.unwrap();
        assert_eq!(task.run_model.as_deref(), Some("m/two"));
        assert_eq!(task.run_route.as_deref(), Some("byo"));
        assert_eq!(task.spent_micros, Some(3_000));

        let listed = list_tasks(&pool, &ListFilter::default()).await.unwrap();
        assert_eq!(listed[0].run_model.as_deref(), Some("m/two"));
        let edited = update_task(&pool, &id, TaskPatch { title: Some("Sort the March receipts".into()), ..Default::default() }, &Writer::owner())
            .await
            .unwrap();
        assert_eq!(edited.spent_micros, Some(3_000), "an edit keeps the run info");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_blank_title_is_refused(pool: PgPool) {
        assert!(create_tasks(&pool, vec![new("   ")], Origin::Owner, &Writer::owner()).await.is_err());
        assert!(list_tasks(&pool, &ListFilter { status: Some("all".into()), ..Default::default() }).await.unwrap().is_empty());
    }

    async fn thing(pool: &PgPool, title: &str) -> String {
        crate::api::things::create_thing(pool, title).await.unwrap().id
    }

    async fn set_status(pool: &PgPool, id: &str, status: Status) -> Task {
        update_task(pool, id, TaskPatch { status: Some(status), ..Default::default() }, &Writer::owner())
            .await
            .unwrap()
    }

    /// A task has one home at most. Moving it under a thing takes it out of
    /// its thread, and moving it into a thread takes it out from under the
    /// thing.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_sits_under_a_project_or_a_thing(pool: PgPool) {
        let house = thing(&pool, "The house").await;
        sqlx::query("INSERT INTO app_threads (id, name) VALUES ('nb_p', 'Repaint the hallway')")
            .execute(&pool)
            .await
            .unwrap();

        let both = NewTask { thread_id: Some("nb_p".into()), thing_id: Some(house.clone()), ..new("Buy paint") };
        assert!(create_tasks(&pool, vec![both], Origin::Owner, &Writer::owner()).await.is_err());
        let missing = NewTask { thing_id: Some("thing_missing".into()), ..new("Buy paint") };
        assert!(create_tasks(&pool, vec![missing], Origin::Owner, &Writer::owner()).await.is_err());

        let under_thing = NewTask { thing_id: Some(house.clone()), ..new("Clean the gutters") };
        let task = create_tasks(&pool, vec![under_thing], Origin::Owner, &Writer::owner()).await.unwrap().remove(0);
        assert_eq!(task.thing_id.as_deref(), Some(house.as_str()));
        let filter = ListFilter { thing_id: Some(house.clone()), ..Default::default() };
        assert_eq!(list_tasks(&pool, &filter).await.unwrap().len(), 1);

        let into_project = TaskPatch { thread_id: Some(Some("nb_p".into())), ..Default::default() };
        let moved = update_task(&pool, &task.id, into_project, &Writer::owner()).await.unwrap();
        assert_eq!((moved.thread_id.as_deref(), moved.thing_id.as_deref()), (Some("nb_p"), None));
        assert!(list_tasks(&pool, &filter).await.unwrap().is_empty());

        let under_thing = TaskPatch { thing_id: Some(Some(house.clone())), ..Default::default() };
        let back = update_task(&pool, &task.id, under_thing, &Writer::owner()).await.unwrap();
        assert_eq!((back.thread_id.as_deref(), back.thing_id.as_deref()), (None, Some(house.as_str())));

        let both = TaskPatch {
            thread_id: Some(Some("nb_p".into())),
            thing_id: Some(Some(house.clone())),
            ..Default::default()
        };
        assert!(update_task(&pool, &task.id, both, &Writer::owner()).await.is_err());
    }

    /// A task can be homed on a person, and be about a thread and a thing as
    /// well. It shows on the thread's page beside the thread's own tasks, a
    /// link naming its home is dropped, and its next occurrence keeps both.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_task_has_one_home_and_can_be_about_more(pool: PgPool) {
        let house = thing(&pool, "The house").await;
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_threads (id, name) VALUES ('nb_p', 'Repaint the hallway')")
            .execute(&pool)
            .await
            .unwrap();
        let link = |kind, id: &str| TaskLink { kind, id: id.into() };

        let own = create_tasks(&pool, vec![NewTask { thread_id: Some("nb_p".into()), ..new("Buy paint") }], Origin::Owner, &Writer::owner())
            .await
            .unwrap()
            .remove(0);
        let ask = NewTask {
            person_id: Some("person_nick".into()),
            also_about: vec![
                link(Subject::Thread, "nb_p"),
                link(Subject::Thing, &house),
                link(Subject::Person, "person_nick"),
                link(Subject::Thread, "nb_p"),
            ],
            recur_every: Some(1),
            recur_unit: Some("week".into()),
            ..new("Ask Nick about the ladder")
        };
        let task = create_tasks(&pool, vec![ask], Origin::Owner, &Writer::owner()).await.unwrap().remove(0);
        assert_eq!(task.person_id.as_deref(), Some("person_nick"));
        assert_eq!(task.also_about, [link(Subject::Thread, "nb_p"), link(Subject::Thing, &house)]);
        assert_eq!(get_task(&pool, &task.id).await.unwrap().also_about, task.also_about);

        let missing = NewTask { also_about: vec![link(Subject::Org, "org_missing")], ..new("Call the bank") };
        assert!(create_tasks(&pool, vec![missing], Origin::Owner, &Writer::owner()).await.is_err());

        let (home, also) = open_tasks_about(&pool, Subject::Thread, "nb_p").await.unwrap();
        assert_eq!(home.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), [own.id.as_str()]);
        assert_eq!(also.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), [task.id.as_str()]);
        let filter = ListFilter { person_id: Some("person_nick".into()), ..Default::default() };
        assert_eq!(list_tasks(&pool, &filter).await.unwrap().len(), 1);

        // Moving it into the thread it was also about drops that link.
        let into_thread = TaskPatch { thread_id: Some(Some("nb_p".into())), ..Default::default() };
        let moved = update_task(&pool, &task.id, into_thread, &Writer::owner()).await.unwrap();
        assert_eq!((moved.thread_id.as_deref(), moved.person_id.as_deref()), (Some("nb_p"), None));
        assert_eq!(moved.also_about, [link(Subject::Thing, &house)]);

        set_status(&pool, &task.id, Status::Done).await;
        let next = list_tasks(&pool, &ListFilter::default())
            .await
            .unwrap()
            .into_iter()
            .find(|t| t.recurred_from_id.as_deref() == Some(task.id.as_str()))
            .unwrap();
        assert_eq!(next.thread_id.as_deref(), Some("nb_p"));
        assert_eq!(next.also_about, [link(Subject::Thing, &house)]);
    }

    /// Finishing a recurring task opens the next one, due that long after the
    /// owner's today and under the same thing. Dismissing one ends it.
    #[sqlx::test(migrations = "./migrations")]
    async fn finishing_a_recurring_task_opens_the_next(pool: PgPool) {
        let house = thing(&pool, "The house").await;
        let recurring = NewTask {
            thing_id: Some(house.clone()),
            recur_every: Some(3),
            recur_unit: Some("month".into()),
            notes: Some("The filter is 16 by 25.".into()),
            ..new("Change the furnace filter")
        };
        let first = create_tasks(&pool, vec![recurring], Origin::Owner, &Writer::owner()).await.unwrap().remove(0);

        // Read on both sides of the write, so a run across midnight still passes.
        let before = crate::timezone::home_today(&pool).await;
        set_status(&pool, &first.id, Status::Done).await;
        let after = crate::timezone::home_today(&pool).await;

        let open = list_tasks(&pool, &ListFilter::default()).await.unwrap();
        assert_eq!(open.len(), 1, "one occurrence is open at a time");
        let next = &open[0];
        assert_ne!(next.id, first.id);
        assert_eq!(next.title, "Change the furnace filter");
        assert_eq!(next.notes.as_deref(), Some("The filter is 16 by 25."));
        assert_eq!(next.thing_id.as_deref(), Some(house.as_str()));
        assert_eq!((next.recur_every, next.recur_unit.as_deref()), (Some(3), Some("month")));
        assert_eq!(next.recurred_from_id.as_deref(), Some(first.id.as_str()));
        let months = chrono::Months::new(3);
        assert!(
            next.due_on == before.checked_add_months(months) || next.due_on == after.checked_add_months(months),
            "due three months after the day it was finished: {:?}",
            next.due_on
        );
        let made = list_events(&pool, &next.id).await.unwrap();
        assert_eq!(made[0].body["recurred_from"], first.id.as_str());

        set_status(&pool, &next.id, Status::Dismissed).await;
        assert!(list_tasks(&pool, &ListFilter::default()).await.unwrap().is_empty(), "dismissing ends the recurrence");
    }

    /// Undo leaves one task: reopening a finished recurring task takes back
    /// the occurrence that finishing it opened. An occurrence the owner has
    /// changed stays, and finishing the first again does not open a third.
    #[sqlx::test(migrations = "./migrations")]
    async fn reopening_takes_back_the_next_occurrence(pool: PgPool) {
        let weekly = NewTask { recur_every: Some(1), recur_unit: Some("week".into()), ..new("Water the ferns") };
        let first = create_tasks(&pool, vec![weekly], Origin::Owner, &Writer::owner()).await.unwrap().remove(0);
        let open = |pool: PgPool| async move { list_tasks(&pool, &ListFilter::default()).await.unwrap() };

        set_status(&pool, &first.id, Status::Done).await;
        set_status(&pool, &first.id, Status::Open).await;
        let now_open = open(pool.clone()).await;
        assert_eq!(now_open.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), [first.id.as_str()]);

        set_status(&pool, &first.id, Status::Done).await;
        let next = open(pool.clone()).await.remove(0);
        let renamed = TaskPatch { title: Some("Water the ferns and the fig".into()), ..Default::default() };
        update_task(&pool, &next.id, renamed, &Writer::owner()).await.unwrap();
        set_status(&pool, &first.id, Status::Open).await;
        assert_eq!(open(pool.clone()).await.len(), 2, "an occurrence the owner changed stays");

        set_status(&pool, &first.id, Status::Done).await;
        assert_eq!(open(pool.clone()).await.len(), 1, "the changed occurrence is the next one; no third");
    }

    /// A recurrence is a count and a known unit together, and a request runs
    /// once.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_recurrence_is_checked(pool: PgPool) {
        let make = |every: Option<i32>, unit: Option<&str>| NewTask {
            recur_every: every,
            recur_unit: unit.map(str::to_string),
            ..new("Back up the laptop")
        };
        for bad in [make(Some(2), None), make(None, Some("week")), make(Some(0), Some("week")), make(Some(2), Some("fortnight"))] {
            assert!(create_tasks(&pool, vec![bad], Origin::Owner, &Writer::owner()).await.is_err());
        }
        let request = NewTask { assignee: Some(Actor::Assistant), ..make(Some(1), Some("week")) };
        assert!(create_tasks(&pool, vec![request], Origin::Owner, &Writer::owner()).await.is_err(), "a request runs once");

        let task = create_tasks(&pool, vec![make(Some(2), Some("Week"))], Origin::Owner, &Writer::owner()).await.unwrap().remove(0);
        assert_eq!(task.recur_unit.as_deref(), Some("week"));
        let hand_over = TaskPatch { assignee: Some(Actor::Assistant), ..Default::default() };
        assert!(update_task(&pool, &task.id, hand_over, &Writer::owner()).await.is_err());

        let monthly = TaskPatch { recur_every: Some(Some(1)), recur_unit: Some(Some("month".into())), ..Default::default() };
        let changed = update_task(&pool, &task.id, monthly, &Writer::owner()).await.unwrap();
        assert_eq!((changed.recur_every, changed.recur_unit.as_deref()), (Some(1), Some("month")));
        let cleared = TaskPatch { recur_every: Some(None), recur_unit: Some(None), ..Default::default() };
        let once = update_task(&pool, &task.id, cleared, &Writer::owner()).await.unwrap();
        assert_eq!((once.recur_every, once.recur_unit), (None, None));
        set_status(&pool, &task.id, Status::Done).await;
        assert!(list_tasks(&pool, &ListFilter::default()).await.unwrap().is_empty(), "a task that no longer recurs opens nothing");
    }

    #[test]
    fn a_month_that_lacks_the_day_gives_its_last_day() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(next_due(day(2031, 1, 31), 1, "month"), Some(day(2031, 2, 28)));
        assert_eq!(next_due(day(2032, 2, 29), 1, "year"), Some(day(2033, 2, 28)));
        assert_eq!(next_due(day(2031, 5, 9), 6, "month"), Some(day(2031, 11, 9)));
        assert_eq!(next_due(day(2031, 5, 9), 2, "week"), Some(day(2031, 5, 23)));
        assert_eq!(next_due(day(2031, 5, 9), 10, "day"), Some(day(2031, 5, 19)));
        assert_eq!(next_due(day(2031, 5, 9), 1, "fortnight"), None);
    }
}
