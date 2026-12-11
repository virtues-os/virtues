//! Embedding trait + llama-server-backed implementation.
//!
//! v0.1.1 routes embedding through a dedicated `llama-server --embedding`
//! sidecar (`http://127.0.0.1:18181` by default, `VIRTUES_EMBED_URL` to
//! override) speaking the OpenAI-compatible `/v1/embeddings` JSON. The
//! installer ships the per-arch llama-server binary in the release tarball
//! and runs it as `virtues-embed.service`, so there's no third-party
//! daemon, no model registry, and no client crate — just reqwest.
//!
//! In **manual inference mode** the endpoint is user-run rather than a
//! sidecar we provisioned; the installer pins a fingerprint of the model at
//! setup time (`VIRTUES_EMBED_FINGERPRINT`) and we re-check it every time the
//! embedder is built (at first use, and again every few minutes in a running
//! server) so a silently-swapped model can't corrupt the vector index (see
//! `verify_fingerprint`, `get_embedder`).
//!
//! ## Model — there isn't one. There are three paths.
//!
//! No model is hardcoded anywhere, and none should be: the box must embed with
//! whatever its owner points it at. Which model produced a vector is *recorded*
//! (`search_embeddings.model`, from `model_id()`), never assumed.
//!
//! **Sidecar (default DIY/dev)** is the HTTP path below, and the installer's
//! current GGUF is EmbeddingGemma 2 (Q8_0) — a Gemma-4-lineage bidirectional
//! encoder, mean-pooled, stored at its native 768-d (truncating to 256 gave up
//! half its recall gain on the personal-data eval). Run it on CPU: its
//! activations want bf16/fp32, so fp16 GPU paths force fp32 and end up slower.
//! **This is a default, not a commitment** — swap the GGUF and the only thing
//! that must follow is the stored width.
//!
//! **BYO (manual)** is any OpenAI-compatible endpoint. Stored width is the
//! model's native dims (no truncation — most models aren't Matryoshka-trained),
//! resolved from `VIRTUES_EMBED_DIMS`; the vector columns are sized to match by
//! the first embed (`search::indexer`), and held there at every bringup
//! (`database::ensure_embedding_dims`). Prompt prefixes come from
//! `VIRTUES_EMBED_QUERY_PROMPT` / `_DOC_PROMPT`. A fingerprint is pinned at setup
//! and re-checked at boot, so a silently-swapped model cannot corrupt the index.
//!
//! Mixing two models in one index is silent corruption — their vectors live in
//! different geometries and the cosine between them means nothing. Changing model
//! therefore requires a full re-embed (`virtues reindex`), never a shrug.

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

mod thermal;

// A width is a property of a MODEL, so none is hardcoded: the width is probed at
// startup and recorded in `search_index_meta`, and truncation is one opt-in env
// var (`VIRTUES_EMBED_DIMS`) rather than a constant baked into the binary.

/// pgvector's HNSW index tops out at 4000 dims for `halfvec`, which is what the
/// vector column is. That covers every embedding model in common use (the widest
/// mainstream models are 3072-d).
pub const MAX_INDEXED_DIM: usize = 4000;
const DEFAULT_URL: &str = "http://127.0.0.1:18181";

/// Everything that says which embedding server to use and how to talk to it.
///
/// Read through `box_env::var`, so a running server follows the box env file
/// when it changes (a finished model change promotes the next endpoint there)
/// instead of keeping the environment it started with.
///
/// Two of these can exist at once. `VIRTUES_EMBED_*` is the server search uses;
/// `VIRTUES_EMBED_NEXT_*` is one the index is being rebuilt for in the
/// background (`search::next_index`), which replaces it when the rebuild is done.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EndpointConfig {
    pub base_url: String,
    /// Routing key sent as `model` (see `HttpEmbedder::model`).
    pub model: String,
    pub fingerprint: Option<String>,
    pub query_prompt: String,
    pub doc_prompt: String,
    /// Truncate to this width (Matryoshka); `None` stores the native width.
    pub dims: Option<usize>,
}

/// The settings an endpoint is made of, by suffix: `VIRTUES_EMBED_<suffix>` for
/// the current one, `VIRTUES_EMBED_NEXT_<suffix>` for the next.
pub(crate) const ENDPOINT_KEYS: [&str; 6] =
    ["URL", "MODEL", "FINGERPRINT", "QUERY_PROMPT", "DOC_PROMPT", "DIMS"];

impl EndpointConfig {
    fn load(prefix: &str, default_url: Option<&str>) -> Option<Self> {
        let get = |suffix: &str| crate::box_env::var(&format!("{prefix}_{suffix}"));
        let base_url = get("URL").or_else(|| default_url.map(str::to_string))?;
        Some(Self {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            model: get("MODEL").map(|s| s.trim().to_string()).unwrap_or_else(|| "default".to_string()),
            fingerprint: get("FINGERPRINT").map(|s| s.trim().to_string()),
            // Prefixes: a property of the model, so there is NO default. An unset
            // var means no prefix — correct for symmetric models, and the only
            // safe assumption about a model we have not been told about. Setting
            // the wrong prefix is not a missed optimisation; it is noise prepended
            // to every vector in the index.
            query_prompt: get("QUERY_PROMPT").unwrap_or_default(),
            doc_prompt: get("DOC_PROMPT").unwrap_or_default(),
            dims: get("DIMS").and_then(|s| s.trim().parse::<usize>().ok()).filter(|d| *d > 0),
        })
    }

