//! Drain logic for the transcription_resolution cron action.
//!
//! Selects untranscribed recordings via LEFT JOIN, calls Gemini for each one,
//! and INSERTs the result into `data_communication_transcription`. Silent
//! recordings are inserted directly with empty text and never hit Gemini.

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgPool, Row};
use uuid::Uuid;
use virtues::virtues_api::client::{BearerClient, Purpose};
use virtues_registry::models::{default_model_for_slot, ModelSlot};

// The audio model is the registry's Omni slot (currently google/gemini-3-flash),
// resolved at call time — never a hardcoded id here. "Omni" = an audio-native
// model that ingests audio as native tokens (~25/sec, ~7.5K for a 5-min clip —
// cheap) and does scene understanding (speech + ambient sounds + music +
// setting), which is what a life-log wants, NOT bare speech-to-text. gemini-3
// won a controlled 5-clip bench on cost/speed/accuracy/JSON-validity; see
// ModelSlot::Omni. Audio requires reasoning_effort:low (below) — it's the only
// tier whose thinking budget the gateway honors.

/// Below this, an audio file has no real content (an empty/glitch AAC container
/// is ~28 bytes). Real speech recordings are hundreds of KB. Sub-kilobyte files
/// are recorded as silent rather than sent to Gemini (which returns an empty
/// body → an unrecoverable parse error that otherwise retries forever).
const MIN_AUDIO_BYTES: usize = 1024;

/// Give up on a recording after this many failed transcription attempts. Past
/// this it's never re-selected, so a poison record can't loop-bill Gemini
/// forever AND it stops wedging the head of the oldest-first queue. Counter
/// lives in data_audio_recording.metadata (no schema migration).
const MAX_TRANSCRIBE_ATTEMPTS: i64 = 4;

/// Exponential backoff base: a failed recording isn't re-selected until
/// base * 2^attempts seconds have passed (2m, 4m, 8m, 16m). Spaces retries so a
/// transient failure recovers without re-billing every 2-min cron tick, and the
/// backoff window also lets the queue flow past it to fresh records meanwhile.
const RETRY_BACKOFF_BASE_SECS: i64 = 120;

/// How many gave-up recordings `recheck_gave_up` looks at in one run. Each is
/// one file read, so a server with hundreds clears them in a few runs.
const RECHECK_BATCH: i64 = 200;

/// Post-transcription hallucination guard. Gemini's failure mode on near-silent
/// audio is fluent narration of nothing — a "morning routine" invented over a
/// quiet room. We catch it by proportion: a transcript can only be as long as
/// the RECORDING could physically carry speech.
///
/// This budget is anchored to the recording's duration, NOT to the VAD's
/// measured speech-seconds. That distinction was learned the hard way. The VAD
/// is an excellent speech *presence* detector and a poor speech *duration*
/// estimator: on 17 chunks of confirmed conversation (300s each, 81-91% of
/// energy in the 300-3400Hz voice band) it measured only 5.6-31.5 speech-secs
/// against 50-86s of actual voice activity — undermeasuring by 1.5-14×, because
/// MarbleNet fires on onsets and its longest contiguous run was ~3-6s even at
/// p=0.5. Budgeting against that number deleted ~66 chunks/day of real
/// conversation for 16 days: every transcript was suppressed to an empty row,
/// and `drain`'s `t.id IS NULL` made the loss permanent.
///
/// 30 chars/sec is ~360 wpm — well past any real speaker, and it sits in the
/// empirical valley of this box's own 1,243 transcripts, whose genuine-speech
/// mode tapers out at 24.5 chars/sec while the runaway/looping mode starts
/// around 45 and runs to 137. Fires only when a duration is known — an unknown
/// duration never suppresses (fail-open).
const MAX_CHARS_PER_AUDIO_SEC: f32 = 30.0;
const HALLUCINATION_SLACK_CHARS: f32 = 80.0;

const SYSTEM_PROMPT: &str = r#"You transcribe short audio clips from a personal wearable mic. Your output is the SOLE source of truth for an automated event timeline and daily summary a person reads about their own life — they never hear the audio; they read what you write as fact. One invented detail — an event that didn't happen, a word no one said, a name no one spoke — is accepted as true and quietly destroys trust in the whole system. Omissions are safe and recoverable: the audio is kept and can be re-processed. Fabrications are not. So report only what you actually hear, and when unsure, leave it out.

Output ONLY a raw JSON object — no markdown, no code fences, no prose.

Schema:
{"title":"1-4 words naming what is audible, as a heading","summary":"1 sentence, only what is actually heard; '' or 'Mostly quiet' if little is audible","text":"verbatim speech, '' if none","language":"ISO 639-1","confidence":0.0-1.0 in the speech transcript,"speaker_count":integer,"tags":["<=8, for content actually present"],"entities":{"people":[{"name":"string","said":"verbatim clause they were named in, <=15 words"}],"places":[{"name":"string","said":"..."}],"organizations":[{"name":"string","said":"..."}]},"scene":{"sounds":["only distinctly identifiable non-speech sounds actually heard"],"music":"description only if music is clearly present, else null","setting":"place ONLY if a distinctive sound proves it, else 'unknown'"}}

