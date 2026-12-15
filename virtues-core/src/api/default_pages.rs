//! The pages every server makes for its owner once.
//!
//! Each is markdown bundled with the server (`virtues-core/default-pages/`)
//! under a stable key. At startup the server makes the page for any key it
//! has not made before (`ensure`, from the server's preflight) and records
//! the key with the page's id in `app_default_pages`. From then on the page
//! is the owner's like any other: they edit it, trash it or empty it from
//! the trash, and the server never makes it again or writes to it. A key a
//! later release adds is made on that release's first start.
//!
//! `app_pages` records no maker, so the row in `app_default_pages` is what
//! says the server made the page.
//!
//! To add a page, add its file and one entry to [`DEFAULT_PAGES`]. A key
//! never changes once it has shipped: a server that recorded the old key
//! would make the page a second time under the new one.
//!
//! On a new server, the start that makes every page also makes one project,
//! [`GETTING_STARTED_PROJECT`], and makes the pages inside it, so a first-time
//! owner has a project to open with the app's own pages in it. A server that
//! already made any of the pages gets no project: it is not new. The project
//! is the owner's like any other, and nothing records it, so it is never
//! made again.

use crate::api::pages::{create_page_reporting, CreatePageRequest};
use crate::error::{Error, Result};
use serde::Serialize;
use sqlx::PgPool;

/// A page bundled with the server.
#[derive(Debug, Clone, Copy)]
pub struct DefaultPage {
    /// The stable name the server records it under, and the app finds it by.
    pub key: &'static str,
    /// The title the page is made with. The owner can rename it.
    pub title: &'static str,
    /// The bundled file. A leading `<!-- … -->` is a note for whoever edits
    /// the file, and [`DefaultPage::body`] leaves it out of the page.
    source: &'static str,
}

impl DefaultPage {
    /// The page's markdown, without the file's leading comment.
    pub fn body(&self) -> &'static str {
        let text = self.source.trim_start();
        match text.strip_prefix("<!--").and_then(|rest| rest.split_once("-->")) {
            Some((_, after)) => after.trim_start(),
            None => text,
        }
    }
}

/// Every default page, in the order a new server makes them.
pub const DEFAULT_PAGES: &[DefaultPage] = &[
    DefaultPage {
        key: "founders_letter",
        title: "A note from us",
        source: include_str!("../../default-pages/founders_letter.md"),
    },
    DefaultPage {
        key: "about_virtues",
        title: "About Virtues",
        source: include_str!("../../default-pages/about_virtues.md"),
    },
    DefaultPage {
        key: "how_to_use",
        title: "How to use Virtues",
        source: include_str!("../../default-pages/how_to_use.md"),
    },
];

/// The name of the project a new server makes its default pages in.
pub const GETTING_STARTED_PROJECT: &str = "Getting started with Virtues";

/// A default page that still exists, as `GET /api/default-pages` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct DefaultPageRef {
    pub key: String,
    pub page_id: String,
    /// The page's title now, which the owner may have changed.
    pub title: String,
}

/// Make every default page this server has not made before. Returns the
/// keys it made. A page that fails is logged and left for the next start.
pub async fn ensure(pool: &PgPool) -> Result<Vec<&'static str>> {
    ensure_these(pool, DEFAULT_PAGES).await
}

