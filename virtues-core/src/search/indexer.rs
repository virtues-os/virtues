//! Background embedding indexer.
//!
//! Processes records from searchable record types, embeds them through the box's
//! embedding endpoint (`embedder.rs`), and stores them in `search_embeddings` +
//! `search_vectors` (pgvector `halfvec`, as wide as the model, with an HNSW
//! cosine index).
//!
//! The backlog is worked newest first: every record type's last [`RECENT_DAYS`]
//! days, then everything older (see [`PASSES`]).

use anyhow::Result;
use chrono::{DateTime, Utc};
use pgvector::Vector;
use sqlx::PgPool;
use std::collections::HashMap;
use virtues_registry::record_types::RecordType;

use super::embedder::{get_embedder, LocalEmbedder};

/// Maximum records to process per record type per batch (memory bound — rows are
/// held in memory while their chunks embed).
const BATCH_SIZE: i64 = 500;

/// How many days back the first pass reaches. Rows dated in that window are
/// indexed before anything older, so a new server can search its last month
/// while years of history wait. A message's id says nothing about its age (a
/// Mac message's id is a UUIDv5 hash), so the order comes from each
/// record type's `timestamp_sql`.
const RECENT_DAYS: i64 = 30;

/// Searchable record types indexed ahead of the rest in each pass: the pages you
/// wrote, the articles your server writes about days and people, the events a
/// day is made of, and your chats and highlights. Mail, messages, transcripts,
/// documents and the rest follow in registry order.
const INDEXED_FIRST: [&str; 6] = [
    "app_page",
    "wiki_article",
    "wiki_event",
    "calendar_event",
    "app_chat",
    "document_marginalia",
];

/// A slice of one record type's backlog, cut by the date its `timestamp_sql`
/// gives each row. The three slices cover every row exactly once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Band {
    /// Dated on or after the cutoff, which includes what is still to come,
    /// such as next week's calendar.
    Recent,
    /// No date. Of the searchable record types, only wiki articles about
    /// something other than a day have none, and they describe the present.
    Undated,
    /// Dated before the cutoff.
    Older,
}

/// The order the drain works in: the recent and undated rows of every
/// record type, then the older rows of every record type. Within a pass the
/// record types go in [`INDEXED_FIRST`] order.
const PASSES: [&[Band]; 2] = [&[Band::Recent, Band::Undated], &[Band::Older]];

/// How much text is embedded before its vectors are written. A run can be
/// killed at any point (the skill's time limit, a restart), and everything not
/// yet written is embedded again by the next one. A slice has to be small
/// enough to finish inside the gap between [`MAX_DRAIN_DURATION`] and that
/// limit on a CPU-only server: this is about 100 chunks.
const SLICE_CHARS: usize = 60_000;

/// Wall-clock ceiling for one invocation in drain mode. A fresh corpus drains
/// in one long run (~200 windows/sec sustained), but a wedged state — embedder
/// returning instantly-failing results, a table that never shrinks — must not
/// run forever. Checked between slices, so one slice may overshoot it.
const MAX_DRAIN_DURATION: std::time::Duration = std::time::Duration::from_secs(2 * 60 * 60);

/// Advisory lock key for the single-flight guard (arbitrary but stable —
/// ASCII "embidx01" as i64). The runner's own concurrency gate treats runs as
/// stale after 10 minutes, so a multi-hour drain would otherwise race a later
/// cron tick and double-index.
const INDEXER_LOCK_KEY: i64 = 0x656d_6269_6478_3031;

/// The geometry the index was built in, as (model, width), or `None` if nothing
/// has recorded one: a fresh box, or the first run after a reindex.
pub(super) async fn recorded_geometry(pool: &PgPool) -> Result<Option<(String, i32)>> {
    let recorded: Option<(Option<String>, Option<i32>)> =
        sqlx::query_as("SELECT model, dim FROM search_index_meta WHERE singleton")
            .fetch_optional(pool)
            .await?;
    Ok(match recorded {
        Some((Some(model), Some(dim))) => Some((model, dim)),
        _ => None,
    })
}

/// Refuse an embedder that is not the one the index was built with. A different
/// width or a different model puts its vectors in a space the stored ones do not
/// share: cosine between them means nothing, so written vectors would rot the
/// index and query vectors would rank it at random, with no error anywhere.
fn ensure_same_geometry(built: &(String, i32), model: &str, dim: i32) -> Result<()> {
    let (prev_model, prev_dim) = built;
    if *prev_dim == dim && same_model(prev_model, model) {
        return Ok(());
    }
    Err(anyhow::anyhow!(
        "the search index was built with {prev_model} at {prev_dim}-d, but the \
         embedding endpoint now serves {model} at {dim}-d.\n\n\
         Vectors from two models live in different geometries — the distance \
         between them is meaningless, so mixing them would quietly rot every \
         search result rather than fail loudly.\n\n\
         Run `virtues reindex` to rebuild the index with the new model \
         (your source data is untouched — embeddings are a cache)."
    ))
}

