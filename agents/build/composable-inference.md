# Composable Inference

How the box gets embeddings, and how the search index protects itself
against vectors from a model it was not built with. Code:
`tools/virtues-installer/src/mode.rs` (the choice, validation, fingerprint),
`tools/virtues-installer/src/install.rs` (the env it writes),
`virtues-core/src/search/embedder.rs` (the boot guard, widths),
`virtues-core/src/database/mod.rs::ensure_embedding_dims`,
`virtues-core/src/cli/{configure_inference,reindex}.rs`.

## Architecture overview

Virtues calls one HTTP API, an OpenAI-style `/v1/embeddings` endpoint.
Search doesn't rerank: the fused dense + BM25 order is the ranking
(`search::query` has the measurements). Where the endpoint comes from is
decided once, at install (`InferenceMode`):

| Mode | Where | Serves | Chosen by |
|---|---|---|---|
| **Bundled** | any machine; the default, and the picker's recommended choice | the CPU `llama-server` sidecar we build and smoke-test in CI, on `:18181`, running the model pinned as `EMBED_GGUF` at its native width, kept current by `virtues upgrade` ([model-migration.md](model-migration.md)) | the interactive picker, or `VIRTUES_INFERENCE=bundled` |
| **Manual** | a machine with its own embedding server | whatever the user runs: llama.cpp, Ollama, LM Studio, a vendor NPU server | the picker: recipes, then URLs, a probe, and a pinned fingerprint |

**There is no managed GPU or NPU mode.** We never install or look after
inference software on machines we cannot test. Either it is the CPU engine
with no hardware variance, or the user owns the endpoint and we validate it
at install time.

## The env contract

Written by the installer into the box env file; read by core.

| Variable | Bundled | Manual |
|---|---|---|
| `VIRTUES_INFERENCE` | `bundled` | `manual` |
| `VIRTUES_EMBED_URL` | `http://127.0.0.1:18181` | user's |
| `VIRTUES_EMBED_MODEL` | — | model name sent in every request |
| `VIRTUES_EMBED_FINGERPRINT` | — | pinned at install |
| `VIRTUES_EMBED_DIMS` | — (native width) | probed native width |
| `VIRTUES_EMBED_QUERY_PROMPT` / `_DOC_PROMPT` | the bundled model's | resolved by the installer |

- **Local-only.** Manual mode refuses a public embedding endpoint
  (`mode.rs::ensure_local`: loopback, RFC1918, link-local, CGNAT `100.64/10`
  and IPv6 ULA pass). This is the "no cloud embedding APIs" rule.
  `VIRTUES_ALLOW_REMOTE_INFERENCE=1` is the logged override.
- **Validation runs before any system mutation**: the dims probe, a p50
  latency check, and the fingerprint.
- **Prompt prefixes are a property of the model**, so they are configured
  next to it and never defaulted. Unset means no prefix, the only safe
  assumption about an unknown model. The installer resolves them in order:
  explicit env, the model's own `config_sentence_transformers.json`, a small
  family table, none. It writes them quoted so trailing spaces survive.

## Widths

A width is a property of a model; nothing in the binary asserts one.

- **The index remembers its width** in `search_index_meta.dim`, recorded by
  the first embed. Bringup sizes the columns from that, never from a
  constant and never from the network, because it runs on boxes whose
  embedder is down.
- **Stored width = the model's native width**, unless `VIRTUES_EMBED_DIMS`
  asks to truncate. Truncation is safe only for Matryoshka-trained models
  and destroys any other, so it is opt-in per model. Bundled stores the
  native width because truncating cost recall in our eval.
- **The columns are `halfvec`.** pgvector's HNSW caps `halfvec` at 4000 dims
  (`MAX_INDEXED_DIM`). `search_vectors`, `search_topic_cache` and
  `app_projects.centroid` share one geometry and are resized together;
  `ensure_embedding_dims` checks all three.
- **One model per index.** Two models' vectors are in different geometries,
  and the cosine between them means nothing. `ensure_embedding_dims` refuses
  to change the width of a populated index; that is a re-embed.

## The boot guard and recovery

In Manual mode the embedder re-embeds two fixed probe strings at boot and
refuses to serve if their fingerprint differs from
`VIRTUES_EMBED_FINGERPRINT`. A mismatch **stops all writes until the user
chooses a recovery**. Recovery is never automatic or silent.

| Command | When | What it does |
|---|---|---|
| `virtues configure-inference` | the model behind a Manual endpoint changed | re-probes (bypassing the guard), reports fingerprint and dims changes, and on confirmation wipes the derived index, re-pins fingerprint and dims, and re-embeds |
| `virtues configure-inference --embed-url URL` | moving search to another embedding server | keeps the index when the new server runs the same model, compared by probe-vector cosine (`SAME_MODEL_COSINE`), or when nothing is indexed yet; otherwise rebuilds after confirmation |
| `virtues reindex` | same model, index stale or a schema change needs a re-embed | wipes vectors **and** BM25, resizes, re-embeds; works in every mode |

All of them wipe the **derived** index only. Source rows are never touched,
and all copy describes embeddings as a cache.

## Chunking and indexing

- **~128-token windows**: 96 words, 14-word overlap, 2048-char cap
  (`search/indexer.rs`). Short personal records are usually one window.
- **Drain mode.** The `embedding-index` skill loops full batches under a pg
  advisory lock with a 2-hour internal ceiling, and its `SKILL.md` raises
  its limit to 7500 seconds so the runner does not kill it mid-drain.

## Traps

- **Ollama routes by model name**: `"model": "default"` returns 404. That is
  why `VIRTUES_EMBED_MODEL` exists and is passed through picker, probes, env
  and every runtime request. Install-time and boot-time fingerprint requests
  must be **byte-identical**, or the guard compares different things.
- **The fingerprint has two copies**, installer `mode.rs` and core
  `embedder.rs`, because the installer cannot depend on the core crate. Both
  quantize each component to `(x * 10000).round() as i32` LE bytes before
  SHA-256. Change one, change both.
- **The skill runner's default subprocess timeout is 300s**
  (`skill_runner/limits.rs`); a long-running skill declares its own limit.
  The concurrency gate (`has_active_run`) treats a `running` row older than
  600s as dead, so for anything longer the skill's own advisory lock is what
  prevents a second concurrent run.
- **`curl | sh` cannot prompt on stdin**; cliclack reads `/dev/tty`
  directly. No TTY and no env override is a clear error, never a hang.
- **The bundled sidecar runs on the CPU (`-ngl 0`)**, because the bundled
  model's activations overflow fp16. How a discrete GPU compares is
  unmeasured, so the accelerator guide promises no number.
