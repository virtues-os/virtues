//! The box's view of the model catalog — fetched from virtues-api, never
//! compiled in.
//!
//! virtues-api keeps a live mirror of the Vercel AI Gateway catalog (prices,
//! context windows, which ids actually exist) and serves the picker at
//! `GET /v1/ai/models` — every priced language model the gateway carries, with
//! the five slot models flagged `recommended: true` — together with the slot
//! map. This module caches that response and is the box's ONLY source of model
//! facts.
//!
//! # Slot resolution
//!
//!   1. the user's `app_assistant_profile` override — their choice always wins
//!   2. the slot map served here — so swapping the Lite model is a cloud
//!      change every box picks up within the refresh window, not a release
//!   3. `virtues_registry::models::default_model_for_slot` — the compiled floor,
//!      so a box that has never reached the cloud still boots with a model
//!
//! # Why not compile the prices in
//!
//! We did, and every one of them had rotted: Opus 3× over, GLM 4× over, image
//! generation 13× *under*, and two models in the picker that did not exist on
//! the gateway at all. Model ids churn faster than we ship boxes, and Vercel
//! publishes no deprecation notice. Never store a fact you can fetch.

use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::virtues_api::client::BearerClient;

/// The box refreshes 6-hourly. virtues-api itself polls the gateway hourly and
/// has already dropped anything that vanished, so this only bounds how long a
/// *box* lags a cloud-side model swap.
const REFRESH_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// While the cache has never been filled, retry much sooner. A fixed 6h
/// interval meant one failed boot fetch (cloud briefly unreachable, dev api
/// not yet listening) parked the picker on the 2-model compiled floor for a
/// quarter of a day.
const COLD_RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// One picker entry, as virtues-api derived it from the gateway. Every field
/// here is the gateway's, not ours. Prices are `None` only when virtues-api's
/// own catalog is cold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogModel {
    pub model_id: String,
    pub display_name: String,
    pub provider: String,
    pub sort_order: i32,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_tools: bool,
    #[serde(default)]
    pub supports_vision: bool,
    #[serde(default)]
    pub supports_pdf: bool,
    #[serde(default)]
    pub supports_audio: bool,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub input_cost_per_1k: Option<f64>,
    #[serde(default)]
    pub output_cost_per_1k: Option<f64>,
    /// `true` when this model fills one of our five slots — the entire set we
    /// vouch for. `false` for everything else the gateway carries, which is the
    /// BYO path: selectable, but its capability flags are the provider's own
    /// claim. The picker sections on this. Absent on older responses → `false`.
    #[serde(default)]
    pub recommended: bool,
    /// Zero-data-retention posture, the gateway's attestation about the
    /// endpoints that can serve this model: `"all"` | `"some"`
    /// (routing-dependent) | `"none"`. `None` is *unknown* — the compiled
    /// floor and older virtues-api responses — and must render blank, never
    /// as a claim in either direction.
    #[serde(default)]
    pub zdr: Option<String>,
    /// Same tri-state for "providers do not train on request data".
    #[serde(default)]
    pub no_training: Option<String>,
    /// Whether and how the model thinks, per the gateway's catalog. `None`
    /// is unknown (the compiled floor, or a proxy older than the field) and
    /// the completion helper treats unknown as "thinks, cannot be told not
    /// to", which is the reading that cannot lose an answer.
    #[serde(default)]
    pub reasoning: Option<virtues_registry::ReasoningFacts>,
}

/// Which model fills each slot, per the cloud. Ids only — the models
/// themselves are in `data`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "SlotMapWire")]
pub struct SlotMap {
    pub lite: String,
    pub standard: String,
    pub deep: String,
    pub image: String,
}

/// What a virtues-api of any age sends. One before the 2026-10-05 rename
/// sends `chat` and no `deep`; one after sends both spellings, because boxes
/// that predate the rename require `chat` and `coding`. Every slot is optional
/// so neither shape can fail the whole catalog parse — a missing slot takes
/// the compiled floor.
#[derive(Deserialize)]
struct SlotMapWire {
    lite: Option<String>,
    standard: Option<String>,
    chat: Option<String>,
    deep: Option<String>,
    image: Option<String>,
}

