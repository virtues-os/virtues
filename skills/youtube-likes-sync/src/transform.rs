//! YouTube Data API answers → `data_content_bookmark` rows.
//!
//! A `playlistItems.list` page is `{ items: [item], nextPageToken }`. Each
//! item's `snippet` holds the video's title, description, channel and
//! thumbnails, and `snippet.publishedAt`, the time the video was added to
//! the playlist. For the Liked videos playlist that is when it was liked, so
//! it is the row's `occurred_at`. `contentDetails.videoPublishedAt`, when
//! the video itself came out, goes in `metadata`.
//!
//! A liked video that was later made private or deleted stays in the list
//! with the title "Private video" or "Deleted video" and no channel. It has
//! nothing to show, so no row is written for it; its id still counts as
//! seen, so the sync knows where it stopped.
//!
//! Every like is tagged `liked`. Tags are source-owned (the upsert writes
//! them), so the bookmarks room never offers to edit them.
//!
//! The rows keep the stable id (`youtube:like:{video_id}`). Metadata holds
//! only keys with a value: the upsert merges metadata, so a key written as
//! null would erase one a row already had.

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use virtues_helpers::bookmarks::{self, BookmarkRow};

/// One parsed page: its videos, and the token for the next page.
pub struct ParsedPage {
    pub items: Vec<Like>,
    pub next_token: Option<String>,
}

/// One liked video. `row` is `None` for a video that is no longer available.
pub struct Like {
    pub video_id: String,
    row: Option<BookmarkRow>,
}

/// The Liked videos playlist id from a `channels.list?mine=true` answer, or
/// `None` when the account has no channel.
///
/// A body with no `items` field is an error: it is not a channels answer, and
/// reading it as "no channel" would end every run quietly.
pub fn likes_playlist(body: &Value) -> Result<Option<String>> {
    let Some(items) = body.get("items") else {
        if body.get("pageInfo").is_some() {
            return Ok(None);
        }
        return Err(anyhow!("YouTube's channels answer had no items: {}", problem(&body.to_string())));
    };
    Ok(items
        .pointer("/0/contentDetails/relatedPlaylists/likes")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(String::from))
}

/// Parse one `playlistItems.list` page.
///
/// An empty list comes back with `items: []`. A body with no `items` field is
/// an error, for the same reason as in [`likes_playlist`].
pub fn parse_page(body: &Value) -> Result<ParsedPage> {
    let items = match body.get("items") {
        Some(Value::Array(items)) => items.as_slice(),
        Some(other) => return Err(anyhow!("YouTube's playlist answer had an items field that is not a list: {other}")),
        None => return Err(anyhow!("YouTube's playlist answer had no items: {}", problem(&body.to_string()))),
    };
    let next_token = body
        .get("nextPageToken")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(String::from);
    Ok(ParsedPage { items: items.iter().filter_map(parse_item).collect(), next_token })
}

/// One playlist item → a like. `None` when it names no video at all.
fn parse_item(item: &Value) -> Option<Like> {
    let snippet = item.get("snippet")?;
    let video_id = snippet
        .pointer("/resourceId/videoId")
        .or_else(|| item.pointer("/contentDetails/videoId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())?
        .to_string();
    Some(Like { row: to_row(&video_id, item, snippet), video_id })
}

/// The bookmark row for an available video. `None` for a private or deleted
/// one, which has no channel, and for one with no parseable liked time: as
/// everywhere, there is no wall-clock fallback.
fn to_row(video_id: &str, item: &Value, snippet: &Value) -> Option<BookmarkRow> {
    let channel = text_field(snippet, "videoOwnerChannelTitle")?;
    let liked_at = snippet
        .get("publishedAt")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc))?;

    let mut metadata = Map::new();
    metadata.insert("video_id".into(), json!(video_id));
    let mut keep = |key: &str, v: Option<&Value>| {
        if let Some(v) = v.filter(|v| !v.is_null()) {
            metadata.insert(key.to_string(), v.clone());
        }
    };
    keep("channel_id", snippet.get("videoOwnerChannelId"));
    keep("video_published_at", item.pointer("/contentDetails/videoPublishedAt"));

    Some(BookmarkRow {
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        title: text_field(snippet, "title"),
        description: text_field(snippet, "description"),
        source_platform: Some("youtube".to_string()),
        bookmark_type: Some("like".to_string()),
        author: Some(channel),
        tags: Some(json!(["liked"])),
        thumbnail_url: thumbnail(snippet),
        timestamp: liked_at,
        source_stream_id: format!("youtube:like:{video_id}"),
        source_table: "youtube_likes".to_string(),
        source_provider: "youtube".to_string(),
        metadata: Value::Object(metadata),
    })
}