    /// The server search uses. Without a URL, the sidecar's loopback default.
    pub fn current() -> Self {
        Self::load("VIRTUES_EMBED", Some(DEFAULT_URL)).expect("a default URL always loads")
    }

    /// The server the index is being rebuilt for, if a model change is under way.
    pub fn next() -> Option<Self> {
        Self::load("VIRTUES_EMBED_NEXT", None)
    }
}

/// The width the index is CURRENTLY built at — read from the database, never
/// from a constant and never from the network.
///
/// Bringup sizes the vector columns to it, and it must do so on a box whose
/// sidecar is not running (`virtues migrate`, most of the CLI).
/// So the geometry lives in `search_index_meta` and the embedder's job at runtime
/// is to *verify* it, not to supply it.
///
/// `None` means the index has never been built and has no geometry yet — which is
/// the truth, and better than asserting a model we never ran. A failed read is an
/// error, not `None`: bringup takes `None` as "nothing to size yet".
pub async fn index_dim(pool: &sqlx::PgPool) -> Result<Option<usize>> {
    let dim: Option<Option<i32>> =
        sqlx::query_scalar("SELECT dim FROM search_index_meta WHERE singleton")
            .fetch_optional(pool)
            .await
            .context("reading the index's recorded width")?;
    Ok(dim.flatten().map(|d| d as usize))
}

// EmbeddingGemma's prompt formats were consts HERE, and — worse — the DEFAULT for
// any endpoint without a pinned fingerprint. So a box running a different GGUF
// quietly embedded `"title: none | text: <your email>"` through a model that had
// never seen that string in training. A foreign prompt is not a harmless string;
// it is noise prepended to every vector in the index.
//
// A prompt format is a property of a MODEL, so it lives where models are
// configured (`VIRTUES_EMBED_QUERY_PROMPT` / `_DOC_PROMPT`, written by the
// installer for the model it ships). The default here is NO PREFIX — correct for
// symmetric models, and the only safe assumption about an unknown one.

/// Fixed probe strings for the endpoint fingerprint. Embedded RAW (no
/// query/doc prompt prefix) so setup time and boot time hash the exact same
/// inputs. MUST match the installer's copy in
/// `tools/virtues-installer/src/mode.rs` — the installer pins the
/// fingerprint at setup, we recompute it here at boot.
const FINGERPRINT_PROBES: [&str; 2] =
    ["virtues fingerprint probe 0", "virtues fingerprint probe 1"];

/// SHA256 over the probe vectors with each component quantized to
/// `(x * 10000).round() as i32` (LE bytes). Quantization keeps the hash
/// stable across float formatting / minor backend jitter while still
/// changing on any real model swap. MUST match
/// `tools/virtues-installer/src/mode.rs::fingerprint_vectors`.
pub(crate) fn fingerprint_vectors(vectors: &[Vec<f32>]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for v in vectors {
        for &x in v {
            let q = (x as f64 * 10000.0).round() as i32;
            h.update(q.to_le_bytes());
        }
    }
    hex::encode(h.finalize())
}

/// Ask an OpenAI-compatible endpoint what it is actually serving.
///
/// Model-agnostic on purpose: the box must work with whatever embedder its owner
/// points it at. `/v1/models` is the one thing llama.cpp, Ollama, TEI, vLLM and
/// OpenAI all answer, and they disagree about the shape of the answer — so try
/// both spellings and give up quietly rather than guess.
///
/// Best-effort by design. A model we cannot name is recorded as unnamed; it is
/// never *assumed*. The hard guards elsewhere (native-dim validation, and the
/// fingerprint for pinned endpoints) are what actually protect the index — this
/// is the label on the jar.
pub(crate) async fn probe_served_model(client: &reqwest::Client, base_url: &str) -> Option<String> {
    let body: serde_json::Value = client
        .get(format!("{base_url}/v1/models"))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;

    let pick = |v: &serde_json::Value| -> Option<String> {
        v.get("id")
            .or_else(|| v.get("model"))
            .or_else(|| v.get("name"))
            .and_then(|s| s.as_str())
            .map(str::to_string)
            .filter(|s| !s.is_empty())
    };

    // OpenAI / vLLM / TEI: {"data":[{"id":…}]}.  llama.cpp / Ollama: {"models":[{"name":…}]}.
    for key in ["data", "models"] {
        if let Some(first) = body.get(key).and_then(|a| a.as_array()).and_then(|a| a.first()) {
            if let Some(name) = pick(first) {
                return Some(name);
            }
        }
    }
    None
}

