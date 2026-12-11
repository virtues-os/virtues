//! Tokens for live dictation in the chat composer.
//!
//! The composer's mic streams microphone audio from the browser to the Vercel
//! AI Gateway's transcription WebSocket and gets words back while the person
//! talks. The audio goes browser to gateway to the model's provider. It does
//! not pass through this service or the box. This route mints the credential
//! for one such stream: a single-use client secret that opens one
//! transcription connection for one model and expires in a minute if unused.
//! The gateway key stays here.
//!
//! Zero data retention is pinned into every token (`client_secret.rs`). On
//! 2026-12-03 a pinned token opened the two `zdr: all` models and could not
//! open an OpenAI or ElevenLabs realtime model, and a token minted without the
//! pin opened all of them. `pinned_token_cannot_open_a_retaining_model`
//! repeats that check against the live gateway.
//!
//! The stream is between the browser and the gateway, so this service never
//! learns how long a session ran. Each token is charged as
//! [`CHARGED_SECONDS`] of audio at the model's listed rate.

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

/// The gateway route kind a dictation token opens. A transcription model can
/// have more than one route, and this names the streaming one.
const ROUTE_KIND: &str = "transcription";

/// The gateway's streaming transcription route. The browser opens it as a
/// WebSocket with the model in the query, because a browser WebSocket cannot
/// set headers.
const STREAM_PATH: &str = "/v4/ai/transcription-model";

/// The catalog tag on a model that answers on [`STREAM_PATH`].
const STREAMING_TAG: &str = "websocket-transcription";

/// Seconds of audio charged for one token. A dictated message measured in the
/// composer runs well under this; a long one runs over, and the difference is
/// not billed.
const CHARGED_SECONDS: f64 = 30.0;

/// USD per second charged for a model the gateway lists no rate for. It is
/// above the listed rate of every `zdr: all` streaming model on 2026-12-03
/// ($0.000028), so an unlisted model is never charged less than a listed one.
const UNLISTED_RATE_USD_PER_SECOND: f64 = 0.0001;

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/dictation/token", post(mint_token))
}

#[derive(Deserialize)]
struct TokenRequest {
    /// The box's Dictation slot model.
    model: String,
}

async fn mint_token(
    State(state): State<Arc<AppState>>,
    BearerAuth(wallet): BearerAuth,
    Json(request): Json<TokenRequest>,
) -> Response {
    let model = request.model.trim().to_string();
    let listed = state.catalog.get(&model);
    if let Err(message) = may_dictate(&model, listed.as_ref(), state.catalog.is_cold()) {
        return err(StatusCode::BAD_REQUEST, "not_a_dictation_model", &message);
    }
    if wallet.balance_micros <= 0 {
        return err(StatusCode::PAYMENT_REQUIRED, "wallet_empty", "Wallet balance exhausted");
    }

    let minted = match mint(&state, &model, Some(ROUTE_KIND)).await {
        Ok(minted) => minted,
        Err(response) => return response,
    };

    let cost = charge_micros(listed.as_ref());
    if let Err(e) = entitlement::settle(&state.db, &wallet.account_id, cost).await {
        tracing::warn!("dictation settle failed (token already minted): {e:#}");
    }

    Json(json!({
        "token": minted.token,
        "url": stream_url(&state.config.ai_gateway_url, STREAM_PATH, &model),
        "expires_at": minted.expires_at,
    }))
    .into_response()
}

/// Whether a token may be minted for this model, or the sentence saying why
/// not. A listed model must be a streaming transcription model whose every
/// route is zero retention. With no catalog at all the pin alone decides: the
/// gateway refuses a pinned token on a model that retains.
fn may_dictate(model: &str, listed: Option<&GatewayModel>, catalog_is_cold: bool) -> Result<(), String> {
    let Some(listed) = listed else {
        return if catalog_is_cold && !model.is_empty() {
            Ok(())
        } else {
            Err(format!("`{model}` is not a model the gateway lists"))
        };
    };
    if listed.model_type.as_deref() != Some("transcription") || !listed.tags.iter().any(|t| t == STREAMING_TAG) {
        return Err(format!("`{model}` is not a streaming transcription model"));
    }
    if listed.zdr.as_deref() != Some("all") {
        return Err(format!("`{model}` does not offer zero data retention on every route"));
    }
    Ok(())
}

