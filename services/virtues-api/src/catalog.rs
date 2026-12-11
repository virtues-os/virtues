//! The model catalog — fetched, never mirrored.
//!
//! Vercel AI Gateway publishes its full catalog at `GET /v1/models`: every
//! model that exists, with pricing, context window, and modality. It is
//! unauthenticated and CDN-cached. We fetch it on boot and hourly, and that is
//! the ONLY place model facts come from.
//!
//! # Why this exists
//!
//! We used to keep a hand-written copy of this data in `virtues-registry`.
//! Every entry in it had drifted:
//!
//!   claude-opus-4.8      we said $15/$75 per M   really $5/$25      (3× over)
//!   glm-4.7-flash        we said $0.30/$1.00     really $0.07/$0.40 (4× over)
//!   gemini-3-pro-image   we had no entry at all  really $2/$12      (13× UNDER)
//!   google/gemini-3-pro  in our picker           does not exist     (404s)
//!   openai/gpt-5.1       in our picker           never existed      (404s)
//!
//! The two phantoms are the important ones: Vercel publishes **no deprecation
//! notice and no sunset field** — a model id can simply stop working (Cohere's
//! Command R/R+ vanished exactly this way). Nothing checked, so nothing knew.
//!
//! `store()` enforces `slots ⊆ catalog` on every refresh: a *slot default* that
//! disappears from the gateway is logged loudly, because that one is an outage
//! — it's the model we pick on the user's behalf. Picker entries need no such
//! check; the picker is the gateway's own list, so a model that vanishes simply
//! stops being listed.
//!
//! # Cadence
//!
//! Hourly. Vercel documents no rate limit and no recommended cadence, but their
//! own AI SDK defaults to re-fetching this every **5 minutes**
//! (`metadataCacheRefreshMillis`), so hourly is 12× more conservative than
//! their own client — and it costs one unauthenticated GET per hour from one
//! process, not per box.
//!
//! # Staleness
//!
//! A failed refresh keeps the last known-good snapshot — a gateway blip must
//! not empty the picker. Only a cold start with no successful fetch leaves us
//! empty, and we serve an empty picker for it rather than a compiled stand-in:
//! slots still resolve from the compiled floor, so "Virtues default" keeps
//! working, and billing is unaffected because `usage.cost` rides every response.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::Deserialize;

/// Vercel's own SDK default is 5 minutes; hourly is deliberately conservative
/// and matches the `sweeper` interval.
const REFRESH_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// One model as the gateway describes it. We deserialize only what we use — the
/// gateway sends far more (tiered pricing, cache read/write rates, per-image
/// and per-second rates for other modalities) and adds more over time, which
/// must never break the parse.
#[derive(Debug, Clone, Deserialize)]
pub struct GatewayModel {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub owned_by: Option<String>,
    #[serde(default)]
    pub context_window: Option<i64>,
    #[serde(default)]
    pub max_tokens: Option<i64>,
    /// `language` | `embedding` | `image` | `reranking` | `speech` | …
    #[serde(default, rename = "type")]
    pub model_type: Option<String>,
    #[serde(default)]
    pub pricing: Option<GatewayPricing>,
    /// Free-form capability tags, e.g. `tool-use`, `reasoning`, `vision`,
    /// `file-input`. The gateway's own declaration — informative, not gospel.
    /// It describes the model, not the OpenAI-compat shim we reach it through,
    /// and those have diverged before (Gemini 3 tagged `tool-use` while 400ing
    /// on parallel calls). Good enough for the BYO tier; slot models get
    /// verified for real — see `virtues::tools::slot_model_smoke`.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub modalities: Option<GatewayModalities>,
    /// e.g. `tools`, `tool_choice`, `reasoning`. A second signal for tool use.
    #[serde(default)]
    pub supported_parameters: Vec<String>,
    /// Zero-data-retention posture across the endpoints that can serve this
    /// model: `"all"` (every route is ZDR), `"some"` (depends on which
    /// endpoint the gateway picks per request), `"none"`. The gateway's
    /// attestation about its providers, passed through verbatim — only
    /// `"all"` is a promise a model-level badge can honestly make.
    #[serde(default)]
    pub zdr: Option<String>,
    /// Same tri-state for "providers do not train on request data".
    #[serde(default)]
    pub no_training: Option<String>,
    /// The gateway's reasoning controls: `[{type: toggle}, {type: effort,
    /// values: [...]}, {type: budget_tokens, min, max}]`. Absent means the
    /// catalog does not specify the controls, not that the model cannot
    /// reason. Read live on 2026-09-08: Sonnet 5 and Fable 5 list toggle +
    /// effort, glm-4.7-flash toggle only, gemini-3-flash effort only.
    #[serde(default)]
    pub reasoning_options: Vec<ReasoningOption>,
}

