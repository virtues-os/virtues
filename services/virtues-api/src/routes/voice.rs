//! Tokens for the voice agent: you talk to your assistant out loud.
//!
//! The phone or browser streams microphone audio to the Vercel AI Gateway's
//! realtime WebSocket and plays the model's voice as it comes back. The model
//! calls tools, and the device sends those calls to the box, which does the
//! work. The audio goes device to gateway to the model's provider. It does not
//! pass through this service or the box. This route mints the credential for
//! one session, with zero data retention pinned (`client_secret.rs`).
//!
//! The session runs between the device and the gateway, so this service never
//! learns how long it ran. Each token is charged as [`CHARGED_SECONDS`] of
//! session and [`CHARGED_MESSAGES`] client messages at the model's listed
//! rates. A session that runs longer is not billed for the difference.
//! `agents/plan/voice-agent-plan.md` (decision 8) holds what replaces this.

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Json, Response},
    routing::post,
    Router,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

use super::client_secret::{err, mint, stream_url};
use crate::bearer_auth::BearerAuth;
use crate::catalog::GatewayModel;
use crate::entitlement;
use crate::AppState;

/// The gateway's normalized realtime route. The model rides the query.
const STREAM_PATH: &str = "/v4/ai/realtime-model";

/// The catalog tags a voice model must carry: it answers on [`STREAM_PATH`]
/// and calls tools, which is how it reaches the box.
const REQUIRED_TAGS: [&str; 2] = ["websocket-realtime", "tool-use"];

/// Seconds of session charged for one token. A voice request with a reply
/// and one tool call ran about ten seconds in the 2026-12-09 probe; a
/// conversation of a few exchanges fits in this.
const CHARGED_SECONDS: f64 = 120.0;

/// Client messages charged for one token. The gateway does not count audio
/// chunks as messages (measured 2026-12-09); session updates, tool results
/// and response requests are what count, a few per exchange.
const CHARGED_MESSAGES: f64 = 10.0;

/// What a token is charged when the catalog lists no session rate. Set so
/// that an unlisted voice model is never charged less than the default one
/// at its listed rates for the same charge.
const UNLISTED_CHARGE_USD: f64 = 0.5;

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/voice/token", post(mint_token))
}

#[derive(Deserialize)]
struct TokenRequest {
    /// The box's Voice slot model.
    model: String,
}

async fn mint_token(
    State(state): State<Arc<AppState>>,
    BearerAuth(wallet): BearerAuth,
    Json(request): Json<TokenRequest>,
) -> Response {
    let model = request.model.trim().to_string();
    let listed = state.catalog.get(&model);
    if let Err(message) = may_talk(&model, listed.as_ref(), state.catalog.is_cold()) {
        return err(StatusCode::BAD_REQUEST, "not_a_voice_model", &message);
    }
    if wallet.balance_micros <= 0 {
        return err(StatusCode::PAYMENT_REQUIRED, "wallet_empty", "Wallet balance exhausted");
    }

    let minted = match mint(&state, &model, None).await {
        Ok(minted) => minted,
        Err(response) => return response,
    };

    let cost = charge_micros(listed.as_ref());
    if let Err(e) = entitlement::settle(&state.db, &wallet.account_id, cost).await {
        tracing::warn!("voice settle failed (token already minted): {e:#}");
    }

    Json(json!({
        "token": minted.token,
        "url": stream_url(&state.config.ai_gateway_url, STREAM_PATH, &model),
        "expires_at": minted.expires_at,
    }))
    .into_response()
}

/// Whether a token may be minted for this model, or the sentence saying why
/// not. A listed model must be a realtime model that calls tools and whose
/// every route is zero retention. With no catalog at all the pin alone
/// decides: the gateway refuses a pinned token on a model that retains.
fn may_talk(model: &str, listed: Option<&GatewayModel>, catalog_is_cold: bool) -> Result<(), String> {
    let Some(listed) = listed else {
        return if catalog_is_cold && !model.is_empty() {
            Ok(())
        } else {
            Err(format!("`{model}` is not a model the gateway lists"))
        };
    };
    if listed.model_type.as_deref() != Some("realtime") {
        return Err(format!("`{model}` is not a realtime model"));
    }
    if let Some(missing) = REQUIRED_TAGS.iter().find(|tag| !listed.tags.iter().any(|t| t == *tag)) {
        return Err(format!("`{model}` is not tagged `{missing}`"));
    }
    if listed.zdr.as_deref() != Some("all") {
        return Err(format!("`{model}` does not offer zero data retention on every route"));
    }
    Ok(())
}

