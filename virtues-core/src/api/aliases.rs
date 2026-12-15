//! Aliases: other words a person, place or organization answers to.
//!
//! Each alias is a row in `wiki_aliases` that says who made it (`made_by`)
//! and, for one that holds only in conversations with a certain person, that
//! person (`with_person_id`): "Theo" can mean one Theo with your partner and
//! another with a friend (agents/plan/name-resolution-plan.md, step 3).
//!
//! An alias without a person holds everywhere, and it is what search, the
//! send-iMessage tool, the day writer and the alias editor read. One with a
//! person is read only where that person is in the conversation
//! (`sessionize::about`). Matching ignores case; an alias is kept as written.

use sqlx::{PgConnection, Row};

use crate::error::Result;

/// You typed it in the alias editor.
pub const MADE_BY_YOU: &str = "you";
/// It came from your phone's contact card: a nickname, a maiden name or a
/// former name.
pub const MADE_BY_CONTACTS: &str = "contacts";
/// You answered who a name meant (`api::suggestions::answer`).
pub const MADE_BY_ANSWER: &str = "answer";

/// SQL for the aliases that hold everywhere of the subject whose id is the
/// expression `id`, as a `text[]` in alphabetical order. Qualify `id` with
/// its table (`p.id`): `wiki_aliases` has an `id` of its own, and a bare one
/// would name the alias.
pub fn list_sql(id: &str) -> String {
    format!(
        "ARRAY(SELECT a.alias FROM wiki_aliases a WHERE a.entity_id = {id} AND a.with_person_id IS NULL \
         ORDER BY lower(a.alias))"
    )
}

/// SQL that is true when the subject whose id is the expression `id` answers
/// everywhere to the word in the expression `word`, in any case. Qualify
/// `id` with its table, as for [`list_sql`].
pub fn match_sql(id: &str, word: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM wiki_aliases a WHERE a.entity_id = {id} AND a.with_person_id IS NULL \
         AND lower(a.alias) = lower({word}))"
    )
}

/// An alias as stored: trimmed, with runs of spaces made one. None when
/// nothing is left.
pub fn clean(raw: &str) -> Option<String> {
    let words: Vec<&str> = raw.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The aliases that hold everywhere for one subject.
pub async fn everywhere(db: &mut PgConnection, entity_id: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT alias FROM wiki_aliases WHERE entity_id = $1 AND with_person_id IS NULL ORDER BY lower(alias)",
    )
    .bind(entity_id)
    .fetch_all(db)
    .await?)
}

/// Add an alias, unless the subject already answers to it in that scope.
pub async fn add(
    db: &mut PgConnection,
    entity_type: &str,
    entity_id: &str,
    alias: &str,
    with_person_id: Option<&str>,
    made_by: &str,
) -> Result<()> {
    let Some(alias) = clean(alias) else { return Ok(()) };
    sqlx::query(
        "INSERT INTO wiki_aliases (id, entity_type, entity_id, alias, with_person_id, made_by) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
    )
    .bind(crate::ids::generate_id("alias", &[entity_id, &alias.to_lowercase(), with_person_id.unwrap_or("")]))
    .bind(entity_type)
    .bind(entity_id)
    .bind(&alias)
    .bind(with_person_id)
    .bind(made_by)
    .execute(db)
    .await?;
    Ok(())
}

/// Make a subject's aliases that hold everywhere exactly `list`: what the
/// alias editor sends. A new one is yours. One you took out goes, whoever
/// made it, though your contacts card adds its own back the next time it
/// syncs. The subject's own name is never kept as an alias.
pub async fn set_everywhere(
    db: &mut PgConnection,
    entity_type: &str,
    entity_id: &str,
    name: &str,
    list: &[String],
) -> Result<()> {
    let mut keep: Vec<String> = Vec::new();
    for alias in list.iter().filter_map(|a| clean(a)) {
        if !alias.eq_ignore_ascii_case(name.trim()) && !keep.iter().any(|k| k.eq_ignore_ascii_case(&alias)) {
            keep.push(alias);
        }
    }
    let lowered: Vec<String> = keep.iter().map(|a| a.to_lowercase()).collect();
    sqlx::query(
        "DELETE FROM wiki_aliases WHERE entity_id = $1 AND with_person_id IS NULL AND NOT (lower(alias) = ANY($2))",
    )
    .bind(entity_id)
    .bind(&lowered)
    .execute(&mut *db)
    .await?;
    for alias in &keep {
        add(&mut *db, entity_type, entity_id, alias, None, MADE_BY_YOU).await?;
    }
    Ok(())
}

