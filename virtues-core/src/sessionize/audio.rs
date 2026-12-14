//! Audio sessionization: five-minute recordings into conversations and the
//! quiet stretches between them.
//!
//! Ambient audio is captured in chunks of about five minutes, hundreds a day,
//! each transcribed alone. This rolls a day's chunks up into **sessions** of
//! two kinds:
//!
//!   - a **conversation**: a run of speech. It ends when speech stops for
//!     [`SPEECH_STOPS`], or when you arrive somewhere new while speech has
//!     paused for [`ARRIVAL_PAUSE`]. A short lull stays inside it, and talking
//!     as you walk in from the car stays one conversation;
//!   - a **quiet stretch**: the recording between conversations, with no
//!     speech in it. It ends when speech starts or the recording stops.
//!
//! A change of subject never ends a conversation: one dinner covers ten
//! subjects. Subjects belong to headings inside a conversation, written
//! later. Loudness is not read either. It moves inside one conversation and
//! often does not move across a long silence, so a cut at its changes kept
//! long silences inside one session and split continuous speech (the project
//! owner, 2026-11-30, after both rules were run on their own recordings:
//! "Go"). See `agents/plan/sessions-plan.md`.
//!
//! `speaker_mode` is the most voices any chunk of the session had: 0 for a
//! quiet stretch, 1 for one voice throughout (a memo, something playing, you
//! alone), 2 or 3 for a conversation between people. Readers name the session
//! from it; a session with one voice is not called a conversation.
//!
//! This is **mechanical**. It finds boundaries and stitches the chunk
//! summaries it already has; it writes no titles and calls no model, so a
//! re-cut after a deletion needs none and gives the same answer every time.

use super::carry;
use crate::error::Result;
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};

/// The record type name of an audio session, as links and redirects name it.
pub const RECORD_TYPE: &str = "audio_session";

/// The key every audio re-cut locks on. The day pass cuts a whole day at a
/// time, and two days' windows can overlap, so there is one lock for all.
pub(crate) const LOCK_KEY: &str = "all";

/// A conversation ends when no speech is heard for this long.
pub const SPEECH_STOPS: Duration = Duration::minutes(15);

/// An arrival somewhere new ends a conversation only when speech has also
/// paused for this long. Most arrivals happen mid-sentence, and ending there
/// would cut continuous speech.
pub const ARRIVAL_PAUSE: Duration = Duration::minutes(5);

/// An audio session as the last cut of its day left it.
struct OldSession {
    id: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    member_count: i32,
    title: Option<String>,
    summary: Option<String>,
    summary_model: Option<String>,
    summarized_at: Option<DateTime<Utc>>,
    is_title_yours: bool,
    opened_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// A transcribed 5-minute recording, the input unit.
#[derive(Debug, Clone)]
pub struct Chunk {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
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

/// Why a session ended, written to `closed_by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Speech stopped for [`SPEECH_STOPS`].
    Silence,
    /// You arrived somewhere new during a pause of [`ARRIVAL_PAUSE`].
    Arrival,
    /// A quiet stretch ended because speech began.
    Speech,
    /// A quiet stretch ended because the recording stopped for [`SPEECH_STOPS`].
    Recording,
    /// The day's recordings ended.
    Day,
}

impl End {
    pub fn as_str(self) -> &'static str {
        match self {
            End::Silence => "silence",
            End::Arrival => "arrival",
            End::Speech => "speech",
            End::Recording => "recording",
            End::Day => "day",
        }
    }
}

/// One session: a span, the chunks it covers, their stitched content, and a
/// speaker profile. No title, no generated summary — see the module doc.
#[derive(Debug, Clone)]
pub struct Session {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Indices into the input slice, in order and with none skipped.
    pub chunk_idx: Vec<usize>,
    /// The chunk summaries, joined — the detective's content clue and the search
    /// document. Empty for a quiet stretch (nothing was said).
    pub stitched: String,
    /// The most voices any chunk had: 0 quiet, 1 one voice, 2 a pair, 3 a group.
    pub speaker_mode: u8,
    /// Mean loudness, for the labeller downstream.
    pub avg_db: Option<f64>,
    pub closed_by: End,
}

/// Diarization garbage-collector: real social contexts are silent, solo, a pair,
/// or a group. Beyond three the count is noise. A chunk with no speech has no
/// speakers, whatever count it carries.
fn speaker_bucket(c: &Chunk) -> u8 {
    if c.is_silent {
        return 0;
    }
    c.speaker_count.unwrap_or(0).clamp(0, 3) as u8
}