/// The best thumbnail. `maxres` and `medium` are 16:9; `high` and `standard`
/// are 4:3 with black bars, so they come after `medium` despite being larger.
fn thumbnail(snippet: &Value) -> Option<String> {
    let thumbs = snippet.get("thumbnails")?;
    ["maxres", "medium", "high", "standard", "default"]
        .iter()
        .find_map(|k| thumbs.pointer(&format!("/{k}/url")).and_then(Value::as_str))
        .map(String::from)
}

/// A non-empty, trimmed string field.
fn text_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Google's explanation of a refusal: its reason (`quotaExceeded`,
/// `invalidPageToken`) and message, or the start of the body when it is not
/// a Google error. Google's error bodies name the request, never the token.
pub fn problem(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let err = v.get("error").unwrap_or(&v);
    let reason = err.pointer("/errors/0/reason").and_then(Value::as_str);
    let message = err.get("message").and_then(Value::as_str);
    match (reason, message) {
        (Some(r), Some(m)) => format!("{r}: {m}"),
        (Some(r), None) => r.to_string(),
        (None, Some(m)) => m.to_string(),
        (None, None) => body.chars().take(300).collect(),
    }
}

/// Upsert a page's available videos. Idempotent on `youtube:like:{id}`.
pub async fn write_likes(db: &PgPool, items: &[Like]) -> Result<usize> {
    let rows: Vec<BookmarkRow> = items.iter().filter_map(|l| l.row.clone()).collect();
    if rows.is_empty() {
        return Ok(0);
    }
    bookmarks::upsert_bookmarks(db, &rows).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A playlistItems page in the YouTube Data API's shape: an available
    /// video, a deleted one, and a token for the next page. Hand-built, not
    /// captured: a real page is one person's private likes and must never
    /// live in the repo.
    fn fixture() -> Value {
        json!({
            "kind": "youtube#playlistItemListResponse",
            "nextPageToken": "NEXT_B",
            "pageInfo": { "totalResults": 2, "resultsPerPage": 50 },
            "items": [
                {
                    "kind": "youtube#playlistItem",
                    "id": "item-1",
                    "snippet": {
                        "publishedAt": "2026-03-05T08:00:00Z",
                        "channelId": "UC-owner",
                        "title": "How a suspension bridge carries its load",
                        "description": "A walk through cables, towers and anchors.",
                        "thumbnails": {
                            "default": { "url": "https://i.ytimg.com/vi/vid00000001/default.jpg" },
                            "medium": { "url": "https://i.ytimg.com/vi/vid00000001/mqdefault.jpg" },
                            "high": { "url": "https://i.ytimg.com/vi/vid00000001/hqdefault.jpg" }
                        },
                        "playlistId": "LL",
                        "position": 0,
                        "resourceId": { "kind": "youtube#video", "videoId": "vid00000001" },
                        "videoOwnerChannelTitle": "Example Engineering",
                        "videoOwnerChannelId": "UC-example"
                    },
                    "contentDetails": { "videoId": "vid00000001", "videoPublishedAt": "2019-11-02T15:30:00Z" }
                },
                {
                    "kind": "youtube#playlistItem",
                    "id": "item-2",
                    "snippet": {
                        "publishedAt": "2026-02-01T10:00:00Z",
                        "title": "Deleted video",
                        "description": "This video is unavailable.",
                        "thumbnails": {},
                        "playlistId": "LL",
                        "position": 1,
                        "resourceId": { "kind": "youtube#video", "videoId": "vid00000002" }
                    },
                    "contentDetails": { "videoId": "vid00000002" }
                }
            ]
        })
    }

    #[test]
    fn parses_a_liked_video_with_its_liked_time_and_tag() {
        let page = parse_page(&fixture()).expect("valid page parses");
        assert_eq!(page.next_token.as_deref(), Some("NEXT_B"));
        assert_eq!(page.items.len(), 2);

        let row = page.items[0].row.as_ref().expect("an available video has a row");
        assert_eq!(page.items[0].video_id, "vid00000001");
        assert_eq!(row.url, "https://www.youtube.com/watch?v=vid00000001");
        assert_eq!(row.title.as_deref(), Some("How a suspension bridge carries its load"));
        assert_eq!(row.author.as_deref(), Some("Example Engineering"));
        assert_eq!(row.tags, Some(json!(["liked"])));
        assert_eq!(row.source_platform.as_deref(), Some("youtube"));
        assert_eq!(row.source_stream_id, "youtube:like:vid00000001");
        assert_eq!(row.timestamp.to_rfc3339(), "2026-03-05T08:00:00+00:00", "occurred_at is when it was liked");
        assert_eq!(row.metadata["video_published_at"], "2019-11-02T15:30:00Z");
        assert_eq!(row.metadata["channel_id"], "UC-example");
        assert_eq!(
            row.thumbnail_url.as_deref(),
            Some("https://i.ytimg.com/vi/vid00000001/mqdefault.jpg"),
            "16:9 medium before the letterboxed high"
        );
    }

    #[test]
    fn a_deleted_video_is_seen_but_not_written() {
        let page = parse_page(&fixture()).unwrap();
        assert_eq!(page.items[1].video_id, "vid00000002");
        assert!(page.items[1].row.is_none());
    }

    #[test]
    fn an_unparseable_liked_time_writes_no_row_rather_than_stamping_now() {
        let mut f = fixture();
        f["items"][0]["snippet"]["publishedAt"] = json!("not a date");
        let page = parse_page(&f).unwrap();
        assert!(page.items[0].row.is_none());
    }

    #[test]
    fn an_empty_list_has_no_videos_and_no_next_page() {
        let page = parse_page(&json!({ "items": [], "pageInfo": { "totalResults": 0 } })).expect("empty is valid");
        assert!(page.items.is_empty() && page.next_token.is_none());
    }

    #[test]
    fn a_body_that_is_not_a_playlist_answer_is_an_error() {
        let err = parse_page(&json!({ "error": { "code": 403, "message": "Forbidden" } }))
            .err()
            .expect("must error, never read as zero likes");
        assert!(err.to_string().contains("no items"), "{err}");
    }

    #[test]
    fn finds_the_likes_playlist_or_no_channel() {
        let with = json!({ "pageInfo": {}, "items": [{ "contentDetails": { "relatedPlaylists": { "likes": "LL", "uploads": "UU-x" } } }] });
        assert_eq!(likes_playlist(&with).unwrap().as_deref(), Some("LL"));
        assert_eq!(likes_playlist(&json!({ "pageInfo": { "totalResults": 0 } })).unwrap(), None);
        assert!(likes_playlist(&json!({ "error": { "message": "bad" } })).is_err());
    }

    #[test]
    fn a_refusal_is_said_in_googles_own_words() {
        let body = r#"{"error":{"code":403,"message":"The request cannot be completed because you have exceeded your quota.","errors":[{"reason":"quotaExceeded","domain":"youtube.quota"}]}}"#;
        assert_eq!(problem(body), "quotaExceeded: The request cannot be completed because you have exceeded your quota.");
        assert_eq!(problem("upstream down"), "upstream down");
    }
}
