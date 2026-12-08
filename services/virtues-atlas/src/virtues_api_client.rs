//! HTTP client for the atlas → virtues-api internal surface.
//!
//! Every call carries an opaque `account_id`, a key hash or an amount, never a
//! Stripe id or an email:
//!   - `register_device` — bind (or rotate) a device api key to an account.
//!   - `revoke_device` — stop one key, when the owner removes a server.
//!   - `credit` — fund an account on renewal (`set`) or top-up (`add`).
//!   - `delete_account` — delete everything virtues-api keeps for an account.

use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::Serialize;

const INTERNAL_SECRET_HEADER: &str = "X-Internal-Secret";

#[derive(Clone)]
pub struct VirtuesApiClient {
    http: Client,
    base_url: String,
    internal_secret: String,
}

#[derive(Debug, serde::Serialize)]
pub struct RevokeDevice {
    pub api_key_hash: String,
    pub account_id: String,
}

#[derive(Debug, Serialize)]
pub struct RegisterDevice {
    /// The box's iroh EndpointId, when known. Scopes key rotation to THIS box
    /// so a second box on the same account does not evict the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub box_id: Option<String>,
    /// Lowercase hex of SHA-256(api_key).
    pub api_key_hash: String,
    /// Opaque per-customer account id.
    pub account_id: String,
}

/// What virtues-api did with a deletion.
#[derive(Debug, PartialEq, Eq)]
pub enum AccountDeletion {
    Deleted,
    /// Banks are still linked to the account, so nothing was deleted.
    BanksLinked,
}

#[derive(Debug, Serialize)]
pub struct Credit {
    pub account_id: String,
    pub amount_micros: i64,
    /// "set" = subscription renewal (overwrite). "add" = top-up (increment).
    pub mode: &'static str,
    /// Optional ledger reference (e.g. a Stripe invoice/PI id).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

impl VirtuesApiClient {
    pub fn new(base_url: String, internal_secret: String) -> Self {
        Self {
            http: Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .expect("reqwest client"),
            base_url,
            internal_secret,
        }
    }

    async fn post<T: Serialize>(&self, path: &str, payload: &T) -> Result<()> {
        let url = format!("{}{}", self.base_url.trim_end_matches('/'), path);
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_SECRET_HEADER, &self.internal_secret)
            .json(payload)
            .send()
            .await
            .with_context(|| format!("posting {path}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("{path} failed: {status} — {body}"));
        }
        Ok(())
    }

    /// Bind (or rotate) a device api key to an account. Idempotent recovery
    /// primitive — re-pointing an account never touches its balance.
    pub async fn register_device(&self, payload: &RegisterDevice) -> Result<()> {
        self.post("/internal/device", payload).await
    }

    /// Stop one box key working in virtues-api (the owner removed that server).
    pub async fn revoke_device(&self, payload: &RevokeDevice) -> Result<()> {
        self.post("/internal/device/revoke", payload).await
    }

    /// Credit an account: `set` (renewal overwrite) or `add` (top-up).
    pub async fn credit(&self, payload: &Credit) -> Result<()> {
        self.post("/internal/credit", payload).await
    }

    /// Delete everything virtues-api keeps for an account, after it has
    /// removed the account's Truto connections. A 409 means banks are still
    /// linked and nothing was deleted.
    pub async fn delete_account(&self, account_id: &str) -> Result<AccountDeletion> {
        let url = format!("{}/internal/account/delete", self.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .header(INTERNAL_SECRET_HEADER, &self.internal_secret)
            .json(&serde_json::json!({ "account_id": account_id }))
            .send()
            .await
            .context("posting /internal/account/delete")?;
        let status = resp.status();
        if status.is_success() {
            return Ok(AccountDeletion::Deleted);
        }
        if status == reqwest::StatusCode::CONFLICT {
            return Ok(AccountDeletion::BanksLinked);
        }
        let body = resp.text().await.unwrap_or_default();
        Err(anyhow!("/internal/account/delete failed: {status} — {body}"))
    }
}
