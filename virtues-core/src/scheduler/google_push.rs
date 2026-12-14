//! Google Calendar change signals, pulled from virtues-api.
//!
//! The box never takes a call for this. It asks virtues-api for its push id,
//! hands that id to the Google Calendar sync skills, and holds a
//! `/v1/push/wait` request open. The skills give the id to Google as the
//! token of each calendar watch they start, so when a calendar changes,
//! Google calls virtues-api, and the next `/wait` here returns that watch's
//! channel id. This loop then runs the sync skill whose saved `watches` hold
//! that channel, early, with the channel ids as the payload. A skill that is
//! running already gets one more run when it ends, carrying every channel
//! that arrived meanwhile (`skill_runner::owe_signals`). The server side is
//! `services/virtues-api/src/routes/push.rs`.
//!
//! The push id is handed to every sync skill on each pass of the wait loop,
//! so a Google account connected while the box runs is watched within about
//! half a minute. A skill that was missing it runs at once to start its
//! watches.
//!
//! Without a linked key, or when virtues-api is unreachable, nothing changes
//! for the skills: they keep syncing on their own schedule.

use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::skill_runner::{run_skill, RunnerDeps};
use crate::virtues_api::client::{BearerClient, Purpose};

/// Which skills take the signals: one row per Google credential, named by
/// the skill's name and the credential.
const SKILL_PREFIX: &str = "google-calendar-sync.cred_";
const ROUTE: &str = "/v1/push/google/calendar";
/// How often the loop asks virtues-api for the push id again.
const REFRESH: Duration = Duration::from_secs(3600);
const NO_SKILLS_SLEEP: Duration = Duration::from_secs(600);
const UNLINKED_SLEEP: Duration = Duration::from_secs(3600);
const MAX_BACKOFF: Duration = Duration::from_secs(600);

pub fn spawn(deps: RunnerDeps) {
    tokio::spawn(async move {
        let client = BearerClient::from_env(deps.db.clone()).with_purpose(Purpose::System);
        let mut backoff = Duration::from_secs(30);
        loop {
            match round(&deps, &client).await {
                Ok(Round::Refreshed) => backoff = Duration::from_secs(30),
                Ok(Round::Idle(d)) => tokio::time::sleep(d).await,
                Err(e) => {
                    tracing::warn!(error = %e, "calendar change signals failed; retrying");
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                }
            }
        }
    });
}

enum Round {
    /// Waited out a refresh period; start the next one.
    Refreshed,
    /// Nothing to do yet; sleep this long.
    Idle(Duration),
}

async fn round(deps: &RunnerDeps, client: &BearerClient) -> Result<Round> {
    let skills = calendar_skills(&deps.db).await?;
    if skills.is_empty() {
        return Ok(Round::Idle(NO_SKILLS_SLEEP));
    }

    let resp = client.post_json("/v1/push/id", &json!({})).await;
    let push_id = match resp {
        Ok(r) if r.is_success() => r
            .body
            .get("push_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("virtues-api sent no push id"))?
            .to_string(),
        // Not linked, or a virtues-api without this route yet.
        Ok(r) if matches!(r.status, 401 | 404) => return Ok(Round::Idle(UNLINKED_SLEEP)),
        Ok(r) => return Err(anyhow!("push id request answered {}", r.status)),
        // No key yet: the box has not been linked.
        Err(e) if e.to_string().contains("no virtues_api key") => return Ok(Round::Idle(UNLINKED_SLEEP)),
        Err(e) => return Err(e),
    };
    let address = format!("{}{ROUTE}", crate::virtues_api::api_url().trim_end_matches('/'));

    let started = tokio::time::Instant::now();
    while started.elapsed() < REFRESH {
        let skills = calendar_skills(&deps.db).await?;
        for id in hand_out(&deps.db, &skills, &push_id, &address).await? {
            tracing::info!(skill_id = id, "calendar sync has the push id; starting its watches");
            tokio::spawn(run_signalled(deps.clone(), id, json!({})));
        }
        let r = client.get_json("/v1/push/wait").await?;
        if !r.is_success() {
            return Err(anyhow!("push wait answered {}", r.status));
        }
        let channels: Vec<String> = r
            .body
            .get("channels")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect())
            .unwrap_or_default();
        if channels.is_empty() {
            continue;
        }
        let owners = owners_of(&deps.db, &channels).await?;
        let known: usize = owners.iter().map(|(_, c)| c.len()).sum();
        tracing::info!(count = channels.len(), unknown = channels.len() - known, "calendar changed; syncing early");
        for (id, mine) in owners {
            tokio::spawn(run_signalled(deps.clone(), id, json!({ "push_channels": mine })));
        }
    }
    Ok(Round::Refreshed)
}