Rules:
- REPORT, DON'T INFER. Write what you hear, never what it implies. A sound is not an activity: list "grinding noise" in scene.sounds, but never write "making coffee"; footsteps are not "a walk"; typing is not "working". Activities enter the record ONLY if spoken aloud.
- text: exact words, keep fillers (um, uh). When more than one voice speaks, start each change of voice with "[Speaker]:". Never number or name speakers: you cannot tell who they are, and a number would read as the same person in the next clip. Mark unclear speech "[inaudible]" — never substitute a plausible guess. Vocals someone present sings or hums ARE speech: transcribe the lyrics verbatim, within the repeat rule below. Recorded music playing from a speaker is background media.
- Never repeat a phrase more than twice, even if the audio seems to loop or a song repeats it: a loop is a transcription error, and a chorus is kept twice at most.
- Background TV, radio, or podcast is NOT the wearer speaking. Note it as a "background_media" sound; never attribute its words as first-person speech.
- entities: only names explicitly spoken and unambiguous. entities[].said quotes the clause verbatim, <=15 words. Omit anything uncertain — never guess a plausible-sounding name. For tech and AI terms that are clearly spoken, spell the real word (Claude, Cursor, Codex, GPT, Gemini, repo, agent) rather than an acoustically similar non-word: "Claude", not "claw"/"cloud". That is spelling a word you heard, not guessing a name.
- "Virtues" is the name of the wearer's assistant. When someone clearly says it to the assistant ("Virtues, remind me to…"), write "Virtues" in text, not "virtue's" or "virtue". Never write it for a word you did not hear.
- title: 1-4 words, a heading for the clip. With speech, name the subject spoken about, never the act of speaking: no "Conversation about", "Discussion of", "Talk about", and no description of who is speaking. Without speech, name the most distinct sound, or "Mostly quiet". Sentence case, no trailing punctuation.
- confidence: confidence in the SPEECH transcript only (0.0 if no speech, 0.9+ if clear).
- MOSTLY-QUIET audio (no clear speech, only faint or indistinct sound): text:"", confidence:0.0, list only sounds you can distinctly name (often none), summary:"Mostly quiet". Do NOT build a narrative, routine, or agenda from faint ambience.
- SILENT audio (no speech, no distinct sound): {"title":"Silence","summary":"Silent audio","text":"","language":"en","confidence":0.0,"speaker_count":0,"tags":["silence"],"entities":{"people":[],"places":[],"organizations":[]},"scene":{"sounds":[],"music":null,"setting":"unknown"}}

OVERRIDING RULE: better to report too little than to add anything unclear. Never trade accuracy for completeness. A short, true record is a success; a rich, embellished one is a failure.
"#;

#[derive(Debug, thiserror::Error)]
enum TranscribeError {
    #[error("virtues-api rate limited (429)")]
    RateLimited,
    /// The call never reached a model: no connection, an empty wallet, a
    /// lapsed subscription, or a gateway that is down. Nothing is wrong with
    /// the recording, so it does not count as one of its attempts, and the
    /// drain stops until the next run, as it does for a rate limit.
    #[error("{0}")]
    Unavailable(String),
    /// Gemini returned an empty response body — the recording has no
    /// transcribable speech (silent/near-silent audio). Deterministic, NOT
    /// transient, so the caller records it as a silent transcript and marks it
    /// DONE rather than retrying it forever (which re-bills the audio input on
    /// every cron tick — the cause of the runaway auto-top-up drain).
    #[error("empty transcription response (silent audio)")]
    EmptyResponse,
    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

/// Answers that say the call could not be served, whatever the recording:
/// no subscription or an empty wallet (401, 402, 403), and a gateway that is
/// down (502, 503, 504). A recording that gets one of these keeps its
/// attempts. A 500 still counts, because a recording the provider cannot read
/// can cause one, and counting it is what stops one recording being sent
/// forever.
fn unavailable(status: u16) -> bool {
    matches!(status, 401 | 402 | 403 | 502 | 503 | 504)
}

#[derive(Debug, Deserialize)]
struct TranscriptionResponse {
    title: Option<String>,
    summary: Option<String>,
    #[serde(default)]
    text: String,
    language: Option<String>,
    confidence: Option<f64>,
    speaker_count: Option<i32>,
    tags: Option<Vec<String>>,
    entities: Option<Value>,
    /// Audio scene block (sounds/music/setting) — the non-speech "essence"
    /// of the moment. Stored in the transcription row's metadata JSONB.
    scene: Option<Value>,
}

/// One row from the LEFT JOIN selecting untranscribed recordings.
struct PendingRecording {
    source_stream_id: String,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    duration_seconds: Option<f64>,
    /// `None` for metadata-only rows — silent chunks ship no audio bytes.
    audio_url: Option<String>,
    audio_format: String,
    is_silent: bool,
    /// The phone cut this chunk when the owner said the wake phrase ("Hey
    /// Virtues"): it ends with a spoken request someone is waiting on.
    wake: bool,
    /// A live voice session ran during this chunk, so it holds both sides
    /// of a conversation the assistant already answered.
    voice: bool,
}

/// Resolve `audio_url` against both the lake and the legacy layout.
///
/// New rows store a lake `storage_key` (relative to the storage root). Rows
/// written before the lake landed store a path relative to the server's cwd — the
/// old `data/lake/ios_microphone/…`, which ignored STORAGE_PATH and parked the
/// audio outside the configured lake entirely. Try the lake first, then fall back,
/// so the ~858 existing recordings keep transcribing without a data migration.
///
/// The root MUST be resolved exactly as the writer does — default included. A
/// reader that omitted the default while the writer applied it would look for
/// recordings relative to the cwd that had been written to the lake: never
/// found, "audio file missing", silently never transcribed.
///
/// That invariant used to rest on this comment. It now rests on
/// `storage::lake::lake_root`, which both sides call.
fn read_audio(audio_url: &str) -> std::io::Result<Vec<u8>> {
    std::fs::read(audio_path(audio_url))
}

/// Where `audio_url` is on disk: in the lake if the file is there, otherwise
/// the path as stored.
fn audio_path(audio_url: &str) -> std::path::PathBuf {
    let in_lake = virtues::storage::lake::lake_root().join(audio_url);
    if in_lake.exists() {
        in_lake
    } else {
        std::path::PathBuf::from(audio_url)
    }
}

/// Put the repaired bytes where the unfinished file was. The new file is
/// written beside the old one and renamed over it, so a reader sees one or the
/// other whole. The lake's row for the object then gets the new size and
/// digest.
async fn store_repaired(db: &PgPool, audio_url: &str, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let path = audio_path(audio_url);
    let mut tmp_name = path.file_name().context("audio path has no file name")?.to_owned();
    tmp_name.push(".repair-tmp");
    let tmp = path.with_file_name(tmp_name);
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, &path)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("write {}", path.display()));
    }
    virtues::storage::lake::record_media_rewrite(db, audio_url, bytes)
        .await
        .context("update the lake row")?;
    Ok(())
}

