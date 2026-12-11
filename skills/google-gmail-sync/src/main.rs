//! Gmail sync.
//!
//! Cron-driven, per-credential. Two modes, chosen by what the saved state
//! holds:
//!
//! * **History** (the normal run). `history_id` is set, so one
//!   `users.history.list` call returns everything that changed since the last
//!   run: messages added, labels added or removed, messages deleted. A quiet
//!   run costs one request. New messages are fetched in full; label changes
//!   and deletions update rows already stored.
//! * **Baseline** (first run, or Gmail no longer has our `history_id`). Read
//!   the profile for the address and the current `historyId`, then list
//!   message ids with `after:<last_sync_unix>` (30 days on a first run) and
//!   fetch them. The `historyId` is read before the listing, so anything that
//!   arrives during it shows up again in the next history run, where the
//!   insert skips it as a duplicate.
//!
//! After either, the **backfill** walks back through the rest of the mailbox,
//! to its first message, with what is left of the run. It lists
//! `before:<the moment it began>` newest first and keeps Gmail's page token in
//! `backfill`, so each run picks up where the last one stopped; ids already
//! stored are not fetched again. New mail always goes first, so a mailbox of
//! years fills over a day or so of runs without holding up today's.
//!
//! Drafts, spam and trash are skipped. Every save of a draft is a new message
//! id, so following drafts would fetch the same text over and over.

mod transform;

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use virtues_skills::CheckStatus;
use serde_json::Value;
use virtues::storage::lake;
use virtues_helpers::{connect_from_env, output_with_records, read_input};

