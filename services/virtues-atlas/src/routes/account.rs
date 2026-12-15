//! The account's checkout return page, and the account helpers other routes
//! share: minting an account for an email, attaching its Stripe customer on
//! first payment, and reading whether it is entitled.
//!
//! A box asks atlas with its own key for everything after it is linked, so
//! atlas has no sign-in of its own for people.

use axum::{extract::State, Router};
use chrono::Utc;

use super::link::page;
use crate::routes::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        // Where Stripe sends the browser after a checkout opened by
        // `POST /billing/checkout/sessions` (the box-key door). It attaches
        // the subscription to the account stamped into the session.
        .route("/account/checkout/done", axum::routing::get(account_checkout_done))
}

// ─── GET /account/checkout/done ─────────────────────────────────────────────

/// The browser lands here after paying. Attach the subscription to the
/// account stamped into the session at creation: upsert the customer (no key
/// minted here), upsert the subscription, label the account's keys with the
/// customer, and fund the first month's wallet.
async fn account_checkout_done(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
    let session_id = q.get("session_id").cloned().unwrap_or_default();
    if session_id.is_empty() || session_id == "cancelled" {
        return page(
            "Checkout cancelled",
            "Nothing was charged. Go back to the Virtues app. You can subscribe from \
             there whenever you're ready, or connect your own AI instead.",
        );
    }
    const RETRY: &str = "Payment went through but we couldn't finish. Refresh this page to retry.";
    match finalize_subscription_checkout(&state, &session_id).await {
        Ok(()) | Err(FinalizeFail::AlreadyDone) => page(
            "Subscription active ✓",
            "Go back to the Virtues app. It notices on its own and carries on with your \
             server's setup.",
        ),
        Err(FinalizeFail::Unbound) => unbound_payment_page(&session_id),
        Err(FinalizeFail::NotPaidYet) => page(
            "Payment not confirmed",
            "We couldn't confirm the payment yet. If you completed checkout, wait a \
             moment and refresh this page. Nothing is lost.",
        ),
        Err(FinalizeFail::MissingAccount) => page(
            "Something went wrong",
            "Payment went through but we couldn't find the account it was for. \
             Email support@virtues.com and we'll sort it out.",
        ),
        Err(FinalizeFail::Retry) => page("Something went wrong", RETRY),
    }
}

/// Why a subscription checkout did not finalize, in the terms its two
/// callers (the success page and the Stripe webhook) act on.
pub(crate) enum FinalizeFail {
    /// The other caller already finished it.
    AlreadyDone,
    /// No account stamp: it needs a person (see `unbound_payment_page`).
    Unbound,
    /// Not paid yet (a delayed payment method), or not a paid subscription
    /// session at all. A later event or refresh can finish it.
    NotPaidYet,
    /// The stamped account no longer exists. Needs a person.
    MissingAccount,
    /// A transient failure. The claim is released, so a refresh or Stripe's
    /// webhook retry runs the whole thing again; every step is idempotent.
    Retry,
}

