//! Deleting the Virtues account this server is linked to.
//!
//! The owner confirms in Settings. The server first lets go of the
//! connections a vendor bills for while they exist: its banks at Plaid and
//! its Google and Outlook sign-ins made through virtues-api. Plaid can only be
//! asked by the server holding a bank's token, and only while the account
//! exists, so this has to come first. Then the server asks atlas to delete the
//! account (atlas `routes/account_delete.rs`), which deletes it at virtues-api
//! and Stripe too. Once atlas confirms, the server forgets its key and is
//! unlinked.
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
    /// Another server on the account still has banks. The account was not
    /// deleted; this server's connections are already disconnected.
    BanksElsewhere,
    /// atlas could not be reached or refused for its own reason. The code is
    /// atlas's, or `atlas_unreachable`.
    Failed(String),
}

/// Delete the account. Safe to run again after any failure: each step
/// succeeds when there is nothing left for it to do.
pub async fn delete(pool: &PgPool) -> Result<Outcome> {
    let Some(api_key) = super::renew::read_api_key(pool).await? else {
        return Ok(Outcome::NotLinked);
    };
    release_billed(pool).await?;
    if crate::credentials::pending_release::kept_count(pool).await? > 0 {
        return Ok(Outcome::BanksKept);
    }
    let http = crate::http_client::virtues_api_client();
    let (status, body) = match ask_atlas(&http, &super::atlas_url(), &api_key).await {
        Ok(answer) => answer,
        Err(e) => {
            tracing::warn!("account deletion [atlas_unreachable]: {e:#}");
            return Ok(Outcome::Failed("atlas_unreachable".into()));
        }
    };
    if status != 200 {
        let code = body["error"]["code"].as_str().unwrap_or("unknown").to_string();
        tracing::warn!("account deletion [{code}]: atlas answered {status}");
        return Ok(if code == "banks_linked" { Outcome::BanksElsewhere } else { Outcome::Failed(code) });
    }
    super::renew::forget_api_key(pool).await?;
    Ok(Outcome::Deleted)
}

/// Revoke every active connection a vendor bills Virtues for: sources the
/// catalog marks `release_on_lapse` (banks), and Google and Outlook sign-ins
/// made through virtues-api. Revoking hands each grant to its release
/// (`api::credentials::revoke_credential_because`).
async fn release_billed(pool: &PgPool) -> Result<()> {
    let billed: Vec<String> = crate::skill_templates::list_sources_sorted()
        .into_iter()
        .filter(|s| s.release_on_lapse)
        .map(|s| s.id)
        .collect();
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

/// `POST {atlas}/account/delete`.
async fn ask_atlas(http: &reqwest::Client, atlas_url: &str, api_key: &str) -> Result<(u16, serde_json::Value)> {
    let resp = http
        .post(format!("{}/account/delete", atlas_url.trim_end_matches('/')))
        .json(&serde_json::json!({ "api_key": api_key }))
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

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unlinked_server_has_nothing_to_delete(pool: PgPool) {
        assert_eq!(delete(&pool).await.unwrap(), Outcome::NotLinked);
    }

    /// Forgetting the key leaves the server unlinked and its other
    /// credentials alone.
    #[sqlx::test(migrations = "./migrations")]
    async fn forgetting_the_key_unlinks_the_server(pool: PgPool) {
        super::super::renew::store_api_key(&pool, "vk-example").await.unwrap();
        assert!(super::super::renew::has_api_key(&pool).await.unwrap());
        super::super::renew::forget_api_key(&pool).await.unwrap();
        assert!(!super::super::renew::has_api_key(&pool).await.unwrap());
        assert_eq!(delete(&pool).await.unwrap(), Outcome::NotLinked);
    }
}