/// [`ensure`] over `pages`: what a release that bundles only these does.
pub async fn ensure_these(pool: &PgPool, pages: &[DefaultPage]) -> Result<Vec<&'static str>> {
    let made_before: Vec<String> = sqlx::query_scalar("SELECT key FROM app_default_pages")
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to read which default pages exist: {e}")))?;

    let missing: Vec<&DefaultPage> = pages.iter().filter(|p| !made_before.iter().any(|k| k == p.key)).collect();
    // A new server: nothing made before. Its pages go in one project.
    let project_id = if made_before.is_empty() && !missing.is_empty() {
        match crate::api::projects::create_project(
            pool,
            crate::api::projects::CreateProjectRequest { name: GETTING_STARTED_PROJECT.into(), icon: None, accent_color: None, main_subject_url: None, goal: None },
        )
        .await
        {
            Ok(project) => Some(project.id),
            // The pages are still made, outside any project.
            Err(e) => {
                tracing::warn!("Failed to make the getting started project: {e}");
                None
            }
        }
    } else {
        None
    };

    let mut made = Vec::new();
    for page in missing {
        match make(pool, page, project_id.as_deref()).await {
            Ok(true) => made.push(page.key),
            Ok(false) => {}
            Err(e) => tracing::warn!(key = page.key, "Failed to make a default page: {e}"),
        }
    }
    Ok(made)
}

/// Make one page and record it. `false` when another start recorded the key
/// first, in which case the copy made here is removed.
async fn make(pool: &PgPool, page: &DefaultPage, project_id: Option<&str>) -> Result<bool> {
    let created = create_page_reporting(
        pool,
        CreatePageRequest {
            title: page.title.into(),
            content: page.body().into(),
            project_id: project_id.map(str::to_string),
            icon: None,
            icon_color: None,
            cover_url: None,
            tags: None,
            format: None,
        },
    )
    .await?;
    if !created.notes.is_empty() {
        tracing::warn!(key = page.key, notes = ?created.notes, "a default page changed on its way into blocks");
    }

    let recorded: std::result::Result<Option<String>, sqlx::Error> = sqlx::query_scalar(
        "INSERT INTO app_default_pages (key, page_id) VALUES ($1, $2) \
         ON CONFLICT (key) DO NOTHING RETURNING key",
    )
    .bind(page.key)
    .bind(&created.page.id)
    .fetch_optional(pool)
    .await;

    match recorded {
        Ok(Some(_)) => Ok(true),
        // Recorded by another start: the page it made is the one.
        Ok(None) => {
            unmake(pool, &created.page.id).await;
            Ok(false)
        }
        // Unrecorded, the page would be made again on the next start.
        Err(e) => {
            unmake(pool, &created.page.id).await;
            Err(Error::Database(format!("Failed to record default page {}: {e}", page.key)))
        }
    }
}

/// Remove a page made here that nobody has seen, so no second copy stays.
async fn unmake(pool: &PgPool, page_id: &str) {
    if let Err(e) = crate::api::trash::purge(pool, crate::api::trash::TrashKind::Page, page_id).await {
        tracing::warn!(page_id, "Failed to remove an unrecorded default page: {e}");
    }
}

