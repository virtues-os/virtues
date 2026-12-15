//! Drafting "In your own words" from the interview answers.
//!
//! THE ONLY WRITER of narrative identity. There used to be a second —
//! `narrative_identity_gen`, which drafted a portrait from OBSERVED data
//! (recurring people, places, recent days) and overwrote this one's work.
//! Deleted 2026-08-26 as a doctrine violation, not just a race: values,
//! wounds and direction cannot be derived from behaviour. A machine guessing
//! at someone's telos from their message volume would be both wrong and, on
//! the subjects this covers, insulting. This module reads only what the
//! person wrote themselves.
//!
//! ONE ARTIFACT. The document ("In your own words") is the narrative identity
//! — for them to read and correct, and injected into every conversation
//! directly (chat.rs::build_narrative_identity, paragraph-boundary truncated).
//! There is deliberately NO abridged "capsule" beside it: that existed
//! (2026-08 → 2026-09-01, wiki_narrative_identity + a follower that re-derived
//! it on document edits) and was killed on Adam's ruling — two versions of one
//! identity meant NI and NI-lite drifting, and the abridger was caught
//! INVENTING standing directives ("be direct, don't go easy") that would have
//! silently steered every conversation. One artifact, read whole.
//!
//! Beside the document, the interview's one STRUCTURED output: wiki_chapters
//! (the gapless partition of their life), each chapter seeded with a wiki
//! article holding their own words about that era.
//!
//! THE DRAFT IS A MIRROR, NOT A VERDICT. It arranges what someone wrote and
//! hands it back for correction — in the FIRST PERSON, because it is their
//! account and reads as one they wrote (a portrait in "you" read as the
//! machine describing them back; settled 2026-09-04). Everything below is aimed at keeping it from
//! doing anything more than that — no diagnosis, no invention, no flattery, no
//! psychologising a person out of their own words.

use serde::Serialize;
use sqlx::PgPool;

use crate::error::{Error, Result};

const SYSTEM_PROMPT: &str = r#"You are arranging a person's own words into a document they will read and correct. It is called "In your own words", and that is the standard: their words, ordered — not your reading of them.

You are given the transcript of an interview about their life — the chapters of it, what makes them unlike others, who they admire, what pulls at them, what they believe, and whatever else they offered. THE INTERVIEWER'S WORDS ARE SCAFFOLDING, NEVER MATERIAL: nothing the interviewer said may appear in the document, be paraphrased into it, or shape a claim the person did not themselves make. Only the person's own turns are material.

WRITE THE DOCUMENT, then its rules. The document first. Three sections with these exact headings:

## Where I have been
## Who I am
## Where I am going

Rules for the document:
- FIRST PERSON THROUGHOUT. This is their account, written as they would write it: "I", "my", "me". Never "you", never "they", never their name as a subject. The reader is the person; the writer is the person. A stranger reading it should take it for something they wrote themselves.
- Use THEIR words. Keep their phrases, their names, their turns of speech. You are arranging, not translating. If a sentence of theirs is good, use it as it stands — they already said it in the first person.
- Present tense for who they are, past for what happened.
- Ground every sentence in something they actually wrote. If they did not say it, it does not appear. No inference about motives, no "this suggests", no filling gaps with what people are usually like.
- Never diagnose, never psychologise, never explain someone to themselves. "I lost my father in 2019 and the year after was the worst of my life" is right. "This loss clearly shapes my fear of commitment" is a violation — even in the first person, an interpretation they never made is not theirs.
- Leave the unanswered alone. If they skipped a question, that section is simply shorter. Do not note the absence, do not prompt them, do not compensate.
- Do not flatter, do not console, do not summarise their life as a lesson. No redemptive arc unless they wrote one.
- Aspirations are marked as aspirations. "I want to be more patient" — never "I am patient".
- Plain prose. No lists, no bold, no headings beyond the three above.

SECOND, after a line containing only ---RULES---: any instruction they gave about what NOT to raise, one per line, as a short imperative in their own terms ("never suggest bars", "do not mention my father unless I do"). These are drawn ONLY from what they explicitly asked for, anywhere in the transcript. Never invent one, never infer one from a sad story, never turn an observation into a rule. If they asked for nothing, write nothing after this line. Being told about a loss is not the same as being asked never to mention it.

Output the document, then ---RULES---, then the rules. Nothing else."#;

#[derive(Debug, Serialize)]
pub struct Draft {
    pub document: String,
    /// PROPOSED, not obeyed. Kept inactive (`propose_rules`) and bound only
    /// once the person confirms it: a rule the box invented and then obeyed
    /// would be worse than no rules at all, because it would be invisible and
    /// permanent.
    pub proposed_rules: Vec<String>,
}

/// The singleton subject id — the one narrative-identity article a box has.
/// Public because the chat prompt and the wiki identity page read the document
/// through it directly (there is no abridged copy to read instead).
pub const NAR_IDENTITY_ID: &str = "nar_identity_001";

/// The one interview chat. A fixed id, shared with the frontend, so the
/// conversation resumes forever and the drafter knows where to read.
pub const INTERVIEW_CHAT_ID: &str = "chat_narrative_interview";

/// Read the answers, write the document.
///
/// Refuses on an empty interview rather than producing a document about
/// nobody — an invented identity handed to someone as their own would be the
/// worst single output this product could generate.
///
/// ONE WRITER, ONCE. The document lands as a wiki article (a real page: the
/// editor, history, marginalia), and from that moment the person owns it —
/// this function never runs the model again while the article exists. That is
/// the entire ownership model: the machine may write this document only while
/// it is empty. (The platform enforces it too: a pool-only write to a
/// CRDT-backed page is silently discarded.) A repeat call hands back what
/// stands, so a lost response or a retry cannot double-spend or overwrite.
pub async fn draft_from_interview(pool: &PgPool) -> Result<Draft> {
    if let Some(prose) = crate::api::wiki_articles::get_article_prose(
        pool,
        "narrative_identity",
        NAR_IDENTITY_ID,
    )
    .await?
    {
        return Ok(Draft {
            document: prose.content,
            proposed_rules: Vec::new(),
        });
    }

    // The interview CHAT is the source — the whole transcript, in order. The
    // drafter's prompt firewalls the interviewer's turns (scaffolding, never
    // material), but they stay in the input because a person's answer often
    // only makes sense against the question it answered.
    let (source_chat, since) = crate::api::getting_started::interview_source(pool).await?;
    // The retired room's scripted lines (`gs:` subjects) share this chat and
    // are nobody's words: not the person's, not the interviewer's.
    let turns: Vec<(String, String)> = sqlx::query_as(
        "SELECT role, content FROM app_chat_messages \
         WHERE chat_id = $1 AND role IN ('user', 'assistant') \
           AND content <> '' \
           AND COALESCE(subject, '') NOT LIKE 'gs:%' \
           AND ($2::timestamptz IS NULL OR created_at >= $2) \
         ORDER BY sequence_num ASC",
    )
    .bind(source_chat)
    .bind(since)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("read interview transcript: {e}")))?;

    let they_spoke = turns.iter().any(|(role, _)| role == "user");
    if !they_spoke {
        return Err(Error::Other(
            "nothing said yet - talk for a bit first".into(),
        ));
    }

    let mut prompt = String::from("The transcript:\n");
    for (role, content) in &turns {
        let speaker = if role == "user" { "THEM" } else { "INTERVIEWER" };
        prompt.push_str(&format!("\n{speaker}: {}\n", without_part_marker(content)));
    }

    let raw = call_model(pool, SYSTEM_PROMPT, &prompt, "narrative_draft").await?;
    let (document, proposed_rules) = split_draft(&raw);

    if document.trim().is_empty() {
        return Err(Error::ExternalApi("draft came back empty".into()));
    }

    // The document becomes the singleton narrative-identity article — a page
    // seeded with this markdown, which the person edits from here on.
    // (`create_article` is idempotent: a concurrent first draft cannot strand
    // a second page.)
    crate::api::wiki_articles::create_article(
        pool,
        "narrative_identity",
        NAR_IDENTITY_ID,
        "In your own words",
        &document,
    )
    .await?;

    // What they asked never to be raised is kept, but not obeyed: it waits,
    // inactive, for the person to confirm it on the closing screen. Dropping
    // it here (as this once did) lost every such request, because nothing
    // else ever saw the draft's second half.
    if let Err(e) = propose_rules(pool, &proposed_rules).await {
        tracing::warn!(error = %e, "narrative draft: proposed rules not kept; document stands");
    }

    tracing::info!(
        turns = turns.len(),
        document_chars = document.len(),
        proposed_rules = proposed_rules.len(),
        "narrative draft written from the interview"
    );

    Ok(Draft {
        document,
        proposed_rules,
    })
}