const ACTION: &str = "google_gmail_sync";
const PAGE_SIZE: u32 = 100;
const MAX_PAGES: u32 = 5;
const HISTORY_PAGE_SIZE: u32 = 500;
/// Full-message fetches per run. A history run that reaches it stops after the
/// current page and saves that page's position, so the next run resumes there.
const MAX_FETCHES: usize = 500;
const SKIPPED_LABELS: [&str; 3] = ["DRAFT", "SPAM", "TRASH"];
/// Full-message fetches in flight at once. One at a time, a first sync of a
/// busy mailbox could not finish inside the skill's time limit when each
/// fetch takes about a second, as it does for a sign-in made through
/// virtues-api, and it then started over on every run. Four stays under the
/// 50 requests per 10 seconds such a sign-in is allowed, and under Gmail's
/// own per-user quota when the box calls Google directly.
const FETCHES_AT_ONCE: usize = 4;
/// How many times one fetch waits out a "too many requests" answer.
const RATE_LIMIT_TRIES: u32 = 4;
/// Older messages one run fetches for the backfill, after the new mail. Four
/// at a time at about a second each through virtues-api, that is some six
/// minutes.
const BACKFILL_FETCHES: usize = 1500;
/// The backfill starts nothing new this long after the run began, so the run,
/// new mail included, ends before the next one is due 15 minutes later.
const BACKFILL_UNTIL: std::time::Duration = std::time::Duration::from_secs(11 * 60);
/// Ids per list call. Listing is cheap next to fetching, and Gmail allows 500.
const BACKFILL_PAGE_SIZE: u32 = 500;
/// Fetched between checks of the two limits above, so a run passes them by
/// at most this many fetches (some 25 seconds).
const BACKFILL_CHUNK: usize = 100;

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let started = std::time::Instant::now();
    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-google_gmail_sync").await?;

    let access_token = virtues_skills::secret(&input, "access_token")?
        .to_string();

    let storage = lake::storage_from_env()?;
    // Must be the shared client, not `reqwest::Client::new()`: reqwest here is
    // built `rustls-tls-no-provider`, so a bare client panics "No provider set"
    // on the first HTTPS call. `http_client()` installs the ring provider (and
    // adds a timeout a bare client lacks entirely).
    let client = virtues_skills::http_client();
    // Google's own host, or virtues-api standing in for it.
    let hosts = virtues_skills::google_hosts(&input);
    let sync = Sync { client: &client, token: &access_token, gmail: &hosts.gmail, pool: &pool, storage: &storage };

    let history_id = input.config.get("history_id").and_then(|v| v.as_str()).map(String::from);
    let user_email = input.config.get("user_email").and_then(|v| v.as_str()).map(String::from);

    let (summary, records) = match (history_id, user_email) {
        (Some(start), Some(email)) if !email.is_empty() => {
            match sync.history(&start, &email).await {
                Ok(run) => {
                    input.config["history_id"] = Value::from(run.history_id);
                    if run.latest_ts > 0 {
                        input.config["last_sync_unix"] = Value::from(run.latest_ts);
                    }
                    (run.summary, run.records)
                }
                // Gmail keeps history for about a week. Past that, or after a
                // reset, it answers 404 and the only way back is a baseline.
                Err(e) if virtues_skills::http_status(&e) == Some(reqwest::StatusCode::NOT_FOUND) => {
                    tracing::warn!("history_id is no longer known to Gmail; listing since the last sync");
                    // The baseline takes the newest 500 since the last sync, so
                    // a longer gap would be left open. Walk the mailbox again:
                    // only what has no row is fetched.
                    input.config["backfill"] = Backfill::fresh().to_value();
                    sync.baseline(&mut input.config).await?
                }
                Err(e) => return Err(e),
            }
        }
        _ => sync.baseline(&mut input.config).await?,
    };

    // The older mail, with what is left of the run. A failure here is logged
    // and the run still saves the new mail's cursor: the backfill resumes from
    // its saved page next time.
    let (summary, records) = match input.config.get("user_email").and_then(|v| v.as_str()).map(String::from) {
        Some(email) if !email.is_empty() => {
            let mut state = Backfill::from_config(&input.config);
            if state.done {
                (summary, records)
            } else {
                let run = sync.backfill(&mut state, &email, started).await;
                input.config["backfill"] = state.to_value();
                match run {
                    Ok(n) => (format!("{summary}; {}", state.describe(n)), records + n as i64),
                    Err(e) => {
                        tracing::warn!(error = %e, "gmail backfill stopped; it resumes on the next run");
                        (summary, records)
                    }
                }
            }
        }
        _ => (summary, records),
    };

    // A skill named `after google-gmail-sync` starts only when this is above
    // zero.
    output_with_records(&summary, &input.config, records)
}

struct Sync<'a> {
    client: &'a reqwest::Client,
    token: &'a str,
    /// Gmail's API for the signed-in user, up to and including `users/me`.
    gmail: &'a str,
    pool: &'a sqlx::PgPool,
    storage: &'a virtues::storage::Storage,
}

struct HistoryRun {
    history_id: String,
    latest_ts: i64,
    summary: String,
    /// Messages added, relabeled or deleted.
    records: i64,
}

