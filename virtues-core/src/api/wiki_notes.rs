//! Notes — the margin of the record.
//!
//! A note is prose about a subject, written for later: a correction, an
//! observation, something the article does not yet say. Migration 0082 renamed
//! this from `wiki_marginalia` and gave the word "marginalia" to the document
//! reader, where a note beside a passage is the literal thing it describes.
//!
//! The covenant this table exists to hold:
//!
//! **Point, don't decide.** A machine note says what it saw and links to where
//! it saw it. *"Sarah may have moved to Denver — group conversation, Jul 12, tone
//! ambiguous; the article doesn't mention it"* is useful even when wrong,
//! because the citation makes it checkable in seconds. A bare claim with a
//! confidence score is worthless when wrong, because there is nothing to check.
//! `wiki_notes_machine_must_cite` puts that in the schema rather than in a
//! prompt.
//!
//! **The writer never touches the graph.** Notes are this writer's only
//! channel into the record. It may not write `wiki_refs`, not at any
//! confidence, not flagged. Promotion is a human accepting, or an editor pass
//! on an article whose `maintenance` allows one. The one model that writes
//! refs is the per-conversation read, and only `about` links, each with its
//! reason and removable from the subject's page (`sessionize::about`).
//!
//! **Notes never age out.** A note whose purpose is "for later" that deletes
//! itself before later arrives has defeated itself, silently. Three exits, all
//! events: accepted, dismissed, absorbed.

use sqlx::PgPool;

use crate::error::{Error, Result};

/// A note in the margin of some subject.
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct Note {
    pub id: i64,
    pub subject_type: String,
    pub subject_id: String,
    /// One of the 0033 kinds. `correction` disputes what the article says;
    /// `observation` is about the subject and the article lacks it. That
    /// distinction is what an *accept* branches on: edit the sentence, or
    /// append a paragraph.
    pub kind: String,
    pub body: String,
    pub author: String,
    pub source_refs: serde_json::Value,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub resolution: Option<String>,
    /// The passage the note sits beside, when it was written on one:
    /// `{"quote": "<the sentence>", "sentence": <its index in the paragraph>}`.
    /// A day page draws the note in its margin, bracketing that passage.
    pub anchor: Option<serde_json::Value>,
}

/// The columns every note read returns, in `Note`'s order.
const NOTE_COLUMNS: &str =
    "id, subject_type, subject_id, kind, body, author, source_refs, created_at, resolution, anchor";

/// The longest passage an anchor may quote. A sentence, not a page.
const MAX_ANCHOR_QUOTE: usize = 2000;

/// Notes on a subject. Open ones by default — a resolved note is history, and
/// the rail is a working surface.
pub async fn list_notes(
    pool: &PgPool,
    subject_type: &str,
    subject_id: &str,
    include_resolved: bool,
) -> Result<Vec<Note>> {
    // Runtime-checked: `anchor` (0046) postdates what a dev box's database
    // may have applied, and a compile-time query would break every local
    // build until it had.
    sqlx::query_as::<_, Note>(&format!(
        "SELECT {NOTE_COLUMNS} FROM wiki_notes
         WHERE subject_type = $1 AND subject_id = $2
           AND ($3 OR resolved_at IS NULL)
         ORDER BY created_at DESC"
    ))
    .bind(subject_type)
    .bind(subject_id)
    .bind(include_resolved)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to list notes: {}", e)))
}

/// How many open notes a subject has — the badge, and the Overview count.
pub async fn count_open(pool: &PgPool, subject_type: &str, subject_id: &str) -> Result<i64> {
    sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "n!" FROM wiki_notes
        WHERE subject_type = $1 AND subject_id = $2 AND resolved_at IS NULL
        "#,
        subject_type,
        subject_id
    )
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to count notes: {}", e)))
}

/// Leave a note yourself, optionally beside a passage (`anchor`).
///
/// Human notes need no citation — you were there. The CHECK enforces that only
/// for `author = 'ai'`, which is the asymmetry the covenant is built on.
pub async fn create_note(
    pool: &PgPool,
    subject_type: &str,
    subject_id: &str,
    kind: &str,
    body: &str,
    anchor: Option<&serde_json::Value>,
) -> Result<Note> {
    let body = body.trim();
    if body.is_empty() {
        return Err(Error::InvalidInput("A note needs a body".into()));
    }
    if let Some(a) = anchor {
        let quote = a.get("quote").and_then(|q| q.as_str());
        let sentence_ok = a.get("sentence").is_none_or(|n| n.is_null() || n.as_u64().is_some());
        match quote {
            Some(q) if !q.trim().is_empty() && q.len() <= MAX_ANCHOR_QUOTE && sentence_ok => {}
            _ => {
                return Err(Error::InvalidInput(
                    "A note's anchor needs the passage's words (`quote`) and, at most, its sentence number".into(),
                ))
            }
        }
    }

    sqlx::query_as::<_, Note>(&format!(
        "INSERT INTO wiki_notes (subject_type, subject_id, kind, body, author, anchor)
         VALUES ($1, $2, $3, $4, 'human', $5)
         RETURNING {NOTE_COLUMNS}"
    ))
    .bind(subject_type)
    .bind(subject_id)
    .bind(kind)
    .bind(body)
    .bind(anchor)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to create note: {}", e)))
}

