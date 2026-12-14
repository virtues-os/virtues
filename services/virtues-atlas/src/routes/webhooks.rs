//! Stripe webhook handler.
//!
//! `POST /webhooks/stripe`
//!
//! The webhook keeps Atlas's `subscriptions` table current AND drives renewal:
//! on `invoice.paid` it credits the account's monthly wallet via virtues-api
//! `/internal/credit` (set). A canceled/past_due subscription simply stops
//! renewing, and the wallet runs down (then expires at the cohort boundary).
//!
//!   1. Verify the `Stripe-Signature` HMAC.
//!   2. Idempotency via `stripe_webhook_events` (released on handler error so
//!      Stripe retries).
//!   3. Read the event's subscription from Stripe and store its status, period
//!      end and planned end; credit on renewal.
//!
//! Field locations follow the endpoint's API version, 2025-11-17.clover: an
//! invoice names its subscription under `parent.subscription_details`, and a
//! subscription's period is on its items.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Json},
    routing::post,
    Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use virtues_helpers::crypto::{verify_stripe_signature, StripeWebhookError};

use crate::routes::AppState;
use crate::stripe_api::Subscription;

const STRIPE_TIMESTAMP_TOLERANCE_SECONDS: i64 = 300;

pub fn router() -> Router<AppState> {
    Router::new().route("/webhooks/stripe", post(handle_webhook))
}

#[derive(Debug, Deserialize)]
struct StripeEvent {
    id: String,
    #[serde(rename = "type")]
    event_type: String,
    data: StripeEventData,
}

#[derive(Debug, Deserialize)]
struct StripeEventData {
    object: Value,
}

async fn handle_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    if state.stripe_webhook_secret.is_empty() {
        return err(StatusCode::SERVICE_UNAVAILABLE, "stripe_not_configured", "STRIPE_WEBHOOK_SECRET not set");
    }
    let Some(sig) = headers.get("stripe-signature").and_then(|v| v.to_str().ok()) else {
        return err(StatusCode::BAD_REQUEST, "missing_signature", "Stripe-Signature header missing");
    };
    if let Err(e) = verify_stripe_signature(&body, sig, &state.stripe_webhook_secret, STRIPE_TIMESTAMP_TOLERANCE_SECONDS) {
        return err(StatusCode::UNAUTHORIZED, stripe_err_code(&e), &e.to_string());
    }

    let event: StripeEvent = match serde_json::from_slice(&body) {
        Ok(e) => e,
        Err(e) => return err(StatusCode::BAD_REQUEST, "invalid_event_json", &e.to_string()),
    };

    // Idempotency.
    match record_event(&state.pool, &event.id, &event.event_type).await {
        Ok(true) => {}
        Ok(false) => {
            return (StatusCode::OK, Json(json!({ "duplicate": true }))).into_response();
        }
        Err(e) => {
            tracing::warn!("idempotency insert failed: {e:#}");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "idempotency insert failed");
        }
    }

    let result = match event.event_type.as_str() {
        // Each of these can change a subscription's status or period. The
        // subscription is read from Stripe, so an event that arrives late never
        // writes an older state over a newer one.
        "customer.subscription.created"
        | "customer.subscription.updated"
        | "customer.subscription.deleted"
        | "invoice.payment_failed" => match subscription_of(&event.data.object) {
            Some(sid) => sync_subscription(&state, sid).await,
            None => Ok(()),
        },
        "invoice.paid" => match subscription_of(&event.data.object) {
            // Renewal: SET the wallet to the monthly allotment. If the credit
            // fails (transient virtues-api blip), propagate the error so the
            // webhook 500s and Stripe retries (the idempotency row is released
            // above). `renew_wallet` returns Ok when the customer has no row yet,
            // so the first-invoice-before-done-page race doesn't retry forever
            // (the done page funds the wallet itself).
            Some(sid) => match sync_subscription(&state, sid).await {
                Ok(()) => match event.data.object.get("customer").and_then(|v| v.as_str()) {
                    Some(cust) => renew_wallet(&state, cust).await,
                    None => Ok(()),
                },
                Err(e) => Err(e),
            },
            // An invoice that no subscription billed is not a renewal.
            None => Ok(()),
        },
        // A subscription checkout is finished here as well as on the success
        // page, so a payer who closes the tab before the redirect still gets
        // their subscription and wallet. The async event covers payment
        // methods that settle after the session completes.
        "checkout.session.completed" | "checkout.session.async_payment_succeeded" => {
            match event.data.object.get("mode").and_then(|v| v.as_str()) {
                Some("subscription") => finish_subscription_checkout(&state, &event.data.object).await,
                _ => Ok(()),
            }
        }
        // A refund or dispute never moves the subscription: a customer's
        // charges include credit top-ups, and a status keyed on the customer
        // cannot tell a refunded top-up from a refunded renewal. Subscription
        // status follows the subscription's own events above
        // (`customer.subscription.*`, `invoice.*`), which Stripe sends when a
        // refund really ends one.
        // A top-up that settled after its request returned (3-D Secure), or
        // whose credit failed there. Already-credited ones are a no-op.
        "payment_intent.succeeded" => credit_settled_topup(&state, &event.data.object).await,
        other => {
            tracing::debug!(event_type = %other, "stripe webhook ignored");
            Ok(())
        }
    };

    match result {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => {
            // The idempotency row was recorded BEFORE the handler ran. If the
            // handler failed (e.g. a transient virtues-api blip during a
            // renewal credit), release that row so Stripe's retry re-processes
            // the event instead of seeing a duplicate and skipping it. Every
            // handler is idempotent (UPSERT period / credit `set`), so re-running on retry is safe.
            let _ = sqlx::query("DELETE FROM stripe_webhook_events WHERE stripe_event_id = $1")
                .bind(&event.id)
                .execute(&state.pool)
                .await;
            tracing::warn!(event_id = %event.id, "handler failed (released for retry): {e:#}");
            err(StatusCode::INTERNAL_SERVER_ERROR, "handler_failed", &e.to_string())
        }
    }
}

