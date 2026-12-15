//! Server-side resolution of ref URLs to human names.
//!
//! A ref URL (`/person/per_123`, `/drive/dr_abc`, `/page/pg_9`) is the one
//! identifier every collection in the system shares — project members, pins,
//! citations. Until now only the browser could turn one into a name, in
//! [`refSummary.ts`] and `ProjectDetailView`, one fetch per ref.
//!
//! The server needs the same thing for a different reason: text the model
//! reads. A bare `/drive/dr_abc` in a prompt is unreadable — the model cannot
//! tell a screenshot from a spreadsheet without spending a tool call to find
//! out, and it will spend several. So resolution here is BATCHED (one query
//! per type, not per ref) and returns the two facts a URL hides: what the
//! thing is called, and whether its text is actually readable.
//!
//! Unresolvable refs are simply absent from the returned map. A ref can point
//! at a deleted row, and a missing name is a cosmetic loss — never an error
//! worth failing a chat turn over.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::collections::HashMap;

/// A ref URL resolved to what a reader needs to recognize it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedRef {
    /// The URL this resolves, echoed back so callers can key on it.
    pub url: String,
    /// `person` | `place` | `org` | `thing` | `page` | `drive` | `day` | `year` | `web`
    pub kind: String,
    /// Display name. Never empty — falls back to the id, then the URL. A
    /// link is called by the page's own title once it has been saved and
    /// fetched as a bookmark, and by its host and path until then.
    pub title: String,
    /// Drive files only: the stored mime type, when known.
    pub mime: Option<String>,
    /// Drive files only: whether extracted text exists for retrieval.
    /// `indexed` | `pending` | `none`. See [`text_state`].
    pub text: Option<String>,
    /// Drive files only: `app_drive_files.extraction_status` as stored. The
    /// prompt reads `text`; a screen that offers "retry" needs to tell a
    /// failure from a file with no text layer, which `text` folds together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// Map `app_drive_files.extraction_status` onto what a reader can act on.
///
/// The status column has six values that answer an operational question (did
/// the extraction job finish?). A reader is asking a different one: is there
/// text here to search? `failed`, `skipped` and `no_text` are distinct
/// histories with one identical consequence — nothing to retrieve — and
/// collapsing them keeps the model from theorizing about a distinction that
/// does not change what it should do next.
fn text_state(extraction_status: &str) -> &'static str {
    match extraction_status {
        "done" => "indexed",
        "pending" | "extracting" => "pending",
        _ => "none",
    }
}

/// Split `/type/id` into its parts. Returns None for anything that isn't a
/// two-segment app ref (external URLs are handled separately).
///
/// This is THE parser for the ref-URL grammar — project scope resolution
/// (`search/query.rs`) and the prompt's member resolver both consume it.
/// When it was three hand-rolled copies, they disagreed about which kinds
/// even existed.
pub(crate) fn split_ref(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix('/')?;
    let (kind, id) = rest.split_once('/')?;
    // Viewer params and fragments (`?page=3`, `#hl`) ride on stored routes —
    // the file viewer writes them into project members and citations — but
    // they are never part of an id. Stripping here, at the grammar, is what
    // keeps every consumer agreeing; when only the project-scope resolver
    // stripped them, the prompt resolver showed those members as bare URLs
    // and read_asset refused files that exist.
    let id = id.split(['?', '#']).next().unwrap_or(id);
    if kind.is_empty() || id.is_empty() {
        return None;
    }
    Some((kind, id))
}