/// Keep a note the owner asked for out loud. It is theirs, in their words,
/// so it is written as a human note; `source` is the record it was said in,
/// when there is one, so the note can show where it came from.
pub async fn create_note_from(
    pool: &PgPool,
    subject_type: &str,
    subject_id: &str,
    body: &str,
    source: Option<&str>,
) -> Result<Note> {
    let body = body.trim();
    if body.is_empty() {
        return Err(Error::InvalidInput("A note needs a body".into()));
    }
    let sources: Vec<&str> = source.into_iter().collect();
    sqlx::query_as::<_, Note>(&format!(
        "INSERT INTO wiki_notes (subject_type, subject_id, kind, body, author, source_refs)
         VALUES ($1, $2, 'memo', $3, 'human', $4)
         RETURNING {NOTE_COLUMNS}"
    ))
    .bind(subject_type)
    .bind(subject_id)
    .bind(body)
    .bind(serde_json::json!(sources))
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to create note: {}", e)))
}

/// Close a note.
///
/// `accepted` and `dismissed` are human acts. `absorbed` is the machine
/// reporting that a rewrite used this note — reported, never inferred, because
/// an editor knows which notes it was given but not whether its output reflects
/// any one of them.
///
/// Accepting a note asks for its subject's article again: the editor's next
/// pass takes it instead of waiting out the article's rest. An earlier request
/// keeps its place in the queue. A new ref asks for nothing; it only moves the
/// article's evidence fingerprint, or a frequent contact's article would be
/// rewritten every hour (agents/plan/resolution-pipeline-plan.md, step 5).
pub async fn resolve_note(pool: &PgPool, id: i64, resolution: &str) -> Result<()> {
    let by = match resolution {
        "accepted" | "dismissed" => "human",
        "absorbed" => "ai",
        other => {
            return Err(Error::InvalidInput(format!(
                "Unknown resolution: {other}"
            )))
        }
    };

    let n = sqlx::query!(
        r#"
        UPDATE wiki_notes
        SET resolution = $2, resolved_by = $3, resolved_at = now()
        WHERE id = $1 AND resolved_at IS NULL
        "#,
        id,
        resolution,
        by
    )
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("Failed to resolve note: {}", e)))?
    .rows_affected();

    if n == 0 {
        return Err(Error::NotFound(format!("No open note {id}")));
    }
    if resolution == "accepted" {
        sqlx::query(
            "UPDATE wiki_articles a SET update_requested_at = COALESCE(a.update_requested_at, now()) \
             FROM wiki_notes n \
             WHERE n.id = $1 AND a.subject_type = n.subject_type AND a.subject_id = n.subject_id",
        )
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to ask for the article again: {e}")))?;
    }
    Ok(())
}

/// The most notes one pass may leave. Enforced in code, not asked for in a
/// prompt.
///
/// Restraint is what models comply with least, and the arithmetic is brutal: a
/// rich day names roughly a dozen subjects, so a note each is ~4,000 a year and
/// the rail becomes a wall nobody reads — the feature dying of its own success.
/// A cap makes the failure visible (it is logged when hit) instead of gradual.
pub const MAX_NOTES_PER_RUN: usize = 3;

/// A note a pass wants to leave, before it is allowed to.
pub struct ProposedNote {
    pub subject_type: String,
    pub subject_id: String,
    pub kind: String,
    pub body: String,
    /// Where it came from. A machine note without this is refused by the
    /// database, not by a code path someone can forget.
    pub source_refs: Vec<String>,
}