/// One entry of a model's `reasoning_options`. Kept loose (a `type` string
/// plus every field any kind carries) so a control the gateway adds later
/// cannot break the whole catalog parse.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReasoningOption {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub values: Vec<String>,
    #[serde(default)]
    pub min: Option<u64>,
    #[serde(default)]
    pub max: Option<u64>,
}

/// Input/output modality lists as the gateway reports them (`text`, `image`,
/// `pdf`, `audio`, …). We read `input` to derive vision/pdf/audio support.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GatewayModalities {
    #[serde(default)]
    pub input: Vec<String>,
    #[serde(default)]
    pub output: Vec<String>,
}

impl GatewayModel {
    fn input_modalities(&self) -> &[String] {
        self.modalities
            .as_ref()
            .map(|m| m.input.as_slice())
            .unwrap_or(&[])
    }
    fn is_language(&self) -> bool {
        self.model_type.as_deref() == Some("language")
    }
    /// Gateway-declared tool support: a `tool-use` tag OR a `tools` parameter.
    fn supports_tools(&self) -> bool {
        self.tags.iter().any(|t| t == "tool-use")
            || self.supported_parameters.iter().any(|p| p == "tools")
    }
    fn supports_vision(&self) -> bool {
        self.input_modalities().iter().any(|m| m == "image")
    }
    fn supports_pdf(&self) -> bool {
        self.input_modalities().iter().any(|m| m == "pdf")
    }
    fn supports_audio(&self) -> bool {
        self.input_modalities().iter().any(|m| m == "audio")
    }
    fn display_name(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.id.clone())
    }
    /// The catalog's `owned_by`, falling back to the id's creator prefix.
    fn owner(&self) -> String {
        self.owned_by
            .clone()
            .or_else(|| self.id.split('/').next().map(str::to_string))
            .unwrap_or_default()
    }
    /// What the gateway says about this model's thinking, in the shape the
    /// box's completion helper reads. A claim, not a measurement: the
    /// catalog lists a toggle for Claude Fable 5, which the gateway's docs
    /// say cannot turn thinking off. Good enough to decide what to ask for;
    /// never enough to justify an output ceiling.
    fn reasoning_facts(&self) -> virtues_registry::ReasoningFacts {
        let thinks = self.tags.iter().any(|t| t == "reasoning") || !self.reasoning_options.is_empty();
        let can_disable = self.reasoning_options.iter().any(|o| o.kind == "toggle");
        let effort_values = self
            .reasoning_options
            .iter()
            .find(|o| o.kind == "effort")
            .map(|o| o.values.clone())
            .unwrap_or_default();
        virtues_registry::ReasoningFacts {
            thinks,
            can_disable,
            effort_values,
            display_options: if thinks {
                display_options_for(&self.owner())
            } else {
                serde_json::json!({})
            },
        }
    }
    /// A presentable provider label from `owned_by`, with the handful of
    /// lowercase/opaque slugs mapped to how the provider brands itself.
    fn provider_label(&self) -> String {
        let raw = self
            .owned_by
            .clone()
            .or_else(|| self.id.split('/').next().map(str::to_string))
            .unwrap_or_default();
        match raw.as_str() {
            "xai" => "xAI".to_string(),
            "zai" => "Z.AI".to_string(),
            "openai" => "OpenAI".to_string(),
            "moonshotai" => "Moonshot AI".to_string(),
            "deepseek" => "DeepSeek".to_string(),
            "" => "Other".to_string(),
            other => {
                let mut c = other.chars();
                match c.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    None => other.to_string(),
                }
            }
        }
    }
}

/// Gateway pricing is **per token**, and arrives as **strings** (e.g.
/// `"0.00000012"`) to dodge float-precision games. Everything downstream speaks
/// per-1K, so `per_1k()` is the single conversion point.
#[derive(Debug, Clone, Deserialize)]
pub struct GatewayPricing {
    #[serde(default)]
    pub input: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    /// USD per second of audio, for a transcription model billed by
    /// duration. The gateway lists none for some of them.
    #[serde(default)]
    pub transcription_duration_cost_per_second: Option<String>,
    /// USD per second of an open session, for a realtime model billed by
    /// how long the session runs.
    #[serde(default)]
    pub realtime_session_duration_cost_per_second: Option<String>,
    /// USD per client message on a realtime session. Audio chunks are not
    /// counted as messages (measured 2026-12-09).
    #[serde(default)]
    pub realtime_client_message_cost: Option<String>,
    /// USD per character of text, for a speech model.
    #[serde(default)]
    pub speech_input_character_cost: Option<String>,
}

