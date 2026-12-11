//! How a session keeps its id through a re-cut, for every session kind.
//!
//! A project, a link or a search hit names a session by id, so the id must
//! survive backfill, deletions and boundaries that move. It is minted once
//! ([`mint`]) and carried by the members two cuts share ([`carry`]): a re-cut
//! pairs each new session with the old one it shares the most members with,
//! and that session keeps its id. [`settle`] then tidies what pointed at the
//! ids that did not survive: redirects, links and search rows. See
//! `agents/plan/sessions-plan.md`, "Ids".
//!
//! Members are matched by time: a member belongs to the old session whose
//! span holds its time. Every kind cuts a time-ordered list, so one rule
//! serves them all. Whether a session lost words is judged from its text
//! ([`lost_words`]) as well as its count, so a deletion and a backfill in one
//! re-cut still count as a loss.
//!
//! A re-cut reads the old rows and writes the new ones under [`lock`], which
//! a rename and the page's opened mark take too, so neither is lost to a
//! re-cut running at the same time and two re-cuts never interleave.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::PgConnection;

use crate::error::Result;

/// Pair new pieces with old ones by shared members. `shared[n]` maps each old
/// piece's index to how many members it shares with new piece `n`. Returns,
/// for each new piece, the old piece whose id it keeps. The largest overlaps
/// pair first, and each old piece goes to at most one new piece, so when a
/// session splits, the half with more members keeps the id.
pub fn carry(shared: &[HashMap<usize, usize>]) -> Vec<Option<usize>> {
    let mut pairs: Vec<(usize, usize, usize)> =
        shared.iter().enumerate().flat_map(|(n, m)| m.iter().map(move |(&o, &c)| (c, n, o))).collect();
    // Largest overlap first; ties to the earlier piece on both sides.
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut out = vec![None; shared.len()];
    let mut taken = std::collections::HashSet::new();
    for (_, n, o) in pairs {
        if out[n].is_none() && !taken.contains(&o) {
            out[n] = Some(o);
            taken.insert(o);
        }
    }
    out
}

/// The index of the old span holding `at`. `spans` are sorted and do not
/// overlap.
pub fn holder(spans: &[(DateTime<Utc>, DateTime<Utc>)], at: DateTime<Utc>) -> Option<usize> {
    let i = spans.partition_point(|(start, _)| *start <= at);
    let i = i.checked_sub(1)?;
    (at <= spans[i].1).then_some(i)
}

/// How many members each new piece shares with each old span. `times` holds
/// each member's time, and each piece is a range of them.
pub fn overlaps(
    times: &[DateTime<Utc>],
    pieces: &[std::ops::Range<usize>],
    old: &[(DateTime<Utc>, DateTime<Utc>)],
) -> Vec<HashMap<usize, usize>> {
    pieces
        .iter()
        .map(|r| {
            let mut m = HashMap::new();
            for at in &times[r.clone()] {
                if let Some(o) = holder(old, *at) {
                    *m.entry(o).or_default() += 1;
                }
            }
            m
        })
        .collect()
}

/// Whether words an old session held are missing from the session that kept
/// its id: every line of the old `content` must appear in the new one, in
/// order. A member deleted and another backfilled in one re-cut leaves the
/// count and the span as they were, so only the words show the loss. An
/// edited message counts as lost too, since the old words are gone.
///
/// With `speaker_first`, each line's leading "Name: " is left out of the
/// comparison. A sender's name is filled in after the message arrives, which
/// turns "Them: Sure" into "David Okafor: Sure" without changing a word said.
pub fn lost_words(old: &str, new: &str, speaker_first: bool) -> bool {
    let said = |line: &'_ str| -> String {
        match line.split_once(": ") {
            Some((_, rest)) if speaker_first => rest.to_string(),
            _ => line.to_string(),
        }
    };
    let mut new_lines = new.lines().map(said);
    !old.lines().all(|line| {
        let line = said(line);
        new_lines.any(|n| n == line)
    })
}

/// Make every writer of one session's rows take turns: a re-cut, a rename
/// and the mark a page sets when you open it. Held until the transaction
/// ends. `key` names what one re-cut rewrites: a conversation id, every
/// audio session, or every run of browsing. A re-cut waits as long as it
/// takes; a request from a page uses [`try_lock`] or [`lock_briefly`], so it
/// never holds one of the server's few connections through a long re-cut.
pub async fn lock(conn: &mut PgConnection, record_type: &str, key: &str) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("{record_type}:{key}"))
        .execute(conn)
        .await?;
    Ok(())
}

/// [`lock`] if no one holds it now. False when a re-cut does.
pub async fn try_lock(conn: &mut PgConnection, record_type: &str, key: &str) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("{record_type}:{key}"))
        .fetch_one(conn)
        .await?)
}

