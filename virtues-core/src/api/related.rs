//! The chats and pages related to one item, for the sidebar's Recents, which
//! lists them first while that item is in the main view. No model is asked.
//!
//! A chat or page is related to the item when it
//! - is in a project the item is in. A chat's project is its own
//!   `project_id`, and `projects::set_chat_project` keeps a `/chat/<id>` row
//!   in `app_project_items` beside it, so the members come from that table.
//! - links to the item or is linked from it: a page's links, and what a
//!   chat's messages cite or @-mention (`app_text_refs`).
//! - names a person the item names, or the person the item is. A project
//!   names its main link when that is a person.
//!
//! It is one query, and each step is an index lookup: `idx_app_text_refs_from`
//! and `idx_app_text_refs_to` for links and people, `idx_project_items_url`
//! and `app_project_items_project_id_url_key` for projects, and the chat and
//! page primary keys to drop what is deleted. Its cost follows how much is
//! related to the item, not how much the server keeps.

use serde::Serialize;
use sqlx::PgPool;

use crate::error::{Error, Result};

/// The most routes one call returns. A person named in thousands of chats
/// would otherwise send all of them, and Recents shows a handful of rows.
const RELATED_CAP: i64 = 100;

/// What [`related`] returns.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Related {
    /// `/chat/<id>` and `/page/<id>` routes. Linked items come first, then
    /// the item's projects, then a shared person, and the most recently
    /// changed first within each.
    pub routes: Vec<String>,
}