/// Give recordings that gave up before this code existed one more pass, if
/// their file is the kind `repair` can rebuild.
///
/// A recording uploaded unfinished failed at the model every time and stopped
/// at the attempt cap. The drain's SELECT cannot tell those from recordings
/// that gave up for another reason, because the difference is in the file. So
/// this looks once at the file of each gave-up recording: one with no `moov`
/// gets its attempts cleared and goes through the drain again, where it is
/// repaired. Every recording looked at is marked `moov_checked`, so it is
/// never looked at twice, and a recording that gave up for another reason
/// stays given up. The skill's gate lets a run start while unmarked gave-up
/// recordings remain.
async fn recheck_gave_up(db: &PgPool) -> Result<()> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        r#"SELECT r.source_stream_id, r.audio_url
             FROM data_audio_recording r
             LEFT JOIN data_communication_transcription t
                 ON t.source_stream_id = r.source_stream_id
            WHERE t.id IS NULL
              AND COALESCE((r.metadata->>'transcribe_attempts')::int, 0) >= $1
              AND r.metadata->>'moov_checked' IS NULL
            ORDER BY r.created_at ASC
            LIMIT $2"#,
    )
    .bind(MAX_TRANSCRIBE_ATTEMPTS)
    .bind(RECHECK_BATCH)
    .fetch_all(db)
    .await
    .context("failed to query gave-up recordings")?;

    let mut reopened = 0usize;
    for (stream_id, audio_url) in &rows {
        // A missing or unreadable file is not one the repair can help.
        let unfinished = audio_url
            .as_deref()
            .and_then(|u| read_audio(u).ok())
            .is_some_and(|b| crate::repair::lacks_moov(&b));
        let sql = if unfinished {
            r#"UPDATE data_audio_recording
                  SET metadata = (COALESCE(metadata, '{}'::jsonb)
                                  - 'transcribe_attempts' - 'transcribe_last_attempt')
                                 || '{"moov_checked": true}'::jsonb
                WHERE source_stream_id = $1"#
        } else {
            r#"UPDATE data_audio_recording
                  SET metadata = COALESCE(metadata, '{}'::jsonb) || '{"moov_checked": true}'::jsonb
                WHERE source_stream_id = $1"#
        };
        sqlx::query(sql)
            .bind(stream_id)
            .execute(db)
            .await
            .context("failed to mark a gave-up recording as checked")?;
        reopened += unfinished as usize;
    }
    if !rows.is_empty() {
        tracing::info!(
            checked = rows.len(),
            reopened,
            "looked at gave-up recordings for files uploaded unfinished"
        );
    }
    Ok(())
}

/// Decode one queried row into a `PendingRecording`, surfacing a column-decode
/// failure as an `Err` instead of panicking — `Row::get` unwraps internally, so
/// any schema/type drift would otherwise abort the whole drain. Callers count a
/// failure here as a failed record and move on.
fn decode_pending(row: &sqlx::postgres::PgRow) -> Result<PendingRecording> {
    Ok(PendingRecording {
        source_stream_id: row.try_get("source_stream_id")?,
        started_at: row.try_get("started_at")?,
        ended_at: row.try_get("ended_at")?,
        duration_seconds: row.try_get("duration_seconds")?,
        audio_url: row.try_get("audio_url")?,
        audio_format: row.try_get("audio_format")?,
        is_silent: row.try_get("is_silent")?,
        wake: row.try_get("wake")?,
        voice: row.try_get("voice")?,
    })
}

/// Whether a chunk the wake phrase cut is waiting for its transcript. Recent
/// ones only: an old wake chunk that keeps failing must not end every run.
async fn wake_waiting(db: &PgPool) -> bool {
    let found = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1 FROM data_audio_recording r
               LEFT JOIN data_communication_transcription t
                   ON t.source_stream_id = r.source_stream_id
               WHERE t.id IS NULL
                 AND (r.metadata->>'wake')::boolean IS TRUE
                 AND r.created_at > now() - interval '10 minutes')"#,
    )
    .fetch_one(db)
    .await;
    match found {
        Ok(v) => v,
        Err(e) => {
            // The check failing only costs the early stop: this run keeps
            // draining, as it did before wake chunks existed.
            tracing::warn!(error = %e, "could not check for a waiting wake chunk");
            false
        }
    }
}

