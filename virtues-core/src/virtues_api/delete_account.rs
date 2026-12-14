//! Deleting the Virtues account this server is linked to.
//!
//! The owner confirms in Settings. The server first asks atlas how many banks
//! the account has. Banks beyond this server's own are on another server, or
//! on one the owner no longer has; the owner is told, and deletes anyway only
//! by choosing to (`allow_banks`). Nothing is disconnected before that check,
//! so a refusal leaves everything as it was.
//!
//! Then the server lets go of the connections a vendor bills for while they
//! exist: its banks at Plaid and its Google and Outlook sign-ins made through
//! virtues-api. Plaid can only be asked by the server holding a bank's token,
//! and only while the account exists, so this comes before the deletion. Then
//! the server asks atlas to delete the account (atlas
//! `routes/account_delete.rs`), which deletes it at virtues-api and Stripe
//! too. Once atlas confirms, the server forgets its key and is unlinked.
//!
//! Everything else on the server stays: the owner's data, its paired devices
//! and its relay setting.

use anyhow::Result;
use sqlx::PgPool;

/// The `status_reason` a connection released here is revoked with.
pub const REASON: &str = "account_deleted";

/// What a deletion did.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Deleted,
    /// The server has no account to delete.
    NotLinked,
    /// A bank on this server is not removed at Plaid yet. The account was
    /// not deleted; the server's connections are already disconnected.
    BanksKept,
    /// This many banks are recorded beyond this server's own, and the owner
    /// has not chosen to delete anyway. Nothing was changed.
    BanksElsewhere(i64),
    /// atlas could not be reached or refused for its own reason. The code is
    /// atlas's, or `atlas_unreachable`.
    Failed(String),
}

/// Delete the account. Safe to run again after any failure: each step
/// succeeds when there is nothing left for it to do.
pub async fn delete(pool: &PgPool, allow_banks: bool) -> Result<Outcome> {
    let Some(api_key) = super::renew::read_api_key(pool).await? else {
        return Ok(Outcome::NotLinked);
    };
    let http = crate::http_client::virtues_api_client();
    let atlas = super::atlas_url();

    let recorded = match ask_atlas(&http, &atlas, "/account/delete/check", &serde_json::json!({ "api_key": api_key })).await {
        Ok((200, body)) => match body["banks"].as_i64() {
            Some(n) => n,
            None => return Ok(Outcome::Failed("check_unreadable".into())),
        },
        Ok((status, body)) => return Ok(refused(status, &body)),
        Err(e) => return Ok(unreachable(e)),
    };
    let elsewhere = recorded - own_banks(pool).await?;
    if elsewhere > 0 && !allow_banks {
        return Ok(Outcome::BanksElsewhere(elsewhere));
    }

    release_billed(pool).await?;
    if crate::credentials::pending_release::kept_count(pool).await? > 0 {
        return Ok(Outcome::BanksKept);
    }
    let payload = serde_json::json!({ "api_key": api_key, "allow_banks": allow_banks });
    match ask_atlas(&http, &atlas, "/account/delete", &payload).await {
        Ok((200, _)) => {}
        // A bank recorded after the check, or one of this server's that
        // virtues-api did not forget: the owner is asked again.
        Ok((409, body)) if body["error"]["code"] == "banks_linked" => {
            // absent-ok: a refusal without a count still means at least one bank.
            return Ok(Outcome::BanksElsewhere(body["banks"].as_i64().unwrap_or(1)));
        }
        Ok((status, body)) => return Ok(refused(status, &body)),
        Err(e) => return Ok(unreachable(e)),
    }
    super::renew::forget_api_key(pool).await?;
    crate::api::subscription::invalidate();
    Ok(Outcome::Deleted)
}

fn refused(status: u16, body: &serde_json::Value) -> Outcome {
    let code = body["error"]["code"].as_str().unwrap_or("unknown").to_string();
    tracing::warn!("account deletion [{code}]: atlas answered {status}");
    Outcome::Failed(code)
}

fn unreachable(e: anyhow::Error) -> Outcome {
    tracing::warn!("account deletion [atlas_unreachable]: {e:#}");
    Outcome::Failed("atlas_unreachable".into())
}

/// The sources the catalog marks `release_on_lapse`: the ones a vendor bills
/// for while connected (banks).
fn billed_sources() -> Vec<String> {
    crate::skill_templates::list_sources_sorted()
        .into_iter()
        .filter(|s| s.release_on_lapse)
        .map(|s| s.id)
        .collect()
}

/// How many banks this server has connected. Each active credential of a
/// billed source is one bank.
async fn own_banks(pool: &PgPool) -> Result<i64> {
    Ok(sqlx::query_scalar("SELECT count(*) FROM credentials WHERE kind = 'source' AND status = 'active' AND key = ANY($1)")
        .bind(billed_sources())
        .fetch_one(pool)
        .await?)
}

/// Revoke every active connection a vendor bills Virtues for: sources the
/// catalog marks `release_on_lapse` (banks), and Google and Outlook sign-ins
/// made through virtues-api. Revoking hands each grant to its release
/// (`api::credentials::revoke_credential_because`).
async fn release_billed(pool: &PgPool) -> Result<()> {
    let billed = billed_sources();
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM credentials WHERE kind = 'source' AND status = 'active' \
         AND (key = ANY($1) OR (key = ANY($2) AND metadata ? $3))",
    )
    .bind(&billed)
    .bind(&crate::api::vendor_api::SOURCES[..])
    .bind(crate::api::vendor_api::CONNECTION_KEY)
    .fetch_all(pool)
    .await?;
    for id in ids {
        crate::api::credentials::revoke_credential_because(pool, &id, REASON).await?;
    }
    Ok(())
}

/// `POST {atlas}{path}`.
async fn ask_atlas(http: &reqwest::Client, atlas_url: &str, path: &str, payload: &serde_json::Value) -> Result<(u16, serde_json::Value)> {
    let resp = http
        .post(format!("{}{path}", atlas_url.trim_end_matches('/')))
        .json(payload)
        .send()
        .await?;
    let status = resp.status().as_u16();
    // absent-ok: a body that is not JSON carries no error code, and the
    // status alone decides the outcome.
    Ok((status, resp.json().await.unwrap_or_else(|_| serde_json::json!({}))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_unlinked_server_has_nothing_to_delete(pool: PgPool) {
        assert_eq!(delete(&pool, false).await.unwrap(), Outcome::NotLinked);
    }

    /// Forgetting the key leaves the server unlinked and its other
    /// credentials alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn forgetting_the_key_unlinks_the_server(pool: PgPool) {
        super::super::renew::store_api_key(&pool, "vk-example").await.unwrap();
        assert!(super::super::renew::has_api_key(&pool).await.unwrap());
        super::super::renew::forget_api_key(&pool).await.unwrap();
        assert!(!super::super::renew::has_api_key(&pool).await.unwrap());
        assert_eq!(delete(&pool, false).await.unwrap(), Outcome::NotLinked);
    }
}
