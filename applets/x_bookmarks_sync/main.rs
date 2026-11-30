//! X (Twitter) bookmarks sync.
//!
//! Cron-driven, per-credential. Reads X's official API,
//! `GET /2/users/:id/bookmarks`, with the OAuth 2.0 user token the sign-in
//! through the OAuth proxy stored (`tweet.read users.read bookmark.read
//! offline.access`). The runner refreshes the two-hour access token before a
//! run, through the proxy, which holds Virtues' X app secret.
//!
//! Every read is billed to Virtues' X app: X charges per post returned, and
//! counts a post read twice in one UTC day once. So a run asks for as little
//! as it can. It first asks for the single newest bookmark, and stops there
//! when that post is one it already has. Only when there is something new does
//! it page on, 100 at a time, until it reaches a post from the last run.
//!
//! A run reads at most [`MAX_POSTS_PER_RUN`] posts. So the first sync brings
//! in the 500 most recent bookmarks, and a run that finds more than 500 new
//! ones keeps the newest 500 of them. X itself lists only the 800 most recent.
//!
//! Bookmarks are an EVENT source, not a snapshot: a post's absence from a page
//! means nothing, so there is no tombstoning here. Un-bookmarks are a known
//! gap, as with GitHub un-stars.

mod transform;

use anyhow::{bail, Context, Result};
use serde_json::Value;
use virtues::storage::lake;
use virtues_helpers::{connect_from_env, output, read_input, AppletInput};

const ACTION: &str = "x_bookmarks_sync";
const API: &str = "https://api.x.com/2";

/// The first request of a run that has seen bookmarks before asks for one
/// post. When it is one the last run saw, the run is done for one read.
const PROBE_SIZE: u32 = 1;

/// X's largest page.
const PAGE_SIZE: u32 = 100;

/// The most posts one run reads. X bills Virtues for each one, so this caps
/// a run at $2.50 at X's $0.005 a post. Reaching it is said in the summary.
const MAX_POSTS_PER_RUN: u32 = 500;

/// Runaway guard on requests, for an X answer that keeps handing out new
/// page tokens with no posts. A run within the post cap needs six.
const MAX_PAGES: u32 = 10;

/// How many of the newest bookmark ids a run remembers. A run stops at the
/// first of these it meets, so removing a few recent bookmarks on X does not
/// send the next run through a whole cap's worth again.
const RECENT_KEEP: usize = 20;

/// The fields asked for on each bookmark. X's API names them `post.*`.
const POST_FIELDS: &str = "created_at,entities,attachments,note_post,public_metrics,lang,conversation_id";
const EXPANSIONS: &str = "author_id,attachments.media_keys";
const USER_FIELDS: &str = "username,name,profile_image_url";
const MEDIA_FIELDS: &str = "type,url,preview_image_url";

const SIGN_IN_ENDED: &str = "X ended this sign-in. Reconnect X to keep your bookmarks syncing.";
const OLD_SIGN_IN: &str = "X now uses its own sign-in. Reconnect X to keep your bookmarks syncing.";

#[tokio::main]
async fn main() -> Result<()> {
    virtues_applets::init_tracing();

    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-x_bookmarks_sync").await?;

    // A credential from before X signed in through the proxy holds X's web
    // session cookies and no access token. Only a new sign-in fixes that.
    let Ok(token) = virtues_applets::secret(&input, "access_token").map(String::from) else {
        virtues_applets::needs_reconnect(&pool, &input, OLD_SIGN_IN).await;
        bail!("{OLD_SIGN_IN}");
    };

    let storage = lake::storage_from_env()?;
    let client = virtues_applets::http_client();

    // The bookmarks path needs the account's numeric id. It is asked for once
    // and kept in the config.
    let user_id = match virtues_applets::config_str(&input, "user_id") {
        Some(id) => id.to_string(),
        None => {
            let me = get(&client, &token, &format!("{API}/users/me"), &[], &pool, &input).await?;
            let id = me
                .pointer("/data/id")
                .and_then(Value::as_str)
                .context("X's /2/users/me answer had no data.id")?
                .to_string();
            input.config["user_id"] = Value::String(id.clone());
            id
        }
    };

    let recent = recent_ids(&input.config);
    let mut seen: Vec<String> = Vec::new();
    let mut read: u32 = 0;
    let mut total_written = 0usize;
    let mut next_token: Option<String> = None;
    let mut reached_recent = false;
    // Cleared when the run ends on its own: at a post a recent run saw, or at
    // the end of X's list. Still set means a cap stopped it.
    let mut stopped_early = true;

    for _ in 0..MAX_PAGES {
        let size = page_size(read, !recent.is_empty());
        if size == 0 {
            break;
        }
        let mut query = vec![
            ("max_results", size.to_string()),
            ("post.fields", POST_FIELDS.to_string()),
            ("expansions", EXPANSIONS.to_string()),
            ("user.fields", USER_FIELDS.to_string()),
            ("media.fields", MEDIA_FIELDS.to_string()),
        ];
        if let Some(t) = &next_token {
            query.push(("pagination_token", t.clone()));
        }
        let url = format!("{API}/users/{user_id}/bookmarks");
        let body = get(&client, &token, &url, &query, &pool, &input).await?;
        lake::archive_cloud(&pool, &storage, "x", ACTION, "bookmarks", &[body.clone()]).await?;

        let page = transform::parse_page(&body)?;
        read += body.get("data").and_then(Value::as_array).map_or(0, |d| d.len() as u32);

        // Take rows down to the first one a recent run saw; everything above
        // it is new.
        let mut fresh = Vec::new();
        for row in page.rows {
            if recent.contains(&row.post_id) {
                seen.push(row.post_id.clone());
                reached_recent = true;
                break;
            }
            seen.push(row.post_id.clone());
            fresh.push(row);
        }
        total_written += transform::write_bookmarks(&pool, &fresh).await?;

        if reached_recent {
            stopped_early = false;
            break;
        }
        // Advance, unless there is no next page or X handed back the token
        // just used, which would loop.
        match page.next_token {
            Some(t) if Some(&t) != next_token.as_ref() => next_token = Some(t),
            _ => {
                stopped_early = false;
                break;
            }
        }
    }

    remember_recent(&mut input.config, &seen, &recent);

    let mut summary = if total_written == 0 {
        "no new X bookmarks".to_string()
    } else {
        format!("synced {total_written} X bookmarks")
    };
    if stopped_early && recent.is_empty() {
        summary.push_str(&format!(", your {MAX_POSTS_PER_RUN} most recent; older ones are not brought in"));
    } else if stopped_early {
        summary.push_str(&format!(
            "; stopped at {MAX_POSTS_PER_RUN} posts, so older ones from this batch are not brought in"
        ));
    }
    output(&summary, &input.config)
}

