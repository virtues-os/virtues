//! Deleting an account: `POST /account/delete { api_key, allow_banks }`, and
//! `POST /account/delete/check { api_key }` → `{ banks }` before it.
//!
//! A server on the account asks, with its own key, after the owner confirms in
//! Settings. It checks first, before it disconnects anything: banks recorded
//! beyond its own are on another server or one the owner no longer has, and
//! the owner is asked whether to delete anyway (`allow_banks`). Everything
//! Virtues keeps for the account goes, in this order:
//!
//! 1. virtues-api removes the account's Truto connections, then deletes its
//!    keys, wallet, ledger and push id. Unless `allow_banks`, it refuses while
//!    banks are linked, because only the server holding a bank's token can
//!    remove it at Plaid, and Plaid bills for a bank until it is removed. The
//!    server removes its own banks before it asks.
//! 2. Stripe deletes the account's customers, which cancels any subscription
//!    that day, with no refund. Stripe keeps the payment records it is
//!    required to keep.
//! 3. atlas deletes its own rows for the account.
//!
//! Each step succeeds when there is nothing left to delete, so a deletion
//! that stops partway is finished by trying again. The key stays valid until
//! the last step, so a retry is always possible.
//!
//! The data on the owner's servers is not touched. Pre-orders are not part of
//! an account; they are kept as orders.

use axum::{extract::State, http::StatusCode, response::IntoResponse, routing::post, Json, Router};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

use super::claim::{account_id_by_key_hash, sha256};
use crate::routes::AppState;
use crate::virtues_api_client::AccountDeletion;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/account/delete", post(delete_account))
        .route("/account/delete/check", post(check))
}

#[derive(Debug, Deserialize)]
struct DeleteBody {
    api_key: String,
    #[serde(default)]
    allow_banks: bool,
}

#[derive(Debug, Deserialize)]
struct CheckBody {
    api_key: String,
}

/// The caller's account, from its key. `Err` is the response to send.
async fn caller_account(state: &AppState, api_key: &str) -> Result<String, axum::response::Response> {
    match account_id_by_key_hash(&state.pool, &sha256(api_key.as_bytes())).await {
        Ok(Some(a)) => Ok(a),
        Ok(None) => Err(err(StatusCode::UNAUTHORIZED, "invalid_api_key", "unknown api key")),
        Err(e) => {
            tracing::warn!("account delete: key lookup failed: {e:#}");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lookup failed"))
        }
    }
}

/// How many banks are recorded for the caller's account. Changes nothing.
async fn check(State(state): State<AppState>, Json(body): Json<CheckBody>) -> axum::response::Response {
    let account_id = match caller_account(&state, &body.api_key).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    match state.virtues_api.account_banks(&account_id).await {
        Ok(banks) => (StatusCode::OK, Json(json!({ "banks": banks }))).into_response(),
        Err(e) => {
            tracing::warn!("account delete check: virtues-api failed: {e:#}");
            err(StatusCode::BAD_GATEWAY, "check_failed", "could not check the account; try again")
        }
    }
}

async fn delete_account(State(state): State<AppState>, Json(body): Json<DeleteBody>) -> axum::response::Response {
    let account_id = match caller_account(&state, &body.api_key).await {
        Ok(a) => a,
        Err(r) => return r,
    };
    let customers = match stripe_customers(&state.pool, &account_id).await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("account delete: customer lookup failed: {e:#}");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "lookup failed");
        }
    };
    if !customers.is_empty() && !state.stripe.is_configured() {
        return err(StatusCode::SERVICE_UNAVAILABLE, "billing_unavailable", "billing is not configured");
    }

    match state.virtues_api.delete_account(&account_id, body.allow_banks).await {
        Ok(AccountDeletion::Deleted) => {}
        Ok(AccountDeletion::BanksLinked(banks)) => {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": { "code": "banks_linked", "message": "banks are still linked to this account" },
                    "banks": banks,
                })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::warn!("account delete: virtues-api failed: {e:#}");
            return err(StatusCode::BAD_GATEWAY, "delete_failed", "could not delete the account; try again");
        }
    }
    for customer in &customers {
        if let Err(e) = state.stripe.delete_customer(customer).await {
            tracing::warn!("account delete: Stripe customer deletion failed: {e:#}");
            return err(StatusCode::BAD_GATEWAY, "delete_failed", "could not delete the account; try again");
        }
    }
    if let Err(e) = delete_rows(&state.pool, &account_id, &customers).await {
        tracing::warn!("account delete: atlas rows failed: {e:#}");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "delete_failed", "could not delete the account; try again");
    }
    tracing::info!("an account was deleted");
    (StatusCode::OK, Json(json!({ "deleted": true }))).into_response()
}

/// Every Stripe customer the account has had. A re-subscribe can make a new
/// customer, which `customers` records while `accounts` keeps the first.
async fn stripe_customers(pool: &PgPool, account_id: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT stripe_customer_id FROM accounts WHERE account_id = $1 AND stripe_customer_id IS NOT NULL \
         UNION SELECT stripe_customer_id FROM customers WHERE account_id = $1 \
         UNION SELECT stripe_customer_id FROM box_key WHERE account_id = $1 AND stripe_customer_id IS NOT NULL",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await
}

