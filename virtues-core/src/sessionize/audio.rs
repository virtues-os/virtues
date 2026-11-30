//! Audio sessionization: 5-minute recorder slices → coherent context sessions.
//!
//! Ambient audio is captured in ~5-minute chunks — hundreds a day, each
//! transcribed and titled in isolation. That granularity is the recorder's, not
//! the day's. This rolls the chunks up into **sessions**: a conversation, a drive,
//! a stretch of quiet work, ~10 hours of overnight quiet as one block.
//!
//! **Boundaries come from acoustic context, never topic.** Topic drifts wildly
//! inside one context ("cable sizes → invoices → lunch → a football score", all at
//! one desk, is one session). What marks a real change is *who is around and how loud*:
//!
//!   - `average_db_level` — a car, a quiet room, a loud restaurant read differently
//!   - `speaker_count`, bucketed {silent 0, solo 1, dyad 2, group 3+} — raw
//!     diarization is noisy (it will claim 40 speakers), so the tail is clamped
//!
//! Those two features, z-normalised and speaker-weighted, go through
//! [`changepoint::detect`]. Verified on a real day: 271 chunks → ~24 coherent
//! blocks, with topic drift staying inside its session.
//!
//! This is **mechanical**. It finds boundaries and stitches the chunk summaries it
//! already has; it writes no titles and calls no model. All labelling — turning
//! "quiet, no speakers, 10h, at home, overnight" into "Sleeping" — is the day
//! detective's job, where the full context (time, place, duration) lives.

use super::{carry, changepoint};
use crate::error::Result;
use sqlx::{PgPool, Row};

/// The ontology name of an audio session, as links and redirects name it.
pub const ONTOLOGY: &str = "audio_session";

/// An audio session as the last cut of its day left it.
struct OldSession {
    id: String,
    started_at: chrono::DateTime<chrono::Utc>,
    ended_at: chrono::DateTime<chrono::Utc>,
    member_count: i32,
    title: Option<String>,
    summary: Option<String>,
    summary_model: Option<String>,
    summarized_at: Option<chrono::DateTime<chrono::Utc>>,
    is_title_yours: bool,
    opened_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: chrono::DateTime<chrono::Utc>,
}

/// A transcribed 5-minute recording, the input unit.
#[derive(Debug, Clone)]
pub struct Chunk {
    pub start: chrono::DateTime<chrono::Utc>,
    pub end: chrono::DateTime<chrono::Utc>,
    /// Ambient loudness (dB). `None` when the recording carried no level.
    pub db: Option<f64>,
    /// Distinct speakers this chunk, raw (noisy — clamped internally).
    pub speaker_count: Option<i64>,
    /// The chunk's own summary, stitched into the session verbatim (never a model
    /// call here).
    pub summary: Option<String>,
    /// The voice detector heard no speech (`text = ''`).
    pub is_silent: bool,
}

/// A coherent-context session: a span, the chunks it covers, their stitched
/// content, and a speaker profile. No title, no generated summary — see the
/// module doc.
#[derive(Debug, Clone)]
pub struct Session {
    pub start: chrono::DateTime<chrono::Utc>,
    pub end: chrono::DateTime<chrono::Utc>,
    /// Indices into the input slice, in order.
    pub chunk_idx: Vec<usize>,
    /// The chunk summaries, joined — the detective's content clue and the search
    /// document. Empty for a silent session (nothing was said).
    pub stitched: String,
    /// Modal speaker bucket over the session: 0 silent, 1 solo, 2 dyad, 3 group.
    pub speaker_mode: u8,
    /// Mean loudness, for the labeller downstream.
    pub avg_db: Option<f64>,
}

/// Diarization garbage-collector: real social contexts are silent, solo, a pair,
/// or a group. Beyond three the count is noise, and it would only inflate the
/// feature and manufacture boundaries.
fn speaker_bucket(s: Option<i64>) -> f64 {
    s.unwrap_or(0).clamp(0, 3) as f64
}

