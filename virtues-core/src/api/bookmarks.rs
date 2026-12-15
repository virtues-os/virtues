//! In-app bookmark save — the manual capture door (agents/record/bookmarks.md).
//!
//! `POST /api/bookmarks` is the zero-dependency way to get a URL into
//! `data_content_bookmark`: the URL box in the web app, chat, and (until the
//! share extension lands) anything else that can reach the box. Rows land
//! through the same shared normalizer as every sync source; what's different
//! here is identity and the note:
//!
//! - **Identity is the canonicalized URL**, not a source GUID — re-saving the
//!   same page upserts (bumps the timestamp, merges tags) instead of
//!   duplicating. Tracking params and fragments don't split identity.
//! - **`note` is written here and only here.** The shared upsert deliberately
//!   never touches it (a sync row's NULL would clobber the user's words), so
//!   the user-authored note lands in its own deliberate UPDATE.
//!
//! No title/content fetch happens at save time — capture must be instant; the
//! enrichment sweep backfills titles and extraction records later.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;
use virtues_helpers::bookmarks::{canonical_url_for_identity, upsert_bookmarks, BookmarkRow};

#[derive(Debug, Clone, Deserialize)]
pub struct SaveBookmarkRequest {
    pub url: String,
    /// User marginalia — the whisper. Optional, never required.
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// A piece of the page you kept with ⌘D in the Mac app. Each piece is a
    /// bookmark of its own, so two passages from one page stay apart.
    #[serde(default)]
    pub piece: Option<Piece>,
    /// The page's title, for a piece: the enrichment pass titles a page,
    /// and a piece is saved with the title it was read under.
    #[serde(default)]
    pub title: Option<String>,
}

/// What a kept piece holds (agents/plan/mac-browser-plan.md, slice 4). It
/// is stored in the row's `metadata.piece`, and the row's URL points back
/// at it: a text fragment for a passage, a media fragment for a moment.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Piece {
    /// Words you selected on the page.
    Passage { text: String },
    /// A stretch of the page's video or audio.
    Moment { start_ms: u64, end_ms: u64 },
}

/// The longest passage kept. A selection past it is cut.
const MAX_PASSAGE_CHARS: usize = 4000;