/// The query and document prefixes a known model family expects, by model
/// name; `None` for a family we don't know (no prefix is then the safe
/// default). Must match the installer's `family_prompts`
/// (tools/virtues-installer/src/mode.rs), which applies the same table at setup.
pub(crate) fn family_prompts(model: &str) -> Option<(&'static str, &'static str)> {
    let m = model.to_lowercase();
    if m.contains("embeddinggemma") || m.contains("embedding-gemma") {
        Some(("task: search result | query: ", "title: none | text: "))
    } else if m.contains("e5") {
        Some(("query: ", "passage: "))
    } else if m.contains("nomic") {
        Some(("search_query: ", "search_document: "))
    } else if m.contains("bge") {
        Some(("Represent this sentence for searching relevant passages: ", ""))
    } else if m.contains("gte") {
        Some(("", ""))
    } else {
        None
    }
}

/// Truncate a native embedding to `dim` and L2-renormalize (Matryoshka).
/// Renormalization is required for cosine after truncation.
fn matryoshka_truncate(v: &mut Vec<f32>, dim: usize) {
    v.truncate(dim);
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

pub trait Embedder: Send + Sync {
    fn dimension(&self) -> usize;
}

/// An embedding request that failed for a reason unrelated to its input: the
/// server didn't answer, was still loading its model (llama-server answers 503
/// then), or sent back something unreadable or from a different model. The
/// same input may well work on the next try, so indexing leaves it for the
/// next run instead of skipping it for good. Any other failure is the server
/// turning down that input.
#[derive(Debug)]
pub(crate) struct Unavailable(pub(crate) String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unavailable {}

/// Whether `e` is an [`Unavailable`] failure.
pub(crate) fn is_unavailable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Unavailable>().is_some()
}

#[derive(Deserialize)]
struct EmbeddingsResponse {
    data: Vec<EmbeddingRow>,
}

#[derive(Deserialize)]
struct EmbeddingRow {
    index: usize,
    embedding: Vec<f32>,
}

/// llama-server HTTP-backed embedder. The sidecar owns the model, GPU,
/// threading; per-call latency is dominated by inference, not transport
/// (loopback HTTP). One of the two backends behind [`LocalEmbedder`].
struct HttpEmbedder {
    client: reqwest::Client,
    base_url: String,
    /// The `model` field sent on every /v1/embeddings request. llama.cpp
    /// ignores it; Ollama routes by it and 404s on unknown names. Set from
    /// `VIRTUES_EMBED_MODEL` (written by the installer's manual flow); the
    /// literal `"default"` otherwise. MUST match what the installer's
    /// setup-time probes sent, or the boot fingerprint check would compare
    /// vectors from different requests.
    model: String,
    /// What the endpoint says it is actually serving (probed once, at init). NOT
    /// the same as `model` above, which is a routing key we send and llama.cpp
    /// ignores — this is the GGUF it loaded. Stamped on every indexed row so the
    /// index can say which model's geometry it lives in.
    served_model: String,
    /// Prefixes prepended to queries / documents before embedding — a property of
    /// the MODEL, so there is no default. Empty = none, which is right for
    /// symmetric models and the only safe assumption about an unknown one.
    query_prompt: String,
    doc_prompt: String,
    /// What the model natively emits. **Probed, never assumed.** This used to be
    /// the constant 768 with a hard rejection of anything else — the single line
    /// that made "bring your own model" untrue.
    native_dim: usize,
    /// The width vectors are STORED at. Equals `native_dim` unless the operator
    /// asked for truncation (`VIRTUES_EMBED_DIMS`).
    stored_dim: usize,
}

impl HttpEmbedder {
    async fn connect(cfg: EndpointConfig) -> Result<Self> {
        let EndpointConfig { base_url, model, fingerprint: pinned, query_prompt, doc_prompt, dims } =
            cfg;
        // reqwest is `rustls-tls-no-provider`; building any client (even for
        // loopback HTTP) panics "No provider set" unless the process default
        // provider was installed first. main.rs does it for the server, but
        // tests/other entrypoints construct the embedder directly — be self-
        // sufficient. Idempotent.
        crate::http_client::ensure_crypto_provider();
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()?;

        // Liveness check so we fail at startup with a clear message instead of
        // every embed call returning a confusing transport error.
        //
        // ADVISORY, not a gate. `/health` is llama-server's readiness route; it
        // is NOT part of the OpenAI shape, and mainstream servers don't
        // implement it. Ollama answers 404 there while serving `/v1/embeddings`
        // flawlessly — so requiring 2xx here meant the installer's own
        // documented Ollama recipe produced a box that installed cleanly and
        // then could not embed a single row. Measured, not assumed: Ollama
        // 0.30.6, `/health` → 404, `/v1/embeddings` → 200 with 768-d vectors.
        //
        // A transport failure IS fatal — nothing is listening, and that is the
        // common case this check exists to name. Any HTTP answer, including a
        // 404, means something is there; the verdict then comes from the real
        // embed probe below, which runs unconditionally either way.
        let health = format!("{base_url}/health");
        let health_status = match client
            .get(&health)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
        {
            Ok(r) => r.status(),
            Err(e) => {
                let unit = crate::inference_report::serving_unit(&base_url);
                return Err(anyhow!(e)).with_context(|| {
                    format!(
                        "embedding endpoint unreachable at {base_url} — \
                         nothing accepted a connection; \
                         check: {}",
                        crate::service::status_command(&unit)
                    )
                });
            }
        };
        if !health_status.is_success() {
            tracing::info!(
                "embedding endpoint {health} answered {health_status} — no /health route, \
                 which is fine; verifying with a real embed instead"
            );
        }

        // What the endpoint is actually SERVING, as opposed to the routing key we
        // send it. Best-effort: if it will not say, record that it would not say.
        let served_model = probe_served_model(&client, &base_url)
            .await
            .unwrap_or_else(|| "unreported".to_string());

        // ASK THE MODEL. Embed one probe string and count what comes back.
        //
        // This replaces `validate_native_dim`, which rejected anything that was not
        // 768-d and told the user to "check the sidecar's GGUF is
        // EmbeddingGemma-300M". That one line is what made BYO a claim rather than
        // a fact: you could not change model without editing Rust.
        let mut probe = Self::embed_raw(&client, &base_url, &model, vec!["dim probe".into()])
            .await
            .with_context(|| {
                if health_status.is_success() {
                    format!(
                        "embedding endpoint {base_url} accepted /health but would not embed \
                         — cannot determine its vector width"
                    )
                } else {
                    format!(
                        "embedding endpoint {base_url} answered {health_status} on /health \
                         and would not embed either — cannot determine its vector width"
                    )
                }
            })?;
        let native_dim = probe.pop().map(|v| v.len()).filter(|d| *d > 0).ok_or_else(|| {
            anyhow!("embedding endpoint returned no vector for the width probe")
        })?;

        // Truncation is opt-in and must be honest: asking for a width WIDER than
        // the model emits is a configuration error, not something to paper over
        // with zero-padding.
        let stored_dim = match dims {
            Some(d) if d > native_dim => {
                return Err(anyhow!(
                    "VIRTUES_EMBED_DIMS={d} but {served_model} emits only {native_dim} \
                     dimensions — a vector cannot be widened, only truncated"
                ))
            }
            Some(d) => d,
            None => native_dim,
        };

        if stored_dim > MAX_INDEXED_DIM {
            return Err(anyhow!(
                "{served_model} emits {native_dim}-d vectors, above the {MAX_INDEXED_DIM} \
                 ceiling pgvector's HNSW index supports — set VIRTUES_EMBED_DIMS to \
                 truncate (only safe if the model is Matryoshka-trained)"
            ));
        }

        tracing::info!(
            model = %served_model,
            native = native_dim,
            stored = stored_dim,
            truncating = stored_dim < native_dim,
            "embedding endpoint identified"
        );

        let embedder = Self {
            client,
            base_url,
            model,
            served_model,
            query_prompt,
            doc_prompt,
            native_dim,
            stored_dim,
        };
        if let Some(expected) = pinned {
            embedder.verify_fingerprint(expected.trim()).await?;
        }
        Ok(embedder)
    }

    /// Model-identity check for manual inference mode: re-embed
    /// the fixed probe strings and compare the quantized hash of the NATIVE
    /// (pre-truncation) vectors against the fingerprint the installer
    /// recorded at setup. A user swapping the model behind their endpoint
    /// would otherwise silently produce vectors incompatible with every
    /// vector already in the index.
    async fn verify_fingerprint(&self, expected: &str) -> Result<()> {
        let vecs = self
            .request_native(FINGERPRINT_PROBES.iter().map(|s| s.to_string()).collect())
            .await
            .context("embedding the fingerprint probes")?;
        let actual = fingerprint_vectors(&vecs);
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(anyhow!(
                "embedding endpoint is serving a different model than this index was \
                 built with (fingerprint mismatch) — run `virtues configure-inference` \
                 to re-validate, or restore the original endpoint. Continuing would \
                 corrupt search results."
            ));
        }
        Ok(())
    }

    /// Embed a **query** (asymmetric — uses the query prompt). Use this for
    /// the search-time side; everything that embeds stored content uses the
    /// document-prompt variants below.
    pub async fn embed_query_async(self: &Arc<Self>, text: &str) -> Result<Vec<f32>> {
        let mut vecs = self.request(vec![format!("{}{text}", self.query_prompt)]).await?;
        vecs.pop().ok_or_else(|| anyhow!("embedding sidecar returned no embedding"))
    }

    /// Embed a batch of **queries** (query prompt) in one sidecar call — the
    /// batched sibling of `embed_query_async`, for multi-query fan-out. Returns
    /// one vector per input, in input order.
    pub async fn embed_query_batch(self: &Arc<Self>, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let prompted: Vec<String> =
            texts.iter().map(|t| format!("{}{t}", self.query_prompt)).collect();
        self.request(prompted).await
    }

    /// The model this endpoint is serving — stamped on every indexed row.
    pub fn model_id(&self) -> String {
        self.served_model.clone()
    }

    /// Embed a single **document/content** string (document prompt).
    pub async fn embed_async(self: &Arc<Self>, text: &str) -> Result<Vec<f32>> {
        let mut vecs = self.request(vec![format!("{}{text}", self.doc_prompt)]).await?;
        vecs.pop().ok_or_else(|| anyhow!("embedding sidecar returned no embedding"))
    }

    /// Embed a batch of **documents/content** (document prompt).
    pub async fn embed_batch_async(self: &Arc<Self>, texts: Vec<String>) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let prompted: Vec<String> =
            texts.into_iter().map(|t| format!("{}{t}", self.doc_prompt)).collect();
        self.request(prompted).await
    }

    /// POST to `/v1/embeddings` and return NATIVE (untruncated, unvalidated)
    /// vectors in input order. The fingerprint check hashes these raw; the
    /// search path goes through `request` below.
    ///
    /// A failure that says nothing about the input (no answer, a server still
    /// loading its model, a broken response) is [`Unavailable`]. Any other
    /// error status is the server turning down this input.
    async fn request_native(&self, input: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let n = input.len();
        let resp = self
            .client
            .post(format!("{}/v1/embeddings", self.base_url))
            .json(&serde_json::json!({ "input": input, "model": self.model }))
            .send()
            .await
            .map_err(|e| Unavailable(format!("embed request failed: {e}")))?;
        let status = resp.status();
        if matches!(status.as_u16(), 502..=504) {
            return Err(Unavailable(format!("embed request failed: the server answered {status}")).into());
        }
        let resp = resp.error_for_status().map_err(|e| anyhow!("embed request failed: {e}"))?;

        let body: EmbeddingsResponse = resp
            .json()
            .await
            .map_err(|e| Unavailable(format!("parsing /v1/embeddings response: {e}")))?;
        if body.data.len() != n {
            return Err(anyhow!(
                "embedding sidecar returned {} vectors for {n} inputs",
                body.data.len()
            ));
        }

        // OpenAI-compat responses are index-tagged; order by index rather
        // than trusting array order.
        let mut rows = body.data;
        rows.sort_by_key(|r| r.index);
        Ok(rows.into_iter().map(|r| r.embedding).collect())
    }

    async fn request(&self, input: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let rows = self.request_native(input).await?;
        let mut out = Vec::with_capacity(rows.len());
        for mut v in rows {
            // The width is checked against what THIS endpoint proved it emits at
            // startup, not against a constant. An endpoint that changes width
            // mid-run has been swapped underneath us, and its vectors do not
            // belong in this index.
            if v.len() != self.native_dim {
                return Err(anyhow::Error::new(Unavailable(format!(
                    "embedding endpoint returned {}-d vectors but emitted {}-d at startup \
                     — the model behind {} changed. Its vectors live in a different \
                     geometry than everything already indexed; run `virtues reindex`.",
                    v.len(),
                    self.native_dim,
                    self.base_url
                ))));
            }
            // Truncate only when asked to. Matryoshka is a property of the model,
            // not of the box, and lopping dimensions off a model that was not
            // trained for it destroys the vector.
            if self.stored_dim < self.native_dim {
                matryoshka_truncate(&mut v, self.stored_dim);
            }
            out.push(v);
        }
        Ok(out)
    }

    /// Embed without a constructed `HttpEmbedder` — the width probe has to run
    /// before the struct exists, since the struct's width is what it discovers.
    async fn embed_raw(
        client: &reqwest::Client,
        base_url: &str,
        model: &str,
        input: Vec<String>,
    ) -> Result<Vec<Vec<f32>>> {
        let resp = client
            .post(format!("{base_url}/v1/embeddings"))
            .json(&serde_json::json!({ "input": input, "model": model }))
            .send()
            .await
            .map_err(|e| anyhow!("embed request failed: {e}"))?
            .error_for_status()
            .map_err(|e| anyhow!("embed request failed: {e}"))?;

        let body: EmbeddingsResponse =
            resp.json().await.context("parsing /v1/embeddings response")?;
        let mut rows = body.data;
        rows.sort_by_key(|r| r.index);
        Ok(rows.into_iter().map(|r| r.embedding).collect())
    }
}

