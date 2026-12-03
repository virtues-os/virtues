//! Story arcs as project suggestions.
//!
//! When the Lite slot titles a conversation it may link it to the previous
//! one in the same chat with `continues` ([`super::summaries`]). A chain of
//! [`MIN_CHAIN`] or more conversations linked that way, none of them filed in
//! a project, is a subject you keep coming back to that no project holds. Your
//! server suggests a project for it, named after the newest conversation, with
//! the conversations as its evidence. You accept it, which makes the project
//! and files them, or dismiss it, and it is never suggested again. See
//! `agents/plan/sessions-plan.md`, slice 7 (the project owner, 2026-11-30:
//! "Simple rule now").
//!
//! No model runs here. At most one arc is suggested a day, so a server that
//! has just titled its history does not fill the list at once.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::json;
use sqlx::{PgPool, Row};

use crate::error::Result;

/// The fewest linked conversations that make an arc.
pub const MIN_CHAIN: usize = 3;

/// The most conversations one suggestion names as evidence, newest first.
const EVIDENCE_MAX: usize = 8;

/// Group linked ids into chains: each returned set is one connected group of
/// `continues` links.
pub fn chains(links: &[(String, String)]) -> Vec<Vec<String>> {
    let mut parent: HashMap<String, String> = HashMap::new();
    fn root(parent: &mut HashMap<String, String>, x: &str) -> String {
        let p = parent.get(x).cloned().unwrap_or_else(|| x.to_string());
        if p == x {
            return p;
        }
        let r = root(parent, &p);
        parent.insert(x.to_string(), r.clone());
        r
    }
    for (a, b) in links {
        parent.entry(a.clone()).or_insert_with(|| a.clone());
        parent.entry(b.clone()).or_insert_with(|| b.clone());
        let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
        if ra != rb {
            parent.insert(ra, rb);
        }
    }
    let ids: Vec<String> = parent.keys().cloned().collect();
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for id in ids {
        let r = root(&mut parent, &id);
        groups.entry(r).or_default().push(id);
    }
    let mut out: Vec<Vec<String>> = groups.into_values().collect();
    for g in &mut out {
        g.sort();
    }
    out.sort();
    out
}