/// Chapters extraction — the interview's ONE structured output. Reads the
/// same transcript as the drafter and emits JSON rows for wiki_chapters.
/// Same firewall: the interviewer's words are scaffolding, except that a
/// name or year the person confirmed in a playback counts as theirs.
const CHAPTERS_PROMPT: &str = r#"You are extracting the CHAPTERS of a person's life from an interview transcript — the eras they themselves named, with their rough years.

Output STRICT JSON only, no prose, no code fences: an array in chronological order, each element:
{"title": string|null, "start_year": int, "start_month": int|null, "end_year": int|null, "end_month": int|null, "changepoint": string|null, "summary": string|null}

Rules:
- Only chapters the person themselves gave. The interviewer's words are scaffolding — but a name or year the interviewer played back and the person confirmed counts as theirs. Anything never confirmed does not exist.
- "title": their name for the era, verbatim or near-verbatim. null ONLY for a stretch they deliberately left unnamed.
- "start_year"/"end_year": the rough year they said - "about '05" is 2005. When they wavered ("'04 or '05"), take the one they settled on, or the later mention. "end_year": null means the chapter is still running.
- "start_month"/"end_month": 1-12, ONLY when they gave a month ("Mar 2014" is start_year 2014, start_month 3; "October 17 2015" is 2015, 10). A bare year is null. Never invent a month to make eras line up.
- Several eras can begin in one year: keep every one that has its own month. Two eras with the same start year and the same month, or both with no month, are one era: keep the one they said more about.
- "changepoint": what ENDED the era, in their words, if they said. Otherwise null.
- "summary": one or two of their own sentences about the era, kept close to verbatim. Otherwise null. Never diagnose, never interpret.
- If they gave no chapters at all, output [].
"#;

/// One extracted chapter, as the model returns it (rough years, their words).
///
/// Months are optional and honored when given. The first shape was
/// year-only, and `plan_chapters` deduped on the year — so a person who
/// answered in months ("boatyard Mar 2014, moved June 2015, new job Oct
/// 2015") silently lost every era but the first of each year. People do not
/// answer in years when a month is what they remember.
#[derive(Debug, serde::Deserialize)]
struct ExtractedChapter {
    title: Option<String>,
    start_year: i32,
    #[serde(default)]
    start_month: Option<u32>,
    end_year: Option<i32>,
    #[serde(default)]
    end_month: Option<u32>,
    changepoint: Option<String>,
    summary: Option<String>,
}

impl ExtractedChapter {
    /// The era's start as a date plus the precision the person gave.
    fn start(&self) -> Option<(chrono::NaiveDate, &'static str)> {
        date_at(self.start_year, self.start_month)
    }

    /// The era's end as they gave it, if they gave one.
    fn end(&self) -> Option<(chrono::NaiveDate, &'static str)> {
        self.end_year.and_then(|y| date_at(y, self.end_month))
    }
}

/// A rough date: the first of the month when a month was given, else the
/// first of the year — with the matching `wiki_chapters` precision so the
/// page can render "2023" rather than "January 2023" for a bare year.
fn date_at(year: i32, month: Option<u32>) -> Option<(chrono::NaiveDate, &'static str)> {
    match month {
        Some(m @ 1..=12) => chrono::NaiveDate::from_ymd_opt(year, m, 1).map(|d| (d, "month")),
        _ => chrono::NaiveDate::from_ymd_opt(year, 1, 1).map(|d| (d, "year")),
    }
}

/// What the `write_it_up` tool reports back to the interviewer.
#[derive(Debug, Serialize)]
pub struct FinalizeOutcome {
    /// The document's page — the frontend opens this beside the chat.
    pub document_page_id: String,
    /// True when the document already stood (one writer, once) and this call
    /// changed nothing about it.
    pub document_already_existed: bool,
    pub chapters_written: usize,
    /// Chapters ride best-effort beside the document: a failed extraction is
    /// reported here for the interviewer to relay, never fatal — the document
    /// must not be lost to a second model call's bad day.
    ///
    /// This is the OUTCOME in plain words, never the mechanism. The first
    /// version put the serde error here, and the interviewer relayed
    /// "a technical error parsing them" to a person who had just finished
    /// telling it their life. The detail goes to the log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapters_error: Option<String>,
    /// Always true: the room is over. Spelled out in the result so the
    /// interviewer's last message is grounded in what the screen now shows —
    /// the composer is gone and the person cannot reply here.
    pub interview_closed: bool,
    pub person_can_reply_here: bool,
}

/// What the interviewer claims when it asks to close.
///
/// The tool used to take no arguments, and the only guard on an irreversible
/// close was prose asking the model to keep a six-territory ledger in its head.
/// A tester replied with a short acknowledgement after their chapter list and
/// the interviewer read it as "I'm done" and closed after territory one. The
/// arguments make the model state what it is claiming, and [`close_gate`]
/// checks the parts a server can check.
#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct CloseRequest {
    /// Territories (1..=6) the person has actually answered.
    #[serde(default)]
    pub territories_covered: Vec<u8>,
    /// The person's own words asking to close or saying yes to it, verbatim.
    #[serde(default)]
    pub their_words: String,
    /// Territories are uncovered AND the person, told which, said yes anyway.
    #[serde(default)]
    pub close_early_confirmed: bool,
}

impl CloseRequest {
}

/// How many territories the interview has.
pub const TERRITORIES: u8 = 6;

/// Fewer replies than this and six territories cannot have been covered;
/// even an early close needs an ask and an answer, so two is the floor.
const MIN_REPLIES_TO_CLOSE: usize = 2;

/// Refuse a close the server can see is premature. Returns the sentence the
/// interviewer should act on.
///
/// The server cannot verify what the person said, but it can count their
/// replies and it can hold the model to its own claim: uncovered territories
/// need the person's confirmed yes, and every close needs their words.
pub fn close_gate(req: &CloseRequest, their_replies: usize) -> std::result::Result<(), String> {
    if their_replies < MIN_REPLIES_TO_CLOSE {
        return Err(format!(
            "not yet: the person has replied {their_replies} time(s); this closes after the \
             territories are covered, or after they have asked to stop and said yes to closing early"
        ));
    }
    if req.their_words.trim().is_empty() {
        return Err("not yet: pass their_words — the person's own words asking to close or \
                    agreeing to it. If they have not said so, ask, do not close."
            .into());
    }
    let mut covered: Vec<u8> = req
        .territories_covered
        .iter()
        .copied()
        .filter(|t| (1..=TERRITORIES).contains(t))
        .collect();
    covered.sort_unstable();
    covered.dedup();
    let missing: Vec<String> = (1..=TERRITORIES)
        .filter(|t| !covered.contains(t))
        .map(|t| t.to_string())
        .collect();
    if !missing.is_empty() && !req.close_early_confirmed {
        return Err(format!(
            "not yet: territories {} are uncovered. Tell the person which in one sentence and ask \
             whether to close anyway; call again with close_early_confirmed=true only after they say yes.",
            missing.join(", ")
        ));
    }
    Ok(())
}

/// The person's replies so far in the interview transcript.
pub async fn their_reply_count(pool: &PgPool) -> Result<usize> {
    let (source_chat, since) = crate::api::getting_started::interview_source(pool).await?;
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM app_chat_messages \
         WHERE chat_id = $1 AND role = 'user' AND content <> '' \
           AND ($2::timestamptz IS NULL OR created_at >= $2)",
    )
    .bind(source_chat)
    .bind(since)
    .fetch_one(pool)
    .await
    .map_err(|e| Error::Database(format!("count interview replies: {e}")))?;
    Ok(n.max(0) as usize)
}