/// The recall/precision dial, in **BIC units** — the raw penalty is scaled by
/// `ln(n)` inside [`sessionize`], so this one constant behaves the same whether a
/// day has 20 chunks or 300. (An absolute penalty does not: the value that gives
/// ~24 sessions on a day of a few hundred chunks would merge everything in a
/// 10-chunk test.)
///
/// These sessions are CLUES the detective can merge but never un-split, so we bias
/// toward more of them. Calibrated on a real day: base 2.0 → ~18-24 coherent
/// sessions (conversations, a drive, a long overnight quiet block) with few
/// single-chunk fragments. Lower over-segments on speaker
/// flicker (diarization reads 2,0,2 across one conversation); higher merges real
/// shifts. Overridable per run via `VIRTUES_AUDIO_PENALTY` while it is tuned
/// against a labelled week.
pub const DEFAULT_PENALTY: f64 = 2.0;

/// The penalty a cut uses: `VIRTUES_AUDIO_PENALTY` while it is being tuned
/// against real days, else [`DEFAULT_PENALTY`].
pub fn penalty() -> f64 {
    std::env::var("VIRTUES_AUDIO_PENALTY")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_PENALTY)
}

/// Speakers weigh more than loudness: a conversation is defined by voices, and dB
/// is only a weak proxy for environment.
const WEIGHTS: [f64; 2] = [0.7, 2.0];

/// A missing dB reads as a low floor (silence), not as "unknown".
const DB_FLOOR: f64 = -60.0;

/// Cut a day's chunks into sessions. Pure — no I/O, no model. Chunks must be in
/// time order.
pub fn sessionize(chunks: &[Chunk], penalty: f64) -> Vec<Session> {
    if chunks.is_empty() {
        return Vec::new();
    }

    let features: Vec<Vec<f64>> = chunks
        .iter()
        .map(|c| vec![c.db.unwrap_or(DB_FLOOR), speaker_bucket(c.speaker_count)])
        .collect();
    let norm = changepoint::normalize(features, &WEIGHTS);
    // BIC scaling: penalty grows with ln(n) so one `penalty` base is portable
    // across days of wildly different length.
    let effective = penalty * (chunks.len() as f64).ln().max(1.0);
    let bounds = changepoint::detect(&norm, effective, 1);

    // Turn boundary indices into [start, end) index ranges.
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut prev = 0usize;
    for &b in &bounds {
        ranges.push((prev, b));
        prev = b;
    }
    ranges.push((prev, chunks.len()));

    ranges
        .into_iter()
        .map(|(a, b)| {
            let seg = &chunks[a..b];
            let stitched = seg
                .iter()
                .filter_map(|c| c.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()))
                .collect::<Vec<_>>()
                .join(" ");

            // The PEAK speaker bucket — was this context social at all, and how.
            // Not the mode: most chunks in a day are silent (only ~1 in 4 carry
            // speech), so a real conversation of 3 talking + 5 quiet chunks would
            // read "silent" by mode. Peak captures "the busiest this context got",
            // which is what the label needs.
            let speaker_mode = seg
                .iter()
                .map(|c| speaker_bucket(c.speaker_count) as u8)
                .max()
                .unwrap_or(0);

            let dbs: Vec<f64> = seg.iter().filter_map(|c| c.db).collect();
            let avg_db = if dbs.is_empty() {
                None
            } else {
                Some(dbs.iter().sum::<f64>() / dbs.len() as f64)
            };

            Session {
                start: seg[0].start,
                end: seg[seg.len() - 1].end,
                chunk_idx: (a..b).collect(),
                stitched,
                speaker_mode,
                avg_db,
            }
        })
        .collect()
}