impl GatewayPricing {
    /// `(input_cost_per_1k, output_cost_per_1k)` USD, or None if the gateway
    /// gave us nothing usable — in which case the caller must fall back. Never
    /// assume zero; that's a free-money bug.
    fn per_1k(&self) -> Option<(f64, f64)> {
        let input: f64 = self.input.as_ref()?.parse().ok()?;
        let output: f64 = self.output.as_ref()?.parse().ok()?;
        Some((input * 1000.0, output * 1000.0))
    }
}

#[derive(Debug, Deserialize)]
struct CatalogResponse {
    data: Vec<GatewayModel>,
}

/// Live model facts, shared across the process. Cheap to clone; reads are an
/// uncontended RwLock read and happen on the billing path.
#[derive(Clone, Default)]
pub struct Catalog {
    inner: Arc<RwLock<HashMap<String, GatewayModel>>>,
}

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pricing as `(input_per_1k, output_per_1k)`, or `None` when the catalog
    /// is cold or the model is unknown. Callers must NOT substitute a guess —
    /// serve the call unbilled and log it. See `providers::calculate_cost`.
    pub fn pricing(&self, model_id: &str) -> Option<(f64, f64)> {
        let guard = self.inner.read().ok()?;
        guard.get(model_id)?.pricing.as_ref()?.per_1k()
    }

    pub fn get(&self, model_id: &str) -> Option<GatewayModel> {
        self.inner.read().ok()?.get(model_id).cloned()
    }

    /// Should we ask the gateway to enforce zero data retention for this call?
    ///
    /// Yes for everything except the models the gateway says have no ZDR route
    /// at all (`zdr: "none"`), which would fail closed with
    /// `no_zdr_providers_available` rather than answer. So a `some` model — one
    /// whose retention depends on which endpoint the gateway picks — is pinned
    /// to its ZDR endpoints here rather than left to chance, and an `all` model
    /// is unaffected.
    ///
    /// This is deliberately NOT a user setting. A global "ZDR off" switch would
    /// silently downgrade every background job — bookmark extraction,
    /// summaries, search queries — for as long as it stayed flipped, in service
    /// of one deliberate model choice. Instead the choice IS the scope: pick a
    /// no-ZDR model for a slot and only that slot's calls go unenforced, which
    /// the catalog UI states plainly at the moment of picking.
    ///
    /// An unknown id enforces. The catalog refreshes hourly, so "unknown" means
    /// a typo or a model newer than our last refresh; a loud 400 is the right
    /// answer to both, and strictly better than quietly shipping a user's
    /// record to an endpoint we cannot vouch for.
    pub fn enforce_zdr(&self, model_id: &str) -> bool {
        match self.get(model_id) {
            Some(m) => m.zdr.as_deref() != Some("none"),
            None => true,
        }
    }

    pub fn is_cold(&self) -> bool {
        self.inner.read().map(|g| g.is_empty()).unwrap_or(true)
    }

    /// The picker: every priced language model the gateway currently carries.
    ///
    /// This IS the gateway's list — we do not edit it, reorder it by taste, or
    /// hand-describe entries in it. Display name, provider, context window, max
    /// output, and all four capability flags are derived from what the gateway
    /// reports, for every model equally.
    ///
    /// Two flags are ours, and both are *derived* rather than stored:
    ///   - `recommended` — this model fills one of our five slots. That is the
    ///     entire vouching surface. Everything else is the BYO path: the user
    ///     picked it, the gateway's capability tags are the provider's own
    ///     claim, and some will misbehave through the OpenAI-compat shim
    ///     (Gemini 3 advertises tool use and 400s on parallel calls).
    ///   - `is_default` — this model fills the Standard slot.
    ///
    /// Priced-only on purpose: a model whose price we can't read cannot be
    /// billed honestly, so it is not offered. Empty when the catalog is cold —
    /// slots still resolve from the compiled floor, so "Virtues default" keeps
    /// working while the picker fills in on the next refresh (≤1h).
    pub fn picker(&self) -> Vec<CuratedModel> {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};

        // Only the slots a user actually chats through. Image and Omni are
        // system slots: Image is filtered out anyway (not a language model),
        // but Omni's model IS one, and it is deliberately not a chat option —
        // it's a Gemini 3 model, which 400s on parallel tool calls through the
        // shim. Marking it "recommended" would put a known-broken chat model at
        // the top of the picker.
        let slot_ids: std::collections::HashSet<&str> = [ModelSlot::Lite, ModelSlot::Standard, ModelSlot::Deep]
            .into_iter()
            .map(default_model_for_slot)
            .collect();
        let chat_id = default_model_for_slot(ModelSlot::Standard);

        let guard = match self.inner.read() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        let mut out: Vec<CuratedModel> = guard
            .values()
            .filter(|m| m.is_language())
            .filter_map(|m| {
                let (input, output) = m.pricing.as_ref().and_then(|p| p.per_1k())?;
                let recommended = slot_ids.contains(m.id.as_str());
                Some(CuratedModel {
                    model_id: m.id.clone(),
                    display_name: m.display_name(),
                    provider: m.provider_label(),
                    // Slot models first; the rest ordered by provider then name
                    // (see the sort below).
                    sort_order: if recommended { 0 } else { 1000 },
                    context_window: m.context_window.unwrap_or(0),
                    max_output_tokens: m.max_tokens.unwrap_or(0),
                    supports_tools: m.supports_tools(),
                    supports_vision: m.supports_vision(),
                    supports_pdf: m.supports_pdf(),
                    supports_audio: m.supports_audio(),
                    is_default: m.id == chat_id,
                    input_cost_per_1k: Some(input),
                    output_cost_per_1k: Some(output),
                    recommended,
                    zdr: m.zdr.clone(),
                    no_training: m.no_training.clone(),
                    reasoning: Some(m.reasoning_facts()),
                })
            })
            .collect();
        out.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.provider.cmp(&b.provider))
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        out
    }

    /// Replace the snapshot and enforce `slots ⊆ catalog`.
    fn store(&self, models: Vec<GatewayModel>) {
        let map: HashMap<String, GatewayModel> =
            models.into_iter().map(|m| (m.id.clone(), m)).collect();

        // The only deprecation warning we will ever get. Vercel publishes no
        // sunset field, so polling is the whole early-warning system.
        let missing: Vec<String> = virtues_registry::models::required_model_ids()
            .into_iter()
            .filter(|id| !map.contains_key(id))
            .collect();
        if !missing.is_empty() {
            tracing::error!(
                missing = ?missing,
                "SLOT DEFAULTS are NOT in the gateway catalog — every request \
                 routed to them will 404. Fix default_model_for_slot() in \
                 crates/virtues-registry/src/models.rs"
            );
        }

        if let Ok(mut guard) = self.inner.write() {
            *guard = map;
        }
    }
}

