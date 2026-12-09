//! Text to speech for the voice agent's greetings.
//!
//! A box asks for one short line spoken in one voice, and this service calls
//! the gateway's speech route with its key and returns the audio. The box
//! never holds the gateway key. Zero data retention is pinned into every call
//! (`providerOptions.gateway.zeroDataRetention`), as on the other routes: on
//! 2026-12-09 the gateway refused a pinned call to `openai/tts-1` (`zdr:
//! none`) with `no_zdr_providers_available`, and rendered one to
//! `spacexai/grok-tts`. A model the catalog does not list as a `zdr: all`
//! speech model is refused here before any call.
//!
//! Each call is charged the gateway's reported cost
//! (`providerMetadata.gateway.cost`), else the listed rate per character,
//! else [`UNLISTED_USD_PER_CHARACTER`].

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Json, Response},
    routing::post,
    Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use super::client_secret::err;
use crate::bearer_auth::BearerAuth;
use crate::catalog::GatewayModel;
use crate::entitlement;
use crate::AppState;

/// The gateway's speech route.
const SPEECH_PATH: &str = "/v4/ai/speech-model";

/// The longest line taken. A greeting is a few words; this route is not for
/// reading out replies.
const MAX_CHARACTERS: usize = 200;

/// What the audio comes back as. MP3 is small and plays on every phone.
const OUTPUT_FORMAT: &str = "mp3";

/// USD per character charged when the gateway reports no cost and the
/// catalog lists no rate. Above the listed rate of every `zdr: all` speech
/// model on 2026-12-09, so an unlisted model is never charged less.
const UNLISTED_USD_PER_CHARACTER: f64 = 0.0001;

pub fn router() -> Router<Arc<AppState>> {
    Router::new().route("/v1/voice/speech", post(speak))
}

#[derive(Deserialize)]
struct SpeechRequest {
    /// The box's Speech slot model.
    model: String,
    /// The line to say.
    text: String,
    /// One of the model's voices.
    voice: String,
}

async fn speak(
    State(state): State<Arc<AppState>>,
    BearerAuth(wallet): BearerAuth,
    Json(request): Json<SpeechRequest>,
) -> Response {
    let model = request.model.trim().to_string();
    let text = request.text.trim();
    let voice = request.voice.trim();
    let listed = state.catalog.get(&model);
    if let Err(message) = may_speak(&model, listed.as_ref(), state.catalog.is_cold()) {
        return err(StatusCode::BAD_REQUEST, "not_a_speech_model", &message);
    }
    if text.is_empty() || text.chars().count() > MAX_CHARACTERS {
        return err(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            &format!("`text` must be 1 to {MAX_CHARACTERS} characters"),
        );
    }
    if voice.is_empty() {
        return err(StatusCode::BAD_REQUEST, "invalid_request", "`voice` is required");
    }
    if wallet.balance_micros <= 0 {
        return err(StatusCode::PAYMENT_REQUIRED, "wallet_empty", "Wallet balance exhausted");
    }

    let upstream = state
        .http_client
        .post(format!("{}{SPEECH_PATH}", state.config.ai_gateway_url.trim_end_matches('/')))
        .bearer_auth(&state.config.ai_gateway_api_key)
        .header("ai-gateway-protocol-version", "0.0.1")
        .header("ai-speech-model-specification-version", "4")
        .header("ai-model-id", &model)
        .json(&speech_body(text, voice))
        .send()
        .await;
    let resp = match upstream {
        Ok(resp) => resp,
        Err(e) => return err(StatusCode::BAD_GATEWAY, "upstream_error", &e.to_string()),
    };
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let message = body.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
        tracing::warn!(%status, model, "the gateway refused a speech call: {message}");
        // A voice the model does not have is the box's mistake, and says so.
        return if status == StatusCode::NOT_FOUND && message.contains("Voice") {
            err(StatusCode::BAD_REQUEST, "unknown_voice", &format!("`{model}` has no voice called `{voice}`"))
        } else {
            err(StatusCode::BAD_GATEWAY, "upstream_error", "the gateway did not render the line")
        };
    }
    let Some(audio) = body.get("audio").and_then(Value::as_str).filter(|a| !a.is_empty()) else {
        return err(StatusCode::BAD_GATEWAY, "upstream_error", "the gateway answered without audio");
    };

    let cost = charge_micros(&body, listed.as_ref(), text);
    if let Err(e) = entitlement::settle(&state.db, &wallet.account_id, cost).await {
        tracing::warn!("speech settle failed (audio already rendered): {e:#}");
    }

    Json(json!({ "audio": audio, "format": OUTPUT_FORMAT })).into_response()
}

