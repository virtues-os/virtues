//! YouTube liked videos sync.
//!
//! Cron-driven, per-credential. Reads the signed-in account's Liked videos
//! playlist through the YouTube Data API, with the `youtube.readonly` token
//! the sign-in through the OAuth proxy stored. The runner refreshes the
//! one-hour access token before a run, through the proxy, which holds the
//! Google client secret.
//!
//! The playlist's id comes from `channels.list?mine=true`
//! (`contentDetails.relatedPlaylists.likes`) and is kept in the config. The
//! list is newest first, 50 videos a page, and each page costs one unit of
//! the Google project's daily quota, which every box shares.
//!
//! A run does two passes:
//!
//!   * **New likes.** From the top of the list down to the first video a
//!     recent run saw. A run that has seen likes before usually reads one
//!     page. At most [`NEW_PAGES`] pages, so a run after a long gap keeps the
//!     newest [`NEW_PAGES`] × 50 and says so.
//!   * **Older likes.** The first run reads [`OLDER_PAGES`] pages from the
//!     top and keeps the page token where it stopped. Each later run reads
//!     [`OLDER_PAGES`] more from there, until the list ends. New likes push
//!     the older ones down, so a kept token can hand back a few videos a run
//!     already wrote. The upsert makes that harmless, and no video is missed.
//!
//! Likes are an EVENT source: a video's absence from a page means nothing, so
//! there is no tombstoning here. Un-likes are a known gap, as with GitHub
//! un-stars and X bookmarks.

mod transform;

use anyhow::{bail, Context, Result};
use serde_json::Value;
use virtues::storage::lake;
use virtues_helpers::{connect_from_env, output, read_input, SkillInput};

const ACTION: &str = "youtube_likes_sync";
const API: &str = "https://www.googleapis.com/youtube/v3";

/// YouTube's largest page.
const PAGE_SIZE: u32 = 50;

/// The most pages the new-likes pass reads in one run: 500 videos.
const NEW_PAGES: u32 = 10;

/// The most pages the older-likes pass reads in one run: 1,000 videos.
const OLDER_PAGES: u32 = 20;

/// How many of the newest video ids a run remembers. The new-likes pass stops
/// at the first of these it meets, so un-liking a few recent videos does not
/// send the next run through the whole cap again.
const RECENT_KEEP: usize = 20;

const SIGN_IN_ENDED: &str = "Google ended this YouTube sign-in. Reconnect YouTube to keep your liked videos syncing.";

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-youtube_likes_sync").await?;
    let token = virtues_skills::secret(&input, "access_token")?.to_string();
    let storage = lake::storage_from_env()?;
    let client = virtues_skills::http_client();
    let api = Api { client: &client, token: &token, pool: &pool, input: &input };

    let playlist = match virtues_skills::config_str(&input, "likes_playlist") {
        Some(id) => id.to_string(),
        None => {
            let query = [("part", "contentDetails".to_string()), ("mine", "true".to_string())];
            let body = api.get("channels", &query).await?;
            match transform::likes_playlist(&body)? {
                Some(id) => id,
                // An account with no YouTube channel has no Liked videos list.
                // This is not an error the owner can fix by reconnecting.
                None => return output("this Google account has no YouTube channel, so it has no liked videos", &input.config),
            }
        }
    };

    let recent = recent_ids(&input.config);
    let first_run = recent.is_empty() && input.config.get("older_done").is_none();
    let mut older_token: Option<String> = virtues_skills::config_str(&input, "older_token").map(String::from);
    let mut older_done = false;
    let mut written = 0usize;
    let mut notes: Vec<String> = Vec::new();

    // New likes, from the top down to a video a recent run saw. A first run
    // has nothing to stop at, so it reads the top of the list as the start
    // of the older-likes pass instead.
    let seen = if first_run {
        let top = walk(&api, &storage, &playlist, None, OLDER_PAGES, &[]).await?;
        written += top.written;
        older_token = top.next_token;
        older_done = older_token.is_none();
        top.seen
    } else {
        let top = walk(&api, &storage, &playlist, None, NEW_PAGES, &recent).await?;
        written += top.written;
        if !top.reached_recent && top.next_token.is_some() {
            notes.push(format!(
                "stopped at {} new likes, so older ones from this batch are not brought in",
                NEW_PAGES * PAGE_SIZE
            ));
        }
        top.seen
    };

    // Older likes, from where the last run stopped.
    if !first_run {
        if let Some(t) = older_token.take() {
            match walk(&api, &storage, &playlist, Some(t), OLDER_PAGES, &[]).await {
                Ok(older) => {
                    written += older.written;
                    older_token = older.next_token;
                    older_done = older_token.is_none();
                }
                // YouTube refuses a page token it no longer accepts. The
                // older pass then ends where it is: new likes still sync.
                Err(e) if is_bad_page_token(&e) => {
                    older_done = true;
                    notes.push("YouTube stopped accepting the place where older likes left off, so no more older likes come in".into());
                }
                Err(e) => return Err(e),
            }
        }
    }

    if older_done {
        input.config["older_done"] = Value::Bool(true);
    }
    input.config["likes_playlist"] = Value::String(playlist);
    match older_token {
        Some(t) => input.config["older_token"] = Value::String(t),
        None => {
            if let Some(obj) = input.config.as_object_mut() {
                obj.remove("older_token");
            }
        }
    }
    remember_recent(&mut input.config, &seen, &recent);

    let mut summary =
        if written == 0 { "no new liked videos".to_string() } else { format!("synced {written} liked videos") };
    if input.config.get("older_token").is_some() {
        notes.push("older likes continue on the next run".into());
    }
    if !notes.is_empty() {
        summary.push_str("; ");
        summary.push_str(&notes.join("; "));
    }
    output(&summary, &input.config)
}