impl From<SlotMapWire> for SlotMap {
    fn from(w: SlotMapWire) -> Self {
        let floor = SlotMap::default();
        let pick = |v: Option<String>, floor: String| v.filter(|s| !s.trim().is_empty()).unwrap_or(floor);
        Self {
            lite: pick(w.lite, floor.lite),
            standard: pick(w.standard.or(w.chat), floor.standard),
            deep: pick(w.deep, floor.deep),
            image: pick(w.image, floor.image),
        }
    }
}

impl Default for SlotMap {
    /// The compiled floor. Used until the first successful fetch — a box with
    /// no cloud reach still has a working model for every slot.
    fn default() -> Self {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        Self {
            lite: default_model_for_slot(ModelSlot::Lite).to_string(),
            standard: default_model_for_slot(ModelSlot::Standard).to_string(),
            deep: default_model_for_slot(ModelSlot::Deep).to_string(),
            image: default_model_for_slot(ModelSlot::Image).to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogResponse {
    data: Vec<CatalogModel>,
    #[serde(default)]
    slots: Option<SlotMap>,
}

#[derive(Default)]
struct Snapshot {
    models: Vec<CatalogModel>,
    slots: SlotMap,
    fetched_at: Option<Instant>,
}

/// Process-wide cache. One box, one catalog.
static CACHE: std::sync::OnceLock<Arc<RwLock<Snapshot>>> = std::sync::OnceLock::new();

fn cache() -> &'static Arc<RwLock<Snapshot>> {
    CACHE.get_or_init(|| Arc::new(RwLock::new(Snapshot::default())))
}

/// The picker, as served by virtues-api. When we have never reached the cloud
/// this degrades to the five slot ids and nothing else.
///
/// That degradation is deliberate. We know which model we'd pick — that is the
/// compiled floor — but we know nothing else about it: no price, no context
/// window, no verified capabilities. Rendering the id with blank facts is
/// honest; rendering a hand-written description is how seven stale entries
/// survived four model generations. A blank beats a confident lie.
pub fn models() -> Vec<CatalogModel> {
    if let Ok(s) = cache().read() {
        if !s.models.is_empty() {
            return s.models.clone();
        }
    }
    use virtues_registry::models::{default_model_for_slot, ModelSlot};
    let standard = default_model_for_slot(ModelSlot::Standard);

    // The chat-facing slots only. Image and Omni are system slots — their
    // models are never picker options (Omni's is a Gemini 3 model, which 400s
    // on parallel tool calls and must not be offered for chat).
    let mut ids: Vec<String> = Vec::new();
    for slot in [ModelSlot::Standard, ModelSlot::Deep, ModelSlot::Lite] {
        let id = default_model_for_slot(slot).to_string();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }

    ids.into_iter()
        .enumerate()
        .map(|(i, id)| {
            // `provider/model` — the only structure we can rely on offline.
            let (provider, name) = id.split_once('/').unwrap_or(("", id.as_str()));
            CatalogModel {
                is_default: id == standard,
                display_name: name.to_string(),
                provider: provider.to_string(),
                sort_order: i as i32,
                model_id: id,
                // Unknown, every one of them. Not zero — unknown.
                context_window: 0,
                max_output_tokens: 0,
                supports_tools: false,
                supports_vision: false,
                supports_pdf: false,
                supports_audio: false,
                input_cost_per_1k: None,
                output_cost_per_1k: None,
                // These are the slot models, which is what `recommended` means.
                recommended: true,
                zdr: None,
                no_training: None,
                reasoning: None,
            }
        })
        .collect()
}

/// Whether and how a model thinks, per the catalog. `None` is unknown: the
/// compiled floor, or a proxy older than the field. The completion helper
/// reads unknown as "thinks, and cannot be told not to".
pub fn reasoning_facts(model_id: &str) -> Option<virtues_registry::ReasoningFacts> {
    cache()
        .read()
        .ok()?
        .models
        .iter()
        .find(|m| m.model_id == model_id)?
        .reasoning
        .clone()
}

/// Whether we have never seen a catalog — the picker is the compiled floor.
/// The UI uses this to say so instead of presenting two models as the world.
pub fn is_cold() -> bool {
    cache().read().map(|s| s.models.is_empty()).unwrap_or(true)
}

/// The slot map — cloud-served if we have it, compiled floor otherwise.
pub fn slots() -> SlotMap {
    cache()
        .read()
        .ok()
        .map(|s| s.slots.clone())
        .unwrap_or_default()
}

/// Resolve a slot to a model id. This is layer 2 of the resolution order — the
/// caller checks the user's override first.
pub fn model_for_slot(slot: virtues_registry::models::ModelSlot) -> String {
    use virtues_registry::models::{default_model_for_slot, ModelSlot};
    let s = slots();
    match slot {
        ModelSlot::Lite => s.lite,
        ModelSlot::Standard => s.standard,
        ModelSlot::Deep => s.deep,
        ModelSlot::Image => s.image,
        // Omni (audio transcription) is a fixed system model, not cloud- or
        // user-overridable — it must stay audio-capable — so it resolves from
        // the compiled registry floor rather than the cloud SlotMap.
        ModelSlot::Omni => default_model_for_slot(ModelSlot::Omni).to_string(),
        // Dictation is fixed the same way: it must stay a streaming
        // transcription model with zero retention on every route.
        ModelSlot::Dictation => default_model_for_slot(ModelSlot::Dictation).to_string(),
        // Voice too: it must stay a realtime model that calls tools, with
        // zero retention on every route.
        ModelSlot::Voice => default_model_for_slot(ModelSlot::Voice).to_string(),
        // Speech as well: it must speak the Voice slot's voices, with zero
        // retention on every route.
        ModelSlot::Speech => default_model_for_slot(ModelSlot::Speech).to_string(),
    }
}

/// Which slot, if any, currently resolves to this model id — the inverse of
/// [`model_for_slot`].
///
/// Exists for the BYO fork. A model id is an *address on a specific gateway*,
/// not a name: `spacexai/grok-4.5` is where our gateway keeps the Standard model, and
/// means nothing on someone else's. Callers build bodies with our address, so
/// the fork has to turn it back into the role it stands for before it can look
/// up the user's address for that role.
///
/// `None` when the id is not a slot default — which is the case for a user who
/// pinned an arbitrary model from the picker. Nothing to translate then: their
/// choice is passed through, and a route that does not carry it fails loudly.
pub fn slot_for_model(model_id: &str) -> Option<virtues_registry::models::ModelSlot> {
    use virtues_registry::models::ModelSlot;
    ModelSlot::all()
        .into_iter()
        .find(|slot| model_for_slot(*slot) == model_id)
}

/// Whether a model can read images, per the live catalog. `None` when we are
/// cold or the model is unknown.
///
/// `None` is not `false`, for the same reason `pricing` refuses to answer zero.
/// The compiled floor sets every capability flag to `false` because it knows
/// nothing, and a caller that reads that as a real "no" would silently
/// downgrade a vision-capable model on any box that has not reached the cloud
/// yet. Callers must distinguish "cannot" from "do not know" and say which.
pub fn supports_vision(model_id: &str) -> Option<bool> {
    let snap = cache().read().ok()?;
    if snap.models.is_empty() {
        return None;
    }
    let m = snap.models.iter().find(|m| m.model_id == model_id)?;
    Some(m.supports_vision)
}

/// `(input_per_1k, output_per_1k)` from the live catalog, or None when we are
/// cold or the model is unknown. Callers must NOT substitute zero.
pub fn pricing(model_id: &str) -> Option<(f64, f64)> {
    let snap = cache().read().ok()?;
    let m = snap.models.iter().find(|m| m.model_id == model_id)?;
    Some((m.input_cost_per_1k?, m.output_cost_per_1k?))
}

async fn fetch(pool: &PgPool) -> crate::Result<CatalogResponse> {
    let client = BearerClient::from_env(pool.clone());
    // Public on purpose: `get_json` refuses to send at all when the box is
    // unlinked, and an unlinked box still deserves the catalog — the route
    // serves public data and never charges.
    let resp = client.get_json_public("/v1/ai/models").await?;
    if resp.status != 200 {
        return Err(crate::Error::Configuration(format!(
            "model catalog: HTTP {}",
            resp.status
        )));
    }
    serde_json::from_value(resp.body)
        .map_err(|e| crate::Error::Configuration(format!("model catalog parse: {e}")))
}

fn store(resp: CatalogResponse) {
    if let Ok(mut guard) = cache().write() {
        guard.models = resp.data;
        if let Some(s) = resp.slots {
            guard.slots = s;
        }
        guard.fetched_at = Some(Instant::now());
    }
}

/// Boot-time fetch, then refresh — 6-hourly once warm, every 5 minutes while
/// cold, so a bad first minute doesn't cost a quarter-day of the floor list.
///
/// A failed fetch is never fatal and never clears the cache: an unreachable
/// cloud must not empty the model picker. The box keeps the last snapshot it
/// saw, and falls back to the compiled registry list only if it has never seen
/// one at all.
pub fn spawn(pool: PgPool) {
    tokio::spawn(async move {
        loop {
            match fetch(&pool).await {
                Ok(resp) => {
                    tracing::debug!(count = resp.data.len(), "model catalog refreshed");
                    store(resp);
                }
                Err(e) => tracing::warn!(
                    "model catalog fetch failed: {e} — keeping last snapshot \
                     (picker falls back to the compiled list if we've never fetched)"
                ),
            }
            let delay = if is_cold() { COLD_RETRY_INTERVAL } else { REFRESH_INTERVAL };
            tokio::time::sleep(delay).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_cache_still_yields_a_picker_and_every_slot() {
        // A box that has never reached the cloud must still be usable.
        assert!(!models().is_empty());
        let s = slots();
        assert!(!s.standard.is_empty() && !s.lite.is_empty());
        assert!(!s.deep.is_empty() && !s.image.is_empty());
    }

    /// The slot map crosses a version boundary in both directions: a cloud
    /// that predates the Standard/Deep rename sends `chat` and `coding`, and
    /// one after it sends both spellings. Neither may fail the catalog parse,
    /// and an absent slot takes the compiled floor rather than an empty id.
    #[test]
    fn slot_maps_from_either_side_of_the_rename_parse() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let old: SlotMap = serde_json::from_value(serde_json::json!({
            "chat": "x/standard", "lite": "x/lite", "coding": "x/coding", "image": "x/image"
        }))
        .expect("pre-rename shape parses");
        assert_eq!(old.standard, "x/standard");
        assert_eq!(old.deep, default_model_for_slot(ModelSlot::Deep));

        let both: SlotMap = serde_json::from_value(serde_json::json!({
            "chat": "x/old", "standard": "x/standard", "deep": "x/deep",
            "lite": "x/lite", "coding": "x/old", "image": "x/image"
        }))
        .expect("transitional shape parses");
        assert_eq!((both.standard.as_str(), both.deep.as_str()), ("x/standard", "x/deep"));

        let empty: SlotMap = serde_json::from_value(serde_json::json!({ "standard": "" })).unwrap();
        assert_eq!(empty.standard, default_model_for_slot(ModelSlot::Standard));
    }

    /// A virtues-api that predates the retention fields must still parse —
    /// and the absence must read as unknown, not as "none".
    #[test]
    fn responses_without_retention_fields_parse_as_unknown() {
        let json = serde_json::json!({
            "model_id": "example/model",
            "display_name": "Model",
            "provider": "Example",
            "sort_order": 0,
            "context_window": 0,
            "max_output_tokens": 0,
            "supports_tools": false
        });
        let m: CatalogModel = serde_json::from_value(json).expect("older response parses");
        assert!(m.zdr.is_none() && m.no_training.is_none());
    }

    #[test]
    fn cold_cache_reports_no_pricing_rather_than_zero() {
        // Zero would be a free-money bug on the usage tab; None renders blank.
        assert!(pricing("anthropic/claude-opus-4.8").is_none());
        assert!(models().iter().all(|m| m.input_cost_per_1k.is_none()));
    }
}

/// Live check of the one fact the tool-attachment path depends on.
///   cargo test -p virtues --lib api::model_catalog::live -- --ignored --nocapture
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn the_standard_slot_model_can_actually_read_images() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://virtues:virtues@localhost:5432/virtues".to_string());
        let pool = PgPool::connect(&url).await.expect("dev database");

        let resp = match fetch(&pool).await {
            Ok(r) => r,
            Err(e) => {
                println!("catalog unreachable ({e}) — cannot verify the vision gate here");
                return;
            }
        };
        println!("catalog: {} models", resp.data.len());
        store(resp);

        let chat = model_for_slot(virtues_registry::models::ModelSlot::Standard);
        println!("standard slot: {chat}");
        for m in models() {
            println!(
                "  {:<45} vision={:<5} pdf={:<5} audio={:<5} tools={}",
                m.model_id, m.supports_vision, m.supports_pdf, m.supports_audio, m.supports_tools
            );
        }

        match supports_vision(&chat) {
            Some(true) => println!("\nOK: read_asset attachments will reach the model"),
            Some(false) => panic!("standard slot {chat} cannot read images — read_asset is inert"),
            None => panic!("standard slot {chat} is absent from the catalog — gate reads as cannot"),
        }
    }
}