impl Sync<'_> {
    /// Apply everything Gmail recorded after `start`.
    async fn history(&self, start: &str, user_email: &str) -> Result<HistoryRun> {
        let mut cursor = start.to_string();
        let mut page_token: Option<String> = None;
        let mut latest_ts = 0i64;
        let (mut added, mut relabeled, mut deleted) = (0usize, 0u64, 0u64);
        let mut fetched = 0usize;

        loop {
            let mut req = self.client.get(format!("{}/history", self.gmail)).bearer_auth(self.token).query(&[
                ("startHistoryId", start),
                ("maxResults", &HISTORY_PAGE_SIZE.to_string()),
            ]);
            for t in ["messageAdded", "labelAdded", "labelRemoved", "messageDeleted"] {
                req = req.query(&[("historyTypes", t)]);
            }
            if let Some(p) = &page_token {
                req = req.query(&[("pageToken", p.as_str())]);
            }
            let page: Value = req
                .send()
                .await
                .context("gmail history failed")?
                .check_status("Gmail history")
                .await?
                .json()
                .await
                .context("gmail history non-JSON")?;

            let records = page.get("history").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            if !records.is_empty() {
                lake::archive_cloud(self.pool, self.storage, "google", ACTION, "gmail_history", std::slice::from_ref(&page))
                    .await?;
            }
            let changes = Changes::from_records(&records);

            // A message deleted between the change and this run is not in
            // what comes back.
            let messages = self.fetch_messages(&changes.added).await?;
            for m in &messages {
                if let Some(ts) = internal_secs(m) {
                    latest_ts = latest_ts.max(ts);
                }
            }
            fetched += messages.len();
            if !messages.is_empty() {
                lake::archive_cloud(self.pool, self.storage, "google", ACTION, "gmail", &messages).await?;
                added += transform::write_messages(self.pool, user_email, &messages).await?;
            }
            for (id, labels) in &changes.labels {
                relabeled += transform::update_labels(self.pool, id, labels).await?;
            }
            if !changes.deleted.is_empty() {
                deleted += transform::mark_deleted(self.pool, &changes.deleted).await?;
            }

            page_token = page.get("nextPageToken").and_then(|v| v.as_str()).map(String::from);
            match &page_token {
                None => {
                    // The last page carries the mailbox's current position.
                    if let Some(h) = page.get("historyId").and_then(|v| v.as_str()) {
                        cursor = h.to_string();
                    }
                    break;
                }
                Some(_) => {
                    // A later run can start after the last record handled here.
                    if let Some(id) = records.last().and_then(|r| r.get("id")).and_then(|v| v.as_str()) {
                        cursor = id.to_string();
                    }
                    if fetched >= MAX_FETCHES {
                        break;
                    }
                }
            }
        }

        let summary = if added + relabeled as usize + deleted as usize == 0 {
            "no new Gmail messages".to_string()
        } else {
            format!("synced {added} new Gmail messages, {relabeled} label changes, {deleted} deletions")
        };
        let records = (added + relabeled as usize + deleted as usize) as i64;
        Ok(HistoryRun { history_id: cursor, latest_ts, summary, records })
    }

    /// First run, or recovery after Gmail forgot our `history_id`.
    async fn baseline(&self, config: &mut Value) -> Result<(String, i64)> {
        let profile = self.profile().await?;
        let user_email = profile.get("emailAddress").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let history_id = profile
            .get("historyId")
            .and_then(|v| v.as_str())
            .context("gmail profile has no historyId")?
            .to_string();

        // Cursor: Unix seconds. First run: the last 30 days.
        let after = config
            .get("last_sync_unix")
            .and_then(|v| v.as_i64())
            .unwrap_or_else(|| chrono::Utc::now().timestamp() - 30 * 86400);

        let mut page_token: Option<String> = None;
        let mut total_written = 0usize;
        let mut latest_ts = after;
        let query = format!("after:{after}");

        for _ in 0..MAX_PAGES {
            let (ids, next) = self.list_ids(&query, page_token.as_deref(), PAGE_SIZE).await?;
            if ids.is_empty() {
                break;
            }

            let mut messages = self.fetch_messages(&ids).await?;
            messages.retain(|m| !has_skipped_label(m.get("labelIds")));
            for m in &messages {
                if let Some(ts) = internal_secs(m) {
                    latest_ts = latest_ts.max(ts);
                }
            }

            // Raw Gmail message objects, exactly as the API returned them —
            // headers, labels and MIME parts included. The transform reads a
            // handful of those fields; the rest is the part that would be gone
            // forever.
            lake::archive_cloud(self.pool, self.storage, "google", ACTION, "gmail", &messages).await?;
            total_written += transform::write_messages(self.pool, &user_email, &messages).await?;

            page_token = next;
            if page_token.is_none() {
                break;
            }
        }

        config["user_email"] = Value::from(user_email);
        config["history_id"] = Value::from(history_id);
        config["last_sync_unix"] = Value::from(latest_ts);

        let summary = if total_written == 0 {
            "no new Gmail messages".to_string()
        } else {
            format!("synced {total_written} Gmail messages")
        };
        Ok((summary, total_written as i64))
    }

    /// Older mail, newest first, from where the last run stopped. Returns how
    /// many messages it stored; `state` says where it got to.
    /// `started` is when the run began, for [`BACKFILL_UNTIL`].
    async fn backfill(&self, state: &mut Backfill, user_email: &str, started: std::time::Instant) -> Result<usize> {
        let mut fetched = 0usize;
        let mut written = 0usize;
        let spent = |fetched: usize| fetched >= BACKFILL_FETCHES || started.elapsed() >= BACKFILL_UNTIL;

        'pages: loop {
            let query = state.query();
            let listed = self.list_ids(&query, state.page_token.as_deref(), BACKFILL_PAGE_SIZE).await;
            let (ids, next) = match listed {
                Ok(page) => page,
                // A page token Gmail no longer accepts: list the same search
                // again from its first page, which the stored-id check makes
                // cheap.
                Err(e)
                    if state.page_token.is_some()
                        && virtues_skills::http_status(&e) == Some(reqwest::StatusCode::BAD_REQUEST) =>
                {
                    tracing::warn!("gmail refused the backfill's page token; listing the search again from the top");
                    state.restart();
                    continue;
                }
                Err(e) => return Err(e),
            };

            let have = transform::stored(self.pool, &ids).await?;
            let new: Vec<String> = ids.into_iter().filter(|id| !have.contains(id)).collect();
            for chunk in new.chunks(BACKFILL_CHUNK) {
                // Stopping inside a page keeps its token, so the next run
                // lists this page again and fetches only what is still missing.
                if spent(fetched) {
                    break 'pages;
                }
                let mut messages = self.fetch_messages(chunk).await?;
                fetched += chunk.len();
                messages.retain(|m| !has_skipped_label(m.get("labelIds")));
                for m in &messages {
                    if let Some(ts) = internal_secs(m) {
                        state.oldest = Some(state.oldest.map_or(ts, |o| o.min(ts)));
                    }
                }
                if !messages.is_empty() {
                    lake::archive_cloud(self.pool, self.storage, "google", ACTION, "gmail", &messages).await?;
                    written += transform::write_messages(self.pool, user_email, &messages).await?;
                }
            }

            state.page_token = next;
            if state.page_token.is_none() {
                state.done = true;
                break;
            }
            if spent(fetched) {
                break;
            }
        }
        Ok(written)
    }

    /// One page of message ids for a Gmail search, and the token for the next.
    async fn list_ids(&self, query: &str, page_token: Option<&str>, size: u32) -> Result<(Vec<String>, Option<String>)> {
        let mut req = self
            .client
            .get(format!("{}/messages", self.gmail))
            .bearer_auth(self.token)
            .query(&[("q", query), ("maxResults", &size.to_string())]);
        if let Some(p) = page_token {
            req = req.query(&[("pageToken", p)]);
        }
        let page: Value = req
            .send()
            .await
            .context("gmail list failed")?
            .check_status("Gmail message list")
            .await?
            .json()
            .await
            .context("gmail list non-JSON")?;
        Ok((list_page_ids(&page), page.get("nextPageToken").and_then(|v| v.as_str()).map(String::from)))
    }

    async fn profile(&self) -> Result<Value> {
        self.client
            .get(format!("{}/profile", self.gmail))
            .bearer_auth(self.token)
            .send()
            .await
            .context("gmail profile failed")?
            .check_status("Gmail profile")
            .await?
            .json()
            .await
            .context("gmail profile non-JSON")
    }

    /// These messages in full, in the order asked for. One Gmail no longer
    /// has is left out.
    async fn fetch_messages(&self, ids: &[String]) -> Result<Vec<Value>> {
        fetch_messages(self.client, self.token, self.gmail, ids).await
    }
}