/// Resolve many ref URLs at once.
///
/// One query per distinct type present, regardless of how many refs there are
/// — a 100-member project costs at most a handful of round trips, where the
/// browser's per-ref approach would cost 100.
pub async fn resolve_refs(pool: &PgPool, urls: &[String]) -> HashMap<String, ResolvedRef> {
    let mut out: HashMap<String, ResolvedRef> = HashMap::new();

    // Bucket by type so each type is one query. `ids_by_kind[kind]` holds the
    // ids; `urls_by_id` maps back, because two URLs can share an id.
    let mut ids_by_kind: HashMap<&str, Vec<String>> = HashMap::new();
    let mut url_of: HashMap<(&str, String), Vec<&String>> = HashMap::new();

    for url in urls {
        if url.starts_with("http://") || url.starts_with("https://") {
            out.insert(
                url.clone(),
                ResolvedRef {
                    url: url.clone(),
                    kind: "web".to_string(),
                    title: web_title(url),
                    mime: None,
                    text: None,
                    status: None,
                },
            );
            continue;
        }

        let Some((kind, id)) = split_ref(url) else {
            continue;
        };

        // A day or year IS its id — `/day/2026-08-01` needs no lookup, and
        // hitting the database to learn that a date is called its own date
        // would be silly. Which kinds those are is `id_is_title` on the
        // registry.
        if crate::api::subjects::by_id(id).is_some_and(|s| s.id_is_title) {
            out.insert(
                url.clone(),
                ResolvedRef {
                    url: url.clone(),
                    kind: kind.to_string(),
                    title: id.to_string(),
                    mime: None,
                    text: None,
                    status: None,
                },
            );
            continue;
        }

        ids_by_kind.entry(kind).or_default().push(id.to_string());
        url_of.entry((kind, id.to_string())).or_default().push(url);
    }

    // The per-kind queries are independent — run them concurrently rather
    // than paying each round trip in sequence (this sits ahead of the LLM
    // stream on every project-chat turn).
    let lookups = ids_by_kind
        .into_iter()
        .map(|(kind, ids)| async move { (kind, fetch_names(pool, kind, &ids).await) });
    for (kind, rows) in futures::future::join_all(lookups).await {
        for (id, title, mime, status) in rows {
            let Some(urls_for_id) = url_of.get(&(kind, id.clone())) else {
                continue;
            };
            for url in urls_for_id {
                out.insert(
                    (*url).clone(),
                    ResolvedRef {
                        url: (*url).clone(),
                        kind: kind.to_string(),
                        title: title.clone(),
                        mime: mime.clone(),
                        text: status.as_deref().map(|s| text_state(s).to_string()),
                        status: status.clone(),
                    },
                );
            }
        }
    }

    // A link saved as a bookmark has the page's own title once the page has
    // been fetched. Two links from one site read the same without it.
    let links: Vec<String> = out.values().filter(|r| r.kind == "web").map(|r| r.url.clone()).collect();
    if !links.is_empty() {
        let saved = sqlx::query_as::<_, (String, String)>(
            "SELECT url, btrim(title) FROM data_content_bookmark
              WHERE url = ANY($1) AND btrim(title) <> '' AND deleted_at_source IS NULL",
        )
        .bind(&links)
        .fetch_all(pool)
        .await;
        match saved {
            Ok(rows) => {
                for (url, title) in rows {
                    if let Some(r) = out.get_mut(&url) {
                        r.title = title;
                    }
                }
            }
            // A missing name is a cosmetic loss (see the module note): the
            // links keep their host and path.
            Err(e) => tracing::warn!("[refs] saved link titles failed: {}", e),
        }
    }

    out
}

/// The longest a link's host and path run before they are cut.
const WEB_TITLE_CHARS: usize = 80;

/// What an external link is called before its page title is known: its host
/// and path, so two links from one site read apart. `www.` is stripped, since
/// it is noise in a list. The query and fragment are left out: they are where
/// tokens and tracking ids sit. Parsed with the `url` crate rather than by
/// hand: the hand-rolled split kept userinfo (`https://user@host/…` titled as
/// `user@host`, leaking credentials-shaped text into the prompt) and ports.
/// Unparseable input falls back to itself.
fn web_title(url_str: &str) -> String {
    let Some(parsed) = url::Url::parse(url_str).ok().filter(|u| u.host_str().is_some()) else {
        return url_str.to_string();
    };
    // absent-ok: the filter above keeps only a url with a host.
    let host = parsed.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let title = format!("{host}{}", parsed.path().trim_end_matches('/'));
    if title.chars().count() <= WEB_TITLE_CHARS {
        return title;
    }
    format!("{}…", title.chars().take(WEB_TITLE_CHARS).collect::<String>())
}