/// The interview's finisher: the document (draft_from_interview), then the
/// structured chapters with their seeded articles. Everything downstream of
/// the transcript happens here, so the tool, the HTTP endpoint, and any
/// future caller share one path.
pub async fn finalize_interview(pool: &PgPool, req: &CloseRequest) -> Result<FinalizeOutcome> {
    let replies = their_reply_count(pool).await?;
    if let Err(why) = close_gate(req, replies) {
        return Err(Error::InvalidInput(why));
    }

    let existed_before = crate::api::wiki_articles::get_article(
        pool,
        "narrative_identity",
        NAR_IDENTITY_ID,
    )
    .await?
    .is_some();

    draft_from_interview(pool).await?;

    let article = crate::api::wiki_articles::get_article(pool, "narrative_identity", NAR_IDENTITY_ID)
        .await?
        .ok_or_else(|| Error::Other(
            "Your server wrote your story but couldn't find its page. Everything you said is \
             safe. Open Your story again in a moment."
                .into(),
        ))?;

    let (chapters_written, chapters_error) = match chapters_from_interview(pool).await {
        Ok(n) => (n, None),
        Err(e) => {
            tracing::warn!(error = %e, "chapters extraction failed; document stands");
            (
                0,
                Some("Your server couldn't write the chapters. Everything you said is safe.".to_string()),
            )
        }
    };

    Ok(FinalizeOutcome {
        document_page_id: article.page_id,
        document_already_existed: existed_before,
        chapters_written,
        chapters_error,
        interview_closed: true,
        person_can_reply_here: false,
    })
}

/// True when any chapter carries more than the timeline editor writes: the
/// person's words (`summary`, `changepoint`) or a page of its own.
const CHAPTERS_BEYOND_A_DRAWING: &str = "SELECT EXISTS ( \
     SELECT 1 FROM wiki_chapters c \
      WHERE c.summary IS NOT NULL \
         OR c.changepoint IS NOT NULL \
         OR EXISTS (SELECT 1 FROM wiki_articles a \
                     WHERE a.subject_type = 'chapter' AND a.subject_id = c.id))";

/// Extract the chapters and write wiki_chapters — one writer, once, same as
/// the document: rows present mean the person owns the table and the machine
/// never writes its STRUCTURE again.
///
/// A DRAWING IS FILLED, NOT SKIPPED. Setup draws the chapters first (names
/// and spans, nothing else) and the interview is where the person says what
/// each one was and what ended it. This used to return early on any row, so
/// drawing first silently emptied the two fields the interviewer asks for
/// above all, and every chapter page was seeded blank. Now a table that is
/// still only a drawing keeps its shape and takes the person's words onto
/// the chapters they drew.
async fn chapters_from_interview(pool: &PgPool) -> Result<usize> {
    let drawn = list_chapters(pool).await?;
    if !drawn.is_empty() {
        let beyond: bool = sqlx::query_scalar(CHAPTERS_BEYOND_A_DRAWING)
            .fetch_one(pool)
            .await
            .map_err(|e| Error::Database(format!("check wiki_chapters: {e}")))?;
        if beyond {
            // The partition stands (one writer, once) — but backfill any chapter
            // whose article is missing, e.g. rows written before seeding existed.
            ensure_chapter_articles(pool).await;
            return Ok(0);
        }
    }

    let (source_chat, since) = crate::api::getting_started::interview_source(pool).await?;
    let turns: Vec<(String, String)> = sqlx::query_as(
        "SELECT role, content FROM app_chat_messages \
         WHERE chat_id = $1 AND role IN ('user', 'assistant') \
           AND content <> '' \
           AND COALESCE(subject, '') NOT LIKE 'gs:%' \
           AND ($2::timestamptz IS NULL OR created_at >= $2) \
         ORDER BY sequence_num ASC",
    )
    .bind(source_chat)
    .bind(since)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("read interview transcript: {e}")))?;

    let mut prompt = String::from("The transcript:\n");
    for (role, content) in &turns {
        let speaker = if role == "user" { "THEM" } else { "INTERVIEWER" };
        prompt.push_str(&format!("\n{speaker}: {}\n", without_part_marker(content)));
    }

    let raw = call_model(pool, CHAPTERS_PROMPT, &prompt, "narrative_chapters").await?;
    let extracted: Vec<ExtractedChapter> = serde_json::from_str(json_array_in(&raw))
        .map_err(|e| Error::ExternalApi(format!("chapters came back unparseable: {e}")))?;

    if !drawn.is_empty() {
        let mut filled = 0;
        for (id, changepoint, summary) in words_for_drawn(&drawn, &extracted) {
            sqlx::query(
                "UPDATE wiki_chapters \
                    SET changepoint = COALESCE(changepoint, $2), \
                        summary = COALESCE(summary, $3) \
                  WHERE id = $1",
            )
            .bind(&id)
            .bind(changepoint.as_deref())
            .bind(summary.as_deref())
            .execute(pool)
            .await
            .map_err(|e| Error::Database(format!("fill chapter {id}: {e}")))?;
            filled += 1;
        }
        ensure_chapter_articles(pool).await;
        tracing::info!(drawn = drawn.len(), filled, "drawn chapters filled from the interview");
        return Ok(filled);
    }

    let planned = plan_chapters(extracted);
    if planned.is_empty() {
        return Ok(0);
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("begin chapters tx: {e}")))?;

    for ch in &planned {
        let (id, title) = (&ch.id, ch.title.as_deref());
        let (kind, started_at, ended_at) = (ch.kind, ch.started_at, ch.ended_at);
        sqlx::query(
            "INSERT INTO wiki_chapters \
               (id, kind, title, started_at, ended_at, started_precision, ended_precision, \
                changepoint, summary) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(kind)
        .bind(title)
        .bind(started_at)
        .bind(ended_at)
        .bind(ch.started_precision)
        .bind(ch.ended_precision)
        .bind(ch.changepoint.as_deref())
        .bind(ch.summary.as_deref())
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("insert chapter {id}: {e}")))?;
    }

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("commit chapters: {e}")))?;

    ensure_chapter_articles(pool).await;

    tracing::info!(chapters = planned.len(), "wiki_chapters written from the interview");
    Ok(planned.len())
}

/// An interviewer turn with its `<!-- part: N -->` line removed: the marker
/// is for the app's progress ("Part 2 of 6", prompt.rs), never material for
/// the document or the chapters.
fn without_part_marker(content: &str) -> &str {
    let t = content.trim();
    match t.rfind("<!--") {
        Some(i) if t[i..].trim_end().ends_with("-->") && t[i..].contains("part:") => t[..i].trim_end(),
        _ => t,
    }
}

/// The person's words for each drawn chapter: (id, changepoint, summary).
///
/// A drawn chapter matches the extracted one with the same name (case and
/// spacing aside; the drawing reaches the interview as the person's own
/// first answer, so the names come back as drawn), else the one starting the
/// same year. Each extracted chapter is used once, and a chapter nobody said
/// anything about is left alone. The drawing's shape is never changed here:
/// names and spans are the person's, edited on the Chapters page.
fn words_for_drawn(
    drawn: &[ChapterRow],
    extracted: &[ExtractedChapter],
) -> Vec<(String, Option<String>, Option<String>)> {
    use chrono::Datelike;
    let norm = |t: &str| {
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let said = |x: &Option<String>| x.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut used = vec![false; extracted.len()];
    let mut pick = |row: &ChapterRow, by_name: bool| -> Option<usize> {
        let i = extracted.iter().enumerate().position(|(i, e)| {
            !used[i]
                && if by_name {
                    matches!((&row.title, &e.title), (Some(a), Some(b)) if norm(a) == norm(b))
                } else {
                    e.start_year == row.started_at.year()
                }
        })?;
        used[i] = true;
        Some(i)
    };
    // Names first across the whole drawing, so a year match never takes an
    // extracted chapter another drawn one names exactly.
    let mut matched: Vec<Option<usize>> = drawn.iter().map(|r| pick(r, true)).collect();
    for (k, row) in drawn.iter().enumerate() {
        if matched[k].is_none() {
            matched[k] = pick(row, false);
        }
    }
    drawn
        .iter()
        .zip(matched)
        .filter_map(|(row, m)| {
            let e = &extracted[m?];
            let (c, s) = (said(&e.changepoint), said(&e.summary));
            (c.is_some() || s.is_some()).then(|| (row.id.clone(), c, s))
        })
        .collect()
}

/// Each chapter is an ENTITY: seed its wiki article with the person's own
/// words about the era, so "the startup years" is a page they can open and
/// keep writing rather than a band on a drawing. Idempotent and best-effort —
/// create_article returns the existing article when one stands, and a failed
/// page never loses the partition. Runs on every finalize, so chapters
/// written before article seeding existed get their pages on the next call.
async fn ensure_chapter_articles(pool: &PgPool) {
    let rows = match list_chapters(pool).await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!(error = %e, "chapter article seeding skipped: {e}");
            return;
        }
    };
    for ch in rows {
        let title = ch
            .title
            .clone()
            .unwrap_or_else(|| span_label(ch.started_at, ch.ended_at));
        let mut content = String::new();
        if let Some(s) = ch.summary.as_deref().filter(|s| !s.trim().is_empty()) {
            content.push_str(s.trim());
        }
        if let Some(c) = ch.changepoint.as_deref().filter(|c| !c.trim().is_empty()) {
            if !content.is_empty() {
                content.push_str("\n\n");
            }
            content.push_str(&format!("What ended it: {}", c.trim()));
        }
        if let Err(e) =
            crate::api::wiki_articles::create_article(pool, "chapter", &ch.id, &title, &content)
                .await
        {
            tracing::warn!(chapter = %ch.id, error = %e, "chapter article seed failed; row stands");
        }
    }
}