/// Fetch the catalog once. Unauthenticated by design — Vercel's docs are
/// explicit that `/v1/models` "requires no authentication" — so this works even
/// before a gateway key is configured.
pub async fn fetch(http: &reqwest::Client, gateway_url: &str) -> anyhow::Result<Vec<GatewayModel>> {
    let url = format!("{gateway_url}/v1/models");
    let resp = http.get(&url).send().await?.error_for_status()?;
    Ok(resp.json::<CatalogResponse>().await?.data)
}

/// Boot-time fetch + hourly refresh. Returns the shared handle immediately.
///
/// The first fetch is awaited so a healthy start never bills against a cold
/// catalog — but a *failed* first fetch is not fatal. We log and serve from the
/// fallback floor until a later refresh succeeds. AI must not be unavailable
/// because a metadata endpoint had a bad minute.
pub async fn spawn(http: reqwest::Client, gateway_url: String) -> Catalog {
    let catalog = Catalog::new();

    match fetch(&http, &gateway_url).await {
        Ok(models) => {
            tracing::info!(count = models.len(), "model catalog loaded");
            catalog.store(models);
        }
        Err(e) => tracing::error!(
            "initial model catalog fetch failed: {e:#} — \
             calls bill from usage.cost as normal; the picker stays empty \
             until a refresh succeeds"
        ),
    }

    let bg = catalog.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(REFRESH_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await; // the immediate first tick — we just fetched
        loop {
            interval.tick().await;
            match fetch(&http, &gateway_url).await {
                Ok(models) => {
                    tracing::debug!(count = models.len(), "model catalog refreshed");
                    bg.store(models);
                }
                // Keep the last known-good snapshot: a blip must not empty the
                // picker or drop billing to the floor.
                Err(e) => tracing::warn!("model catalog refresh failed: {e:#} — keeping stale"),
            }
        }
    });

    catalog
}