/// Move every alias of `from` onto `to`, and every alias scoped to `from`
/// onto `to`: what a merge of two cards or a person turned into an
/// organization does. An alias `to` already has is dropped, not doubled.
pub async fn move_to(db: &mut PgConnection, from: &str, to_type: &str, to: &str) -> Result<()> {
    sqlx::query(
        "DELETE FROM wiki_aliases f USING wiki_aliases t \
         WHERE f.entity_id = $1 AND t.entity_id = $2 AND lower(f.alias) = lower(t.alias) \
           AND f.with_person_id IS NOT DISTINCT FROM t.with_person_id",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *db)
    .await?;
    sqlx::query("UPDATE wiki_aliases SET entity_id = $2, entity_type = $3 WHERE entity_id = $1")
        .bind(from)
        .bind(to)
        .bind(to_type)
        .execute(&mut *db)
        .await?;
    // A merged person keeps the aliases scoped to them. One that would now
    // repeat an alias already scoped to `to` goes.
    let scoped = sqlx::query("SELECT id, entity_id, lower(alias) AS word FROM wiki_aliases WHERE with_person_id = $1")
        .bind(from)
        .fetch_all(&mut *db)
        .await?;
    for r in scoped {
        let (id, entity_id, word): (String, String, String) = (r.try_get("id")?, r.try_get("entity_id")?, r.try_get("word")?);
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM wiki_aliases WHERE entity_id = $1 AND lower(alias) = $2 AND with_person_id = $3)",
        )
        .bind(&entity_id)
        .bind(&word)
        .bind(to)
        .fetch_one(&mut *db)
        .await?;
        let sql = if taken { "DELETE FROM wiki_aliases WHERE id = $1" } else { "UPDATE wiki_aliases SET with_person_id = $2 WHERE id = $1" };
        sqlx::query(sql).bind(&id).bind(to).execute(&mut *db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;

    #[test]
    fn an_alias_is_trimmed_and_kept_as_written() {
        assert_eq!(clean("  Theo   M. "), Some("Theo M.".to_string()));
        assert_eq!(clean("   "), None);
        assert_eq!(clean("tm"), Some("tm".to_string()), "a short alias you typed is kept");
    }

    /// The editor's list replaces the aliases that hold everywhere: a new one
    /// is yours, a removed one goes, case does not double one, the name is
    /// never an alias, and a scoped alias is left alone. Every name is
    /// invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_editor_list_replaces_the_aliases_that_hold_everywhere(pool: PgPool) {
        let mut db = pool.acquire().await.unwrap();
        add(&mut db, "person", "person_theo", "Teddy", None, MADE_BY_CONTACTS).await.unwrap();
        add(&mut db, "person", "person_theo", "Theo", Some("person_lena"), "answer").await.unwrap();
        set_everywhere(&mut db, "person", "person_theo", "Theo Marsh", &["tm".into(), "TM".into(), "theo marsh".into(), "Teo".into()])
            .await
            .unwrap();
        assert_eq!(everywhere(&mut db, "person_theo").await.unwrap(), ["Teo", "tm"]);
        let made: Vec<(String, String)> =
            sqlx::query_as("SELECT alias, made_by FROM wiki_aliases WHERE entity_id = 'person_theo' ORDER BY lower(alias)")
                .fetch_all(&mut *db)
                .await
                .unwrap();
        assert_eq!(
            made,
            [("Teo".into(), "you".into()), ("Theo".into(), "answer".into()), ("tm".into(), "you".into())],
            "Teddy was taken out, and the alias scoped to Lena stays"
        );

        let matches: bool = sqlx::query_scalar(&format!("SELECT {}", match_sql("'person_theo'", "'TM'")))
            .fetch_one(&mut *db)
            .await
            .unwrap();
        assert!(matches, "matching ignores case");
    }

    /// A merge moves the aliases and the aliases scoped to the merged person,
    /// and drops a repeat. Every name is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_merge_moves_aliases_and_the_ones_scoped_to_the_person(pool: PgPool) {
        let mut db = pool.acquire().await.unwrap();
        add(&mut db, "person", "person_a", "Nicky", None, MADE_BY_YOU).await.unwrap();
        add(&mut db, "person", "person_a", "Nick B", None, MADE_BY_YOU).await.unwrap();
        add(&mut db, "person", "person_b", "nicky", None, MADE_BY_CONTACTS).await.unwrap();
        add(&mut db, "person", "person_theo", "Theo", Some("person_a"), "answer").await.unwrap();
        move_to(&mut db, "person_a", "person", "person_b").await.unwrap();
        assert_eq!(everywhere(&mut db, "person_b").await.unwrap(), ["Nick B", "nicky"]);
        assert!(everywhere(&mut db, "person_a").await.unwrap().is_empty());
        let scoped: Option<String> =
            sqlx::query_scalar("SELECT with_person_id FROM wiki_aliases WHERE entity_id = 'person_theo'")
                .fetch_one(&mut *db)
                .await
                .unwrap();
        assert_eq!(scoped.as_deref(), Some("person_b"));
    }
}