/// The chats and pages related to the item at `route`, such as `/chat/<id>`,
/// `/page/<id>`, `/project/<id>` or `/person/<id>`. A route that names no
/// item, such as `/inbox`, has none.
pub async fn related(pool: &PgPool, route: &str) -> Result<Related> {
    let Some((kind, id)) = crate::api::refs::split_ref(route) else {
        return Ok(Related { routes: Vec::new() });
    };
    // `split_ref` drops a viewer's `?` and `#`, which links never carry.
    let route = format!("/{kind}/{id}");
    let chat_id = (kind == "chat").then_some(id);
    let project_id = (kind == "project").then_some(id);

    let routes: Vec<String> = sqlx::query_scalar(
        r#"
        WITH projects AS (
            SELECT p.id, p.main_subject_url
            FROM app_projects p
            WHERE p.deleted_at IS NULL
              AND p.id IN (
                  SELECT i.project_id FROM app_project_items i WHERE i.url = $1
                  UNION ALL
                  SELECT c.project_id FROM app_chats c WHERE c.id = $2
                  UNION ALL
                  SELECT $3
              )
        ),
        people AS (
            SELECT r.to_url AS url FROM app_text_refs r
            WHERE r.from_url = $1 AND r.to_url LIKE '/person/%'
            UNION
            SELECT $1 WHERE $1 LIKE '/person/%'
            UNION
            SELECT p.main_subject_url FROM projects p WHERE p.main_subject_url LIKE '/person/%'
        ),
        found AS (
            SELECT r.to_url AS url, 1 AS strength FROM app_text_refs r WHERE r.from_url = $1
            UNION ALL
            SELECT r.from_url, 1 FROM app_text_refs r WHERE r.to_url = $1
            UNION ALL
            SELECT i.url, 2 FROM projects p JOIN app_project_items i ON i.project_id = p.id
            UNION ALL
            SELECT r.from_url, 3 FROM people JOIN app_text_refs r ON r.to_url = people.url
        ),
        best AS (
            SELECT f.url, min(f.strength) AS strength
            FROM found f
            WHERE f.url <> $1 AND (f.url LIKE '/chat/%' OR f.url LIKE '/page/%')
            GROUP BY f.url
        )
        -- LATERAL keeps the check for a deleted chat or page a primary-key
        -- lookup per row. A join lets the planner hash every chat instead.
        SELECT b.url
        FROM best b
        CROSS JOIN LATERAL (
            SELECT c.updated_at AS changed_at FROM app_chats c
            WHERE b.url LIKE '/chat/%' AND c.id = substr(b.url, 7) AND c.deleted_at IS NULL
            UNION ALL
            SELECT pg.updated_at FROM app_pages pg
            WHERE b.url LIKE '/page/%' AND pg.id = substr(b.url, 7) AND pg.deleted_at IS NULL
        ) alive
        ORDER BY b.strength, alive.changed_at DESC, b.url
        LIMIT $4
        "#,
    )
    .bind(&route)
    .bind(chat_id)
    .bind(project_id)
    .bind(RELATED_CAP)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to read what is related to {route}: {e}")))?;

    Ok(Related { routes })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(pool: &PgPool, sql: &str) {
        sqlx::query(sql).execute(pool).await.unwrap();
    }

    async fn routes(pool: &PgPool, route: &str) -> Vec<String> {
        related(pool, route).await.unwrap().routes
    }

    /// A garden project with a bed plan and a seed chat, a planning chat in
    /// it that cites the plan and mentions David, a notes page that links to
    /// the planning chat, another page that names David, and two things
    /// that are not related: a chat about something else and a deleted page.
    async fn garden(pool: &PgPool) {
        for sql in [
            "INSERT INTO app_projects (id, name) VALUES ('nb_garden', 'Raised beds')",
            // Filed as `set_chat_project` files a chat: its `project_id` and a
            // member row. That function also stamps `updated_at`, which would
            // leave the order to the clock.
            "INSERT INTO app_chats (id, title, project_id, updated_at) VALUES
                ('c_plan', 'Planning the beds', 'nb_garden', '2026-04-03T10:00:00Z'),
                ('c_seeds', 'Which seeds to order', 'nb_garden', '2026-04-02T10:00:00Z'),
                ('c_other', 'A bike repair', NULL, '2026-04-04T10:00:00Z')",
            "INSERT INTO app_pages (id, title, content, updated_at) VALUES
                ('pg_beds', 'Bed plan', 'Three beds along the fence.', '2026-04-01T10:00:00Z'),
                ('pg_notes', 'Notes', 'From [the planning chat](/chat/c_plan).', '2026-04-02T12:00:00Z'),
                ('pg_david', 'Tools to borrow', 'Ask ![@David Okafor](/person/pe_david) for the spade.', '2026-04-01T09:00:00Z'),
                ('pg_gone', 'Old notes', 'See [the chat](/chat/c_plan).', '2026-04-04T09:00:00Z')",
            "UPDATE app_pages SET deleted_at = '2026-04-05T00:00:00Z' WHERE id = 'pg_gone'",
            "INSERT INTO app_project_items (project_id, url) VALUES
                ('nb_garden', '/page/pg_beds'), ('nb_garden', '/chat/c_plan'), ('nb_garden', '/chat/c_seeds')",
            "INSERT INTO app_chat_messages (id, chat_id, role, content, sequence_num) VALUES
                ('m_ask', 'c_plan', 'user', 'Can [@David Okafor](/person/pe_david) help build them?', 1),
                ('m_answer', 'c_plan', 'assistant', 'Your [bed plan](/record/app_pages/pg_beds) has three.', 2),
                ('m_bike', 'c_other', 'user', 'The chain slips on hills.', 1)",
        ] {
            run(pool, sql).await;
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_chat_relates_links_then_its_project_then_a_person(pool: PgPool) {
        garden(&pool).await;
        assert_eq!(
            routes(&pool, "/chat/c_plan").await,
            vec![
                // Linked: the notes link to the chat, the chat cites the plan.
                "/page/pg_notes",
                "/page/pg_beds",
                // In the same project.
                "/chat/c_seeds",
                // Names David too.
                "/page/pg_david",
            ],
            "the chat itself, the bike chat and the deleted page are left out"
        );
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_relates_the_chat_that_cites_it_and_its_project(pool: PgPool) {
        garden(&pool).await;
        assert_eq!(routes(&pool, "/page/pg_beds").await, vec!["/chat/c_plan", "/chat/c_seeds"]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_project_relates_its_members_and_a_person_what_names_them(pool: PgPool) {
        garden(&pool).await;
        assert_eq!(routes(&pool, "/project/nb_garden").await, vec!["/chat/c_plan", "/chat/c_seeds", "/page/pg_beds"]);
        assert_eq!(routes(&pool, "/person/pe_david").await, vec!["/chat/c_plan", "/page/pg_david"]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_refs_follow_edits_and_deletions(pool: PgPool) {
        garden(&pool).await;
        run(&pool, "UPDATE app_pages SET content = 'Nothing linked now.' WHERE id = 'pg_notes'").await;
        run(&pool, "DELETE FROM app_chat_messages WHERE id = 'm_ask'").await;
        assert_eq!(
            routes(&pool, "/chat/c_plan").await,
            vec!["/page/pg_beds", "/chat/c_seeds"],
            "the unlinked notes and the person the deleted message named are gone"
        );
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_route_with_no_item_has_nothing_related(pool: PgPool) {
        garden(&pool).await;
        assert!(routes(&pool, "/inbox").await.is_empty());
        assert!(routes(&pool, "/").await.is_empty());
        assert_eq!(routes(&pool, "/page/pg_beds?view=1").await, vec!["/chat/c_plan", "/chat/c_seeds"]);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_links_to_app_routes_are_kept(pool: PgPool) {
        let refs: Vec<String> = sqlx::query_scalar("SELECT r FROM app_text_refs_in($1) AS r ORDER BY r")
            .bind(
                "[a](/page/pg_a) ![@b](/person/pe_b) [c](/page/pg_c \"C\") [d](/record/app_pages/pg_d) \
                 [e](/chat/c_e#m3) [f](/page/pg_f/edit) (see /page/pg_g) [h](/record/data_email/e_h) \
                 [i](https://example.com/page/pg_i) [j](/day/day_2026-04-01)",
            )
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(
            refs,
            vec!["/chat/c_e", "/day/day_2026-04-01", "/page/pg_a", "/page/pg_c", "/page/pg_d", "/person/pe_b"]
        );
    }
}