/// The longest one document request should take.
///
/// A search embeds its query on the same server, which answers in order, so a
/// search waits for the rest of the document request in flight. The sidecar
/// runs one slot and embeds a request's inputs one after another, so splitting
/// documents into small requests costs no throughput: measured with
/// EmbeddingGemma at two threads, 1 and 32 inputs per request both embedded
/// about 7.3 chunks a second. Dropping a request doesn't cancel it in
/// llama-server, and a second slot doesn't help, because one request queues
/// all its inputs ahead of the query. So requests are kept short: in that
/// measurement a search waited about 2 s (up to 10 s) behind 3 s requests,
/// and about 0.2 s behind 0.5 s ones.
///
/// The indexer runs in its own process, so it can't see a search coming and
/// step aside; a short request is what bounds the wait.
const TARGET_REQUEST: std::time::Duration = std::time::Duration::from_millis(500);
/// The most inputs one request carries, however fast the server is.
const MAX_REQUEST_INPUTS: usize = 32;
/// Characters in a process's first request. The indexer runs as a new process
/// every 15 minutes, so this is where every run starts: the smallest budget, so
/// the first request is short on a slow board, and a fast machine doubles past
/// it within a few requests.
const FIRST_REQUEST_CHARS: usize = MIN_REQUEST_CHARS;
const MIN_REQUEST_CHARS: usize = 256;
const MAX_REQUEST_CHARS: usize = MAX_REQUEST_INPUTS * 2048;