/// What one walk down the list found.
struct Walk {
    /// Rows written.
    written: usize,
    /// Every video id read, in list order, including videos that are no
    /// longer available and were not written.
    seen: Vec<String>,
    /// The token for the page after the last one read, when there is one and
    /// the walk did not stop at a recent video.
    next_token: Option<String>,
    /// Whether the walk stopped at a video a recent run saw.
    reached_recent: bool,
}

/// Read up to `max_pages` pages from `start` (the top when `None`), writing
/// each page's videos, and stop at the first id in `recent`.
async fn walk(
    api: &Api<'_>,
    storage: &virtues::storage::Storage,
    playlist: &str,
    start: Option<String>,
    max_pages: u32,
    recent: &[String],
) -> Result<Walk> {
    let mut out = Walk { written: 0, seen: Vec::new(), next_token: start, reached_recent: false };
    for _ in 0..max_pages {
        let mut query = vec![
            ("part", "snippet,contentDetails".to_string()),
            ("playlistId", playlist.to_string()),
            ("maxResults", PAGE_SIZE.to_string()),
        ];
        if let Some(t) = &out.next_token {
            query.push(("pageToken", t.clone()));
        }
        let body = api.get("playlistItems", &query).await?;
        lake::archive_cloud(api.pool, storage, "youtube", ACTION, "likes", &[body.clone()]).await?;
        let page = transform::parse_page(&body)?;

        let mut fresh = Vec::new();
        for item in page.items {
            if recent.contains(&item.video_id) {
                out.seen.push(item.video_id);
                out.reached_recent = true;
                break;
            }
            out.seen.push(item.video_id.clone());
            fresh.push(item);
        }
        out.written += transform::write_likes(api.pool, &fresh).await?;

        if out.reached_recent {
            out.next_token = None;
            break;
        }
        // Advance, unless the list ended or YouTube handed back the token
        // just used, which would loop.
        match page.next_token {
            Some(t) if Some(&t) != out.next_token.as_ref() => out.next_token = Some(t),
            _ => {
                out.next_token = None;
                break;
            }
        }
    }
    Ok(out)
}

/// One signed-in caller of the YouTube Data API.
struct Api<'a> {
    client: &'a reqwest::Client,
    token: &'a str,
    pool: &'a sqlx::PgPool,
    input: &'a SkillInput,
}

impl Api<'_> {
    /// One GET. A 401 means the sign-in is gone even after the runner's
    /// refresh, so the credential asks to be reconnected. Other refusals end
    /// the run with Google's own explanation, which names no secret.
    async fn get(&self, resource: &str, query: &[(&str, String)]) -> Result<Value> {
        let resp = self
            .client
            .get(format!("{API}/{resource}"))
            .bearer_auth(self.token)
            .query(query)
            .send()
            .await
            .context("the request to YouTube failed")?;
        let status = resp.status();
        if status.as_u16() == 401 {
            virtues_skills::needs_reconnect(self.pool, self.input, SIGN_IN_ENDED).await;
            bail!("{SIGN_IN_ENDED}");
        }
        // The body only explains a refusal; one that cannot be read leaves
        // the status to say what happened.
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            bail!("YouTube answered {status}: {}", transform::problem(&text));
        }
        serde_json::from_str(&text).context("YouTube's answer was not JSON")
    }
}

/// Whether `e` is YouTube refusing a page token.
fn is_bad_page_token(e: &anyhow::Error) -> bool {
    e.to_string().contains("invalidPageToken")
}

/// The ids the last runs saw at the top of the list, newest first.
fn recent_ids(config: &Value) -> Vec<String> {
    config
        .get("recent_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}

/// Keep the newest [`RECENT_KEEP`] ids: this run's, then the last run's below
/// them.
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
    if !keep.is_empty() {
        config["recent_ids"] = Value::from(keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn this_runs_ids_go_first_and_the_list_stays_short() {
        let mut config = json!({});
        let seen: Vec<String> = (1..=30).rev().map(|n| format!("v{n}")).collect();
        remember_recent(&mut config, &seen, &["v0".to_string()]);
        let kept = recent_ids(&config);
        assert_eq!(kept.len(), RECENT_KEEP);
        assert_eq!(kept[0], "v30");
    }

    #[test]
    fn a_run_that_saw_only_a_known_video_keeps_the_older_ids_below_it() {
        let mut config = json!({ "recent_ids": ["c", "b", "a"] });
        let recent = recent_ids(&config);
        remember_recent(&mut config, &["c".to_string()], &recent);
        assert_eq!(recent_ids(&config), vec!["c", "b", "a"]);
    }

    #[test]
    fn a_run_that_saw_nothing_changes_nothing() {
        let mut config = json!({ "likes_playlist": "LL" });
        remember_recent(&mut config, &[], &[]);
        assert_eq!(config, json!({ "likes_playlist": "LL" }));
    }

    #[test]
    fn only_a_refused_page_token_ends_the_older_pass() {
        let refused = anyhow::anyhow!("YouTube answered 400 Bad Request: invalidPageToken: The request specifies an invalid page token.");
        assert!(is_bad_page_token(&refused));
        assert!(!is_bad_page_token(&anyhow::anyhow!("YouTube answered 403 Forbidden: quotaExceeded: over quota")));
    }
}