/// Fetch messages [`FETCHES_AT_ONCE`] at a time and return them in the order
/// asked for.
async fn fetch_messages(client: &reqwest::Client, token: &str, gmail: &str, ids: &[String]) -> Result<Vec<Value>> {
    let mut out = Vec::with_capacity(ids.len());
    for wave in ids.chunks(FETCHES_AT_ONCE) {
        let mut set = tokio::task::JoinSet::new();
        for (i, id) in wave.iter().enumerate() {
            set.spawn(fetch_message(client.clone(), token.to_string(), format!("{gmail}/messages/{id}"), i));
        }
        let mut got: Vec<(usize, Value)> = Vec::with_capacity(wave.len());
        while let Some(joined) = set.join_next().await {
            if let (i, Some(m)) = joined.context("a gmail fetch stopped")?? {
                got.push((i, m));
            }
        }
        got.sort_by_key(|(i, _)| *i);
        out.extend(got.into_iter().map(|(_, m)| m));
    }
    Ok(out)
}

/// One message in full, with the place it was asked for. `None` when Gmail no
/// longer has it. A "too many requests" answer is waited out and tried again.
async fn fetch_message(client: reqwest::Client, token: String, url: String, at: usize) -> Result<(usize, Option<Value>)> {
    let mut tries = 0;
    loop {
        let resp = client
            .get(&url)
            .bearer_auth(&token)
            .query(&[("format", "full")])
            .send()
            .await
            .context("gmail get failed")?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok((at, None));
        }
        tries += 1;
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && tries < RATE_LIMIT_TRIES {
            tokio::time::sleep(virtues_skills::rate_limit_wait(resp.headers().get(reqwest::header::RETRY_AFTER))).await;
            continue;
        }
        let m = resp
            .check_status("Gmail message")
            .await?
            .json()
            .await
            .context("gmail get non-JSON")?;
        return Ok((at, Some(m)));
    }
}