/// "1990 – 2002", "2025 – now": the page title for an era the person left
/// unnamed. Never invents a name — the span is the only honest label.
fn span_label(started_at: chrono::NaiveDate, ended_at: Option<chrono::NaiveDate>) -> String {
    use chrono::Datelike;
    match ended_at {
        Some(e) => format!("{} – {}", started_at.year(), e.year()),
        None => format!("{} – now", started_at.year()),
    }
}

/// One chapter, as the wiki identity page lists them.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct ChapterRow {
    pub id: String,
    pub kind: String,
    pub title: Option<String>,
    pub started_at: chrono::NaiveDate,
    pub ended_at: Option<chrono::NaiveDate>,
    pub is_current: bool,
    /// How sure each edge is ('year' | 'month' | 'day'); a coarse edge is
    /// drawn soft. The timeline editor reads these back to redraw its bands.
    pub started_precision: String,
    pub ended_precision: Option<String>,
    pub changepoint: Option<String>,
    pub summary: Option<String>,
}

pub async fn list_chapters(pool: &PgPool) -> Result<Vec<ChapterRow>> {
    sqlx::query_as::<_, ChapterRow>(
        "SELECT id, kind, title, started_at, ended_at, is_current, started_precision, \
                ended_precision, changepoint, summary \
         FROM wiki_chapters ORDER BY started_at",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("list chapters: {e}")))
}

/// What may be changed about a chapter. All optional: a person fixing a date
/// should not have to restate the name.
#[derive(Debug, serde::Deserialize)]
pub struct ChapterEdit {
    pub title: Option<String>,
    pub started_at: Option<chrono::NaiveDate>,
    pub ended_at: Option<chrono::NaiveDate>,
    pub started_precision: Option<String>,
    pub ended_precision: Option<String>,
    pub changepoint: Option<String>,
    pub summary: Option<String>,
}

/// Edit a chapter.
///
/// Chapters were written once by the interview and there has never been a way
/// to change one — no UPDATE and no DELETE existed anywhere — so a boundary in
/// the wrong place, or a name someone regretted, was permanent. That is a hard
/// thing to live with on a partition of your own life, and it also made the
/// lifeline's "correct it later" promise untrue.
///
/// The no-overlap EXCLUDE constraint refuses a boundary that would collide,
/// and the error says so in words rather than as a constraint name.
pub async fn update_chapter(pool: &PgPool, id: &str, e: &ChapterEdit) -> Result<ChapterRow> {
    let n = sqlx::query(
        "UPDATE wiki_chapters SET \
             title = COALESCE($2, title), \
             started_at = COALESCE($3, started_at), \
             ended_at = COALESCE($4, ended_at), \
             started_precision = COALESCE($5, started_precision), \
             ended_precision = COALESCE($6, ended_precision), \
             changepoint = COALESCE($7, changepoint), \
             summary = COALESCE($8, summary), \
             updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(e.title.as_deref().map(str::trim).filter(|t| !t.is_empty()))
    .bind(e.started_at)
    .bind(e.ended_at)
    .bind(e.started_precision.as_deref())
    .bind(e.ended_precision.as_deref())
    .bind(e.changepoint.as_deref())
    .bind(e.summary.as_deref())
    .execute(pool)
    .await
    .map_err(|err| chapter_write_error(err, "update chapter"))?
    .rows_affected();
    if n == 0 {
        return Err(Error::NotFound(format!("No chapter: {id}")));
    }
    get_chapter(pool, id).await
}

/// A constraint refusal said in words rather than as a constraint name; any
/// other failure stays a database error with `ctx` on it.
fn chapter_write_error(err: sqlx::Error, ctx: &str) -> Error {
    let msg = err.to_string();
    if msg.contains("wiki_chapters_no_overlap") {
        Error::InvalidInput("those dates would put this chapter on top of another one".into())
    } else if msg.contains("wiki_chapters_span_check") {
        Error::InvalidInput("a chapter has to end after it starts".into())
    } else if msg.contains("wiki_chapters_title_check") {
        Error::InvalidInput("every chapter needs a name".into())
    } else if msg.contains("precision_check") {
        Error::InvalidInput("a date's precision is year, month, or day".into())
    } else {
        Error::Database(format!("{ctx}: {err}"))
    }
}

pub async fn get_chapter(pool: &PgPool, id: &str) -> Result<ChapterRow> {
    sqlx::query_as::<_, ChapterRow>(
        "SELECT id, kind, title, started_at, ended_at, is_current, started_precision, \
                ended_precision, changepoint, summary \
         FROM wiki_chapters WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("get chapter: {e}")))?
    .ok_or_else(|| Error::NotFound(format!("No chapter: {id}")))
}

/// Remove a chapter, leaving the years it covered as an UNNAMED stretch.
///
/// The partition is gapless by construction, and it stays gapless by
/// MATERIALISING the holes rather than allowing them — the same contract the
/// day rung keeps with `kind='unknown'`. So deleting a chapter does not delete
/// the time: it converts it, and "the years I would rather not name" remains a
/// real part of the shape of a life.
///
/// The article goes with the name, because it was about the named thing.
pub async fn delete_chapter(pool: &PgPool, id: &str) -> Result<ChapterRow> {
    let chapter = get_chapter(pool, id).await?;
    if chapter.kind == "unknown" {
        return Err(Error::InvalidInput(
            "you have already left that stretch unnamed, so there is nothing to remove".into(),
        ));
    }

    if let Some(page) = sqlx::query_scalar::<_, String>(
        "SELECT page_id FROM wiki_articles WHERE subject_type = 'chapter' AND subject_id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Database(format!("find chapter article: {e}")))?
    {
        let _ = sqlx::query("DELETE FROM wiki_articles WHERE subject_type = 'chapter' AND subject_id = $1")
            .bind(id)
            .execute(pool)
            .await;
        let _ = sqlx::query("DELETE FROM app_pages WHERE id = $1")
            .bind(&page)
            .execute(pool)
            .await;
    }

    sqlx::query(
        "UPDATE wiki_chapters \
         SET kind = 'unknown', title = NULL, changepoint = NULL, summary = NULL, \
             updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| Error::Database(format!("unname chapter: {e}")))?;
    get_chapter(pool, id).await
}

pub async fn chapters_handler(
    axum::extract::State(state): axum::extract::State<crate::server::AppState>,
    _user: crate::middleware::auth::AuthUser,
) -> impl axum::response::IntoResponse {
    use axum::{response::IntoResponse as _, Json};
    match list_chapters(state.db.pool()).await {
        Ok(chapters) => (
            axum::http::StatusCode::OK,
            Json(serde_json::json!({ "chapters": chapters })),
        )
            .into_response(),
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// One band from the timeline editor, as the person drew it.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct ChapterInput {
    pub title: String,
    pub started_at: chrono::NaiveDate,
    #[serde(default = "default_precision")]
    pub started_precision: String,
    #[serde(default)]
    pub ended_at: Option<chrono::NaiveDate>,
    #[serde(default)]
    pub ended_precision: Option<String>,
}

fn default_precision() -> String {
    "year".to_string()
}

/// `PUT /api/wiki/chapters` body: the whole timeline, oldest first.
#[derive(Debug, serde::Deserialize)]
pub struct ReplaceChapters {
    pub chapters: Vec<ChapterInput>,
}

/// Longest chapter name the editor accepts. A band label, not a paragraph.
const MAX_CHAPTER_TITLE_CHARS: usize = 120;
/// More bands than this is a client bug, not a life.
const MAX_CHAPTERS: usize = 200;

fn lawful_precision(p: &str) -> bool {
    matches!(p, "year" | "month" | "day")
}

/// Check a whole timeline before anything is written: named, in order, and
/// TILED — each band ends exactly where the next begins, so the saved rows
/// keep the gapless partition the table promises. Contiguity is the writer's
/// job (no constraint can say "and no gaps"); the EXCLUDE constraint stays the
/// backstop for overlap.
fn validate_timeline(chapters: &[ChapterInput]) -> Result<()> {
    if chapters.is_empty() {
        return Err(Error::InvalidInput("add at least one chapter".into()));
    }
    if chapters.len() > MAX_CHAPTERS {
        return Err(Error::InvalidInput(format!(
            "a timeline holds at most {MAX_CHAPTERS} chapters"
        )));
    }
    for (i, ch) in chapters.iter().enumerate() {
        let title = ch.title.trim();
        if title.is_empty() {
            return Err(Error::InvalidInput("every chapter needs a name".into()));
        }
        if title.chars().count() > MAX_CHAPTER_TITLE_CHARS {
            return Err(Error::InvalidInput(format!(
                "keep each chapter name under {MAX_CHAPTER_TITLE_CHARS} characters"
            )));
        }
        if !lawful_precision(&ch.started_precision)
            || ch.ended_precision.as_deref().is_some_and(|p| !lawful_precision(p))
        {
            return Err(Error::InvalidInput(
                "a date's precision is year, month, or day".into(),
            ));
        }
        if ch.ended_at.is_some_and(|e| e <= ch.started_at) {
            return Err(Error::InvalidInput("a chapter has to end after it starts".into()));
        }
        match chapters.get(i + 1) {
            Some(next) => {
                if next.started_at <= ch.started_at {
                    return Err(Error::InvalidInput(
                        "chapters have to be in order, oldest first".into(),
                    ));
                }
                if ch.ended_at != Some(next.started_at) {
                    return Err(Error::InvalidInput(
                        "each chapter has to end where the next one begins".into(),
                    ));
                }
            }
            None => {} // the last one may run to now (ended_at NULL)
        }
    }
    Ok(())
}

/// Replace every chapter with the timeline the person drew, in ONE
/// transaction: the timeline editor owns the whole partition while it is open,
/// so a save is the whole list, not a diff.
///
/// REFUSED once the chapters have a life beyond the drawing. Replacing is
/// delete-then-insert, and the rows are not only bands: the interview's
/// drafter writes the person's own words into `summary` and `changepoint` and
/// seeds a wiki article per chapter (`ensure_chapter_articles`), and the wiki
/// editor can give one a page later. Deleting those rows would orphan the
/// articles and silently drop words only the person could have given. So the
/// replace is allowed while every row is exactly what this editor writes (a
/// name and a span, no article), which is all of onboarding and any re-save
/// from it, and refused afterward, pointing at the per-chapter edits
/// (`PUT/DELETE /api/wiki/chapter/:id`) that preserve all of it.
///
/// Ids are `generate_id(CHAPTER_PREFIX, [title, started_at])`, the scheme the
/// interview's writer uses, so an unchanged band keeps its id across saves.
pub async fn replace_chapters(pool: &PgPool, chapters: &[ChapterInput]) -> Result<Vec<ChapterRow>> {
    validate_timeline(chapters)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("begin replace chapters: {e}")))?;

    // Serialize against another save (or the drafter's write) racing this one:
    // the guard below reads the table and must still be true at the DELETE.
    sqlx::query("LOCK TABLE wiki_chapters IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("lock wiki_chapters: {e}")))?;

    let has_more_than_a_drawing: bool = sqlx::query_scalar(CHAPTERS_BEYOND_A_DRAWING)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| Error::Database(format!("check chapters before replace: {e}")))?;
    if has_more_than_a_drawing {
        return Err(Error::InvalidInput(
            "your chapters already have pages of their own. Change them on the Chapters page \
             so nothing you wrote there is lost"
                .into(),
        ));
    }

    sqlx::query("DELETE FROM wiki_chapters")
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("clear chapters: {e}")))?;

    for ch in chapters {
        let title = ch.title.trim();
        let id = crate::ids::generate_id(
            crate::ids::CHAPTER_PREFIX,
            &[title, &ch.started_at.to_string()],
        );
        // An open end has no precision; a closed end without one is a year,
        // which is how the editor snaps.
        let ended_precision = ch
            .ended_at
            .map(|_| ch.ended_precision.clone().unwrap_or_else(default_precision));
        sqlx::query(
            "INSERT INTO wiki_chapters \
               (id, kind, title, started_at, ended_at, started_precision, ended_precision) \
             VALUES ($1, 'chapter', $2, $3, $4, $5, $6)",
        )
        .bind(&id)
        .bind(title)
        .bind(ch.started_at)
        .bind(ch.ended_at)
        .bind(&ch.started_precision)
        .bind(ended_precision)
        .execute(&mut *tx)
        .await
        .map_err(|e| chapter_write_error(e, &format!("insert chapter {id}")))?;
    }

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("commit replaced chapters: {e}")))?;

    tracing::info!(chapters = chapters.len(), "wiki_chapters replaced from the timeline editor");
    list_chapters(pool).await
}