/// Where the request starting at `start` ends: inputs up to `budget`
/// characters, at least one, at most [`MAX_REQUEST_INPUTS`].
fn request_end(texts: &[String], start: usize, budget: usize) -> usize {
    let mut end = start + 1;
    let mut chars = texts[start].len();
    while end < texts.len() && end - start < MAX_REQUEST_INPUTS && chars + texts[end].len() <= budget {
        chars += texts[end].len();
        end += 1;
    }
    end
}

/// The next budget after `chars` characters took `took`: what fits in
/// [`TARGET_REQUEST`] at that pace, at most double the last budget, so one
/// quick request of a few short inputs doesn't leap to a long one.
fn next_request_chars(budget: usize, chars: usize, took: std::time::Duration) -> usize {
    let fits = if took.is_zero() {
        usize::MAX
    } else {
        (chars as f64 * TARGET_REQUEST.as_secs_f64() / took.as_secs_f64()) as usize
    };
    fits.min(budget.saturating_mul(2)).clamp(MIN_REQUEST_CHARS, MAX_REQUEST_CHARS)
}

/// The embedder callers use. There is exactly one inference path, the HTTP
/// contract: the endpoint behind `VIRTUES_EMBED_URL` is llama-server or a BYO
/// server, and the box can't tell the difference.
///
/// Document embedding is background work (indexing, a model change, rescoring
/// days), and it is paced here so that every caller is: each request waits
/// while the CPU is near its throttle point (`thermal`), and is sized to take
/// about [`TARGET_REQUEST`]. Query embedding is what a person is waiting on,
/// and is never paced.
pub struct LocalEmbedder {
    inner: Arc<HttpEmbedder>,
    /// The stored vector width (= the vector column's dims), resolved from the
    /// endpoint/config at startup.
    stored_dim: usize,
    /// The character budget for this endpoint's next document request, from
    /// the last one's pace. Characters, not inputs, because inputs run from a
    /// few words to 2,048 characters. Per embedder, because during a model
    /// change one process talks to a fast current server and a slow next one.
    request_chars: AtomicUsize,
}

