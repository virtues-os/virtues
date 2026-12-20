//! What needs the owner, in one list.
//!
//! The box already knows when something is wrong: a stream stopped arriving,
//! a Mac collector can no longer read Messages, the phone's recorder stopped
//! (`streams`), recordings were left without text (`transcription`), a
//! sign-in expired, the backup drive went missing,
//! the disk is filling, an update failed and rolled back. Most of those were
//! shown on their own pages (Sources, System, Software), and a person who
//! doesn't open those pages never learned any of it. This gathers them so a
//! client can say so without being asked: the Mac app turns a new item into a
//! notification.
//!
//! Every item's `key` stays the same for as long as its condition holds, so a
//! client notifies once per problem, not once per poll.
//!
//! One kind informs rather than asks: `search`, while search moves to another
//! model. It comes last, and the Mac app doesn't notify for it.
//!
//! Each source is read independently, and one that fails to read is left out
//! rather than failing the list: a broken backup query must not hide an
//! expired sign-in.

use serde::Serialize;

use crate::database::Database;
use crate::Result;

pub(crate) mod streams;
mod transcription;

/// Below this much free space where the archive lives, the box says so. The
/// lake itself stops archiving at 2 GiB (`storage::lake`); this leaves time to
/// act before that.
const LOW_DISK_BYTES: u64 = 5 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AttentionItem {
    /// Stable while the condition holds; a new key is a new problem.
    pub key: String,
    /// `key` | `update` | `disk` | `backup` | `source` | `connection` |
    /// `stream` | `skill` | `skill_new` | `search`, most urgent first.
    pub kind: &'static str,
    pub title: String,
    pub body: String,
    /// The in-app page that shows or fixes it.
    pub route: String,
}

pub async fn attention(db: &Database) -> Result<Vec<AttentionItem>> {
    let mut items = Vec::new();

    key_items(&mut items, crate::secrets::key_at_start());
    update_items(&mut items);
    disk_items(&mut items, crate::storage::lake::free_bytes());

    match crate::api::backup_status::get_backup_status(db.pool()).await {
        Ok(b) => backup_items(&mut items, &b.state, b.age_seconds),
        Err(e) => tracing::warn!("attention: backup status unreadable: {e}"),
    }

    match broken_sources(db).await {
        Ok(rows) => source_items(&mut items, rows),
        Err(e) => tracing::warn!("attention: credentials unreadable: {e}"),
    }

    match blind_collectors(db).await {
        Ok(rows) => collector_items(&mut items, rows),
        Err(e) => tracing::warn!("attention: collector permissions unreadable: {e}"),
    }

    match signed_out_connections(db).await {
        Ok(rows) => connection_items(&mut items, rows),
        Err(e) => tracing::warn!("attention: connections unreadable: {e}"),
    }

    match expiring_sources(db).await {
        Ok(rows) => expiring_items(&mut items, rows, chrono::Utc::now()),
        Err(e) => tracing::warn!("attention: credential expiry unreadable: {e}"),
    }

    match failed_skills(db).await {
        Ok(rows) => failed_skill_items(&mut items, rows),
        Err(e) => tracing::warn!("attention: skill runs unreadable: {e}"),
    }

    match streams::items(db).await {
        Ok(found) => items.extend(found),
        Err(e) => tracing::warn!("attention: stream reports unreadable: {e}"),
    }

    items.extend(stream_attention(db).await);
    fold_explained_streams(&mut items);

    match transcription::items(db.pool()).await {
        Ok(found) => items.extend(found),
        Err(e) => tracing::warn!("attention: transcription counts unreadable: {e}"),
    }

    match new_from_skills(db).await {
        Ok(rows) => new_skill_items(&mut items, rows),
        Err(e) => tracing::warn!("attention: skill results unreadable: {e}"),
    }

    match crate::search::next_index::status(db.pool()).await {
        Ok(change) => search_rebuild_items(&mut items, change.map(|c| c.model)),
        Err(e) => tracing::warn!("attention: search model change unreadable: {e}"),
    }

    if let Err(e) = drop_hidden(db.pool(), &mut items, chrono::Utc::now()).await {
        tracing::warn!("attention: hidden items unreadable: {e}");
    }

    Ok(items)
}

/// How an item can be put out of sight, if it can.
pub fn hide_choices(kind: &str) -> &'static [&'static str] {
    match kind {
        // You may decide not to use a backup drive. The Backup page still
        // says so, and a new condition (a drive that then fails) comes back.
        "backup" => &["later", "off"],
        // A full disk stops new data and a failed update stays failed, so
        // these can wait a day but can't be turned off.
        "disk" | "update" => &["later"],
        // What a skill made for you: Done clears it, for this run only.
        "skill_new" => &["off"],
        _ => &[],
    }
}

/// How long Later hides an item of `kind`.
fn later_for(kind: &str) -> chrono::Duration {
    match kind {
        "backup" => chrono::Duration::days(7),
        _ => chrono::Duration::days(1),
    }
}

/// The button that opens an item's page, named for what you do there.
pub fn action_label(kind: &str) -> Option<&'static str> {
    match kind {
        "backup" => Some("Set up backup"),
        "disk" => Some("See what's using space"),
        "update" => Some("See what happened"),
        _ => None,
    }
}

/// An item as the list sends it: with how it can be hidden and what its
/// button says. Clients that don't read the extra fields see the item as before.
#[derive(Debug, Clone, Serialize)]
pub struct Listed {
    #[serde(flatten)]
    pub item: AttentionItem,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub hide: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<&'static str>,
}

pub async fn listed(db: &Database) -> Result<Vec<Listed>> {
    Ok(attention(db)
        .await?
        .into_iter()
        .map(|item| Listed {
            hide: hide_choices(item.kind),
            action: action_label(item.kind),
            item,
        })
        .collect())
}

/// Hide the item with `key` from the list: `off` until its condition
/// changes, `later` for a while. Only the kinds in [`hide_choices`] can be
/// hidden, and only the ways listed there.
pub async fn hide(db: &Database, key: &str, how: &str) -> Result<()> {
    let kind = key.split(':').next().unwrap_or_default();
    if !hide_choices(kind).contains(&how) {
        return Err(crate::Error::InvalidInput(format!("this item can't be hidden with {how}")));
    }
    let until = (how == "later").then(|| chrono::Utc::now() + later_for(kind));
    sqlx::query(
        "INSERT INTO app_attention_hidden (key, until) VALUES ($1, $2) \
         ON CONFLICT (key) DO UPDATE SET until = EXCLUDED.until, hidden_at = now()",
    )
    .bind(key)
    .bind(until)
    .execute(db.pool())
    .await?;
    Ok(())
}