/// The default pages that still exist: made, and neither trashed nor purged.
pub async fn list(pool: &PgPool) -> Result<Vec<DefaultPageRef>> {
    sqlx::query_as::<_, DefaultPageRef>(
        "SELECT d.key, d.page_id, p.title \
         FROM app_default_pages d \
         JOIN app_pages p ON p.id = d.page_id AND p.deleted_at IS NULL \
         ORDER BY d.created_at, d.key",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list the default pages: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::pages::{create_page_as, get_page, update_page, PageFormat, UpdatePageRequest};
    use crate::api::trash::{purge_trashed, restore, trash, TrashKind};

    async fn page_count(pool: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM app_pages").fetch_one(pool).await.unwrap()
    }

    async fn page_id(pool: &PgPool, key: &str) -> String {
        sqlx::query_scalar("SELECT page_id FROM app_default_pages WHERE key = $1")
            .bind(key)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    fn keys() -> Vec<&'static str> {
        DEFAULT_PAGES.iter().map(|p| p.key).collect()
    }

    #[test]
    fn keys_are_distinct_and_bodies_carry_no_file_comment() {
        let mut seen = std::collections::HashSet::new();
        for page in DEFAULT_PAGES {
            assert!(seen.insert(page.key), "{} is listed twice", page.key);
            assert!(!page.body().contains("<!--"), "{}'s comment reaches the page", page.key);
            assert!(!page.body().trim().is_empty(), "{} has no text", page.key);
        }
        let about = DEFAULT_PAGES.iter().find(|p| p.key == "about_virtues").unwrap();
        assert!(about.body().starts_with("Virtues is a server"), "{}", about.body());
        let how = DEFAULT_PAGES.iter().find(|p| p.key == "how_to_use").unwrap();
        assert!(how.body().starts_with("This page shows where things are"), "{}", how.body());
    }

    /// Every bundled page converts to blocks with nothing changed on the way.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn every_page_converts_to_blocks_unchanged(pool: PgPool) {
        for page in DEFAULT_PAGES {
            let request = CreatePageRequest {
                title: page.title.into(),
                content: page.body().into(),
                project_id: None,
                icon: None,
                icon_color: None,
                cover_url: None,
                tags: None,
                format: None,
            };
            let created = create_page_as(&pool, request, PageFormat::Tree).await.unwrap();
            assert!(created.notes.is_empty(), "{}: {:?}", page.key, created.notes);
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_new_server_gets_every_page_once(pool: PgPool) {
        assert_eq!(ensure(&pool).await.unwrap(), keys());
        assert_eq!(page_count(&pool).await, DEFAULT_PAGES.len() as i64);

        assert!(ensure(&pool).await.unwrap().is_empty());
        assert_eq!(page_count(&pool).await, DEFAULT_PAGES.len() as i64);

        let letter = get_page(&pool, &page_id(&pool, "founders_letter").await).await.unwrap();
        assert_eq!(letter.title, "A note from us");
        assert!(letter.content.contains("A small correction to technology"), "{}", letter.content);
    }

    async fn getting_started_projects(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar("SELECT id FROM app_projects WHERE name = $1")
            .bind(GETTING_STARTED_PROJECT)
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_new_server_makes_its_pages_in_one_getting_started_project(pool: PgPool) {
        ensure(&pool).await.unwrap();
        let projects = getting_started_projects(&pool).await;
        assert_eq!(projects.len(), 1);
        let detail = crate::api::projects::get_project(&pool, &projects[0]).await.unwrap();
        for key in keys() {
            let id = page_id(&pool, key).await;
            assert!(
                detail.items.iter().any(|i| i.url.ends_with(&id)),
                "{key} is not in the project: {:?}",
                detail.items.iter().map(|i| &i.url).collect::<Vec<_>>()
            );
        }

        // A later start makes no second project.
        ensure(&pool).await.unwrap();
        assert_eq!(getting_started_projects(&pool).await.len(), 1);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_server_that_made_some_pages_gets_no_project(pool: PgPool) {
        ensure_these(&pool, &DEFAULT_PAGES[..1]).await.unwrap();
        assert!(getting_started_projects(&pool).await.len() == 1);
        sqlx::query("DELETE FROM app_projects").execute(&pool).await.unwrap();
        // A page a later release adds is made outside any project.
        ensure(&pool).await.unwrap();
        assert!(getting_started_projects(&pool).await.is_empty());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_trashed_or_purged_page_is_not_made_again(pool: PgPool) {
        ensure(&pool).await.unwrap();
        let letter = page_id(&pool, "founders_letter").await;

        trash(&pool, TrashKind::Page, &letter).await.unwrap();
        assert!(ensure(&pool).await.unwrap().is_empty());

        purge_trashed(&pool, TrashKind::Page, &letter).await.unwrap();
        assert!(ensure(&pool).await.unwrap().is_empty());
        assert_eq!(page_count(&pool).await, DEFAULT_PAGES.len() as i64 - 1);
        assert_eq!(page_id(&pool, "founders_letter").await, letter);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_edited_page_is_left_as_it_is(pool: PgPool) {
        ensure(&pool).await.unwrap();
        let about = page_id(&pool, "about_virtues").await;
        let edit = UpdatePageRequest {
            title: Some("Nick's notes".into()),
            content: None,
            icon: None,
            icon_color: None,
            cover_url: None,
            tags: None,
        };
        let edited = update_page(&pool, &about, edit).await.unwrap();

        assert!(ensure(&pool).await.unwrap().is_empty());
        let after = get_page(&pool, &about).await.unwrap();
        assert_eq!(after.title, "Nick's notes");
        assert_eq!(after.content, edited.content);
        assert_eq!(after.updated_at, edited.updated_at);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_key_added_later_is_made_once_on_a_server_that_has_the_rest(pool: PgPool) {
        assert_eq!(ensure_these(&pool, &DEFAULT_PAGES[..1]).await.unwrap(), ["founders_letter"]);
        let letter = page_id(&pool, "founders_letter").await;

        assert_eq!(ensure(&pool).await.unwrap(), ["about_virtues", "how_to_use"]);
        assert!(ensure(&pool).await.unwrap().is_empty());
        assert_eq!(page_id(&pool, "founders_letter").await, letter);
        assert_eq!(page_count(&pool).await, DEFAULT_PAGES.len() as i64);
    }

    /// A page that cannot be made is logged and skipped: the rest are made,
    /// nothing is recorded for it, and a later start makes it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_that_fails_is_made_on_a_later_start(pool: PgPool) {
        let broken = DefaultPage { key: "notes_for_nick", title: "  ", source: "Invented text.\n" };
        let fixed = DefaultPage { title: "Notes for Nick", ..broken };

        assert_eq!(ensure_these(&pool, &[broken, DEFAULT_PAGES[0]]).await.unwrap(), ["founders_letter"]);
        assert_eq!(page_count(&pool).await, 1);
        let recorded: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_default_pages WHERE key = $1")
            .bind(broken.key)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(recorded, 0);

        assert_eq!(ensure_these(&pool, &[fixed, DEFAULT_PAGES[0]]).await.unwrap(), ["notes_for_nick"]);
        assert_eq!(page_count(&pool).await, 2);
    }

    /// When another start recorded the key first, the copy made here is
    /// removed, so the owner never sees two.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_key_recorded_by_another_start_leaves_no_second_copy(pool: PgPool) {
        sqlx::query("INSERT INTO app_default_pages (key, page_id) VALUES ('founders_letter', 'page_made_elsewhere')")
            .execute(&pool)
            .await
            .unwrap();

        assert!(!make(&pool, &DEFAULT_PAGES[0], None).await.unwrap());
        assert_eq!(page_count(&pool).await, 0);
        assert_eq!(page_id(&pool, "founders_letter").await, "page_made_elsewhere");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_list_leaves_out_a_trashed_or_purged_page(pool: PgPool) {
        ensure(&pool).await.unwrap();
        let letter = page_id(&pool, "founders_letter").await;
        let about = page_id(&pool, "about_virtues").await;
        let how = page_id(&pool, "how_to_use").await;
        let listed = |key: &str, id: &str, title: &str| DefaultPageRef {
            key: key.into(),
            page_id: id.into(),
            title: title.into(),
        };

        let how_listed = listed("how_to_use", &how, "How to use Virtues");
        assert_eq!(
            list(&pool).await.unwrap(),
            [
                listed("founders_letter", &letter, "A note from us"),
                listed("about_virtues", &about, "About Virtues"),
                how_listed.clone(),
            ]
        );

        trash(&pool, TrashKind::Page, &letter).await.unwrap();
        assert_eq!(list(&pool).await.unwrap(), [listed("about_virtues", &about, "About Virtues"), how_listed.clone()]);

        restore(&pool, TrashKind::Page, &letter).await.unwrap();
        assert_eq!(list(&pool).await.unwrap().len(), 3);

        trash(&pool, TrashKind::Page, &about).await.unwrap();
        purge_trashed(&pool, TrashKind::Page, &about).await.unwrap();
        assert_eq!(list(&pool).await.unwrap(), [listed("founders_letter", &letter, "A note from us"), how_listed]);
    }

}