/// Whether two served model ids name the same model.
///
/// llama.cpp reports the `-m` path it was started with, so one `.gguf` file
/// served from two folders gets two ids: a dev checkout's `.data/models/` and an
/// installed server's models folder both serve the same file on the same port,
/// and whichever started first decides the id. For `.gguf` ids the file name is
/// the identity. Other ids (`org/model` names from Ollama, TEI or vLLM) compare
/// whole, because there the part before the slash is part of the name.
pub(crate) fn same_model(a: &str, b: &str) -> bool {
    fn gguf_file(id: &str) -> Option<&str> {
        id.to_ascii_lowercase()
            .ends_with(".gguf")
            .then(|| id.rsplit(['/', '\\']).next().unwrap_or(id))
    }
    match (gguf_file(a), gguf_file(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Before searching: is the embedder the one the index was built with? An index
/// with no recorded geometry has nothing to disagree with.
pub(crate) async fn check_index_geometry(pool: &PgPool, model: &str, dim: i32) -> Result<()> {
    match recorded_geometry(pool).await? {
        Some(built) => ensure_same_geometry(&built, model, dim),
        None => Ok(()),
    }
}

/// Establish, or verify, the geometry the index lives in.
///
/// **Empty index** → it has no geometry yet. Record what the endpoint is actually
/// serving and size the vector columns to it. This is the only moment a model may
/// be adopted, and it is safe precisely because there is nothing to contradict.
/// Bringup cannot do the sizing: it reads the width from the record this writes,
/// so on a fresh box, or after a reindex, it finds none and leaves the columns at
/// their old width (the migrations' 256 on a fresh box).
///
/// **Populated index** → the geometry is already decided, and the endpoint must
/// still agree with it (`ensure_same_geometry`). Refuse, and say what to do
/// about it.
///
/// Either way the columns are then held to the recorded width. A width recorded
/// without its columns ever being sized (a resize that failed partway, or a box
/// whose first embed predates this) would otherwise fail every insert until a
/// restart. When the columns already match, this is four catalog reads.
///
/// This is what makes "bring your own model" true rather than merely claimed.
pub(crate) async fn reconcile_index_geometry(pool: &PgPool, model: &str, dim: i32) -> Result<()> {
    match recorded_geometry(pool).await? {
        // Geometry established. It must not move under us.
        Some(built) => ensure_same_geometry(&built, model, dim)?,
        // No geometry yet: a fresh box, or the first run after a reindex. Adopt the
        // endpoint we actually have, and record the truth about it.
        None => {
            let empty: i64 = sqlx::query_scalar("SELECT count(*) FROM search_vectors")
                .fetch_one(pool)
                .await?;
            if empty > 0 {
                // Vectors with no recorded geometry: they predate this bookkeeping
                // (built by the old hardcoded path). Adopt rather than destroy —
                // the width is whatever the column says, and it has not changed.
                tracing::warn!(
                    %model, dim,
                    "index has vectors but no recorded geometry (pre-existing); adopting"
                );
            }
            sqlx::query(
                "INSERT INTO search_index_meta (singleton, model, dim) \
                 VALUES (TRUE, $1, $2) \
                 ON CONFLICT (singleton) DO UPDATE SET \
                   model = EXCLUDED.model, dim = EXCLUDED.dim",
            )
            .bind(model)
            .bind(dim)
            .execute(pool)
            .await?;
            tracing::info!(%model, dim, "search index geometry recorded");
        }
    }
    crate::database::Database::from_pool(pool.clone())
        .ensure_embedding_dims()
        .await?;
    Ok(())
}

/// The indexer's single-flight lock. Whoever holds it is the only writer of the
/// index: a 15-min cron tick landing mid-drain must no-op cleanly, not start a
/// second indexer against the same tables, and `virtues reindex` must not have
/// the box's indexer write between its wipe and its re-embed.
///
/// A session advisory lock on a connection detached from the pool. Dropping this
/// drops the connection, which closes it and releases the lock on every exit
/// path (including `?` early returns).
pub(crate) struct IndexerLock(#[allow(dead_code)] sqlx::PgConnection);

impl IndexerLock {
    /// The lock, or `None` if another run holds it.
    pub(crate) async fn try_acquire(pool: &PgPool) -> Result<Option<Self>> {
        let mut conn = pool.acquire().await?.detach();
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(INDEXER_LOCK_KEY)
            .fetch_one(&mut conn)
            .await?;
        Ok(acquired.then_some(Self(conn)))
    }
}

/// Run one cycle of the embedding indexer, unless another run is already going:
/// index what's new, then continue a model change if one is under way
/// (`next_index`), in the time the drain left.
pub async fn run_embedding_job(pool: &PgPool) -> Result<u64> {
    let Some(lock) = IndexerLock::try_acquire(pool).await? else {
        tracing::info!("Embedding indexer: another run holds the advisory lock; skipping");
        return Ok(0);
    };
    let started = std::time::Instant::now();
    // A current server that is down must not stop the move away from it.
    let drained = drain(pool, &lock).await;
    match super::next_index::step(pool, &lock, started + MAX_DRAIN_DURATION).await {
        Ok(super::next_index::Progress::Idle) => {}
        Ok(p) => tracing::info!(progress = ?p, "search model change"),
        Err(e) => tracing::error!(error = %format!("{e:#}"), "search model change failed this run"),
    }
    drained
}

/// Index everything not yet indexed, for a caller holding the indexer lock.
///
/// Drain semantics: for each pass, record type and band we loop batches
/// back-to-back until a short batch signals that slice of the backlog is empty
/// (or [`MAX_DRAIN_DURATION`] trips). One invocation therefore drains an entire
/// onboarding backlog in hours instead of trickling `BATCH_SIZE` records per
/// 15-minute cron tick. No sleep between batches: the embedder paces its own
/// requests (see `LocalEmbedder::embed_batch_async`).
///
/// Nothing about progress is stored. Each run starts again from the newest
/// rows and finds what is left by the backlog query alone, so a run cut short
/// by the ceiling or a restart resumes on the next one, and a run with nothing
/// to do writes nothing.
pub(crate) async fn drain(pool: &PgPool, _lock: &IndexerLock) -> Result<u64> {
    let embedder = get_embedder().await?;
    drain_with(pool, &embedder, BATCH_SIZE).await
}

/// [`drain`] with the embedder and batch size given, so a test can run the
/// real loop against a stand-in endpoint in small batches.
async fn drain_with(
    pool: &PgPool,
    embedder: &std::sync::Arc<LocalEmbedder>,
    batch_size: i64,
) -> Result<u64> {
    // Before writing a single vector: is this the model the index was built with?
    //
    // Two models can share a width and mean entirely different things by it. Mixing
    // them is silent corruption — the vectors land in different geometries, cosine
    // between them is noise, and nothing anywhere errors. The old code could not
    // even ask: `search_embeddings.model` was the literal 'embeddinggemma', written
    // by this function and read by nobody.
    reconcile_index_geometry(pool, &embedder.model_id(), embedder.dimension() as i32).await?;

    let searchable = in_index_order(
        virtues_registry::record_types::registered_record_types()
            .into_iter()
            .filter(|o| o.embedding.is_some())
            .collect(),
    );

    tracing::debug!("Embedding indexer: checking {} record types", searchable.len());

    let started = std::time::Instant::now();
    let mut total_embedded = 0u64;

    // Before any draining, so a run that stops at the drain ceiling still
    // dates every record type.
    if !DATES_BACKFILLED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        for record_type in &searchable {
            let config = record_type.embedding.as_ref().unwrap();
            let ts = prefix_col(config.timestamp_sql);
            match backfill_dates(pool, record_type.name, record_type.table_name, &ts).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(record_type = record_type.name, dated = n, "backfilled chunk dates"),
                Err(e) => tracing::error!(
                    record_type = record_type.name,
                    error = %e,
                    "could not backfill chunk dates"
                ),
            }
        }
    }

    // Rows that have LEFT the scope, evicted before the drain.
    //
    // `embed_where` is a scope, and a scope can be left: a bookmark is
    // tombstoned when the browser it came from drops it, a page's `kind`
    // changes, a record's text is emptied. The backlog query only ever
    // finds rows to ADD, so the index could grow into a scope and never
    // leave it. On 2026-09-21 four bookmarks the owner had deleted in
    // their browser were still being returned to chat and to ⌘K, while
    // the room that owns them hid all four.
    //
    // Deliberately narrow: this evicts rows that still EXIST and no longer
    // qualify. A record deleted outright is somebody else's job — trash
    // clears its own index rows eagerly, and orphaned document chunks have
    // their own sweep — because "the row is gone" and "the row moved out
    // of scope" fail differently and should not share one blunt DELETE.
    for record_type in &searchable {
        let Some(scope) = record_type.embedding.as_ref().and_then(|c| c.embed_where) else {
            continue;
        };
        match evict_out_of_scope(pool, record_type.name, record_type.table_name, scope).await {
            Ok(0) => {}
            Ok(n) => tracing::info!(
                record_type = record_type.name,
                evicted = n,
                "records left the record type's scope; their embeddings are gone"
            ),
            // An eviction failure must not stop the run: indexing what is
            // missing matters more than removing what is stale.
            Err(e) => tracing::error!(
                record_type = record_type.name,
                error = %e,
                "could not evict out-of-scope embeddings"
            ),
        }
    }

    // One cutoff for the whole run, so no row moves between bands while the
    // run works through them.
    let cutoff = Utc::now() - chrono::Duration::days(RECENT_DAYS);
    let mut records_this_run = 0u64;

    'passes: for bands in PASSES {
        for record_type in &searchable {
            for &band in bands {
                // Keep pulling batches while they come back full. A short
                // batch means this band of this record type is drained.
                let mut after: Option<Cursor> = None;
                let mut batches_run = 0u64;
                loop {
                    let rows =
                        fetch_backlog(pool, record_type, band, cutoff, after.as_ref(), batch_size)
                            .await?;
                    let Some(last) = rows.last() else { break };
                    after = Some(Cursor { ts: last.ts, id: last.id.clone() });
                    for slice in slices(&rows) {
                        if started.elapsed() >= MAX_DRAIN_DURATION {
                            tracing::warn!(
                                record_type = record_type.name,
                                band = ?band,
                                records = records_this_run,
                                "Embedding indexer: {}s drain ceiling reached; stopping — the \
                                 remaining backlog resumes on the next cron tick",
                                MAX_DRAIN_DURATION.as_secs(),
                            );
                            break 'passes;
                        }
                        total_embedded += embed_rows(
                            pool,
                            embedder,
                            record_type.name,
                            record_type.table_name,
                            slice,
                        )
                        .await?;
                    }
                    records_this_run += rows.len() as u64;
                    batches_run += 1;

                    if batches_run.is_multiple_of(10) {
                        let elapsed = started.elapsed().as_secs_f64().max(0.001);
                        tracing::info!(
                            "Embedding indexer: {} ({:?}) — {} records this run ({:.0} records/sec)",
                            record_type.name,
                            band,
                            records_this_run,
                            records_this_run as f64 / elapsed,
                        );
                    }

                    if (rows.len() as i64) < batch_size {
                        break;
                    }
                    // Full batch — likely more remain; continue immediately, yielding
                    // so we don't monopolize the executor between batches.
                    tokio::task::yield_now().await;
                }
            }
        }
    }

    if total_embedded > 0 {
        tracing::info!("Embedding indexer: {} total records embedded", total_embedded);
    } else {
        tracing::debug!("Embedding indexer: no new records to embed");
    }

    Ok(total_embedded)
}

/// Cut a batch, in order, into runs of about [`SLICE_CHARS`] of text. A record
/// longer than that gets a slice to itself.
fn slices(mut rows: &[BacklogRow]) -> impl Iterator<Item = &[BacklogRow]> {
    std::iter::from_fn(move || {
        if rows.is_empty() {
            return None;
        }
        let mut chars = 0;
        let end = rows
            .iter()
            .position(|row| {
                chars += row.embed_text.as_deref().map_or(0, str::len);
                chars > SLICE_CHARS
            })
            .map_or(rows.len(), |over| over.max(1));
        let (slice, rest) = rows.split_at(end);
        rows = rest;
        Some(slice)
    })
}

/// The searchable record types with [`INDEXED_FIRST`] at the front, in that
/// order, and the rest after them in the order given.
fn in_index_order(mut searchable: Vec<RecordType>) -> Vec<RecordType> {
    searchable.sort_by_key(|o| {
        INDEXED_FIRST
            .iter()
            .position(|first| *first == o.name)
            .unwrap_or(INDEXED_FIRST.len())
    });
    searchable
}

/// One record of the backlog, with the text to embed and the fields stored
/// beside it.
#[derive(sqlx::FromRow)]
struct BacklogRow {
    id: String,
    embed_text: Option<String>,
    title: Option<String>,
    preview: Option<String>,
    author: Option<String>,
    ts: Option<DateTime<Utc>>,
    doc_hash: Option<String>,
}

/// The last row of the previous batch. The next batch starts after it in the
/// band's order, so a batch scans only rows it has not seen.
///
/// Starting from the top every time rescans the rows already done. Halfway
/// through two million synthetic messages that was 7 to 16 seconds a batch,
/// against 2 ms with a cursor. A row that cannot be embedded is also passed
/// over until the next run, instead of coming back in every batch.
struct Cursor {
    ts: Option<DateTime<Utc>>,
    id: String,
}

/// One batch of `record_type`'s backlog in `band`, newest first, starting after
/// `after`.
///
/// Every table that grows large has a btree on the column its `timestamp_sql`
/// names, so the walk is an index range scan and the `t.id` tie-break is an
/// incremental sort over it. `data_content_document`, wiki articles and
/// highlights have no such index and are sorted in full; those tables stay
/// small.
async fn fetch_backlog(
    pool: &PgPool,
    record_type: &RecordType,
    band: Band,
    cutoff: DateTime<Utc>,
    after: Option<&Cursor>,
    limit: i64,
) -> Result<Vec<BacklogRow>> {
    let config = record_type
        .embedding
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("{} is not searchable", record_type.name))?;
    let title_sql = config
        .title_sql
        .map(prefix_col)
        .unwrap_or_else(|| "NULL".to_string());
    let preview_sql = prefix_col(config.preview_sql);
    let author_sql = config
        .author_sql
        .map(prefix_col)
        .unwrap_or_else(|| "NULL".to_string());
    // The same text in the select, the band, the order and the cursor. A
    // cast to the type a column already has is dropped by the parser, so a
    // plain column still matches its index.
    let ts = format!("({})::timestamptz", prefix_col(config.timestamp_sql));

    // $1 record type, $2 limit; a dated band then takes $3 cutoff and the
    // cursor as $4, $5; the undated band takes only the cursor's id, as $3.
    let (band_where, after_where, order) = match band {
        Band::Recent | Band::Older => (
            format!("AND {ts} {} $3", if band == Band::Recent { ">=" } else { "<" }),
            if after.is_some() { format!("AND ({ts}, t.id) < ($4, $5)") } else { String::new() },
            format!("{ts} DESC, t.id DESC"),
        ),
        Band::Undated => (
            format!("AND {ts} IS NULL"),
            if after.is_some() { "AND t.id < $3".to_string() } else { String::new() },
            "t.id DESC".to_string(),
        ),
    };

    // The backlog is "never indexed OR indexed from different text".
    //
    // It used to be only the former — `WHERE se.id IS NULL` — which meant a
    // record was embedded once and never reconsidered. Edit a page and search
    // answered with the version you first wrote; add a message to a chat and
    // the chat's document froze at whatever it said the first time. That second
    // one is fatal now that a chat IS a document: its text is its messages, and
    // messages arrive.
    //
    // `doc_hash` is computed by Postgres from the same expression that produces
    // the text, so the freshness check and the writer cannot disagree about
    // what the document said. `md5` is change-detection, not security.
    //
    // The join pins `chunk_index = 0` so a multi-chunk record is one row here,
    // not N.
    //
    // The timestamp comes back typed. Its text form ('2026-10-02 18:02:52+00')
    // is not RFC 3339, and parsing it as such stored no date on any chunk, so
    // every date-filtered search returned nothing.
    //
    // The staleness test is PARENTHESISED before `embed_where` is appended,
    // and that is load-bearing rather than tidy. The test is a disjunction —
    // never indexed OR indexed from different text — so splicing a scope
    // onto the end unparenthesised would parse as
    //   se.id IS NULL OR (doc_hash differs AND kind = 'page')
    // by operator precedence. Every never-indexed row of the *other*
    // record type would satisfy the left branch and get embedded under the
    // wrong name, which is precisely the double-indexing the scope exists
    // to prevent — and it would report success while doing it.
    let embed_text_is_stale = format!(
        "se.id IS NULL OR se.doc_hash IS DISTINCT FROM md5(COALESCE({}, ''))",
        config.embed_text_sql
    );
    let sql = format!(
        "SELECT t.id, \
         {embed_text} as embed_text, \
         {title} as title, \
         {preview} as preview, \
         {author} as author, \
         {ts} as ts, \
         md5(COALESCE({embed_text}, '')) as doc_hash \
         FROM {table} t \
         LEFT JOIN search_embeddings se \
                ON se.record_type = $1 AND se.record_id = t.id AND se.chunk_index = 0 \
         WHERE ({embed_text_is_stale}) {scope} {band_where} {after_where} \
         ORDER BY {order} \
         LIMIT $2",
        embed_text = config.embed_text_sql,
        scope = config.embed_where.unwrap_or(""),
        title = title_sql,
        preview = preview_sql,
        author = author_sql,
        table = record_type.table_name,
    );

    let mut query = sqlx::query_as::<_, BacklogRow>(&sql).bind(record_type.name).bind(limit);
    if band != Band::Undated {
        query = query.bind(cutoff);
        if let Some(after) = after {
            query = query.bind(after.ts);
        }
    }
    if let Some(after) = after {
        query = query.bind(&after.id);
    }
    Ok(query.fetch_all(pool).await?)
}