/// Take hidden items out of `items`. A hidden key whose condition no longer
/// holds is forgotten, so the same condition coming back later is shown again.
async fn drop_hidden(
    pool: &sqlx::PgPool,
    items: &mut Vec<AttentionItem>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let hidden: Vec<(String, Option<chrono::DateTime<chrono::Utc>>)> =
        sqlx::query_as("SELECT key, until FROM app_attention_hidden")
            .fetch_all(pool)
            .await?;
    if hidden.is_empty() {
        return Ok(());
    }
    let shown: Vec<String> = items.iter().map(|i| i.key.clone()).collect();
    let (gone, hide) = sort_hidden(&shown, hidden, now);
    items.retain(|i| !hide.contains(&i.key));
    if !gone.is_empty() {
        sqlx::query("DELETE FROM app_attention_hidden WHERE key = ANY($1)")
            .bind(&gone)
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Which hidden keys to forget (their condition is over, or their Later
/// ended) and which to keep out of the list.
fn sort_hidden(
    shown: &[String],
    hidden: Vec<(String, Option<chrono::DateTime<chrono::Utc>>)>,
    now: chrono::DateTime<chrono::Utc>,
) -> (Vec<String>, Vec<String>) {
    let mut gone = Vec::new();
    let mut hide = Vec::new();
    for (key, until) in hidden {
        let holds = shown.contains(&key);
        let waiting = until.is_none_or(|u| u > now);
        if holds && waiting {
            hide.push(key);
        } else {
            gone.push(key);
        }
    }
    (gone, hide)
}

/// How long the stream items are reused. Reading them scans every `data_*`
/// table (counts and a 75-day histogram), and clients poll this list every
/// minute. A stream counts as stopped after a day or more, so items a few
/// minutes old say the same thing.
const STREAM_ITEMS_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// The last stream items and when they were read. Process-local, as
/// `subscription`'s cache is: a restart reads again, which costs one scan.
static STREAM_ITEMS: std::sync::Mutex<Option<(std::time::Instant, Vec<AttentionItem>)>> =
    std::sync::Mutex::new(None);

/// Items for stopped and unusually quiet streams, from a read at most
/// `STREAM_ITEMS_TTL` old. A read that fails is not kept, so the next poll
/// tries again.
async fn stream_attention(db: &Database) -> Vec<AttentionItem> {
    if let Ok(cache) = STREAM_ITEMS.lock() {
        if let Some((at, items)) = cache.as_ref() {
            if at.elapsed() < STREAM_ITEMS_TTL {
                return items.clone();
            }
        }
    }
    let mut items = Vec::new();
    let streams = match crate::api::stream_health::stream_health(db).await {
        Ok(streams) => streams,
        Err(e) => {
            tracing::warn!("attention: stream health unreadable: {e}");
            return items;
        }
    };
    stream_items(&mut items, &streams);
    match crate::api::stream_health::stream_days(db, RHYTHM_WINDOW_DAYS).await {
        Ok(days) => quiet_stream_items(&mut items, &streams, &days),
        Err(e) => {
            // Return what there is, but don't keep it: the quiet items are missing.
            tracing::warn!("attention: stream arrivals unreadable: {e}");
            return items;
        }
    }
    if let Ok(mut cache) = STREAM_ITEMS.lock() {
        *cache = Some((std::time::Instant::now(), items.clone()));
    }
    items
}

/// While search moves to another model, a line saying so. It informs rather
/// than warns, and makes no promise about search meanwhile: on most boxes the
/// old model keeps serving, but a box whose old model never answered had no
/// search by meaning to keep. A new index takes days on a small server. No count or
/// percentage here; Settings → Search has the numbers for anyone who wants
/// them.
fn search_rebuild_items(items: &mut Vec<AttentionItem>, model: Option<String>) {
    let Some(model) = model else { return };
    items.push(AttentionItem {
        key: format!("search_rebuild:{model}"),
        kind: "search",
        title: "Your server is updating search".into(),
        body: "It finishes on its own. On a small server this can take a few days.".into(),
        route: "/virtues/search".into(),
    });
}

/// `(skill id, name, error)` for each skill that is on and whose latest
/// finished run failed. It stays until a run succeeds, or the owner turns the
/// skill off.
///
/// A sync whose sign-in needs the owner is left out. The runner refuses to
/// load such a sign-in, so every run fails, and [`broken_sources`] already
/// asks the owner to sign in again: one cause is one item.
///
/// The latest run is the newest by `created_at`, which the runs index
/// `(skill_id, created_at DESC)` answers without sorting a skill's whole
/// history. A run is inserted when it starts, so the two times agree.
///
/// A failure because the service a skill reads from was briefly down waits
/// for a second failed run in a row. Such an outage usually ends before the
/// next run, and a notice for it only asks the owner to look at something
/// that fixes itself.
async fn failed_skills(db: &Database) -> Result<Vec<(String, String, Option<String>)>> {
    let rows: Vec<(String, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT a.id, a.name, r.error, coalesce(p.status = 'error', false) FROM app_skills a \
         JOIN LATERAL (SELECT id, status, error FROM app_skill_runs \
                        WHERE skill_id = a.id AND status IN ('success', 'error', 'budget_exceeded') \
                        ORDER BY created_at DESC LIMIT 1) r ON true \
         LEFT JOIN LATERAL (SELECT status FROM app_skill_runs \
                        WHERE skill_id = a.id AND status IN ('success', 'error', 'budget_exceeded') \
                        ORDER BY created_at DESC OFFSET 1 LIMIT 1) p ON true \
         WHERE a.enabled AND a.archived_at IS NULL AND r.status = 'error' \
           AND NOT EXISTS (SELECT 1 FROM credentials c \
                            WHERE c.id = a.credential_id AND c.kind = 'source' \
                              AND c.status IN ('reauth_required', 'error')) \
         ORDER BY a.name",
    )
    .fetch_all(db.pool())
    .await?;
    Ok(worth_a_notice(rows))
}

/// Drops a failure that only says the service was down, unless the run
/// before it failed too.
fn worth_a_notice(rows: Vec<(String, String, Option<String>, bool)>) -> Vec<(String, String, Option<String>)> {
    rows.into_iter()
        .filter(|(_, _, error, previous_failed)| *previous_failed || !error.as_deref().is_some_and(is_outage))
        .map(|(id, name, error, _)| (id, name, error))
        .collect()
}

/// True when a run failed because the service behind it answered that it
/// was unavailable: a 502, 503 or 504, or api.virtues.com's `upstream_error`
/// for a vendor that did the same.
fn is_outage(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("upstream_error")
        || e.contains("502 bad gateway")
        || e.contains("503 service unavailable")
        || e.contains("504 gateway timeout")
}

/// A failure the owner can act on, in plain words, for the errors that
/// recur across skills. Anything else is quoted as the run reported it.
fn plain_failure(error: &str) -> Option<&'static str> {
    let e = error.to_ascii_lowercase();
    if e.contains("no virtues_api key") {
        Some("AI isn't connected. Connect it in Settings")
    } else if e.contains("embedding endpoint unreachable") {
        Some("Your server's embedding service isn't answering")
    } else if e.contains("failed to spawn") {
        Some("Its program is missing from your server")
    } else if e.contains("timed out") || e.contains("timeout") {
        Some("It ran out of time")
    } else if e.contains("invalid_grant") || e.contains("unauthorized") || e.contains(" 401") {
        Some("Its sign-in has expired. Connect the source again")
    } else if is_outage(error) {
        Some("The service it reads from isn't answering. It tries again on its own")
    } else if e.contains("connection refused") || e.contains("dns error") || e.contains("error sending request") {
        Some("It couldn't reach the service it needs")
    } else {
        None
    }
}

fn failed_skill_items(items: &mut Vec<AttentionItem>, rows: Vec<(String, String, Option<String>)>) {
    for (id, name, error) in rows {
        let why = error
            .as_deref()
            .map(|e| match plain_failure(e) {
                Some(plain) => plain.to_string(),
                None => {
                    let line = e.lines().next().unwrap_or(e);
                    line.split(". ").next().unwrap_or(line).trim_end_matches('.').trim().chars().take(160).collect::<String>()
                }
            })
            .filter(|e| !e.is_empty());
        // Keyed by the skill, not the run: a scheduled skill that keeps
        // failing makes a new run every few minutes, and the Mac app notifies
        // each new key. One failure episode is one notification.
        items.push(AttentionItem {
            key: format!("skill:{id}"),
            kind: "skill",
            title: format!("{name} didn't finish its last run"),
            body: match why {
                Some(why) => format!("{why}. Open it to see what happened."),
                None => "Open it to see what happened.".into(),
            },
            route: format!("/skill/{id}"),
        });
    }
}

/// `(skill id, name, run id, page id, page title, what the run said)` for each skill
/// with an unattended run since the owner last opened it that has something
/// to read: a page it wrote, or what a prompt skill said. A sync's or a
/// shipped skill's own report is left out, and so is a page a shipped
/// program writes (the wiki maintainer's articles, the day's page), so a run
/// that only keeps things current never lights the Inbox. A shipped prompt
/// skill's page, such as a weekly review, still does. One row per skill, its
/// latest such run.
type NewFromSkill = (String, String, String, Option<String>, Option<String>, Option<String>);

async fn new_from_skills(db: &Database) -> Result<Vec<NewFromSkill>> {
    Ok(sqlx::query_as(
        "SELECT DISTINCT ON (a.id) a.id, a.name, r.id, p.id, p.title, r.result_summary \
           FROM app_skills a \
           JOIN app_skill_runs r ON r.skill_id = a.id \
           LEFT JOIN app_skill_run_outputs o ON o.run_id = r.id AND o.kind = 'page' \
           LEFT JOIN app_pages p ON p.id = o.ref_id AND p.deleted_at IS NULL \
          WHERE a.enabled AND a.archived_at IS NULL \
            AND r.status = 'success' AND r.trigger IN ('cron', 'webhook', 'data') \
            AND r.started_at > coalesce(a.seen_at, '-infinity'::timestamptz) \
            AND ((p.id IS NOT NULL AND NOT (a.owner = 'system' AND a.command IS NOT NULL)) \
                 OR (a.owner <> 'system' AND a.agent IS NOT NULL AND btrim(coalesce(r.result_summary, '')) <> '')) \
          ORDER BY a.id, r.started_at DESC",
    )
    .fetch_all(db.pool())
    .await?)
}

/// A page a skill wrote opens the page, titled for the page and not for the
/// skill: "Wiki maintainer wrote Sam" read as if it wrote to Sam. The Inbox
/// shows the page itself on the right; `body` is for the notification.
fn new_skill_items(items: &mut Vec<AttentionItem>, rows: Vec<NewFromSkill>) {
    for (id, name, run_id, page_id, page, said) in rows {
        if let (Some(page_id), Some(page)) = (page_id, page) {
            items.push(AttentionItem {
                key: format!("skill_new:{run_id}"),
                kind: "skill_new",
                title: format!("New page: {page}"),
                body: format!("From {name}."),
                route: format!("/page/{page_id}"),
            });
            continue;
        }
        let said = said.unwrap_or_default();
        let line = said.lines().next().unwrap_or_default().trim();
        let body = if line.chars().count() > 160 {
            format!("{}…", line.chars().take(159).collect::<String>())
        } else {
            line.to_string()
        };
        items.push(AttentionItem {
            key: format!("skill_new:{run_id}"),
            kind: "skill_new",
            title: format!("{name} has something for you"),
            body,
            route: format!("/skill/{id}"),
        });
    }
}

/// The server's key opens none of its saved secrets (`secrets::check_key_at_start`).
/// First in the list, because every sign-in, password and key is unreadable
/// until it is fixed, and anything saved meanwhile is sealed with the wrong
/// key. The check runs once per start, so the item stays until a restart
/// with the right key. Putting the key back also changes what the restricted
/// database logins have to be, and only root can reset those, so the fix runs
/// `sudo virtues migrate` before the restart.
fn key_items(items: &mut Vec<AttentionItem>, check: Option<crate::secrets::KeyCheck>) {
    if !check.is_some_and(|c| c.opens_nothing()) {
        return;
    }
    items.push(AttentionItem {
        key: "key:wrong".into(),
        kind: "key",
        title: "Your server can't open its saved sign-ins and keys".into(),
        body: "The encryption key it started with isn't the one they were saved with. \
               Put back the virtues.env from your backup, run sudo virtues migrate, then restart your server."
            .into(),
        route: "/virtues/system".into(),
    });
}

fn update_items(items: &mut Vec<AttentionItem>) {
    let last = crate::cli::auto_update::last();
    if let Some(install) = last.install.filter(|i| !i.ok) {
        // Only while the box is still on the release it fell back to: once a
        // later install succeeds, `install` is that one, and this is gone.
        items.push(AttentionItem {
            key: format!("update:{}", install.to),
            kind: "update",
            title: "An update didn't install".into(),
            body: "Your server went back to the version it had, so nothing changed. Open Software to see what happened."
                .into(),
            route: "/virtues/devices/server".into(),
        });
    }
}

fn disk_items(items: &mut Vec<AttentionItem>, free: Option<u64>) {
    let Some(free) = free else { return };
    if free >= LOW_DISK_BYTES {
        return;
    }
    let gb = free as f64 / (1024.0 * 1024.0 * 1024.0);
    items.push(AttentionItem {
        key: "disk:low".into(),
        kind: "disk",
        title: "Your server is almost out of space".into(),
        body: format!(
            "{gb:.1} GB left. When it runs out, new data stops arriving. Open System to see what's using it."
        ),
        route: "/virtues/system".into(),
    });
}

fn backup_items(items: &mut Vec<AttentionItem>, state: &str, _age_seconds: Option<i64>) {
    let (title, body) = match state {
        "none" => (
            "Your server has no backup".to_string(),
            "If this disk fails, you lose everything on it.".to_string(),
        ),
        "never" => (
            "Your server hasn't backed up to the drive yet".to_string(),
            "Your server hasn't finished a backup to it. Open Backup to check the drive.".to_string(),
        ),
        "failing" => (
            "Backups are failing".to_string(),
            "Your server couldn't finish its last backup. Open Backup to see why.".to_string(),
        ),
        "stale" => {
            // No day count: a number that grows each day is an overdue alarm,
            // and the Backup page has the date for anyone who wants it.
            (
                "Your last backup is out of date".to_string(),
                "Plug in your backup drive. Open Backup to see when it last ran."
                    .to_string(),
            )
        }
        _ => return,
    };
    items.push(AttentionItem {
        key: format!("backup:{state}"),
        kind: "backup",
        title,
        body,
        route: "/virtues/backup".into(),
    });
}

/// `(credential id, name, status)` for every connection that needs the owner.
/// A ChatGPT plan whose sign-in ended is left out: it says so in the reply
/// that needed it, and "Open Sources to reconnect" would send the owner to
/// the wrong page.
async fn broken_sources(db: &Database) -> Result<Vec<(String, String, String)>> {
    Ok(sqlx::query_as(
        "SELECT id, name, status FROM credentials \
         WHERE kind = 'source' AND status IN ('reauth_required', 'error') \
           AND key <> $1 \
         ORDER BY name",
    )
    .bind(crate::api::chatgpt_plan::SOURCE_KEY)
    .fetch_all(db.pool())
    .await?)
}

fn source_items(items: &mut Vec<AttentionItem>, rows: Vec<(String, String, String)>) {
    for (id, name, status) in rows {
        let (title, body) = if status == "reauth_required" {
            (
                format!("{name} needs you to sign in again"),
                "Your server can't sync it until you reconnect. Open Sources to reconnect.".to_string(),
            )
        } else {
            (
                format!("{name} isn't connecting"),
                "Your server can't reach it. Open Sources to see why.".to_string(),
            )
        };
        items.push(AttentionItem {
            key: format!("source:{id}:{status}"),
            kind: "source",
            title,
            body,
            route: "/sources".into(),
        });
    }
}

/// `(short name, name)` for every connected service that stopped accepting
/// the owner's sign-in (`tools/connection.rs`).
async fn signed_out_connections(db: &Database) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT key, name FROM credentials \
         WHERE kind = 'connection' AND status = 'reauth_required' \
         ORDER BY name",
    )
    .fetch_all(db.pool())
    .await?)
}