/// Which sync skill each channel belongs to, from the `watches` each skill
/// saved: `(skill id, its channels)`. A channel no skill knows, such as one
/// replaced by a renewal, has nothing to sync and is left out.
async fn owners_of(db: &PgPool, channels: &[String]) -> Result<Vec<(String, Vec<String>)>> {
    Ok(sqlx::query_as(
        "SELECT a.id, array_agg(DISTINCT w.value->>'id') \
           FROM app_skills a, jsonb_each(CASE jsonb_typeof(a.state->'watches') \
                                         WHEN 'object' THEN a.state->'watches' ELSE '{}'::jsonb END) w \
          WHERE starts_with(a.id, $1) AND a.enabled AND w.value->>'id' = ANY($2) \
          GROUP BY a.id",
    )
    .bind(SKILL_PREFIX)
    .bind(channels)
    .fetch_all(db)
    .await?)
}

async fn calendar_skills(db: &PgPool) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM app_skills
          WHERE starts_with(id, $1) AND enabled AND triggers ? 'webhook'",
    )
    .bind(SKILL_PREFIX)
    .fetch_all(db)
    .await?)
}

/// Put the push id and address where the skills read their saved state, and
/// return the skills that did not have it. The skill writes its whole state
/// back after each run, keeping keys it does not use. A run that was going
/// while this wrote can still put back a state without `push`; the next pass
/// finds that and writes it again.
async fn hand_out(db: &PgPool, skills: &[String], push_id: &str, address: &str) -> Result<Vec<String>> {
    let push = json!({ "token": push_id, "address": address });
    Ok(sqlx::query_scalar(
        "UPDATE app_skills SET state = jsonb_set(state, '{push}', $2) \
         WHERE id = ANY($1) AND state->'push' IS DISTINCT FROM $2 \
         RETURNING id",
    )
    .bind(skills)
    .bind(&push)
    .fetch_all(db)
    .await?)
}

/// Run a sync skill for a signal. When it is running already, the runner
/// keeps the signal for one more run when it ends.
async fn run_signalled(deps: RunnerDeps, skill_id: String, payload: Value) {
    if let Err(e) = run_skill(&deps, &skill_id, "webhook", Some(&payload)).await {
        tracing::warn!(skill_id, error = %e, "calendar sync after a change signal failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn sync_skill(pool: &PgPool, id: &str, state: Value) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, owner, command, triggers, state) \
             VALUES ($1, 'Calendar sync', 'user', '[\"google_calendar_sync\"]', '[\"cron\",\"webhook\"]', $2)",
        )
        .bind(id)
        .bind(state)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_signal_runs_only_the_skill_that_watches_its_channel(pool: PgPool) {
        let a = format!("{SKILL_PREFIX}a");
        let b = format!("{SKILL_PREFIX}b");
        sync_skill(&pool, &a, json!({ "watches": { "work@example.com": { "id": "ch_1" }, "home@example.com": { "id": "ch_2" } } })).await;
        sync_skill(&pool, &b, json!({ "watches": { "nick@example.com": { "id": "ch_3" } } })).await;
        sync_skill(&pool, &format!("{SKILL_PREFIX}c"), json!({})).await;

        let mut owners = owners_of(&pool, &["ch_2".into(), "ch_1".into(), "ch_gone".into()]).await.unwrap();
        for (_, c) in &mut owners {
            c.sort();
        }
        assert_eq!(owners, vec![(a, vec!["ch_1".to_string(), "ch_2".to_string()])]);
        assert!(owners_of(&pool, &["ch_gone".into()]).await.unwrap().is_empty());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_push_id_reaches_a_new_skill_once(pool: PgPool) {
        let old = format!("{SKILL_PREFIX}old");
        let new = format!("{SKILL_PREFIX}new");
        let push = json!({ "token": "pid", "address": "https://api.example.com/v1/push/google/calendar" });
        sync_skill(&pool, &old, json!({ "push": push })).await;
        sync_skill(&pool, &new, json!({ "sync_tokens": {} })).await;
        let skills = calendar_skills(&pool).await.unwrap();
        assert_eq!(skills.len(), 2);

        let handed = hand_out(&pool, &skills, "pid", "https://api.example.com/v1/push/google/calendar").await.unwrap();
        assert_eq!(handed, vec![new.clone()], "only the skill without it");
        let state: Value = sqlx::query_scalar("SELECT state FROM app_skills WHERE id = $1").bind(&new).fetch_one(&pool).await.unwrap();
        assert_eq!(state["push"], push);
        assert_eq!(state["sync_tokens"], json!({}), "other keys stay");

        let again = hand_out(&pool, &skills, "pid", "https://api.example.com/v1/push/google/calendar").await.unwrap();
        assert!(again.is_empty());
    }
}