/// Suggest a project for at most one new arc. Returns whether one was made.
pub async fn suggest(pool: &PgPool) -> Result<bool> {
    let made_today: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM app_project_suggestions WHERE source = 'arc' AND created_at > now() - interval '1 day')",
    )
    .fetch_one(pool)
    .await?;
    if made_today {
        return Ok(false);
    }
    let links: Vec<(String, String)> = sqlx::query_as(
        "SELECT from_id, to_id FROM wiki_session_links \
         WHERE kind = 'continues' AND from_record_type = 'message_session' AND to_record_type = 'message_session'",
    )
    .fetch_all(pool)
    .await?;
    for chain in chains(&links).into_iter().filter(|c| c.len() >= MIN_CHAIN) {
        let routes: Vec<String> = chain.iter().map(|id| format!("/conversation/{id}")).collect();
        let filed: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM wiki_project_records i WHERE i.url = ANY($1))",
        )
        .bind(&routes)
        .fetch_one(pool)
        .await?;
        // An arc that was suggested before, whatever became of it, is not
        // suggested again.
        let suggested: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM app_project_suggestions s, jsonb_array_elements(s.evidence) e \
                            WHERE e->>'route' = ANY($1))",
        )
        .bind(&routes)
        .fetch_one(pool)
        .await?;
        if filed || suggested {
            continue;
        }

        let rows = sqlx::query(
            "SELECT id, title, summary, started_at FROM data_message_session WHERE id = ANY($1) ORDER BY started_at DESC",
        )
        .bind(&chain)
        .fetch_all(pool)
        .await?;
        let ids: Vec<String> = rows.iter().map(|r| r.try_get("id")).collect::<std::result::Result<_, _>>()?;
        let labels: HashMap<String, String> = crate::api::conversations::labels(pool, &ids).await?.into_iter().collect();
        let mut evidence = Vec::new();
        let mut days = HashSet::new();
        for r in rows.iter().take(EVIDENCE_MAX) {
            let id: String = r.try_get("id")?;
            let at: DateTime<Utc> = r.try_get("started_at")?;
            let tz = crate::sessionize::messages::zone_at(pool, at).await?;
            let date: NaiveDate = at.with_timezone(&tz).date_naive();
            days.insert(date);
            let label = labels.get(&id).cloned().unwrap_or_else(|| "A conversation".into());
            evidence.push(json!({ "text": label, "route": format!("/conversation/{id}"), "date": date }));
        }
        let Some(newest) = rows.first() else { continue };
        let name: Option<String> = newest.try_get("title")?;
        let Some(name) = name.filter(|n| !n.trim().is_empty()) else { continue };
        let summary: Option<String> = newest.try_get("summary")?;
        sqlx::query(
            "INSERT INTO app_project_suggestions (id, name, brief, evidence, source) VALUES ($1, $2, $3, $4, 'arc')",
        )
        .bind(crate::ids::generate_id("tsug", &[&ids.join(",")]))
        .bind(name.trim())
        .bind(summary.unwrap_or_default())
        .bind(serde_json::Value::Array(evidence))
        .execute(pool)
        .await?;
        tracing::info!(conversations = chain.len(), days = days.len(), "a story arc was suggested as a project");
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn links_group_into_chains() {
        let got = chains(&[link("c", "b"), link("b", "a"), link("y", "x"), link("d", "c")]);
        assert_eq!(got, vec![vec!["a", "b", "c", "d"], vec!["x", "y"]]);
    }

    async fn session(pool: &PgPool, id: &str, day: u32, title: &str) {
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, title, summary, \
                                               is_open, source_provider) \
             VALUES ($1, 'c1', $2, $2, 3, 'Invented.', $3, 'Invented summary.', false, 'test')",
        )
        .bind(id)
        .bind(chrono::Utc.with_ymd_and_hms(2026, 3, day, 19, 0, 0).unwrap())
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    }

    use chrono::TimeZone;

    #[sqlx::test]
    async fn a_chain_of_three_no_project_holds_is_suggested_once(pool: PgPool) {
        session(&pool, "m1", 3, "Looking at flats").await;
        session(&pool, "m2", 5, "The Elm lease").await;
        session(&pool, "m3", 9, "Signing the Elm lease").await;
        for (i, (a, b)) in [("m2", "m1"), ("m3", "m2")].iter().enumerate() {
            sqlx::query(
                "INSERT INTO wiki_session_links (id, from_record_type, from_id, to_record_type, to_id, kind, reason, made_by) \
                 VALUES ($1, 'message_session', $2, 'message_session', $3, 'continues', 'Invented.', 'model')",
            )
            .bind(format!("l{i}"))
            .bind(a)
            .bind(b)
            .execute(&pool)
            .await
            .unwrap();
        }
        assert!(suggest(&pool).await.unwrap());
        let (name, n): (String, i32) = sqlx::query_as(
            "SELECT name, jsonb_array_length(evidence) FROM app_project_suggestions WHERE source = 'arc'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((name.as_str(), n), ("Signing the Elm lease", 3), "named after the newest");
        let open = crate::api::project_suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1, "it shows where project suggestions show, its evidence found");

        sqlx::query("UPDATE app_project_suggestions SET created_at = now() - interval '2 days'").execute(&pool).await.unwrap();
        assert!(!suggest(&pool).await.unwrap(), "an arc is suggested once");
    }

    #[sqlx::test]
    async fn an_arc_already_in_a_project_is_left_alone(pool: PgPool) {
        session(&pool, "m1", 3, "One").await;
        session(&pool, "m2", 5, "Two").await;
        session(&pool, "m3", 9, "Three").await;
        for (i, (a, b)) in [("m2", "m1"), ("m3", "m2")].iter().enumerate() {
            sqlx::query(
                "INSERT INTO wiki_session_links (id, from_record_type, from_id, to_record_type, to_id, kind, made_by) \
                 VALUES ($1, 'message_session', $2, 'message_session', $3, 'continues', 'model')",
            )
            .bind(format!("l{i}"))
            .bind(a)
            .bind(b)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query("INSERT INTO app_projects (id, name) VALUES ('t_1', 'Flats')").execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, exchange_id, made_by) \
             VALUES ('r_t1', 'project', 't_1', 'data_message_session', 'm2', 'about', 'x', 'model')",
        )
            .execute(&pool)
            .await
            .unwrap();
        assert!(!suggest(&pool).await.unwrap());
    }
}
