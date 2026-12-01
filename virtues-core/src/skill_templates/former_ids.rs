//! Moving stored ids onto skill names.
//!
//! A skill's id is its name (`google-gmail-sync`), and one account's row of a
//! source sync is `<name>.<account id>`. Before that an id was `applet_` and
//! the folder path with `-` as `_` (`applet_google_gmail_sync`,
//! `applet_user__water_log`, `applet_google_gmail_sync_<account id>`). SQL
//! cannot turn one of those back into a folder name, because `_` stood for
//! both `-` and `_`, so this pass maps them with the catalog, which knows
//! each template's former id.
//!
//! It runs at the start of every reconcile, before the pass that deletes
//! system rows the catalog no longer produces. Without it that pass would
//! delete every row still under its old id, with its memory and sync cursor.
//! Each step touches only rows that still hold an old id, so a second run
//! changes nothing.
//!
//! Runs and table versions follow the row through their foreign keys
//! (`ON UPDATE CASCADE`). The stores below keep an id by value and are
//! updated here. What SQL cannot reach (a paired device's ids, the `ref` of a
//! site placed in a page, a browser's saved tabs) is answered through
//! `app_skills.former_id` (`scheduler::skills::current_id`, which the skill
//! routes and the webhook call).

use sqlx::PgPool;

use super::Template;
use crate::error::Result;

/// The id a row holding `old` has now, or `None` when no template made it.
/// An exact former id gives the name; `<former id>_<anchor>` from a template
/// that fans out per account or device gives `<name>.<anchor>`, by the
/// longest former id, so `applet_mail_work_<anchor>` is not read as
/// `applet_mail`'s.
pub(super) fn new_id_for(templates: &[Template], old: &str) -> Option<String> {
    if let Some(t) = templates.iter().find(|t| t.former_id.as_deref() == Some(old)) {
        return t.id_prefix.clone();
    }
    templates
        .iter()
        .filter(|t| t.per_credential)
        .filter_map(|t| {
            let former = t.former_id.as_deref()?;
            let name = t.id_prefix.as_deref()?;
            let anchor = old.strip_prefix(former)?.strip_prefix('_')?;
            (!anchor.is_empty()).then(|| (former.len(), format!("{name}.{anchor}")))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, id)| id)
}

/// The name a row you or the assistant made has when no template made it
/// (its folder is gone, or it never had one): the old id without
/// `applet_user__` or `applet_`, with `_` as `-`. `None` when that is not a
/// name a skill can have (lowercase letters, digits and single hyphens),
/// which leaves the row as it is.
fn name_from_old_id(old: &str) -> Option<String> {
    let rest = old.strip_prefix("applet_user__").or_else(|| old.strip_prefix("applet_"))?;
    let name = rest.replace('_', "-");
    let ok = !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ok.then_some(name)
}

/// Statements that move ids kept by value from each row's former id to its
/// id. Each matches only values that are still a former id. A store with a
/// unique key skips a value whose new form is already there, which leaves
/// the old one inert.
const FOLLOWERS: &[&str] = &[
    // Pages a site published.
    "UPDATE app_publications p SET producer_id = a.id FROM app_skills a \
     WHERE p.producer_kind = 'skill' AND p.producer_id = a.former_id",
    // Visits to a site's page.
    "UPDATE app_visits v SET record_id = a.id FROM app_skills a \
     WHERE v.kind = 'skill' AND v.record_id = a.former_id",
    // A file a skill keeps in the lake names the skill that wrote it.
    "UPDATE lake_objects o SET stream_name = a.id FROM app_skills a \
     WHERE o.kind = 'skill' AND o.stream_name = a.former_id",
    // A failed run's notice, and its dismissal (`api::attention`).
    "UPDATE app_note_dismissals n SET key = 'skill:' || a.id FROM app_skills a \
     WHERE n.key = 'skill:' || a.former_id \
       AND NOT EXISTS (SELECT 1 FROM app_note_dismissals x WHERE x.key = 'skill:' || a.id)",
    "UPDATE app_note_events n SET key = 'skill:' || a.id FROM app_skills a \
     WHERE n.key = 'skill:' || a.former_id \
       AND NOT (n.kind = 'raised' AND EXISTS ( \
           SELECT 1 FROM app_note_events x WHERE x.kind = 'raised' AND x.key = 'skill:' || a.id))",
    // A pinned site at an address from before the rename to skills,
    // `/applet/<id>` with anything after the id, opens at `/site/<id>`; the
    // page moves itself to the word for its kind. A former id gives the
    // current one, and a pin already at that address is kept instead.
    // Two old pins can name one site; only the earliest moves, so the
    // update never breaks the pins' unique url.
    "WITH m AS ( \
         SELECT p.id, '/site/' || coalesce(s.id, o.old) AS target, \
                row_number() OVER (PARTITION BY coalesce(s.id, o.old) ORDER BY p.pinned_at, p.id) AS n \
           FROM app_pins p \
           CROSS JOIN LATERAL (SELECT split_part(split_part(substr(p.url, 9), '/', 1), '?', 1) AS old) o \
           LEFT JOIN app_skills s ON s.former_id = o.old \
          WHERE starts_with(p.url, '/applet/')) \
     UPDATE app_pins p SET url = m.target FROM m \
      WHERE p.id = m.id AND m.n = 1 \
        AND NOT EXISTS (SELECT 1 FROM app_pins x WHERE x.url = m.target)",
    // The Sites icon under its name before the rename, which the icon picker
    // saved on a page, a pin or a chat.
    "UPDATE app_pages SET icon = 'atlas:skills' WHERE icon = 'atlas:applets'",
    "UPDATE app_pins SET icon = 'atlas:skills' WHERE icon = 'atlas:applets'",
    "UPDATE app_chats SET icon = 'atlas:skills' WHERE icon = 'atlas:applets'",
    // A site chosen as the background, for always and for today.
    "UPDATE app_assistant_profile p \
     SET ui_preferences = jsonb_set(p.ui_preferences, '{background}', to_jsonb('site:' || a.id)) \
     FROM app_skills a WHERE p.ui_preferences->>'background' = 'site:' || a.former_id",
    "UPDATE app_assistant_profile p \
     SET ui_preferences = jsonb_set(p.ui_preferences, '{background_today}', to_jsonb('site:' || a.id)) \
     FROM app_skills a WHERE p.ui_preferences->>'background_today' = 'site:' || a.former_id",
];