fn connection_items(items: &mut Vec<AttentionItem>, rows: Vec<(String, String)>) {
    for (key, name) in rows {
        items.push(AttentionItem {
            key: format!("connection:{key}:reauth_required"),
            kind: "connection",
            title: format!("{name} needs you to sign in again"),
            body: "The assistant can't use it until you do. Open Sources to sign in.".to_string(),
            route: "/sources".into(),
        });
    }
}

/// The Mac collector's grants that stop a stream, and the streams each stops.
///
/// Full Disk Access lists web browsing too: the collector reads Safari's
/// history through the same switch, and a collector older than the
/// `safari_library` field reports only `full_disk_access`.
///
/// Accessibility is left out because without it app use still arrives, only
/// without window titles. The call-audio grants are left out because turning
/// them off is often the owner's own choice, and a source the owner stopped
/// gets no item.
const COLLECTOR_GRANTS: &[(&str, &[&str])] = &[
    ("full_disk_access", &["communication_message", "activity_web_browsing"]),
    ("safari_library", &["activity_web_browsing"]),
];

/// A Mac collector that says it cannot read something it sends.
#[derive(Debug, Clone)]
struct BlindCollector {
    device_id: String,
    /// The device page that shows its permissions: its Mac app's row while
    /// that app is paired, else the collector's own row.
    page: String,
    label: Option<String>,
    /// Only grants in [`COLLECTOR_GRANTS`].
    denied: Vec<String>,
    /// The local day of the newest text from a Mac. `None` when no text has
    /// ever arrived from one.
    last_text_on: Option<chrono::NaiveDate>,
}