/// A registry column expression, qualified to the source table's `t` alias
/// unless it already names a table or is an expression.
fn prefix_col(sql: &str) -> String {
    if sql.contains('.') || sql.contains('(') || sql == "NULL" {
        sql.to_string()
    } else {
        format!("t.{}", sql)
    }
}

/// Set once per process: the date backfill scans every chunk with no date, and
/// a record that genuinely has none (a person's article) would be rescanned on
/// every cron tick.
static DATES_BACKFILLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Give already-indexed chunks the date their record carries.
///
/// The backlog only re-embeds a record whose TEXT changed, so chunks indexed
/// while dates were being dropped would otherwise stay undated forever, and a
/// date filter would keep excluding them.
async fn backfill_dates(
    pool: &PgPool,
    record_type: &str,
    table: &str,
    timestamp_sql: &str,
) -> Result<u64> {
    let done = sqlx::query(&format!(
        "UPDATE search_embeddings se \
         SET occurred_at = ({timestamp_sql})::timestamptz \
         FROM {table} t \
         WHERE se.record_type = $1 AND se.record_id = t.id \
           AND se.occurred_at IS NULL AND ({timestamp_sql}) IS NOT NULL"
    ))
    .bind(record_type)
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

/// Delete this record type's embeddings for records that no longer satisfy its
/// `embed_where`, keeping the BM25 corpus stats honest (the same accounting as
/// `trash::drop_embeddings` and `extraction::sweep_orphaned_embeddings`).
///
/// `scope` carries its own leading `AND`, so it is negated as `NOT (TRUE
/// {scope})`. Three-valued logic is on our side here: a scope that evaluates to
/// NULL negates to NULL, the row is not matched, and an expression nobody
/// thought about leaves the index alone rather than emptying it.
async fn evict_out_of_scope(
    pool: &PgPool,
    record_type: &str,
    table: &str,
    scope: &str,
) -> Result<usize> {
    let mut tx = pool.begin().await?;
    let dropped: Vec<Option<i64>> = sqlx::query_scalar(&format!(
        "DELETE FROM search_embeddings se \
         USING {table} t \
         WHERE se.record_type = $1 AND t.id = se.record_id AND NOT (TRUE {scope}) \
         RETURNING se.bm25_len"
    ))
    .bind(record_type)
    .fetch_all(&mut *tx)
    .await?;

    if !dropped.is_empty() {
        let dropped_len: i64 = dropped.iter().flatten().sum();
        sqlx::query(
            "UPDATE search_index_meta \
             SET n_docs = GREATEST(n_docs - $1, 0), sum_len = GREATEST(sum_len - $2, 0) \
             WHERE singleton",
        )
        .bind(dropped.len() as i64)
        .bind(dropped_len)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(dropped.len())
}

/// Chunks handed to the embedder per HTTP call.
///
/// The indexer used to embed **one chunk per request**, sequentially. Every chunk
/// paid a full round-trip, so throughput was bounded by latency rather than by
/// the model: a real mailbox is tens of thousands of chunks, and a reindex became
/// hours of waiting for a job that is minutes of compute.
///
/// 32 is a deliberate middle: large enough that per-request overhead disappears,
/// small enough that a single oversized input cannot fail a huge group, and that
/// the sidecar's memory stays bounded on a box with no GPU. The embedder may
/// split a group into smaller requests on a slow machine.
const EMBED_BATCH: usize = 32;

/// What [`embed_all`] got for one chunk.
#[derive(Debug)]
pub(super) enum Embedded {
    Vector(Vec<f32>),
    /// The server turned this input down. The caller skips the chunk for good.
    Refused,
    /// The server stopped answering before this chunk was embedded
    /// ([`super::embedder::Unavailable`]). The caller writes nothing for it, so
    /// the next run tries it again.
    Unavailable,
}

/// Embed every chunk, in groups, preserving order.
///
/// A single bad input would otherwise fail its 31 innocent neighbours, so a
/// failed group is retried one at a time, and a chunk that still fails is
/// [`Embedded::Refused`]. The slow path costs latency exactly where something
/// is already wrong, and nowhere else.
///
/// A failure that says nothing about the input (the server restarting, killed
/// at its memory ceiling, or still loading its model) stops the call instead:
/// that chunk and every one after it come back [`Embedded::Unavailable`], and
/// the server is not asked again in this call. `embed_rows` then ends the run.
pub(super) async fn embed_all(
    embedder: &std::sync::Arc<super::embedder::LocalEmbedder>,
    texts: Vec<String>,
) -> Vec<Embedded> {
    use super::embedder::is_unavailable;
    let mut out: Vec<Embedded> = Vec::with_capacity(texts.len());

    'groups: for group in texts.chunks(EMBED_BATCH) {
        match embedder.embed_batch_async(group.to_vec()).await {
            Ok(vs) if vs.len() == group.len() => {
                out.extend(vs.into_iter().map(Embedded::Vector));
                continue;
            }
            // A short/long response means the endpoint is not honouring input
            // order or count. Trust nothing about the mapping; redo it singly.
            Ok(vs) => tracing::warn!(
                expected = group.len(),
                got = vs.len(),
                "embedder returned the wrong number of vectors — retrying the group singly"
            ),
            Err(e) if is_unavailable(&e) => {
                tracing::warn!(error = %e, "embedding server unavailable; the rest waits for the next run");
                break 'groups;
            }
            Err(e) => tracing::warn!(error = %e, n = group.len(), "batch embed failed — retrying singly"),
        }
        for t in group {
            match embedder.embed_async(t).await {
                Ok(v) => out.push(Embedded::Vector(v)),
                Err(e) if is_unavailable(&e) => {
                    tracing::warn!(error = %e, "embedding server unavailable; the rest waits for the next run");
                    break 'groups;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "chunk could not be embedded; skipping");
                    out.push(Embedded::Refused);
                }
            }
        }
    }

    out.resize_with(texts.len(), || Embedded::Unavailable);
    out
}

/// Embed and write one batch of one record type's backlog. Returns the chunks
/// embedded, for progress accounting.
async fn embed_rows(
    pool: &PgPool,
    embedder: &std::sync::Arc<LocalEmbedder>,
    ont_name: &str,
    table: &str,
    rows: &[BacklogRow],
) -> Result<u64> {
    if rows.is_empty() {
        return Ok(0);
    }

    tracing::info!("Embedding {} records from {}", rows.len(), ont_name);

    let mut batch_count = 0u64;

    // ---- Phase 1: chunk everything, and settle the empties ------------------
    //
    // Embedding used to happen inside this loop, ONE HTTP CALL PER CHUNK, one
    // chunk at a time. On a dev corpus of a few hundred that is invisible; on a
    // real mailbox it is tens of thousands of sequential round-trips, and a
    // reindex takes hours of latency rather than minutes of compute. So: work out
    // all the work first, do it in batches, then write.
    struct Doc<'a> {
        record_id: &'a str,
        title: &'a Option<String>,
        preview: &'a Option<String>,
        author: &'a Option<String>,
        doc_hash: &'a Option<String>,
        ts: Option<DateTime<Utc>>,
        chunks: Vec<String>,
    }
    let mut docs: Vec<Doc> = Vec::with_capacity(rows.len());

    for row in rows {
        let BacklogRow { id: record_id, embed_text, title, preview, author, ts: timestamp, doc_hash } =
            row;
        let text = match embed_text {
            Some(t) if !t.trim().is_empty() => t.as_str(),
            _ => {
                // EMPTIED IS NOT THE SAME AS NEVER-INDEXED, and this branch used to
                // treat them alike: it wrote the placeholder and `continue`d, so the
                // record never reached the stale-chunk deletion below. Chunk 0 kept
                // its old `content` and its `search_vectors` row; chunks 1..N were
                // not touched at all. Deleting the body of a message left every word
                // of it searchable, retrievable and CITABLE — a privacy failure, and
                // the one kind this product cannot afford.
                //
                // So drop the whole record's chunks first, correcting the corpus
                // stats by what we drop, exactly as the shortened-document path does.
                let mut tx = pool.begin().await?;

                let stale: Vec<(String, Option<i64>)> = sqlx::query_as(
                    "SELECT id, bm25_len FROM search_embeddings \
                     WHERE record_type = $1 AND record_id = $2",
                )
                .bind(ont_name)
                .bind(record_id)
                .fetch_all(&mut *tx)
                .await?;

                if !stale.is_empty() {
                    let dropped_docs =
                        stale.iter().filter(|(_, l)| l.is_some()).count() as i64;
                    let dropped_len: i64 = stale.iter().filter_map(|(_, l)| *l).sum();
                    let ids: Vec<String> = stale.iter().map(|(id, _)| id.clone()).collect();
                    // CASCADE takes search_vectors and search_bm25_postings with it.
                    sqlx::query("DELETE FROM search_embeddings WHERE id = ANY($1)")
                        .bind(&ids)
                        .execute(&mut *tx)
                        .await?;
                    // Only rows that COUNTED toward the corpus may be subtracted
                    // from it: a previous placeholder has `bm25_len IS NULL` and was
                    // never added to `n_docs`, so counting it here would drive the
                    // IDF's N below the truth.
                    sqlx::query(
                        "UPDATE search_index_meta \
                         SET n_docs = GREATEST(n_docs - $1, 0), sum_len = GREATEST(sum_len - $2, 0) \
                         WHERE singleton",
                    )
                    .bind(dropped_docs)
                    .bind(dropped_len)
                    .execute(&mut *tx)
                    .await?;
                }

                // Then the placeholder, so the backlog stops reconsidering this
                // record.
                //
                // `doc_hash` MUST be set here, not left NULL: the freshness check is
                // `doc_hash IS DISTINCT FROM md5(text)`, and NULL is distinct from
                // everything — including md5(''). A NULL here would make every empty
                // record eternally stale, and the indexer would spin on it forever.
                sqlx::query(
                    "INSERT INTO search_embeddings \
                     (id, record_type, record_id, model, chunk_index, doc_hash) \
                     VALUES ($1, $2, $3, 'skip', 0, $4) \
                     ON CONFLICT (record_type, record_id, chunk_index) DO UPDATE SET \
                       doc_hash = EXCLUDED.doc_hash",
                )
                .bind(embedding_id(ont_name, record_id, 0))
                .bind(ont_name)
                .bind(record_id)
                .bind(doc_hash)
                .execute(&mut *tx)
                .await?;

                tx.commit().await?;
                continue;
            }
        };

        // Split long records into ~128-token windows (see chunk_text); short
        // records stay a single chunk. Each chunk is its own embedded +
        // lexically-indexed row (chunk_index 0,1,2…).
        docs.push(Doc {
            record_id,
            title,
            preview,
            author,
            doc_hash,
            ts: *timestamp,
            chunks: chunk_text(text),
        });
    }

    if docs.is_empty() {
        return Ok(0);
    }

    // ---- Phase 2: embed every chunk in the batch, in groups -----------------
    let flat: Vec<String> = docs.iter().flat_map(|d| d.chunks.iter().cloned()).collect();
    let mut vectors = embed_all(embedder, flat).await;
    let mut next = 0usize;
    let mut left_for_next_run = 0usize;

    // ---- Phase 3: write ----------------------------------------------------
    for doc in &docs {
        let Doc { record_id, title, preview, author, doc_hash, ts: ts_parsed, chunks } = doc;
        let first = next;
        next += chunks.len();
        // A chunk the server never got to: write nothing for this record, so
        // it stays stale and the next run indexes all of it. Writing the other
        // chunks would mark it fresh, because freshness is read off chunk 0
        // alone, and the missing chunk would never be retried.
        if vectors[first..next].iter().any(|v| matches!(v, Embedded::Unavailable)) {
            left_for_next_run += 1;
            continue;
        }
        let mut tx = pool.begin().await?;

        // A re-indexed document may be SHORTER than it was — an edited page, a
        // re-cut event. Nothing deleted stale chunks before, so the tail of the old
        // version survived as orphans: still embedded, still searchable, still
        // citable, describing text that no longer exists. Drop them, and correct
        // the corpus stats by what we drop (0030 admits deletes were never
        // accounted for; this is where that gets paid).
        let stale: Vec<(String, Option<i64>)> = sqlx::query_as(
            "SELECT id, bm25_len FROM search_embeddings \
             WHERE record_type = $1 AND record_id = $2 AND chunk_index >= $3",
        )
        .bind(ont_name)
        .bind(record_id)
        .bind(chunks.len() as i32)
        .fetch_all(&mut *tx)
        .await?;

        if !stale.is_empty() {
            let dropped_len: i64 = stale.iter().filter_map(|(_, l)| *l).sum();
            let ids: Vec<String> = stale.iter().map(|(id, _)| id.clone()).collect();
            // CASCADE takes search_vectors and search_bm25_postings with it.
            sqlx::query("DELETE FROM search_embeddings WHERE id = ANY($1)")
                .bind(&ids)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE search_index_meta \
                 SET n_docs = GREATEST(n_docs - $1, 0), sum_len = GREATEST(sum_len - $2, 0) \
                 WHERE singleton",
            )
            .bind(ids.len() as i64)
            .bind(dropped_len)
            .execute(&mut *tx)
            .await?;
        }
        for (ci, chunk) in chunks.iter().enumerate() {
            // Phase 2 embedded the flat list in order, so this chunk's slot is
            // the record's first plus its index. A refused chunk was warned
            // about there and is skipped here.
            let Embedded::Vector(embedding) = std::mem::replace(&mut vectors[first + ci], Embedded::Refused)
            else {
                tracing::warn!("skipping unembeddable chunk {}/{} #{}", ont_name, record_id, ci);
                continue;
            };
            let embedding_id = embedding_id(ont_name, record_id, ci);

            // BM25 lexical terms for this chunk. Same tokenizer query.rs uses.
            let (bm_terms, bm_tfs, bm_len) = bm25_postings(chunk);

            // Was this chunk indexed before? Detected BEFORE the upsert so the
            // corpus stats (N, Σlen) update by the right delta on a re-index.
            // `None` row → new doc; `Some(_)` → existing (bm25_len may be NULL on
            // pre-migration rows, treated as 0).
            let prior_len: Option<Option<i64>> = sqlx::query_scalar(
                "SELECT bm25_len FROM search_embeddings WHERE id = $1",
            )
            .bind(&embedding_id)
            .fetch_optional(&mut *tx)
            .await?;

            sqlx::query(
                "INSERT INTO search_embeddings \
                 (id, record_type, record_id, model, chunk_index, title, preview, author, occurred_at, content, source_table, bm25_len, doc_hash) \
                 VALUES ($1, $2, $3, $12, $9, $4, $5, $6, $7, $8, $10, $11, $13) \
                 ON CONFLICT (record_type, record_id, chunk_index) DO UPDATE SET \
                   model = EXCLUDED.model, \
                   title = EXCLUDED.title, \
                   preview = EXCLUDED.preview, \
                   author = EXCLUDED.author, \
                   occurred_at = EXCLUDED.occurred_at, \
                   content = EXCLUDED.content, \
                   source_table = EXCLUDED.source_table, \
                   bm25_len = EXCLUDED.bm25_len, \
                   doc_hash = EXCLUDED.doc_hash",
            )
            .bind(&embedding_id)
            .bind(ont_name)
            .bind(record_id)
            .bind(title)
            .bind(preview)
            .bind(author)
            .bind(ts_parsed)
            .bind(chunk.as_str()) // content — the same text we embed, for lexical/BM25
            .bind(ci as i32)
            .bind(table) // source_table — for the wiki_refs join (entity filtering)
            .bind(bm_len)
            // The model that ACTUALLY produced this vector, not a literal. Two
            // models of the same width put their vectors in different geometries,
            // and cosine between them is meaningless — so the index has to be able
            // to say which one it was built with.
            .bind(embedder.model_id())
            // Computed by Postgres from the same expression that produced the text,
            // so the freshness check can never disagree with what was indexed.
            .bind(doc_hash)
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                "INSERT INTO search_vectors (embedding_id, embedding) VALUES ($1, $2) \
                 ON CONFLICT (embedding_id) DO UPDATE SET embedding = EXCLUDED.embedding",
            )
            .bind(&embedding_id)
            .bind(Vector::from(embedding))
            .execute(&mut *tx)
            .await?;
            // A model change under way may hold a vector of this chunk's old
            // text; `next_index` embeds the new text on its next pass.
            sqlx::query("DELETE FROM search_vectors_next WHERE embedding_id = $1")
                .bind(&embedding_id)
                .execute(&mut *tx)
                .await?;

            // Replace this chunk's BM25 postings (idempotent under re-index).
            sqlx::query("DELETE FROM search_bm25_postings WHERE chunk_id = $1")
                .bind(&embedding_id)
                .execute(&mut *tx)
                .await?;
            if !bm_terms.is_empty() {
                sqlx::query(
                    "INSERT INTO search_bm25_postings (chunk_id, term, tf) \
                     SELECT $1, t, f FROM UNNEST($2::text[], $3::int[]) AS u(t, f)",
                )
                .bind(&embedding_id)
                .bind(&bm_terms)
                .bind(&bm_tfs)
                .execute(&mut *tx)
                .await?;
            }

            // Corpus stats: a new chunk adds a doc + its length; a re-index only
            // adjusts Σlen by the length delta (doc count unchanged).
            match prior_len {
                None => {
                    sqlx::query(
                        "UPDATE search_index_meta \
                         SET n_docs = n_docs + 1, sum_len = sum_len + $1 WHERE singleton",
                    )
                    .bind(bm_len)
                    .execute(&mut *tx)
                    .await?;
                }
                Some(old) => {
                    sqlx::query(
                        "UPDATE search_index_meta SET sum_len = sum_len + $1 WHERE singleton",
                    )
                    .bind(bm_len - old.unwrap_or(0))
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        tx.commit().await?;

        batch_count += chunks.len() as u64;
    }

    if batch_count > 0 {
        // No progress row is written. `search_embedding_progress` existed for
        // resumable indexing and never got it — `last_processed_id` was bound
        // to `''` on every write, so there was nothing to resume from, and the
        // counter beside it had no reader. The log line below is what anyone
        // actually used to follow a reindex.
        tracing::info!("Embedded {} records from {}", batch_count, ont_name);
    }

    // The server stopped answering: end the run here instead of asking it once
    // per remaining batch. These records are still stale, so the next run
    // starts with them.
    if left_for_next_run > 0 {
        return Err(super::embedder::Unavailable(format!(
            "the embedding server stopped answering; {left_for_next_run} {ont_name} records wait for the next run"
        ))
        .into());
    }

    Ok(batch_count)
}

/// Build this chunk's BM25 postings: the distinct terms, their term-frequencies
/// (parallel to `terms`), and the total token count (the document length used
/// for BM25 length normalization). Uses the shared [`bm25::tokens`](super::bm25)
/// tokenizer so ingest-time terms match query-time terms exactly.
/// THE id rule: `{record type}:{record_id}:{chunk_index}`. One Rust authority for
/// both writers; migration 0086's trigger enforces the same rule in Postgres,
/// so a writer that drifts is corrected rather than colliding (see 0085 for
/// what convention-only enforcement cost).
fn embedding_id(record_type: &str, record_id: &str, chunk_index: usize) -> String {
    format!("{record_type}:{record_id}:{chunk_index}")
}

fn bm25_postings(chunk: &str) -> (Vec<String>, Vec<i32>, i64) {
    let toks = super::bm25::tokens(chunk);
    let len = toks.len() as i64;
    let mut tf: HashMap<String, i32> = HashMap::new();
    for t in toks {
        *tf.entry(t).or_insert(0) += 1;
    }
    let terms: Vec<String> = tf.keys().cloned().collect();
    let tfs: Vec<i32> = terms.iter().map(|t| tf[t]).collect();
    (terms, tfs, len)
}

/// Target window size in whitespace words. Retrieval-quality research
/// (2025–26) converges on 64–128-token chunks for short factual content: the
/// embedder's context is not the constraint (EmbeddingGemma takes 2048
/// tokens), retrieval precision is — small windows keep each vector about one
/// thing. We have no tokenizer here (and must not gain one), so we proxy via
/// the standard approximation 128 tokens ≈ 96 English words.
const WINDOW_WORDS: usize = 96;

/// ~15% of [`WINDOW_WORDS`]. Overlap preserves context across boundaries so a
/// fact split across a chunk edge is still recallable from both sides.
const OVERLAP_WORDS: usize = 14;

/// Hard character cap per chunk. Word-splitting assumes whitespace exists;
/// pathological inputs (base64 blobs, long URLs) can yield a single "word" of
/// arbitrary length, which would blow past the embedder context. Any chunk
/// over the cap is split on the cap (at char boundaries).
const MAX_CHUNK_CHARS: usize = 2048;

/// Split text into ~128-token windows ([`WINDOW_WORDS`] words) with ~15%
/// overlap. Short text (the common case for personal-data records) returns a
/// single chunk, whitespace preserved; multi-chunk output rejoins words with
/// single spaces. Every chunk is additionally bounded by [`MAX_CHUNK_CHARS`].
fn chunk_text(text: &str) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut chunks = Vec::new();
    if words.len() <= WINDOW_WORDS {
        push_capped(text.to_string(), &mut chunks);
        return chunks;
    }
    let step = WINDOW_WORDS - OVERLAP_WORDS;
    let mut start = 0;
    while start < words.len() {
        let end = (start + WINDOW_WORDS).min(words.len());
        push_capped(words[start..end].join(" "), &mut chunks);
        if end == words.len() {
            break;
        }
        start += step;
    }
    dedupe_identical(chunks)
}