// The three reads below select `occurred_at AS timestamp`: the column was
// renamed on 2026-08-17 and the SQL text swept, but these structs decode by
// field NAME, and `timestamp` is what the web client reads off the wire. The
// alias holds both; without it every read here was a 500 for a month, and the
// handler never logged it (see `error_response`).
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SavedBookmark {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub note: Option<String>,
    pub tags: Option<serde_json::Value>,
    pub timestamp: crate::types::Timestamp,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BookmarkListItem {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub note: Option<String>,
    pub source_platform: Option<String>,
    pub bookmark_type: Option<String>,
    pub author: Option<String>,
    pub tags: Option<serde_json::Value>,
    /// The bookmark's picture, always a Drive copy: see [`picture_url_sql`].
    pub picture_url: Option<String>,
    /// How it arrived: see [`DOOR_SQL`].
    pub door: String,
    /// What the card shows beyond the row's columns: see [`details_sql`].
    pub details: serde_json::Value,
    /// The source's own time: when a post was written, when a page was
    /// bookmarked in a browser. `occurred_at` on the row.
    pub timestamp: crate::types::Timestamp,
    /// When it was saved, as well as anyone can tell: see [`SAVED_AT_SQL`].
    /// The room groups and orders by this.
    pub saved_at: crate::types::Timestamp,
    /// `medium` off the extraction record — "article", "reference",
    /// "repository".
    pub medium: Option<String>,
}

/// When a bookmark was saved.
///
/// X and Instagram give no save time: `occurred_at` is when the post was
/// written, so a post from 2019 saved yesterday would group under 2019. Safari
/// stores no date at all and its rows carry the epoch sentinel. For those, the
/// best available save time is when this server first saw the row
/// (`created_at`). Every other door stamps the save itself.
pub const SAVED_AT_SQL: &str = "CASE \
     WHEN data_content_bookmark.source_platform IN ('x', 'instagram') \
       OR data_content_bookmark.occurred_at <= 'epoch'::timestamptz \
     THEN data_content_bookmark.created_at \
     ELSE data_content_bookmark.occurred_at END";

/// The picture to show for a bookmark: a Drive file route, or NULL.
///
/// Only Drive copies are served. A platform's own image link expires within
/// hours, and loading it from the platform tells it what the person opened, so
/// a `thumbnail_url` that is still remote shows nothing until
/// `bookmark_media::keep_remote_pictures` has copied it. An asset-backed row
/// shows its asset when that file is an image; a remote picture copied later
/// is named in `metadata.picture_id`.
///
/// An X author's profile photo kept as a post's picture is not served: it
/// stood in for a post with no picture (`bookmark_enrichment::post_picture`),
/// and copies kept before that check still exist.
fn picture_url_sql() -> String {
    use crate::bookmark_enrichment::{image_asset_sql, ASSET_FILE_ID_SQL, X_PROFILE_PHOTO};
    format!(
        "CASE \
         WHEN {image} THEN '/api/drive/files/' || {asset} || '/download?disposition=inline' \
         WHEN data_content_bookmark.metadata->>'picture_id' IS NOT NULL \
              AND NOT (data_content_bookmark.source_platform IS NOT DISTINCT FROM 'x' \
                       AND data_content_bookmark.thumbnail_url LIKE '%{X_PROFILE_PHOTO}%') \
           THEN '/api/drive/files/' || (data_content_bookmark.metadata->>'picture_id') \
                || '/download?disposition=inline' \
         END",
        image = image_asset_sql(),
        asset = ASSET_FILE_ID_SQL,
    )
}

/// How much the box knows about a bookmark, as one field.
///
/// Derived here rather than in the client because the rule involves columns
/// the client should not have to reason about (`metadata.asset_id`, the
/// `/drive/file_` url form, the drive file's type) — and because the same
/// expression has to serve both the SELECT and the facet's WHERE.
///
/// The states are the ones a person can act on, not the ones the queue uses
/// internally: `held` and `queued` are both `pending` in the table, but only
/// one of them is waiting on something that exists. `queued` is a page or an
/// image the sweep will read; `held` is an asset no pass reads yet — video,
/// audio, a file that left Drive. It used to mean every asset, until the image
/// pass arrived; the definition is borrowed from the sweep's own claim query
/// (`bookmark_enrichment::image_asset_sql`) so the room can never say an image
/// is waiting on a pass that is already reading it.
fn state_sql() -> String {
    format!(
        "CASE \
         WHEN enrichment_status = 'done' THEN 'enriched' \
         WHEN enrichment_status = 'failed' THEN 'failed' \
         WHEN enrichment_status = 'skipped' THEN 'skipped' \
         WHEN {asset} AND NOT {image} THEN 'held' \
         ELSE 'queued' END",
        asset = crate::bookmark_enrichment::ASSET_BACKED_SQL,
        image = crate::bookmark_enrichment::image_asset_sql(),
    )
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListBookmarksQuery {
    #[serde(default)]
    pub offset: i64,
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub search: Option<String>,
    /// `asc` sorts oldest-first; anything else is newest-first.
    #[serde(default)]
    pub dir: Option<String>,
    /// One of the [`DOOR_SQL`] values: how the saves arrived.
    #[serde(default)]
    pub door: Option<String>,
}

fn default_limit() -> i64 {
    50
}

/// A Drive file id, as an expression, turned into the route the web loads.
fn drive_route(id_sql: &str) -> String {
    format!(
        "CASE WHEN ({id_sql}) IS NOT NULL \
         THEN '/api/drive/files/' || ({id_sql}) || '/download?disposition=inline' END"
    )
}

/// The facts a card shows beyond the row's own columns, as one object, with
/// absent facts left out so the card never holds an empty slot.
///
/// - `author_name`, `author_picture_url`: a post's author (X sync).
/// - `site_name`, `icon_url`: the name and icon a page gives itself.
/// - `duration_secs`, `reading_minutes`: how long a video runs, how long a
///   page takes to read.
/// - `links`, `media_short_url`: a post's short links and where they lead, and
///   the short link X appends for the post's own picture.
/// - `link_preview`: the page a post links to (`url`, `title`, `site_name`,
///   `picture_url`).
///
/// - `piece`: what a kept piece holds, `{kind: passage, text}` or
///   `{kind: moment, start_ms, end_ms}`.
///
/// Every picture is a Drive route; the remote addresses in `metadata` are
/// never returned.
fn details_sql() -> String {
    let m = "data_content_bookmark.metadata";
    format!(
        "jsonb_strip_nulls(jsonb_build_object( \
           'author_name', {m}->'author_name', \
           'author_picture_url', {author_pic}, \
           'site_name', {m}->'site_name', \
           'icon_url', {icon}, \
           'duration_secs', {m}->'duration_secs', \
           'reading_minutes', {m}->'reading_minutes', \
           'links', {m}->'links', \
           'media_short_url', {m}->'media_short_url', \
           'piece', {m}->'piece', \
           'link_preview', CASE WHEN jsonb_typeof({m}->'link_preview') = 'object' THEN \
             jsonb_strip_nulls(jsonb_build_object( \
               'url', {m}->'link_preview'->'url', \
               'title', {m}->'link_preview'->'title', \
               'site_name', {m}->'link_preview'->'site_name', \
               'picture_url', {preview_pic})) END))",
        author_pic = drive_route(&format!("{m}->>'author_picture_id'")),
        icon = drive_route(&format!("{m}->>'icon_id'")),
        preview_pic = drive_route(&format!("{m}->'link_preview'->>'picture_id'")),
    )
}

/// Link a bookmark's mentions to Wiki pages with exactly the same name.
///
/// Exact, case-insensitive matching only: a page is linked when exactly one
/// is named what the extraction record names. Otherwise the mention stays
/// plain text, including when two pages share the name, since either could be
/// wrong. A person's page is linked only for a name of two or more words, so a
/// saved post about a public figure called "Claude" does not link to someone
/// in your life who shares the first name.
///
/// Names are returned once each, in the record's order, whatever their case.
pub async fn link_mentions(db: &PgPool, names: &[String]) -> Result<Vec<Mention>> {
    let mut seen = std::collections::HashSet::new();
    let names: Vec<String> = names
        .iter()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty() && seen.insert(n.to_lowercase()))
        .collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let lowered: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let pages: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT lower(name), 'person', id FROM wiki_people
          WHERE lower(name) = ANY($1) AND name ~ '\\S\\s+\\S'
         UNION ALL
         SELECT lower(name), 'place', id FROM wiki_places WHERE lower(name) = ANY($1)
         UNION ALL
         SELECT lower(name), 'org', id FROM wiki_orgs WHERE lower(name) = ANY($1)
         UNION ALL
         SELECT lower(title), 'object', id FROM wiki_objects WHERE lower(title) = ANY($1)",
    )
    .bind(&lowered)
    .fetch_all(db)
    .await?;

    Ok(names
        .iter()
        .zip(&lowered)
        .map(|(name, low)| {
            let mut hits = pages.iter().filter(|(n, _, _)| n == low);
            let route = match (hits.next(), hits.next()) {
                (Some((_, kind, id)), None) => Some(format!("/{kind}/{id}")),
                _ => None,
            };
            Mention { name: name.clone(), route }
        })
        .collect())
}