/// One batched lookup for a single ref type.
///
/// Returns `(id, title, mime, extraction_status)`. Only drive files populate
/// the last two. A database error resolves to no rows rather than propagating:
/// see the module note on why a missing name must not fail the caller.
/// A record with no title column, named by what it is and when it started,
/// for the record types a person meets as a link: a task made from something
/// you said cites the recording as "What you said Monday morning". Other
/// untitled records stay unnamed, and the page writes its own fallback.
async fn untitled_name(pool: &PgPool, table: &str, at: Option<DateTime<Utc>>) -> Option<String> {
    let what = match table {
        "data_communication_transcription" => "What you said",
        _ => return None,
    };
    match crate::api::conversations::label_at(pool, at?).await {
        Ok(when) => Some(format!("{what} {when}")),
        Err(e) => {
            tracing::warn!("[refs] could not find the day's zone for a record: {}", e);
            None
        }
    }
}

async fn fetch_names(
    pool: &PgPool,
    kind: &str,
    ids: &[String],
) -> Vec<(String, String, Option<String>, Option<String>)> {
    // A record's id is `<record_type>/<id>`, and each record type is its own
    // table with its own title column (`api::record_refs`).
    if kind == "record" {
        let keyed: Vec<((String, String), &String)> = ids
            .iter()
            .filter_map(|id| crate::api::record_refs::record_table(id).map(|key| (key, id)))
            .collect();
        let keys: Vec<(String, String)> = keyed.iter().map(|(key, _)| key.clone()).collect();
        return match crate::api::record_refs::record_facts(pool, &keys).await {
            Ok(facts) => {
                let mut named = Vec::with_capacity(keyed.len());
                for (key, id) in keyed {
                    let Some(f) = facts.get(&key) else { continue };
                    let title = match f.title.clone().filter(|t| !t.trim().is_empty()) {
                        Some(t) => t,
                        None => match untitled_name(pool, &key.0, f.at).await {
                            Some(n) => n,
                            None => continue,
                        },
                    };
                    named.push((id.clone(), title, None, None));
                }
                named
            }
            Err(e) => {
                tracing::warn!("[refs] record lookup failed: {}", e);
                Vec::new()
            }
        };
    }

    // A run of browsing is named "Browsing, Tuesday evening" until you name it.
    if kind == "browsing" {
        return match crate::api::browsing::labels(pool, ids).await {
            Ok(labels) => labels.into_iter().map(|(id, label)| (id, label, None, None)).collect(),
            Err(e) => {
                tracing::warn!("[refs] browsing lookup failed: {}", e);
                Vec::new()
            }
        };
    }

    // A conversation with no title yet is named by its day and part of day,
    // in that day's zone (`api::conversations::labels`).
    if kind == "conversation" {
        return match crate::api::conversations::labels(pool, ids).await {
            Ok(labels) => labels.into_iter().map(|(id, label)| (id, label, None, None)).collect(),
            Err(e) => {
                tracing::warn!("[refs] conversation lookup failed: {}", e);
                Vec::new()
            }
        };
    }

    // Drive files carry two extra columns, so they get their own query rather
    // than a lowest-common-denominator shape shared with the entity tables.
    if kind == "drive" {
        let rows = sqlx::query_as::<_, (String, String, Option<String>, String, bool)>(
            r#"SELECT id, filename, mime_type, extraction_status, is_folder
               FROM app_drive_files
               WHERE id = ANY($1) AND deleted_at IS NULL"#,
        )
        .bind(ids)
        .fetch_all(pool)
        .await;

        return match rows {
            Ok(rows) => rows
                .into_iter()
                .map(|(id, filename, mime, status, is_folder)| {
                    // A folder carries no mime and lands on extraction_status
                    // 'skipped' like an unreadable file does — reporting one as
                    // `text="none"` would invite the model to announce that a
                    // folder's contents could not be extracted. It has none.
                    if is_folder {
                        (id, filename, None, None)
                    } else {
                        (id, filename, mime, Some(status))
                    }
                })
                .collect(),
            Err(e) => {
                tracing::warn!("[refs] drive lookup failed: {}", e);
                Vec::new()
            }
        };
    }

    // `COALESCE(NULLIF(...))` rather than a plain column: an entity row can
    // carry an empty-string name, and an empty title in a list is worse than
    // the id — it looks like a rendering bug.
    let sql = match kind {
        "person" => {
            "SELECT id, COALESCE(NULLIF(name, ''), id) \
             FROM wiki_people WHERE id = ANY($1)"
        }
        "place" => "SELECT id, COALESCE(NULLIF(name, ''), id) FROM wiki_places WHERE id = ANY($1)",
        "org" => {
            "SELECT id, COALESCE(NULLIF(name, ''), id) FROM wiki_orgs WHERE id = ANY($1)"
        }
        "object" => "SELECT id, COALESCE(NULLIF(title, ''), id) FROM wiki_objects WHERE id = ANY($1)",
        "page" => {
            "SELECT id, COALESCE(NULLIF(title, ''), 'Untitled page') \
             FROM app_pages WHERE id = ANY($1)"
        }
        // Chats and projects are ordinary members — a project routinely
        // collects the conversations that happened inside it, and pins point
        // at sibling projects. Both were reaching the prompt as bare ids.
        "chat" => {
            "SELECT id, COALESCE(NULLIF(title, ''), 'Untitled chat') \
             FROM app_chats WHERE id = ANY($1)"
        }
        "project" => {
            "SELECT id, COALESCE(NULLIF(name, ''), 'Untitled project') \
             FROM app_projects WHERE id = ANY($1)"
        }
        _ => return Vec::new(),
    };

    match sqlx::query_as::<_, (String, String)>(sql)
        .bind(ids)
        .fetch_all(pool)
        .await
    {
        Ok(rows) => rows
            .into_iter()
            .map(|(id, title)| (id, title, None, None))
            .collect(),
        Err(e) => {
            tracing::warn!("[refs] {} lookup failed: {}", kind, e);
            Vec::new()
        }
    }
}