/// A day's chunks between `start` and `end` (RFC 3339), in time order: each
/// transcript of this server's own audio, with its recording's loudness.
/// Meeting-tool transcripts are whole calls and are left out.
pub(crate) async fn day_chunks<'e>(db: impl sqlx::PgExecutor<'e>, start: &str, end: &str) -> Result<Vec<Chunk>> {
    // A silent chunk contributes its TIMING and LOUDNESS but never its prose.
    // `text = ''` is the pipeline's canonical silence marker (set by the
    // transcription drainer's silent path); `summary` is not — the model writes a
    // scene description even when it transcribes no speech, so a silent chunk
    // arrives with empty text and a non-empty summary. Stitching that summary put
    // prose about silence into a session's transcript content, and pre-guard it
    // put INVENTED prose there (a titled scene of someone's morning routine) over
    // a chunk the VAD measured as no-speech, and real sessions carried it.
    //
    // Null it here rather than filtering the row out: dropping silent chunks from
    // the query would remove them from segmentation too, and silence is exactly
    // what marks where one session ends and the next begins — every boundary would
    // move. Consequence: a session covering no speech now stitches to nothing,
    // which is what `silent_session_stitches_to_nothing` has always asserted.
    let rows = sqlx::query(
        "SELECT t.started_at, t.ended_at, t.speaker_count, \
                CASE WHEN t.text = '' THEN NULL ELSE t.summary END AS summary, \
                r.average_db_level AS db, t.text = '' AS is_silent \
         FROM data_communication_transcription t \
         LEFT JOIN data_audio_recording r ON r.source_stream_id = t.source_stream_id \
         WHERE t.started_at >= $1::timestamptz AND t.started_at < $2::timestamptz \
           AND t.source_table <> 'meeting' \
         ORDER BY t.started_at",
    )
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;

    let chunks: Vec<Chunk> = rows
        .iter()
        .map(|row| Chunk {
            start: row.get("started_at"),
            end: row.get("ended_at"),
            db: row.get::<Option<f64>, _>("db"),
            // `speaker_count` is int4, not int8 — decoding it as i64 fails, and a
            // `.ok()` there silently turned EVERY speaker into None, so every
            // session read as "silent" even mid-conversation. Decode the real type.
            speaker_count: row.get::<Option<i32>, _>("speaker_count").map(|n| n as i64),
            summary: row.get::<Option<String>, _>("summary"),
            // absent-ok: a transcript with no text yet is not known to be silent.
            is_silent: row.get::<Option<bool>, _>("is_silent").unwrap_or(false),
        })
        .collect();
    Ok(chunks)
}