/// Attach a paid subscription checkout to the account stamped into it:
/// upsert the customer (no key minted here), label the account's keys with
/// it, upsert the subscription, and fund the first month's wallet.
///
/// Both the success page and `checkout.session.completed` call this, so a
/// payer who closes the tab before the redirect is still finished. The
/// once-only session claim decides which caller does the work. Every step
/// must succeed or the claim is released for a retry; the wallet credit is
/// last, so a retry never funds a month twice.
pub(crate) async fn finalize_subscription_checkout(
    state: &AppState,
    session_id: &str,
) -> Result<(), FinalizeFail> {
    let paid = match super::claim::verify_and_claim_session(state, session_id).await {
        Ok(p) => p,
        Err(e) if e.code == "session_already_claimed" => return Err(FinalizeFail::AlreadyDone),
        Err(e) if e.code == "unbound_session" => {
            tracing::warn!(session_id, "subscription checkout without an account stamp needs support");
            super::claim::release_session_claim(state, session_id).await;
            return Err(FinalizeFail::Unbound);
        }
        Err(e) if matches!(e.code, "payment_not_complete" | "session_not_complete" | "wrong_mode" | "price_mismatch" | "no_customer") => {
            tracing::info!(session_id, code = e.code, "subscription checkout not finalizable yet: {}", e.message);
            super::claim::release_session_claim(state, session_id).await;
            return Err(FinalizeFail::NotPaidYet);
        }
        Err(e) => {
            tracing::warn!(session_id, "subscription checkout verify failed: {} {}", e.code, e.message);
            super::claim::release_session_claim(state, session_id).await;
            return Err(FinalizeFail::Retry);
        }
    };
    let retry = |what: &str, e: &dyn std::fmt::Display| {
        tracing::warn!(session_id, "subscription checkout {what} failed: {e:#}");
        FinalizeFail::Retry
    };

    // The account comes from the session's stamp, written when an
    // authenticated caller opened this checkout. It must still exist.
    let account_id = match sqlx::query_scalar::<_, String>(
        "SELECT account_id FROM accounts WHERE account_id = $1",
    )
    .bind(&paid.account_id)
    .fetch_optional(&state.pool)
    .await
    {
        Ok(Some(id)) => id,
        Ok(None) => {
            tracing::error!(session_id, account_id = %paid.account_id, "paid checkout for an account that does not exist; needs support");
            return Err(FinalizeFail::MissingAccount);
        }
        Err(e) => {
            super::claim::release_session_claim(state, session_id).await;
            return Err(retry("account lookup", &e));
        }
    };

    // A second subscription on an account that already pays is a double
    // charge to refund by hand. Finish it anyway so nothing is lost, and say so.
    match account_is_entitled(&state.pool, &account_id).await {
        Ok(true) => tracing::error!(session_id, account_id = %account_id, "account already had an active subscription; refund the duplicate"),
        Ok(false) => {}
        Err(e) => tracing::warn!("duplicate-subscription check failed: {e:#}"),
    }

    let steps = async {
        sqlx::query(
            "INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ($1, $2, $3) \
             ON CONFLICT (stripe_customer_id) DO UPDATE SET email = $2, account_id = $3",
        )
        .bind(&paid.stripe_customer_id)
        .bind(&paid.email)
        .bind(&account_id)
        .execute(&state.pool)
        .await
        .map_err(|e| retry("customer upsert", &e))?;
        attach_stripe_to_account(&state.pool, &account_id, &paid.stripe_customer_id)
            .await
            .map_err(|e| retry("stripe attach", &e))?;
        // The checkout session carries no period or trial, so the
        // subscription's status and period come from Stripe.
        let sub = state
            .stripe
            .retrieve_subscription(&paid.stripe_subscription_id)
            .await
            .map_err(|e| retry("subscription read", &e))?;
        sqlx::query(
            r#"
            INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status, current_period_end, cancel_at)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (stripe_subscription_id)
            DO UPDATE SET status = $3, current_period_end = COALESCE($4, subscriptions.current_period_end), cancel_at = $5, updated_at = now()
            "#,
        )
        .bind(&paid.stripe_subscription_id)
        .bind(&paid.stripe_customer_id)
        .bind(&sub.status)
        .bind(sub.period_end())
        .bind(sub.cancel_at())
        .execute(&state.pool)
        .await
        .map_err(|e| retry("subscription upsert", &e))?;
        state
            .virtues_api
            .credit(&crate::virtues_api_client::Credit {
                account_id: account_id.clone(),
                amount_micros: state.credit.renewal_micros,
                mode: "set",
                reference: Some(format!("account-checkout:{session_id}")),
            })
            .await
            .map_err(|e| retry("initial credit", &e))?;
        Ok::<(), FinalizeFail>(())
    }
    .await;
    if steps.is_err() {
        super::claim::release_session_claim(state, session_id).await;
    }
    steps
}

/// A paid session atlas cannot attach on its own. Says so plainly and gives
/// the reference support needs.
pub(crate) fn unbound_payment_page(session_id: &str) -> axum::response::Response {
    let reference: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(80)
        .collect();
    page(
        "We need to finish this by hand",
        &format!(
            "If you paid, your payment went through, but we couldn't attach it to your account \
             automatically. Email support@virtues.com with this reference and we'll attach it \
             or refund you: <code>{reference}</code>"
        ),
    )
}

// ─── shared ─────────────────────────────────────────────────────────────────

/// Mint-or-fetch the account for an email — the identity root since 0017.
///
/// Read-first: this runs on every authed linking call, and the upsert's
/// conflict arm is a WRITE (row version + row lock) even when nothing
/// changes — a per-request churn the plain SELECT avoids. The upsert only
/// runs on a genuine first sign-in (or the read/insert race, which the
/// conflict arm absorbs). No Stripe anywhere in it — that is the point.
pub(crate) async fn ensure_account(
    pool: &sqlx::PgPool,
    email: &str,
) -> Result<String, sqlx::Error> {
    if let Some(id) = sqlx::query_scalar::<_, String>(
        "SELECT account_id FROM accounts WHERE email = lower($1)",
    )
    .bind(email)
    .fetch_optional(pool)
    .await?
    {
        return Ok(id);
    }
    let candidate = super::claim::new_account_id();
    sqlx::query_scalar(
        r#"
        INSERT INTO accounts (account_id, email)
        VALUES ($1, lower($2))
        ON CONFLICT (email) DO UPDATE SET email = excluded.email
        RETURNING account_id
        "#,
    )
    .bind(&candidate)
    .bind(email)
    .fetch_one(pool)
    .await
}