/// Drop chunks whose text has already appeared in this record.
///
/// A chunk identical to one already emitted contributes nothing: it embeds to
/// the same vector, matches the same queries, and adds another identical point
/// to the index. Recall is unchanged by construction — a query that would match
/// the duplicate already matches the original, and the record is returned once
/// either way.
///
/// This is not hypothetical tidiness. Speech-to-text loops: on a real box a
/// single 300-second clip came back as one short filler phrase repeated to the
/// token cap, tens of thousands of characters. Windowing turned it into dozens
/// of chunks carrying THREE distinct strings — an embedding call each, nearly
/// all of them identical vectors in the index, and enough repeated points to
/// distort HNSW neighbourhoods and skew the BM25 corpus statistics every other
/// query is scored against. Across the corpus, such rows generated most of all
/// transcription embeddings.
///
/// Deliberately scoped to WITHIN one record. Two different recordings that both
/// say "Okay." are two honest documents and both should be findable; the
/// duplication that matters is a single document repeating itself.
fn dedupe_identical(chunks: Vec<String>) -> Vec<String> {
    use std::collections::HashSet;
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: Vec<String> = Vec::with_capacity(chunks.len());
    for c in &chunks {
        if seen.insert(c.as_str()) {
            out.push(c.clone());
        }
    }
    out
}