/// How a bookmark arrived, as the room's filters name it: `instagram`, `x`,
/// `github`, `youtube`, `iphone`, `hand` or `browser`.
///
/// This is the door, not the platform. A post shared from Instagram on the
/// phone has `source_platform = 'instagram'` and arrived through the iPhone's
/// share sheet; the room files it under iPhone. Browser covers every browser
/// the Mac collector reads (Safari, Chrome, Arc, Dia and the rest), which is
/// every row the other doors do not claim.
pub const DOOR_SQL: &str = "CASE \
     WHEN data_content_bookmark.source_table = 'ios_share' THEN 'iphone' \
     WHEN data_content_bookmark.source_platform = 'instagram' THEN 'instagram' \
     WHEN data_content_bookmark.source_platform = 'x' THEN 'x' \
     WHEN data_content_bookmark.source_platform = 'github' THEN 'github' \
     WHEN data_content_bookmark.source_platform = 'youtube' THEN 'youtube' \
     WHEN data_content_bookmark.source_platform = 'web' THEN 'hand' \
     ELSE 'browser' END";

#[derive(Debug, Clone, Serialize)]
pub struct BookmarkPage {
    pub items: Vec<BookmarkListItem>,
    pub total: i64,
}

/// One page of bookmarks, most recently saved first.
///
/// Tombstoned rows (`deleted_at_source`) are hidden: the user removed the
/// bookmark at its source, so it should leave the shelf — but the row stays in
/// the table, because a note they wrote on it is theirs and a re-add should
/// restore rather than duplicate.
pub async fn list_bookmarks(db: &PgPool, q: ListBookmarksQuery) -> Result<BookmarkPage> {
    let limit = q.limit.clamp(1, 200);
    let offset = q.offset.max(0);
    // `%` and `_` in a user's search string are LIKE wildcards, not text —
    // escape them so searching for "50%" doesn't match everything.
    let search = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let pattern = search.map(|s| {
        format!(
            "%{}%",
            s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        )
    });
    let ascending = q.dir.as_deref() == Some("asc");

    // Every filter is `($n IS NULL OR …)` so one prepared shape serves all
    // combinations — no dynamic SQL assembly, and nothing user-supplied ever
    // reaches the statement text.
    // Search covers everything that describes a save, including the
    // extraction record's text (`extraction_text`: its description, subjects,
    // entities and the phrases it expects a person to type), so a save is
    // found by what the image pass saw as well as by what the source said.
    let where_sql = format!(
        "WHERE deleted_at_source IS NULL
           AND ($1::text IS NULL
                OR title ILIKE $1 ESCAPE '\\'
                OR url ILIKE $1 ESCAPE '\\'
                OR description ILIKE $1 ESCAPE '\\'
                OR note ILIKE $1 ESCAPE '\\'
                OR author ILIKE $1 ESCAPE '\\'
                OR tags::text ILIKE $1 ESCAPE '\\'
                OR extraction_text ILIKE $1 ESCAPE '\\')
           AND ($2::text IS NULL OR ({DOOR_SQL}) = $2)"
    );

    // A cleared control sends `door=`; that means no filter, not "match the
    // empty string", which matches nothing and looks like a broken filter.
    let door = q.door.as_deref().map(str::trim).filter(|d| !d.is_empty());

    let total: (i64,) = sqlx::query_as(&format!(
        "SELECT COUNT(*) FROM data_content_bookmark {where_sql}"
    ))
    .bind(&pattern)
    .bind(door)
    .fetch_one(db)
    .await?;

    // Ties on `saved_at` are common: a first sync gives hundreds of posts the
    // same `created_at`. The source's own time breaks them, which keeps a
    // synced batch in the order the posts were written.
    let dir = if ascending { "ASC" } else { "DESC" };
    //
    // A site gives every page the same preview image and blurb when it has
    // nothing page-specific, so cards from one site looked identical. On the
    // shelf, an image or description that another live bookmark also carries
    // is not the page's own: the picture is left out, and the description
    // gives way to the one enrichment wrote for this page. A YouTube or X
    // picture is per video or post, so it is never shared and stays.
    let items = sqlx::query_as::<_, BookmarkListItem>(&format!(
        "WITH shared_pictures AS (
             SELECT thumbnail_url FROM data_content_bookmark
              WHERE deleted_at_source IS NULL AND thumbnail_url IS NOT NULL
              GROUP BY thumbnail_url HAVING COUNT(*) > 1
         ), shared_descriptions AS (
             SELECT description FROM data_content_bookmark
              WHERE deleted_at_source IS NULL AND description IS NOT NULL
              GROUP BY description HAVING COUNT(*) > 1
         )
         SELECT id, url, title,
                CASE WHEN description IN (SELECT description FROM shared_descriptions)
                     THEN NULLIF(extraction->>'description', '')
                     ELSE description END AS description,
                note, source_platform, bookmark_type, author, tags,
                CASE WHEN thumbnail_url IN (SELECT thumbnail_url FROM shared_pictures)
                     THEN NULL ELSE ({picture}) END AS picture_url,
                ({DOOR_SQL}) AS door,
                ({details}) AS details,
                occurred_at AS timestamp, ({SAVED_AT_SQL}) AS saved_at,
                extraction->>'medium' AS medium
           FROM data_content_bookmark
           {where_sql}
          ORDER BY saved_at {dir}, occurred_at {dir}, id
          LIMIT $3 OFFSET $4",
        picture = picture_url_sql(),
        details = details_sql(),
    ))
    .bind(&pattern)
    .bind(door)
    .bind(limit)
    .bind(offset)
    .fetch_all(db)
    .await?;

    Ok(BookmarkPage {
        items,
        total: total.0,
    })
}