/// First payment: attach the Stripe customer to the account, and heal
/// everything that was minted while the account was free. The `IS NULL`
/// guard keeps the first attachment: a re-subscribe under a new Stripe
/// customer leaves it alone, and subscriptions still resolve through
/// `customers`.
///
/// The healing matters as much as the attach: a box linked before payment
/// carries `box_key.stripe_customer_id = NULL`, so without this the
/// now-paying customer's box answers `no_subscription` on every billing door
/// until a manual re-link.
pub(crate) async fn attach_stripe_to_account(
    pool: &sqlx::PgPool,
    account_id: &str,
    stripe_customer_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE accounts SET stripe_customer_id = $1 \
         WHERE account_id = $2 AND stripe_customer_id IS NULL",
    )
    .bind(stripe_customer_id)
    .bind(account_id)
    .execute(pool)
    .await?;
    // Label the free-era keys with their customer so customer-keyed doors
    // (credits, settings, billing portal) resolve them.
    sqlx::query(
        "UPDATE box_key SET stripe_customer_id = $1 \
         WHERE account_id = $2 AND stripe_customer_id IS NULL",
    )
    .bind(stripe_customer_id)
    .bind(account_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// The Stripe statuses that give an account the service: paying, or in a
/// trial. Every entitlement check reads this list.
pub(crate) const ENTITLED_STATUSES: &[&str] = &["active", "trialing"];

/// Does any of this account's Stripe customers have an entitled subscription?
/// An owner who re-subscribed under a new customer has two; the account's
/// own `stripe_customer_id` keeps the first.
pub(crate) async fn account_is_entitled(
    pool: &sqlx::PgPool,
    account_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM subscriptions s \
         WHERE s.status = ANY($2) AND s.stripe_customer_id IN ( \
           SELECT stripe_customer_id FROM customers WHERE account_id = $1 \
           UNION SELECT stripe_customer_id FROM accounts \
             WHERE account_id = $1 AND stripe_customer_id IS NOT NULL))",
    )
    .bind(account_id)
    .bind(ENTITLED_STATUSES)
    .fetch_one(pool)
    .await
}

/// When Stripe next bills this account's entitled subscription, over the same
/// customers as [`account_is_entitled`]. `None` when there is no entitled
/// subscription, its period already ended, or it is set to end, so Billing
/// never shows a date in the past or a renewal that will not happen.
pub(crate) async fn account_renews_at(
    pool: &sqlx::PgPool,
    account_id: &str,
) -> Result<Option<chrono::DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<chrono::DateTime<Utc>>>(
        "SELECT MAX(s.current_period_end) FROM subscriptions s \
         WHERE s.status = ANY($2) AND s.current_period_end > now() AND s.cancel_at IS NULL \
           AND s.stripe_customer_id IN ( \
           SELECT stripe_customer_id FROM customers WHERE account_id = $1 \
           UNION SELECT stripe_customer_id FROM accounts \
             WHERE account_id = $1 AND stripe_customer_id IS NOT NULL)",
    )
    .bind(account_id)
    .bind(ENTITLED_STATUSES)
    .fetch_one(pool)
    .await
}


#[cfg(test)]
mod attach_tests {
    use super::attach_stripe_to_account;

    async fn account(pool: &sqlx::PgPool, id: &str, email: &str, customer: Option<&str>) {
        sqlx::query("INSERT INTO accounts (account_id, email, stripe_customer_id) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(email)
            .bind(customer)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO box_key (api_key_hash, account_id, stripe_customer_id) VALUES ($1, $2, $3)",
        )
        .bind(id.as_bytes())
        .bind(id)
        .bind(customer)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn customer_of(pool: &sqlx::PgPool, table: &str, id: &str) -> Option<String> {
        let sql = match table {
            "accounts" => "SELECT stripe_customer_id FROM accounts WHERE account_id = $1",
            _ => "SELECT stripe_customer_id FROM box_key WHERE account_id = $1",
        };
        sqlx::query_scalar(sql).bind(id).fetch_one(pool).await.unwrap()
    }

    /// The payment attaches to the account it was opened for and nowhere
    /// else: another account, paying or free, keeps its customer, its keys
    /// exactly as they were. Before the session stamp, the
    /// account came from the email typed at Stripe, so a payer could type
    /// another owner's address and land on their account.
    #[sqlx::test(migrations = "./migrations")]
    async fn first_payment_touches_only_its_own_account(pool: sqlx::PgPool) {
        account(&pool, "acct_payer", "payer@example.com", None).await;
        account(&pool, "acct_free", "free@example.com", None).await;
        account(&pool, "acct_paying", "paying@example.com", Some("cus_paying")).await;

        attach_stripe_to_account(&pool, "acct_payer", "cus_new").await.unwrap();

        for t in ["accounts", "box_key"] {
            assert_eq!(customer_of(&pool, t, "acct_payer").await.as_deref(), Some("cus_new"), "{t}");
            assert_eq!(customer_of(&pool, t, "acct_free").await, None, "{t}");
            assert_eq!(customer_of(&pool, t, "acct_paying").await.as_deref(), Some("cus_paying"), "{t}");
        }
    }

    /// A re-subscribe under a new Stripe customer keeps the first attachment.
    #[sqlx::test(migrations = "./migrations")]
    async fn keeps_an_existing_attachment(pool: sqlx::PgPool) {
        account(&pool, "acct_paying", "paying@example.com", Some("cus_first")).await;
        attach_stripe_to_account(&pool, "acct_paying", "cus_second").await.unwrap();
        assert_eq!(customer_of(&pool, "accounts", "acct_paying").await.as_deref(), Some("cus_first"));
    }
}

#[cfg(test)]
mod entitlement_tests {
    use super::{account_is_entitled, account_renews_at};