/// What a pointer's thing is called and wears right now, and whether it is
/// still there. The one resolver behind pins and the client's identity
/// lookups (`POST /api/refs/resolve`): a pointer holds a URL, never a name.
#[derive(Debug, Clone, Serialize)]
pub struct RefIdentity {
    pub url: String,
    pub kind: String,
    pub title: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// `live`; `trashed` (a chat, page or project in Recently deleted);
    /// `gone` (no record by that id); or `unknown` (an app screen, or a kind
    /// with no table to ask).
    pub state: &'static str,
}

/// The kinds whose name, icon and color live on their own app table, and
/// that can be trashed.
const OWNED: [&str; 3] = ["chat", "page", "project"];
/// Kinds `fetch_names` can look up, so a miss means the record is gone.
const LOOKED_UP: [&str; 5] = ["person", "place", "org", "object", "drive"];

/// Resolve many URLs to identities. Chats, pages and projects are read here,
/// with icon, color and trash state, and a database error is returned; every
/// other kind goes through [`resolve_refs`], whose misses are cosmetic.
pub async fn resolve_identities(
    pool: &PgPool,
    urls: &[String],
) -> crate::error::Result<HashMap<String, RefIdentity>> {
    let mut ids_by_kind: HashMap<&str, Vec<String>> = HashMap::new();
    let mut others: Vec<String> = Vec::new();
    for url in urls {
        match split_ref(url) {
            Some((kind, id)) if OWNED.contains(&kind) => {
                let kind = OWNED.iter().find(|k| **k == kind).copied().unwrap_or("page");
                ids_by_kind.entry(kind).or_default().push(id.to_string());
            }
            _ => others.push(url.clone()),
        }
    }

    let mut owned: HashMap<(&str, String), (String, Option<String>, Option<String>, bool)> = HashMap::new();
    for (kind, ids) in &ids_by_kind {
        let sql = match *kind {
            "chat" => {
                "SELECT id, COALESCE(NULLIF(title, ''), 'New chat'), icon, icon_color, deleted_at IS NOT NULL \
                 FROM app_chats WHERE id = ANY($1)"
            }
            "page" => {
                "SELECT id, COALESCE(NULLIF(title, ''), 'Untitled page'), icon, icon_color, deleted_at IS NOT NULL \
                 FROM app_pages WHERE id = ANY($1)"
            }
            _ => {
                "SELECT id, COALESCE(NULLIF(name, ''), 'Untitled project'), icon, accent_color, deleted_at IS NOT NULL \
                 FROM app_projects WHERE id = ANY($1)"
            }
        };
        let rows = sqlx::query_as::<_, (String, String, Option<String>, Option<String>, bool)>(sql)
            .bind(ids)
            .fetch_all(pool)
            .await?;
        for (id, title, icon, color, trashed) in rows {
            owned.insert((kind, id), (title, icon, color, trashed));
        }
    }
    let names = resolve_refs(pool, &others).await;

    let mut out = HashMap::with_capacity(urls.len());
    for url in urls {
        let parsed = split_ref(url);
        let identity = match parsed {
            Some((kind, id)) if OWNED.contains(&kind) => {
                let key_kind = OWNED.iter().find(|k| **k == kind).copied().unwrap_or("page");
                match owned.get(&(key_kind, id.to_string())) {
                    Some((title, icon, color, trashed)) => RefIdentity {
                        url: url.clone(),
                        kind: kind.to_string(),
                        title: title.clone(),
                        icon: icon.clone(),
                        color: color.clone(),
                        state: if *trashed { "trashed" } else { "live" },
                    },
                    None => RefIdentity {
                        url: url.clone(),
                        kind: kind.to_string(),
                        title: url.clone(),
                        icon: None,
                        color: None,
                        state: "gone",
                    },
                }
            }
            _ => match names.get(url) {
                Some(r) => RefIdentity {
                    url: url.clone(),
                    kind: r.kind.clone(),
                    title: r.title.clone(),
                    icon: None,
                    color: None,
                    state: "live",
                },
                None => {
                    let kind = parsed.map(|(k, _)| k.to_string()).unwrap_or_else(|| "route".to_string());
                    let state = if LOOKED_UP.contains(&kind.as_str()) { "gone" } else { "unknown" };
                    RefIdentity { url: url.clone(), kind, title: url.clone(), icon: None, color: None, state }
                }
            },
        };
        out.insert(url.clone(), identity);
    }
    Ok(out)
}

