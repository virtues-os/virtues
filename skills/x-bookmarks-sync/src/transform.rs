//! X API v2 bookmarks page → `data_content_bookmark` rows.
//!
//! A page is `{ data: [post], meta: { next_token, result_count } }`. The sync
//! asks for posts only, with no expansions (see `POST_FIELDS` in main.rs), so a
//! post carries its text, time, links and counts, and nothing about its author
//! or pictures. The permalink is the id-only form X accepts,
//! `https://x.com/i/status/{id}`.
//!
//! What X does NOT give us: a "bookmarked_at". The list is ordered by save
//! time (newest first) but carries no save timestamp, only the post's own
//! `created_at`. So `occurred_at` is the post's time, the one a person
//! recognizes ("the post from March"). As everywhere, there is no wall-clock
//! fallback: a post we cannot place in time is skipped rather than stamped
//! `now()`.
//!
//! The rows keep the stable id (`x:bookmark:{id}`). Metadata holds only keys
//! with a value: the upsert merges metadata, so a key written as null would
//! erase an author or picture a row got before posts-only reads.

use anyhow::{anyhow, Result};
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use virtues_helpers::bookmarks::{self, BookmarkRow};

/// One parsed page: the rows to write, and the token for the next page.
pub struct ParsedPage {
    pub rows: Vec<XBookmark>,
    pub next_token: Option<String>,
}

/// A bookmark plus the post id the sync needs to know where it stopped. The
/// id also becomes the row's stable identity (`x:bookmark:{id}`).
pub struct XBookmark {
    pub post_id: String,
    row: BookmarkRow,
}

/// Parse one bookmarks page.
///
/// An empty list comes back as `meta.result_count: 0` with no `data`, which
/// parses to no rows. A body with neither `data` nor `meta` is an error: it
/// is not a bookmarks answer, and reading it as "zero bookmarks" would look
/// like a run with nothing new.
pub fn parse_page(body: &Value) -> Result<ParsedPage> {
    let posts: &[Value] = match body.get("data") {
        Some(Value::Array(posts)) => posts,
        Some(other) => return Err(anyhow!("X's bookmarks answer had a data field that is not a list: {other}")),
        None if body.get("meta").is_some() => &[],
        None => return Err(anyhow!("X's bookmarks answer had neither data nor meta: {}", problem(&body.to_string()))),
    };

    let rows = posts.iter().filter_map(parse_post).collect();
    let next_token = body
        .pointer("/meta/next_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(String::from);

    Ok(ParsedPage { rows, next_token })
}

/// One post → a bookmark, or `None` when it has no id or no parseable time.
fn parse_post(post: &Value) -> Option<XBookmark> {
    let post_id = post.get("id").and_then(Value::as_str)?.to_string();

    // RFC 3339, e.g. "2026-03-05T08:00:00.000Z". No wall-clock fallback: an
    // unparseable date drops the row.
    let created_at = post
        .get("created_at")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc))?;

    // A long post's full text is in `note_post`; `text` then holds its first
    // 280 characters. The links are those of the text that is kept.
    let note = post.get("note_post").filter(|n| n.get("text").is_some());
    let text = note
        .and_then(|n| text_field(n, "text"))
        .or_else(|| text_field(post, "text"));
    let urls = note
        .unwrap_or(post)
        .pointer("/entities/urls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut metadata = Map::new();
    metadata.insert("tweet_id".into(), json!(post_id));
    // A picture's own short link stays one of the links: no picture is shown,
    // so the room keeps it in the text, where it leads to the picture on X.
    metadata.insert("links".into(), post_links(&urls));
    let mut keep = |key: &str, v: Option<&Value>| {
        if let Some(v) = v.filter(|v| !v.is_null()) {
            metadata.insert(key.to_string(), v.clone());
        }
    };
    keep("conversation_id_str", post.get("conversation_id"));
    keep("lang", post.get("lang"));
    // The key names match the rows written before posts-only reads.
    let metrics = post.get("public_metrics");
    keep("favorite_count", metrics.and_then(|m| m.get("like_count")));
    keep("retweet_count", metrics.and_then(|m| m.get("repost_count")));
    keep("reply_count", metrics.and_then(|m| m.get("reply_count")));
    keep("bookmark_count", metrics.and_then(|m| m.get("bookmark_count")));

    let row = BookmarkRow {
        url: format!("https://x.com/i/status/{post_id}"),
        // A post has no title; its text is the readable content, so it lands
        // as the description (which the room and the embed text both read).
        title: None,
        description: text,
        source_platform: Some("x".to_string()),
        bookmark_type: Some("bookmark".to_string()),
        author: None,
        // Bookmark folders are a separate set of calls, not read yet.
        tags: None,
        thumbnail_url: None,
        timestamp: created_at,
        source_stream_id: format!("x:bookmark:{post_id}"),
        source_table: "x_bookmarks".to_string(),
        source_provider: "x".to_string(),
        metadata: Value::Object(metadata),
    };

    Some(XBookmark { post_id, row })
}