    /// An owner who re-subscribed under a second Stripe customer is entitled
    /// through it, even though the account's own customer is the first,
    /// cancelled one. Reading only that one would sell them a second plan.
    #[sqlx::test(migrations = "./migrations")]
    async fn any_active_customer_of_the_account_counts(pool: sqlx::PgPool) {
        for q in [
            "INSERT INTO accounts (account_id, email, stripe_customer_id) VALUES ('acct_a', 'owner@example.com', 'cus_first')",
            "INSERT INTO accounts (account_id, email) VALUES ('acct_b', 'other@example.com')",
            "INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ('cus_first', 'owner@example.com', 'acct_a')",
            "INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ('cus_second', 'owner@example.com', 'acct_a')",
            "INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status, current_period_end) VALUES ('sub_1', 'cus_first', 'canceled', now())",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        assert!(!account_is_entitled(&pool, "acct_a").await.unwrap());
        sqlx::query("INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status, current_period_end) VALUES ('sub_2', 'cus_second', 'active', now() + interval '30 days')")
            .execute(&pool)
            .await
            .unwrap();
        assert!(account_is_entitled(&pool, "acct_a").await.unwrap());
        assert!(!account_is_entitled(&pool, "acct_b").await.unwrap());
        // A trial gives the service too; a payment that failed does not.
        sqlx::query("UPDATE subscriptions SET status = 'trialing' WHERE stripe_subscription_id = 'sub_2'").execute(&pool).await.unwrap();
        assert!(account_is_entitled(&pool, "acct_a").await.unwrap());
        sqlx::query("UPDATE subscriptions SET status = 'past_due' WHERE stripe_subscription_id = 'sub_2'").execute(&pool).await.unwrap();
        assert!(!account_is_entitled(&pool, "acct_a").await.unwrap());
    }

    /// The renewal date is the active subscription's, never a cancelled one's
    /// or a period that already ended.
    #[sqlx::test(migrations = "./migrations")]
    async fn renews_when_the_active_subscription_does(pool: sqlx::PgPool) {
        for q in [
            "INSERT INTO accounts (account_id, email, stripe_customer_id) VALUES ('acct_a', 'owner@example.com', 'cus_first')",
            "INSERT INTO customers (stripe_customer_id, email, account_id) VALUES ('cus_first', 'owner@example.com', 'acct_a')",
            "INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status, current_period_end) VALUES ('sub_1', 'cus_first', 'canceled', now() + interval '300 days')",
            "INSERT INTO subscriptions (stripe_subscription_id, stripe_customer_id, status, current_period_end) VALUES ('sub_2', 'cus_first', 'active', now() - interval '1 day')",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        assert_eq!(account_renews_at(&pool, "acct_a").await.unwrap(), None);
        sqlx::query("UPDATE subscriptions SET current_period_end = now() + interval '30 days' WHERE stripe_subscription_id = 'sub_2'")
            .execute(&pool)
            .await
            .unwrap();
        let at = account_renews_at(&pool, "acct_a").await.unwrap().expect("an active subscription renews");
        assert_eq!((at - chrono::Utc::now()).num_days(), 29);
        assert_eq!(account_renews_at(&pool, "acct_none").await.unwrap(), None);
        // A subscription set to end does not renew, though it is still active.
        sqlx::query("UPDATE subscriptions SET cancel_at = current_period_end WHERE stripe_subscription_id = 'sub_2'").execute(&pool).await.unwrap();
        assert_eq!(account_renews_at(&pool, "acct_a").await.unwrap(), None);
    }
}