/// A chapter row ready to insert, spans already lawful.
#[derive(Debug)]
struct PlannedChapter {
    id: String,
    kind: &'static str,
    title: Option<String>,
    started_at: chrono::NaiveDate,
    started_precision: &'static str,
    ended_at: Option<chrono::NaiveDate>,
    ended_precision: Option<&'static str>,
    changepoint: Option<String>,
    summary: Option<String>,
}

/// Normalize extracted chapters into the gapless partition the table
/// promises: sort, drop junk and duplicate starts, then CHAIN each era's
/// end to the next era's start — the '[)' ranges then tile with no gap and no
/// overlap, which is what lets "which chapter was that in?" always have
/// exactly one answer. Only the last era keeps the end the person gave, and
/// only when it is after its start (otherwise it is still running).
///
/// A start is a DATE (year, or year and month), so several eras may begin in
/// one year. Only an identical start is a duplicate.
fn plan_chapters(extracted: Vec<ExtractedChapter>) -> Vec<PlannedChapter> {
    let mut dated: Vec<(chrono::NaiveDate, &'static str, ExtractedChapter)> = extracted
        .into_iter()
        .filter(|c| (1900..=2100).contains(&c.start_year))
        .filter_map(|c| c.start().map(|(d, p)| (d, p, c)))
        .collect();
    dated.sort_by_key(|(d, _, _)| *d);
    dated.dedup_by_key(|(d, _, _)| *d);

    let starts: Vec<(chrono::NaiveDate, &'static str)> =
        dated.iter().map(|(d, p, _)| (*d, *p)).collect();
    dated
        .into_iter()
        .enumerate()
        .map(|(i, (started_at, started_precision, ch))| {
            let (ended_at, ended_precision) = match starts.get(i + 1) {
                // The next era's start, at the next era's precision.
                Some((next, p)) => (Some(*next), Some(*p)),
                None => match ch.end().filter(|(e, _)| *e > started_at) {
                    Some((e, p)) => (Some(e), Some(p)),
                    None => (None, None),
                },
            };
            let title = ch
                .title
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            let kind = if title.is_some() { "chapter" } else { "unknown" };
            let id = crate::ids::generate_id(
                crate::ids::CHAPTER_PREFIX,
                &[title.as_deref().unwrap_or("unknown"), &started_at.to_string()],
            );
            PlannedChapter {
                id,
                kind,
                title,
                started_at,
                started_precision,
                ended_at,
                ended_precision,
                changepoint: ch.changepoint,
                summary: ch.summary,
            }
        })
        .collect()
}

/// The JSON array inside a model reply: strict JSON was asked for, but a
/// model that wraps it in a fence or a sentence should not cost the person
/// their chapters. Anything before the first '[' and after the last ']' is
/// dropped; a reply with no array at all is returned as-is so serde names
/// the real problem.
fn json_array_in(raw: &str) -> &str {
    match (raw.find('['), raw.rfind(']')) {
        (Some(a), Some(b)) if b > a => &raw[a..=b],
        _ => raw.trim(),
    }
}

/// Split on the sentinel. A model that forgets it gives us a document and no
/// rules, which is recoverable.
fn split_draft(raw: &str) -> (String, Vec<String>) {
    let (doc, rules_block) = match raw.split_once("---RULES---") {
        Some((d, r)) => (d, r),
        None => (raw, ""),
    };
    let rules = rules_block
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim())
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    (doc.trim().to_string(), rules)
}

/// Both writes go through the shared background helper on the STANDARD slot.
///
/// The Standard slot, not Lite, for BOTH — including the chapters extraction that
/// a cheaper model could do — because the interview promised a no-retention
/// agreement in as many words, and the Lite slot honors the owner's
/// background pin, which may be a provider with no ZDR. The Standard slot is
/// the Virtues-curated map and stays ZDR-capable on the wallet route. While
/// BYO is active every call goes to the owner's own endpoint, this one
/// included: the slot keeps it off a pinned background model, not off BYO. (See
/// `model_choice::honors_pin` for the same ruling on the interview turns.)
///
/// Thinking OFF, no cap: both jobs are arrangement, not composition. There
/// was a cap of 4000 here once, and the Standard slot's model reasoned inside it:
/// on a 19-chapter transcript the extraction spent the cap thinking and
/// returned a truncated array, which serde refused, and the person was told
/// their chapters "didn't take" for a reason that had nothing to do with what
/// they said. Same failure day_summary hit under the same cap. The helper now
/// asks the model not to think where it can be asked, and sends no cap at all.
async fn call_model(
    pool: &PgPool,
    system_prompt: &str,
    user_prompt: &str,
    feature: &'static str,
) -> Result<String> {
    crate::virtues_api::completion::system_completion(
        pool,
        virtues_registry::models::ModelSlot::Standard,
        feature,
        system_prompt,
        user_prompt,
        crate::virtues_api::request::Thinking::Off,
        0.3,
    )
    .await
}

// ─── rules ──────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Rule {
    pub id: String,
    pub rule: String,
    pub kind: String,
    pub active: bool,
}

