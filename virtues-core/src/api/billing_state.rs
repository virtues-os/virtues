//! `GET /api/billing/state` — local billing-related state for the Billing UI.
//!
//! Returns the box's view of the money flow: whether auto-top-up is enabled,
//! whether the circuit breaker has tripped, whether a BYO provider key is
//! configured (and which provider), and when this server was set up, which
//! Billing uses to explain the higher AI cost of the first month. Does NOT
//! include wallet balance, monthly cap, or daily-cap progress — those live
//! in virtues-api and are read via its own endpoints. The UI assembles the
//! full Billing view from both.
//!
//! Also exposes `POST /api/billing/auto-topup` for the user to flip auto-
//! top-up on/off. Enabling also clears the breaker counter — by re-enabling,
//! the user is saying "I've fixed whatever was wrong with my card."
//!
//! The switch needs the app's owner proof (`api::owner_proof`), like the BYO
//! key save. Turning it on spends money on the owner's card and resets the
//! three-failure breaker, so a process on the owner's Mac must not be able to
//! do it through the app's loopback port.

use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;

use crate::api::owner_proof::OwnerProven;
use crate::middleware::auth::AuthUser;

#[derive(Debug, Serialize)]
pub struct BillingState {
    pub auto_topup: AutoTopupState,
    pub byo: ByoState,
    /// When the owner profile row was written. The first migration writes it,
    /// so it is when this server's database was created. A restored dump keeps
    /// the original date.
    pub server_created_at: String,
}

#[derive(Debug, Serialize)]
pub struct AutoTopupState {
    pub enabled: bool,
    /// Consecutive failed top-ups in the last 24h. Reaches 3 → breaker
    /// trips → `enabled` becomes false until the user re-enables.
    pub failures_24h: i32,
    /// When the breaker last tripped, if ever. UI shows "your card kept
    /// failing — top up manually or update your payment method on Stripe".
    pub disabled_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ByoState {
    pub configured: bool,
    /// Where AI actually goes. The summary line shows this host — it is the
    /// honest answer to "is BYO on, and to where", which `provider` never was.
    pub endpoint_url: Option<String>,
    /// Legacy label, present only on credentials saved before the provider
    /// picker was removed. Display fallback; never routing.
    pub provider: Option<String>,
    pub default_model: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AutoTopupRequest {
    pub enabled: bool,
}

/// A query failure is a 500 with the failing read named — never a default.
fn db_error(what: &str, e: sqlx::Error) -> axum::response::Response {
    tracing::error!(error = %e, "{what}: query failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": format!("{what}: query failed") })),
    )
        .into_response()
}

pub async fn state_handler(
    State(pool): State<PgPool>,
    _user: AuthUser,
) -> impl IntoResponse {
    // `?`-shaped, not `.ok()` + a default: the default this used to fall back
    // on was `enabled = true`, so a dead pool reported auto-top-up ON — the
    // one answer a billing page must never invent.
    type ProfileRow = (bool, i32, Option<chrono::DateTime<chrono::Utc>>, chrono::DateTime<chrono::Utc>);
    let row: Option<ProfileRow> = match sqlx::query_as(
        "SELECT auto_topup_enabled, auto_topup_failures_24h, auto_topup_disabled_at, created_at \
         FROM app_user_profile \
         WHERE id = '00000000-0000-0000-0000-000000000001'",
    )
    .fetch_optional(&pool)
    .await
    {
        Ok(row) => row,
        Err(e) => return db_error("billing state", e),
    };
    let Some((enabled, failures, disabled_at, server_created_at)) = row else {
        return db_error("billing state", sqlx::Error::RowNotFound);
    };

    // BYO status — same metadata fields the settings endpoint returns,
    // but inline so the UI doesn't need a second round-trip.
    let byo_row: Option<(serde_json::Value,)> = match sqlx::query_as(
        "SELECT metadata FROM credentials \
         WHERE kind = 'source' AND key = $1 AND status = 'active' \
         LIMIT 1",
    )
    .bind(crate::api::settings_byo::BYO_SOURCE_ID)
    .fetch_optional(&pool)
    .await
    {
        Ok(row) => row,
        Err(e) => return db_error("BYO state", e),
    };
    let byo = match byo_row {
        Some((meta,)) => ByoState {
            configured: true,
            endpoint_url: meta
                .get("endpoint_url")
                .and_then(|v| v.as_str())
                .map(String::from),
            provider: meta.get("provider").and_then(|v| v.as_str()).map(String::from),
            default_model: meta
                .get("default_model")
                .and_then(|v| v.as_str())
                .map(String::from),
        },
        None => ByoState {
            configured: false,
            endpoint_url: None,
            provider: None,
            default_model: None,
        },
    };

    (
        StatusCode::OK,
        Json(BillingState {
            auto_topup: AutoTopupState {
                enabled,
                failures_24h: failures,
                disabled_at: disabled_at.map(|d| d.to_rfc3339()),
            },
            byo,
            server_created_at: server_created_at.to_rfc3339(),
        }),
    )
        .into_response()
}

pub async fn set_auto_topup_handler(
    State(pool): State<PgPool>,
    OwnerProven(_user): OwnerProven,
    Json(req): Json<AutoTopupRequest>,
) -> impl IntoResponse {
    // Enabling auto-top-up also clears the breaker counter — by flipping
    // it back on, the user is asserting they've fixed the underlying
    // issue (declined card, etc). Disabling leaves the counter alone.
    let q = if req.enabled {
        "UPDATE app_user_profile \
         SET auto_topup_enabled = TRUE, \
             auto_topup_failures_24h = 0, \
             auto_topup_disabled_at = NULL \
         WHERE id = '00000000-0000-0000-0000-000000000001'"
    } else {
        "UPDATE app_user_profile \
         SET auto_topup_enabled = FALSE \
         WHERE id = '00000000-0000-0000-0000-000000000001'"
    };
    // For Changed lately: record only a real change. Unreadable, it is not recorded.
    let before: Option<bool> = match sqlx::query_scalar::<_, bool>("SELECT auto_topup_enabled FROM app_user_profile LIMIT 1")
        .fetch_one(&pool)
        .await
    {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!("changed lately: auto top-up unreadable before save: {e}");
            None
        }
    };
    // A failed write must say so: the page shows the switch in the state
    // the server answers with, and this is money.
    if let Err(e) = sqlx::query(q).execute(&pool).await {
        tracing::warn!("auto top-up not saved: {e}");
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error": "Your server couldn't save auto top-up. Try again."})),
        );
    }
    if before.is_some_and(|was| was != req.enabled) {
        crate::api::settings_changes::record(&pool, "auto-top-up", "auto_topup_enabled", &json!(!req.enabled), &json!(req.enabled)).await;
    }
    (StatusCode::OK, Json(json!({"ok": true, "enabled": req.enabled})))
}