/// Collectors reporting now that a grant in [`COLLECTOR_GRANTS`] is off.
///
/// "Reporting now" is `box_status::degraded_collectors`'s window, so this
/// list and `virtues status` name the same collectors. A stale self-report is
/// left out: it says what the collector could read some time ago, and the
/// silence rules below cover a collector that stopped reporting.
async fn blind_collectors(db: &Database) -> Result<Vec<BlindCollector>> {
    let pool = db.pool();
    let mut out = Vec::new();
    for d in crate::api::box_status::degraded_collectors(pool).await? {
        if d.stale {
            continue;
        }
        let denied: Vec<String> = d
            .denied
            .into_iter()
            .filter(|g| COLLECTOR_GRANTS.iter().any(|(name, _)| name == g))
            .collect();
        if denied.is_empty() {
            continue;
        }
        // absent-ok: a collector paired from the command line has no app row,
        // and one whose app was removed has none left. Its own page then shows
        // its permissions.
        let app: Option<String> = sqlx::query_scalar(
            "SELECT a.id FROM app_device c \
               JOIN app_device a ON a.id = c.device_info->>'installed_by' \
              WHERE c.id = $1 AND a.revoked_at IS NULL",
        )
        .bind(&d.device_id)
        .fetch_optional(pool)
        .await?;
        let last_text_on = if denied.iter().any(|g| g == "full_disk_access") {
            newest_mac_text_on(pool).await?
        } else {
            None
        };
        out.push(BlindCollector {
            page: app.unwrap_or_else(|| d.device_id.clone()),
            device_id: d.device_id,
            label: d.label,
            denied,
            last_text_on,
        });
    }
    Ok(out)
}

/// The local day of the newest text a Mac sent, in that day's own zone.
/// Texts do not say which Mac read them, so with two Macs this is the newer
/// of the two.
async fn newest_mac_text_on(pool: &sqlx::PgPool) -> Result<Option<chrono::NaiveDate>> {
    let at: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT max(occurred_at) FROM data_communication_message WHERE source_provider = 'mac'",
    )
    .fetch_one(pool)
    .await?;
    let Some(at) = at else { return Ok(None) };
    let zone = crate::sessionize::messages::zone_at(pool, at).await?;
    Ok(Some(at.with_timezone(&zone).date_naive()))
}

/// One item per blocked stream, saying since when and the one step that
/// fixes it.
///
/// The texts item needs a text to have arrived once. `canReadMessagesDB`
/// reports `false` on a Mac with no Messages database at all, and that Mac
/// has stopped nothing. Setup and the Sources page cover a collector that
/// was never granted. Safari's item is left out when the texts item is
/// raised, because the same switch brings both back and one problem is one
/// item.
fn collector_items(items: &mut Vec<AttentionItem>, rows: Vec<BlindCollector>) {
    // The fix, as the collector's entry appears in System Settings. A build
    // that replaced the binary keeps the old switch on, so the second
    // sentence matters as much as the first.
    let step = |label: &Option<String>| {
        let on = label.as_deref().map(|l| format!(" on {l}")).unwrap_or_default();
        format!(
            "Turn on virtues-collector in System Settings → Privacy & Security → Full Disk Access{on}. \
             If it already looks on, remove it and add it again."
        )
    };
    for c in rows {
        let has = |grant: &str| c.denied.iter().any(|g| g == grant);
        let route = format!("/virtues/devices/{}", c.page);
        let mut texts = false;
        if has("full_disk_access") {
            if let Some(day) = c.last_text_on {
                texts = true;
                items.push(AttentionItem {
                    key: format!("collector:{}:full_disk_access", c.device_id),
                    kind: "source",
                    title: format!("Texts stopped arriving from your Mac on {}", day.format("%B %-d")),
                    body: format!("{} Texts from the gap arrive on their own.", step(&c.label)),
                    route: route.clone(),
                });
            }
        }
        if !texts && has("safari_library") {
            items.push(AttentionItem {
                key: format!("collector:{}:safari_library", c.device_id),
                kind: "source",
                title: "Safari history stopped arriving from your Mac".into(),
                body: format!("{} Your Safari history catches up on its own.", step(&c.label)),
                route,
            });
        }
    }
}

/// Take out the quiet-stream items a collector item already explains.
///
/// "Messages stopped arriving" after three quiet days is a guess at a cause
/// the collector named within minutes. Both would reach the Inbox and each
/// would notify, so the one with the cause stays.
fn fold_explained_streams(items: &mut Vec<AttentionItem>) {
    let explained: std::collections::HashSet<String> = items
        .iter()
        .filter_map(|i| i.key.strip_prefix("collector:"))
        .filter_map(|rest| rest.rsplit(':').next())
        .flat_map(|grant| {
            COLLECTOR_GRANTS
                .iter()
                .filter(move |(name, _)| *name == grant)
                .flat_map(|(_, streams)| streams.iter())
        })
        .map(|stream| format!("stream-quiet:{stream}"))
        .collect();
    items.retain(|i| !explained.contains(&i.key));
}

/// How far ahead the owner hears that a sign-in is ending. Long enough to
/// see it on a weekday, and the session still works until then.
const EXPIRY_WARNING_DAYS: i64 = 3;

/// `(credential id, name, expires_at)` for working sign-ins that end soon.
/// Only sessions: an OAuth credential has `next_refresh_at` and renews itself.
async fn expiring_sources(db: &Database) -> Result<Vec<(String, String, chrono::DateTime<chrono::Utc>)>> {
    Ok(sqlx::query_as(
        "SELECT id, name, expires_at FROM credentials \
         WHERE kind = 'source' AND status = 'active' AND next_refresh_at IS NULL \
           AND expires_at IS NOT NULL \
           AND expires_at < now() + make_interval(days => $1) \
         ORDER BY expires_at",
    )
    .bind(EXPIRY_WARNING_DAYS as i32)
    .fetch_all(db.pool())
    .await?)
}

fn expiring_items(
    items: &mut Vec<AttentionItem>,
    rows: Vec<(String, String, chrono::DateTime<chrono::Utc>)>,
    now: chrono::DateTime<chrono::Utc>,
) {
    for (id, name, expires_at) in rows {
        let left = expires_at - now;
        let when = match left.num_hours() {
            h if h <= 0 => "has ended".to_string(),
            h if h < 24 => "ends within a day".to_string(),
            h if h < 48 => "ends tomorrow".to_string(),
            h => format!("ends in {} days", (h + 23) / 24),
        };
        items.push(AttentionItem {
            key: format!("source:{id}:expiring:{}", expires_at.timestamp()),
            kind: "source",
            title: format!("{name} needs you to sign in again soon"),
            body: format!(
                "Your server's sign-in to it {when}. Open Sources and reconnect to keep it syncing."
            ),
            route: "/sources".into(),
        });
    }
}

