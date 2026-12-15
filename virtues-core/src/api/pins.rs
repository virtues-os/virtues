//! Sidebar pins API.
//!
//! A pin is a single URL pointer you chose to keep in the sidebar's
//! "Pinned" section: a chat, page, project, day, person or external URL.
//! Distinct from project membership (`app_project_items`): a pin is global to
//! your sidebar, not scoped to a project.
//!
//! Same URL convention as the rest of the app: `/person/per_xxx`,
//! `/page/page_xxx`, `/person/p_xxx`, or `https://...` for externals.
//!
//! A pin holds a URL, not a name. What the sidebar shows is resolved from the
//! thing each time pins are listed ([`PinView`]): a chat, page or project
//! shows its own title, icon and color, and a pin to one in the trash is not
//! listed at all. The row's `label`, `icon` and `color` are the pin's own
//! only where the pin is the thing: an external URL or an app screen. A
//! chat, page or project shows only its own icon, so its pin, its tab and
//! its heading draw one icon. An icon a pin stored before icons moved onto
//! the thing is not shown.

use crate::error::{Error, Result};
use crate::ids::{generate_id, PIN_PREFIX};
use crate::types::Timestamp;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Pin {
    pub id: String,
    pub url: String,
    pub label: Option<String>,
    pub icon: Option<String>,
    pub sort_order: i32,
    pub pinned_at: Timestamp,
    /// A `--cat-*` token key ('orange', 'emerald'…) or a custom hex, which
    /// the client keeps verbatim and fits to the theme (pin-colors.ts).
    pub color: Option<String>,
}

/// A pin as the sidebar draws it: the pointer, plus what it points at now.
#[derive(Debug, Clone, Serialize)]
pub struct PinView {
    pub id: String,
    pub url: String,
    /// `chat`, `page`, `project`, a wiki kind, `web` for an external URL, or
    /// `route` for an app screen with no record behind it.
    pub kind: String,
    /// The thing's name now. For an external URL, the pin's label or host.
    pub title: String,
    /// A chat, page or project's own icon. Anything else: its record's
    /// icon, else the pin's own.
    pub icon: Option<String>,
    /// The same rule as `icon`, for the color key.
    pub color: Option<String>,
    /// The pin's stored label, which names only an external URL.
    pub label: Option<String>,
    pub sort_order: i32,
    pub pinned_at: Timestamp,
}

/// Resolve pins against what they point at (`refs::resolve_identities`). A
/// pin whose chat, page or project is trashed or gone is dropped: the sidebar
/// never shows a thing in the trash, and restoring it brings the pin back
/// untouched.
pub async fn resolve_pins(db: &PgPool, pins: Vec<Pin>) -> Result<Vec<PinView>> {
    let urls: Vec<String> = pins.iter().map(|p| p.url.clone()).collect();
    let identities = crate::api::refs::resolve_identities(db, &urls).await?;

    let mut out = Vec::with_capacity(pins.len());
    for pin in pins {
        let Some(found) = identities.get(&pin.url) else { continue };
        let owned = matches!(found.kind.as_str(), "chat" | "page" | "project");
        if owned && found.state != "live" {
            continue;
        }
        let label = pin.label.as_deref().map(str::trim).filter(|l| !l.is_empty());
        // An external URL is named by the person (the pin IS the thing); a
        // record by its own name; an app screen by the label it was pinned
        // under, having no record to ask.
        let title = match (found.kind.as_str(), found.state, label) {
            _ if owned => found.title.clone(),
            ("web", _, Some(l)) => l.to_string(),
            (_, "live", _) => found.title.clone(),
            (_, _, Some(l)) => l.to_string(),
            _ => pin.url.clone(),
        };
        out.push(PinView {
            id: pin.id,
            url: pin.url,
            // Nothing to look up (an app screen): the pin is the thing.
            kind: if found.state == "unknown" { "route".into() } else { found.kind.clone() },
            title,
            icon: if owned { found.icon.clone() } else { found.icon.clone().or_else(|| pin.icon.clone()) },
            color: if owned { found.color.clone() } else { found.color.clone().or_else(|| pin.color.clone()) },
            label: pin.label,
            sort_order: pin.sort_order,
            pinned_at: pin.pinned_at,
        });
    }
    Ok(out)
}