/// Write a pass's notes, capped.
///
/// Nothing is stamped on the article. A note counts toward the article's
/// revision once it is resolved, through the editor's evidence fingerprint
/// (`wiki_maintainer::evidence_fingerprint`), which is measured when the editor
/// runs rather than stamped on the way past.
///
/// Returns how many were written. Anything past the cap is dropped and logged —
/// the log line is the measurement that tells you whether the prompt's bar is
/// too low, which is otherwise unfalsifiable.
pub async fn write_machine_notes(
    pool: &PgPool,
    proposed: Vec<ProposedNote>,
) -> Result<usize> {
    let offered = proposed.len();
    if offered > MAX_NOTES_PER_RUN {
        tracing::warn!(
            offered,
            cap = MAX_NOTES_PER_RUN,
            "note cap hit — dropping the excess. If this recurs nightly the \
             writer's bar is too low, which is a prompt to tighten, not a cap to raise"
        );
    }

    let mut written = 0;
    for n in proposed.into_iter().take(MAX_NOTES_PER_RUN) {
        if n.source_refs.is_empty() {
            // Belt as well as braces: the CHECK would refuse this anyway, but
            // failing here says which note and why.
            tracing::warn!(subject = %n.subject_id, "machine note without a citation — refused");
            continue;
        }

        sqlx::query(
            "INSERT INTO wiki_notes (subject_type, subject_id, kind, body, author, source_refs) \
             VALUES ($1, $2, $3, $4, 'ai', $5)",
        )
        .bind(&n.subject_type)
        .bind(&n.subject_id)
        .bind(&n.kind)
        .bind(&n.body)
        .bind(serde_json::json!(n.source_refs))
        .execute(pool)
        .await
        .map_err(|e| Error::Database(format!("Failed to write note: {}", e)))?;

        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The covenant, enforced by the database rather than by a prompt: a
    /// machine note without a citation cannot exist.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_machine_note_must_cite(pool: PgPool) {
        let uncited = sqlx::query(
            "INSERT INTO wiki_notes (subject_type, subject_id, kind, body, author) \
             VALUES ('person', 'p_1', 'observation', 'Sarah moved.', 'ai')",
        )
        .execute(&pool)
        .await;
        assert!(uncited.is_err(), "an uncited machine note must be refused");

        let cited = sqlx::query(
            "INSERT INTO wiki_notes (subject_type, subject_id, kind, body, author, source_refs) \
             VALUES ('person', 'p_1', 'observation', 'Sarah moved.', 'ai', \
             '[\"/record/data_communication_message/m_1\"]'::jsonb)",
        )
        .execute(&pool)
        .await;
        assert!(cited.is_ok(), "a cited machine note is fine");
    }

    /// A human was there; they do not have to cite themselves.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_human_note_needs_no_citation(pool: PgPool) {
        let n = create_note(&pool, "person", "p_1", "memo", "Ask about the move.", None)
            .await
            .unwrap();
        assert_eq!(n.author, "human");
        assert_eq!(count_open(&pool, "person", "p_1").await.unwrap(), 1);
    }

    /// A note written beside a sentence keeps that sentence, so the page can
    /// draw it there; a note with no passage is still a plain note.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_note_can_sit_beside_a_passage(pool: PgPool) {
        let anchor = serde_json::json!({ "quote": "You walked in for three.", "sentence": 0 });
        let n = create_note(&pool, "day", "day_t1", "memo", "it was four", Some(&anchor))
            .await
            .unwrap();
        assert_eq!(n.anchor.as_ref(), Some(&anchor));

        let listed = list_notes(&pool, "day", "day_t1", false).await.unwrap();
        assert_eq!(listed[0].anchor.as_ref(), Some(&anchor));

        let plain = create_note(&pool, "day", "day_t1", "memo", "a plain note", None).await.unwrap();
        assert!(plain.anchor.is_none());

        for bad in [
            serde_json::json!({ "sentence": 1 }),
            serde_json::json!({ "quote": "   " }),
            serde_json::json!({ "quote": "ok", "sentence": "two" }),
            serde_json::json!("just a string"),
        ] {
            let r = create_note(&pool, "day", "day_t1", "memo", "x", Some(&bad)).await;
            assert!(matches!(r, Err(Error::InvalidInput(_))), "{bad} should be refused");
        }
    }

    /// Resolution is an event with an author, and it happens once.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn resolving_closes_a_note_exactly_once(pool: PgPool) {
        let n = create_note(&pool, "person", "p_1", "memo", "Ask about the move.", None)
            .await
            .unwrap();

        resolve_note(&pool, n.id, "accepted").await.unwrap();
        assert_eq!(count_open(&pool, "person", "p_1").await.unwrap(), 0);

        // Already closed — resolving again is not a silent no-op.
        assert!(resolve_note(&pool, n.id, "dismissed").await.is_err());

        let all = list_notes(&pool, "person", "p_1", true).await.unwrap();
        assert_eq!(all.len(), 1, "a resolved note is history, not deleted");
        assert_eq!(all[0].resolution.as_deref(), Some("accepted"));
    }

    /// The cap is the floor under the prompt, so it has to hold even when the
    /// pass is enthusiastic.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_cap_holds_however_many_are_offered(pool: PgPool) {
        let proposed: Vec<ProposedNote> = (0..10)
            .map(|i| ProposedNote {
                subject_type: "person".into(),
                subject_id: format!("p_{i}"),
                kind: "observation".into(),
                body: format!("Something about p_{i}."),
                source_refs: vec!["/record/data_communication_message/m_1".into()],
            })
            .collect();

        let written = write_machine_notes(&pool, proposed).await.unwrap();
        assert_eq!(written, MAX_NOTES_PER_RUN);

        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_notes")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(total, MAX_NOTES_PER_RUN as i64);
    }

    /// An uncited machine note is dropped by name rather than blowing up the
    /// whole pass — one bad note must not cost the other two.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_uncited_note_is_skipped_not_fatal(pool: PgPool) {
        let written = write_machine_notes(
            &pool,
            vec![
                ProposedNote {
                    subject_type: "person".into(),
                    subject_id: "p_1".into(),
                    kind: "observation".into(),
                    body: "Uncited.".into(),
                    source_refs: vec![],
                },
                ProposedNote {
                    subject_type: "person".into(),
                    subject_id: "p_2".into(),
                    kind: "observation".into(),
                    body: "Cited.".into(),
                    source_refs: vec!["/record/data_communication_message/m_1".into()],
                },
            ],
        )
        .await
        .unwrap();
        assert_eq!(written, 1, "the cited note still lands");
    }

    /// Writing a note lands it where the editor's evidence fingerprint reads
    /// it, and touches nothing on the article itself.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_note_stamps_the_article_dirty(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('p_1', 'Sarah')")
            .execute(&pool)
            .await
            .unwrap();
        let a = crate::api::wiki_articles::create_article(&pool, "person", "p_1", "Sarah", "Prose.")
            .await
            .unwrap();

        write_machine_notes(
            &pool,
            vec![ProposedNote {
                subject_type: "person".into(),
                subject_id: "p_1".into(),
                kind: "correction".into(),
                body: "The article says Denver; the thread says Boulder.".into(),
                source_refs: vec!["/record/data_communication_message/m_1".into()],
            }],
        )
        .await
        .unwrap();

        // A note used to stamp `dirty_at` here, a queue nothing ever consumed.
        // What makes an article due now is that its EVIDENCE moved, and an
        // accepted note is part of that evidence — measured at flush time by
        // the editor's fingerprint rather than stamped on the way past.
        let notes: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM wiki_notes WHERE subject_type = $1 AND subject_id = $2",
        )
        .bind("person")
        .bind("p_1")
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(notes > 0, "the note is filed against the subject");
    }

    /// Accepting a note asks for its subject's article again; dismissing one
    /// does not, and an earlier request keeps its time. Every line is
    /// invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn accepting_a_note_asks_for_the_article_again(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('p_1', 'Nick')").execute(&pool).await.unwrap();
        let a = crate::api::wiki_articles::create_article(&pool, "person", "p_1", "Nick", "Prose.").await.unwrap();
        sqlx::query("UPDATE wiki_articles SET update_requested_at = NULL").execute(&pool).await.unwrap();
        let requested = |pool: PgPool| {
            let id = a.id.clone();
            async move {
                sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
                    "SELECT update_requested_at FROM wiki_articles WHERE id = $1",
                )
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };

        let dismissed = create_note(&pool, "person", "p_1", "memo", "Nick moved to Austin.", None).await.unwrap();
        resolve_note(&pool, dismissed.id, "dismissed").await.unwrap();
        assert_eq!(requested(pool.clone()).await, None, "a dismissed note asks for nothing");

        let accepted = create_note(&pool, "person", "p_1", "memo", "Nick started a new job.", None).await.unwrap();
        resolve_note(&pool, accepted.id, "accepted").await.unwrap();
        assert!(requested(pool.clone()).await.is_some(), "an accepted note asks for the article");

        sqlx::query("UPDATE wiki_articles SET update_requested_at = '2026-01-02T00:00:00Z'").execute(&pool).await.unwrap();
        let another = create_note(&pool, "person", "p_1", "memo", "Nick has a dog now.", None).await.unwrap();
        resolve_note(&pool, another.id, "accepted").await.unwrap();
        assert_eq!(
            requested(pool.clone()).await.map(|t| t.to_rfc3339()),
            Some("2026-01-02T00:00:00+00:00".to_string()),
            "an earlier request keeps its place"
        );
    }

    /// `resolved_at` and `resolution` cannot disagree.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn resolution_columns_stay_in_step(pool: PgPool) {
        let n = create_note(&pool, "person", "p_1", "memo", "x", None).await.unwrap();
        let half = sqlx::query("UPDATE wiki_notes SET resolved_at = now() WHERE id = $1")
            .bind(n.id)
            .execute(&pool)
            .await;
        assert!(half.is_err(), "a timestamp without a resolution is not a state");
    }
}