/// Where the backfill has got to, kept in the skill's config as `backfill`.
#[derive(Debug, Default, PartialEq)]
struct Backfill {
    /// Unix seconds. The listing is `before:` this, the moment the backfill
    /// began. It never moves: a page token belongs to that one search, and
    /// starting again from the oldest message stored would trust Gmail to list
    /// strictly by date.
    before: i64,
    /// Where the last run stopped listing.
    page_token: Option<String>,
    /// Unix seconds of the oldest message the backfill has stored. Said in the
    /// run's summary; nothing else reads it.
    oldest: Option<i64>,
    /// Gmail has no older page: the whole mailbox is here.
    done: bool,
}

impl Backfill {
    fn fresh() -> Backfill {
        Backfill { before: chrono::Utc::now().timestamp(), ..Default::default() }
    }

    fn from_config(config: &Value) -> Backfill {
        let b = &config["backfill"];
        if b.is_null() {
            return Backfill::fresh();
        }
        Backfill {
            before: b["before"].as_i64().unwrap_or_else(|| chrono::Utc::now().timestamp()),
            page_token: b["page_token"].as_str().map(String::from),
            oldest: b["oldest"].as_i64(),
            done: b["done"].as_bool().unwrap_or(false),
        }
    }

    fn to_value(&self) -> Value {
        serde_json::json!({
            "before": self.before,
            "page_token": self.page_token,
            "oldest": self.oldest,
            "done": self.done,
        })
    }

    /// Drafts are left out of the search, so none is fetched only to be
    /// dropped. Spam and trash are left out by Gmail unless asked for.
    fn query(&self) -> String {
        format!("before:{} -in:drafts", self.before)
    }

    /// Start the same search again from its first page.
    fn restart(&mut self) {
        self.page_token = None;
    }