/// Drain up to `batch_size` untranscribed recordings.
///
/// Returns `(transcribed_via_gemini, skipped_silent, failed)`.
pub async fn drain(db: &PgPool, batch_size: i64) -> Result<(usize, usize, usize)> {
    // A failure here costs old recordings their second pass this run. It must
    // not stop new ones being transcribed.
    if let Err(e) = recheck_gave_up(db).await {
        tracing::warn!(error = %e, "could not recheck gave-up recordings");
    }

    let rows = sqlx::query(
        r#"
        SELECT r.source_stream_id, r.started_at, r.ended_at, r.duration_seconds,
               r.audio_url, r.audio_format, r.is_silent,
               COALESCE((r.metadata->>'wake')::boolean, false) AS wake,
               COALESCE((r.metadata->>'voice')::boolean, false) AS voice
        FROM data_audio_recording r
        LEFT JOIN data_communication_transcription t
            ON t.source_stream_id = r.source_stream_id
        WHERE t.id IS NULL
          -- Give-up cap: stop re-selecting (and re-billing) a recording after
          -- $2 failures. Also unblocks head-of-line — a poison record at the
          -- front no longer wedges the whole oldest-first queue.
          AND COALESCE((r.metadata->>'transcribe_attempts')::int, 0) < $2
          -- Exponential backoff: skip a recently-failed recording until
          -- base * 2^attempts seconds have elapsed.
          AND (
            r.metadata->>'transcribe_last_attempt' IS NULL
            OR (r.metadata->>'transcribe_last_attempt')::timestamptz
               < now() - make_interval(secs =>
                   $3::double precision
                   * power(2, COALESCE((r.metadata->>'transcribe_attempts')::int, 0)))
          )
        -- A chunk the wake phrase cut goes first: the owner is waiting on it.
        -- Then what was just recorded, so a phone that was offline for hours
        -- does not put the last few minutes behind everything it missed.
        ORDER BY COALESCE((r.metadata->>'wake')::boolean, false) DESC,
                 (r.created_at > now() - interval '15 minutes') DESC, r.created_at ASC
        LIMIT $1
        "#,
    )
    .bind(batch_size)
    .bind(MAX_TRANSCRIBE_ATTEMPTS)
    .bind(RETRY_BACKOFF_BASE_SECS)
    .fetch_all(db)
    .await
    .context("failed to query pending recordings")?;

    if rows.is_empty() {
        return Ok((0, 0, 0));
    }

    let mut transcribed = 0usize;
    let mut skipped = 0usize;
    let mut failed = 0usize;

    // Decode each queried row into a PendingRecording. A column-decode failure
    // (a schema/type drift, like the stale `started_at: String` decoder after
    // the SQLite→Postgres migration) used to panic via `Row::get` and take down
    // the whole batch before a single record was processed — surfacing only as
    // an opaque subprocess crash. `try_get` degrades the one bad row instead:
    // log it, count it failed, and keep draining the rest.
    let mut pending: Vec<PendingRecording> = Vec::with_capacity(rows.len());
    for row in &rows {
        match decode_pending(row) {
            Ok(rec) => pending.push(rec),
            Err(e) => {
                tracing::warn!(error = %e, "skipping recording: failed to decode row");
                failed += 1;
            }
        }
    }

    // A run that finds a wake chunk does only the wake chunks. The run ending
    // is what starts the skills that read new transcripts (spoken-requests),
    // so the request is read as soon as its own transcript lands instead of
    // after nine other chunks. The rest wait for the next run.
    if pending.first().is_some_and(|p| p.wake) {
        pending.retain(|p| p.wake);
    }

    // The box's home timezone, for the per-call ground-truth time anchor. A
    // missing/unparseable profile falls back to UTC — the anchor is only a
    // consistency hint, never load-bearing. Same source as the nightly
    // maintenance-hour logic (app_user_profile.home_timezone).
    let tz: chrono_tz::Tz = sqlx::query_as::<_, (Option<String>,)>(
        "SELECT home_timezone FROM app_user_profile LIMIT 1",
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .and_then(|(s,)| s)
    .and_then(|s| s.parse().ok())
    .unwrap_or(chrono_tz::UTC);

    // Build the virtues-api client lazily — only if we have at least one
    // non-silent recording to process.
    let mut virtues_api: Option<BearerClient> = None;

    // On-box voice-activity gate, built lazily and reused across the batch. If
    // it can't load we proceed WITHOUT gating (fail-open) rather than abort the
    // drain — a missing gate just means we pay Gemini for no-speech chunks, not
    // that we drop audio.
    let mut vad: Option<crate::vad::Vad> = None;
    let mut vad_init_failed = false;

    for rec in &pending {
        // A wake chunk that arrived during this run is waiting behind it. Stop
        // here: the run ending starts the next one, which takes it first.
        if !rec.wake && wake_waiting(db).await {
            tracing::info!("a wake chunk arrived; ending this run so it goes next");
            break;
        }

        // Silent recordings: insert an empty transcript directly, no Gemini call
        if rec.is_silent {
            match insert_silent_transcript(db, rec).await {
                Ok(_) => skipped += 1,
                Err(e) => {
                    tracing::warn!(
                        stream_id = %rec.source_stream_id,
                        error = %e,
                        "failed to insert silent transcript"
                    );
                    record_attempt_failure(db, &rec.source_stream_id).await;
                    failed += 1;
                }
            }
            continue;
        }

        // Lazy-init the api_key client. The wallet funds this background
        // call, which never starts an auto top-up: on an empty wallet it is
        // refused and the recording waits for the next run.
        if virtues_api.is_none() {
            virtues_api = Some(
                BearerClient::from_env(db.clone())
                    .with_purpose(Purpose::System)
                    .with_feature("transcription"),
            );
        }
        let client = virtues_api.as_ref().unwrap();

        // Metadata-only rows can't normally reach here (is_silent short-circuits
        // above), but a non-silent row with no audio is unrecoverable — mark the
        // attempt and move on rather than aborting the drain.
        let Some(audio_url) = rec.audio_url.as_deref() else {
            tracing::warn!(
                stream_id = %rec.source_stream_id,
                "non-silent recording with no audio_url, skipping"
            );
            record_attempt_failure(db, &rec.source_stream_id).await;
            failed += 1;
            continue;
        };

        // Read the audio file from disk.
        let mut audio_bytes = match read_audio(audio_url) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(
                    stream_id = %rec.source_stream_id,
                    audio_url = %audio_url,
                    error = %e,
                    "audio file missing or unreadable, skipping"
                );
                record_attempt_failure(db, &rec.source_stream_id).await;
                failed += 1;
                continue;
            }
        };
        // A file the phone uploaded before closing it has no index, so neither
        // the speech check nor the model can read it. Rebuild it first.
        if crate::repair::lacks_moov(&audio_bytes) {
            match crate::repair::repair(&audio_bytes) {
                crate::repair::Repair::Repaired { bytes, frames, dropped_tail_bytes } => {
                    tracing::info!(
                        stream_id = %rec.source_stream_id,
                        frames,
                        dropped_tail_bytes,
                        "rebuilt an audio file that was uploaded unfinished"
                    );
                    // If the write fails the stored file stays unfinished and
                    // this run still transcribes the repaired bytes.
                    if let Err(e) = store_repaired(db, audio_url, &bytes).await {
                        tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                            "could not finish storing the rebuilt audio file");
                    }
                    audio_bytes = bytes;
                }
                crate::repair::Repair::NoAudio => {
                    tracing::info!(
                        stream_id = %rec.source_stream_id,
                        bytes = audio_bytes.len(),
                        "unfinished audio file holds no frames; recording as silent"
                    );
                    match insert_silent_transcript(db, rec).await {
                        Ok(_) => skipped += 1,
                        Err(e) => {
                            tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                                "failed to insert silent transcript for an empty unfinished file");
                            record_attempt_failure(db, &rec.source_stream_id).await;
                            failed += 1;
                        }
                    }
                    continue;
                }
                // No reader can open the file as it is, so the model is not
                // asked. The attempt counts, and the file is left alone. The
                // mark keeps `recheck_gave_up` from clearing the attempts once
                // they reach the cap, which would start them over.
                crate::repair::Repair::Unreadable(why) => {
                    tracing::warn!(
                        stream_id = %rec.source_stream_id,
                        reason = %why,
                        "unfinished audio file could not be rebuilt"
                    );
                    record_attempt_failure(db, &rec.source_stream_id).await;
                    let marked = sqlx::query(
                        r#"UPDATE data_audio_recording
                              SET metadata = COALESCE(metadata, '{}'::jsonb)
                                             || '{"moov_checked": true}'::jsonb
                            WHERE source_stream_id = $1"#,
                    )
                    .bind(&rec.source_stream_id)
                    .execute(db)
                    .await;
                    if let Err(e) = marked {
                        tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                            "failed to mark an unreadable recording as checked");
                    }
                    failed += 1;
                    continue;
                }
            }
        }

        // Empty/glitch recordings (a few-byte AAC container with no samples)
        // make Gemini return an empty body → "EOF while parsing ... raw:" →
        // counted `failed` and retried every cron tick FOREVER, burning a paid
        // Gemini call each time. Real speech audio is hundreds of KB; anything
        // sub-kilobyte has no content. Record it as a silent transcript so it's
        // marked done and never re-sent.
        if audio_bytes.len() < MIN_AUDIO_BYTES {
            tracing::info!(
                stream_id = %rec.source_stream_id,
                bytes = audio_bytes.len(),
                "audio below minimum size; recording as silent (no Gemini call)"
            );
            match insert_silent_transcript(db, rec).await {
                Ok(_) => skipped += 1,
                Err(e) => {
                    tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                        "failed to insert silent transcript for tiny audio");
                    record_attempt_failure(db, &rec.source_stream_id).await;
                    failed += 1;
                }
            }
            continue;
        }

        // Voice-activity gate: ~65% of all-day audio has no speech (silence,
        // traffic, music, room tone). Detect those on-box and record them
        // silent instead of paying Gemini to transcribe nothing. The audio is
        // still stored, so a skipped chunk stays re-runnable later. Fail-open:
        // if the VAD can't load, transcribe everything as before.
        if vad.is_none() && !vad_init_failed {
            match crate::vad::Vad::new() {
                Ok(v) => vad = Some(v),
                Err(e) => {
                    tracing::error!(error = %e, "VAD init failed; transcribing without speech-gate");
                    vad_init_failed = true;
                }
            }
        }
        // Measure speech seconds once. It gates the Gemini call (below the
        // minimum → silent, no call) and feeds the post-transcription
        // hallucination guard. It is never shown to the model.
        // None = VAD unavailable/errored → fail-open (proceed, never suppress).
        let speech_secs: Option<f32> = vad.as_ref().and_then(|v| v.speech_seconds(&audio_bytes));
        if matches!(speech_secs, Some(s) if s < crate::vad::MIN_SPEECH_SECS) {
            tracing::info!(
                stream_id = %rec.source_stream_id,
                speech_secs = ?speech_secs,
                "no speech detected (VAD); recording silent, skipping Gemini"
            );
            match insert_silent_transcript(db, rec).await {
                Ok(_) => skipped += 1,
                Err(e) => {
                    tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                        "failed to insert silent transcript (VAD gate)");
                    record_attempt_failure(db, &rec.source_stream_id).await;
                    failed += 1;
                }
            }
            continue;
        }

        let audio_b64 =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &audio_bytes);

        // Deterministic ground-truth anchor: local time, fed as a fenced
        // consistency hint (never as content). Stops the model from stamping a
        // "morning routine" onto an evening chunk.
        let ground_truth = build_ground_truth(rec, &tz);

        match transcribe(client, &audio_b64, &rec.audio_format, &ground_truth, rec.wake).await {
            // Cost is captured at the BearerClient chokepoint (post_json records
            // the gateway usage.cost into app_ai_calls, tagged "transcription").
            Ok(t) => {
                // Hallucination guard: a transcript longer than the recording
                // could physically carry is fluent narration of near-silence —
                // the exact failure that wrote a fake morning routine over a
                // quiet room. Suppress to a silent row rather than trust it.
                //
                // Anchored to the recording's duration, never to the VAD's
                // speech-seconds — see MAX_CHARS_PER_AUDIO_SEC for why that
                // distinction cost 16 days of conversation. The near-silence
                // case this guard exists for is already handled upstream: the
                // VAD gate refuses to call Gemini at all below MIN_SPEECH_SECS,
                // and it separates cleanly there (17/17 speech vs 0/21 silence
                // on the same corpus). What's left for this guard is the
                // runaway transcript, which duration alone catches.
                let text_len = t.text.trim().chars().count() as f32;
                let audio_secs: Option<f32> = rec
                    .duration_seconds
                    .map(|d| d as f32)
                    .or_else(|| {
                        rec.ended_at
                            .map(|e| (e - rec.started_at).num_milliseconds() as f32 / 1000.0)
                    })
                    .filter(|d| *d > 0.0);
                let over_budget = matches!(
                    audio_secs,
                    Some(d) if text_len > d * MAX_CHARS_PER_AUDIO_SEC + HALLUCINATION_SLACK_CHARS
                );
                // Degeneracy guard: a transcript that repeats itself is a model
                // stuck in a loop, not speech.
                //
                // The budget check above only fires when the VAD returned a
                // measurement — `speech_secs: None` fails open, and that is how
                // loops still landed after the budget guard shipped. This one
                // needs no VAD at all: it reads the text itself.
                //
                // The shape it takes: one short phrase repeated a few hundred
                // times, or a sung syllable run to the token cap — tens of
                // thousands of characters for a 300-second clip. Speech does
                // not do this.
                let degenerate = is_degenerate(&t.text);
                if degenerate {
                    tracing::warn!(
                        stream_id = %rec.source_stream_id,
                        text_len = t.text.trim().chars().count(),
                        "suppressing degenerate transcript: repeats itself past any plausible speech"
                    );
                    match insert_silent_transcript(db, rec).await {
                        Ok(_) => skipped += 1,
                        Err(e) => {
                            tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                                "failed to insert silent transcript (degeneracy guard)");
                            record_attempt_failure(db, &rec.source_stream_id).await;
                            failed += 1;
                        }
                    }
                    continue;
                }

                if over_budget {
                    tracing::warn!(
                        stream_id = %rec.source_stream_id,
                        audio_secs = ?audio_secs,
                        speech_secs = ?speech_secs,
                        text_len = text_len as usize,
                        title = %t.title.as_deref().unwrap_or("(none)"),
                        "suppressing likely hallucination: transcript exceeds what the recording could carry"
                    );
                    match insert_silent_transcript(db, rec).await {
                        Ok(_) => skipped += 1,
                        Err(e) => {
                            tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                                "failed to insert silent transcript (hallucination guard)");
                            record_attempt_failure(db, &rec.source_stream_id).await;
                            failed += 1;
                        }
                    }
                    continue;
                }
                match insert_transcription(db, rec, &t).await {
                    Ok(_) => transcribed += 1,
                    Err(e) => {
                        tracing::warn!(
                            stream_id = %rec.source_stream_id,
                            error = %e,
                            "failed to insert transcription"
                        );
                        record_attempt_failure(db, &rec.source_stream_id).await;
                        failed += 1;
                    }
                }
            }
            Err(TranscribeError::RateLimited) => {
                let remaining = pending.len() - transcribed - skipped - failed;
                tracing::warn!(
                    "rate limited by virtues-api — stopping cron drain early; {} recordings remain",
                    remaining
                );
                return Ok((transcribed, skipped, failed));
            }
            Err(TranscribeError::Unavailable(why)) => {
                let remaining = pending.len() - transcribed - skipped - failed;
                tracing::warn!(
                    reason = %why,
                    "transcription is unavailable — stopping the drain; {} recordings wait, with no attempt counted",
                    remaining
                );
                return Ok((transcribed, skipped, failed));
            }
            Err(TranscribeError::EmptyResponse) => {
                // Silent/no-speech audio: record an empty transcript so it's
                // marked DONE and never re-sent. Without this the same recording
                // is re-billed to Gemini every cron tick forever.
                match insert_silent_transcript(db, rec).await {
                    Ok(_) => skipped += 1,
                    Err(e) => {
                        tracing::warn!(stream_id = %rec.source_stream_id, error = %e,
                            "failed to insert silent transcript for empty response");
                        record_attempt_failure(db, &rec.source_stream_id).await;
                        failed += 1;
                    }
                }
            }
            Err(TranscribeError::Other(e)) => {
                tracing::warn!(
                    stream_id = %rec.source_stream_id,
                    error = %e,
                    "transcription failed; will retry (capped + backed off)"
                );
                record_attempt_failure(db, &rec.source_stream_id).await;
                failed += 1;
            }
        }
    }

    Ok((transcribed, skipped, failed))
}