/// One confirmed rule: a subject never to bring up. Older clients send a
/// `kind`; every rule is saved as `avoid` whatever it says, since the
/// hold-me-to kind is retired.
#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
pub enum RuleInput {
    /// The wire shape every client used before `kind` existed.
    Bare(String),
    Kinded {
        rule: String,
        #[serde(default = "default_kind")]
        kind: String,
    },
}

fn default_kind() -> String {
    "avoid".to_string()
}

impl RuleInput {
    fn rule(&self) -> &str {
        match self {
            RuleInput::Bare(r) => r.as_str(),
            RuleInput::Kinded { rule, .. } => rule.as_str(),
        }
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct SaveRules {
    /// Exactly what the person confirmed, in the wording they left it in.
    pub rules: Vec<RuleInput>,
    /// Leave the interview's pending proposals in place. Settings edits the
    /// rules in force and must not discard proposals the person has not been
    /// shown yet; the interview's close sends false, because that screen is
    /// where proposals are kept or dropped.
    #[serde(default)]
    pub keep_proposed: bool,
}

/// Rules the drafter heard the person ask for, kept inactive until they
/// confirm them. Only the proposals are replaced; a confirmed rule is never
/// touched here. Confirming goes through `save_rules_handler`, whose replace
/// clears whatever proposals are left.
async fn propose_rules(pool: &PgPool, rules: &[String]) -> Result<()> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("propose rules: {e}")))?;
    sqlx::query("DELETE FROM wiki_rules WHERE NOT active AND id LIKE 'proposed_%'")
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("clear proposed rules: {e}")))?;
    for (i, rule) in rules.iter().enumerate() {
        sqlx::query("INSERT INTO wiki_rules (id, rule, kind, active) VALUES ($1, $2, 'avoid', false)")
            .bind(format!("proposed_{i:03}"))
            .bind(rule.trim())
            .execute(&mut *tx)
            .await
            .map_err(|e| Error::Database(format!("propose rule: {e}")))?;
    }
    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("propose rules: {e}")))
}