/// How long a whole source must be silent before it is an alarm. One quiet
/// day is a weekend; two in a row from every stream it writes is a pipe.
const SOURCE_QUIET_DAYS: i64 = 2;

fn stream_items(items: &mut Vec<AttentionItem>, streams: &[crate::api::stream_health::StreamHealth]) {
    // A stream whose writer keeps failing is a known fault, reported as one.
    for s in streams.iter().filter(|s| s.connected && s.status == "blocked") {
        items.push(AttentionItem {
            key: format!("stream:{}:blocked", s.name),
            kind: "stream",
            title: format!("{} can't sync", s.display_name),
            body: "Your server's sync for it keeps failing. Open Sources to see why.".into(),
            route: "/sources".into(),
        });
    }

    // Silence is judged per SOURCE, not per stream. Many streams are sparse
    // by nature (workouts, calendar events, bookmarks), and "Workouts stopped
    // arriving" after two days without a workout would be a false alarm. A
    // source whose every stream has gone quiet, though, is the failure that
    // actually happens: the Mac collector stopped, the phone app was killed,
    // a sync lost its permission.
    let mut by_source: std::collections::BTreeMap<&str, Vec<&crate::api::stream_health::StreamHealth>> =
        Default::default();
    for s in streams.iter().filter(|s| s.connected) {
        if let Some(source) = s.provided_by.first() {
            by_source.entry(source.as_str()).or_default().push(s);
        }
    }
    let now = chrono::Utc::now();
    for (source, streams) in by_source {
        if streams.iter().any(|s| s.status == "live" || s.status == "blocked") {
            continue;
        }
        // Only a source that was flowing recently: `stalled` means it had
        // data in the last 30 days. Older silence is a source nobody uses.
        if !streams.iter().any(|s| s.status == "stalled") {
            continue;
        }
        let Some(newest) = streams.iter().filter_map(|s| s.last_ingest).max() else {
            continue;
        };
        let days = (now - newest).num_days();
        if days < SOURCE_QUIET_DAYS {
            continue;
        }
        items.push(AttentionItem {
            key: format!("source-quiet:{source}"),
            kind: "stream",
            title: format!("{source} stopped sending data"),
            body: format!(
                "Your server hasn't received anything from it for {days} days. Open Sources to see why."
            ),
            route: "/sources".into(),
        });
    }
}

/// Days of arrivals read to judge a stream's rhythm: the 30 before it went
/// quiet, plus up to `QUIET_MAX_DAYS` of quiet.
const RHYTHM_WINDOW_DAYS: i64 = 75;
/// The days before a stream went quiet that set its rhythm.
const RHYTHM_DAYS: usize = 30;
/// A stream must have arrived on this many of those days to have a rhythm at
/// all; sparser ones (workouts, bookmarks) are never flagged on their own.
const RHYTHM_MIN_ARRIVALS: usize = 6;
/// Never flag a gap shorter than this, however steady the stream.
const QUIET_MIN_DAYS: i64 = 3;
/// Past this the silence is a stream nobody uses, as for a whole source.
const QUIET_MAX_DAYS: i64 = 30;