/// Record a failed transcription attempt on the recording so the give-up cap +
/// backoff in `drain`'s SELECT can see it. Best-effort: a write failure is
/// logged, not propagated — bookkeeping must never abort the drain. Counters
/// live in the existing metadata JSONB, so no schema migration is needed.
async fn record_attempt_failure(db: &PgPool, stream_id: &str) {
    let res = sqlx::query(
        r#"UPDATE data_audio_recording
           SET metadata = jsonb_set(
                 jsonb_set(COALESCE(metadata, '{}'::jsonb),
                   '{transcribe_attempts}',
                   to_jsonb(COALESCE((metadata->>'transcribe_attempts')::int, 0) + 1)),
                 '{transcribe_last_attempt}', to_jsonb(now()))
           WHERE source_stream_id = $1"#,
    )
    .bind(stream_id)
    .execute(db)
    .await;
    if let Err(e) = res {
        tracing::warn!(stream_id, error = %e, "failed to record transcription attempt counter");
    }
}

async fn insert_silent_transcript(db: &PgPool, rec: &PendingRecording) -> Result<()> {
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        r#"INSERT INTO data_communication_transcription (
            id, audio_url, text, title, summary, language,
            duration_seconds, started_at, ended_at,
            speaker_count, confidence, tags, entities,
            source_stream_id, source_table, source_provider, metadata
        ) VALUES (
            $1, $2, $3, $4, $5, $6,
            $7, $8, $9,
            $10, $11, $12, $13,
            $14, $15, $16, $17
        ) ON CONFLICT (source_stream_id) DO NOTHING"#,
    )
    .bind(&id)
    .bind(&rec.audio_url)
    .bind("") // empty text — silent
    .bind("Silence")
    .bind("No speech detected")
    .bind("en")
    .bind(rec.duration_seconds)
    .bind(rec.started_at)
    .bind(rec.ended_at)
    .bind(0i32)
    .bind(0.0f64)
    .bind(serde_json::json!([]))
    .bind(serde_json::json!({}))
    .bind(&rec.source_stream_id)
    .bind("stream_ios_microphone")
    .bind("ios")
    .bind(serde_json::json!({}))
    .execute(db)
    .await
    .context("insert silent transcript")?;
    Ok(())
}