/// The speech request, zero retention pinned.
fn speech_body(text: &str, voice: &str) -> Value {
    json!({
        "text": text,
        "voice": voice,
        "outputFormat": OUTPUT_FORMAT,
        "providerOptions": { "gateway": { "zeroDataRetention": true } },
    })
}

/// Whether this model may be called, or the sentence saying why not. A listed
/// model must be a speech model whose every route is zero retention. With no
/// catalog at all the pin alone decides: the gateway refuses a pinned call to
/// a model that retains.
fn may_speak(model: &str, listed: Option<&GatewayModel>, catalog_is_cold: bool) -> Result<(), String> {
    let Some(listed) = listed else {
        return if catalog_is_cold && !model.is_empty() {
            Ok(())
        } else {
            Err(format!("`{model}` is not a model the gateway lists"))
        };
    };
    if listed.model_type.as_deref() != Some("speech") {
        return Err(format!("`{model}` is not a speech model"));
    }
    if listed.zdr.as_deref() != Some("all") {
        return Err(format!("`{model}` does not offer zero data retention on every route"));
    }
    Ok(())
}

/// What one line costs the wallet, in micros.
fn charge_micros(body: &Value, listed: Option<&GatewayModel>, text: &str) -> i64 {
    if let Some(reported) = super::ai::provider_metadata_cost_micros(body).filter(|m| *m > 0) {
        return reported;
    }
    let per_character = listed
        .and_then(|m| m.pricing.as_ref())
        .and_then(|p| p.speech_input_character_cost.as_ref())
        .and_then(|r| r.parse::<f64>().ok())
        .filter(|r| *r > 0.0)
        .unwrap_or(UNLISTED_USD_PER_CHARACTER);
    entitlement::usd_to_micros(per_character * text.chars().count() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(model_type: &str, zdr: Option<&str>, pricing: Value) -> GatewayModel {
        serde_json::from_value(json!({
            "id": "example/tts",
            "type": model_type,
            "zdr": zdr,
            "pricing": pricing,
        }))
        .expect("a catalog entry")
    }

    #[test]
    fn every_call_is_pinned_to_zero_retention() {
        let body = speech_body("Go ahead.", "Ara");
        assert_eq!(body["providerOptions"]["gateway"]["zeroDataRetention"], true);
        assert_eq!(body["voice"], "Ara");
        assert_eq!(body["outputFormat"], "mp3");
    }

    #[test]
    fn only_a_zero_retention_speech_model_is_called() {
        assert!(may_speak("example/tts", Some(&listed("speech", Some("all"), json!({}))), false).is_ok());
        for (refused, why) in [
            (listed("speech", Some("none"), json!({})), "retains on every route"),
            (listed("speech", Some("some"), json!({})), "retains on some routes"),
            (listed("speech", None, json!({})), "lists no retention"),
            (listed("realtime", Some("all"), json!({})), "is a realtime model"),
            (listed("language", Some("all"), json!({})), "is a chat model"),
        ] {
            assert!(may_speak("example/tts", Some(&refused), false).is_err(), "a model that {why}");
        }
    }

    #[test]
    fn an_unlisted_model_is_refused_unless_the_catalog_never_loaded() {
        assert!(may_speak("example/unheard-of", None, false).is_err());
        assert!(may_speak("example/unheard-of", None, true).is_ok());
        assert!(may_speak("", None, true).is_err());
    }

    /// The gateway's own figure wins; without it, the listed rate per
    /// character; without that, the unlisted rate. A zero is never free.
    #[test]
    fn a_line_is_charged_the_reported_cost_or_by_its_characters() {
        let priced = listed("speech", Some("all"), json!({ "speech_input_character_cost": "0.00002" }));
        let reported = json!({ "providerMetadata": { "gateway": { "cost": "0.0003" } } });
        assert_eq!(charge_micros(&reported, Some(&priced), "Go ahead."), entitlement::usd_to_micros(0.0003));

        let silent = json!({});
        assert_eq!(charge_micros(&silent, Some(&priced), "Go ahead."), entitlement::usd_to_micros(0.00002 * 9.0));

        let zero_reported = json!({ "providerMetadata": { "gateway": { "cost": 0 } } });
        assert_eq!(charge_micros(&zero_reported, Some(&priced), "Go ahead."), entitlement::usd_to_micros(0.00002 * 9.0));

        let unpriced = listed("speech", Some("all"), json!({ "speech_input_character_cost": "0" }));
        assert_eq!(charge_micros(&silent, Some(&unpriced), "Yes?"), entitlement::usd_to_micros(UNLISTED_USD_PER_CHARACTER * 4.0));
        assert_eq!(charge_micros(&silent, None, "Yes?"), entitlement::usd_to_micros(UNLISTED_USD_PER_CHARACTER * 4.0));
    }
}