/// Whether an arrival falls after `after` and at or before `up_to`. `arrivals`
/// is sorted.
fn arrived_between(arrivals: &[DateTime<Utc>], after: DateTime<Utc>, up_to: DateTime<Utc>) -> bool {
    let i = arrivals.partition_point(|a| *a <= after);
    arrivals.get(i).is_some_and(|a| *a <= up_to)
}

/// Cut a day's chunks into conversations and quiet stretches. Pure — no I/O,
/// no model. Chunks must be in time order; `arrivals` are the times you
/// arrived somewhere new, sorted.
pub fn sessionize(chunks: &[Chunk], arrivals: &[DateTime<Utc>]) -> Vec<Session> {
    // Conversations: each runs from its first chunk of speech to its last, so
    // the silent chunks of a short lull are inside it.
    let mut ranges: Vec<(usize, usize, End)> = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    for (i, c) in chunks.iter().enumerate() {
        if c.is_silent {
            continue;
        }
        run = match run {
            None => Some((i, i)),
            Some((first, last)) => {
                let prev = &chunks[last];
                let pause = c.start - prev.end;
                let ended = if pause >= SPEECH_STOPS {
                    Some(End::Silence)
                } else if pause >= ARRIVAL_PAUSE && arrived_between(arrivals, prev.start, c.start) {
                    Some(End::Arrival)
                } else {
                    None
                };
                match ended {
                    Some(end) => {
                        ranges.push((first, last, end));
                        Some((i, i))
                    }
                    None => Some((first, i)),
                }
            }
        };
    }
    if let (Some((first, last)), Some(day_end)) = (run, chunks.last().map(|c| c.end)) {
        // The last conversation ended in silence when the recording went on
        // without speech; otherwise the day's recordings ended on it.
        let end = if day_end - chunks[last].end >= SPEECH_STOPS { End::Silence } else { End::Day };
        ranges.push((first, last, end));
    }

    // Quiet stretches: the chunks no conversation holds, split where the
    // recording itself stopped.
    let mut covered = vec![false; chunks.len()];
    for (first, last, _) in &ranges {
        covered[*first..=*last].fill(true);
    }
    let mut i = 0;
    while i < chunks.len() {
        if covered[i] {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut end = End::Day;
        loop {
            match chunks.get(j + 1) {
                None => break,
                Some(_) if covered[j + 1] => {
                    end = End::Speech;
                    break;
                }
                Some(next) if next.start - chunks[j].end >= SPEECH_STOPS => {
                    end = End::Recording;
                    break;
                }
                Some(_) => j += 1,
            }
        }
        ranges.push((i, j, end));
        i = j + 1;
    }
    ranges.sort_by_key(|r| r.0);

    ranges
        .into_iter()
        .map(|(a, b, closed_by)| {
            let seg = &chunks[a..=b];
            let stitched = seg
                .iter()
                .filter_map(|c| c.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()))
                .collect::<Vec<_>>()
                .join(" ");
            // The most voices at once, not the commonest count: a conversation
            // of three talking chunks and a five-chunk lull is still a
            // conversation.
            let speaker_mode = seg.iter().map(speaker_bucket).max().unwrap_or(0);
            let dbs: Vec<f64> = seg.iter().filter_map(|c| c.db).collect();
            let avg_db = if dbs.is_empty() { None } else { Some(dbs.iter().sum::<f64>() / dbs.len() as f64) };
            Session {
                start: seg[0].start,
                end: seg[seg.len() - 1].end,
                chunk_idx: (a..=b).collect(),
                stitched,
                speaker_mode,
                avg_db,
                closed_by,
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
    // Null it here rather than filtering the row out: a silent chunk still
    // belongs to a session, either the lull inside a conversation or a quiet
    // stretch, and a quiet stretch stitches to nothing.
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
/// the old session it shares the most chunks with, so a link, a project item or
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
    carry::lock(&mut tx, RECORD_TYPE, LOCK_KEY).await?;
    let chunks = day_chunks(&mut *tx, &start_str, &end_str).await?;
    let arrivals: Vec<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT started_at FROM data_location_visit \
         WHERE started_at >= $1::timestamptz AND started_at < $2::timestamptz \
           AND deleted_at_source IS NULL AND NOT is_archived ORDER BY started_at",
    )
    .bind(&start_str)
    .bind(&end_str)
    .fetch_all(&mut *tx)
    .await?;

    let sessions = sessionize(&chunks, &arrivals);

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
    let times: Vec<DateTime<Utc>> = chunks.iter().map(|c| c.start).collect();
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
              summary_model, summarized_at, is_title_yours, opened_at, created_at, closed_by, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, now())",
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
        .bind(s.closed_by.as_str())
        .execute(&mut *tx)
        .await?;
        new_ids.push(id);
    }
    carry::settle(&mut tx, RECORD_TYPE, &old_ids, &kept_ids, &lost_ids, &new_ids, &shared).await?;
    tx.commit().await?;

    tracing::info!(date = %date, chunks = chunks.len(), sessions = sessions.len(), "audio sessionized");
    Ok(sessions.len() as u32)
}

