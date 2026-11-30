//! `virtues audio-check`: how often each proposed audio boundary would cut.
//!
//! Audio sessions are cut today at changepoints in loudness and speaker count
//! (`sessionize::audio`). The plan proposes four more boundaries: a change of
//! place, the start and end of a calendar meeting, a call starting or
//! stopping, and a long silence. They stay off until this has been run on a
//! real server, because every day the day pipeline reads is cut by them. See
//! `agents/plan/sessions-plan.md`, slice 5.
//!
//! For each boundary it prints, over the days it reads: how many cuts it
//! proposes, how many of those today's cut already makes (within one chunk),
//! and how many would be new. Counts only; no words, places or times.

use std::collections::BTreeSet;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use sqlx::{PgPool, Row};

use crate::error::Result;
use crate::sessionize::audio::{day_chunks, penalty, sessionize, Chunk};

/// A silence at least this long proposes a cut on each side of it.
const LONG_SILENCE: Duration = Duration::minutes(30);

/// What one proposed boundary did across the days read.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Tally {
    pub proposed: usize,
    pub already_cut: usize,
    pub new: usize,
}

/// Count a day's proposed cuts against today's. `proposed` and `existing` are
/// chunk indices: a cut at `b` starts a session at chunk `b`.
pub fn tally(proposed: &BTreeSet<usize>, existing: &BTreeSet<usize>) -> Tally {
    let mut t = Tally::default();
    for &b in proposed {
        t.proposed += 1;
        let near = existing.contains(&b)
            || b.checked_sub(1).is_some_and(|p| existing.contains(&p))
            || existing.contains(&(b + 1));
        if near {
            t.already_cut += 1;
        } else {
            t.new += 1;
        }
    }
    t
}

/// The chunk index an instant falls before: the first chunk starting at or
/// after it. None at either end of the day, where no cut is possible.
fn cut_at(chunks: &[Chunk], at: DateTime<Utc>) -> Option<usize> {
    let b = chunks.partition_point(|c| c.start < at);
    (b > 0 && b < chunks.len()).then_some(b)
}

/// Cuts where the place holding a chunk's start changes. `visits` are spans.
pub fn place_cuts(chunks: &[Chunk], visits: &[(DateTime<Utc>, DateTime<Utc>)]) -> BTreeSet<usize> {
    let at = |c: &Chunk| visits.iter().position(|(s, e)| *s <= c.start && c.start <= *e);
    (1..chunks.len()).filter(|&b| at(&chunks[b]) != at(&chunks[b - 1])).collect()
}

/// Cuts at the start and the end of each meeting.
pub fn edge_cuts(chunks: &[Chunk], spans: &[(DateTime<Utc>, DateTime<Utc>)]) -> BTreeSet<usize> {
    spans.iter().flat_map(|(s, e)| [cut_at(chunks, *s), cut_at(chunks, *e)]).flatten().collect()
}

/// Cuts on each side of a silence of [`LONG_SILENCE`] or more: a gap with no
/// recording, or a run of chunks the voice detector heard no speech in.
pub fn silence_cuts(chunks: &[Chunk]) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for b in 1..chunks.len() {
        if chunks[b].start - chunks[b - 1].end >= LONG_SILENCE {
            out.insert(b);
        }
    }
    let mut i = 0;
    while i < chunks.len() {
        if !chunks[i].is_silent {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < chunks.len() && chunks[j + 1].is_silent {
            j += 1;
        }
        if chunks[j].end - chunks[i].start >= LONG_SILENCE {
            if i > 0 {
                out.insert(i);
            }
            if j + 1 < chunks.len() {
                out.insert(j + 1);
            }
        }
        i = j + 1;
    }
    out
}