/// Sessionize one day and rebuild its `data_audio_session` rows.
///
/// The day is cut again from scratch, and each new session keeps the id of
/// the old session it shares the most chunks with, so a link, a thread item or
/// a search hit that names it survives the re-cut. An old id that no session
/// kept redirects to the session holding most of its chunks. It runs on a
/// finished day, so every session it writes is closed.
///
/// Returns the number of sessions written.
pub async fn sessionize_day(pool: &PgPool, date: chrono::NaiveDate) -> Result<u32> {
    // The day is a tz-aware window, not `started_at::date` — that cast uses the
    // session timezone and silently shifts the day boundary (it cut a UTC-full day
    // of 271 chunks down to 223 in the wrong zone). Use the same "where you woke
    // up" boundary the rest of the day pipeline uses.
    let tz = crate::timezone::day_timezone(pool, date).await?;
    let (start_str, end_str) = crate::api::day_summary::day_boundaries_utc(date, Some(&tz));

    // The day's chunks: transcription (speech + summary + speaker count) joined to
    // its recording (loudness), in time order. Left join so a chunk with no
    // recording row still contributes its speaker/summary. Keyed on
    // source_stream_id, NOT audio_url — metadata-only silent chunks carry NULL
    // audio_url on both sides, and NULL = NULL never matches.
    //
    // One audio re-cut at a time, reading what it rewrites under the lock.
    // The lock covers every day: after a change of zone, two neighboring
    // days' windows overlap and would rewrite the same sessions.
    let mut tx = pool.begin().await?;
    carry::lock(&mut tx, ONTOLOGY, "all").await?;
    let chunks = day_chunks(&mut *tx, &start_str, &end_str).await?;

    let sessions = sessionize(&chunks, penalty());

    // Each session keeps its id through the re-cut: the old session of this
    // day that shares the most chunks with it lends its id (`sessionize::carry`).
    let old_rows = sqlx::query(
        "SELECT id, started_at, ended_at, member_count, title, summary, summary_model, summarized_at, \
                is_title_yours, opened_at, created_at \
         FROM data_audio_session \
         WHERE started_at >= $1::timestamptz AND started_at < $2::timestamptz ORDER BY started_at",
    )
    .bind(&start_str)
    .bind(&end_str)
    .fetch_all(&mut *tx)
    .await?;
    let mut old = Vec::with_capacity(old_rows.len());
    for r in &old_rows {
        old.push(OldSession {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            member_count: r.try_get("member_count")?,
            title: r.try_get("title")?,
            summary: r.try_get("summary")?,
            summary_model: r.try_get("summary_model")?,
            summarized_at: r.try_get("summarized_at")?,
            is_title_yours: r.try_get("is_title_yours")?,
            opened_at: r.try_get("opened_at")?,
            created_at: r.try_get("created_at")?,
        });
    }
    let old_ids: Vec<String> = old.iter().map(|o| o.id.clone()).collect();
    let old_spans: Vec<_> = old.iter().map(|o| (o.started_at, o.ended_at)).collect();
    let times: Vec<chrono::DateTime<chrono::Utc>> = chunks.iter().map(|c| c.start).collect();
    let pieces: Vec<std::ops::Range<usize>> =
        sessions.iter().map(|s| s.chunk_idx[0]..s.chunk_idx[s.chunk_idx.len() - 1] + 1).collect();
    let shared = carry::overlaps(&times, &pieces, &old_spans);
    let carried = carry::carry(&shared);
    let now = chrono::Utc::now();

    sqlx::query("DELETE FROM data_audio_session WHERE id = ANY($1)")
        .bind(&old_ids)
        .execute(&mut *tx)
        .await?;

    let (mut kept_ids, mut lost_ids, mut new_ids) = (Vec::new(), Vec::new(), Vec::new());
    for (n, s) in sessions.iter().enumerate() {
        let kept = carried[n].map(|o| &old[o]);
        // As for message conversations: text a model wrote from chunks that
        // are gone is dropped, and a session that grew is titled again only
        // while you have not opened it. Your own title stays.
        // Judged by count alone: the stitched text is one line of chunk
        // summaries, so `carry::lost_words` cannot tell a loss from growth.
        let lost = carry::lost_members(&shared[n], carried[n], |o| old[o].member_count);
        let grew = carried[n].is_some_and(|o| shared[n].get(&o).copied().unwrap_or(0) < s.chunk_idx.len());
        let retitle = lost || (grew && kept.is_some_and(|o| o.opened_at.is_none()));
        let yours = kept.is_some_and(|o| o.is_title_yours);
        let keep = |v: Option<&Option<String>>| if retitle { None } else { v.cloned().flatten() };
        let id = kept.map_or_else(|| carry::mint("aud", &date.to_string()), |o| o.id.clone());
        if kept.is_some() {
            kept_ids.push(id.clone());
            if lost {
                lost_ids.push(id.clone());
            }
        }
        sqlx::query(
            "INSERT INTO data_audio_session \
             (id, started_at, ended_at, speaker_mode, avg_db, member_count, content, title, summary, \
              summary_model, summarized_at, is_title_yours, opened_at, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, now())",
        )
        .bind(&id)
        .bind(s.start)
        .bind(s.end)
        .bind(s.speaker_mode as i16)
        .bind(s.avg_db)
        .bind(s.chunk_idx.len() as i32)
        .bind(if s.stitched.is_empty() { None } else { Some(&s.stitched) })
        .bind(if yours { kept.and_then(|o| o.title.clone()) } else { keep(kept.map(|o| &o.title)) })
        .bind(keep(kept.map(|o| &o.summary)))
        .bind(keep(kept.map(|o| &o.summary_model)))
        .bind(if retitle { None } else { kept.and_then(|o| o.summarized_at) })
        .bind(yours)
        .bind(kept.and_then(|o| o.opened_at))
        .bind(kept.map_or(now, |o| o.created_at))
        .execute(&mut *tx)
        .await?;
        new_ids.push(id);
    }
    carry::settle(&mut tx, ONTOLOGY, &old_ids, &kept_ids, &lost_ids, &new_ids, &shared).await?;
    tx.commit().await?;

    tracing::info!(date = %date, chunks = chunks.len(), sessions = sessions.len(), "audio sessionized");
    Ok(sessions.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(min: i64, db: f64, spk: i64, s: &str) -> Chunk {
        let base = chrono::DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        Chunk {
            start: base + chrono::Duration::minutes(min),
            end: base + chrono::Duration::minutes(min + 5),
            db: Some(db),
            speaker_count: Some(spk),
            summary: Some(s.to_string()),
            is_silent: false,
        }
    }

    #[test]
    fn topic_drift_within_one_context_stays_one_session() {
        // The case that killed the embedding approach: same desk, same 2 speakers,
        // same loudness — wildly different topics. Topic is not even a feature; the
        // acoustic context is flat, so it is one session no matter what is said.
        let chunks = vec![
            chunk(0, -22.0, 2, "stapler refills"),
            chunk(5, -22.0, 2, "invoices"),
            chunk(10, -22.0, 2, "shipping"),
            chunk(15, -22.0, 2, "lunch plans"),
            chunk(20, -22.0, 2, "the weekend match"),
        ];
        let s = sessionize(&chunks, DEFAULT_PENALTY);
        assert_eq!(s.len(), 1, "topic drift must not split a single context");
        assert_eq!(s[0].speaker_mode, 2);
        assert!(s[0].stitched.contains("stapler") && s[0].stitched.contains("match"));
    }

    #[test]
    fn a_real_context_shift_gets_its_own_session() {
        // Quiet writing → a conversation → quiet again. Two boundaries.
        let mut chunks = Vec::new();
        for i in 0..4 {
            chunks.push(chunk(i * 5, -42.0, 0, "writing"));
        }
        for i in 4..7 {
            chunks.push(chunk(i * 5, -20.0, 2, "talking about tide tables"));
        }
        for i in 7..11 {
            chunks.push(chunk(i * 5, -43.0, 0, "writing again"));
        }
        let s = sessionize(&chunks, DEFAULT_PENALTY);
        assert_eq!(s.len(), 3, "the conversation is its own session");
        assert_eq!(s[1].speaker_mode, 2, "middle session is the conversation");
        assert_eq!(s[0].speaker_mode, 0);
    }

    #[test]
    fn a_long_flat_stretch_stays_one_block() {
        // 120 chunks of overnight quiet. Flat features → one session, no
        // matter how long.
        let chunks: Vec<Chunk> =
            (0..120).map(|i| chunk(i * 5, -49.0, 0, "")).collect();
        let s = sessionize(&chunks, DEFAULT_PENALTY);
        assert_eq!(s.len(), 1, "a coherent 10h stretch is one block, not 120");
        assert_eq!(s[0].chunk_idx.len(), 120);
        assert_eq!(s[0].stitched, "", "silent session stitches to nothing");
    }

    /// A silent chunk must not put its summary into a session's content.
    ///
    /// The unit tests above can't reach this: they build `Chunk` directly and so
    /// assume the very thing that was broken — that a silent chunk arrives with no
    /// summary. In reality the drainer writes `text = ''` for no-speech audio while
    /// the model still fills in `summary`, so silent chunks arrive with prose
    /// attached. Pre-guard that prose was invented (a titled scene over a chunk
    /// the VAD measured as no-speech), and stitching it put a fabricated
    /// narrative into the transcript content of real sessions.
    ///
    /// The suppression is in the SELECT, so only a DB-backed test proves it.
    #[sqlx::test]
    async fn a_silent_chunk_contributes_no_prose(pool: sqlx::PgPool) {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 20).unwrap();
        let at = |h: u32, m: u32| {
            date.and_hms_opt(h, m, 0)
                .unwrap()
                .and_utc()
        };

        // Two chunks in one flat acoustic context: one real speech, one silent
        // carrying a fabricated summary. Same loudness/speakers so they land in a
        // single session — this is about content, not segmentation.
        for (i, (text, summary, start)) in [
            ("we should ship it friday", "talking about the release", at(14, 0)),
            ("", "Lantern Repair Hour — someone sanding a brass hinge", at(14, 5)),
        ]
        .iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO data_communication_transcription \
                 (id, text, summary, started_at, ended_at, speaker_count, \
                  source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'stream_ios_microphone', 'ios')",
            )
            .bind(format!("t{i}"))
            .bind(text)
            .bind(summary)
            .bind(start)
            .bind(*start + chrono::Duration::minutes(5))
            .bind(1i32)
            .bind(format!("s{i}"))
            .execute(&pool)
            .await
            .expect("insert chunk");
        }

        sessionize_day(&pool, date).await.expect("sessionize");

        let content: Vec<Option<String>> =
            sqlx::query_scalar("SELECT content FROM data_audio_session ORDER BY started_at")
                .fetch_all(&pool)
                .await
                .expect("read sessions");
        let joined = content.into_iter().flatten().collect::<Vec<_>>().join(" ");

        assert!(
            joined.contains("release"),
            "the speech chunk's summary must survive, got: {joined:?}",
        );
        assert!(
            !joined.contains("hinge"),
            "a silent chunk's summary must never reach session content, got: {joined:?}",
        );
    }

    async fn chunk_at(pool: &sqlx::PgPool, id: &str, start: chrono::DateTime<chrono::Utc>, speakers: i32, text: &str) {
        sqlx::query(
            "INSERT INTO data_communication_transcription \
             (id, text, summary, started_at, ended_at, speaker_count, \
              source_stream_id, source_table, source_provider) \
             VALUES ($1, $2, $2, $3, $4, $5, $1, 'stream_ios_microphone', 'ios')",
        )
        .bind(id)
        .bind(text)
        .bind(start)
        .bind(start + chrono::Duration::minutes(5))
        .bind(speakers)
        .execute(pool)
        .await
        .expect("insert chunk");
    }

    async fn ids(pool: &sqlx::PgPool) -> Vec<(String, i32, Option<String>)> {
        sqlx::query_as("SELECT id, member_count, title FROM data_audio_session ORDER BY started_at")
            .fetch_all(pool)
            .await
            .expect("read sessions")
    }

    #[sqlx::test]
    async fn an_audio_session_keeps_its_id_through_a_re_cut(pool: sqlx::PgPool) {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 20).unwrap();
        let at = |h: u32, m: u32| date.and_hms_opt(h, m, 0).unwrap().and_utc();
        for (i, m) in [0, 5, 10].into_iter().enumerate() {
            chunk_at(&pool, &format!("t{i}"), at(14, m), 2, "an invented chat about the garden").await;
        }
        sessionize_day(&pool, date).await.expect("sessionize");
        let first = ids(&pool).await;
        assert_eq!(first.len(), 1);

        // A chunk that arrives late, inside the same conversation, moves its
        // end; the id stays, and so does a title you have read.
        sqlx::query("UPDATE data_audio_session SET title = 'Invented title', opened_at = now()")
            .execute(&pool)
            .await
            .unwrap();
        chunk_at(&pool, "t3", at(14, 15), 2, "more of the invented chat").await;
        sessionize_day(&pool, date).await.expect("sessionize again");
        assert_eq!(ids(&pool).await, vec![(first[0].0.clone(), 4, Some("Invented title".to_string()))]);

        // Deleting a chunk drops a title the model wrote from it.
        sqlx::query("DELETE FROM data_communication_transcription WHERE id = 't1'").execute(&pool).await.unwrap();
        sessionize_day(&pool, date).await.expect("sessionize after a deletion");
        assert_eq!(ids(&pool).await, vec![(first[0].0.clone(), 3, None)]);
    }
}