/// Cut again up to `limit` days whose sessions were written before this rule:
/// their `closed_by` is empty, which every session written here fills in. The
/// newest days go first. Ids are carried, so a link or a search hit that
/// names an old session still opens the one holding its recordings. Returns
/// the days cut.
pub async fn recut_old_days(pool: &PgPool, limit: usize) -> Result<usize> {
    let rows: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, started_at FROM data_audio_session WHERE closed_by IS NULL ORDER BY started_at DESC LIMIT 500",
    )
    .fetch_all(pool)
    .await?;
    let mut days: Vec<(chrono::NaiveDate, Vec<String>)> = Vec::new();
    for (id, started_at) in rows {
        let tz = super::messages::zone_at(pool, started_at).await?;
        let date = started_at.with_timezone(&tz).date_naive();
        match days.iter().position(|(d, _)| *d == date) {
            Some(i) => days[i].1.push(id),
            None if days.len() < limit => days.push((date, vec![id])),
            None => {}
        }
    }
    for (date, ids) in &days {
        sessionize_day(pool, *date).await?;
        // A session the day's window did not hold is marked, so it is not
        // picked again on every pass.
        sqlx::query("UPDATE data_audio_session SET closed_by = $2 WHERE id = ANY($1) AND closed_by IS NULL")
            .bind(ids)
            .bind(End::Day.as_str())
            .execute(pool)
            .await?;
    }
    Ok(days.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(min: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap() + Duration::minutes(min)
    }

    /// A five-minute chunk of speech starting at `min`.
    fn chunk(min: i64, spk: i64, s: &str) -> Chunk {
        Chunk { start: at(min), end: at(min + 5), db: Some(-22.0), speaker_count: Some(spk), summary: Some(s.to_string()), is_silent: false }
    }

    /// A five-minute chunk with no speech.
    fn quiet(min: i64) -> Chunk {
        Chunk { is_silent: true, summary: None, speaker_count: Some(0), ..chunk(min, 0, "") }
    }

    fn shape(sessions: &[Session]) -> Vec<(usize, u8, End)> {
        sessions.iter().map(|s| (s.chunk_idx.len(), s.speaker_mode, s.closed_by)).collect()
    }

    #[test]
    fn a_change_of_subject_does_not_end_a_conversation() {
        let chunks = vec![
            chunk(0, 2, "stapler refills"),
            chunk(5, 2, "invoices"),
            chunk(10, 2, "shipping"),
            chunk(15, 2, "lunch plans"),
            chunk(20, 2, "the weekend match"),
        ];
        let s = sessionize(&chunks, &[]);
        assert_eq!(shape(&s), vec![(5, 2, End::Day)]);
        assert!(s[0].stitched.contains("stapler") && s[0].stitched.contains("match"));
    }

    #[test]
    fn speech_stopping_ends_a_conversation_and_a_short_lull_does_not() {
        let mut chunks = vec![chunk(0, 2, "talking about tide tables"), quiet(5), quiet(10), chunk(15, 2, "still the tides")];
        // Then twenty minutes with no speech, and someone else.
        chunks.extend([quiet(20), quiet(25), quiet(30), quiet(35), chunk(40, 3, "a group arrives")]);
        let s = sessionize(&chunks, &[]);
        assert_eq!(
            shape(&s),
            vec![(4, 2, End::Silence), (4, 0, End::Speech), (1, 3, End::Day)],
            "the ten-minute lull is inside the first conversation; the twenty-minute one ends it"
        );
        assert_eq!(s[1].stitched, "", "a quiet stretch stitches to nothing");
    }

    #[test]
    fn an_arrival_ends_a_conversation_only_when_speech_has_paused() {
        // Talking as you walk in: the arrival falls between two back-to-back chunks.
        let walking_in = vec![chunk(0, 2, "in the car"), chunk(5, 2, "through the door")];
        assert_eq!(sessionize(&walking_in, &[at(5)]).len(), 1);

        // Seven minutes without speech, and you arrived somewhere in them.
        let paused = vec![chunk(0, 2, "in the car"), quiet(5), chunk(12, 2, "at the cafe")];
        let s = sessionize(&paused, &[at(8)]);
        assert_eq!(shape(&s), vec![(1, 2, End::Arrival), (1, 0, End::Speech), (1, 2, End::Day)]);
        // The same pause with no arrival is a lull.
        assert_eq!(sessionize(&paused, &[]).len(), 1);
    }

    #[test]
    fn one_voice_throughout_is_not_a_conversation_between_people() {
        let s = sessionize(&[chunk(0, 1, "a memo"), chunk(5, 1, "more of the memo")], &[]);
        assert_eq!(shape(&s), vec![(2, 1, End::Day)]);
    }

    #[test]
    fn a_long_quiet_stretch_is_one_block_until_the_recording_stops() {
        let mut chunks: Vec<Chunk> = (0..120).map(|i| quiet(i * 5)).collect();
        assert_eq!(shape(&sessionize(&chunks, &[])), vec![(120, 0, End::Day)]);
        // The phone stops recording for an hour, then records quiet again.
        chunks.push(quiet(120 * 5 + 60));
        assert_eq!(shape(&sessionize(&chunks, &[])), vec![(120, 0, End::Recording), (1, 0, End::Day)]);
    }

    #[test]
    fn the_last_conversation_ends_in_silence_when_the_recording_goes_on() {
        let chunks = vec![chunk(0, 2, "goodnight"), quiet(5), quiet(10), quiet(15), quiet(20)];
        assert_eq!(shape(&sessionize(&chunks, &[])), vec![(1, 2, End::Silence), (4, 0, End::Day)]);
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
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_silent_chunk_contributes_no_prose(pool: sqlx::PgPool) {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 20).unwrap();
        let at = |h: u32, m: u32| {
            date.and_hms_opt(h, m, 0)
                .unwrap()
                .and_utc()
        };

        // A chunk of real speech, then a silent one carrying a fabricated
        // summary. This is about content, whichever session each lands in.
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

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_day_cut_by_an_older_rule_is_cut_again_and_keeps_its_ids(pool: sqlx::PgPool) {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 20).unwrap();
        let at = |h: u32, m: u32| date.and_hms_opt(h, m, 0).unwrap().and_utc();
        // Two conversations an hour apart, which an older cut wrote as one session.
        for (i, (h, m)) in [(14, 0), (14, 5), (15, 30)].into_iter().enumerate() {
            chunk_at(&pool, &format!("t{i}"), at(h, m), 2, "an invented chat about the garden").await;
        }
        sqlx::query(
            "INSERT INTO data_audio_session (id, started_at, ended_at, speaker_mode, member_count, content, source_table, source_provider) \
             VALUES ('aud_old', $1, $2, 2, 3, 'an invented chat about the garden', 'derived', 'virtues')",
        )
        .bind(at(14, 0))
        .bind(at(15, 35))
        .execute(&pool)
        .await
        .unwrap();

        assert_eq!(recut_old_days(&pool, 10).await.unwrap(), 1);
        let rows: Vec<(String, i32, Option<String>)> =
            sqlx::query_as("SELECT id, member_count, closed_by FROM data_audio_session ORDER BY started_at")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(rows.len(), 2, "the hour without speech ends the first conversation");
        assert_eq!((rows[0].0.as_str(), rows[0].1, rows[0].2.as_deref()), ("aud_old", 2, Some("silence")), "the larger half keeps the id");
        assert!(rows[1].2.is_some());
        assert_eq!(recut_old_days(&pool, 10).await.unwrap(), 0, "a day cut by this rule is not cut again");
    }

    async fn ids(pool: &sqlx::PgPool) -> Vec<(String, i32, Option<String>)> {
        sqlx::query_as("SELECT id, member_count, title FROM data_audio_session ORDER BY started_at")
            .fetch_all(pool)
            .await
            .expect("read sessions")
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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