/// A non-empty, trimmed string field.
fn text_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// The links in a post's text: the short `t.co` link X writes into the text,
/// where it leads, and the readable form X shows. The room shows where a link
/// leads and never the short form.
fn post_links(urls: &[Value]) -> Value {
    let links: Vec<Value> = urls
        .iter()
        .filter_map(|u| {
            let short = u.get("url").and_then(Value::as_str)?;
            let expanded = u.get("expanded_url").and_then(Value::as_str)?;
            let display = u.get("display_url").and_then(Value::as_str).unwrap_or(expanded);
            Some(json!({ "short": short, "expanded": expanded, "display": display }))
        })
        .collect();
    Value::Array(links)
}

/// X's explanation of a refusal, from its problem body (`title` and
/// `detail`), or the start of the body when it is not one. X's problem
/// bodies name the request, never the token.
pub fn problem(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let first = v.pointer("/errors/0").unwrap_or(&v);
    match (first.get("title").and_then(Value::as_str), first.get("detail").and_then(Value::as_str)) {
        (Some(t), Some(d)) => format!("{t}: {d}"),
        (Some(t), None) => t.to_string(),
        (None, Some(d)) => d.to_string(),
        (None, None) => body.chars().take(300).collect(),
    }
}

/// Upsert a run's parsed bookmarks. Idempotent on `x:bookmark:{id}`.
pub async fn write_bookmarks(db: &PgPool, items: &[XBookmark]) -> Result<usize> {
    if items.is_empty() {
        return Ok(0);
    }
    let rows: Vec<BookmarkRow> = items.iter().map(|b| b.row.clone()).collect();
    bookmarks::upsert_bookmarks(db, &rows).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bookmarks page in X API v2's posts-only shape: a post with a link
    /// and a picture's short link, a long post whose full text is in
    /// `note_post`, and a token for the next page. Hand-built, not captured:
    /// a real page is one person's private bookmarks and must never live in
    /// the repo.
    fn fixture() -> Value {
        json!({
            "data": [
                {
                    "id": "1111",
                    "created_at": "2018-10-10T20:19:24.000Z",
                    "text": "a thing worth keeping https://t.co/aaa https://t.co/pic",
                    "lang": "en",
                    "conversation_id": "1111",
                    "edit_history_post_ids": ["1111"],
                    "entities": { "urls": [
                        {
                            "start": 22, "end": 38,
                            "url": "https://t.co/aaa",
                            "expanded_url": "https://example.com/essay",
                            "display_url": "example.com/essay"
                        },
                        {
                            "start": 39, "end": 55,
                            "url": "https://t.co/pic",
                            "expanded_url": "https://x.com/davidokafor/status/1111/photo/1",
                            "display_url": "pic.x.com/pic",
                            "media_key": "3_1"
                        }
                    ]},
                    "public_metrics": {
                        "like_count": 4, "repost_count": 1, "reply_count": 0,
                        "quote_count": 0, "bookmark_count": 2, "impression_count": 90
                    }
                },
                {
                    "id": "2222",
                    "created_at": "2026-03-05T08:00:00.000Z",
                    "text": "the first part of a long post https://t.co/lng",
                    "note_post": {
                        "text": "the first part of a long post, and the rest of it, with a link https://t.co/rest",
                        "entities": { "urls": [{
                            "start": 63, "end": 80,
                            "url": "https://t.co/rest",
                            "expanded_url": "https://example.com/rest",
                            "display_url": "example.com/rest"
                        }]}
                    }
                }
            ],
            "meta": { "result_count": 2, "next_token": "NEXT_B" }
        })
    }

    #[test]
    fn parses_posts_with_their_links_and_the_next_token() {
        let page = parse_page(&fixture()).expect("valid page parses");
        assert_eq!(page.next_token.as_deref(), Some("NEXT_B"));
        assert_eq!(page.rows.len(), 2);

        let first = &page.rows[0];
        assert_eq!(first.post_id, "1111");
        assert_eq!(first.row.url, "https://x.com/i/status/1111", "posts only: the id-only permalink");
        assert_eq!(
            first.row.description.as_deref(),
            Some("a thing worth keeping https://t.co/aaa https://t.co/pic"),
            "the text is kept as X wrote it; the room swaps the links"
        );
        assert_eq!(first.row.source_stream_id, "x:bookmark:1111");
        assert!(first.row.author.is_none() && first.row.thumbnail_url.is_none());
        assert_eq!(first.row.timestamp.to_rfc3339(), "2018-10-10T20:19:24+00:00");
        let m = &first.row.metadata;
        assert_eq!(
            m["links"],
            json!([
                { "short": "https://t.co/aaa", "expanded": "https://example.com/essay", "display": "example.com/essay" },
                { "short": "https://t.co/pic", "expanded": "https://x.com/davidokafor/status/1111/photo/1", "display": "pic.x.com/pic" }
            ]),
            "with no picture shown, the picture's link stays a link"
        );
        assert_eq!(m["favorite_count"], 4);
        assert_eq!(m["retweet_count"], 1);
        assert_eq!(m["bookmark_count"], 2);
    }

    #[test]
    fn metadata_never_carries_an_empty_author_or_picture() {
        // The upsert merges metadata, so a null here would erase what a row
        // already had from before posts-only reads.
        let page = parse_page(&fixture()).unwrap();
        for row in &page.rows {
            let m = row.row.metadata.as_object().unwrap();
            for key in ["author_name", "author_picture_url", "screen_name", "media_short_url"] {
                assert!(!m.contains_key(key), "{key} must not be written");
            }
            assert!(m.values().all(|v| !v.is_null()), "{m:?}");
        }
    }

    #[test]
    fn a_long_post_keeps_its_full_text_and_its_links() {
        let page = parse_page(&fixture()).unwrap();
        let long = &page.rows[1];
        assert_eq!(
            long.row.description.as_deref(),
            Some("the first part of a long post, and the rest of it, with a link https://t.co/rest")
        );
        assert_eq!(
            long.row.metadata["links"],
            json!([{ "short": "https://t.co/rest", "expanded": "https://example.com/rest", "display": "example.com/rest" }])
        );
    }

    #[test]
    fn an_empty_list_has_no_rows_and_no_next_page() {
        let page = parse_page(&json!({ "meta": { "result_count": 0 } })).expect("empty is valid");
        assert!(page.rows.is_empty());
        assert!(page.next_token.is_none());
    }

    #[test]
    fn a_body_that_is_not_a_bookmarks_answer_is_an_error() {
        let err = parse_page(&json!({ "title": "Unauthorized", "detail": "Unauthorized" }))
            .err()
            .expect("must error, never read as zero bookmarks");
        assert!(err.to_string().contains("neither data nor meta"), "{err}");
    }

    #[test]
    fn an_unparseable_time_drops_the_row_rather_than_stamping_now() {
        let mut f = fixture();
        f["data"][0]["created_at"] = json!("not a date");
        let page = parse_page(&f).expect("still parses");
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].post_id, "2222");
    }

    #[test]
    fn a_refusal_is_said_in_xs_own_words() {
        assert_eq!(
            problem(r#"{"title":"Forbidden","detail":"Your app has no credits left.","type":"about:blank"}"#),
            "Forbidden: Your app has no credits left."
        );
        assert_eq!(problem(r#"{"errors":[{"title":"Invalid Request","detail":"bad field"}]}"#), "Invalid Request: bad field");
        assert_eq!(problem("upstream down"), "upstream down");
    }
}