/// Delete atlas's rows for an account, in one transaction. Rows keyed by
/// email (sign-in codes, rate limits, sessions) go by the account's email.
async fn delete_rows(pool: &PgPool, account_id: &str, customers: &[String]) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM accounts WHERE account_id = $1")
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await?;
    // Subscriptions go with their customer (ON DELETE CASCADE), and login
    // attempts with their device link.
    for sql in [
        "DELETE FROM topup_charges WHERE stripe_customer_id = ANY($2)",
        "DELETE FROM customers WHERE account_id = $1 OR stripe_customer_id = ANY($2)",
        "DELETE FROM box_key WHERE account_id = $1",
        "DELETE FROM device_link WHERE account_id = $1 OR stripe_customer_id = ANY($2)",
        "DELETE FROM link_session WHERE account_id = $1",
    ] {
        sqlx::query(sql).bind(account_id).bind(customers).execute(&mut *tx).await?;
    }
    if let Some(email) = email {
        for sql in [
            "DELETE FROM login_attempt WHERE email = $1",
            "DELETE FROM login_code WHERE email = $1",
            "DELETE FROM approve_attempt WHERE email = $1",
        ] {
            sqlx::query(sql).bind(&email).execute(&mut *tx).await?;
        }
    }
    sqlx::query("DELETE FROM accounts WHERE account_id = $1").bind(account_id).execute(&mut *tx).await?;
    tx.commit().await
}

fn err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (status, Json(json!({ "error": { "code": code, "message": message } }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One account with a customer, a subscription, a top-up, a key, a link
    /// and sign-in rows, all tagged by `t`.
    async fn account(pool: &PgPool, t: &str) {
        let email = format!("{t}@example.com");
        let acct = format!("acct_{t}");
        let cus = format!("cus_{t}");
        for (sql, binds) in [
            ("INSERT INTO accounts (account_id, email, stripe_customer_id) VALUES ($1, $2, $3)", 3),
            ("INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ($3, $2, $1)", 3),
            ("INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status) VALUES ('sub_' || $1, $3, 'active')", 3),
            ("INSERT INTO topup_charges (stripe_payment_intent_id, stripe_customer_id, amount_micros) VALUES ('pi_' || $1, $3, 1)", 3),
            ("INSERT INTO box_key (api_key_hash, account_id, stripe_customer_id) VALUES (convert_to($1, 'UTF8'), $1, $3)", 3),
            ("INSERT INTO device_link (device_code_hash, user_code, account_id, expires_at) VALUES (convert_to($1, 'UTF8'), $1, $1, now() + interval '1 hour')", 1),
            ("INSERT INTO login_attempt (token_hash, email, device_code_hash, expires_at) VALUES (convert_to($1, 'UTF8'), $2, convert_to($1, 'UTF8'), now() + interval '1 hour')", 2),
            ("INSERT INTO link_session (code_hash, account_id, box_node_id, relay_url, expires_at) VALUES ($1, $1, 'node', 'https://relay.example.com', now() + interval '1 hour')", 1),
            ("INSERT INTO login_code (code_hash, email, expires_at) VALUES (convert_to($1, 'UTF8'), $2, now() + interval '1 hour')", 2),
            ("INSERT INTO approve_attempt (email) VALUES ($2)", 2),
        ] {
            let mut q = sqlx::query(sql).bind(&acct);
            if binds >= 2 {
                q = q.bind(&email);
            }
            if binds >= 3 {
                q = q.bind(&cus);
            }
            q.execute(pool).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
        }
    }

    const TABLES: [&str; 11] = [
        "accounts", "customers", "subscriptions", "topup_charges", "box_key", "device_link",
        "login_attempt", "link_session", "login_code", "approve_attempt", "account_session",
    ];

    async fn count(pool: &PgPool, table: &str) -> i64 {
        sqlx::query_scalar(&format!("SELECT count(*) FROM {table}")).fetch_one(pool).await.unwrap()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn deleting_an_account_leaves_only_other_accounts(pool: PgPool) {
        account(&pool, "gone").await;
        account(&pool, "kept").await;
        let mut before = Vec::new();
        for t in TABLES {
            before.push(count(&pool, t).await);
        }

        let customers = stripe_customers(&pool, "acct_gone").await.unwrap();
        assert_eq!(customers, ["cus_gone"]);
        delete_rows(&pool, "acct_gone", &customers).await.unwrap();

        for (t, n) in TABLES.iter().zip(before) {
            assert_eq!(count(&pool, t).await, n / 2, "{t} has the wrong rows left");
        }
        let left: Vec<String> = sqlx::query_scalar("SELECT account_id FROM accounts").fetch_all(&pool).await.unwrap();
        assert_eq!(left, ["acct_kept"]);
        // A second run finds nothing and still succeeds.
        delete_rows(&pool, "acct_gone", &customers).await.unwrap();
    }

    /// A customer from a re-subscribe is found and deleted with the first.
    #[sqlx::test(migrations = "./migrations")]
    async fn every_customer_of_the_account_is_found(pool: PgPool) {
        account(&pool, "two").await;
        sqlx::query("INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ('cus_second', 'two@example.com', 'acct_two')")
            .execute(&pool)
            .await
            .unwrap();
        let mut customers = stripe_customers(&pool, "acct_two").await.unwrap();
        customers.sort();
        assert_eq!(customers, ["cus_second", "cus_two"]);
        delete_rows(&pool, "acct_two", &customers).await.unwrap();
        assert_eq!(count(&pool, "customers").await, 0);
    }
}