/// Read the last `days` days (every day with audio when `None`) and print a
/// line per proposed boundary.
pub async fn check(pool: &PgPool, days: Option<i32>) -> Result<()> {
    let dates: Vec<NaiveDate> = sqlx::query_scalar(
        "SELECT DISTINCT (started_at AT TIME ZONE 'UTC')::date FROM data_communication_transcription \
         WHERE source_table <> 'meeting' AND ($1::int IS NULL OR started_at >= now() - make_interval(days => $1)) \
         ORDER BY 1",
    )
    .bind(days)
    .fetch_all(pool)
    .await?;

    let (mut day_count, mut chunk_count, mut session_count) = (0usize, 0usize, 0usize);
    let (mut place, mut meetings, mut silence) = (Tally::default(), Tally::default(), Tally::default());
    let add = |sum: &mut Tally, t: Tally| {
        sum.proposed += t.proposed;
        sum.already_cut += t.already_cut;
        sum.new += t.new;
    };
    for date in dates {
        let tz = crate::timezone::day_timezone(pool, date).await?;
        let (start, end) = crate::api::day_summary::day_boundaries_utc(date, Some(&tz));
        let chunks = day_chunks(pool, &start, &end).await?;
        if chunks.len() < 2 {
            continue;
        }
        let sessions = sessionize(&chunks, penalty());
        let existing: BTreeSet<usize> = sessions.iter().skip(1).map(|s| s.chunk_idx[0]).collect();

        let spans = |rows: Vec<sqlx::postgres::PgRow>| -> Result<Vec<(DateTime<Utc>, DateTime<Utc>)>> {
            rows.iter().map(|r| Ok((r.try_get("started_at")?, r.try_get("ended_at")?))).collect()
        };
        let visits = spans(
            sqlx::query(
                "SELECT started_at, ended_at FROM data_location_visit \
                 WHERE started_at < $2::timestamptz AND ended_at > $1::timestamptz \
                   AND deleted_at_source IS NULL AND NOT is_archived ORDER BY started_at",
            )
            .bind(&start)
            .bind(&end)
            .fetch_all(pool)
            .await?,
        )?;
        // A meeting is a timed event someone else was invited to, that you
        // did not decline.
        let meeting_spans = spans(
            sqlx::query(
                "SELECT started_at, ended_at FROM data_calendar_event \
                 WHERE started_at < $2::timestamptz AND ended_at > $1::timestamptz AND NOT is_all_day \
                   AND jsonb_array_length(COALESCE(attendee_identifiers, '[]'::jsonb)) > 0 \
                   AND COALESCE(response_status, '') <> 'declined' \
                   AND deleted_at_source IS NULL AND NOT is_archived",
            )
            .bind(&start)
            .bind(&end)
            .fetch_all(pool)
            .await?,
        )?;

        day_count += 1;
        chunk_count += chunks.len();
        session_count += sessions.len();
        add(&mut place, tally(&place_cuts(&chunks, &visits), &existing));
        add(&mut meetings, tally(&edge_cuts(&chunks, &meeting_spans), &existing));
        add(&mut silence, tally(&silence_cuts(&chunks), &existing));
    }

    println!("Audio boundaries on this server{}.", days.map(|d| format!(", last {d} days")).unwrap_or_default());
    let n = |count: usize, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    println!(
        "  {} with audio, {}, {} as cut today.",
        n(day_count, "day", "days"),
        n(chunk_count, "chunk", "chunks"),
        n(session_count, "session", "sessions"),
    );
    if day_count == 0 {
        println!("  Nothing to measure yet.");
        return Ok(());
    }
    let per_day = |n: usize| n as f64 / day_count as f64;
    for (name, t) in [("A change of place", place), ("A meeting's start or end", meetings), ("A silence of 30 minutes or more", silence)] {
        println!(
            "  {name}: {} proposed ({:.1} a day), {} already cut today, {} new ({:.1} a day).",
            t.proposed,
            per_day(t.proposed),
            t.already_cut,
            t.new,
            per_day(t.new),
        );
    }
    println!("  A call starting or stopping: no call recordings reach this server yet.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(min: i64, silent: bool) -> Chunk {
        let base = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        Chunk {
            start: base + Duration::minutes(min),
            end: base + Duration::minutes(min + 5),
            db: None,
            speaker_count: None,
            summary: None,
            is_silent: silent,
        }
    }

    fn set(v: &[usize]) -> BTreeSet<usize> {
        v.iter().copied().collect()
    }

    #[test]
    fn a_proposed_cut_next_to_todays_is_already_cut() {
        let t = tally(&set(&[3, 10, 20]), &set(&[4, 15]));
        assert_eq!(t, Tally { proposed: 3, already_cut: 1, new: 2 });
    }

    #[test]
    fn a_long_gap_and_a_long_silent_run_each_cut_on_both_sides() {
        // 0, 5, then a 40-minute gap; 50, then seven silent chunks (35 min); 90.
        let mut chunks = vec![chunk(0, false), chunk(5, false), chunk(50, false)];
        chunks.extend((0..7).map(|i| chunk(55 + i * 5, true)));
        chunks.push(chunk(90, false));
        assert_eq!(silence_cuts(&chunks), set(&[2, 3, 10]));
    }

    #[test]
    fn a_change_of_place_and_a_meeting_edge_cut_where_they_fall() {
        let chunks: Vec<Chunk> = (0..6).map(|i| chunk(i * 5, false)).collect();
        let at = |m: i64| chunks[0].start + Duration::minutes(m);
        assert_eq!(place_cuts(&chunks, &[(at(0), at(12)), (at(14), at(40))]), set(&[3]));
        assert_eq!(edge_cuts(&chunks, &[(at(7), at(17))]), set(&[2, 4]));
        assert_eq!(edge_cuts(&chunks, &[(at(-30), at(-10))]), set(&[]), "before the day's first chunk is no cut");
    }

    /// The check's queries run against the real schema, on invented rows.
    #[sqlx::test]
    async fn the_check_reads_a_day(pool: PgPool) {
        for sql in [
            "INSERT INTO data_communication_transcription
               (id, text, summary, started_at, ended_at, speaker_count, source_stream_id, source_table, source_provider)
             SELECT 't' || i, CASE WHEN i BETWEEN 10 AND 18 THEN '' ELSE 'an invented line' END, 'invented',
                    ts, ts + interval '5 minutes', CASE WHEN i < 6 THEN 2 ELSE 1 END, 's' || i, 'stream_ios_microphone', 'ios'
             FROM generate_series(0, 30) i, LATERAL (SELECT now() - interval '2 days' + i * interval '5 minutes' AS ts) x",
            "INSERT INTO data_location_visit (id, place_name, latitude, longitude, started_at, ended_at, source_stream_id, source_table, source_provider)
             VALUES ('v1', 'An invented cafe', 0, 0, now() - interval '2 days', now() - interval '2 days' + interval '40 minutes', 'v1', 'test', 'test')",
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, is_all_day, attendee_identifiers, source_stream_id, source_table, source_provider)
             VALUES ('e1', 'Invented sync', now() - interval '2 days' + interval '62 minutes', now() - interval '2 days' + interval '92 minutes',
                     false, '[\"nick@example.com\"]', 'e1', 'test', 'test')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        check(&pool, Some(7)).await.unwrap();
    }
}