/// One bookmark, for its detail view.
///
/// Returns the tombstoned ones too, unlike the list. A row removed at its
/// source still has the user's note on it, and a link to it — from a citation,
/// a project, a pinned tab — should open something rather than 404. The
/// `deleted_at_source` field is in the payload so the view can say so.
pub async fn get_bookmark(db: &PgPool, id: &str) -> Result<BookmarkDetail> {
    let state_sql = state_sql();
    let mut detail = sqlx::query_as::<_, BookmarkDetail>(&format!(
        "SELECT id, url, title, description, note, source_platform, bookmark_type,
                author, tags, ({picture}) AS picture_url, ({DOOR_SQL}) AS door,
                ({details}) AS details,
                occurred_at AS timestamp, ({SAVED_AT_SQL}) AS saved_at, deleted_at_source,
                enrichment_model, enriched_at, extraction,
                extraction->>'medium' AS medium,
                ({state_sql}) AS state
           FROM data_content_bookmark WHERE id = $1",
        picture = picture_url_sql(),
        details = details_sql(),
    ))
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| Error::NotFound(format!("no bookmark {id}")))?;
    let names: Vec<String> = detail
        .extraction
        .as_ref()
        .and_then(|e| e.get("entities"))
        .and_then(|e| e.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str()).map(String::from).collect())
        .unwrap_or_default();
    detail.mentions = link_mentions(db, &names).await?;
    Ok(detail)
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct BookmarkDetail {
    pub id: String,
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub note: Option<String>,
    pub source_platform: Option<String>,
    pub bookmark_type: Option<String>,
    pub author: Option<String>,
    pub tags: Option<serde_json::Value>,
    pub picture_url: Option<String>,
    pub door: String,
    pub details: serde_json::Value,
    pub timestamp: crate::types::Timestamp,
    pub saved_at: crate::types::Timestamp,
    pub deleted_at_source: Option<crate::types::Timestamp>,
    pub enrichment_model: Option<String>,
    pub enriched_at: Option<crate::types::Timestamp>,
    /// The whole record, so the view can render its aspects as aspects rather
    /// than as a JSON blob.
    pub extraction: Option<serde_json::Value>,
    pub medium: Option<String>,
    pub state: String,
    /// The extraction record's entities, each linked to its Wiki page when
    /// one has exactly that name: see [`link_mentions`].
    #[sqlx(skip)]
    pub mentions: Vec<Mention>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Mention {
    pub name: String,
    /// The Wiki page (`/person/…`, `/place/…`, `/org/…`, `/object/…`), or
    /// none when no page has this exact name.
    pub route: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateNoteRequest {
    /// The user's words. `null` or blank clears it — writing nothing is a
    /// legitimate edit, and forcing a note to be non-empty forever would make
    /// the field a trap rather than a margin.
    pub note: Option<String>,
}

/// Write the user's note. The one column a person authors.
///
/// Deliberately its own endpoint rather than a general PATCH: every other field
/// on this row is either the source's or the enrichment pass's, and an endpoint
/// that could write them would eventually be used to.
pub async fn update_note(db: &PgPool, id: &str, req: UpdateNoteRequest) -> Result<BookmarkDetail> {
    let note = req
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());

    let updated = sqlx::query(
        "UPDATE data_content_bookmark SET note = $2, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(note)
    .execute(db)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(Error::NotFound(format!("no bookmark {id}")));
    }

    // The note is part of the embed text, so editing it changes the document.
    // Nothing to do here — the indexer keys on md5(embed_text) and will
    // re-embed this row on its next pass.
    get_bookmark(db, id).await
}

/// Save a URL as a bookmark (idempotent on canonical URL).
pub async fn save_bookmark(db: &PgPool, req: SaveBookmarkRequest) -> Result<SavedBookmark> {
    let url = req.url.trim().to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(Error::InvalidInput(
            "url must start with http:// or https://".to_string(),
        ));
    }

    if let Some(piece) = req.piece.clone() {
        return save_piece(db, &url, piece, &req).await;
    }

    let canonical = canonical_url_for_identity(&url);
    // Hash the canonical URL rather than embedding it: source_stream_id is a
    // UNIQUE btree key with a ~2.7KB ceiling (see mac_ingest's browser-history
    // lesson), and URLs can be arbitrarily long.
    let url_hash = Uuid::new_v5(&Uuid::NAMESPACE_URL, canonical.as_bytes());
    let source_stream_id = format!("app:url:{url_hash}");

    // A re-save must not regress the row: title/description/thumbnail are in
    // the shared upsert's update set (sync sources own them there), so a
    // manual save carrying None for them would NULL a previously enriched
    // title — and a tag-less re-save would wipe the user's tags. Carry the
    // existing values through; the request's tags win only when provided.
    let existing: Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        Option<serde_json::Value>,
    )> = sqlx::query_as(
        "SELECT title, description, thumbnail_url, tags
               FROM data_content_bookmark WHERE source_stream_id = $1",
    )
    .bind(&source_stream_id)
    .fetch_optional(db)
    .await?;
    let (prev_title, prev_description, prev_thumbnail, prev_tags) =
        existing.unwrap_or((None, None, None, None));

    let tags = req
        .tags
        .as_ref()
        .filter(|t| !t.is_empty())
        .map(|t| serde_json::json!(t))
        .or(prev_tags);

    let row = BookmarkRow {
        url,
        title: prev_title,
        description: prev_description,
        source_platform: Some("web".to_string()),
        bookmark_type: Some("save".to_string()),
        author: None,
        tags,
        thumbnail_url: prev_thumbnail,
        // For a manual save, creation IS the event — the one producer where
        // the wall clock is the honest timestamp. Identity comes from the URL,
        // so a re-save bumps the row to now instead of minting a duplicate.
        timestamp: chrono::Utc::now(),
        source_stream_id: source_stream_id.clone(),
        source_table: "app_saves".to_string(),
        source_provider: "app".to_string(),
        metadata: serde_json::json!({ "canonical_url": canonical }),
    };
    upsert_bookmarks(db, &[row]).await.map_err(from_anyhow)?;

    // The note travels outside the shared upsert (see module docs). Guarded on
    // presence, so a note-less re-save keeps the existing note untouched.
    if let Some(note) = req.note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        sqlx::query(
            "UPDATE data_content_bookmark SET note = $2, updated_at = now()
              WHERE source_stream_id = $1",
        )
        .bind(&source_stream_id)
        .bind(note)
        .execute(db)
        .await?;
    }

    let saved = sqlx::query_as::<_, SavedBookmark>(
        "SELECT id, url, title, note, tags, occurred_at AS timestamp
           FROM data_content_bookmark WHERE source_stream_id = $1",
    )
    .bind(&source_stream_id)
    .fetch_one(db)
    .await?;
    Ok(saved)
}

