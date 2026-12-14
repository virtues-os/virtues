//! Recordings that arrived and have no text.
//!
//! The transcription skill (`skills/transcription-resolution`) leaves a
//! recording without a transcript in two ways, and neither fails its run, so
//! the failed-skill item never says so:
//!
//! - It gives up on a recording after [`GIVE_UP_ATTEMPTS`] failed tries, most
//!   often because the audio file cannot be decoded. The recording is never
//!   tried again.
//! - It stops a run early while the model cannot be reached or paid for, and
//!   counts no attempt. The recordings wait, and the wait has no end while
//!   the cause holds.
//!
//! Each is one item while it holds. A few skipped recordings are ordinary (an
//! app that was killed mid-chunk leaves one), so both have a floor.

use sqlx::PgPool;

use super::AttentionItem;
use crate::Result;

/// The skill's own cap (`MAX_TRANSCRIBE_ATTEMPTS` in its `transform.rs`, and
/// the gate in its SKILL.md). A recording at this count is not picked again.
const GIVE_UP_ATTEMPTS: i32 = 4;
/// Skipped recordings in a day before it is worth saying.
const SKIPPED_FLOOR: i64 = 3;
/// Waiting recordings before it is worth saying: an hour of audio.
const WAITING_FLOOR: i64 = 12;

/// `(skipped, waiting)` among the recordings that hold audio and arrived in
/// the last day. Waiting counts only those that arrived more than two hours
/// ago: the skill takes ten recordings every two minutes, so a day of audio
/// uploaded at once is done inside that. A phone back from several days
/// offline brings more than two hours of work, and the item shows until the
/// skill has caught up.
async fn counts(pool: &PgPool) -> Result<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT count(*) FILTER (WHERE COALESCE((r.metadata->>'transcribe_attempts')::int, 0) >= $1), \
                count(*) FILTER (WHERE COALESCE((r.metadata->>'transcribe_attempts')::int, 0) < $1 \
                                   AND r.created_at < now() - interval '2 hours') \
         FROM data_audio_recording r \
         LEFT JOIN data_communication_transcription t ON t.source_stream_id = r.source_stream_id \
         WHERE NOT r.is_silent AND r.created_at > now() - interval '24 hours' AND t.id IS NULL",
    )
    .bind(GIVE_UP_ATTEMPTS)
    .fetch_one(pool)
    .await?)
}

pub(super) async fn items(pool: &PgPool) -> Result<Vec<AttentionItem>> {
    let (skipped, waiting) = counts(pool).await?;
    Ok(items_for(skipped, waiting))
}

fn items_for(skipped: i64, waiting: i64) -> Vec<AttentionItem> {
    let mut out = Vec::new();
    if waiting >= WAITING_FLOOR {
        out.push(AttentionItem {
            key: "transcription:waiting".into(),
            kind: "stream",
            title: "Transcription is behind".into(),
            body: format!(
                "{waiting} recordings from the last day are still waiting for their text. Your server keeps trying."
            ),
            route: "/sources".into(),
        });
    }
    if skipped >= SKIPPED_FLOOR {
        out.push(AttentionItem {
            key: "transcription:skipped".into(),
            kind: "stream",
            title: "Some recordings weren't transcribed".into(),
            body: format!(
                "Your server tried {skipped} recordings from the last day four times and couldn't transcribe them. The audio is kept."
            ),
            route: "/sources".into(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_are_ordinary_and_more_is_an_item() {
        assert!(items_for(SKIPPED_FLOOR - 1, WAITING_FLOOR - 1).is_empty());

        let skipped = items_for(SKIPPED_FLOOR, 0);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].key, "transcription:skipped");
        assert!(skipped[0].body.starts_with("Your server tried 3 recordings from the last day"), "{}", skipped[0].body);

        let both = items_for(5, 40);
        assert_eq!(
            both.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            vec!["transcription:waiting", "transcription:skipped"]
        );
        assert!(both[0].body.starts_with("40 recordings"), "{}", both[0].body);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn counts_skipped_and_waiting_and_nothing_else(pool: PgPool) {
        // (id, minutes since it arrived, silent, attempts, has a transcript).
        // A recording never tried has no attempts key, as the phone's rows arrive.
        let rows: &[(&str, i32, bool, i32, bool)] = &[
            ("gave_up_1", 120, false, 4, false),
            ("gave_up_2", 5, false, 5, false),
            ("waiting_1", 150, false, 0, false),
            ("waiting_2", 600, false, 2, false),
            // Arrived inside the last two hours: the skill may not have reached it.
            ("fresh", 100, false, 0, false),
            // Done, quiet, or older than a day.
            ("done", 120, false, 1, true),
            ("quiet", 120, true, 0, false),
            ("old", 60 * 30, false, 4, false),
        ];
        for (id, minutes, silent, attempts, done) in rows {
            sqlx::query(
                "INSERT INTO data_audio_recording
                   (id, source_stream_id, started_at, is_silent, source_table, source_provider, metadata, created_at)
                 VALUES ($1, $1, now(), $2, 'microphone', 'ios',
                         CASE WHEN $3 = 0 THEN '{}'::jsonb ELSE jsonb_build_object('transcribe_attempts', $3::int) END,
                         now() - make_interval(mins => $4))",
            )
            .bind(id)
            .bind(silent)
            .bind(attempts)
            .bind(minutes)
            .execute(&pool)
            .await
            .unwrap();
            if *done {
                sqlx::query(
                    "INSERT INTO data_communication_transcription
                       (id, text, started_at, source_stream_id, source_table, source_provider)
                     VALUES ($1, 'Hello.', now(), $1, 'microphone', 'ios')",
                )
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
            }
        }
        assert_eq!(counts(&pool).await.unwrap(), (2, 2));
        // Below both floors, so no item.
        assert!(items(&pool).await.unwrap().is_empty());
    }
}