/// What one token costs the wallet, in micros.
fn charge_micros(listed: Option<&GatewayModel>) -> i64 {
    let rate = listed
        .and_then(|m| m.pricing.as_ref())
        .and_then(|p| p.transcription_duration_cost_per_second.as_ref())
        .and_then(|r| r.parse::<f64>().ok())
        .filter(|r| *r > 0.0)
        .unwrap_or(UNLISTED_RATE_USD_PER_SECOND);
    entitlement::usd_to_micros(rate * CHARGED_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::client_secret::{mint_body, MINT_PATH};
    use serde_json::Value;

    fn listed(model_type: &str, tags: &[&str], zdr: Option<&str>, rate: Option<&str>) -> GatewayModel {
        serde_json::from_value(json!({
            "id": "example/streaming-stt",
            "type": model_type,
            "tags": tags,
            "zdr": zdr,
            "pricing": { "transcription_duration_cost_per_second": rate },
        }))
        .expect("a catalog entry")
    }

    #[test]
    fn a_dictation_token_is_pinned_and_opens_the_transcription_route() {
        let body = mint_body("example/streaming-stt", Some(ROUTE_KIND));
        assert_eq!(body["routeKind"], "transcription");
        assert_eq!(body["providerOptions"]["gateway"]["zeroDataRetention"], true);
    }

    #[test]
    fn only_a_zero_retention_streaming_transcription_model_gets_a_token() {
        let ok = listed("transcription", &[STREAMING_TAG], Some("all"), None);
        assert!(may_dictate("example/streaming-stt", Some(&ok), false).is_ok());

        for (refused, why) in [
            (listed("transcription", &[STREAMING_TAG], Some("none"), None), "retains on every route"),
            (listed("transcription", &[STREAMING_TAG], Some("some"), None), "retains on some routes"),
            (listed("transcription", &[STREAMING_TAG], None, None), "lists no retention"),
            (listed("transcription", &[], Some("all"), None), "does not stream"),
            (listed("language", &[STREAMING_TAG], Some("all"), None), "is a chat model"),
        ] {
            assert!(may_dictate("example/streaming-stt", Some(&refused), false).is_err(), "a model that {why}");
        }
    }

    #[test]
    fn an_unlisted_model_is_refused_unless_the_catalog_never_loaded() {
        assert!(may_dictate("example/unheard-of", None, false).is_err());
        // With no catalog the gateway's own refusal of a pinned token stands in.
        assert!(may_dictate("example/unheard-of", None, true).is_ok());
        assert!(may_dictate("", None, true).is_err());
    }

    #[test]
    fn a_token_is_charged_at_the_listed_rate_or_the_unlisted_one() {
        let priced = listed("transcription", &[STREAMING_TAG], Some("all"), Some("0.000028"));
        assert_eq!(charge_micros(Some(&priced)), 840);
        let unpriced = listed("transcription", &[STREAMING_TAG], Some("all"), None);
        assert_eq!(charge_micros(Some(&unpriced)), 3000);
        // A zero rate would make dictation free; it is charged as unlisted.
        let zero = listed("transcription", &[STREAMING_TAG], Some("all"), Some("0"));
        assert_eq!(charge_micros(Some(&zero)), 3000);
        assert_eq!(charge_micros(None), 3000);
    }

    /// The pin is an undocumented field, so this asks the live gateway whether
    /// it still holds: a pinned token for a `zdr: none` model must not open a
    /// stream. Needs `AI_GATEWAY_API_KEY` and `DICTATION_RETAINING_MODEL` (a
    /// streaming transcription model the catalog lists as `zdr: none`).
    ///
    /// ```text
    /// cargo test -p virtues-api pinned_token_cannot_open_a_retaining_model -- --ignored
    /// ```
    #[tokio::test]
    #[ignore = "calls the live gateway"]
    async fn pinned_token_cannot_open_a_retaining_model() {
        let key = std::env::var("AI_GATEWAY_API_KEY").expect("AI_GATEWAY_API_KEY");
        let model = std::env::var("DICTATION_RETAINING_MODEL").expect("DICTATION_RETAINING_MODEL");
        let _ = rustls::crypto::ring::default_provider().install_default();
        // HTTP/1.1 only: the WebSocket upgrade does not exist in HTTP/2.
        let http = reqwest::Client::builder().http1_only().build().expect("client");
        let minted: Value = http
            .post(format!("https://ai-gateway.vercel.sh{MINT_PATH}"))
            .bearer_auth(&key)
            .json(&mint_body(&model, Some(ROUTE_KIND)))
            .send()
            .await
            .expect("mint request")
            .json()
            .await
            .expect("mint body");
        let token = minted["token"].as_str().expect("the gateway mints before it checks retention");
        // The gateway answered 400 here on 2026-12-03, and 101 for a
        // `zdr: all` model on the same kind of token.
        let handshake = http
            .get(format!("https://ai-gateway.vercel.sh{STREAM_PATH}"))
            .query(&[("ai-model-id", model.as_str())])
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
            .header("Sec-WebSocket-Protocol", format!("ai-gateway-transcription.v1, ai-gateway-auth.{token}"))
            .send()
            .await
            .expect("handshake");
        assert_ne!(handshake.status().as_u16(), 101, "a pinned token opened a retaining model");
    }
}