/// One picker entry as served to boxes — entirely the gateway's facts.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CuratedModel {
    pub model_id: String,
    pub display_name: String,
    pub provider: String,
    pub sort_order: i32,
    pub context_window: i64,
    pub max_output_tokens: i64,
    pub supports_tools: bool,
    pub supports_vision: bool,
    pub supports_pdf: bool,
    pub supports_audio: bool,
    pub is_default: bool,
    /// From the live catalog. `None` only when the catalog is cold.
    pub input_cost_per_1k: Option<f64>,
    pub output_cost_per_1k: Option<f64>,
    /// `true` for the curated "Virtues Recommended" set — vouched capability
    /// flags, slot defaults, offline-boot floor. `false` for the rest of the
    /// live gateway catalog, whose capability flags are the gateway's own
    /// declaration. The picker sections on this.
    #[serde(default)]
    pub recommended: bool,
    /// Retention tri-state from the gateway (`"all" | "some" | "none"`), or
    /// `None` when it didn't say. `None` is unknown, not `"none"`.
    pub zdr: Option<String>,
    pub no_training: Option<String>,
    /// Whether and how this model thinks, per the gateway. Always present
    /// from this build of the proxy; a box reads `None` only from an older
    /// proxy or its compiled floor.
    pub reasoning: Option<virtues_registry::ReasoningFacts>,
}

/// The provider options that make a model family return its thinking text,
/// keyed on the catalog's `owned_by`. Claude 5 omits it unless asked; Gemini
/// needs `includeThoughts`. Both Google keys are set because the gateway may
/// serve a Gemini model from either provider and applies whichever entry
/// matches the one it picked. Provider knowledge lives here, beside the
/// catalog that fetches the rest of it, and nowhere the box compiles against.
fn display_options_for(owner: &str) -> serde_json::Value {
    match owner {
        "anthropic" => serde_json::json!({
            "anthropic": { "thinking": { "type": "adaptive", "display": "summarized" } }
        }),
        "google" => serde_json::json!({
            "google": { "thinkingConfig": { "includeThoughts": true } },
            "vertex": { "thinkingConfig": { "includeThoughts": true } }
        }),
        _ => serde_json::json!({}),
    }
}

/// Split a bare model name into its family stem and version, e.g. `grok-4.5`
/// -> (`grok`, 4.5) and `claude-opus-4.8` -> (`claude-opus`, 4.8). Everything
/// after the version (`-flash`, `-fast`, `-preview`) is dropped.
///
/// The version is a **decimal**, not a semver tuple, because these are
/// marketing numbers rather than semantic versions. That distinction is
/// load-bearing: xAI ships `grok-4.20` as its joke spelling of 4.2, and tuple
/// comparison reads `[4, 20] > [4, 5]` — which reported our own current Chat
/// model as behind a model it supersedes. As a decimal, 4.20 == 4.2 < 4.5.
///
/// A name with no parseable version yields 0.0, which sorts below everything.
#[cfg(test)]
fn split_version(name: &str) -> (String, f64) {
    let mut stem: Vec<&str> = Vec::new();
    for part in name.split('-') {
        // The first parseable numeric part is the version; stop there.
        if let Ok(v) = part.parse::<f64>() {
            return (stem.join("-"), v);
        }
        stem.push(part);
    }
    (stem.join("-"), 0.0)
}