/// Move every row still under a former id to its id, recording the former
/// one, then the stores that keep ids by value. One transaction, so a failure
/// leaves every id as it was. Returns how many rows moved.
pub(super) async fn move_to_names(db: &PgPool, templates: &[Template]) -> Result<usize> {
    // `_` is a LIKE wildcard, so the prefix is matched with `starts_with`.
    let old: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT id, owner, credential_id IS NULL AND device_id IS NULL FROM app_skills WHERE starts_with(id, 'applet_')",
    )
    .fetch_all(db)
    .await?;
    // Rows a template made move first, so a shipped skill always gets its
    // own name. Then a row you or the assistant made with no template left
    // takes the name its old id spells, unless a template has that name (it
    // would take the row over on the next upsert), or the row is one
    // account's or device's (its name comes from its template, which may
    // only be missing for now). A row the server made with no template left
    // is reconcile's to remove.
    let template_names: Vec<&str> = templates.iter().filter_map(|t| t.id_prefix.as_deref()).collect();
    let mut plan: Vec<(&str, String)> = old.iter().filter_map(|(id, _, _)| Some((id.as_str(), new_id_for(templates, id)?))).collect();
    plan.extend(old.iter().filter_map(|(id, owner, anchorless)| {
        if new_id_for(templates, id).is_some() || owner == "system" || !anchorless {
            return None;
        }
        let name = name_from_old_id(id)?;
        (!template_names.contains(&name.as_str())).then_some((id.as_str(), name))
    }));
    let mut tx = db.begin().await?;
    let mut moved = 0usize;
    for (id, new) in &plan {
        let (id, new) = (*id, new.as_str());
        if new == id {
            continue;
        }
        let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_skills WHERE id = $1)")
            .bind(new)
            .fetch_one(&mut *tx)
            .await?;
        if taken {
            tracing::warn!(old = %id, new = %new, "a row already has this skill's new id; leaving the old row as it is");
            continue;
        }
        sqlx::query("UPDATE app_skills SET id = $1, former_id = $2, updated_at = now() WHERE id = $2")
            .bind(new)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        moved += 1;
    }
    for sql in FOLLOWERS {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    if moved > 0 {
        tracing::info!(moved, "moved skills from their former ids to their names");
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_templates::tests::template;

    #[test]
    fn an_old_id_maps_to_the_name_and_an_account_row_to_name_dot_account() {
        let catalog = [template("google-gmail-sync", true), template("user/water-log", false), template("mail-work", true), template("mail", true)];
        assert_eq!(new_id_for(&catalog, "applet_google_gmail_sync").as_deref(), Some("google-gmail-sync"));
        assert_eq!(new_id_for(&catalog, "applet_user__water_log").as_deref(), Some("water-log"));
        assert_eq!(
            new_id_for(&catalog, "applet_google_gmail_sync_cred_1a2b").as_deref(),
            Some("google-gmail-sync.cred_1a2b")
        );
        // The longest former id wins, in either catalog order.
        assert_eq!(new_id_for(&catalog, "applet_mail_work_cred_1").as_deref(), Some("mail-work.cred_1"));
        assert_eq!(new_id_for(&catalog, "applet_mail_cred_1").as_deref(), Some("mail.cred_1"));
        // A row no folder made, and a template that does not fan out, give nothing.
        assert_eq!(new_id_for(&catalog, "applet_gone"), None);
        assert_eq!(new_id_for(&catalog, "applet_user__water_log_cred_1"), None);
        assert_eq!(new_id_for(&catalog, "applet_mail_"), None);
    }

    /// A row you or the assistant made with no template left takes the name
    /// its old id spells; one that spells no name keeps its id.
    #[test]
    fn a_row_with_no_template_takes_the_name_its_old_id_spells() {
        assert_eq!(name_from_old_id("applet_user__tide_notes").as_deref(), Some("tide-notes"));
        assert_eq!(name_from_old_id("applet_harbor_log").as_deref(), Some("harbor-log"));
        assert_eq!(name_from_old_id("applet_user__a__b"), None);
        assert_eq!(name_from_old_id("applet_user__Caps"), None);
        assert_eq!(name_from_old_id("applet_user__"), None);
        assert_eq!(name_from_old_id("tide-notes"), None);
    }

    /// A shipped skill keeps its name when a row of yours with no template
    /// would spell the same one, whichever row the database lists first; and
    /// one account's row with no template left keeps its old id.
    #[sqlx::test]
    async fn a_shipped_skill_keeps_its_name_from_a_row_of_yours(pool: PgPool) {
        let catalog = [template("charts", false)];
        sqlx::query("INSERT INTO credentials (id, key, name, status, secrets_ciphertext) VALUES ('cred_abc', 'mysync', 'Mine', 'active', 'x')")
            .execute(&pool)
            .await
            .unwrap();
        for (id, owner, credential) in [
            ("applet_user__charts", "ai", None),
            ("applet_charts", "system", None),
            ("applet_mysync_cred_abc", "user", Some("cred_abc")),
        ] {
            sqlx::query("INSERT INTO app_skills (id, name, owner, credential_id) VALUES ($1, $1, $2, $3)")
                .bind(id)
                .bind(owner)
                .bind(credential)
                .execute(&pool)
                .await
                .unwrap();
        }
        assert_eq!(move_to_names(&pool, &catalog).await.unwrap(), 1);
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM app_skills ORDER BY id").fetch_all(&pool).await.unwrap();
        assert_eq!(ids, ["applet_mysync_cred_abc", "applet_user__charts", "charts"]);
    }

    /// Rows move with their runs and table versions, the stores that keep an
    /// id by value follow, and a second pass changes nothing.
    #[sqlx::test]
    async fn rows_move_to_their_names_and_what_names_them_follows(pool: PgPool) {
        let catalog = [template("google-gmail-sync", true), template("user/water-log", false)];
        for (id, name, owner) in [
            ("applet_google_gmail_sync_cred_1a2b", "Gmail", "system"),
            ("applet_user__water_log", "Water log", "ai"),
            ("applet_gone", "Gone", "system"),
            ("applet_user__tide_notes", "Tide notes", "ai"),
        ] {
            sqlx::query("INSERT INTO app_skills (id, name, owner) VALUES ($1, $2, $3)")
                .bind(id)
                .bind(name)
                .bind(owner)
                .execute(&pool)
                .await
                .unwrap();
        }
        sqlx::query("INSERT INTO app_skill_runs (id, skill_id, status) VALUES ('run_1', 'applet_user__water_log', 'success')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO app_skill_schema_migrations (skill_id, version, name, checksum) \
             VALUES ('applet_user__water_log', 1, 'schema', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO app_pins (id, url) VALUES ('pin_1', '/applet/applet_user__water_log?panel=info')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_note_dismissals (key) VALUES ('skill:applet_google_gmail_sync_cred_1a2b')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO app_visits (kind, record_id) VALUES ('skill', 'applet_user__water_log')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE app_assistant_profile SET ui_preferences = \
             '{\"background\": \"site:applet_user__water_log\", \"glass\": \"low\"}'::jsonb",
        )
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(move_to_names(&pool, &catalog).await.unwrap(), 3);

        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, former_id FROM app_skills ORDER BY id").fetch_all(&pool).await.unwrap();
        assert_eq!(
            rows,
            [
                ("applet_gone".to_string(), None),
                ("google-gmail-sync.cred_1a2b".to_string(), Some("applet_google_gmail_sync_cred_1a2b".to_string())),
                ("tide-notes".to_string(), Some("applet_user__tide_notes".to_string())),
                ("water-log".to_string(), Some("applet_user__water_log".to_string())),
            ]
        );
        let one = |sql: &'static str| {
            let pool = pool.clone();
            async move { sqlx::query_scalar::<_, String>(sql).fetch_one(&pool).await.unwrap() }
        };
        assert_eq!(one("SELECT skill_id FROM app_skill_runs WHERE id = 'run_1'").await, "water-log");
        assert_eq!(one("SELECT skill_id FROM app_skill_schema_migrations").await, "water-log");
        assert_eq!(one("SELECT url FROM app_pins").await, "/site/water-log");
        assert_eq!(one("SELECT key FROM app_note_dismissals").await, "skill:google-gmail-sync.cred_1a2b");
        assert_eq!(one("SELECT record_id FROM app_visits").await, "water-log");
        assert_eq!(one("SELECT ui_preferences->>'background' FROM app_assistant_profile").await, "site:water-log");
        assert_eq!(one("SELECT ui_preferences->>'glass' FROM app_assistant_profile").await, "low");

        assert_eq!(move_to_names(&pool, &catalog).await.unwrap(), 0, "a second pass moves nothing");
    }
}