    fn describe(&self, written: usize) -> String {
        let back_to = self
            .oldest
            .and_then(|t| chrono::DateTime::<chrono::Utc>::from_timestamp(t, 0))
            .map(|d| d.format("%B %-d, %Y").to_string());
        match (self.done, back_to) {
            (true, Some(d)) => format!("older mail all here, back to {d}"),
            (true, None) => "older mail all here".to_string(),
            (false, Some(d)) => format!("{written} older messages, back to {d} so far"),
            (false, None) => format!("{written} older messages"),
        }
    }
}

fn list_page_ids(page: &Value) -> Vec<String> {
    page.get("messages")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(String::from)).collect())
        .unwrap_or_default()
}

/// What one page of history asks us to do, after folding repeats: a message
/// relabeled three times needs only its final labels, and a message added
/// and deleted in the same window needs nothing.
#[derive(Debug, Default, PartialEq)]
struct Changes {
    added: Vec<String>,
    labels: Vec<(String, Vec<String>)>,
    deleted: Vec<String>,
}

impl Changes {
    fn from_records(records: &[Value]) -> Changes {
        let mut added: Vec<String> = Vec::new();
        let mut added_set: HashSet<String> = HashSet::new();
        let mut labels: HashMap<String, Vec<String>> = HashMap::new();
        let mut label_order: Vec<String> = Vec::new();
        let mut deleted: Vec<String> = Vec::new();
        let mut deleted_set: HashSet<String> = HashSet::new();

        let entries = |r: &Value, key: &str| -> Vec<Value> {
            r.get(key).and_then(|v| v.as_array()).cloned().unwrap_or_default()
        };
        for r in records {
            for e in entries(r, "messagesAdded") {
                let m = &e["message"];
                let Some(id) = m.get("id").and_then(|v| v.as_str()) else { continue };
                if !has_skipped_label(m.get("labelIds")) && added_set.insert(id.to_string()) {
                    added.push(id.to_string());
                }
            }
            for key in ["labelsAdded", "labelsRemoved"] {
                for e in entries(r, key) {
                    let m = &e["message"];
                    let Some(id) = m.get("id").and_then(|v| v.as_str()) else { continue };
                    // Each entry carries the message's full label set after the
                    // change, so the last one seen is the current state.
                    if labels.insert(id.to_string(), label_list(m.get("labelIds"))).is_none() {
                        label_order.push(id.to_string());
                    }
                }
            }
            for e in entries(r, "messagesDeleted") {
                if let Some(id) = e["message"].get("id").and_then(|v| v.as_str()) {
                    if deleted_set.insert(id.to_string()) {
                        deleted.push(id.to_string());
                    }
                }
            }
        }

        added.retain(|id| !deleted_set.contains(id));
        // A new message is fetched in full, labels included.
        let labels = label_order
            .into_iter()
            .filter(|id| !deleted_set.contains(id) && !added_set.contains(id))
            .map(|id| {
                let l = labels.remove(&id).unwrap_or_default();
                (id, l)
            })
            .collect();
        Changes { added, labels, deleted }
    }
}

fn label_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn has_skipped_label(v: Option<&Value>) -> bool {
    label_list(v).iter().any(|l| SKIPPED_LABELS.contains(&l.as_str()))
}