impl LocalEmbedder {
    pub async fn new() -> Result<Self> {
        Self::connect(EndpointConfig::current()).await
    }

    /// An embedder for a specific endpoint — the next one during a model change.
    pub(crate) async fn connect(cfg: EndpointConfig) -> Result<Self> {
        let http = HttpEmbedder::connect(cfg).await?;
        let stored_dim = http.stored_dim;
        Ok(Self { inner: Arc::new(http), stored_dim, request_chars: AtomicUsize::new(FIRST_REQUEST_CHARS) })
    }

    /// Embed a search **query** (asymmetric — applies the query prompt; empty
    /// for symmetric models like gte).
    pub async fn embed_query_async(&self, text: &str) -> Result<Vec<f32>> {
        self.inner.embed_query_async(text).await
    }

    /// Embed a batch of search **queries** in one call (multi-query fan-out).
    pub async fn embed_query_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.inner.embed_query_batch(texts).await
    }

    /// Embed a single stored **document/content** string.
    pub async fn embed_async(&self, text: &str) -> Result<Vec<f32>> {
        thermal::wait_until_cool().await;
        self.inner.embed_async(text).await
    }

    /// Embed a batch of **documents/content**, in requests sized to take about
    /// [`TARGET_REQUEST`] each. The vectors come back in input order. A failed
    /// request fails the call, and halves the size of the next.
    pub async fn embed_batch_async(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let mut out = Vec::with_capacity(texts.len());
        let mut start = 0;
        while start < texts.len() {
            thermal::wait_until_cool().await;
            let budget = self.request_chars.load(Ordering::Relaxed);
            let end = request_end(&texts, start, budget);
            let chars: usize = texts[start..end].iter().map(|t| t.len()).sum();
            let sent = std::time::Instant::now();
            match self.inner.embed_batch_async(texts[start..end].to_vec()).await {
                Ok(vectors) => {
                    self.request_chars.store(next_request_chars(budget, chars, sent.elapsed()), Ordering::Relaxed);
                    out.extend(vectors);
                }
                Err(e) => {
                    self.request_chars.store((budget / 2).max(MIN_REQUEST_CHARS), Ordering::Relaxed);
                    return Err(e);
                }
            }
            start = end;
        }
        Ok(out)
    }

    pub fn dimension(&self) -> usize {
        self.stored_dim
    }

    /// Which model actually produced these vectors — stamped onto every row it
    /// writes (`search_embeddings.model`).
    ///
    /// That column used to hold the literal `'embeddinggemma'`, written by the
    /// indexer and read by nobody. The only real guard against a model swap is
    /// dimensional, so a BYO embedder of the SAME width could be swapped in
    /// silently: its vectors land in a different geometry from their neighbours,
    /// cosine between them means nothing, and the index degrades with no error
    /// anywhere. Recording the truth is what makes that detectable — and it is
    /// what lets a user bring their own model at all.
    pub fn model_id(&self) -> String {
        self.inner.model_id()
    }

    fn backend_label(&self) -> &'static str {
        "http-contract"
    }
}

impl Embedder for LocalEmbedder {
    fn dimension(&self) -> usize {
        self.stored_dim
    }
}