/// How many posts the next request asks for, given how many this run has
/// read. A run that has seen bookmarks before starts with one; every request
/// stays inside [`MAX_POSTS_PER_RUN`]. Zero means the run has read its share.
fn page_size(read: u32, has_recent: bool) -> u32 {
    let left = MAX_POSTS_PER_RUN.saturating_sub(read);
    if read == 0 && has_recent {
        PROBE_SIZE.min(left)
    } else {
        PAGE_SIZE.min(left)
    }
}

/// One GET against X's API. A 401 means the sign-in is gone even after the
/// runner's refresh, so the credential asks to be reconnected. Other
/// refusals end the run with X's own explanation, which names no secret.
async fn get(
    client: &reqwest::Client,
    token: &str,
    url: &str,
    query: &[(&str, String)],
    pool: &sqlx::PgPool,
    input: &AppletInput,
) -> Result<Value> {
    let resp = client
        .get(url)
        .bearer_auth(token)
        .query(query)
        .send()
        .await
        .context("the request to X failed")?;
    let status = resp.status();
    if status.as_u16() == 401 {
        virtues_applets::needs_reconnect(pool, input, SIGN_IN_ENDED).await;
        bail!("{SIGN_IN_ENDED}");
    }
    // The body only explains a refusal; one that cannot be read leaves the
    // status to say what happened.
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        bail!("X answered {status}: {}", transform::problem(&text));
    }
    serde_json::from_str(&text).context("X's answer was not JSON")
}

/// The ids the last runs saw at the top of the list, newest first. A config
/// from before the official API kept one, `newest_id`; post ids are the same
/// in both, so it still marks where the last run stopped.
fn recent_ids(config: &Value) -> Vec<String> {
    let mut ids: Vec<String> = config
        .get("recent_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        if let Some(id) = config.get("newest_id").and_then(Value::as_str) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// Keep the newest [`RECENT_KEEP`] ids: this run's, then the last run's
/// below them.
fn remember_recent(config: &mut Value, seen: &[String], recent: &[String]) {
    let mut keep: Vec<String> = Vec::with_capacity(RECENT_KEEP);
    for id in seen.iter().chain(recent) {
        if keep.len() == RECENT_KEEP {
            break;
        }
        if !keep.contains(id) {
            keep.push(id.clone());
        }
    }
    if keep.is_empty() {
        return;
    }
    config["recent_ids"] = Value::from(keep);
    if let Some(obj) = config.as_object_mut() {
        obj.remove("newest_id");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_run_starts_with_one_post_and_never_reads_past_the_cap() {
        assert_eq!(page_size(0, true), PROBE_SIZE, "a later run probes first");
        assert_eq!(page_size(0, false), PAGE_SIZE, "a first sync starts with a full page");
        assert_eq!(page_size(1, true), PAGE_SIZE);
        assert_eq!(page_size(450, false), 50, "the last request asks only for what is left");
        assert_eq!(page_size(500, false), 0);
        assert_eq!(page_size(501, true), 0);
    }

    #[test]
    fn an_older_config_keeps_its_place_through_newest_id() {
        assert_eq!(recent_ids(&json!({ "newest_id": "9" })), vec!["9"]);
        assert_eq!(recent_ids(&json!({ "recent_ids": ["3", "2"], "newest_id": "9" })), vec!["3", "2"]);
        assert!(recent_ids(&json!({})).is_empty());
    }

    #[test]
    fn this_runs_ids_go_first_and_the_list_stays_short() {
        let mut config = json!({ "newest_id": "1" });
        let seen: Vec<String> = (2..=30).rev().map(|n| n.to_string()).collect();
        remember_recent(&mut config, &seen, &["1".to_string()]);
        let kept = recent_ids(&config);
        assert_eq!(kept.len(), RECENT_KEEP);
        assert_eq!(kept[0], "30");
        assert!(config.get("newest_id").is_none(), "the old key goes once the list exists");
    }

    #[test]
    fn a_run_that_saw_only_a_known_post_keeps_the_older_ids_below_it() {
        let mut config = json!({ "recent_ids": ["5", "4", "3"] });
        let recent = recent_ids(&config);
        remember_recent(&mut config, &["5".to_string()], &recent);
        assert_eq!(recent_ids(&config), vec!["5", "4", "3"]);
    }

    #[test]
    fn a_run_that_saw_nothing_changes_nothing() {
        let mut config = json!({ "newest_id": "7" });
        remember_recent(&mut config, &[], &[]);
        assert_eq!(config, json!({ "newest_id": "7" }));
    }
}