/// One stream gone quiet while its source still sends others.
///
/// `stream_items` judges silence per source, so a phone that keeps sending
/// steps hides the sleep and heart rate it stopped sending: a watch set aside
/// took both, and nothing said so for six weeks. A stream is judged against its
/// own rhythm instead of a fixed threshold, because streams arrive at different
/// paces (heart rate daily, sleep in batches every few days): it is quiet when
/// it has gone twice its longest gap of the month before, and at least
/// `QUIET_MIN_DAYS`. A stream whose whole source is quiet is left to that
/// source's item, so one stopped device is one item.
fn quiet_stream_items(
    items: &mut Vec<AttentionItem>,
    streams: &[crate::api::stream_health::StreamHealth],
    arrivals: &crate::api::stream_health::StreamDaysResponse,
) {
    let quiet_sources: std::collections::HashSet<String> = items
        .iter()
        .filter_map(|i| i.key.strip_prefix("source-quiet:").map(str::to_string))
        .collect();
    let today = arrivals.start + chrono::Duration::days(arrivals.days - 1);
    let width = arrivals.days as usize;

    for s in streams.iter().filter(|s| s.connected && !s.derived && s.status != "blocked") {
        let Some(source) = s.provided_by.first() else { continue };
        if quiet_sources.contains(source) {
            continue;
        }
        // Every provider's rows, one count per day.
        let mut days = vec![0i64; width];
        for row in arrivals.streams.iter().filter(|r| r.name == s.name) {
            for (d, n) in days.iter_mut().zip(&row.days) {
                *d += n;
            }
        }
        let Some(last) = days.iter().rposition(|&n| n > 0) else { continue };
        let quiet = (width - 1 - last) as i64;
        if !(QUIET_MIN_DAYS..=QUIET_MAX_DAYS).contains(&quiet) {
            continue;
        }
        let from = (last + 1).saturating_sub(RHYTHM_DAYS);
        let arrived: Vec<usize> = (from..=last).filter(|&i| days[i] > 0).collect();
        if arrived.len() < RHYTHM_MIN_ARRIVALS {
            continue;
        }
        let longest_gap = arrived.windows(2).map(|w| (w[1] - w[0]) as i64).max().unwrap_or(1);
        if quiet < (2 * longest_gap).max(QUIET_MIN_DAYS) {
            continue;
        }
        let since = (today - chrono::Duration::days(quiet)).format("%B %-d");
        items.push(AttentionItem {
            key: format!("stream-quiet:{}", s.name),
            kind: "stream",
            title: format!("{} stopped arriving", s.display_name),
            body: format!(
                "Nothing since {since}, though {source} still sends other data. \
                 If you set aside the device that records it, there's nothing to fix. \
                 Otherwise, open Sources to check."
            ),
            route: "/sources".into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_key_is_one_item_and_a_right_or_unchecked_one_says_nothing() {
        use crate::secrets::KeyCheck;
        let mut items = vec![];
        key_items(&mut items, None);
        key_items(&mut items, Some(KeyCheck { tried: 0, opened: 0 }));
        key_items(&mut items, Some(KeyCheck { tried: 5, opened: 4 }));
        assert!(items.is_empty(), "{items:?}");

        key_items(&mut items, Some(KeyCheck { tried: 5, opened: 0 }));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "key:wrong");
        assert_eq!(items[0].kind, "key");
        // A restart alone leaves the database logins on the old key.
        assert!(items[0].body.contains("sudo virtues migrate"), "{}", items[0].body);
    }

    #[test]
    fn plenty_of_disk_says_nothing() {
        let mut items = vec![];
        disk_items(&mut items, Some(LOW_DISK_BYTES));
        disk_items(&mut items, None);
        assert!(items.is_empty());
    }

    #[test]
    fn low_disk_says_how_much_is_left() {
        let mut items = vec![];
        disk_items(&mut items, Some(3 * 1024 * 1024 * 1024));
        assert_eq!(items.len(), 1);
        assert!(items[0].body.starts_with("3.0 GB left"), "{}", items[0].body);
    }

    #[test]
    fn a_healthy_backup_says_nothing_and_each_problem_has_its_own_key() {
        let mut items = vec![];
        backup_items(&mut items, "ok", Some(3600));
        assert!(items.is_empty());
        for state in ["none", "never", "failing", "stale"] {
            backup_items(&mut items, state, Some(4 * 86_400));
        }
        let keys: Vec<_> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["backup:none", "backup:never", "backup:failing", "backup:stale"]);
        assert_eq!(items[3].title, "Your last backup is out of date");
    }

    #[test]
    fn a_hidden_item_stays_hidden_while_its_condition_holds_and_its_later_runs() {
        let now = chrono::Utc::now();
        let shown = vec!["backup:none".to_string(), "disk:low".to_string()];
        let hidden = vec![
            ("backup:none".to_string(), None),
            ("disk:low".to_string(), Some(now + chrono::Duration::hours(3))),
        ];
        let (gone, hide) = sort_hidden(&shown, hidden, now);
        assert!(gone.is_empty(), "{gone:?}");
        assert_eq!(hide, ["backup:none", "disk:low"]);
    }

    #[test]
    fn a_hidden_item_is_forgotten_when_its_later_ends_or_its_condition_does() {
        let now = chrono::Utc::now();
        let shown = vec!["disk:low".to_string()];
        let hidden = vec![
            ("disk:low".to_string(), Some(now - chrono::Duration::minutes(1))),
            // The drive was plugged in: "Don't back up" no longer applies,
            // so a later "backup:none" is shown again.
            ("backup:none".to_string(), None),
        ];
        let (gone, hide) = sort_hidden(&shown, hidden, now);
        assert_eq!(gone, ["disk:low", "backup:none"]);
        assert!(hide.is_empty(), "{hide:?}");
    }

    #[test]
    fn only_backup_and_a_skill_result_can_be_turned_off_and_a_key_cannot_be_hidden() {
        assert_eq!(hide_choices("backup"), ["later", "off"]);
        assert_eq!(hide_choices("disk"), ["later"]);
        assert_eq!(hide_choices("update"), ["later"]);
        assert_eq!(hide_choices("skill_new"), ["off"]);
        assert!(hide_choices("key").is_empty());
        assert!(hide_choices("source").is_empty());
    }

    #[test]
    fn a_source_needing_sign_in_is_named() {
        let mut items = vec![];
        source_items(
            &mut items,
            vec![("cred_1".into(), "Google Calendar".into(), "reauth_required".into())],
        );
        assert_eq!(items[0].title, "Google Calendar needs you to sign in again");
        assert_eq!(items[0].key, "source:cred_1:reauth_required");
    }

    #[test]
    fn a_connection_needing_sign_in_is_named() {
        let mut items = vec![];
        connection_items(&mut items, vec![("linear".into(), "Linear".into())]);
        assert_eq!(items[0].title, "Linear needs you to sign in again");
        assert_eq!((items[0].key.as_str(), items[0].route.as_str()), ("connection:linear:reauth_required", "/sources"));
    }

    fn stream(name: &str, source: &str, status: &str, days_ago: i64) -> crate::api::stream_health::StreamHealth {
        crate::api::stream_health::StreamHealth {
            name: name.into(),
            display_name: name.into(),
            domain: String::new(),
            status: status.into(),
            total: 10,
            count_24h: 0,
            count_7d: 0,
            last_event: None,
            last_ingest: Some(chrono::Utc::now() - chrono::Duration::days(days_ago)),
            provided_by: vec![source.into()],
            connected: true,
            derived: false,
            blocked_reason: None,
            coverage: None,
        }
    }

    /// Arrivals for one stream over `RHYTHM_WINDOW_DAYS`, oldest first,
    /// arriving on the given days-ago and nothing else.
    fn arrivals(name: &str, days_ago: &[i64]) -> crate::api::stream_health::StreamDays {
        let width = RHYTHM_WINDOW_DAYS as usize;
        let mut days = vec![0; width];
        for &ago in days_ago {
            days[width - 1 - ago as usize] = 1;
        }
        crate::api::stream_health::StreamDays {
            name: name.into(),
            display_name: name.into(),
            provider: "ios".into(),
            days,
        }
    }

    fn window(rows: Vec<crate::api::stream_health::StreamDays>) -> crate::api::stream_health::StreamDaysResponse {
        crate::api::stream_health::StreamDaysResponse {
            start: chrono::NaiveDate::from_ymd_opt(2026, 7, 1).unwrap(),
            days: RHYTHM_WINDOW_DAYS,
            streams: rows,
        }
    }

    #[test]
    fn a_steady_stream_that_stops_is_flagged_while_its_source_still_sends() {
        let mut items = vec![];
        // Heart rate arrived daily until 5 days ago; steps still arrive.
        let heart: Vec<i64> = (5..40).collect();
        let steps: Vec<i64> = (0..40).collect();
        stream_items(
            &mut items,
            &[stream("Heart rate", "iPhone", "idle", 5), stream("Steps", "iPhone", "live", 0)],
        );
        quiet_stream_items(
            &mut items,
            &[stream("Heart rate", "iPhone", "idle", 5), stream("Steps", "iPhone", "live", 0)],
            &window(vec![arrivals("Heart rate", &heart), arrivals("Steps", &steps)]),
        );
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].title, "Heart rate stopped arriving");
        assert_eq!(items[0].key, "stream-quiet:Heart rate");
    }

    #[test]
    fn a_stream_is_judged_against_its_own_rhythm() {
        // Sleep arrives in batches every few days, up to six apart.
        let sleep: Vec<i64> = vec![10, 14, 20, 23, 27, 30, 36, 40];
        let mut items = vec![];
        let s = [stream("Sleep", "iPhone", "idle", 10)];
        quiet_stream_items(&mut items, &s, &window(vec![arrivals("Sleep", &sleep)]));
        assert!(items.is_empty(), "10 days is under twice its 6-day gap: {items:?}");

        let later: Vec<i64> = sleep.iter().map(|d| d + 3).collect();
        let s = [stream("Sleep", "iPhone", "idle", 13)];
        quiet_stream_items(&mut items, &s, &window(vec![arrivals("Sleep", &later)]));
        assert_eq!(items.len(), 1, "13 days is past twice its 6-day gap");
    }

    #[test]
    fn a_sparse_stream_or_an_old_silence_says_nothing() {
        let mut items = vec![];
        // Workouts: four in a month, then a quiet week.
        let s = [stream("Workouts", "iPhone", "idle", 7)];
        quiet_stream_items(&mut items, &s, &window(vec![arrivals("Workouts", &[7, 15, 22, 30])]));
        // A daily stream quiet for six weeks is a stream nobody uses now.
        let old: Vec<i64> = (42..72).collect();
        let s = [stream("Heart rate", "iPhone", "idle", 42)];
        quiet_stream_items(&mut items, &s, &window(vec![arrivals("Heart rate", &old)]));
        assert!(items.is_empty(), "{items:?}");
    }

    #[test]
    fn one_quiet_stream_is_not_an_alarm_but_a_quiet_source_is() {
        let mut items = vec![];
        // Workouts are quiet; the phone's other stream is live.
        stream_items(
            &mut items,
            &[stream("workouts", "iPhone", "stalled", 5), stream("location", "iPhone", "live", 0)],
        );
        assert!(items.is_empty(), "{items:?}");

        // Every stream the Mac writes has been silent for three days.
        stream_items(
            &mut items,
            &[stream("messages", "Mac", "stalled", 3), stream("apps", "Mac", "stalled", 4)],
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Mac stopped sending data");
        assert!(items[0].body.contains("for 3 days"), "{}", items[0].body);
    }

    #[test]
    fn an_ending_sign_in_is_named_with_the_time_left() {
        let now = chrono::Utc::now();
        let mut items = Vec::new();
        expiring_items(
            &mut items,
            vec![
                ("cred_a".into(), "Grok".into(), now + chrono::Duration::hours(60)),
                ("cred_b".into(), "X".into(), now + chrono::Duration::hours(30)),
                ("cred_c".into(), "Instagram".into(), now + chrono::Duration::hours(5)),
                ("cred_d".into(), "Claude".into(), now - chrono::Duration::hours(1)),
            ],
            now,
        );
        let bodies: Vec<&str> = items.iter().map(|i| i.body.as_str()).collect();
        assert!(bodies[0].contains("ends in 3 days"), "{}", bodies[0]);
        assert!(bodies[1].contains("ends tomorrow"), "{}", bodies[1]);
        assert!(bodies[2].contains("ends within a day"), "{}", bodies[2]);
        assert!(bodies[3].contains("has ended"), "{}", bodies[3]);
        assert_eq!(items[0].title, "Grok needs you to sign in again soon");
        assert!(items[0].key.starts_with("source:cred_a:expiring:"));
    }

    fn blind(denied: &[&str], last_text_on: Option<chrono::NaiveDate>) -> BlindCollector {
        BlindCollector {
            device_id: "dev_collector".into(),
            page: "dev_app".into(),
            label: Some("office-imac.local".into()),
            denied: denied.iter().map(|g| g.to_string()).collect(),
            last_text_on,
        }
    }

    #[test]
    fn a_mac_that_lost_full_disk_access_says_when_texts_stopped_and_the_step() {
        let day = chrono::NaiveDate::from_ymd_opt(2025, 3, 4).unwrap();
        let mut items = vec![];
        collector_items(&mut items, vec![blind(&["full_disk_access", "safari_library"], Some(day))]);
        assert_eq!(items.len(), 1, "one switch, one item: {items:?}");
        assert_eq!(items[0].title, "Texts stopped arriving from your Mac on March 4");
        assert_eq!(items[0].key, "collector:dev_collector:full_disk_access");
        assert_eq!(items[0].route, "/virtues/devices/dev_app");
        assert!(items[0].body.starts_with("Turn on virtues-collector in System Settings"), "{}", items[0].body);
        assert!(items[0].body.contains("on office-imac.local."), "{}", items[0].body);
        // A notification body is cut at 200 characters; the step must fit.
        assert!(items[0].body.chars().count() <= 200, "{}", items[0].body.chars().count());
    }

    #[test]
    fn a_mac_with_no_texts_ever_or_a_report_without_a_stopping_grant_says_nothing() {
        let mut items = vec![];
        // No Messages database reads as no Full Disk Access, and stops nothing.
        collector_items(&mut items, vec![blind(&["full_disk_access"], None)]);
        assert!(items.is_empty(), "{items:?}");

        collector_items(&mut items, vec![blind(&["safari_library"], None)]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Safari history stopped arriving from your Mac");
        assert_eq!(items[0].key, "collector:dev_collector:safari_library");
    }

    #[test]
    fn a_quiet_stream_the_collector_explains_is_one_item() {
        let quiet = |stream: &str| AttentionItem {
            key: format!("stream-quiet:{stream}"),
            kind: "stream",
            title: format!("{stream} stopped arriving"),
            body: String::new(),
            route: "/sources".into(),
        };
        let day = chrono::NaiveDate::from_ymd_opt(2025, 3, 4).unwrap();
        let mut items = vec![quiet("heart_rate"), quiet("communication_message"), quiet("activity_web_browsing")];
        collector_items(&mut items, vec![blind(&["full_disk_access"], Some(day))]);
        fold_explained_streams(&mut items);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["stream-quiet:heart_rate", "collector:dev_collector:full_disk_access"]);

        // With no collector item, the quiet items stay.
        let mut items = vec![quiet("communication_message")];
        fold_explained_streams(&mut items);
        assert_eq!(items.len(), 1);
    }

    /// The stopped feed end to end: a Mac collector reporting now that it
    /// can't read Messages, after texts had been arriving from it, is an item
    /// that opens its Mac's page and names the last day a text arrived. A
    /// collector that stopped reporting, or whose report is stale, is not.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_collector_that_cannot_read_messages_reaches_the_attention_list(pool: sqlx::PgPool) {
        let owner = crate::middleware::http::OWNER_USER_ID;
        let denied = serde_json::json!({
            "full_disk_access": false, "accessibility": true,
            "denied": ["full_disk_access"], "stale": false,
            "checked_at": "2025-03-06T12:00:00Z"
        });
        let stale = serde_json::json!({
            "full_disk_access": false, "denied": ["full_disk_access"], "stale": true
        });
        for (id, label, info, seen) in [
            ("dev_app", "Office iMac", serde_json::json!({}), "now()"),
            ("dev_blind", "office-imac.local", serde_json::json!({"installed_by": "dev_app", "permissions": denied.clone()}), "now()"),
            ("dev_old", "old-build.local", serde_json::json!({"permissions": denied}), "now() - interval '2 hours'"),
            ("dev_stale", "stale.local", serde_json::json!({"permissions": stale}), "now()"),
        ] {
            sqlx::query(&format!(
                "INSERT INTO app_device (id, user_id, kind, label, source_id, device_info, last_seen_at) \
                 VALUES ($1, $2, 'desktop_app', $3, CASE WHEN $1 = 'dev_app' THEN NULL ELSE 'mac' END, $4, {seen})"
            ))
            .bind(id)
            .bind(owner)
            .bind(label)
            .bind(info)
            .execute(&pool)
            .await
            .unwrap();
        }
        let db = Database::from_pool(pool.clone());

        // Before any text has arrived, the report alone raises nothing.
        let rows = blind_collectors(&db).await.unwrap();
        let ids: Vec<&str> = rows.iter().map(|r| r.device_id.as_str()).collect();
        assert_eq!(ids, ["dev_blind"], "only the live, fresh report: {rows:?}");
        let mut items = vec![];
        collector_items(&mut items, rows);
        assert!(items.is_empty(), "{items:?}");

        for (id, at) in [("msg_a", "2025-03-03T12:00:00Z"), ("msg_b", "2025-03-04T12:00:00Z")] {
            sqlx::query(
                "INSERT INTO data_communication_message \
                   (id, message_id, channel, from_identifier, occurred_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $1, 'imessage', '+15125550101', $2::timestamptz, $1, 'imessage', 'mac')",
            )
            .bind(id)
            .bind(at)
            .execute(&pool)
            .await
            .unwrap();
        }
        let mut items = vec![];
        collector_items(&mut items, blind_collectors(&db).await.unwrap());
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].title, "Texts stopped arriving from your Mac on March 4");
        assert_eq!(items[0].route, "/virtues/devices/dev_app", "the Mac's page, where its collector folds in");

        // Granted again: the next report clears it.
        sqlx::query(
            "UPDATE app_device SET device_info = jsonb_set(device_info, '{permissions}', \
               '{\"full_disk_access\": true, \"denied\": [], \"stale\": false}'::jsonb) WHERE id = 'dev_blind'",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(blind_collectors(&db).await.unwrap().is_empty());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_sessions_ending_soon_are_listed(pool: sqlx::PgPool) {
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext, expires_at, next_refresh_at) VALUES \
             ('cred_soon', 'grok', 'Grok', 'active', 'x', now() + interval '2 days', NULL), \
             ('cred_later', 'x', 'X', 'active', 'x', now() + interval '20 days', NULL), \
             ('cred_oauth', 'google', 'Google', 'active', 'x', now() + interval '1 hour', now()), \
             ('cred_broken', 'instagram', 'Instagram', 'reauth_required', 'x', now() + interval '1 day', NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let db = Database::from_pool(pool);
        let ids: Vec<String> = expiring_sources(&db).await.unwrap().into_iter().map(|r| r.0).collect();
        assert_eq!(ids, ["cred_soon"]);
    }

    #[test]
    fn a_search_model_change_is_one_quiet_line_until_it_finishes() {
        let mut items = vec![];
        search_rebuild_items(&mut items, None);
        assert!(items.is_empty());
        search_rebuild_items(&mut items, Some("embeddinggemma-2".into()));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "search_rebuild:embeddinggemma-2");
        assert_eq!(items[0].route, "/virtues/search");
        assert!(!items[0].body.chars().any(|c| c.is_ascii_digit()), "no counts: {}", items[0].body);
    }

    #[test]
    fn an_skill_item_opens_its_skill_and_says_what_happened() {
        let mut items = vec![];
        failed_skill_items(&mut items, vec![("tides".into(), "Tides".into(), Some("its SQL failed: relation does not exist\nmore".into()))]);
        new_skill_items(&mut items, vec![
            ("evening-notes".into(), "Evening notes".into(), "run_2".into(), Some("page_9".into()), Some("Tuesday, 3 March".into()), None),
            ("garden".into(), "Garden".into(), "run_3".into(), None, None, Some("The tomatoes are ready.\nAnd more.".into())),
        ]);
        assert_eq!(items[0].route, "/skill/tides");
        assert_eq!(items[0].body, "its SQL failed: relation does not exist. Open it to see what happened.");
        assert_eq!(items[1].title, "New page: Tuesday, 3 March");
        assert_eq!(items[1].route, "/page/page_9", "a written page opens the page, not the skill");
        assert_eq!(items[2].route, "/skill/garden");
        assert_eq!((items[2].title.as_str(), items[2].body.as_str()), ("Garden has something for you", "The tomatoes are ready."));
        assert_ne!(items[1].key, items[2].key);

        // A failure that recurs across skills is said in plain words.
        let mut items = vec![];
        failed_skill_items(&mut items, vec![("a".into(), "Weather sync".into(), Some("failed to spawn action command: No such file or directory (os error 2)".into()))]);
        assert_eq!(items[0].body, "Its program is missing from your server. Open it to see what happened.");
        assert_eq!(items[0].key, "skill:a", "one key per skill, so a run that fails again is not a new notice");

        // The embedder's startup error names a Linux command; the notice says what is wrong.
        let mut items = vec![];
        failed_skill_items(&mut items, vec![("e".into(), "Embedding index".into(), Some("Error: embedding endpoint unreachable at http://127.0.0.1:18181 — nothing accepted a connection; check: systemctl status virtues-embed".into()))]);
        assert_eq!(items[0].body, "Your server's embedding service isn't answering. Open it to see what happened.");

        // A run started by hand before AI is connected says how to fix it.
        let mut items = vec![];
        failed_skill_items(&mut items, vec![("m".into(), "Evening notes".into(), Some("Connection failed: no virtues_api key — link a subscription first".into()))]);
        assert_eq!(items[0].body, "AI isn't connected. Connect it in Settings. Open it to see what happened.");

        // A vendor that was down is said in plain words, never as its JSON.
        let mut items = vec![];
        let outage = r#"Error: Gmail history returned 502 Bad Gateway: {"code":"upstream_error","upstream_status":503}"#;
        failed_skill_items(&mut items, vec![("g".into(), "Gmail sync".into(), Some(outage.into()))]);
        assert_eq!(items[0].body, "The service it reads from isn't answering. It tries again on its own. Open it to see what happened.");
    }

    #[test]
    fn an_outage_waits_for_a_second_failed_run() {
        let outage = Some(r#"Error: Gmail history returned 502 Bad Gateway: {"code":"upstream_error","upstream_status":503}"#.to_string());
        let other = Some("its SQL failed: relation does not exist".to_string());
        let rows = vec![
            ("once".into(), "Once".into(), outage.clone(), false),
            ("twice".into(), "Twice".into(), outage, true),
            ("sql".into(), "Sql".into(), other, false),
        ];
        let ids: Vec<String> = worth_a_notice(rows).into_iter().map(|r| r.0).collect();
        assert_eq!(ids, ["twice", "sql"]);
    }

    /// A scheduled run with something to read is in the Inbox until the
    /// owner opens the skill; a failed sync is there until a run succeeds;
    /// and the rows a run wrote add up on the run.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn skill_results_and_failures_reach_the_inbox(pool: sqlx::PgPool) {
        let db = Database::from_pool(pool.clone());
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, enabled) VALUES \
             ('review', 'Week in review', 'ai', 'Write the review.', TRUE), \
             ('sync', 'Calendar sync', 'system', NULL, TRUE), \
             ('quiet', 'Quiet', 'system', 'Think.', TRUE)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, agent, command, enabled) VALUES \
             ('keeper', 'Article keeper', 'system', 'Write the article.', '[\"article_keeper\"]', TRUE), \
             ('weekly', 'Weekly notes', 'system', 'Write the week.', NULL, TRUE)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let run = |id: &'static str, skill: &'static str, status: &'static str, trigger: &'static str, said: Option<&'static str>, secs: f64| {
            let pool = pool.clone();
            async move {
                sqlx::query(
                    "INSERT INTO app_skill_runs (id, skill_id, status, trigger, result_summary, error, started_at) \
                     VALUES ($1, $2, $3, $4, $5, CASE WHEN $3 = 'error' THEN 'token expired. sign in again' END, now() - make_interval(secs => $6))",
                )
                .bind(id).bind(skill).bind(status).bind(trigger).bind(said).bind(secs)
                .execute(&pool).await.unwrap();
            }
        };
        run("run_r1", "review", "success", "cron", Some("Your week was mostly meetings."), 60.0).await;
        run("run_r2", "review", "success", "manual", Some("Started by hand."), 30.0).await;
        run("run_q1", "quiet", "success", "cron", Some("A shipped skill's own report."), 30.0).await;
        run("run_s1", "sync", "error", "cron", None, 30.0).await;
        // A shipped skill with a program, like the wiki maintainer, whose
        // prompt part writes the page, is upkeep. A shipped prompt skill's
        // page is for you.
        run("run_k1", "keeper", "success", "cron", None, 20.0).await;
        run("run_w1", "weekly", "success", "cron", None, 20.0).await;
        for (id, run_id, title) in [("pg_k1", "run_k1", "Nick"), ("pg_w1", "run_w1", "Your week")] {
            sqlx::query("INSERT INTO app_pages (id, title) VALUES ($1, $2)").bind(id).bind(title).execute(&pool).await.unwrap();
            crate::scheduler::skills::record_page_output(&pool, run_id, id, crate::scheduler::skills::RunChange::Made).await.unwrap();
        }

        let new = new_from_skills(&db).await.unwrap();
        let runs: Vec<&str> = new.iter().map(|n| n.2.as_str()).collect();
        assert_eq!(runs, ["run_r1", "run_w1"], "the unattended run and the shipped prompt skill's page: {new:?}");
        sqlx::query("UPDATE app_skills SET enabled = FALSE WHERE id = 'weekly'").execute(&pool).await.unwrap();
        let failed = failed_skills(&db).await.unwrap();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, "sync");

        crate::scheduler::skills::mark_seen(&pool, "review").await.unwrap();
        assert!(new_from_skills(&db).await.unwrap().is_empty(), "opening the skill clears it");
        run("run_s2", "sync", "success", "cron", Some("Synced 4."), 10.0).await;
        assert!(failed_skills(&db).await.unwrap().is_empty(), "a later success clears it");

        // A sync that fails because its sign-in ended is the sign-in's item.
        sqlx::query(
            "INSERT INTO credentials (id, key, name, status, secrets_ciphertext) VALUES \
             ('cred_gone', 'instagram', 'Instagram', 'active', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE app_skills SET credential_id = 'cred_gone' WHERE id = 'sync'")
            .execute(&pool)
            .await
            .unwrap();
        run("run_s3", "sync", "error", "cron", None, 5.0).await;
        assert_eq!(failed_skills(&db).await.unwrap().len(), 1, "a failure with a working sign-in is the skill's");
        sqlx::query("UPDATE credentials SET status = 'reauth_required' WHERE id = 'cred_gone'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(failed_skills(&db).await.unwrap().is_empty(), "the sign-in's own item covers it");
        assert_eq!(broken_sources(&db).await.unwrap().len(), 1);

        crate::scheduler::skills::record_rows_output(&pool, "run_r1", "water.drinks", 2).await.unwrap();
        crate::scheduler::skills::record_rows_output(&pool, "run_r1", "water.drinks", 3).await.unwrap();
        let made = crate::scheduler::skills::made_by_runs(&pool, &["run_r1".to_string()]).await.unwrap();
        assert_eq!(made["run_r1"][0].count, 5);
        assert!(crate::scheduler::skills::run_made_rows(&pool, "run_r1").await.unwrap());
    }
}