#[cfg(test)]
#[test]
fn version_split_treats_marketing_numbers_as_decimals() {
    assert_eq!(split_version("grok-4.5"), ("grok".into(), 4.5));
    assert_eq!(split_version("claude-opus-4.8"), ("claude-opus".into(), 4.8));
    assert_eq!(split_version("glm-4.7-flash"), ("glm".into(), 4.7));
    assert_eq!(split_version("gemini-3-flash"), ("gemini".into(), 3.0));
    // The case that caught a real bug: xAI's 4.20 is 4.2, and must NOT sort
    // above 4.5 the way a semver tuple would.
    let (_, four_twenty) = split_version("grok-4.20-reasoning");
    let (_, four_five) = split_version("grok-4.5");
    assert!(four_twenty < four_five, "grok-4.20 must sort below grok-4.5");
    // No version at all sorts below everything real.
    assert_eq!(split_version("gpt-oss").1, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pricing_converts_per_token_strings_to_per_1k() {
        let p = GatewayPricing {
            input: Some("0.00000007".to_string()), // $0.07 / M  (glm-4.7-flash)
            output: Some("0.0000004".to_string()), // $0.40 / M
            transcription_duration_cost_per_second: None,
            realtime_session_duration_cost_per_second: None,
            realtime_client_message_cost: None,
            speech_input_character_cost: None,
        };
        let (i, o) = p.per_1k().unwrap();
        assert!((i - 0.00007).abs() < 1e-12, "input per-1k: {i}");
        assert!((o - 0.0004).abs() < 1e-12, "output per-1k: {o}");
    }

    #[test]
    fn missing_pricing_is_none_not_zero() {
        // Zero here would be a free-money bug: every call bills $0.00.
        let p = GatewayPricing {
            input: None,
            output: None,
            transcription_duration_cost_per_second: None,
            realtime_session_duration_cost_per_second: None,
            realtime_client_message_cost: None,
            speech_input_character_cost: None,
        };
        assert!(p.per_1k().is_none());
    }

    fn gw(id: &str, input: &str, tags: &[&str], modal_in: &[&str]) -> GatewayModel {
        GatewayModel {
            id: id.to_string(),
            name: Some(id.to_string()),
            owned_by: id.split('/').next().map(str::to_string),
            context_window: Some(128_000),
            max_tokens: Some(8_000),
            model_type: Some("language".to_string()),
            pricing: Some(GatewayPricing {
                input: Some(input.to_string()),
                output: Some("0.000002".to_string()),
                transcription_duration_cost_per_second: None,
                realtime_session_duration_cost_per_second: None,
                realtime_client_message_cost: None,
                speech_input_character_cost: None,
            }),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            modalities: Some(GatewayModalities {
                input: modal_in.iter().map(|s| s.to_string()).collect(),
                output: vec!["text".to_string()],
            }),
            supported_parameters: vec![],
            zdr: None,
            no_training: None,
            reasoning_options: vec![],
        }
    }

    /// The four shapes the live catalog showed on 2026-09-08, and the one
    /// rule for reading them: a toggle means "may be disabled", an effort
    /// entry is the lever, and no controls plus no tag means it does not
    /// think.
    #[test]
    fn reasoning_facts_follow_the_catalogs_controls() {
        let opt = |kind: &str, values: &[&str]| ReasoningOption {
            kind: kind.into(),
            values: values.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        let mut sonnet = gw("anthropic/claude-sonnet-5", "0.000003", &["reasoning"], &["text"]);
        sonnet.reasoning_options = vec![opt("toggle", &[]), opt("effort", &["low", "medium", "high", "xhigh"])];
        let f = sonnet.reasoning_facts();
        assert!(f.thinks && f.can_disable);
        assert_eq!(f.effort_values, vec!["low", "medium", "high", "xhigh"]);
        assert_eq!(f.display_options["anthropic"]["thinking"]["display"], "summarized");

        let mut glm = gw("zai/glm-4.7-flash", "0.00000007", &["reasoning"], &["text"]);
        glm.reasoning_options = vec![opt("toggle", &[])];
        let f = glm.reasoning_facts();
        assert!(f.thinks && f.can_disable && f.effort_values.is_empty());
        assert_eq!(f.display_options, serde_json::json!({}));

        let mut gemini = gw("google/gemini-3-flash", "0.0000005", &["reasoning"], &["text"]);
        gemini.reasoning_options = vec![opt("effort", &["minimal", "low", "medium", "high"])];
        let f = gemini.reasoning_facts();
        assert!(f.thinks && !f.can_disable);
        assert_eq!(f.display_options["google"]["thinkingConfig"]["includeThoughts"], true);

        let qwen = gw("alibaba/qwen3-coder-plus", "0.000001", &[], &["text"]);
        let f = qwen.reasoning_facts();
        assert!(!f.thinks && !f.can_disable && f.effort_values.is_empty());
    }

    #[test]
    fn recommended_marks_slot_models_and_nothing_else() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let chat = default_model_for_slot(ModelSlot::Standard);

        let c = Catalog::new();
        // The Standard slot model, one ordinary priced language model, and an
        // embedding model that must never reach the picker.
        c.store(vec![
            gw(chat, "0.000002", &["tool-use", "vision"], &["text", "image", "pdf"]),
            gw("anthropic/claude-opus-4.8", "0.000005", &["tool-use", "vision"], &["text", "image", "pdf"]),
            GatewayModel {
                model_type: Some("embedding".to_string()),
                ..gw("openai/text-embedding-3-large", "0.00000013", &[], &["text"])
            },
        ]);

        let picker = c.picker();

        let slot_model = picker.iter().find(|m| m.model_id == chat).expect("chat slot model");
        assert!(slot_model.recommended, "a slot model is the vouched set");
        assert!(slot_model.is_default, "the Standard slot model is the default");

        // Not a slot model — present and selectable, but unvouched. Its facts
        // come from the gateway, not from us.
        let opus = picker
            .iter()
            .find(|m| m.model_id == "anthropic/claude-opus-4.8")
            .expect("non-slot models are still selectable");
        assert!(!opus.recommended);
        assert!(!opus.is_default);
        assert!(opus.supports_tools && opus.supports_vision && opus.supports_pdf);
        assert_eq!(opus.provider, "Anthropic");

        // Slot models sort ahead of the rest.
        assert_eq!(picker[0].model_id, chat);

        // Embeddings and other non-language types never appear.
        assert!(!picker.iter().any(|m| m.model_id.contains("embedding")));
        // No duplicates — one entry per gateway id.
        assert_eq!(picker.iter().filter(|m| m.model_id == chat).count(), 1);
    }

    /// The Omni slot's model is a language model, so it reaches the picker —
    /// but it is a Gemini 3 model, which 400s on parallel tool calls through
    /// the shim. It is a system slot for transcription (which uses no tools),
    /// never a chat recommendation. Marking it `recommended` would sort a
    /// known-broken chat model to the top of the picker.
    #[test]
    fn system_slot_models_are_never_recommended() {
        use virtues_registry::models::{default_model_for_slot, ModelSlot};
        let omni = default_model_for_slot(ModelSlot::Omni);

        let c = Catalog::new();
        c.store(vec![gw(omni, "0.0000003", &["tool-use"], &["text", "audio"])]);

        let entry = c
            .picker()
            .into_iter()
            .find(|m| m.model_id == omni)
            .expect("a language model still appears in the picker");
        assert!(
            !entry.recommended,
            "the Omni transcription model must not be recommended for chat"
        );
        assert!(!entry.is_default);
    }

    /// The retention tri-state is the gateway's attestation, passed through
    /// verbatim — the picker must not collapse it to a bool or invent a value
    /// when the gateway sent none.
    #[test]
    fn retention_tristate_passes_through_untouched() {
        let c = Catalog::new();
        c.store(vec![
            GatewayModel {
                zdr: Some("all".to_string()),
                no_training: Some("some".to_string()),
                ..gw("anthropic/claude-sonnet-5", "0.000002", &["tool-use"], &["text"])
            },
            gw("meta/llama-3.3-70b", "0.000001", &[], &["text"]),
        ]);
        let picker = c.picker();
        let claude = picker.iter().find(|m| m.model_id.contains("sonnet")).unwrap();
        assert_eq!(claude.zdr.as_deref(), Some("all"));
        assert_eq!(claude.no_training.as_deref(), Some("some"));
        let llama = picker.iter().find(|m| m.model_id.contains("llama")).unwrap();
        assert!(llama.zdr.is_none(), "absent stays absent — unknown is not a value");
    }

    /// The whole retention guarantee reduces to this function, so it is worth
    /// asserting rather than trusting: enforce for `all` and `some`, skip only
    /// for `none` (which would 400 instead of answering), and enforce when we
    /// have never heard of the model.
    #[test]
    fn zdr_is_enforced_for_every_model_that_has_a_zdr_route() {
        let c = Catalog::new();
        c.store(vec![
            GatewayModel { zdr: Some("all".into()), ..gw("a/all", "0.000001", &[], &["text"]) },
            GatewayModel { zdr: Some("some".into()), ..gw("a/some", "0.000001", &[], &["text"]) },
            GatewayModel { zdr: Some("none".into()), ..gw("a/none", "0.000001", &[], &["text"]) },
            GatewayModel { zdr: None, ..gw("a/silent", "0.000001", &[], &["text"]) },
        ]);
        // `some` is the load-bearing case: retention depends on which endpoint
        // the gateway picks, and enforcing is what removes the coin flip.
        assert!(c.enforce_zdr("a/some"));
        assert!(c.enforce_zdr("a/all"));
        // The only skip. Enforcing here fails the call outright rather than
        // answering, so the user's deliberate choice is honored instead.
        assert!(!c.enforce_zdr("a/none"));
        // Unknown, and a model that told us nothing, both fail toward privacy.
        assert!(c.enforce_zdr("a/silent"));
        assert!(c.enforce_zdr("nobody/has-heard-of-this"));
        // A cold catalog knows nothing about anything — still enforces.
        assert!(Catalog::new().enforce_zdr("a/all"));
    }

    #[test]
    fn cold_catalog_yields_an_empty_picker_not_an_invented_one() {
        // A cold catalog means we could not reach the gateway, so we know
        // nothing about any model. Serving a hand-written list here is what
        // let seven stale entries rot for months. Slots still resolve from the
        // compiled floor, so "Virtues default" keeps working.
        let c = Catalog::new();
        assert!(c.is_cold());
        assert!(c.picker().is_empty());
        assert!(c.pricing("anthropic/claude-opus-4.8").is_none());
    }

    /// Are our slot models behind their own family on the gateway?
    ///
    /// `slot_defaults_all_exist_on_the_gateway` is a LIVENESS check — it fires
    /// when a model vanishes. It stayed green for months while every curated
    /// entry fell a generation behind (`gemini-2.5-flash` while the gateway
    /// carried `3.6-flash`). Liveness is not freshness, and nothing was
    /// watching freshness, so the list rotted until someone happened to look.
    ///
    /// This is the missing half. It deliberately **never fails**: newer is not
    /// better — Gemini 3 is newer than 2.5 and unusable for us — so the right
    /// output is a decision prompt for a human, not a red build. A check that
    /// cries wolf gets muted, and a muted check is exactly the disease.
    ///
    ///     cargo test -p virtues-api -- --ignored --nocapture
    #[tokio::test]
    #[ignore = "network: hits the live Vercel AI Gateway catalog"]
    async fn report_slot_models_behind_their_family() {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let http = reqwest::Client::new();
        let live = fetch(&http, "https://ai-gateway.vercel.sh")
            .await
            .expect("fetch gateway catalog");

        eprintln!("\n=== slot model freshness ===");
        for id in virtues_registry::models::required_model_ids() {
            let Some((provider, name)) = id.split_once('/') else { continue };
            let (stem, ver) = split_version(name);
            let mut newer: Vec<(String, &str)> = live
                .iter()
                .filter(|m| m.is_language() || m.id == id)
                .filter_map(|m| {
                    let (p, n) = m.id.split_once('/')?;
                    if p != provider {
                        return None;
                    }
                    let (s, v) = split_version(n);
                    (s == stem && v > ver).then_some((format!("{v:>8.2}"), m.id.as_str()))
                })
                .collect();

            if newer.is_empty() {
                eprintln!("  {id:32} current");
            } else {
                newer.sort();
                let names: Vec<&str> = newer.iter().map(|(_, id)| *id).collect();
                eprintln!("  {id:32} v{ver} BEHIND {} newer:", names.len());
                for n in names {
                    eprintln!("  {:32}   {n}", "");
                }
            }
        }
        eprintln!(
            "\nNewer is not automatically better. Before promoting anything, run \n\
             `cargo test -p virtues --lib slot_model_smoke -- --ignored` against it.\n"
        );
    }

    /// `slots ⊆ catalog` against the LIVE gateway. This is the check that was
    /// missing while `google/gemini-3-pro` and `openai/gpt-5.1` rotted in the
    /// picker — Vercel gives no deprecation notice, so polling is the only
    /// warning available.
    ///
    /// Networked, so ignored by default. CI runs `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore = "network: hits the live Vercel AI Gateway catalog"]
    async fn slot_defaults_all_exist_on_the_gateway() {
        // `main()` installs this process-wide; tests don't run `main()`.
        let _ = rustls::crypto::ring::default_provider().install_default();

        let http = reqwest::Client::new();
        let models = fetch(&http, "https://ai-gateway.vercel.sh")
            .await
            .expect("fetch gateway catalog");
        let live: std::collections::HashSet<String> = models.into_iter().map(|m| m.id).collect();

        let missing: Vec<String> = virtues_registry::models::required_model_ids()
            .into_iter()
            .filter(|id| !live.contains(id))
            .collect();

        assert!(
            missing.is_empty(),
            "these SLOT DEFAULTS do not exist on the gateway and will 404 for \
             every user we route to them: {missing:?}"
        );
    }
}