// `validate_native_dim` lived here. It rejected any vector that wasn't 768-d,
// with the message "check the sidecar's GGUF is EmbeddingGemma-300M" — a single
// function that made "bring your own model" false. The width is now PROBED at
// startup and checked against itself; see `HttpEmbedder::connect`.

pub(crate) fn resolve_base_url() -> String {
    EndpointConfig::current().base_url
}

/// Probe the currently-configured embedding endpoint WITHOUT the boot-time
/// fingerprint guard. `configure-inference` needs to inspect an endpoint whose
/// model may have changed — the exact case `LocalEmbedder::new` refuses — so it
/// can't go through the normal constructor. Returns the freshly-computed
/// fingerprint and the endpoint's native dims.
pub async fn probe_current_endpoint() -> Result<(String, usize)> {
    let cfg = EndpointConfig::current();
    let vecs = probe_vectors(&cfg.base_url, &cfg.model).await?;
    let dims = vecs[0].len();
    Ok((fingerprint_vectors(&vecs), dims))
}

/// The fingerprint probes' NATIVE vectors from any endpoint, in probe order.
/// `configure-inference --embed-url` compares two endpoints with these: the
/// same model served by a different build (CPU → GPU) differs by float noise,
/// which changes the exact fingerprint but not the geometry.
pub async fn probe_vectors(base_url: &str, model: &str) -> Result<Vec<Vec<f32>>> {
    crate::http_client::ensure_crypto_provider();
    let base_url = base_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let resp = client
        .post(format!("{base_url}/v1/embeddings"))
        .json(&serde_json::json!({ "input": FINGERPRINT_PROBES, "model": model }))
        .send()
        .await
        .with_context(|| format!("probing embedding endpoint {base_url}"))?
        .error_for_status()
        .with_context(|| format!("probing embedding endpoint {base_url}"))?;
    let body: EmbeddingsResponse =
        resp.json().await.context("parsing /v1/embeddings response")?;
    if body.data.len() != FINGERPRINT_PROBES.len() {
        return Err(anyhow!(
            "endpoint returned {} vectors for {} probe strings",
            body.data.len(),
            FINGERPRINT_PROBES.len()
        ));
    }
    let mut rows = body.data;
    rows.sort_by_key(|r| r.index);
    let vecs: Vec<Vec<f32>> = rows.into_iter().map(|r| r.embedding).collect();
    if vecs.first().map(|v| v.len()).unwrap_or(0) == 0 {
        return Err(anyhow!("endpoint returned empty vectors"));
    }
    Ok(vecs)
}

/// How long a built embedder is trusted before the next caller builds it again.
/// Building is what checks the endpoint: its width, the model it serves, and the
/// pinned fingerprint. A server that built it once would never notice a model
/// swapped behind it while it ran, and would search with the new model's vectors
/// until it restarted.
const REVERIFY_AFTER: std::time::Duration = std::time::Duration::from_secs(5 * 60);

static EMBEDDER: Mutex<Option<(Arc<LocalEmbedder>, std::time::Instant)>> = Mutex::const_new(None);

pub async fn get_embedder() -> Result<Arc<LocalEmbedder>> {
    let mut slot = EMBEDDER.lock().await;
    if let Some((embedder, built)) = slot.as_ref() {
        if built.elapsed() < REVERIFY_AFTER {
            return Ok(embedder.clone());
        }
    }
    let first = slot.is_none();
    // A failed check leaves nothing cached, so every caller sees the failure until
    // the endpoint passes again.
    *slot = None;
    let start = std::time::Instant::now();
    let embedder = Arc::new(LocalEmbedder::new().await?);
    if first {
        tracing::info!(
            "Embedder ready in {:.1}s (backend={}, dim={})",
            start.elapsed().as_secs_f64(),
            embedder.backend_label(),
            embedder.dimension()
        );
    } else {
        tracing::debug!(dim = embedder.dimension(), "embedder re-verified");
    }
    *slot = Some((embedder.clone(), std::time::Instant::now()));
    Ok(embedder)
}

/// Drop the cached embedder, so the next caller builds one from the current
/// configuration. A finished model change calls this the moment the new index
/// is live.
pub(crate) async fn invalidate_embedder() {
    *EMBEDDER.lock().await = None;
}

/// The embedder, checked against the model the index was built with — what
/// every search path needs before it embeds a query.
///
/// A mismatch can mean this process holds an embedder from before a model
/// change finished (the cache lives five minutes), so it rebuilds once from the
/// current configuration before giving up. A mismatch that survives the rebuild
/// is a real one, and the error says what to do.
pub async fn searchable_embedder(pool: &sqlx::PgPool) -> Result<Arc<LocalEmbedder>> {
    let embedder = get_embedder().await?;
    if matches_index(pool, &embedder).await.is_ok() {
        return Ok(embedder);
    }
    invalidate_embedder().await;
    let embedder = get_embedder().await?;
    matches_index(pool, &embedder).await?;
    Ok(embedder)
}

async fn matches_index(pool: &sqlx::PgPool, e: &LocalEmbedder) -> Result<()> {
    super::indexer::check_index_geometry(pool, &e.model_id(), e.dimension() as i32).await
}