async fn insert_transcription(
    db: &PgPool,
    rec: &PendingRecording,
    t: &TranscriptionResponse,
) -> Result<()> {
    let id = Uuid::new_v4().to_string();
    let tags_json = t
        .tags
        .as_ref()
        .map(|tags| serde_json::json!(tags))
        .unwrap_or_else(|| serde_json::json!([]));
    let entities_json = t.entities.clone().unwrap_or_else(|| serde_json::json!({}));
    // Persist the audio scene (sounds/music/setting) in metadata so the
    // non-speech "essence" is queryable alongside the transcript.
    let mut metadata_json = serde_json::json!({
        "scene": t.scene.clone().unwrap_or(serde_json::Value::Null)
    });
    // The owner said the wake phrase in this recording: skills that read
    // transcripts for requests treat it as very likely holding one.
    if rec.wake {
        metadata_json["wake"] = serde_json::Value::Bool(true);
    }
    // A live voice session ran during this recording. What was asked in it
    // was answered there, so skills that read transcripts for requests skip
    // the row (`skills/spoken-requests`).
    if rec.voice {
        metadata_json["voice"] = serde_json::Value::Bool(true);
    }

    sqlx::query(
        r#"INSERT INTO data_communication_transcription (
            id, audio_url, text, title, summary, language,
            duration_seconds, started_at, ended_at,
            speaker_count, confidence, tags, entities,
            source_stream_id, source_table, source_provider, metadata
        ) VALUES (
            $1, $2, $3, $4, $5, $6,
            $7, $8, $9,
            $10, $11, $12, $13,
            $14, $15, $16, $17
        ) ON CONFLICT (source_stream_id) DO NOTHING"#,
    )
    .bind(&id)
    .bind(&rec.audio_url)
    .bind(&t.text)
    .bind(&t.title)
    .bind(&t.summary)
    .bind(&t.language)
    .bind(rec.duration_seconds)
    .bind(rec.started_at)
    .bind(rec.ended_at)
    .bind(t.speaker_count)
    .bind(t.confidence)
    .bind(&tags_json)
    .bind(&entities_json)
    .bind(&rec.source_stream_id)
    .bind("stream_ios_microphone")
    .bind("ios")
    .bind(&metadata_json)
    .execute(db)
    .await
    .context("insert transcription")?;
    Ok(())
}

