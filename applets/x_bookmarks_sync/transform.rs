//! X API v2 bookmarks page → `data_content_bookmark` rows.
//!
//! A page is `{ data: [post], includes: { users, media }, meta: { next_token,
//! result_count } }`. Each post names its author by `author_id` and its
//! pictures by `attachments.media_keys`; the users and media they name are in
//! `includes`.
//!
//! What X does NOT give us: a "bookmarked_at". The list is ordered by save
//! time (newest first) but carries no save timestamp, only the post's own
//! `created_at`. So `occurred_at` is the post's time, the one a person
//! recognizes ("the post from March"). As everywhere, there is no wall-clock
//! fallback: a post we cannot place in time is skipped rather than stamped
//! `now()`.
//!
//! The rows keep the stable id (`x:bookmark:{id}`) and the metadata keys the
//! bookmark room reads (`author_name`, `author_picture_url`, `links`,
//! `media_short_url`).

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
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

    let users = index(body.pointer("/includes/users"), "id");
    let media = index(body.pointer("/includes/media"), "media_key");

    let rows = posts.iter().filter_map(|p| parse_post(p, &users, &media)).collect();
    let next_token = body
        .pointer("/meta/next_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .map(String::from);

    Ok(ParsedPage { rows, next_token })
}

/// The objects in an `includes` list, by `key`.
fn index<'a>(list: Option<&'a Value>, key: &str) -> HashMap<&'a str, &'a Value> {
    list.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| Some((item.get(key)?.as_str()?, item)))
                .collect()
        })
        .unwrap_or_default()
}

