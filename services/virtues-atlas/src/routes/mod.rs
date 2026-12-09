use axum::Router;
use sqlx::PgPool;

use crate::stripe_api::StripeClient;
use crate::virtues_api_client::VirtuesApiClient;

mod account;
mod account_delete;
mod billing_checkout;
mod billing_portal;
mod entitlement;
mod claim;
mod credits;
mod diag;
mod health;
mod link;
mod relay;
mod servers;
mod settings;
mod start_with;
mod webhooks;

/// Credit/pricing amounts (renewal + top-up bands).
#[derive(Clone, Copy)]
pub struct CreditPolicy {
    /// Monthly allotment. Default $20. Env: RENEWAL_MICROS.
    pub renewal_micros: i64,
    /// Card fee taken out of top-up credit. Defaults 290 bp + $0.30.
    /// Env: CARD_FEE_BASIS_POINTS, CARD_FEE_FIXED_MICROS.
    pub card_fee_basis_points: i64,
    pub card_fee_fixed_micros: i64,
    /// Auto-top-up amount (fixed). Default $20. Env: AUTO_TOPUP_MICROS.
    pub auto_topup_micros: i64,
    /// Manual top-up minimum. Default $10. Env: TOPUP_MIN_MICROS.
    pub topup_min_micros: i64,
    /// Manual top-up maximum. Default $50. Env: TOPUP_MAX_MICROS.
    pub topup_max_micros: i64,
}

/// Relay control-plane params for the iroh reach layer. See `routes::relay`.
#[derive(Clone)]
pub struct RelayPolicy {
    /// The relay URL boxes home on and clients dial through, e.g.
    /// `https://relay.virtues.ch`. Empty → `/relay/config` returns 503.
    pub relay_url: String,
}

/// Shared route state for atlas.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub virtues_api: VirtuesApiClient,
    pub stripe: StripeClient,
    pub stripe_webhook_secret: String,
    /// Stripe Price ID for the device-link Checkout flow.
    pub stripe_price_id: String,
    /// Public base URL Atlas is reachable at (for building link/checkout URLs).
    pub public_url: String,
    pub credit: CreditPolicy,
    pub relay: RelayPolicy,
    /// Resend API key for transactional email (the sign-in link email).
    /// Empty → email sends are skipped. See `Config::resend_api_key`.
    pub resend_api_key: String,
    /// Staging escape hatch — surface promo-code field at Checkout AND accept
    /// `no_payment_required` in finalize. Off in prod. See `Config::allow_promotion_codes`.
    pub allow_promotion_codes: bool,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(account::router())
        .merge(account_delete::router())
        .merge(health::router())
        .merge(link::router())
        .merge(credits::router())
        .merge(relay::router())
        .merge(billing_checkout::router())
        .merge(servers::router())
        .merge(billing_portal::router())
        .merge(entitlement::router())
        .merge(settings::router())
        .merge(start_with::router())
        .merge(webhooks::router())
        .merge(diag::router())
}