fn internal_secs(m: &Value) -> Option<i64> {
    m.get("internalDate")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|ms| ms / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A stand-in for Gmail: every message takes `delay` to answer, `gone`
    /// is a 404, and `busy` answers "too many requests" the first time.
    async fn slow_gmail(delay: std::time::Duration, gone: &'static str, busy: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let refused = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let refused = refused.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                    let id = path.rsplit('/').next().unwrap_or("").split('?').next().unwrap_or("").to_string();
                    tokio::time::sleep(delay).await;
                    let (status, extra, body) = if id == gone {
                        ("404 Not Found", String::new(), "{}".to_string())
                    } else if id == busy && !refused.swap(true, std::sync::atomic::Ordering::SeqCst) {
                        ("429 Too Many Requests", "Retry-After: 1\r\n".to_string(), "{}".to_string())
                    } else {
                        ("200 OK", String::new(), format!("{{\"id\":\"{id}\"}}"))
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        base
    }

    #[tokio::test]
    async fn messages_are_fetched_several_at_once_and_come_back_in_order() {
        let delay = std::time::Duration::from_millis(250);
        let base = slow_gmail(delay, "gone", "none").await;
        let client = reqwest::Client::new();
        let ids: Vec<String> = ["a", "b", "gone", "c", "d", "e", "f", "g"].iter().map(|s| s.to_string()).collect();

        let started = std::time::Instant::now();
        let got = fetch_messages(&client, "token", &base, &ids).await.unwrap();
        let took = started.elapsed();

        let order: Vec<&str> = got.iter().filter_map(|m| m["id"].as_str()).collect();
        assert_eq!(order, ["a", "b", "c", "d", "e", "f", "g"], "in the order asked for, without the one that is gone");
        // Eight fetches one at a time would take eight delays; two waves take two.
        assert!(took < delay * 5, "took {took:?}, which is not several at once");
    }

    #[tokio::test]
    async fn a_fetch_waits_out_too_many_requests_and_tries_again() {
        let base = slow_gmail(std::time::Duration::from_millis(10), "none", "b").await;
        let client = reqwest::Client::new();
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let got = fetch_messages(&client, "token", &base, &ids).await.unwrap();
        let order: Vec<&str> = got.iter().filter_map(|m| m["id"].as_str()).collect();
        assert_eq!(order, ["a", "b", "c"]);
    }

    #[test]
    fn the_backfill_resumes_from_its_saved_page_and_restarts_the_same_search() {
        let fresh = Backfill::from_config(&json!({ "history_id": "1" }));
        assert!(!fresh.done && fresh.page_token.is_none() && fresh.oldest.is_none());
        assert!((chrono::Utc::now().timestamp() - fresh.before).abs() < 5, "a new backfill starts now");

        let mut saved = Backfill::from_config(&json!({
            "backfill": { "before": 1_700_000_000, "page_token": "p9", "oldest": 1_400_000_000, "done": false }
        }));
        assert_eq!(saved.query(), "before:1700000000 -in:drafts");
        assert_eq!(Backfill::from_config(&json!({ "backfill": saved.to_value() })), saved, "the state survives the config");

        saved.restart();
        assert_eq!((saved.before, saved.page_token.as_deref()), (1_700_000_000, None));

        let done = Backfill { done: true, oldest: Some(1_400_000_000), ..Default::default() };
        assert_eq!(done.describe(0), "older mail all here, back to May 13, 2014");
    }

    #[test]
    fn history_folds_repeats_and_drops_what_was_deleted() {
        let records = vec![
            json!({ "id": "10", "messagesAdded": [
                { "message": { "id": "a", "labelIds": ["INBOX", "UNREAD"] } },
                { "message": { "id": "draft", "labelIds": ["DRAFT"] } },
                { "message": { "id": "gone", "labelIds": ["INBOX"] } }
            ]}),
            json!({ "id": "11", "labelsRemoved": [
                { "message": { "id": "old", "labelIds": ["INBOX"] }, "labelIds": ["UNREAD"] },
                { "message": { "id": "a", "labelIds": ["INBOX"] }, "labelIds": ["UNREAD"] }
            ]}),
            json!({ "id": "12", "labelsRemoved": [
                { "message": { "id": "old", "labelIds": [] }, "labelIds": ["INBOX"] }
            ]}),
            json!({ "id": "13", "messagesDeleted": [ { "message": { "id": "gone" } } ] }),
        ];
        assert_eq!(
            Changes::from_records(&records),
            Changes {
                added: vec!["a".into()],
                labels: vec![("old".into(), vec![])],
                deleted: vec!["gone".into()],
            }
        );
    }
}