/// One post → a bookmark, or `None` when it has no id or no parseable time.
fn parse_post(post: &Value, users: &HashMap<&str, &Value>, media: &HashMap<&str, &Value>) -> Option<XBookmark> {
    let post_id = post.get("id").and_then(Value::as_str)?.to_string();

    // RFC 3339, e.g. "2026-03-05T08:00:00.000Z". No wall-clock fallback: an
    // unparseable date drops the row.
    let created_at = post
        .get("created_at")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc))?;

    let author = post
        .get("author_id")
        .and_then(Value::as_str)
        .and_then(|id| users.get(id).copied());
    let username = author.and_then(|u| text_field(u, "username"));
    let author_name = author.and_then(|u| text_field(u, "name"));
    // X serves a 48px `_normal` picture by default; the 200px cut of the
    // same picture is asked for instead, so it stays sharp on a bookmark's
    // page.
    let author_picture_url = author
        .and_then(|u| text_field(u, "profile_image_url"))
        .filter(|u| u.starts_with("https://"))
        .map(|u| u.replace("_normal.", "_200x200."));

    // The canonical permalink. Falls back to the id-only form X itself
    // accepts when the author is missing, so `url` is never empty (the room,
    // the citation chip and canonicalization all assume it).
    let url = match &username {
        Some(h) => format!("https://x.com/{h}/status/{post_id}"),
        None => format!("https://x.com/i/status/{post_id}"),
    };

    // A long post's full text is in `note_post`; `text` then holds its first
    // 280 characters.
    let note = post.get("note_post").filter(|n| n.get("text").is_some());
    let text = note
        .and_then(|n| text_field(n, "text"))
        .or_else(|| text_field(post, "text"));
    let entity_urls = |v: Option<&Value>| -> Vec<Value> {
        v.and_then(|v| v.pointer("/entities/urls"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let text_urls = if note.is_some() { entity_urls(note) } else { entity_urls(Some(post)) };

    let first_media = post
        .pointer("/attachments/media_keys")
        .and_then(Value::as_array)
        .and_then(|keys| keys.first())
        .and_then(Value::as_str)
        .and_then(|k| media.get(k).copied());
    // A photo has `url`; a video or GIF has a still in `preview_image_url`.
    let thumbnail_url = first_media
        .and_then(|m| text_field(m, "url").or_else(|| text_field(m, "preview_image_url")));
    // X appends a short link to the post's own picture at the end of the
    // text, as a URL entity carrying that picture's `media_key`. The picture
    // is shown, so the room removes this link from the text.
    let media_key = first_media.and_then(|m| m.get("media_key")).and_then(Value::as_str);
    let media_short_url = entity_urls(Some(post))
        .iter()
        .chain(text_urls.iter())
        .find(|u| media_key.is_some() && u.get("media_key").and_then(Value::as_str) == media_key)
        .and_then(|u| u.get("url").and_then(Value::as_str))
        .map(String::from);

    let metrics = post.get("public_metrics");
    let metric = |k: &str| metrics.and_then(|m| m.get(k)).cloned().unwrap_or(Value::Null);

    let row = BookmarkRow {
        url,
        // A post has no title; its text is the readable content, so it lands
        // as the description (which the room and the embed text both read).
        title: None,
        description: text,
        source_platform: Some("x".to_string()),
        bookmark_type: Some("bookmark".to_string()),
        author: username.clone(),
        // Bookmark folders are a separate set of calls, not read yet.
        tags: None,
        thumbnail_url,
        timestamp: created_at,
        source_stream_id: format!("x:bookmark:{post_id}"),
        source_table: "x_bookmarks".to_string(),
        source_provider: "x".to_string(),
        // The key names match the rows written before the official API, so
        // every X bookmark row has the same shape.
        metadata: json!({
            "tweet_id": post_id,
            "screen_name": username,
            "conversation_id_str": post.get("conversation_id").and_then(Value::as_str),
            "lang": post.get("lang").and_then(Value::as_str),
            "favorite_count": metric("like_count"),
            "retweet_count": metric("repost_count"),
            "reply_count": metric("reply_count"),
            "bookmark_count": metric("bookmark_count"),
            "author_name": author_name,
            "author_picture_url": author_picture_url,
            "links": post_links(&text_urls),
            "media_short_url": media_short_url,
        }),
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
/// leads and never the short form. A picture's own link is not one of them.
fn post_links(urls: &[Value]) -> Value {
    let links: Vec<Value> = urls
        .iter()
        .filter(|u| u.get("media_key").and_then(Value::as_str).is_none())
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

    /// A bookmarks page in X API v2's shape: a post with a link and a
    /// picture, a long post whose full text is in `note_post`, and a token
    /// for the next page. Hand-built, not captured: a real page is one
    /// person's private bookmarks and must never live in the repo.
    fn fixture() -> Value {
        json!({
            "data": [
                {
                    "id": "1111",
                    "author_id": "u1",
                    "created_at": "2018-10-10T20:19:24.000Z",
                    "text": "a thing worth keeping https://t.co/aaa https://t.co/pic",
                    "lang": "en",
                    "conversation_id": "1111",
                    "attachments": { "media_keys": ["3_1"] },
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
                    "author_id": "u2",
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
            "includes": {
                "users": [
                    { "id": "u1", "username": "davidokafor", "name": "David Okafor",
                      "profile_image_url": "https://images.example.com/p/abc_normal.jpg" },
                    { "id": "u2", "username": "nick", "name": "Nick",
                      "profile_image_url": "https://images.example.com/p/nick_normal.png" }
                ],
                "media": [
                    { "media_key": "3_1", "type": "photo", "url": "https://images.example.com/m/1.jpg" }
                ]
            },
            "meta": { "result_count": 2, "next_token": "NEXT_B" }
        })
    }

    #[test]
    fn parses_posts_with_their_authors_pictures_and_the_next_token() {
        let page = parse_page(&fixture()).expect("valid page parses");
        assert_eq!(page.next_token.as_deref(), Some("NEXT_B"));
        assert_eq!(page.rows.len(), 2);

        let first = &page.rows[0];
        assert_eq!(first.post_id, "1111");
        assert_eq!(first.row.url, "https://x.com/davidokafor/status/1111");
        assert_eq!(
            first.row.description.as_deref(),
            Some("a thing worth keeping https://t.co/aaa https://t.co/pic"),
            "the text is kept as X wrote it; the room swaps the links"
        );
        assert_eq!(first.row.source_stream_id, "x:bookmark:1111");
        assert_eq!(first.row.author.as_deref(), Some("davidokafor"));
        assert_eq!(first.row.thumbnail_url.as_deref(), Some("https://images.example.com/m/1.jpg"));
        assert_eq!(first.row.timestamp.to_rfc3339(), "2018-10-10T20:19:24+00:00");
        let m = &first.row.metadata;
        assert_eq!(m["author_name"], "David Okafor");
        assert_eq!(m["author_picture_url"], "https://images.example.com/p/abc_200x200.jpg");
        assert_eq!(
            m["links"],
            json!([{ "short": "https://t.co/aaa", "expanded": "https://example.com/essay", "display": "example.com/essay" }]),
            "the picture's own link is not listed"
        );
        assert_eq!(m["media_short_url"], "https://t.co/pic");
        assert_eq!(m["favorite_count"], 4);
        assert_eq!(m["retweet_count"], 1);
        assert_eq!(m["bookmark_count"], 2);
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
        assert_eq!(long.row.metadata["author_name"], "Nick");
        assert!(long.row.thumbnail_url.is_none());
        assert!(long.row.metadata["media_short_url"].is_null());
    }

    #[test]
    fn a_video_uses_its_still() {
        let mut f = fixture();
        f["includes"]["media"] = json!([
            { "media_key": "3_1", "type": "video", "preview_image_url": "https://images.example.com/m/v.jpg" }
        ]);
        let page = parse_page(&f).unwrap();
        assert_eq!(page.rows[0].row.thumbnail_url.as_deref(), Some("https://images.example.com/m/v.jpg"));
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
    fn a_missing_author_falls_back_to_the_id_permalink() {
        let mut f = fixture();
        f["includes"]["users"] = json!([]);
        let page = parse_page(&f).expect("parses without authors");
        assert_eq!(page.rows[0].row.url, "https://x.com/i/status/1111");
        assert!(page.rows[0].row.author.is_none());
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