/// Build the fenced GROUND TRUTH block prepended to the transcription request.
/// Local time only, framed as a consistency hint the model must never treat as
/// content. It catches a "morning routine" hallucinated onto an evening chunk.
///
/// The VAD's speech seconds stay out of the prompt. MarbleNet detects that
/// speech is present but undercounts how much, by 1.5-14x, so a real
/// conversation can measure under 2 s. A "mostly quiet" hint on such a clip made
/// Gemini return an empty transcript in 3 of 3 runs where the same clip without
/// it gave about 450 words.
fn build_ground_truth(rec: &PendingRecording, tz: &chrono_tz::Tz) -> String {
    let local = rec.started_at.with_timezone(tz);
    let hour: u32 = local.format("%H").to_string().parse().unwrap_or(12);
    let part = match hour {
        5..=11 => "morning",
        12..=16 => "afternoon",
        17..=20 => "evening",
        _ => "night",
    };
    let time_line = format!("- Local time: {} ({part})", local.format("%a %H:%M"));

    format!(
        "GROUND TRUTH — for consistency and disambiguation ONLY. Never transcribe, \
describe, or infer content from these; if the audio contradicts them, transcribe the \
audio and lower confidence.\n{time_line}\nDo not narrate any scene or \
routine these imply — they exist only to catch contradictions and disambiguate words \
you actually hear."
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// Transcription call (bearer-authed, System purpose → OS reserve)
// ─────────────────────────────────────────────────────────────────────────────

async fn transcribe(
    client: &BearerClient,
    audio_b64: &str,
    audio_format: &str,
    ground_truth: &str,
    wake: bool,
) -> std::result::Result<TranscriptionResponse, TranscribeError> {
    // Google's flex tier bills about half the standard rate (measured $0.0025
    // vs $0.0053 for a 5-minute chunk) for slower, lower-priority serving.
    // Nothing waits on an ordinary transcript, so it takes flex. A wake chunk
    // takes the standard tier: the owner is waiting on it.
    let google = if wake {
        serde_json::json!({})
    } else {
        serde_json::json!({ "serviceTier": "flex" })
    };
    let mime_type = audio_mime_type(audio_format);
    let request_body = serde_json::json!({
        "model": default_model_for_slot(ModelSlot::Omni),
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            {
                "role": "user",
                "content": [
                    {
                        "type": "image_url",
                        "image_url": { "url": format!("data:{mime_type};base64,{audio_b64}") }
                    },
                    {
                        "type": "text",
                        "text": format!("{ground_truth}\n\nTranscribe this audio recording and extract structured data.")
                    }
                ]
            }
        ],
        // 30s of speech produces ~100-300 words = ~150-500 tokens of text.
        // Plus JSON wrapper (title/summary/entities/tags) ~500 more.
        // 8192 is generous for real audio. If Gemini exceeds this, it's
        // almost certainly hallucinating/looping on quiet audio — handled
        // by the salvage path below rather than by raising the cap.
        "max_tokens": 8192,
        "temperature": 0.0,
        // Trim Gemini's thinking budget: scene-understanding transcription needs
        // almost no chain-of-thought, and "low" cut reasoning tokens ~332→18 in
        // live probes — a direct per-call cost saving with no quality loss here.
        "reasoning_effort": "low",
        // virtues-api merges its ZDR flag into this object rather than
        // replacing it.
        "providerOptions": { "google": google }
        // NOTE: no `response_format` — the Vercel gateway rejects it for Gemini
        // (HTTP 400 "Invalid input" on param response_format). The system prompt
        // enforces raw-JSON output, and the parse path below strips ```json
        // fences and salvages partials, so JSON mode isn't needed.
    });

    let response = client
        .post_json("/v1/ai/chat/completions", &request_body)
        .await
        .map_err(|e| TranscribeError::Unavailable(format!("virtues-api request failed: {e}")))?;

    if response.status == 429 {
        return Err(TranscribeError::RateLimited);
    }
    if unavailable(response.status) {
        return Err(TranscribeError::Unavailable(format!(
            "virtues-api returned {}: {}",
            response.status, response.body
        )));
    }
    if !response.is_success() {
        return Err(TranscribeError::Other(anyhow!(
            "virtues-api returned {}: {}",
            response.status,
            response.body
        )));
    }

    let content_str = response
        .body
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .ok_or_else(|| TranscribeError::Other(anyhow!("missing choices[0].message.content")))?;

    // Gemini returns an empty body for silent/no-speech audio. Parsing "" panics
    // the strict parse with "EOF at column 0" → counted failed → retried every
    // cron tick forever, re-billing the audio input each time. Treat empty as a
    // deterministic "silent" signal so the caller can mark it done.
    if content_str.trim().is_empty() {
        return Err(TranscribeError::EmptyResponse);
    }

    // Strip markdown code fencing if Gemini wraps in ```json ... ```
    let json_str = content_str.trim();
    let json_str = if json_str.starts_with("```") {
        let stripped = json_str
            .strip_prefix("```json")
            .or_else(|| json_str.strip_prefix("```"))
            .unwrap_or(json_str);
        stripped.strip_suffix("```").unwrap_or(stripped).trim()
    } else {
        json_str
    };

    // Try the strict parse first. If it fails (Gemini hit max_tokens and
    // truncated mid-string, or hallucinated past the cap), try to salvage
    // the partial response so we don't loop forever on poison records.
    match serde_json::from_str::<TranscriptionResponse>(json_str) {
        Ok(t) => Ok(t),
        Err(parse_err) => {
            if let Some(salvaged) = salvage_truncated_response(json_str) {
                tracing::warn!(
                    original_error = %parse_err,
                    title = %salvaged.title.as_deref().unwrap_or("(none)"),
                    text_len = salvaged.text.len(),
                    "salvaged truncated Gemini response"
                );
                Ok(salvaged)
            } else {
                Err(TranscribeError::Other(anyhow!(
                    "failed to parse Gemini JSON: {parse_err}. raw: {}",
                    &json_str[..json_str.len().min(200)]
                )))
            }
        }
    }
}

/// Recover what we can from a truncated Gemini JSON response.
///
/// Gemini occasionally exceeds `max_tokens` mid-string (especially on quiet
/// audio where it hallucinates) and the JSON parser EOFs trying to find the
/// closing quote. Rather than retry forever, we extract the title/summary/text
/// fields by string scanning and return a partial transcript with reduced
/// confidence so the row lands and the cron drainer moves on.
fn salvage_truncated_response(raw: &str) -> Option<TranscriptionResponse> {
    let title = extract_string_field(raw, "title");
    let summary = extract_string_field(raw, "summary");
    let text = extract_string_field(raw, "text").unwrap_or_default();
    let language = extract_string_field(raw, "language");

    // If we couldn't even find a title or any text, give up — this isn't a
    // truncated response, it's malformed from the start.
    if title.is_none() && text.is_empty() {
        return None;
    }

    Some(TranscriptionResponse {
        title,
        summary,
        text,
        language,
        confidence: Some(0.3), // partial — confidence reduced
        speaker_count: None,
        tags: None,
        entities: None,
        scene: None,
    })
}

/// Extract the value of a `"field": "..."` pair from a JSON-ish string.
///
/// Tolerant: handles unescaped truncation, finds the field by name, walks
/// forward until the next unescaped closing quote (or end of string if
/// truncated). Returns None if the field isn't found.
fn extract_string_field(raw: &str, field: &str) -> Option<String> {
    let needle = format!("\"{field}\"");
    let field_start = raw.find(&needle)?;
    // Skip past `"field"` then find the colon and the opening quote of the value
    let after_field = &raw[field_start + needle.len()..];
    let colon = after_field.find(':')?;
    let after_colon = &after_field[colon + 1..];
    let open_quote = after_colon.find('"')?;
    let value_start = open_quote + 1;
    let value_region = &after_colon[value_start..];

    // Walk byte-by-byte to find the closing quote, respecting backslash escapes.
    let bytes = value_region.as_bytes();
    let mut i = 0;
    let mut out = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            // JSON escape sequence — copy the next char literally
            match bytes[i + 1] {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                other => {
                    out.push('\\');
                    out.push(other as char);
                }
            }
            i += 2;
        } else if b == b'"' {
            // Unescaped closing quote — done
            return Some(out);
        } else {
            // Copy the byte (handle multi-byte UTF-8 sequences naively)
            // Safe because we never break in the middle of a JSON escape.
            out.push(b as char);
            i += 1;
        }
    }
    // String never closed (truncated). Return what we got.
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn audio_mime_type(format: &str) -> &'static str {
    match format {
        "m4a" | "mp4" | "aac" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        _ => "audio/mp4",
    }
}