/// Save a piece of a page as a bookmark of its own: a new row every time,
/// with the piece in its metadata, your why as its note, and a URL that
/// opens at the piece.
async fn save_piece(db: &PgPool, url: &str, piece: Piece, req: &SaveBookmarkRequest) -> Result<SavedBookmark> {
    let piece = match piece {
        Piece::Passage { text } => {
            let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                return Err(Error::InvalidInput("Select some words on the page first.".into()));
            }
            Piece::Passage { text: text.chars().take(MAX_PASSAGE_CHARS).collect() }
        }
        Piece::Moment { start_ms, end_ms } if end_ms <= start_ms => {
            return Err(Error::InvalidInput("The moment has to end after it starts.".into()));
        }
        moment => moment,
    };
    let source_stream_id = format!("app:piece:{}", Uuid::new_v4());
    let page = url.split('#').next().unwrap_or(url);
    let row = BookmarkRow {
        url: format!("{page}#{}", piece_fragment(&piece)),
        title: req.title.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string),
        description: None,
        source_platform: Some("web".to_string()),
        bookmark_type: Some("piece".to_string()),
        author: None,
        tags: req.tags.as_ref().filter(|t| !t.is_empty()).map(|t| serde_json::json!(t)),
        thumbnail_url: None,
        timestamp: chrono::Utc::now(),
        source_stream_id: source_stream_id.clone(),
        source_table: "app_saves".to_string(),
        source_provider: "app".to_string(),
        metadata: serde_json::json!({ "canonical_url": canonical_url_for_identity(page), "piece": piece }),
    };
    upsert_bookmarks(db, &[row]).await.map_err(from_anyhow)?;
    if let Some(note) = req.note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        sqlx::query("UPDATE data_content_bookmark SET note = $2, updated_at = now() WHERE source_stream_id = $1")
            .bind(&source_stream_id)
            .bind(note)
            .execute(db)
            .await?;
    }
    let saved = sqlx::query_as::<_, SavedBookmark>(
        "SELECT id, url, title, note, tags, occurred_at AS timestamp
           FROM data_content_bookmark WHERE source_stream_id = $1",
    )
    .bind(&source_stream_id)
    .fetch_one(db)
    .await?;
    Ok(saved)
}

/// The URL fragment that opens a page at a piece: a text fragment
/// (`#:~:text=start,end`) for a passage, a media fragment (`#t=12,72`) for a
/// moment.
fn piece_fragment(piece: &Piece) -> String {
    match piece {
        Piece::Passage { text } => {
            let words: Vec<&str> = text.split(' ').collect();
            if words.len() <= 12 {
                format!(":~:text={}", fragment_encode(text))
            } else {
                let start = words[..6].join(" ");
                let end = words[words.len() - 6..].join(" ");
                format!(":~:text={},{}", fragment_encode(&start), fragment_encode(&end))
            }
        }
        Piece::Moment { start_ms, end_ms } => format!("t={},{}", start_ms / 1000, end_ms.div_ceil(1000)),
    }
}