/// Push `chunk` onto `out`, splitting it into [`MAX_CHUNK_CHARS`]-byte pieces
/// (backed off to char boundaries) if it exceeds the cap.
fn push_capped(chunk: String, out: &mut Vec<String>) {
    if chunk.len() <= MAX_CHUNK_CHARS {
        out.push(chunk);
        return;
    }
    let mut rest = chunk.as_str();
    while !rest.is_empty() {
        let mut end = MAX_CHUNK_CHARS.min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        out.push(rest[..end].to_string());
        rest = &rest[end..];
    }
}

#[cfg(test)]
mod chunk_dedupe_tests {
    use super::*;

    /// The case this exists for: a speech-to-text loop. One row came back as
    /// tens of thousands of characters of the same phrase, which windowed into
    /// dozens of chunks holding three distinct strings.
    #[test]
    fn a_repetition_loop_collapses_to_its_distinct_content() {
        let looped = "da da da ".repeat(4_000);
        let chunks = chunk_text(&looped);
        let mut distinct: Vec<&String> = chunks.iter().collect();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            chunks.len(),
            distinct.len(),
            "every emitted chunk must be distinct"
        );
        assert!(
            chunks.len() < 5,
            "a loop should collapse to a handful, got {}",
            chunks.len()
        );
    }

    /// Ordinary prose must be untouched — overlapping windows are how recall
    /// survives a phrase straddling a boundary, and they are not duplicates.
    #[test]
    fn normal_text_keeps_every_window() {
        let prose: String = (0..600)
            .map(|i| format!("word{i} "))
            .collect::<String>();
        let chunks = chunk_text(&prose);
        assert!(chunks.len() > 1, "long prose should window");
        let mut distinct: Vec<&String> = chunks.iter().collect();
        distinct.sort();
        distinct.dedup();
        assert_eq!(chunks.len(), distinct.len(), "no window was dropped");
    }

    /// Short records — the common case — pass straight through.
    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(chunk_text("Coffee with Maya."), vec!["Coffee with Maya."]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_single_chunk_verbatim() {
        let text = "just a  short   note\nwith odd whitespace";
        assert_eq!(chunk_text(text), vec![text.to_string()]);
    }

    #[test]
    fn typical_chunks_land_in_60_to_110_word_range() {
        let text = (0..1000).map(|i| format!("word{i}")).collect::<Vec<_>>().join(" ");
        let chunks = chunk_text(&text);
        assert!(chunks.len() > 1);
        for (i, chunk) in chunks.iter().enumerate() {
            let n = chunk.split_whitespace().count();
            if i + 1 < chunks.len() {
                assert!((60..=110).contains(&n), "chunk {i} has {n} words");
            } else {
                // Tail chunk may be short but never oversized.
                assert!(n <= 110, "tail chunk has {n} words");
            }
        }
        // Overlap: each chunk starts OVERLAP_WORDS words before the previous end.
        let first_words: Vec<&str> = chunks[0].split_whitespace().collect();
        let second_words: Vec<&str> = chunks[1].split_whitespace().collect();
        assert_eq!(
            &first_words[first_words.len() - OVERLAP_WORDS..],
            &second_words[..OVERLAP_WORDS],
        );
    }

    #[test]
    fn pathological_no_space_input_is_capped() {
        // A 10k-char base64-ish blob: one "word", must split on the char cap.
        let blob = "A".repeat(10_000);
        let chunks = chunk_text(&blob);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.len() <= MAX_CHUNK_CHARS));
        // No content lost.
        assert_eq!(chunks.concat(), blob);

        // Multibyte chars: cap must not split inside a char boundary.
        let emoji_blob = "🦀".repeat(3_000);
        let chunks = chunk_text(&emoji_blob);
        assert!(chunks.iter().all(|c| c.len() <= MAX_CHUNK_CHARS));
        assert_eq!(chunks.concat(), emoji_blob);
    }
}