/// How a request from a page takes a session's lock: an open does not wait
/// (it skips the opened mark when a re-cut holds the lock), and a rename waits
/// a few seconds.
#[derive(Debug, Clone, Copy)]
pub enum Wait {
    Not,
    Briefly,
}

/// [`try_lock`] or [`lock_briefly`], as `wait` says. False when a re-cut
/// holds the lock; after [`Wait::Briefly`] the transaction has failed and the
/// caller drops it.
pub async fn lock_for_page(conn: &mut PgConnection, record_type: &str, key: &str, wait: Wait) -> Result<bool> {
    match wait {
        Wait::Not => try_lock(conn, record_type, key).await,
        Wait::Briefly => lock_briefly(conn, record_type, key).await,
    }
}

/// How long a rename waits for a re-cut to finish.
const BRIEFLY: &str = "5s";

/// [`lock`], waiting at most a few seconds. False when it timed out, which
/// leaves the transaction failed: the caller drops it.
pub async fn lock_briefly(conn: &mut PgConnection, record_type: &str, key: &str) -> Result<bool> {
    sqlx::query(&format!("SET LOCAL lock_timeout = '{BRIEFLY}'")).execute(&mut *conn).await?;
    match lock(conn, record_type, key).await {
        Ok(()) => Ok(true),
        Err(crate::error::Error::Sql(sqlx::Error::Database(e))) if e.code().as_deref() == Some("55P03") => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether a piece that kept old piece `carried`'s id has fewer of its members
/// than that piece had: some were deleted or moved to a neighbor.
pub fn lost_members(shared: &HashMap<usize, usize>, carried: Option<usize>, had: impl Fn(usize) -> i32) -> bool {
    let Some(o) = carried else { return false };
    let kept = shared.get(&o).copied();
    kept.map_or(true, |k| k < had(o).max(0) as usize)
}

/// A new id: unique, and tied to nothing that can change.
pub fn mint(prefix: &str, parent: &str) -> String {
    crate::ids::generate_id(prefix, &[parent, &uuid::Uuid::new_v4().to_string()])
}

/// The page a session kind opens on, which is how a suggestion's evidence
/// names it. None for a kind with no page of its own (audio).
pub fn page_base(record_type: &str) -> Option<&'static str> {
    match record_type {
        "message_session" | "email_session" | "ai_chat_session" => Some("/conversation"),
        "browsing_session" => Some("/browsing"),
        _ => None,
    }
}

/// A project's link to a session, and a link the person took out, name the
/// session by its table and id (`api::project_records`). When a re-cut merges
/// the id away, both move to the session that now holds it; when the id is
/// gone with nothing holding it, they go, as a deleted record's links do. One
/// that would land where the project already has one is dropped.
async fn move_project_records(tx: &mut PgConnection, table: &str, old_id: &str, to: Option<&str>) -> Result<()> {
    if let Some(to) = to {
        sqlx::query(
            "DELETE FROM wiki_refs a WHERE a.entity_type = 'project' AND a.source_table = $1 AND a.source_id = $2 \
               AND EXISTS (SELECT 1 FROM wiki_refs b WHERE b.entity_id = a.entity_id AND b.source_table = $1 \
                             AND b.source_id = $3 AND b.role IS NOT DISTINCT FROM a.role)",
        )
        .bind(table)
        .bind(old_id)
        .bind(to)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE wiki_refs SET source_id = $3 WHERE entity_type = 'project' AND source_table = $1 AND source_id = $2")
            .bind(table)
            .bind(old_id)
            .bind(to)
            .execute(&mut *tx)
            .await?;
        // A record you took out follows the session too, so your server does
        // not file the merged session where you took it out.
        let projects = "a.entity_id IN (SELECT id FROM app_projects)";
        sqlx::query(&format!(
            "DELETE FROM wiki_ref_removals a WHERE {projects} AND a.source_table = $1 AND a.source_id = $2 \
               AND EXISTS (SELECT 1 FROM wiki_ref_removals b WHERE b.entity_id = a.entity_id AND b.source_table = $1 AND b.source_id = $3)"
        ))
        .bind(table)
        .bind(old_id)
        .bind(to)
        .execute(&mut *tx)
        .await?;
        sqlx::query(&format!("UPDATE wiki_ref_removals a SET source_id = $3 WHERE {projects} AND a.source_table = $1 AND a.source_id = $2"))
            .bind(table)
            .bind(old_id)
            .bind(to)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("DELETE FROM wiki_refs WHERE entity_type = 'project' AND source_table = $1 AND source_id = $2")
            .bind(table)
            .bind(old_id)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

/// After a re-cut has written its new sessions, settle the old ids. Returns
/// the old ids no new session kept.
///
/// - An old id that no new session kept points at the new session holding
///   most of its members, so a link to it still opens the session. Redirects
///   that pointed at it move along; with no members left anywhere, they go.
/// - A session that is gone takes its links with it, and one that lost
///   members keeps its links without their reasons, which were written from
///   its words. Links to what a session is about go in both cases, and a
///   removal you made goes with a session that is gone.
/// - A session that is gone, or lost members, leaves the search index at once;
///   the indexer embeds a changed one again from its new text. Text a model
///   wrote about it elsewhere goes too ([`forget_model_text`]).
/// - A project's link to an old id moves with it, or goes with it
///   ([`move_project_records`]). One to a session that lost members stays,
///   without its reason.
///
/// `old_ids` and `shared` are indexed as [`overlaps`] indexed them; `new_ids`
/// holds the new sessions' ids in cut order.
pub async fn settle(
    tx: &mut PgConnection,
    record_type: &str,
    old_ids: &[String],
    kept_ids: &[String],
    lost_ids: &[String],
    new_ids: &[String],
    shared: &[HashMap<usize, usize>],
) -> Result<Vec<String>> {
    let gone: Vec<String> = old_ids.iter().filter(|o| !kept_ids.contains(o)).cloned().collect();
    for (o, old_id) in old_ids.iter().enumerate() {
        if kept_ids.contains(old_id) {
            continue;
        }
        let heir = shared
            .iter()
            .enumerate()
            .filter_map(|(n, m)| m.get(&o).map(|k| (*k, n)))
            .max()
            .map(|(_, n)| new_ids[n].clone());
        move_project_records(tx, &format!("data_{record_type}"), old_id, heir.as_deref()).await?;
        match heir {
            Some(to) => {
                sqlx::query("UPDATE wiki_session_redirects SET to_id = $3 WHERE from_record_type = $1 AND to_id = $2")
                    .bind(record_type)
                    .bind(old_id)
                    .bind(&to)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "INSERT INTO wiki_session_redirects (from_record_type, from_id, to_id) VALUES ($1, $2, $3) \
                     ON CONFLICT (from_record_type, from_id) DO UPDATE SET to_id = EXCLUDED.to_id",
                )
                .bind(record_type)
                .bind(old_id)
                .bind(&to)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM wiki_session_redirects WHERE from_record_type = $1 AND to_id = $2")
                    .bind(record_type)
                    .bind(old_id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    // A redirect never names a session that exists again under its own id.
    sqlx::query("DELETE FROM wiki_session_redirects WHERE from_record_type = $1 AND from_id = ANY($2)")
        .bind(record_type)
        .bind(new_ids)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "DELETE FROM wiki_session_links \
         WHERE (from_record_type = $1 AND from_id = ANY($2)) OR (to_record_type = $1 AND to_id = ANY($2))",
    )
    .bind(record_type)
    .bind(&gone)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE wiki_session_links SET reason = NULL, updated_at = now() \
         WHERE reason IS NOT NULL \
           AND ((from_record_type = $1 AND from_id = ANY($2)) OR (to_record_type = $1 AND to_id = ANY($2)))",
    )
    .bind(record_type)
    .bind(lost_ids)
    .execute(&mut *tx)
    .await?;
    // The model's links from a session to what it is about go with the words
    // they were written from: all of them for a session that is gone or lost
    // members, which the next read writes again from what is left. A removal
    // you made goes only with its session.
    let table = format!("data_{record_type}");
    let out_of_search: Vec<String> = gone.iter().chain(lost_ids).cloned().collect();
    sqlx::query(
        "DELETE FROM wiki_refs WHERE source_table = $1 AND source_id = ANY($2) AND role = $3 AND entity_type <> 'project'",
    )
    .bind(&table)
    .bind(&out_of_search)
    .bind(crate::sessionize::about::ROLE)
    .execute(&mut *tx)
    .await?;
    // A project keeps a session that only lost members. The reason your
    // server gave was written from its words, so that goes.
    sqlx::query(
        "UPDATE wiki_refs SET reason = NULL \
         WHERE entity_type = 'project' AND made_by = 'model' AND reason IS NOT NULL \
           AND source_table = $1 AND source_id = ANY($2)",
    )
    .bind(&table)
    .bind(lost_ids)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM wiki_ref_removals WHERE source_table = $1 AND source_id = ANY($2)")
        .bind(&table)
        .bind(&gone)
        .execute(&mut *tx)
        .await?;
    // A session that is gone leaves search. So does one that lost members:
    // its search text holds their words until the indexer embeds it again
    // from what is left, which it does because its text changed.
    crate::search::evict::evict_records(&mut *tx, &[record_type], &out_of_search).await?;
    if let Some(base) = page_base(record_type) {
        forget_model_text(tx, base, &out_of_search).await?;
    }
    Ok(gone)
}

/// An open story-arc suggestion that names a session goes with the words it
/// was written from.
async fn forget_model_text(tx: &mut PgConnection, base: &str, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let routes: Vec<String> = ids.iter().map(|id| format!("{base}/{id}")).collect();
    sqlx::query(
        "DELETE FROM app_project_suggestions s \
         WHERE s.status = 'open' AND s.source = 'arc' \
           AND EXISTS (SELECT 1 FROM jsonb_array_elements(s.evidence) e WHERE e->>'route' = ANY($1))",
    )
    .bind(&routes)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// When a re-cut after a deletion fails, take these sessions out of search
/// now and open them, so the next background pass, which re-cuts every open
/// session, cuts them again from the members that are left. `table` is the
/// kind's session table.
pub async fn cut_again_later(pool: &sqlx::PgPool, table: &str, record_type: &str, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    sqlx::query(&format!("UPDATE {table} SET is_open = true, closed_by = NULL WHERE id = ANY($1)"))
        .bind(ids)
        .execute(&mut *tx)
        .await?;
    crate::search::evict::evict_records(&mut *tx, &[record_type], ids).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_lost_when_an_old_line_is_missing_from_the_new_text() {
        assert!(!lost_words("You: Sure\nNick: See you", "You: Sure\nDavid Okafor: Running late\nNick: See you", true));
        assert!(lost_words("You: Sure\nNick: See you", "You: Sure\nDavid Okafor: Running late", true));
        // A line said twice must be there twice.
        assert!(lost_words("You: Ok\nYou: Ok", "You: Ok", true));
        assert!(!lost_words("", "You: Ok", true));
        // A sender's name filled in later is not a loss; a page title is
        // compared whole.
        assert!(!lost_words("Them: Sure", "David Okafor: Sure", true));
        assert!(lost_words("Them: Sure", "David Okafor: Sure", false));
    }

    /// A project's link, and a record you took out of a project, follow their
    /// session through a merge, so the merged session stays in the project or
    /// is not filed back where you took it out. One that would land on another
    /// is dropped, and a link whose session is gone goes.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_projects_link_and_a_removal_follow_their_session(pool: sqlx::PgPool) {
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('nb_a', 'Dinners'), ('nb_b', 'Trips')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO wiki_ref_removals (entity_id, source_table, source_id) VALUES \
             ('nb_a', 'data_message_session', 'ms_old'), ('nb_b', 'data_message_session', 'ms_old'), \
             ('nb_b', 'data_message_session', 'ms_new'), ('person_nick', 'data_message_session', 'ms_old')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, made_by) VALUES \
             ('r1', 'project', 'nb_a', 'data_message_session', 'ms_kept', 'about', 'model'), \
             ('r2', 'project', 'nb_b', 'data_message_session', 'ms_kept', 'about', 'you'), \
             ('r3', 'project', 'nb_b', 'data_message_session', 'ms_heir', 'about', 'model'), \
             ('r4', 'project', 'nb_a', 'data_message_session', 'ms_gone', 'about', 'model'), \
             ('r5', 'person', 'person_nick', 'data_message_session', 'ms_gone', 'about', 'model')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut conn = pool.acquire().await.unwrap();
        move_project_records(&mut conn, "data_message_session", "ms_old", Some("ms_new")).await.unwrap();
        move_project_records(&mut conn, "data_message_session", "ms_kept", Some("ms_heir")).await.unwrap();
        move_project_records(&mut conn, "data_message_session", "ms_gone", None).await.unwrap();

        let removed: Vec<(String, String)> =
            sqlx::query_as("SELECT entity_id, source_id FROM wiki_ref_removals ORDER BY entity_id, source_id").fetch_all(&pool).await.unwrap();
        assert_eq!(
            removed,
            vec![("nb_a".into(), "ms_new".into()), ("nb_b".into(), "ms_new".into()), ("person_nick".into(), "ms_old".into())],
            "a project's removals move, and a subject's are left to the settling"
        );
        let linked: Vec<(String, String, String)> =
            sqlx::query_as("SELECT id, entity_id, source_id FROM wiki_refs ORDER BY id").fetch_all(&pool).await.unwrap();
        assert_eq!(
            linked,
            vec![
                ("r1".into(), "nb_a".into(), "ms_heir".into()),
                ("r3".into(), "nb_b".into(), "ms_heir".into()),
                ("r5".into(), "person_nick".into(), "ms_gone".into()),
            ],
            "a link moves to the heir, one that would land on another is dropped, and one with no heir goes"
        );
    }
}
