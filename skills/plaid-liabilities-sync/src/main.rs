//! Plaid liabilities sync.
//!
//! Cron-driven, per-credential. Calls `/liabilities/get` and writes credit /
//! mortgage / student loan rows → `data_financial_liability`. Some accounts
//! don't support liabilities; the API returns 400/404 in that case which we
//! treat as benign (`written = 0`).

mod transform;

use anyhow::Result;
use serde_json::{json, Value};
use virtues::storage::lake;
use virtues_helpers::{connect_from_env, output, read_input};

const ACTION: &str = "plaid_liabilities_sync";

/// Plaid codes that mean the Item simply lacks this product. Kept in step with
/// the same list in `plaid_investments_sync`.
const NO_PRODUCT_CODES: &[&str] = &[
    "INVALID_PRODUCT",
    "PRODUCTS_NOT_SUPPORTED",
    "PRODUCT_NOT_READY",
    "NO_LIABILITY_ACCOUNTS",
];

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let input = read_input()?;
    let pool = connect_from_env("virtues-action-plaid_liabilities_sync").await?;

    let access_token = virtues_skills::secret(&input, "access_token")?;

    // Proxied through virtues-api: the box sends only the per-user access_token;
    // the master Plaid secret stays server-side. Use the raw variant so a benign
    // non-2xx (accounts that don't support liabilities → 400) doesn't error.
    let (status, body) = virtues_skills::proxy::service_proxy_raw(
        &pool,
        "plaid",
        "liabilities/get",
        &json!({ "access_token": access_token }),
    )
    .await?;

    if !(200..300).contains(&status) {
        // Only the codes meaning "this Item has no liabilities product" are
        // benign (record 0). Items are linked with `transactions` only, so the
        // one seen in practice is INVALID_PRODUCT. Every other Plaid code —
        // ITEM_LOGIN_REQUIRED above all — is a real failure, and reporting it
        // as "no liabilities" hides an expired bank login behind a green run.
        // Proxy errors are shaped `{"error":{"code":...}}` (wallet_empty,
        // service_not_configured, unknown_key, upstream_error) and fail too.
        if let Some(code) = body.get("error_code").and_then(|v| v.as_str()) {
            if NO_PRODUCT_CODES.contains(&code) {
                let summary = format!("no liabilities for this credential (plaid {code})");
                return output(&summary, &input.config);
            }
            anyhow::bail!("plaid liabilities error {code} ({status}): {body}");
        }
        anyhow::bail!("plaid liabilities proxy error {status}: {body}");
    }

    let liabilities = body
        .get("liabilities")
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));

    let storage = lake::storage_from_env()?;
    // `body`, not `liabilities` — the response also carries the `accounts` array and
    // item metadata that the transform below never looks at.
    lake::archive_cloud(&pool, &storage, "plaid", ACTION, "liabilities", &[body.clone()]).await?;

    let written = transform::write_liabilities(&pool, &liabilities).await?;
    let summary = format!("synced {written} Plaid liabilities");
    output(&summary, &input.config)
}