/// Percent-encode for a text fragment: everything but letters, digits and
/// `.`, `_` and `~`, so `-`, `,` and `&` cannot end a part early.
fn fragment_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn from_anyhow(e: anyhow::Error) -> Error {
    Error::Database(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_opens_where_it_was_kept() {
        let short = Piece::Passage { text: "a small, plain-text line".into() };
        assert_eq!(piece_fragment(&short), ":~:text=a%20small%2C%20plain%2Dtext%20line");
        let long = Piece::Passage { text: "one two three four five six seven eight nine ten eleven twelve thirteen".into() };
        assert_eq!(
            piece_fragment(&long),
            ":~:text=one%20two%20three%20four%20five%20six,eight%20nine%20ten%20eleven%20twelve%20thirteen"
        );
        assert_eq!(piece_fragment(&Piece::Moment { start_ms: 120_000, end_ms: 180_500 }), "t=120,181");
    }

    /// Each piece is a row of its own, even two from one page, and keeps
    /// its why, its title and what it holds.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn pieces_of_one_page_stay_apart(pool: PgPool) {
        let req = |piece: Piece, note: &str| SaveBookmarkRequest {
            url: "https://example.com/talk#old".into(),
            note: Some(note.into()),
            tags: None,
            piece: Some(piece),
            title: Some("A talk".into()),
        };
        let a = save_bookmark(&pool, req(Piece::Moment { start_ms: 120_000, end_ms: 180_000 }, "what they say here")).await.unwrap();
        let b = save_bookmark(&pool, req(Piece::Passage { text: "  kept\n words ".into() }, "")).await.unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(a.url, "https://example.com/talk#t=120,180");
        assert_eq!(a.note.as_deref(), Some("what they say here"));
        assert_eq!(a.title.as_deref(), Some("A talk"));
        assert_eq!(b.note, None);
        let piece: serde_json::Value =
            sqlx::query_scalar("SELECT metadata->'piece' FROM data_content_bookmark WHERE id = $1")
                .bind(&b.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(piece, serde_json::json!({ "kind": "passage", "text": "kept words" }));
        let bad = save_bookmark(&pool, req(Piece::Moment { start_ms: 5, end_ms: 5 }, "")).await;
        assert!(matches!(bad, Err(Error::InvalidInput(_))));
    }

    /// The three reads against the real schema, on a migrated database.
    ///
    /// This was `#[ignore]` and hand-run, which is how the 2026-08-17 column
    /// rename left every bookmark read a 500 for a month: `cargo check` is
    /// blind to `query_as` (untyped SQL, decoded by field name at runtime),
    /// and nothing ran this. `#[sqlx::test]` migrates its own database, so
    /// it runs with the rest of the suite. `state` is also decoded from a
    /// CASE expression, and a type-inference mistake there fails the same way.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn bookmark_reads_decode_against_the_schema(pool: PgPool) {
        let prefix = format!("test:list:{}:", Uuid::new_v4());

        // One of each state the room renders, plus a tombstone that must not
        // appear at all.
        let rows = [
            ("enriched", "https://example.com/read", "done", "{}"),
            ("queued", "https://example.com/unread", "pending", "{}"),
            ("held", "/drive/file_x", "pending", "{}"),
            (
                "held-with-source",
                "https://instagram.com/p/x",
                "pending",
                r#"{"asset_id":"file_y"}"#,
            ),
        ];
        for (name, url, status, meta) in rows {
            sqlx::query(
                "INSERT INTO data_content_bookmark
                   (id, url, title, occurred_at, source_stream_id, source_table,
                    source_provider, enrichment_status, metadata, extraction)
                 VALUES ($1, $2, $3, now(), $1, 'test', 'test', $4, $5::jsonb,
                         '{\"medium\":\"article\"}'::jsonb)",
            )
            .bind(format!("{prefix}{name}"))
            .bind(url)
            // The title carries the prefix because `search` matches title/url,
            // not id — this is how the query scopes itself to its own rows.
            .bind(format!("{prefix}{name}"))
            .bind(status)
            .bind(meta)
            .execute(&pool)
            .await
            .unwrap();
        }

        let page = list_bookmarks(
            &pool,
            ListBookmarksQuery {
                offset: 0,
                limit: 200,
                search: Some(prefix.clone()),
                dir: None,
                door: None,
            },
        )
        .await
        .expect("list");

        assert_eq!(page.total, 4, "the tombstone-free rows are listed");
        // Both asset shapes must read as held: the viewer-route url and the
        // source-url-plus-asset_id case.
        for (name, state) in [
            ("enriched", "enriched"),
            ("queued", "queued"),
            ("held", "held"),
            ("held-with-source", "held"),
        ] {
            let d = get_bookmark(&pool, &format!("{prefix}{name}")).await.expect("detail");
            assert_eq!(d.state, state, "{name}");
        }
        assert_eq!(
            page.items.iter().filter(|i| i.medium.is_some()).count(),
            4,
            "medium did not come through the extraction record"
        );

        // A door narrows to the rows that arrived through it: every browser is
        // one door.
        sqlx::query("UPDATE data_content_bookmark SET source_platform = 'safari' WHERE id = $1")
            .bind(format!("{prefix}enriched"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE data_content_bookmark SET source_platform = 'arc' WHERE id = $1")
            .bind(format!("{prefix}queued"))
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE data_content_bookmark SET source_platform = 'x' WHERE starts_with(id, $1) AND source_platform IS NULL")
            .bind(&prefix)
            .execute(&pool)
            .await
            .unwrap();
        let browsers = list_bookmarks(
            &pool,
            ListBookmarksQuery {
                offset: 0,
                limit: 200,
                search: Some(prefix.clone()),
                dir: None,
                door: Some("browser".to_string()),
            },
        )
        .await
        .expect("list browsers");
        assert_eq!(browsers.total, 2, "the browser door did not take Safari and Arc");

        // The detail read decodes the same row, timestamp included.
        let detail = get_bookmark(&pool, &format!("{prefix}enriched"))
            .await
            .expect("detail decodes");
        assert_eq!(detail.url, "https://example.com/read");

        // The save path reads its row back after the upsert; that read failed
        // too, so a save reported an error after it had saved.
        let saved = save_bookmark(
            &pool,
            SaveBookmarkRequest {
                url: "https://example.com/saved-by-hand".into(),
                note: Some("a whisper".into()),
                tags: None,
                piece: None,
                title: None,
            },
        )
        .await
        .expect("save decodes its own row");
        assert_eq!(saved.note.as_deref(), Some("a whisper"));

        sqlx::query("DELETE FROM data_content_bookmark WHERE starts_with(id, $1)")
            .bind(&prefix)
            .execute(&pool)
            .await
            .unwrap();
    }

    /// The room and the sweep must agree about images. `held` used to mean
    /// every asset; once the image pass reads images, a room still calling an
    /// image "held" would tell a person their screenshot is waiting on a pass
    /// that is already reading it. Both sides take the rule from
    /// `bookmark_enrichment::image_asset_sql`; this pins that they do.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_room_calls_an_image_queued_and_a_video_held(pool: PgPool) {
        for (fid, mime) in [("file_room_img", "image/webp"), ("file_room_vid", "video/quicktime")] {
            sqlx::query(
                "INSERT INTO app_drive_files (id, path, filename, mime_type, size_bytes)
                 VALUES ($1, $2, $1, $3, 10)",
            )
            .bind(fid)
            .bind(format!("/test/{fid}"))
            .bind(mime)
            .execute(&pool)
            .await
            .unwrap();
        }
        for (id, url) in [
            ("room:img", "/drive/file_room_img"),
            ("room:vid", "/drive/file_room_vid"),
        ] {
            sqlx::query(
                "INSERT INTO data_content_bookmark
                   (id, url, title, occurred_at, source_stream_id, source_table, source_provider)
                 VALUES ($1, $2, $1, now(), $1, 'test', 'test')",
            )
            .bind(id)
            .bind(url)
            .execute(&pool)
            .await
            .unwrap();
        }

        let page = list_bookmarks(
            &pool,
            ListBookmarksQuery {
                offset: 0,
                limit: 50,
                search: Some("room:".into()),
                dir: None,
                door: None,
            },
        )
        .await
        .expect("list");
        assert_eq!(get_bookmark(&pool, "room:img").await.unwrap().state, "queued", "an image the pass will read is not held");
        assert_eq!(get_bookmark(&pool, "room:vid").await.unwrap().state, "held", "no pass reads video yet");
        assert_eq!(
            page.items.iter().find(|i| i.id == "room:img").unwrap().picture_url.as_deref(),
            Some("/api/drive/files/file_room_img/download?disposition=inline"),
            "an image asset is the picture"
        );
        assert_eq!(
            page.items.iter().find(|i| i.id == "room:vid").unwrap().picture_url,
            None,
            "a video asset is not a picture"
        );

    }

    /// The detail endpoints on a migrated database — same reason as above:
    /// ignored and hand-run, it caught nothing.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn detail_and_note_round_trip(pool: PgPool) {
        let id = format!("test:detail:{}", Uuid::new_v4());

        sqlx::query(
            "INSERT INTO data_content_bookmark
               (id, url, title, occurred_at, source_stream_id, source_table, source_provider,
                enrichment_status, extraction, deleted_at_source)
             VALUES ($1, 'https://example.com/a', 'A', now(), $1, 'test', 'test', 'done',
                     '{\"medium\":\"article\",\"subject\":[\"x\"]}'::jsonb, now())",
        )
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

        // A tombstoned bookmark must still open. A link to it from a citation
        // or a pinned tab should find something, not 404 — the list hides it,
        // the detail does not.
        let got = get_bookmark(&pool, &id).await.expect("tombstoned row opens");
        assert_eq!(got.state, "enriched");
        assert_eq!(got.medium.as_deref(), Some("article"));
        assert!(got.deleted_at_source.is_some());
        assert!(got.extraction.is_some(), "extraction record not returned");

        // Write, then clear. Blank must clear rather than store "".
        let w = update_note(
            &pool,
            &id,
            UpdateNoteRequest {
                note: Some("  for the reno  ".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(w.note.as_deref(), Some("for the reno"), "note not trimmed");

        let cleared = update_note(
            &pool,
            &id,
            UpdateNoteRequest {
                note: Some("   ".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(cleared.note, None, "blank did not clear the note");

        assert!(
            update_note(&pool, "test:detail:nope", UpdateNoteRequest { note: None })
                .await
                .is_err(),
            "writing a note to a missing bookmark should not silently succeed"
        );
        assert!(get_bookmark(&pool, "test:detail:nope").await.is_err());

        sqlx::query("DELETE FROM data_content_bookmark WHERE id = $1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
    }

    /// The room groups by save time and shows only Drive pictures.
    ///
    /// A post's `occurred_at` is when it was written, so grouping by it put a
    /// years-old post saved today under its year. And a remote `thumbnail_url`
    /// is a platform's image link: serving it tells the platform what the
    /// person opened.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn posts_group_by_save_time_and_remote_pictures_are_not_served(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_content_bookmark
               (id, url, description, source_platform, occurred_at, created_at,
                source_stream_id, source_table, source_provider, thumbnail_url, metadata)
             VALUES
               ('t:post', 'https://x.com/nick/status/1', 'tst-saved-at old post', 'x',
                '2019-03-01T12:00:00Z', '2026-11-20T12:00:00Z', 't:post', 'test', 'test',
                'https://images.example.com/a.jpg', '{}'::jsonb),
               ('t:page', 'https://example.com/b', 'tst-saved-at page', 'chrome',
                '2026-11-18T12:00:00Z', '2026-11-22T12:00:00Z', 't:page', 'test', 'test',
                'https://images.example.com/b.jpg', '{\"picture_id\": \"file_kept\"}'::jsonb)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let page = list_bookmarks(
            &pool,
            ListBookmarksQuery {
                offset: 0,
                limit: 10,
                search: Some("tst-saved-at".into()),
                dir: None,
                door: None,
            },
        )
        .await
        .expect("list");
        let ids: Vec<&str> = page.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["t:post", "t:page"], "ordered by save time, not by when the post was written");

        let post = &page.items[0];
        assert_eq!(post.saved_at.to_rfc3339(), "2026-11-20T12:00:00Z", "a post's save time is when the server saw it");
        assert_eq!(post.timestamp.to_rfc3339(), "2019-03-01T12:00:00Z", "the post keeps its own time");
        assert_eq!(post.picture_url, None, "a remote picture link is never served");

        let browser = &page.items[1];
        assert_eq!(browser.saved_at.to_rfc3339(), "2026-11-18T12:00:00Z", "a browser's own date is the save time");
        assert_eq!(
            browser.picture_url.as_deref(),
            Some("/api/drive/files/file_kept/download?disposition=inline"),
            "a kept copy is served"
        );
    }

    /// An X post whose kept picture is its author's profile photo shows none;
    /// a post's own picture still shows.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_x_profile_photo_is_not_served_as_a_post_picture(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_content_bookmark
               (id, url, description, source_platform, occurred_at, created_at,
                source_stream_id, source_table, source_provider, thumbnail_url, metadata)
             VALUES
               ('t:text', 'https://x.com/nick/status/1', 'tst-avatar text post', 'x',
                '2026-11-20T12:00:00Z', '2026-11-20T12:00:00Z', 't:text', 'test', 'test',
                'https://pbs.twimg.com/profile_images/1/nick_400x400.jpg', '{\"picture_id\": \"file_avatar\"}'::jsonb),
               ('t:media', 'https://x.com/nick/status/2', 'tst-avatar photo post', 'x',
                '2026-11-19T12:00:00Z', '2026-11-19T12:00:00Z', 't:media', 'test', 'test',
                'https://pbs.twimg.com/media/abc.jpg', '{\"picture_id\": \"file_media\"}'::jsonb)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let page = list_bookmarks(
            &pool,
            ListBookmarksQuery { offset: 0, limit: 10, search: Some("tst-avatar".into()), dir: None, door: None },
        )
        .await
        .expect("list");
        let picture = |id: &str| page.items.iter().find(|i| i.id == id).unwrap().picture_url.clone();
        assert_eq!(picture("t:text"), None, "the author's photo is not the post's picture");
        assert_eq!(
            picture("t:media").as_deref(),
            Some("/api/drive/files/file_media/download?disposition=inline"),
            "a post's own picture is served"
        );
    }

    /// Two pages from one site that share its generic image and blurb show
    /// no picture and their own enrichment descriptions; a page with its own
    /// image and blurb keeps both.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_picture_or_blurb_two_pages_share_is_not_shown(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_content_bookmark
               (id, url, description, source_platform, occurred_at, created_at,
                source_stream_id, source_table, source_provider, thumbnail_url, metadata, extraction)
             VALUES
               ('s:a', 'https://example.com/tst-shared/a', 'Meet Example, the site.', 'web',
                '2026-11-20T12:00:00Z', '2026-11-20T12:00:00Z', 's:a', 'test', 'test',
                'https://example.com/logo.png', '{\"picture_id\": \"file_logo_a\"}'::jsonb,
                '{\"description\": \"A guide to stucco repair.\"}'::jsonb),
               ('s:b', 'https://example.com/tst-shared/b', 'Meet Example, the site.', 'web',
                '2026-11-19T12:00:00Z', '2026-11-19T12:00:00Z', 's:b', 'test', 'test',
                'https://example.com/logo.png', '{\"picture_id\": \"file_logo_b\"}'::jsonb, NULL),
               ('s:c', 'https://example.com/tst-shared/c', 'A page of its own.', 'web',
                '2026-11-18T12:00:00Z', '2026-11-18T12:00:00Z', 's:c', 'test', 'test',
                'https://example.com/own.jpg', '{\"picture_id\": \"file_own\"}'::jsonb, NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let page = list_bookmarks(
            &pool,
            ListBookmarksQuery { offset: 0, limit: 10, search: Some("tst-shared".into()), dir: None, door: None },
        )
        .await
        .expect("list");
        let item = |id: &str| page.items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(item("s:a").picture_url, None, "a shared image is left out");
        assert_eq!(item("s:b").picture_url, None, "a shared image is left out");
        assert_eq!(item("s:a").description.as_deref(), Some("A guide to stucco repair."));
        assert_eq!(item("s:b").description, None, "a shared blurb with no enrichment shows nothing");
        assert_eq!(
            item("s:c").picture_url.as_deref(),
            Some("/api/drive/files/file_own/download?disposition=inline")
        );
        assert_eq!(item("s:c").description.as_deref(), Some("A page of its own."));
    }

    /// A card's details come back as Drive routes with absent facts left
    /// out, and mentions link only to a Wiki page of exactly that name.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn details_and_mentions(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_content_bookmark
               (id, url, description, source_platform, occurred_at, source_stream_id,
                source_table, source_provider, enrichment_status, extraction, metadata)
             VALUES ('t:det', 'https://x.com/nick/status/9', 'see https://t.co/a', 'x', now(),
                     't:det', 'test', 'test', 'done',
                     '{\"entities\": [\"David Okafor\", \"Nick\", \"Lisbon\", \"david okafor\", \"Porto\"]}'::jsonb,
                     '{\"author_name\": \"Nick\", \"author_picture_url\": \"https://images.example.com/n.jpg\",
                       \"author_picture_id\": \"file_av\", \"links\": [{\"short\": \"https://t.co/a\",
                       \"expanded\": \"https://example.com/e\", \"display\": \"example.com/e\"}],
                       \"link_preview\": {\"url\": \"https://example.com/e\", \"title\": \"An essay\",
                       \"image_url\": \"https://images.example.com/e.jpg\"}}'::jsonb)",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (table, id, name) in [
            ("wiki_people", "p_do", "David Okafor"),
            ("wiki_people", "p_n", "Nick"),
            ("wiki_places", "pl_1", "Porto"),
            ("wiki_orgs", "o_1", "Porto"),
        ] {
            sqlx::query(&format!("INSERT INTO {table} (id, name) VALUES ($1, $2)"))
                .bind(id)
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
        }

        let d = get_bookmark(&pool, "t:det").await.expect("detail");
        assert_eq!(d.details["author_name"], "Nick");
        assert_eq!(d.details["author_picture_url"], "/api/drive/files/file_av/download?disposition=inline");
        assert_eq!(d.details["link_preview"]["title"], "An essay");
        assert!(d.details["link_preview"].get("picture_url").is_none(), "an uncopied picture is left out");
        assert!(d.details.get("site_name").is_none(), "an absent fact is left out");
        assert!(!d.details.to_string().contains("images.example.com"), "no remote address is returned");

        assert_eq!(
            d.mentions,
            vec![
                Mention { name: "David Okafor".into(), route: Some("/person/p_do".into()) },
                Mention { name: "Nick".into(), route: None },
                Mention { name: "Lisbon".into(), route: None },
                Mention { name: "Porto".into(), route: None },
            ],
            "a one-word name does not link to a person, a repeat is dropped, and a name two pages share links to neither"
        );
    }
}