async fn list_proposed_rules(pool: &PgPool) -> Result<Vec<Rule>> {
    sqlx::query_as::<_, Rule>(
        "SELECT id, rule, kind, active FROM wiki_rules \
          WHERE NOT active AND id LIKE 'proposed_%' ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("list proposed rules: {e}")))
}

pub async fn list_rules(pool: &PgPool) -> Result<Vec<Rule>> {
    sqlx::query_as::<_, Rule>(
        "SELECT id, rule, kind, active FROM wiki_rules WHERE active AND kind = 'avoid' ORDER BY created_at, id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Database(format!("list rules: {e}")))
}

pub async fn rules_handler(
    axum::extract::State(state): axum::extract::State<crate::server::AppState>,
    _user: crate::middleware::auth::AuthUser,
) -> impl axum::response::IntoResponse {
    use axum::{response::IntoResponse as _, Json};
    let pool = state.db.pool();
    let listed = match list_rules(pool).await {
        Ok(rules) => list_proposed_rules(pool).await.map(|p| (rules, p)),
        Err(e) => Err(e),
    };
    match listed {
        // `proposed`: heard in the interview, not obeyed until confirmed.
        Ok((rules, proposed)) => (
            axum::http::StatusCode::OK,
            Json(serde_json::json!({ "rules": rules, "proposed": proposed })),
        )
            .into_response(),
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// Replace the rule set with exactly what was sent.
///
/// A replace rather than an append: both screens that save here show every
/// rule the box obeys, so saving must mean the list now says what the person
/// saw. An append would let a rule they removed survive invisibly, which is
/// the one failure this table exists to prevent.
///
/// The replace also drops pending proposals unless `keep_proposed` is set.
pub async fn save_rules(pool: &PgPool, req: &SaveRules) -> Result<()> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| Error::Database(format!("save rules: {e}")))?;

    // Retired hold-me-to rows ('defend') are never read and never touched.
    let clear = if req.keep_proposed {
        "DELETE FROM wiki_rules WHERE kind = 'avoid' AND NOT (id LIKE 'proposed_%' AND NOT active)"
    } else {
        "DELETE FROM wiki_rules WHERE kind = 'avoid'"
    };
    sqlx::query(clear)
        .execute(&mut *tx)
        .await
        .map_err(|e| Error::Database(format!("clear rules: {e}")))?;

    // The save's stamp keeps a new id clear of a retired row's (`rule_001`),
    // which stays; the index keeps the person's order within the save.
    let stamp = chrono::Utc::now().timestamp_millis();
    for (i, input) in req.rules.iter().enumerate() {
        let rule = input.rule().trim();
        if rule.is_empty() {
            continue;
        }
        sqlx::query("INSERT INTO wiki_rules (id, rule, kind) VALUES ($1, $2, 'avoid')")
            .bind(format!("rule_{stamp}_{i:03}"))
            .bind(rule)
            .execute(&mut *tx)
            .await
            .map_err(|e| Error::Database(format!("insert rule: {e}")))?;
    }

    tx.commit()
        .await
        .map_err(|e| Error::Database(format!("save rules: {e}")))
}

pub async fn save_rules_handler(
    axum::extract::State(state): axum::extract::State<crate::server::AppState>,
    _user: crate::middleware::auth::AuthUser,
    axum::Json(req): axum::Json<SaveRules>,
) -> impl axum::response::IntoResponse {
    use axum::{response::IntoResponse as _, Json};

    if let Err(e) = save_rules(state.db.pool(), &req).await {
        tracing::error!(error = %e, "rules: save failed");
        return (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    tracing::info!(count = req.rules.len(), keep_proposed = req.keep_proposed, "rules saved");
    (
        axum::http::StatusCode::OK,
        Json(serde_json::json!({ "saved": req.rules.len() })),
    )
        .into_response()
}

#[cfg(test)]
mod proposed_rules_tests {
    use super::*;

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn proposals_wait_inactive_and_leave_confirmed_rules_alone(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_rules (id, rule, kind) VALUES ('rule_000', 'never suggest bars', 'avoid')")
            .execute(&pool)
            .await
            .unwrap();
        propose_rules(&pool, &["do not mention my father unless I do".into()])
            .await
            .unwrap();
        // A second draft replaces the proposals, never the confirmed rule.
        propose_rules(&pool, &["never raise the move".into()]).await.unwrap();

        let active: Vec<String> = list_rules(&pool).await.unwrap().into_iter().map(|r| r.rule).collect();
        let proposed: Vec<String> =
            list_proposed_rules(&pool).await.unwrap().into_iter().map(|r| r.rule).collect();
        assert_eq!(active, vec!["never suggest bars"]);
        assert_eq!(proposed, vec!["never raise the move"]);
    }

    /// Settings saves the rules in force with `keep_proposed`, and must leave
    /// a proposal the person has not been shown; the interview's close sends
    /// false and drops whatever it did not keep.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_settings_save_keeps_pending_proposals_and_the_close_drops_them(pool: PgPool) {
        propose_rules(&pool, &["my ex".into()]).await.unwrap();
        let save = |keep_proposed| SaveRules {
            rules: vec![RuleInput::Kinded {
                rule: "no work email on Sundays".into(),
                // An older client's kind is ignored: every rule is a subject never to raise.
                kind: "defend".into(),
            }],
            keep_proposed,
        };
        let state = |pool: PgPool| async move {
            let active: Vec<(String, String)> = list_rules(&pool)
                .await
                .unwrap()
                .into_iter()
                .map(|r| (r.kind, r.rule))
                .collect();
            let proposed: Vec<String> =
                list_proposed_rules(&pool).await.unwrap().into_iter().map(|r| r.rule).collect();
            (active, proposed)
        };
        let in_force = vec![("avoid".to_string(), "no work email on Sundays".to_string())];

        save_rules(&pool, &save(true)).await.unwrap();
        assert_eq!(state(pool.clone()).await, (in_force.clone(), vec!["my ex".to_string()]));

        save_rules(&pool, &save(false)).await.unwrap();
        assert_eq!(state(pool.clone()).await, (in_force, Vec::<String>::new()));
    }

    /// A retired hold-me-to rule stays stored, untouched by a save, and is
    /// never listed; a new rule's id cannot collide with it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_retired_hold_me_to_rule_is_left_alone(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_rules (id, rule, kind) VALUES ('rule_000', 'the morning pages', 'defend')")
            .execute(&pool)
            .await
            .unwrap();
        let req = SaveRules { rules: vec![RuleInput::Bare("my ex".into())], keep_proposed: false };
        save_rules(&pool, &req).await.expect("a save beside a retired row succeeds");

        let listed: Vec<String> = list_rules(&pool).await.unwrap().into_iter().map(|r| r.rule).collect();
        assert_eq!(listed, vec!["my ex"]);
        let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_rules WHERE kind = 'defend'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(kept, 1, "the retired row is not deleted");
    }

    /// A request from a client that predates the flag still drops proposals.
    #[test]
    fn keep_proposed_defaults_to_false() {
        let req: SaveRules = serde_json::from_str(r#"{"rules":["my ex"]}"#).unwrap();
        assert!(!req.keep_proposed);
    }
}

#[cfg(test)]
mod chapter_edit_tests {
    use super::*;

    async fn seed(pool: &PgPool) {
        sqlx::query(
            "INSERT INTO wiki_chapters (id, title, started_at, ended_at) VALUES \
             ('chapter_a', 'School', '2001-06-10', '2010-08-20'), \
             ('chapter_b', 'The city years', '2010-08-20', NULL)",
        )
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_boundary_can_be_moved_and_a_collision_says_so_in_words(pool: PgPool) {
        seed(&pool).await;
        let moved = update_chapter(
            &pool,
            "chapter_a",
            &ChapterEdit {
                title: None,
                started_at: None,
                ended_at: Some(chrono::NaiveDate::from_ymd_opt(2008, 1, 1).unwrap()),
                started_precision: None,
                ended_precision: None,
                changepoint: Some("I left before the last year".into()),
                summary: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            moved.ended_at,
            Some(chrono::NaiveDate::from_ymd_opt(2008, 1, 1).unwrap())
        );
        assert_eq!(moved.title.as_deref(), Some("School"), "a date edit is not a rename");

        // Now push it over its neighbour.
        let err = update_chapter(
            &pool,
            "chapter_a",
            &ChapterEdit {
                title: None,
                started_at: None,
                ended_at: Some(chrono::NaiveDate::from_ymd_opt(2014, 1, 1).unwrap()),
                started_precision: None,
                ended_precision: None,
                changepoint: None,
                summary: None,
            },
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(err.contains("on top of another one"), "{err}");
    }

    fn band(title: &str, start: i32, end: Option<i32>) -> ChapterInput {
        let jan1 = |y| chrono::NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
        ChapterInput {
            title: title.into(),
            started_at: jan1(start),
            started_precision: "year".into(),
            ended_at: end.map(jan1),
            ended_precision: end.map(|_| "year".into()),
        }
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_drawn_timeline_replaces_the_whole_list(pool: PgPool) {
        let first = replace_chapters(
            &pool,
            &[band("Childhood", 1990, Some(2002)), band("School", 2002, None)],
        )
        .await
        .unwrap();
        assert_eq!(first.len(), 2);
        assert!(first[1].is_current && first[1].ended_precision.is_none());

        // Re-saving from the editor is the whole list again, not an append.
        let second = replace_chapters(
            &pool,
            &[
                band("Childhood", 1990, Some(2002)),
                band("School", 2002, Some(2008)),
                band(" First job ", 2008, None),
            ],
        )
        .await
        .unwrap();
        assert_eq!(second.len(), 3);
        assert_eq!(second[2].title.as_deref(), Some("First job"), "names are trimmed");
        assert_eq!(first[0].id, second[0].id, "an unchanged band keeps its id");
        assert_eq!(second[1].ended_precision.as_deref(), Some("year"));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_timeline_with_a_gap_or_a_blank_name_is_refused_whole(pool: PgPool) {
        let gap = replace_chapters(
            &pool,
            &[band("Childhood", 1990, Some(2000)), band("School", 2002, None)],
        )
        .await
        .unwrap_err();
        assert!(matches!(gap, Error::InvalidInput(_)), "{gap}");

        let blank = replace_chapters(&pool, &[band("  ", 1990, None)]).await.unwrap_err();
        assert!(blank.to_string().contains("needs a name"), "{blank}");

        let backward = replace_chapters(
            &pool,
            &[band("School", 2002, Some(1990)), band("Childhood", 1990, None)],
        )
        .await
        .unwrap_err();
        assert!(matches!(backward, Error::InvalidInput(_)), "{backward}");

        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_chapters")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "nothing is written when any band is wrong");
    }

    /// Once the interview has written the person's words into a chapter, the
    /// drawing no longer owns the table: replacing would delete those words.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn chapters_with_their_words_are_not_replaced(pool: PgPool) {
        seed(&pool).await;
        sqlx::query("UPDATE wiki_chapters SET summary = 'We moved twice' WHERE id = 'chapter_a'")
            .execute(&pool)
            .await
            .unwrap();
        let err = replace_chapters(&pool, &[band("Childhood", 1990, None)])
            .await
            .unwrap_err();
        assert!(matches!(err, Error::InvalidInput(_)), "{err}");
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_chapters")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 2, "the interview's chapters stand");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn deleting_a_chapter_unnames_the_time_rather_than_removing_it(pool: PgPool) {
        seed(&pool).await;
        let gone = delete_chapter(&pool, "chapter_a").await.unwrap();
        assert_eq!(gone.kind, "unknown");
        assert!(gone.title.is_none());
        assert_eq!(
            gone.started_at,
            chrono::NaiveDate::from_ymd_opt(2001, 6, 10).unwrap(),
            "the years are still accounted for — the partition stays gapless by \
             materialising the hole, exactly as the day rung does"
        );
        assert!(
            delete_chapter(&pool, "chapter_a").await.is_err(),
            "an unnamed stretch has nothing left to remove"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_document_and_rules() {
        let (doc, rules) = split_draft(
            "## Where I have been\nBoston.\n---RULES---\n- never suggest bars\n- do not mention my father",
        );
        assert_eq!(doc, "## Where I have been\nBoston.");
        assert_eq!(rules, vec!["never suggest bars", "do not mention my father"]);
    }

    #[test]
    fn a_missing_sentinel_keeps_the_document_and_proposes_nothing() {
        let (doc, rules) = split_draft("## Where I have been\nBoston.");
        assert_eq!(doc, "## Where I have been\nBoston.");
        assert!(rules.is_empty());
    }

    #[test]
    fn no_rules_asked_for_means_no_rules_proposed() {
        // Silence here must stay silence. Someone who wrote about a loss and
        // asked for nothing has not asked for a rule, and manufacturing one
        // would put words in their mouth that then govern the assistant.
        let (doc, rules) = split_draft("Doc.\n---RULES---\n");
        assert_eq!(doc, "Doc.");
        assert!(rules.is_empty());
    }

    #[test]
    fn a_legacy_core_sentinel_stays_out_of_the_rules() {
        // A model reproducing the OLD three-part contract must not leak the
        // abridgement into the document's rules; the stray section simply
        // rides along in the document, where the person can see and delete it.
        let (_, rules) = split_draft("Doc.\n---CORE---\nShort.\n---RULES---\n- one rule");
        assert_eq!(rules, vec!["one rule"]);
    }

    fn ch(title: Option<&str>, start: i32, end: Option<i32>) -> ExtractedChapter {
        ExtractedChapter {
            title: title.map(str::to_string),
            start_year: start,
            start_month: None,
            end_year: end,
            end_month: None,
            changepoint: None,
            summary: None,
        }
    }

    fn chm(title: &str, start: (i32, u32), end: Option<(i32, u32)>) -> ExtractedChapter {
        ExtractedChapter {
            title: Some(title.to_string()),
            start_year: start.0,
            start_month: Some(start.1),
            end_year: end.map(|e| e.0),
            end_month: end.map(|e| e.1),
            changepoint: None,
            summary: None,
        }
    }

    /// A list given in months: two eras begin in 2015 and one begins in 2017,
    /// the month another ends. The year-keyed dedup kept one per year and threw
    /// the rest away silently.
    #[test]
    fn several_eras_in_one_year_all_survive_when_months_are_given() {
        let planned = plan_chapters(vec![
            chm("boatyard", (2014, 3), Some((2015, 5))),
            chm("the move", (2015, 6), None),
            chm("new job", (2015, 10), Some((2017, 2))),
            chm("studio", (2017, 2), None),
        ]);
        let titles: Vec<_> = planned.iter().map(|c| c.title.as_deref().unwrap()).collect();
        assert_eq!(titles, vec!["boatyard", "the move", "new job", "studio"]);
        assert_eq!(planned[0].started_precision, "month");
        assert_eq!(planned[0].ended_at, Some(planned[1].started_at), "chained, not the given end");
        assert_eq!(planned[0].ended_precision, Some("month"));
        assert_eq!(planned[3].ended_at, None);
    }

    /// A bare year keeps year precision, so the page can say "2008" and not
    /// "January 2008" — the precision the person did not give is not invented.
    #[test]
    fn a_bare_year_stays_year_precision() {
        let planned = plan_chapters(vec![ch(Some("college"), 2005, Some(2008))]);
        assert_eq!(planned[0].started_precision, "year");
        assert_eq!(planned[0].ended_precision, Some("year"));
    }

    fn drawn(id: &str, title: &str, start: i32) -> ChapterRow {
        ChapterRow {
            id: id.into(),
            kind: "chapter".into(),
            title: Some(title.into()),
            started_at: chrono::NaiveDate::from_ymd_opt(start, 1, 1).unwrap(),
            ended_at: None,
            is_current: false,
            started_precision: "year".into(),
            ended_precision: None,
            changepoint: None,
            summary: None,
        }
    }

    fn said(title: Option<&str>, start: i32, changepoint: &str) -> ExtractedChapter {
        ExtractedChapter {
            changepoint: Some(changepoint.into()),
            ..ch(title, start, None)
        }
    }

    /// Drawing first used to leave every chapter without its words: the
    /// interview's pass saw rows and returned. The words now land on the
    /// chapters as drawn, by name, else by the year it starts.
    #[test]
    fn the_interview_fills_the_chapters_that_were_drawn() {
        let rows = [
            drawn("a", "Childhood", 1991),
            drawn("b", "The city years", 2004),
            drawn("c", "Tallinn", 2010),
        ];
        let out = words_for_drawn(
            &rows,
            &[
                said(Some("childhood"), 1991, "we moved"),
                said(Some("Tallinn, finally"), 2010, "the job ended"),
                ch(Some("The  city years"), 2004, None),
            ],
        );
        assert_eq!(
            out,
            vec![
                ("a".into(), Some("we moved".into()), None),
                ("c".into(), Some("the job ended".into()), None),
            ],
            "a name matches across case and spacing, a renamed one by its year, and a chapter with nothing said is left alone"
        );
    }

    /// An exact name is never stolen by another drawn chapter's year match.
    #[test]
    fn a_name_match_wins_over_a_year_match() {
        let rows = [drawn("a", "School", 2002), drawn("b", "Leaving", 2002)];
        let out = words_for_drawn(&rows, &[said(Some("Leaving"), 2002, "I left")]);
        assert_eq!(out, vec![("b".into(), Some("I left".into()), None)]);
    }

    #[test]
    fn the_part_marker_never_reaches_the_drafter() {
        assert_eq!(without_part_marker("What ended it?\n\n<!-- part: 1 -->"), "What ended it?");
        assert_eq!(without_part_marker("What ended it?"), "What ended it?");
        assert_eq!(without_part_marker("<!-- a note --> kept"), "<!-- a note --> kept");
    }

    #[test]
    fn a_fenced_or_narrated_array_is_still_read() {
        assert_eq!(json_array_in("```json\n[1, 2]\n```"), "[1, 2]");
        assert_eq!(json_array_in("Here are the chapters: [] and that's all."), "[]");
        assert_eq!(json_array_in("no array here"), "no array here");
    }

    fn req(covered: &[u8], words: &str, early: bool) -> CloseRequest {
        CloseRequest {
            territories_covered: covered.to_vec(),
            their_words: words.into(),
            close_early_confirmed: early,
        }
    }

    /// THE regression: one territory covered, no words from the person
    /// asking, one reply in — refused, and the refusal names what is missing.
    #[test]
    fn a_close_after_the_first_territory_is_refused() {
        let err = close_gate(&req(&[1], "ok that covers it", false), 4).unwrap_err();
        assert!(err.contains("2, 3, 4, 5, 6"), "{err}");
        assert!(close_gate(&req(&[1], "ok that covers it", false), 1).is_err());
    }

    #[test]
    fn six_covered_with_their_yes_closes() {
        assert!(close_gate(&req(&[1, 2, 3, 4, 5, 6], "yes, write it up", false), 12).is_ok());
    }

    #[test]
    fn an_early_close_needs_their_confirmed_yes_and_their_words() {
        assert!(close_gate(&req(&[1, 2], "I'm done, close it", true), 5).is_ok());
        assert!(close_gate(&req(&[1, 2], "", true), 5).is_err(), "no words, no close");
        assert!(close_gate(&req(&[1, 2], "I'm done", false), 5).is_err(), "unconfirmed");
    }

    #[test]
    fn junk_territory_numbers_do_not_count_as_coverage() {
        assert!(close_gate(&req(&[1, 2, 3, 4, 5, 9], "yes", false), 12).is_err());
    }

    /// The partition promise: every era's end is the next era's start, so the
    /// '[)' ranges tile with no gap and no overlap regardless of what end
    /// years the model reported for the middle eras.
    #[test]
    fn chapters_chain_gaplessly() {
        let planned = plan_chapters(vec![
            ch(Some("college"), 2005, Some(2008)), // deliberately wrong end
            ch(Some("growing up"), 1990, Some(2007)),
            ch(Some("the startup years"), 2021, None),
        ]);
        assert_eq!(planned.len(), 3);
        assert_eq!(planned[0].title.as_deref(), Some("growing up"));
        assert_eq!(planned[0].ended_at, Some(planned[1].started_at));
        assert_eq!(planned[1].ended_at, Some(planned[2].started_at));
        assert_eq!(planned[2].ended_at, None, "last era with no end is still running");
    }

    /// The last era keeps a person-given end only when it is after its start;
    /// a degenerate or missing end means the chapter is current.
    #[test]
    fn a_closed_final_chapter_keeps_its_end() {
        let planned = plan_chapters(vec![ch(Some("abroad"), 2012, Some(2014))]);
        assert_eq!(planned[0].ended_at, chrono::NaiveDate::from_ymd_opt(2014, 1, 1));
        let degenerate = plan_chapters(vec![ch(Some("abroad"), 2012, Some(2012))]);
        assert_eq!(degenerate[0].ended_at, None);
    }

    /// An unnamed stretch is still part of the shape of a life: it stays in
    /// the partition as kind='unknown' with no title — never an invented one.
    #[test]
    fn an_unnamed_stretch_becomes_unknown() {
        let planned = plan_chapters(vec![ch(None, 2010, None), ch(Some("  "), 2015, None)]);
        assert!(planned.iter().all(|c| c.kind == "unknown" && c.title.is_none()));
    }

    /// Junk years and duplicate starts are dropped rather than inserted — a
    /// row the no-overlap constraint would refuse must never abort the whole
    /// set of good ones.
    #[test]
    fn junk_and_duplicate_starts_are_dropped() {
        let planned = plan_chapters(vec![
            ch(Some("real"), 2000, None),
            ch(Some("twin"), 2000, None),
            ch(Some("junk"), 12, None),
        ]);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].title.as_deref(), Some("real"));
    }
}