/// One pin, resolved. `None` when its target is trashed.
async fn view_of(db: &PgPool, pin: Pin) -> Result<Option<PinView>> {
    Ok(resolve_pins(db, vec![pin]).await?.into_iter().next())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePinRequest {
    pub url: String,
    pub label: Option<String>,
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatePinRequest {
    pub label: Option<Option<String>>,
    pub icon: Option<Option<String>>,
    pub sort_order: Option<i32>,
    pub color: Option<Option<String>>,
}

pub async fn list_pins(db: &PgPool) -> Result<Vec<PinView>> {
    let pins = sqlx::query_as::<_, Pin>(
        r#"SELECT id, url, label, icon, sort_order, pinned_at, color
           FROM app_pins
           ORDER BY sort_order ASC, pinned_at DESC"#,
    )
    .fetch_all(db)
    .await?;
    resolve_pins(db, pins).await
}

/// Create a pin. If the URL is already pinned, return the existing row
/// (idempotent — pinning twice is a no-op).
pub async fn create_pin(db: &PgPool, req: CreatePinRequest) -> Result<PinView> {
    let pin = insert_pin(db, req).await?;
    view_of(db, pin)
        .await?
        .ok_or_else(|| Error::InvalidInput("You can't pin something in Recently deleted. Restore it first.".into()))
}

/// Pin a new project, at the end of the pins. The sidebar lists no projects
/// of its own, so a project nobody pinned would not be in it at all. The
/// owner unpins it like any other pin.
pub async fn pin_new_project(db: &PgPool, project_id: &str) -> Result<()> {
    let req = CreatePinRequest { url: format!("/project/{project_id}"), label: None, icon: None, color: None };
    insert_pin(db, req).await?;
    Ok(())
}

async fn insert_pin(db: &PgPool, req: CreatePinRequest) -> Result<Pin> {
    if let Some(existing) = sqlx::query_as::<_, Pin>(
        r#"SELECT id, url, label, icon, sort_order, pinned_at, color
           FROM app_pins WHERE url = $1"#,
    )
    .bind(&req.url)
    .fetch_optional(db)
    .await?
    {
        return Ok(existing);
    }

    let id = generate_id(PIN_PREFIX, &[&req.url]);
    let next_sort: i32 = sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM app_pins")
        .fetch_one(db)
        .await?;

    sqlx::query(
        r#"INSERT INTO app_pins (id, url, label, icon, sort_order, color)
           VALUES ($1, $2, $3, $4, $5, $6)"#,
    )
    .bind(&id)
    .bind(&req.url)
    .bind(&req.label)
    .bind(&req.icon)
    .bind(next_sort)
    .bind(&req.color)
    .execute(db)
    .await?;

    sqlx::query_as::<_, Pin>(
        r#"SELECT id, url, label, icon, sort_order, pinned_at, color FROM app_pins WHERE id = $1"#,
    )
    .bind(&id)
    .fetch_one(db)
    .await
    .map_err(Error::from)
}

pub async fn update_pin(db: &PgPool, id: &str, req: UpdatePinRequest) -> Result<PinView> {
    let pin = write_pin(db, id, req).await?;
    view_of(db, pin).await?.ok_or_else(|| Error::NotFound("Pinned item is in the trash".into()))
}

async fn write_pin(db: &PgPool, id: &str, req: UpdatePinRequest) -> Result<Pin> {
    if let Some(label) = req.label {
        sqlx::query("UPDATE app_pins SET label = $1 WHERE id = $2")
            .bind(label)
            .bind(id)
            .execute(db)
            .await?;
    }
    if let Some(icon) = req.icon {
        sqlx::query("UPDATE app_pins SET icon = $1 WHERE id = $2")
            .bind(icon)
            .bind(id)
            .execute(db)
            .await?;
    }
    if let Some(color) = req.color {
        sqlx::query("UPDATE app_pins SET color = $1 WHERE id = $2")
            .bind(color)
            .bind(id)
            .execute(db)
            .await?;
    }
    if let Some(sort) = req.sort_order {
        sqlx::query("UPDATE app_pins SET sort_order = $1 WHERE id = $2")
            .bind(sort)
            .bind(id)
            .execute(db)
            .await?;
    }

    sqlx::query_as::<_, Pin>(
        r#"SELECT id, url, label, icon, sort_order, pinned_at, color FROM app_pins WHERE id = $1"#,
    )
    .bind(id)
    .fetch_one(db)
    .await
    .map_err(Error::from)
}

pub async fn delete_pin(db: &PgPool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM app_pins WHERE id = $1")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

/// Reorder all pins to match the supplied URL list. Items not present are
/// left untouched at the end of the order.
pub async fn reorder_pins(db: &PgPool, urls: &[String]) -> Result<()> {
    let mut tx = db.begin().await?;
    for (i, url) in urls.iter().enumerate() {
        sqlx::query("UPDATE app_pins SET sort_order = $1 WHERE url = $2")
            .bind(i as i64)
            .bind(url)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod project_pin_tests {
    use super::*;

    /// The one-time pinning (migration 0182): the first seven active projects
    /// in the owner's order go after the pins already there. Archived and
    /// trashed projects are left out, a project already pinned keeps its
    /// place, and a second run adds nothing.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_projects_the_sidebar_listed_are_pinned_once(pool: PgPool) {
        for i in 0..9 {
            sqlx::query("INSERT INTO app_projects (id, name, sort_order) VALUES ($1, $2, $3)")
                .bind(format!("nb_{i}"))
                .bind(format!("Project {i}"))
                .bind(i)
                .execute(&pool)
                .await
                .unwrap();
        }
        sqlx::query(
            "INSERT INTO app_projects (id, name, sort_order, archived_at, deleted_at) VALUES \
             ('nb_done', 'Done', -2, now(), NULL), ('nb_gone', 'Gone', -1, NULL, now())",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO app_pins (id, url, sort_order) VALUES \
             ('pin_page', '/page/page_x', 0), ('pin_two', '/project/nb_2', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let sql = include_str!("../../migrations/0182_pin_active_projects.sql");
        let urls = || async {
            sqlx::query_scalar::<_, String>("SELECT url FROM app_pins ORDER BY sort_order")
                .fetch_all(&pool)
                .await
                .unwrap()
        };
        sqlx::raw_sql(sql).execute(&pool).await.unwrap();
        let pinned = urls().await;
        assert_eq!(
            pinned,
            [
                "/page/page_x",
                "/project/nb_2",
                "/project/nb_0",
                "/project/nb_1",
                "/project/nb_3",
                "/project/nb_4",
                "/project/nb_5",
                "/project/nb_6",
            ]
        );

        let id: String = sqlx::query_scalar("SELECT id FROM app_pins WHERE url = '/project/nb_0'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(id, generate_id(PIN_PREFIX, &["/project/nb_0"]));

        sqlx::raw_sql(sql).execute(&pool).await.unwrap();
        assert_eq!(urls().await, pinned);
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::*;

    fn req(url: &str, label: Option<&str>, icon: Option<&str>) -> CreatePinRequest {
        CreatePinRequest { url: url.into(), label: label.map(Into::into), icon: icon.map(Into::into), color: None }
    }

    /// The name and icon are the thing's, an icon stored on the pin of a
    /// page is not shown, a trashed target is not listed and comes back on
    /// restore, and an external URL keeps the label and icon it was pinned
    /// under.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn pins_show_the_thing_as_it_is_now(pool: PgPool) {
        sqlx::query("INSERT INTO app_pages (id, title, content) VALUES ('page_p', 'Old name', '')")
            .execute(&pool)
            .await
            .unwrap();
        create_pin(&pool, req("/page/page_p", Some("Stale label"), Some("📝"))).await.unwrap();
        create_pin(&pool, req("https://example.com/a", Some("Reading list"), Some("🔖"))).await.unwrap();

        sqlx::query("UPDATE app_pages SET title = 'New name' WHERE id = 'page_p'").execute(&pool).await.unwrap();
        let pins = list_pins(&pool).await.unwrap();
        let page = pins.iter().find(|p| p.url == "/page/page_p").unwrap();
        assert_eq!((page.kind.as_str(), page.title.as_str(), page.icon.as_deref()), ("page", "New name", None));
        let web = pins.iter().find(|p| p.kind == "web").unwrap();
        assert_eq!((web.title.as_str(), web.icon.as_deref()), ("Reading list", Some("🔖")));

        sqlx::query("UPDATE app_pages SET icon = '📃' WHERE id = 'page_p'").execute(&pool).await.unwrap();
        let pins = list_pins(&pool).await.unwrap();
        let page = pins.iter().find(|p| p.url == "/page/page_p").unwrap();
        assert_eq!(page.icon.as_deref(), Some("📃"));

        sqlx::query("UPDATE app_pages SET deleted_at = now() WHERE id = 'page_p'").execute(&pool).await.unwrap();
        assert!(list_pins(&pool).await.unwrap().iter().all(|p| p.url != "/page/page_p"));

        sqlx::query("UPDATE app_pages SET deleted_at = NULL WHERE id = 'page_p'").execute(&pool).await.unwrap();
        assert!(list_pins(&pool).await.unwrap().iter().any(|p| p.url == "/page/page_p"));
    }
}