/// On subscription renewal (`invoice.paid`), set the account's wallet to the
/// monthly allotment via virtues-api. Looks up the customer's opaque
/// `account_id`; the api side overwrites the balance + bumps the cohort expiry
/// (use-it-or-lose-it).
async fn renew_wallet(state: &AppState, stripe_customer_id: &str) -> anyhow::Result<()> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT account_id FROM customers WHERE stripe_customer_id = $1",
    )
    .bind(stripe_customer_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((account_id,)) = row else {
        // Customer hasn't claimed/linked yet — nothing to credit.
        return Ok(());
    };
    state
        .virtues_api
        .credit(&crate::virtues_api_client::Credit {
            account_id,
            amount_micros: state.credit.renewal_micros,
            mode: "set",
            reference: Some("renewal".to_string()),
        })
        .await
}

async fn record_event(pool: &PgPool, event_id: &str, event_type: &str) -> anyhow::Result<bool> {
    let res = sqlx::query(
        "INSERT INTO stripe_webhook_events (stripe_event_id, event_type) \
         VALUES ($1, $2) ON CONFLICT (stripe_event_id) DO NOTHING",
    )
    .bind(event_id)
    .bind(event_type)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() == 1)
}

/// Credit a top-up PaymentIntent from `payment_intent.succeeded`, once.
/// Only PaymentIntents atlas stamped as top-ups are handled.
async fn credit_settled_topup(state: &AppState, object: &Value) -> anyhow::Result<()> {
    let md = object.get("metadata");
    let field = |k: &str| md.and_then(|m| m.get(k)).and_then(|v| v.as_str());
    if field("kind") != Some("topup") {
        return Ok(());
    }
    let (Some(pi_id), Some(customer), Some(account_id), Some(credit), Some(charged)) = (
        object.get("id").and_then(|v| v.as_str()),
        object.get("customer").and_then(|v| v.as_str()),
        field("account_id"),
        field("credit_micros").and_then(|v| v.parse::<i64>().ok()),
        object.get("amount_received").and_then(|v| v.as_i64()),
    ) else {
        tracing::error!("top-up PaymentIntent event is missing fields; reconcile by hand");
        return Ok(());
    };
    match super::credits::credit_topup_once(state, pi_id, customer, account_id, charged * 10_000, credit, true).await {
        Ok(true) => {
            tracing::info!(payment_intent = %pi_id, "top-up credited from its webhook");
            Ok(())
        }
        Ok(false) => Ok(()),
        Err(()) => anyhow::bail!("top-up {pi_id} credit failed; retrying"),
    }
}

/// Finalize a subscription checkout from its webhook. Only a transient
/// failure is an error (Stripe retries it); the rest are settled or need a
/// person, and retrying them would change nothing.
async fn finish_subscription_checkout(state: &AppState, object: &Value) -> anyhow::Result<()> {
    use super::account::{finalize_subscription_checkout, FinalizeFail};
    let Some(session_id) = object.get("id").and_then(|v| v.as_str()) else {
        anyhow::bail!("checkout session event without an id");
    };
    match finalize_subscription_checkout(state, session_id).await {
        Ok(()) | Err(FinalizeFail::AlreadyDone) | Err(FinalizeFail::NotPaidYet) => Ok(()),
        Err(FinalizeFail::Unbound) | Err(FinalizeFail::MissingAccount) => Ok(()),
        Err(FinalizeFail::Retry) => anyhow::bail!("subscription checkout {session_id} did not finish; retrying"),
    }
}