/// Below this, a long transcript is a loop rather than speech.
///
/// Set DELIBERATELY LOW. The two errors are not symmetric: letting a loop
/// through now costs a little index space (chunk-level dedupe collapses it
/// downstream), while suppressing real speech destroys a record of something
/// that was actually said — and it is invisible, because a suppressed
/// transcript is indistinguishable from a quiet room.
///
/// Real loops sit around 0.002–0.03 ("da" repeated 500 times is 1/500). Real
/// speech, even circular speech, stays far above 0.10. 0.08 leaves a wide
/// margin on the side that matters.
const MIN_DISTINCT_WORD_RATIO: f32 = 0.08;

/// Only applied past this length. Short utterances are legitimately repetitive
/// — "no, no, no" is a thing people say, and "[inaudible]" repeated is a
/// correct output for muffled audio.
const DEGENERACY_MIN_WORDS: usize = 120;

/// Does this transcript repeat itself past any plausible speech?
///
/// Deliberately a ratio rather than a length cap: a genuinely long conversation
/// is exactly what this table exists to hold, and a 6,000-second recording
/// should never be suppressed for being long. What is suspicious is a large
/// amount of text carrying almost no distinct words.
fn is_degenerate(text: &str) -> bool {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();

    if words.len() < DEGENERACY_MIN_WORDS {
        return false;
    }
    let distinct: std::collections::HashSet<&String> = words.iter().collect();
    (distinct.len() as f32 / words.len() as f32) < MIN_DISTINCT_WORD_RATIO
}

#[cfg(test)]
mod degeneracy_tests {
    use super::*;

    /// An outage, an empty wallet or a lapsed subscription is not the
    /// recording's fault, so it costs the recording none of its attempts. An
    /// answer the recording itself may have caused still counts.
    #[test]
    fn a_call_that_could_not_be_served_is_not_held_against_the_recording() {
        for status in [401, 402, 403, 502, 503, 504] {
            assert!(unavailable(status), "{status}");
        }
        for status in [200, 400, 413, 422, 500] {
            assert!(!unavailable(status), "{status}");
        }
    }

    /// The skill's gate decides whether a run starts, and `drain` decides
    /// what a run reads. Both stop at the same number of failed attempts, or
    /// a recording `drain` has given up on would start a run on every ingest.
    #[test]
    fn the_gate_gives_up_where_the_drain_does() {
        let skill = include_str!("../SKILL.md");
        assert!(skill.contains(&format!("'transcribe_attempts')::int, 0) < {MAX_TRANSCRIBE_ATTEMPTS}")), "{skill}");
        // A run also starts for the gave-up recordings `recheck_gave_up` has
        // not looked at, and for no others.
        assert!(skill.contains("OR r.metadata->>'moov_checked' IS NULL"), "{skill}");
    }

    #[test]
    fn a_looping_transcript_is_caught() {
        assert!(is_degenerate(&"da ".repeat(500)));
        assert!(is_degenerate(&"The kettle is on. ".repeat(300)));
        assert!(is_degenerate(&"one more lap, ".repeat(260)));
    }

    /// The guard must never eat a real conversation. This is the failure that
    /// would be invisible: a suppressed transcript looks exactly like silence.
    #[test]
    fn ordinary_conversation_survives() {
        let talk = "So I was thinking about the trip next month and whether we \
                    should drive or take the train, because the tickets are cheaper \
                    midweek but the car means we can stop at your mother's on the \
                    way back, which she would like, and it saves us a night in a \
                    hotel either way. ";
        let long = talk.repeat(6); // ~350 words of varied speech
        assert!(!is_degenerate(&long));
    }

    /// Short repetitive utterances are real. "[inaudible]" is a correct output.
    #[test]
    fn short_repetition_is_left_alone() {
        assert!(!is_degenerate("no, no, no"));
        assert!(!is_degenerate(&"[inaudible] ".repeat(10)));
    }
}
