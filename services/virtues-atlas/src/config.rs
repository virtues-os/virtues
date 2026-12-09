//! Configuration loaded from environment.
//!
//! Production secrets (Stripe keys, Privacy Pass private keys, internal
//! secret with virtues-api) live in env vars / KMS, never in source.

use anyhow::{anyhow, Result};

pub struct Config {
    pub port: u16,
    /// Postgres URL for Atlas's own database (NOT shared with virtues-api).
    pub database_url: String,
    /// URL of the virtues-api instance Atlas pushes entitlement updates to.
    pub virtues_api_url: String,
    /// Shared secret authenticating Atlas → virtues-api internal calls.
    pub virtues_api_internal_secret: String,
    /// Stripe secret API key (`sk_test_...` or `sk_live_...`). Used to
    /// create and retrieve subscription checkout sessions.
    pub stripe_secret_key: String,
    /// Stripe webhook signing secret (`whsec_...`). Used to verify the
    /// `Stripe-Signature` header on every webhook delivery.
    pub stripe_webhook_secret: String,
    /// Stripe Price ID (`price_...`) of the $30/mo plan. Used to create
    /// Checkout sessions in the device-link flow.
    pub stripe_price_id: String,
    /// Public base URL where Atlas is reachable by a customer's browser
    /// (e.g. `https://atlas.virtues.com`). Used to build the device-link
    /// verification URL and the Stripe success/cancel URLs.
    pub public_url: String,

    /// The iroh relay URL boxes home on and clients dial through, e.g.
    /// `https://relay.virtues.ch`. Empty → `/relay/config` returns 503.
    /// Env: `VIRTUES_RELAY_URL`.
    pub relay_url: String,

    /// Monthly allotment (micros USD) granted at each renewal. Default $20.
    pub renewal_micros: i64,
    /// Card fee taken out of top-up credit: basis points of the charge plus
    /// a fixed amount. Defaults 290 and $0.30, Stripe's standard card rate.
    pub card_fee_basis_points: i64,
    pub card_fee_fixed_micros: i64,
    /// Auto-top-up amount (micros USD). Default $20 (user-settable).
    pub auto_topup_micros: i64,
    /// Manual top-up min/max range (micros USD). Defaults $10–$50.
    pub topup_min_micros: i64,
    pub topup_max_micros: i64,
    /// Surface Stripe's "Add promotion code" field at Checkout AND accept
    /// `payment_status = "no_payment_required"` in `verify_and_claim_session`
    /// (so 100%-off coupons settle without a charge). Default false. Cap
    /// abuse in Stripe (max_redemptions + restrict_first_time_transactions
    /// + expires_at on every coupon); Stripe is the billing source of truth
    /// and enforces those atomically. Gate the two halves together —
    /// accepting free checkouts without showing the field is pointless, and
    /// showing the field without accepting free checkouts confuses UX (Checkout
    /// completes, then the done page refuses it).
    pub allow_promotion_codes: bool,

    /// Resend API key for the sign-in link email. Empty → the email is not
    /// sent. Env: RESEND_API_KEY.
    pub resend_api_key: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let port: u16 = std::env::var("VIRTUES_ATLAS_PORT")
            .unwrap_or_else(|_| "9100".to_string())
            .parse()
            .map_err(|e| anyhow!("invalid VIRTUES_ATLAS_PORT: {e}"))?;

        let database_url = std::env::var("VIRTUES_ATLAS_DATABASE_URL")
            .map_err(|_| anyhow!("VIRTUES_ATLAS_DATABASE_URL not set"))?;

        let virtues_api_url = std::env::var("VIRTUES_API_URL")
            .unwrap_or_else(|_| "http://localhost:9002".to_string());

        // Optional during early scaffolding. WS-7 makes this required once
        // Atlas actually starts pushing updates.
        let virtues_api_internal_secret =
            std::env::var("VIRTUES_API_INTERNAL_SECRET").unwrap_or_default();

        // Optional during scaffolding — required once a real Stripe
        // account is wired up. Webhook + /activate routes return 503 if
        // unset, leaving everything else working for local testing.
        let stripe_secret_key = std::env::var("STRIPE_SECRET_KEY").unwrap_or_default();
        let stripe_webhook_secret =
            std::env::var("STRIPE_WEBHOOK_SECRET").unwrap_or_default();
        // Optional during scaffolding — required for the device-link checkout
        // flow once a real Stripe account + plan are wired.
        let stripe_price_id = std::env::var("STRIPE_PRICE_ID").unwrap_or_default();
        let public_url = std::env::var("VIRTUES_ATLAS_PUBLIC_URL")
            .unwrap_or_else(|_| format!("http://localhost:{port}"));

        // iroh reach: which relay boxes home on. Empty → /relay/config → 503.
        let relay_url = std::env::var("VIRTUES_RELAY_URL").unwrap_or_default();

        // Wallet economics — linked prepaid model.
        //   * Monthly allotment: $20, reset at each renewal. The margin is the
        //     subscription price minus the allotment; usage is billed at cost
        //     (virtues-api entitlement.rs, markup 0).
        //   * Top-ups are credited net of the card fee, so a top-up never costs
        //     Virtues money and usage stays at cost. Top-up credit survives
        //     renewals (virtues-api migration 0014).
        //   * Auto-top-up: $20 default (user-settable), fires when wallet hits 0.
        //   * Manual top-up: $10–$50 user choice (atlas validates band).
        //   * Top-ups (add) are bounded by monthly_cap_micros — the Cursor-style
        //     user-settable MONTHLY ceiling that replaces the old daily cap.
        let renewal_micros = env_i64("RENEWAL_MICROS", 20_000_000);
        let card_fee_basis_points = env_i64("CARD_FEE_BASIS_POINTS", 290);
        let card_fee_fixed_micros = env_i64("CARD_FEE_FIXED_MICROS", 300_000);
        let auto_topup_micros = env_i64("AUTO_TOPUP_MICROS", 20_000_000); // $20 default
        let topup_min_micros = env_i64("TOPUP_MIN_MICROS", 10_000_000);
        let topup_max_micros = env_i64("TOPUP_MAX_MICROS", 50_000_000);

        let allow_promotion_codes = std::env::var("ATLAS_ALLOW_PROMOTION_CODES")
            .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE" | "yes"))
            .unwrap_or(false);

        let resend_api_key = std::env::var("RESEND_API_KEY").unwrap_or_default();

        Ok(Self {
            port,
            database_url,
            virtues_api_url,
            virtues_api_internal_secret,
            stripe_secret_key,
            stripe_webhook_secret,
            stripe_price_id,
            public_url,
            relay_url,
            renewal_micros,
            card_fee_basis_points,
            card_fee_fixed_micros,
            auto_topup_micros,
            topup_min_micros,
            topup_max_micros,
            allow_promotion_codes,
            resend_api_key,
        })
    }
}

fn env_i64(key: &str, default: i64) -> i64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