/// Where an embedding server sits relative to the owner's network. Your server
/// sends it the text of everything it indexes, so a public one means that text
/// leaves your network (Settings → Search, `virtues doctor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Locality {
    /// Every address the host resolves to is on this machine, the LAN or a VPN.
    Local,
    /// At least one address is public.
    Public,
    /// The host couldn't be looked up, so there is no answer either way.
    Unknown,
}

/// The host of an `http(s)://host[:port][/path]` URL, port stripped, with any
/// IPv6 brackets kept. For display.
pub fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or(rest);
    match authority.rfind(']') {
        Some(end) => &authority[..=end],
        None => authority.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(authority, |(h, _)| h),
    }
}

/// Classify an embedding server's URL by looking its host up now, since DNS can
/// change after setup. Loopback, RFC 1918, link-local, CGNAT (Tailscale) and
/// IPv6 unique-local and link-local count as local. The installer keeps its own
/// copy of this rule (`mode::confirm_destination`), since it can't depend on
/// this crate: change one, change both.
pub async fn locality(url: &str) -> Locality {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or(rest);
    // A port is whatever follows the last ':' outside an IPv6 literal's
    // brackets: `[::1]:8080` has one, `[::1]` and `host` don't.
    let has_port = match authority.rfind(']') {
        Some(end) => authority[end..].contains(':'),
        None => authority.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()),
    };
    let lookup = if has_port { authority.to_string() } else { format!("{authority}:80") };
    let Ok(addrs) = tokio::net::lookup_host(&lookup).await else {
        return Locality::Unknown;
    };
    let addrs: Vec<std::net::IpAddr> = addrs.map(|s| s.ip()).collect();
    let local = |ip: &std::net::IpAddr| match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        // Loopback, unique-local (fc00::/7) and link-local (fe80::/10).
        std::net::IpAddr::V6(v6) => {
            let s0 = v6.segments()[0];
            v6.is_loopback() || (s0 & 0xfe00) == 0xfc00 || (s0 & 0xffc0) == 0xfe80
        }
    };
    if addrs.is_empty() {
        Locality::Unknown
    } else if addrs.iter().all(local) {
        Locality::Local
    } else {
        Locality::Public
    }
}

#[cfg(test)]
mod locality_tests {
    use super::{locality, url_host, Locality};

    #[test]
    fn url_host_strips_scheme_port_and_path() {
        assert_eq!(url_host("https://embed.example.com:8443/v1"), "embed.example.com");
        assert_eq!(url_host("http://127.0.0.1:18181"), "127.0.0.1");
        assert_eq!(url_host("http://[fd7a::1]:8080"), "[fd7a::1]");
        assert_eq!(url_host("http://nas.local"), "nas.local");
    }

    // IP literals resolve without DNS, so these never touch the network.
    #[tokio::test]
    async fn literals_are_classified() {
        assert_eq!(locality("http://127.0.0.1:18181").await, Locality::Local);
        assert_eq!(locality("http://192.168.1.20:8080").await, Locality::Local);
        assert_eq!(locality("http://100.101.102.103").await, Locality::Local);
        assert_eq!(locality("http://[fd7a::1]:8080").await, Locality::Local);
        assert_eq!(locality("https://203.0.113.7").await, Locality::Public);
        assert_eq!(locality("https://[2001:db8::1]:443").await, Locality::Public);
    }
}

#[cfg(test)]
mod pacing_tests {
    use super::*;
    use std::time::Duration;

    fn texts(lens: &[usize]) -> Vec<String> {
        lens.iter().map(|n| "a".repeat(*n)).collect()
    }

    #[test]
    fn a_request_takes_inputs_up_to_its_budget_and_always_one() {
        let t = texts(&[300, 300, 300, 300, 2048, 10]);
        assert_eq!(request_end(&t, 0, 1024), 3, "three 300-char inputs fit in 1024");
        assert_eq!(request_end(&t, 4, 1024), 5, "an input over budget still goes, alone");
        let many = texts(&[1; 100]);
        assert_eq!(request_end(&many, 0, usize::MAX), MAX_REQUEST_INPUTS);
    }

    #[test]
    fn the_budget_follows_the_pace_and_grows_at_most_double() {
        // A Dragon at two threads: about 300 chars a second, so a request of
        // TARGET_REQUEST carries 150 characters, and the floor raises that.
        assert_eq!(next_request_chars(1024, 900, TARGET_REQUEST * 6), MIN_REQUEST_CHARS);
        // A board three times faster: 900 chars a second.
        assert_eq!(next_request_chars(1024, 900, TARGET_REQUEST * 2), 450);
        // A fast machine doubles each request rather than leaping.
        assert_eq!(next_request_chars(1024, 1000, Duration::from_millis(20)), 2048);
        assert_eq!(next_request_chars(MAX_REQUEST_CHARS, 1000, Duration::from_millis(1)), MAX_REQUEST_CHARS);
        // Very slow, or a single long input: never below the floor.
        assert_eq!(next_request_chars(1024, 2048, Duration::from_secs(60)), MIN_REQUEST_CHARS);
        assert_eq!(next_request_chars(1024, 10, Duration::ZERO), 2048);
    }
}