/// Best-effort name for a single ref. Falls back to the URL itself.
pub async fn resolve_one(pool: &PgPool, url: &str) -> ResolvedRef {
    let urls = vec![url.to_string()];
    resolve_refs(pool, &urls)
        .await
        .remove(url)
        .unwrap_or_else(|| ResolvedRef {
            url: url.to_string(),
            kind: split_ref(url)
                .map(|(k, _)| k.to_string())
                .unwrap_or_else(|| "unknown".to_string()),
            title: url.to_string(),
            mime: None,
            text: None,
            status: None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live, trashed and gone for the owned kinds; a wiki name; an app screen
    /// as unknown.
    /// A recording has no title, so a task made from it cites it by when it
    /// was said. Its route is never its name.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_recording_is_named_by_when_it_was_said(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_n1', 'Virtues, remind me to water the ferns.', '2026-12-07T15:14:00Z', 'rec_1', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let url = "/record/communication_transcription/tr_n1".to_string();
        let refs = resolve_refs(&pool, std::slice::from_ref(&url)).await;
        let title = &refs[&url].title;
        assert!(title.starts_with("What you said Monday "), "{title}");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn identities_say_what_is_there(pool: PgPool) {
        sqlx::query("INSERT INTO app_pages (id, title) VALUES ('page_l', 'Live'), ('page_t', 'Binned')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE app_pages SET deleted_at = now() WHERE id = 'page_t'").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_i1', 'Nick')").execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO wiki_objects (id, title) VALUES ('thing_i1', 'The garden')").execute(&pool).await.unwrap();
        let urls: Vec<String> = [
            "/page/page_l",
            "/page/page_t",
            "/page/page_gone",
            "/person/person_i1",
            "/object/thing_i1",
            "/object/object_gone",
            "/settings/display",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let got = resolve_identities(&pool, &urls).await.unwrap();
        let state = |u: &str| (got[u].state, got[u].title.clone());
        assert_eq!(state("/page/page_l"), ("live", "Live".into()));
        assert_eq!(state("/page/page_t").0, "trashed");
        assert_eq!(state("/page/page_gone").0, "gone");
        assert_eq!(state("/person/person_i1"), ("live", "Nick".into()));
        assert_eq!(state("/object/thing_i1"), ("live", "The garden".into()));
        assert_eq!(state("/object/object_gone").0, "gone");
        assert_eq!(state("/settings/display").0, "unknown");
    }

    #[test]
    fn project_url_parses_without_its_viewer_params() {
        assert_eq!(split_ref("/project/nb_abc"), Some(("project", "nb_abc")));
        assert_eq!(split_ref("/project/nb_abc?page=2"), Some(("project", "nb_abc")));
    }

    #[test]
    fn splits_app_refs() {
        assert_eq!(split_ref("/person/per_1"), Some(("person", "per_1")));
        assert_eq!(split_ref("/drive/dr_abc"), Some(("drive", "dr_abc")));
        // Ids containing slashes stay whole — the first segment is the type.
        assert_eq!(split_ref("/page/a/b"), Some(("page", "a/b")));
        // Viewer params and fragments are route decoration, never id.
        assert_eq!(split_ref("/drive/file_abc?page=3"), Some(("drive", "file_abc")));
        assert_eq!(split_ref("/drive/file_abc#hl_9"), Some(("drive", "file_abc")));
        assert_eq!(split_ref("/drive/?page=3"), None);
        assert_eq!(split_ref("/person"), None);
        assert_eq!(split_ref("/person/"), None);
        assert_eq!(split_ref("person/per_1"), None);
    }

    #[test]
    fn text_state_collapses_every_dead_end_to_none() {
        assert_eq!(text_state("done"), "indexed");
        assert_eq!(text_state("pending"), "pending");
        assert_eq!(text_state("extracting"), "pending");
        // The three distinct histories a reader cannot act on differently.
        assert_eq!(text_state("skipped"), "none");
        assert_eq!(text_state("no_text"), "none");
        assert_eq!(text_state("failed"), "none");
    }

    #[test]
    fn web_titles_are_the_host_and_path() {
        assert_eq!(web_title("https://www.example.com/a/b?c=1#top"), "example.com/a/b");
        assert_eq!(web_title("http://example.com"), "example.com");
        assert_eq!(web_title("http://example.com/"), "example.com");
        // Userinfo and ports are not part of a title — the hand parser this
        // replaced surfaced `user@example.com`.
        assert_eq!(web_title("https://user:pw@example.com/x"), "example.com/x");
        assert_eq!(web_title("https://example.com:8443/x"), "example.com/x");
        assert_eq!(web_title("not a url"), "not a url");
        let long = format!("https://example.com/{}", "a".repeat(200));
        assert_eq!(web_title(&long).chars().count(), WEB_TITLE_CHARS + 1, "cut, with an ellipsis");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_saved_link_is_called_by_its_page_title(pool: PgPool) {
        let bookmark = |id: &'static str, url: &'static str, title: &'static str| {
            sqlx::query(
                "INSERT INTO data_content_bookmark
                   (id, url, title, occurred_at, source_stream_id, source_table, source_provider)
                 VALUES ($1, $2, $3, now(), $1, 'test', 'test')",
            )
            .bind(id)
            .bind(url)
            .bind(title)
        };
        bookmark("b1", "https://example.com/tides", "How tides work").execute(&pool).await.unwrap();
        bookmark("b2", "https://example.com/moon", "  ").execute(&pool).await.unwrap();

        let urls: Vec<String> =
            ["https://example.com/tides", "https://example.com/moon", "https://example.com/unsaved"].map(String::from).into();
        let got = resolve_refs(&pool, &urls).await;
        assert_eq!(got["https://example.com/tides"].title, "How tides work");
        assert_eq!(got["https://example.com/moon"].title, "example.com/moon", "a blank title is no title");
        assert_eq!(got["https://example.com/unsaved"].title, "example.com/unsaved");
        assert!(got.values().all(|r| r.kind == "web"));
    }
}

/// Live-database checks. Ignored by default — they need a real box database,
/// which CI does not have. Run against a dev checkout with:
///   cargo test -p virtues --lib api::refs::live -- --ignored --nocapture
#[cfg(test)]
mod live {
    use super::*;

    async fn pool() -> PgPool {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://virtues:virtues@localhost:5432/virtues".to_string());
        PgPool::connect(&url).await.expect("dev database")
    }

    #[tokio::test]
    #[ignore]
    async fn resolves_every_kind_a_real_project_actually_contains() {
        let pool = pool().await;

        let urls: Vec<String> = sqlx::query_scalar("SELECT DISTINCT url FROM app_project_items")
            .fetch_all(&pool)
            .await
            .expect("project items");
        assert!(!urls.is_empty(), "no project members to resolve");

        let resolved = resolve_refs(&pool, &urls).await;

        // Every kind that appears in real data must resolve to something a
        // reader can use. The point of this test is that the KINDS are
        // discovered from the data rather than from my imagination — /chat and
        // /project members were both missed on the first pass.
        let mut unresolved: Vec<&String> = Vec::new();
        for url in &urls {
            // A single-segment route like /home names no record; nothing to look up.
            if split_ref(url).is_none() {
                continue;
            }
            match resolved.get(url) {
                Some(r) => assert!(!r.title.trim().is_empty(), "empty title for {url}"),
                None => unresolved.push(url),
            }
        }

        // A ref can point at a deleted row, so absence is legal — but it must
        // be rare. A whole unhandled kind shows up as a cluster.
        let mut by_kind: std::collections::HashMap<&str, usize> = Default::default();
        for url in &unresolved {
            *by_kind.entry(split_ref(url).unwrap().0).or_default() += 1;
        }
        for (kind, missing) in &by_kind {
            let total = urls
                .iter()
                .filter(|u| split_ref(u).map(|(k, _)| k) == Some(kind))
                .count();
            assert!(
                *missing < total,
                "kind `{kind}` never resolves ({missing}/{total}) — it is unhandled, not deleted"
            );
        }
        println!("resolved {}/{} refs", resolved.len(), urls.len());
    }

    #[tokio::test]
    #[ignore]
    async fn folders_do_not_masquerade_as_unreadable_files() {
        let pool = pool().await;
        let folder: Option<String> =
            sqlx::query_scalar("SELECT id FROM app_drive_files WHERE is_folder = TRUE LIMIT 1")
                .fetch_optional(&pool)
                .await
                .expect("query");
        let Some(id) = folder else {
            println!("no folders in this database; nothing to check");
            return;
        };

        let url = format!("/drive/{id}");
        let r = resolve_one(&pool, &url).await;
        assert!(
            r.text.is_none(),
            "folder {id} reported text={:?} — it has no text to extract",
            r.text
        );
    }
}