/// The subscription an event is about: a subscription object's own `id`, or
/// the subscription that billed an invoice. `None` for an invoice that no
/// subscription billed.
fn subscription_of(object: &Value) -> Option<&str> {
    let id = if object.get("object").and_then(|v| v.as_str()) == Some("subscription") {
        object.get("id")
    } else {
        object.pointer("/parent/subscription_details/subscription")
    };
    id.and_then(|v| v.as_str()).filter(|s| !s.is_empty())
}

/// Read a subscription from Stripe and store what it says now. A subscription
/// that is not in the table yet is left alone: it enters the table when its
/// checkout finishes, which reads Stripe itself.
async fn sync_subscription(state: &AppState, subscription_id: &str) -> anyhow::Result<()> {
    let known: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM subscriptions WHERE stripe_subscription_id = $1)")
        .bind(subscription_id)
        .fetch_one(&state.pool)
        .await?;
    if !known {
        tracing::debug!(subscription_id, "webhook for a subscription atlas does not store");
        return Ok(());
    }
    let sub = state.stripe.retrieve_subscription(subscription_id).await?;
    record_subscription(&state.pool, subscription_id, &sub).await?;
    tracing::info!(subscription_id, status = %sub.status, "subscription updated from Stripe");
    Ok(())
}

/// Store a subscription's status, period end and planned end. A missing
/// period end keeps the stored one.
async fn record_subscription(pool: &PgPool, subscription_id: &str, sub: &Subscription) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE subscriptions SET status = $2, current_period_end = COALESCE($3, current_period_end), \
         cancel_at = $4, updated_at = now() WHERE stripe_subscription_id = $1",
    )
    .bind(subscription_id)
    .bind(&sub.status)
    .bind(sub.period_end())
    .bind(sub.cancel_at())
    .execute(pool)
    .await?;
    Ok(())
}

fn stripe_err_code(e: &StripeWebhookError) -> &'static str {
    match e {
        StripeWebhookError::MalformedHeader => "malformed_signature",
        StripeWebhookError::TimestampOutsideTolerance(_) => "stale_signature",
        StripeWebhookError::SignatureMismatch => "signature_mismatch",
    }
}

fn err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::{record_subscription, subscription_of};
    use crate::stripe_api::Subscription;
    use serde_json::json;

    /// A subscription event names itself. An invoice names its subscription
    /// under `parent.subscription_details`, where API version
    /// 2025-11-17.clover puts it; there is no top-level `subscription`.
    #[test]
    fn finds_the_subscription_an_event_is_about() {
        let sub = json!({ "object": "subscription", "id": "sub_1", "customer": "cus_1" });
        assert_eq!(subscription_of(&sub), Some("sub_1"));
        let inv = json!({ "object": "invoice", "id": "in_1", "customer": "cus_1",
            "parent": { "type": "subscription_details", "subscription_details": { "subscription": "sub_2" } } });
        assert_eq!(subscription_of(&inv), Some("sub_2"));
        let one_off = json!({ "object": "invoice", "id": "in_2", "customer": "cus_1", "parent": null });
        assert_eq!(subscription_of(&one_off), None);
    }

    /// Stripe's status is stored as it is, trials included, with the period
    /// from the items and the planned end. A missing period keeps the old one.
    #[sqlx::test(migrations = "./migrations")]
    async fn stores_what_stripe_says(pool: sqlx::PgPool) {
        for q in [
            "INSERT INTO accounts (account_id, email, stripe_customer_id) VALUES ('acct_a', 'owner@example.com', 'cus_1')",
            "INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ('cus_1', 'owner@example.com', 'acct_a')",
            "INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status, current_period_end) VALUES ('sub_1', 'cus_1', 'active', '2026-01-01T00:00:00Z')",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        let sub: Subscription = serde_json::from_value(json!({ "status": "trialing", "cancel_at": 1_800_000_000,
            "items": { "data": [{ "current_period_end": 1_799_999_000 }] } }))
        .unwrap();
        record_subscription(&pool, "sub_1", &sub).await.unwrap();
        let row: (String, i64, Option<i64>) = sqlx::query_as(
            "SELECT status, extract(epoch FROM current_period_end)::bigint, extract(epoch FROM cancel_at)::bigint FROM subscriptions WHERE stripe_subscription_id = 'sub_1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row, ("trialing".to_string(), 1_799_999_000, Some(1_800_000_000)));

        let bare: Subscription = serde_json::from_value(json!({ "status": "past_due" })).unwrap();
        record_subscription(&pool, "sub_1", &bare).await.unwrap();
        let row: (String, i64, Option<i64>) = sqlx::query_as(
            "SELECT status, extract(epoch FROM current_period_end)::bigint, extract(epoch FROM cancel_at)::bigint FROM subscriptions WHERE stripe_subscription_id = 'sub_1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(row, ("past_due".to_string(), 1_799_999_000, None));
    }
}