/// What one token costs the wallet, in micros.
fn charge_micros(listed: Option<&GatewayModel>) -> i64 {
    let rate = |field: fn(&crate::catalog::GatewayPricing) -> Option<&String>| {
        listed
            .and_then(|m| m.pricing.as_ref())
            .and_then(field)
            .and_then(|r| r.parse::<f64>().ok())
    };
    let per_second = rate(|p| p.realtime_session_duration_cost_per_second.as_ref()).filter(|r| *r > 0.0);
    let per_message = rate(|p| p.realtime_client_message_cost.as_ref()).filter(|r| *r >= 0.0);
    let usd = match per_second {
        Some(per_second) => per_second * CHARGED_SECONDS + per_message.unwrap_or(0.0) * CHARGED_MESSAGES,
        None => UNLISTED_CHARGE_USD,
    };
    entitlement::usd_to_micros(usd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::client_secret::{mint_body, MINT_PATH};
    use serde_json::Value;

    fn listed(model_type: &str, tags: &[&str], zdr: Option<&str>, pricing: Value) -> GatewayModel {
        serde_json::from_value(json!({
            "id": "example/voice",
            "type": model_type,
            "tags": tags,
            "zdr": zdr,
            "pricing": pricing,
        }))
        .expect("a catalog entry")
    }

    #[test]
    fn only_a_zero_retention_realtime_model_that_calls_tools_gets_a_token() {
        let ok = listed("realtime", &REQUIRED_TAGS, Some("all"), json!({}));
        assert!(may_talk("example/voice", Some(&ok), false).is_ok());

        for (refused, why) in [
            (listed("realtime", &REQUIRED_TAGS, Some("none"), json!({})), "retains on every route"),
            (listed("realtime", &REQUIRED_TAGS, Some("some"), json!({})), "retains on some routes"),
            (listed("realtime", &REQUIRED_TAGS, None, json!({})), "lists no retention"),
            (listed("realtime", &["websocket-realtime"], Some("all"), json!({})), "cannot call tools"),
            (listed("realtime", &["tool-use"], Some("all"), json!({})), "has no realtime WebSocket"),
            (listed("transcription", &REQUIRED_TAGS, Some("all"), json!({})), "only transcribes"),
            (listed("language", &REQUIRED_TAGS, Some("all"), json!({})), "is a chat model"),
        ] {
            assert!(may_talk("example/voice", Some(&refused), false).is_err(), "a model that {why}");
        }
    }

    #[test]
    fn an_unlisted_model_is_refused_unless_the_catalog_never_loaded() {
        assert!(may_talk("example/unheard-of", None, false).is_err());
        assert!(may_talk("example/unheard-of", None, true).is_ok());
        assert!(may_talk("", None, true).is_err());
    }

    #[test]
    fn a_token_is_charged_for_a_block_of_session_and_messages() {
        let priced = listed(
            "realtime",
            &REQUIRED_TAGS,
            Some("all"),
            json!({ "realtime_session_duration_cost_per_second": "0.001", "realtime_client_message_cost": "0.002" }),
        );
        assert_eq!(charge_micros(Some(&priced)), entitlement::usd_to_micros(0.001 * 120.0 + 0.002 * 10.0));

        let seconds_only =
            listed("realtime", &REQUIRED_TAGS, Some("all"), json!({ "realtime_session_duration_cost_per_second": "0.001" }));
        assert_eq!(charge_micros(Some(&seconds_only)), entitlement::usd_to_micros(0.12));
    }

    /// A missing or zero session rate would make talking free; it is charged
    /// as unlisted instead.
    #[test]
    fn a_model_with_no_session_rate_is_charged_as_unlisted() {
        let unlisted = entitlement::usd_to_micros(UNLISTED_CHARGE_USD);
        let none = listed("realtime", &REQUIRED_TAGS, Some("all"), json!({}));
        assert_eq!(charge_micros(Some(&none)), unlisted);
        let zero =
            listed("realtime", &REQUIRED_TAGS, Some("all"), json!({ "realtime_session_duration_cost_per_second": "0" }));
        assert_eq!(charge_micros(Some(&zero)), unlisted);
        assert_eq!(charge_micros(None), unlisted);
    }

    /// The pin is an undocumented field, so this asks the live gateway whether
    /// it still holds for realtime tokens: a pinned token for a `zdr: none`
    /// realtime model must not open a session. Needs `AI_GATEWAY_API_KEY` and
    /// `VOICE_RETAINING_MODEL` (a realtime model the catalog lists as
    /// `zdr: none`).
    ///
    /// ```text
    /// cargo test -p virtues-api pinned_realtime_token_cannot_open_a_retaining_model -- --ignored
    /// ```
    #[tokio::test]
    #[ignore = "calls the live gateway"]
    async fn pinned_realtime_token_cannot_open_a_retaining_model() {
        let key = std::env::var("AI_GATEWAY_API_KEY").expect("AI_GATEWAY_API_KEY");
        let model = std::env::var("VOICE_RETAINING_MODEL").expect("VOICE_RETAINING_MODEL");
        let _ = rustls::crypto::ring::default_provider().install_default();
        // HTTP/1.1 only: the WebSocket upgrade does not exist in HTTP/2.
        let http = reqwest::Client::builder().http1_only().build().expect("client");
        let minted: Value = http
            .post(format!("https://ai-gateway.vercel.sh{MINT_PATH}"))
            .bearer_auth(&key)
            .json(&mint_body(&model, None))
            .send()
            .await
            .expect("mint request")
            .json()
            .await
            .expect("mint body");
        let token = minted["token"].as_str().expect("the gateway mints before it checks retention");
        // The gateway answered 400 here for `openai/gpt-realtime-2` on
        // 2026-12-09, and opened the session for an unpinned token.
        let handshake = http
            .get(format!("https://ai-gateway.vercel.sh{STREAM_PATH}"))
            .query(&[("ai-model-id", model.as_str())])
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
            .header("Sec-WebSocket-Protocol", format!("ai-gateway-realtime.v1, ai-gateway-auth.{token}"))
            .send()
            .await
            .expect("handshake");
        assert_ne!(handshake.status().as_u16(), 101, "a pinned token opened a retaining model");
    }
}