/// Eviction, against the real registry scope and the real schema.
///
/// The scope is read from the registry rather than written out here: a test
/// that carries its own copy of the predicate passes while the shipped one is
/// wrong, which is the failure mode this whole area keeps having.
#[cfg(test)]
mod eviction_tests {
    use super::*;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_tombstoned_bookmark_leaves_the_index(pool: PgPool) {
        let scope = virtues_registry::record_types::registered_record_types()
            .into_iter()
            .find(|o| o.name == "content_bookmark")
            .and_then(|o| o.embedding.as_ref().map(|e| e.embed_where))
            .expect("content_bookmark is a searchable record type")
            .expect("its embedding config declares a scope");

        // Two saves with identical text. Only the tombstone is out of scope.
        for (id, tombstoned) in [("evict-live", false), ("evict-gone", true)] {
            sqlx::query(
                "INSERT INTO data_content_bookmark
                   (id, url, title, occurred_at, source_stream_id, source_table,
                    source_provider, deleted_at_source)
                 VALUES ($1, 'https://example.com/a', 'A saved thing', now(), $1,
                         'test', 'test', CASE WHEN $2 THEN now() ELSE NULL END)",
            )
            .bind(id)
            .bind(tombstoned)
            .execute(&pool)
            .await
            .unwrap();

            sqlx::query(
                "INSERT INTO search_embeddings
                   (id, record_type, record_id, model, chunk_index, title, content,
                    bm25_len, doc_hash, created_at)
                 VALUES ($1, 'content_bookmark', $2, 'test-model', 0, 'A saved thing',
                         'A saved thing', 3, 'hash', now())",
            )
            .bind(format!("content_bookmark:{id}:0"))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }

        sqlx::query(
            "INSERT INTO search_index_meta (singleton, model, dim, n_docs, sum_len)
             VALUES (true, 'test-model', 384, 2, 6)
             ON CONFLICT (singleton) DO UPDATE SET n_docs = 2, sum_len = 6",
        )
        .execute(&pool)
        .await
        .unwrap();

        let evicted = evict_out_of_scope(
            &pool,
            "content_bookmark",
            "data_content_bookmark",
            scope,
        )
        .await
        .expect("eviction runs");
        assert_eq!(evicted, 1, "exactly the tombstoned row should be evicted");

        let left: Vec<String> =
            sqlx::query_scalar("SELECT record_id FROM search_embeddings ORDER BY record_id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(left, vec!["evict-live".to_string()], "wrong row evicted");

        // The corpus statistics every other query is scored against must
        // follow the delete, or BM25 keeps counting a document that is gone.
        let (n_docs, sum_len): (i64, i64) =
            sqlx::query_as("SELECT n_docs, sum_len FROM search_index_meta WHERE singleton")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((n_docs, sum_len), (1, 3), "corpus stats did not follow");

        // Idempotent: a second pass has nothing left to take.
        assert_eq!(
            evict_out_of_scope(&pool, "content_bookmark", "data_content_bookmark", scope)
                .await
                .unwrap(),
            0
        );
    }
}

/// The order the backlog is worked in, through the real drain and writer,
/// against a stand-in embedding endpoint that keeps what it was asked to embed
/// in the order it was asked.
#[cfg(test)]
mod order_tests {
    use super::*;
    use crate::search::embedder::EndpointConfig;
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    /// An OpenAI-shaped endpoint on a loopback port that answers every input
    /// with the same 4-d vector.
    async fn stand_in_endpoint() -> (Arc<LocalEmbedder>, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let record = seen.clone();
        let app = axum::Router::new()
            .route("/health", axum::routing::get(|| async { "ok" }))
            .route(
                "/v1/models",
                axum::routing::get(|| async { axum::Json(json!({ "data": [{ "id": "stand-in" }] })) }),
            )
            .route(
                "/v1/embeddings",
                axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
                    let record = record.clone();
                    async move {
                        let inputs: Vec<String> = body["input"]
                            .as_array()
                            .expect("input is a list")
                            .iter()
                            .map(|v| v.as_str().expect("inputs are text").to_string())
                            .collect();
                        let data: Vec<Value> = (0..inputs.len())
                            .map(|i| json!({ "index": i, "embedding": [1.0, 0.5, 0.25, 0.125] }))
                            .collect();
                        record.lock().unwrap().extend(inputs);
                        axum::Json(json!({ "data": data }))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let embedder = LocalEmbedder::connect(EndpointConfig {
            base_url: format!("http://{addr}"),
            model: "default".into(),
            fingerprint: None,
            query_prompt: String::new(),
            doc_prompt: String::new(),
            dims: None,
        })
        .await
        .expect("the stand-in endpoint answers the width probe");
        (Arc::new(embedder), seen)
    }

    /// Each fixture row carries one marker word; this names the rows the
    /// endpoint embedded, in order, and leaves out its width probe.
    fn embedded(seen: &Mutex<Vec<String>>) -> Vec<&'static str> {
        const MARKERS: [&str; 11] = [
            "garden", "spring", "birthday", "okafor", "swim", "lunch", "lantern", "harbor", "tide",
            "ferry", "kayak",
        ];
        seen.lock()
            .unwrap()
            .iter()
            .filter_map(|text| {
                let text = text.to_lowercase();
                MARKERS.into_iter().find(|m| text.contains(m))
            })
            .collect()
    }

    /// A message from Nick at `at`.
    async fn message(pool: &PgPool, id: &str, body: &str, at: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO data_communication_message
               (id, message_id, channel, body, from_identifier, from_name, occurred_at,
                source_stream_id, source_table, source_provider)
             VALUES ($1, $1, 'imessage', $2, '+15125550142', 'Nick', $3, $1, 'test', 'test')",
        )
        .bind(id)
        .bind(body)
        .bind(at)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_last_month_is_embedded_before_anything_older(pool: PgPool) {
        let now = Utc::now();
        let days = chrono::Duration::days;
        // Ids sort oldest first on purpose: in id order the old rows would go
        // first.
        message(&pool, "m1", "The ferry was late.", now - days(400)).await;
        message(&pool, "m2", "The kayak trip is on.", now - days(401)).await;
        message(&pool, "m7", "Low tide at six.", now - days(10)).await;
        // Two messages at one instant, with a batch boundary between them.
        message(&pool, "m8", "Meet at the harbor.", now - days(3)).await;
        message(&pool, "m9", "Bring a lantern.", now - days(3)).await;
        message(&pool, "m90", "Lunch moved to noon.", now - days(1)).await;
        for sql in [
            "INSERT INTO app_pages (id, title, kind, content, updated_at) VALUES
               ('page-new', 'Garden', 'page', 'Plans for the garden beds.', now() - interval '2 days'),
               ('page-old', 'Trip', 'page', 'Notes from the spring trip.', now() - interval '200 days'),
               ('page-day', 'A Tuesday', 'article', 'A birthday dinner for Maya.', now()),
               ('page-person', 'David Okafor', 'article', 'David writes most mornings.', now())",
            "INSERT INTO wiki_days (id, date)
               VALUES ('day_' || to_char(current_date - 5, 'YYYY-MM-DD'), current_date - 5)",
            "INSERT INTO wiki_articles (id, subject_type, subject_id, page_id) VALUES
               ('art-day', 'day', 'day_' || to_char(current_date - 5, 'YYYY-MM-DD'), 'page-day'),
               ('art-person', 'person', 'person_david', 'page-person')",
            "INSERT INTO wiki_events (id, day_id, started_at, ended_at, auto_label, event_summary)
               VALUES ('ev-1', 'day_' || to_char(current_date - 5, 'YYYY-MM-DD'),
                       now() - interval '5 days', now() - interval '5 days' + interval '1 hour',
                       'Swim', 'A swim by the water.')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        let (embedder, seen) = stand_in_endpoint().await;
        // Batches of two, so the messages cross a cursor twice and the tie
        // falls on a boundary.
        let chunks = drain_with(&pool, &embedder, 2).await.unwrap();
        assert_eq!(chunks, 11, "every fixture row is one chunk");
        assert_eq!(
            embedded(&seen),
            [
                // The first pass, record type by record type: your page, the day's
                // article and the undated one about a person, the event, then
                // the messages newest first, the tie broken by id.
                "garden", "birthday", "okafor", "swim", "lunch", "lantern", "harbor", "tide",
                // The second pass: everything older, newest first.
                "spring", "ferry", "kayak",
            ],
        );

        // Nothing is left, so a second run embeds nothing.
        let before = seen.lock().unwrap().len();
        assert_eq!(drain_with(&pool, &embedder, 2).await.unwrap(), 0);
        assert_eq!(seen.lock().unwrap().len(), before, "a run with nothing to do embeds nothing");

        // A run picks up only what arrived since the last one.
        message(&pool, "m0", "Cafe at noon instead.", now).await;
        assert_eq!(drain_with(&pool, &embedder, 2).await.unwrap(), 1);
        assert_eq!(seen.lock().unwrap()[before..], ["iMessage with Nick\nNick: Cafe at noon instead."]);
    }

    /// The list is matched by name, so a renamed record type would drop out of it
    /// without an error anywhere else.
    #[test]
    fn every_name_indexed_first_is_a_searchable_record_type() {
        let searchable: Vec<&str> = virtues_registry::record_types::registered_record_types()
            .into_iter()
            .filter(|o| o.embedding.is_some())
            .map(|o| o.name)
            .collect();
        for name in INDEXED_FIRST {
            assert!(searchable.contains(&name), "{name} is not a searchable record type");
        }
        let ordered: Vec<&str> = in_index_order(
            virtues_registry::record_types::registered_record_types()
                .into_iter()
                .filter(|o| o.embedding.is_some())
                .collect(),
        )
        .into_iter()
        .map(|o| o.name)
        .collect();
        assert_eq!(ordered[..INDEXED_FIRST.len()], INDEXED_FIRST);
        assert_eq!(ordered.len(), searchable.len(), "no record type is dropped");
    }

    /// A stand-in endpoint that answers like llama-server while it restarts
    /// (503) for any input with `while_down` in it until `down` is cleared,
    /// always turns down (400) any input with `refused` in it, and never
    /// answers an input with `neveranswers` in it.
    async fn flaky_endpoint(
        down: Arc<std::sync::atomic::AtomicBool>,
        while_down: &'static str,
        refused: &'static str,
    ) -> Arc<LocalEmbedder> {
        let app = axum::Router::new()
            .route("/health", axum::routing::get(|| async { "ok" }))
            .route(
                "/v1/models",
                axum::routing::get(|| async { axum::Json(json!({ "data": [{ "id": "stand-in" }] })) }),
            )
            .route(
                "/v1/embeddings",
                axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
                    let down = down.clone();
                    async move {
                        let inputs: Vec<String> = body["input"]
                            .as_array()
                            .expect("input is a list")
                            .iter()
                            .map(|v| v.as_str().expect("inputs are text").to_string())
                            .collect();
                        use axum::http::StatusCode;
                        use std::sync::atomic::Ordering;
                        if inputs.iter().any(|t| t.contains("neveranswers")) {
                            std::future::pending::<()>().await;
                        }
                        if down.load(Ordering::SeqCst) && inputs.iter().any(|t| t.contains(while_down)) {
                            return (StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({ "error": "Loading model" })));
                        }
                        if inputs.iter().any(|t| t.contains(refused)) {
                            return (StatusCode::BAD_REQUEST, axum::Json(json!({ "error": "bad input" })));
                        }
                        let data: Vec<Value> = (0..inputs.len())
                            .map(|i| json!({ "index": i, "embedding": [1.0, 0.5, 0.25, 0.125] }))
                            .collect();
                        (StatusCode::OK, axum::Json(json!({ "data": data })))
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let embedder = LocalEmbedder::connect(EndpointConfig {
            base_url: format!("http://{addr}"),
            model: "default".into(),
            fingerprint: None,
            query_prompt: String::new(),
            doc_prompt: String::new(),
            dims: None,
        })
        .await
        .expect("the stand-in endpoint answers the width probe");
        Arc::new(embedder)
    }

    /// The chunk indexes `record_id` has rows for.
    async fn chunks_of(pool: &PgPool, record_id: &str) -> Vec<i32> {
        sqlx::query_scalar(
            "SELECT chunk_index FROM search_embeddings WHERE record_id = $1 ORDER BY chunk_index",
        )
        .bind(record_id)
        .fetch_all(pool)
        .await
        .unwrap()
    }

    /// A page long enough for three chunks, with `last` only in the last one.
    fn long_page(first: &str, last: &str) -> String {
        let mut words: Vec<String> = (0..2 * WINDOW_WORDS).map(|i| format!("{first}{i:04}")).collect();
        words.push(last.to_string());
        words.join(" ")
    }

    /// A sidecar that stops answering partway through a record (restarted, or
    /// killed at its memory ceiling) leaves the whole record for the next run.
    /// Writing the chunks it did embed would let chunk 0 mark the record fresh,
    /// and the rest would never be embedded. A chunk the server turns down is
    /// skipped for good.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_record_the_server_stopped_answering_for_is_indexed_on_the_next_run(pool: PgPool) {
        let page = |id: &'static str, content: String| {
            let pool = pool.clone();
            async move {
                sqlx::query("INSERT INTO app_pages (id, title, kind, content, updated_at) VALUES ($1, $1, 'page', $2, now())")
                    .bind(id)
                    .bind(content)
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        };
        let down = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let embedder = flaky_endpoint(down.clone(), "lighthouse", "static").await;

        // Turned down: every other chunk is written, and the record is done.
        let refused = long_page("orchard", "static");
        let refused_chunks = chunk_text(&refused).len();
        assert!(refused_chunks >= 3, "the fixture page is long enough to split");
        page("page-refused", refused).await;
        drain_with(&pool, &embedder, 10).await.unwrap();
        let kept = chunks_of(&pool, "page-refused").await;
        assert_eq!(kept, (0..refused_chunks as i32 - 1).collect::<Vec<_>>(), "only the refused chunk is missing");

        // Stopped answering after chunk 0: nothing is written.
        let stopped = long_page("meadow", "lighthouse");
        let stopped_chunks = chunk_text(&stopped).len();
        page("page-stopped", stopped).await;
        let err = drain_with(&pool, &embedder, 10).await.expect_err("the run ends when the server stops answering");
        assert!(crate::search::embedder::is_unavailable(&err), "{err:#}");
        assert_eq!(chunks_of(&pool, "page-stopped").await, Vec::<i32>::new(), "nothing is written for it");

        // Answering again: the next run indexes all of it, and doesn't retry
        // the refused chunk.
        down.store(false, std::sync::atomic::Ordering::SeqCst);
        drain_with(&pool, &embedder, 10).await.unwrap();
        assert_eq!(chunks_of(&pool, "page-stopped").await, (0..stopped_chunks as i32).collect::<Vec<_>>());
        assert_eq!(chunks_of(&pool, "page-refused").await, kept, "a refused chunk is not tried again");
    }

    /// A run killed partway keeps what it had embedded. A batch that takes
    /// longer than the skill's time limit would otherwise save nothing and
    /// start over on every run.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_run_killed_partway_through_a_batch_keeps_its_finished_slices(pool: PgPool) {
        // The newer page fills a slice by itself, so it is written before the
        // older one is asked for.
        let first = "orchard ".repeat(SLICE_CHARS / "orchard ".len() + 1);
        for (id, content, age_days) in [("page-first", first.as_str(), 1), ("page-stuck", "neveranswers", 2)] {
            sqlx::query(
                "INSERT INTO app_pages (id, title, kind, content, updated_at) \
                 VALUES ($1, $1, 'page', $2, now() - make_interval(days => $3))",
            )
            .bind(id)
            .bind(content)
            .bind(age_days)
            .execute(&pool)
            .await
            .unwrap();
        }
        let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let embedder = flaky_endpoint(down, "unused", "static").await;

        // The run is killed once the first page is saved, while it waits on
        // the second.
        let run = drain_with(&pool, &embedder, 10);
        tokio::pin!(run);
        let first_saved = async {
            while chunks_of(&pool, "page-first").await.is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        tokio::select! {
            ended = &mut run => panic!("the run ended before it was killed: {ended:?}"),
            saved = tokio::time::timeout(std::time::Duration::from_secs(10), first_saved) => {
                saved.expect("the first page was saved");
            }
        }
        let waiting = tokio::time::timeout(std::time::Duration::from_millis(200), &mut run).await;
        assert!(waiting.is_err(), "the run was still waiting on the second page");
        drop(run);

        assert!(!chunks_of(&pool, "page-first").await.is_empty(), "the first page was saved");
        assert!(chunks_of(&pool, "page-stuck").await.is_empty());
    }
}

/// The backfill runs each record type's `timestamp_sql` against its own table, so
/// every registered expression has to execute, and a day's article has to land
/// on that day.
#[cfg(test)]
mod date_tests {
    use super::*;

    async fn index_row(pool: &PgPool, record_type: &str, record_id: &str) {
        sqlx::query(
            "INSERT INTO search_embeddings
               (id, record_type, record_id, model, chunk_index, content, bm25_len, doc_hash, created_at)
             VALUES ($1, $2, $3, 'test-model', 0, 'text', 1, 'hash', now())",
        )
        .bind(format!("{record_type}:{record_id}:0"))
        .bind(record_type)
        .bind(record_id)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn occurred_at(pool: &PgPool, record_id: &str) -> Option<chrono::DateTime<chrono::Utc>> {
        sqlx::query_scalar("SELECT occurred_at FROM search_embeddings WHERE record_id = $1")
            .bind(record_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn undated_chunks_take_their_records_date(pool: PgPool) {
        for sql in [
            "INSERT INTO wiki_days (id, date) VALUES ('day_2026-03-03', '2026-03-03')",
            "INSERT INTO app_pages (id, title, kind, content)
               VALUES ('page-day', 'Tuesday, March 3', 'article', 'A long lunch.'),
                      ('page-person', 'David Okafor', 'article', 'David writes most mornings.')",
            "INSERT INTO wiki_articles (id, subject_type, subject_id, page_id)
               VALUES ('art-day', 'day', 'day_2026-03-03', 'page-day'),
                      ('art-person', 'person', 'person_david', 'page-person')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO data_content_bookmark
               (id, url, title, occurred_at, source_stream_id, source_table, source_provider)
             VALUES ('bm-1', 'https://example.com/a', 'A saved thing',
                     '2026-02-01T09:30:00Z', 'bm-1', 'test', 'test')",
        )
        .execute(&pool)
        .await
        .unwrap();
        index_row(&pool, "wiki_article", "page-day").await;
        index_row(&pool, "wiki_article", "page-person").await;
        index_row(&pool, "content_bookmark", "bm-1").await;

        for o in virtues_registry::record_types::registered_record_types() {
            let Some(config) = o.embedding.as_ref() else { continue };
            backfill_dates(&pool, o.name, o.table_name, &prefix_col(config.timestamp_sql))
                .await
                .unwrap_or_else(|e| panic!("{}: timestamp_sql does not run: {e}", o.name));
        }

        assert_eq!(
            occurred_at(&pool, "bm-1").await.map(|d| d.to_rfc3339()),
            Some("2026-02-01T09:30:00+00:00".into()),
        );
        assert_eq!(
            occurred_at(&pool, "page-day").await.map(|d| d.to_rfc3339()),
            Some("2026-03-03T12:00:00+00:00".into()),
            "a day's article is dated at noon on that day",
        );
        assert_eq!(occurred_at(&pool, "page-person").await, None, "a person is not dated");
    }

    /// Every searchable record type's text, title, preview and author run
    /// against the real schema, and a message and a conversation read as the
    /// registry says. An embed text that fails is spliced raw into the
    /// backlog query, so it would stop that record type's indexing on a server.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn every_embed_text_runs(pool: PgPool) {
        for sql in [
            "INSERT INTO wiki_people (id, name) VALUES ('person_david', 'David Okafor')",
            "INSERT INTO data_communication_message
               (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, metadata,
                source_stream_id, source_table, source_provider)
             VALUES ('m1', 'm1', 'c1', 'imessage', 'Sure', 'me', NULL, '2026-03-03T19:00:00Z',
                     '{\"is_from_me\": true}', 'test:m1', 'test', 'test')",
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role)
             VALUES ('r1', 'person', 'person_david', 'data_communication_message', 'm1', 'participant')",
            "INSERT INTO data_message_session
               (id, conversation_id, started_at, ended_at, member_count, participant_ids, content, title, summary,
                is_open, source_provider)
             VALUES ('msess_1', 'c1', '2026-03-03T19:00:00Z', '2026-03-03T19:05:00Z', 2, '{person_david}',
                     'David Okafor: Dinner?\nYou: Sure', 'Planning dinner', 'You and David Okafor planned dinner.',
                     false, 'test')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        for o in virtues_registry::record_types::registered_record_types() {
            let Some(c) = o.embedding.as_ref() else { continue };
            let sql = format!(
                "SELECT ({}) AS embed_text, ({}) AS title, ({}) AS preview, ({}) AS author FROM {} t WHERE true {}",
                c.embed_text_sql,
                c.title_sql.map(prefix_col).unwrap_or_else(|| "NULL".into()),
                prefix_col(c.preview_sql),
                c.author_sql.map(prefix_col).unwrap_or_else(|| "NULL".into()),
                o.table_name,
                c.embed_where.unwrap_or(""),
            );
            if let Err(e) = sqlx::query(&sql).fetch_all(&pool).await {
                panic!("{}: embed text does not run: {e}", o.name);
            }
        }

        let text = |record_type: &'static str, table: &'static str| {
            let pool = pool.clone();
            async move {
                let c = virtues_registry::record_types::get_record_type(record_type).unwrap().embedding.unwrap();
                sqlx::query_scalar::<_, String>(&format!("SELECT ({}) FROM {table} t", c.embed_text_sql))
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };
        sqlx::query(
            "INSERT INTO data_audio_session (id, started_at, ended_at, speaker_mode, member_count, content, source_table, source_provider)
             VALUES ('aud_1', '2026-03-04T18:00:00Z', '2026-03-04T18:20:00Z', 2, 4, 'Talking about the garden.', 'test', 'test')",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            text("audio_session", "data_audio_session").await,
            "Recorded conversation, Wednesday, March 4, 2026\nTalking about the garden.",
        );
        assert_eq!(text("communication_message", "data_communication_message").await, "iMessage with David Okafor\nYou: Sure");
        assert_eq!(
            text("message_session", "data_message_session").await,
            "Messages with David Okafor, Tuesday, March 3, 2026\nPlanning dinner\nYou and David Okafor planned dinner.\nDavid Okafor: Dinner?\nYou: Sure",
        );
    }

}

/// The index's geometry, against the real schema the migrations leave behind.
#[cfg(test)]
pub(crate) mod geometry_tests {
    use super::*;

    /// Index one chunk with a `dim`-wide vector, through the indexer's own
    /// statement and binding, in one transaction as the indexer does.
    pub(crate) async fn insert_vector(pool: &PgPool, dim: usize) -> sqlx::Result<()> {
        let id = format!("content_bookmark:geo-{dim}:0");
        let mut tx = pool.begin().await?;
        sqlx::query(
            "INSERT INTO search_embeddings
               (id, record_type, record_id, model, chunk_index, content, bm25_len, doc_hash, created_at)
             VALUES ($1, 'content_bookmark', $2, 'm', 0, 'text', 1, 'hash', now())",
        )
        .bind(&id)
        .bind(format!("geo-{dim}"))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO search_vectors (embedding_id, embedding) VALUES ($1, $2) \
             ON CONFLICT (embedding_id) DO UPDATE SET embedding = EXCLUDED.embedding",
        )
        .bind(&id)
        .bind(Vector::from(vec![0.1f32; dim]))
        .execute(&mut *tx)
        .await?;
        tx.commit().await
    }

    /// A fresh box whose embedder is not 256-wide (gte-small, say, at 384). The migrations create the columns at 256, and
    /// bringup cannot size them because nothing has recorded a width yet. The
    /// first embed is the first moment anything knows the width, so it has to
    /// size them there, before writing a vector.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn first_embed_sizes_the_columns(pool: PgPool) {
        reconcile_index_geometry(&pool, "m", 384).await.unwrap();
        insert_vector(&pool, 384)
            .await
            .expect("the first vector lands in the index it just recorded");
        assert_eq!(column_types(&pool).await, ["halfvec(384)"; 3]);
    }

    /// Search refuses an embedder the index was not built with: another model at
    /// the same width ranks the index at random without a single error. An index
    /// with no recorded geometry has nothing to disagree with.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn search_refuses_another_models_geometry(pool: PgPool) {
        check_index_geometry(&pool, "m", 384).await.expect("nothing recorded yet");

        reconcile_index_geometry(&pool, "m", 384).await.unwrap();
        check_index_geometry(&pool, "m", 384).await.expect("the model it was built with");
        for (model, dim) in [("n", 384), ("m", 768)] {
            let err = check_index_geometry(&pool, model, dim)
                .await
                .expect_err("another model, or another width");
            assert!(err.to_string().contains("virtues reindex"), "{err}");
        }
    }

    /// llama.cpp names its model by the path it was started with, so the same
    /// file served from another folder is the same model. Names that are not
    /// `.gguf` files keep their whole id, folder-like prefix included.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn one_gguf_file_from_two_folders_is_one_model(pool: PgPool) {
        reconcile_index_geometry(&pool, "/home/dev/checkout/.data/models/gemma-Q8_0.gguf", 256)
            .await
            .unwrap();
        check_index_geometry(&pool, "/opt/server/models/gemma-Q8_0.gguf", 256)
            .await
            .expect("the same file in another folder");
        for (model, dim) in [
            ("/opt/server/models/gemma-Q4_0.gguf", 256),
            ("/opt/server/models/gemma-Q8_0.gguf", 768),
        ] {
            check_index_geometry(&pool, model, dim).await.expect_err("another file, or another width");
        }
        assert!(!same_model("google/embeddinggemma", "acme/embeddinggemma"));
        assert!(same_model("C:\\models\\gemma.GGUF", "/srv/models/gemma.GGUF"));
    }

    /// A width recorded but never applied to the columns: the state a released
    /// build left behind when its first embed recorded 384 and the insert then
    /// failed, or a resize that died partway. The next run has to finish it,
    /// not wait for a restart.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_recorded_width_the_columns_lack_is_applied(pool: PgPool) {
        sqlx::query("UPDATE search_index_meta SET model = 'm', dim = 384 WHERE singleton")
            .execute(&pool)
            .await
            .unwrap();
        assert!(insert_vector(&pool, 384).await.is_err(), "the columns are still 256");

        reconcile_index_geometry(&pool, "m", 384).await.unwrap();
        insert_vector(&pool, 384)
            .await
            .expect("the run after the failed one sizes the columns");
        assert_eq!(column_types(&pool).await, ["halfvec(384)"; 3]);
    }

    /// The three columns that share the index's geometry.
    pub(crate) async fn column_types(pool: &PgPool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT format_type(a.atttypid, a.atttypmod) FROM pg_attribute a \
             WHERE (a.attrelid, a.attname) IN (('search_vectors'::regclass, 'embedding'), \
                   ('search_topic_cache'::regclass, 'embedding'), \
                   ('app_projects'::regclass, 'centroid')) \
             ORDER BY a.attrelid::regclass::text",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }
}
