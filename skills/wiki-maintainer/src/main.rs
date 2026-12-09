//! wiki_maintainer: chooses which article the agent phase writes on this run.
//!
//! See `agents/build/wiki-maintainer.md`.
//!
//! This subprocess does not write prose. It answers one question, which
//! article to write or revise on this run, and hands that to the AGENT phase,
//! which holds the live document layer and does the writing. A skill
//! subprocess has a bare pool and no `YjsState`, so an article edit made here
//! would be discarded by the next CRDT save.
//!
//! What a run takes, in order:
//!
//! 1. A request from a Write button: a first article, or a project's story.
//! 2. An article someone asked to update: update now, or an accepted note.
//! 3. On a scheduled run, which comes every 15 minutes of the night, the
//!    night's queue. The first scheduled run of a night asks the judge which
//!    articles are worth writing (`wiki_maintainer::night`) and queues its
//!    picks; each run then takes the top one. A pick is a revision, a
//!    project's story, or a first article for a subject that cleared its bar.

use anyhow::Result;
use virtues::api::wiki_maintainer::{self as wm, night, project_story, DueArticle};
use virtues_helpers::{output, read_input};

/// The night is judged once. A scheduled run judges when the last judging is
/// older than this, which only the first run of each night finds.
const JUDGE_AGAIN_HOURS: i64 = 12;

/// How many asked-for articles one run looks through for one to write.
const ASKED_PER_RUN: i64 = 5;

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let input = read_input()?;
    let pool = virtues_helpers::connect_from_env("virtues-action-wiki_maintainer").await?;

    // A request from a Write button comes first: the owner pressed it and is
    // waiting. The request is marked handed over as it is taken, so a run
    // that fails does not take it again; pressing Write again asks again.
    let request = wm::take_request(&pool).await?;
    // A project's story is written from the records filed in it, each with a
    // mark, which the story's own hand-over prints. A project with nothing new
    // to write about leaves the run to what follows.
    if let Some(req) = request.as_ref().filter(|r| r.subject_type == "project") {
        let why = "The owner pressed the button that asks for this story.";
        if let Some(handed) = project_story::hand_over(&pool, &req.subject_id, Some(why)).await? {
            output(&handed, &input.config)?;
            return Ok(());
        }
    }
    if let Some(req) = request.filter(|r| r.subject_type != "project") {
        let why = "The owner pressed the button that asks for this article.";
        let handed = first_write(&pool, &req.subject_type, &req.subject_id, why).await?;
        output(&handed, &input.config)?;
        return Ok(());
    }

    for article in wm::due_articles(&pool, ASKED_PER_RUN).await? {
        let why = "The owner asked for this article to be brought up to date, or accepted a note on it.";
        if let Some(handed) = article_handover(&pool, &article, why, true).await? {
            output(&handed, &input.config)?;
            return Ok(());
        }
    }

    // A run someone started by hand takes requests only. The night's queue
    // belongs to the schedule, so its cap holds.
    if !matches!(input.trigger.as_deref(), None | Some("cron")) {
        output("Nothing was asked for.", &input.config)?;
        return Ok(());
    }

    let mut config = input.config.clone();
    let judged_at = config
        .get("judged_at")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
    let now = chrono::Utc::now();
    if judged_at.is_none_or(|t| now.signed_duration_since(t) > chrono::Duration::hours(JUDGE_AGAIN_HOURS)) {
        let judged = night::judge_night(&pool, |prompt| {
            let pool = pool.clone();
            async move { night::ask_lite(&pool, prompt).await }
        })
        .await?;
        tracing::info!(
            candidates = judged.candidates,
            picked = judged.picked,
            queued = judged.queued,
            calls = judged.calls,
            "wiki maintainer: the night is judged"
        );
        if !config.is_object() {
            config = serde_json::json!({});
        }
        config["judged_at"] = serde_json::Value::String(now.to_rfc3339());
    }

    while let Some(queued) = night::take_queued(&pool).await? {
        let handed = if queued.subject_type == "project" {
            project_story::hand_over(&pool, &queued.subject_id, Some(&queued.reason)).await?
        } else if let Some(measure) = queued.look_measure {
            // A subject nominated for its first article. Its look is stored
            // before the agent runs, so a write that fails is not nominated
            // again until its count doubles.
            night::record_look(&pool, &queued.subject_type, &queued.subject_id, measure).await?;
            let exists = virtues::api::wiki_articles::get_article(&pool, &queued.subject_type, &queued.subject_id)
                .await?
                .is_some();
            if exists {
                None
            } else {
                Some(first_write(&pool, &queued.subject_type, &queued.subject_id, &queued.reason).await?)
            }
        } else {
            // The owner may have started editing it, or switched it off,
            // since it was judged.
            match wm::eligible_article(&pool, &queued.subject_type, &queued.subject_id).await? {
                Some(article) => article_handover(&pool, &article, &queued.reason, false).await?,
                None => None,
            }
        };
        if let Some(handed) = handed {
            output(&handed, &config)?;
            return Ok(());
        }
    }

    output("Nothing is due tonight.", &config)?;
    Ok(())
}

/// Hand one article to the agent phase, with `why` it was woken. None when
/// there is nothing to write.
///
/// The look is stored BEFORE the agent runs (`record_pass`), so a revision
/// that fails is not taken up again until its evidence moves. When `asked`,
/// an article whose evidence has not moved since its last look is passed
/// over: an update asked for with nothing new would only reword it.
async fn article_handover(pool: &sqlx::PgPool, article: &DueArticle, why: &str, asked: bool) -> Result<Option<String>> {
    let fingerprint = wm::evidence_fingerprint(pool, article).await?;
    let unmoved = article.input_fingerprint.as_deref() == Some(fingerprint.as_str());
    wm::record_pass(pool, &article.id, &fingerprint, None).await?;

    // A project's story has its own hand-over, with the records it may rest on.
    if article.subject_type == "project" {
        return Ok(project_story::hand_over(pool, &article.subject_id, Some(why)).await?);
    }
    if asked && unmoved {
        return Ok(None);
    }

    // The current text goes in the hand-over, not just the ids: the agent has
    // no page id and no way to guess one.
    let current: String = sqlx::query_scalar("SELECT coalesce(content, '') FROM app_pages WHERE id = $1")
        .bind(&article.page_id)
        .fetch_one(pool)
        .await?;

    // What changed, not just that something did, so research is the agent's
    // option rather than its only way to find out why it was woken.
    let changed = changed_since(pool, &article.subject_type, &article.subject_id).await?;

    // A FIRST WRITE is not a revision. `machine_text` is NULL when the record
    // has never written this article, a thing seeded with the owner's one
    // sentence, say. Told to "revise", the editor compares the evidence
    // against that sentence, finds it already said, and declines.
    let task = if article.machine_text.is_none() {
        "WRITE this article for the first time. The record has never written it: \
         what follows is the owner's own seeding text, which is theirs to keep \
         and not an article. Research the subject and write the piece, unless \
         its brief says a page like this one stays empty."
    } else {
        "REVISE this article. Change what the new evidence actually changes and \
         leave every sentence that is still true exactly as it is."
    };

    // The marker the first write's dossier carries; the entity brief says
    // how an animal's article differs.
    let animal = article.subject_type == "person"
        && sqlx::query_scalar::<_, bool>("SELECT is_animal FROM wiki_people WHERE id = $1")
            .bind(&article.subject_id)
            .fetch_optional(pool)
            .await?
            // absent-ok: a subject with no person row is not an animal.
            .unwrap_or(false);
    let facts = if animal { "FACTS: An animal, not a person.\n\n" } else { "" };

    let run = format!(
        "{task}\n\nsubject_type={} subject_id={}\n\n{facts}\
         WHY YOU WERE WOKEN: {why}\n\n\
         WHAT THE RECORD HAS:\n{changed}\n\n\
         THE PAGE AS IT STANDS — pass the whole finished text to \
         `revise_article`:\n\n{current}",
        article.subject_type, article.subject_id
    );
    // The rules lead: the agent phase's own prompt carries none of them.
    Ok(Some(wm::handover(pool, &article.subject_type, &run).await?))
}

/// Hand over a subject's FIRST article, one with no page yet: a person,
/// place or organization with its dossier, or a year with its written-up
/// days. `why` is the reason it was woken: a button press, or the judge's
/// sentence.
async fn first_write(pool: &sqlx::PgPool, subject_type: &str, subject_id: &str, why: &str) -> Result<String> {
    let material = if subject_type == "year" {
        changed_since(pool, subject_type, subject_id).await?
    } else {
        virtues::api::entity_article_gen::dossier(pool, subject_type, subject_id).await?
    };
    let run = format!(
        "WRITE this article for the first time. The subject has no page yet: \
         `revise_article` makes the page when you call it with the whole \
         article.\n\n\
         Everything the record has on this subject is gathered below. Write \
         the article from this. Look something up only when a sentence you \
         want to write needs a detail that is not here, ask for all of those \
         lookups in one turn, and then write. Most first writes need no \
         lookups at all.\n\n\
         subject_type={subject_type} subject_id={subject_id}\n\n\
         WHY YOU WERE WOKEN: {why}\n\n\
         WHAT THE RECORD HAS:\n{material}"
    );
    Ok(wm::handover(pool, subject_type, &run).await?)
}

/// What is new beneath a subject since its article was last written.
///
/// Each rung rests on a different thing, so each is handed a different thing.
/// A year rests on its days, and the days written up ARE the change, at one
/// query. A chapter rests on the years inside it, not their days. An entity
/// rests on records that reference it, and those are better searched than
/// dumped, so it gets a count and goes looking if it wants detail. No record
/// points at a thing, so it is handed nothing and searches.
async fn changed_since(pool: &sqlx::PgPool, subject_type: &str, subject_id: &str) -> Result<String> {
    if subject_type == "object" {
        // No record references a thing, so there is nothing to hand over, and
        // saying "new records reference this" would be false.
        return Ok("Nothing is gathered for a thing. Its material is wherever the \
                   record happens to keep it, so searching IS the work here."
            .to_string());
    }
    if subject_type == "chapter" {
        return chapter_handover(pool, subject_id).await;
    }
    if subject_type != "year" {
        return Ok("New records reference this subject. Search for them.".to_string());
    }
    let Some(year) = subject_id
        .strip_prefix("year_")
        .and_then(|y| y.parse::<i32>().ok())
    else {
        return Ok(String::new());
    };

    let days = virtues::api::years::days_of(pool, year).await?;
    let lines: Vec<String> = days
        .iter()
        .filter(|d| d.narrated && d.lede.is_some())
        .map(|d| format!("- {} — {}", d.date, d.lede.clone().unwrap_or_default()))
        .collect();
    if lines.is_empty() {
        return Ok("Nothing is written up for this year yet.".to_string());
    }
    Ok(format!(
        "Every written-up day of {year}, with its opening line. Compare them \
         against the article. A day the article lacks matters only if it changes a \
         thread; the article does not retell days.\n{}",
        lines.join("\n")
    ))
}

/// A chapter's era, handed over one year at a time.
///
/// **Years, not days.** A chapter can span a decade, and its days would be
/// four thousand lines of hand-over for a page whose whole job is to say what
/// a year cannot. The level directly beneath a chapter is the year, so that is
/// the level it is given.
///
/// Their own three fields ride along. The title, summary and changepoint are
/// the spine of a chapter article, and an agent that has to go looking for
/// them spends its budget re-finding what the caller already had — the same
/// mistake the first year revision made.
async fn chapter_handover(pool: &sqlx::PgPool, chapter_id: &str) -> Result<String> {
    use sqlx::Row;

    let ch = sqlx::query(
        "SELECT title, summary, changepoint, started_at, ended_at, kind \
         FROM wiki_chapters WHERE id = $1",
    )
    .bind(chapter_id)
    .fetch_optional(pool)
    .await?;
    let Some(ch) = ch else {
        return Ok(String::new());
    };

    let title: Option<String> = ch.try_get("title")?;
    let summary: Option<String> = ch.try_get("summary")?;
    let changepoint: Option<String> = ch.try_get("changepoint")?;
    let started_at: chrono::NaiveDate = ch.try_get("started_at")?;
    let ended_at: Option<chrono::NaiveDate> = ch.try_get("ended_at")?;
    let kind: String = ch.try_get("kind")?;

    let mut out = String::new();
    out.push_str("THEIRS — the era as they drew it. These are not yours to revise:\n");
    match (&title, kind.as_str()) {
        (Some(t), _) => out.push_str(&format!("- they call it: {t}\n")),
        (None, "unknown") => out.push_str(
            "- they left this stretch unnamed, and that is an answer. Do not \
             supply the name they withheld.\n",
        ),
        _ => {}
    }
    out.push_str(&match ended_at {
        Some(e) => format!("- {started_at} to {e}\n"),
        None => format!("- {started_at} to now; this era has not ended\n"),
    });
    if let Some(s) = summary.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("- their sentence about it: {}\n", s.trim()));
    }
    if let Some(c) = changepoint.as_deref().filter(|c| !c.trim().is_empty()) {
        out.push_str(&format!("- what ended it, in their words: {}\n", c.trim()));
    }

    // One row per year of the era: how much of it is written up, and the year
    // article's own opening line where one exists. `ended_at IS NULL` is the
    // running chapter and means "through today".
    let rows = sqlx::query(&format!(
        r#"
        WITH span AS (SELECT started_at, ended_at FROM wiki_chapters WHERE id = $1),
             yrs AS (
               SELECT EXTRACT(YEAR FROM d.date)::int AS y,
                      count(*) FILTER (WHERE d.narrated_at IS NOT NULL) AS narrated
               FROM wiki_days d, span s
               WHERE d.date >= s.started_at
                 AND (s.ended_at IS NULL OR d.date < s.ended_at)
               GROUP BY 1
             )
        SELECT yrs.y, yrs.narrated, wy.title AS year_title, {lede} AS lede
        FROM yrs
        LEFT JOIN wiki_years wy ON wy.id = 'year_' || yrs.y
        LEFT JOIN wiki_articles a
               ON a.subject_type = 'year' AND a.subject_id = 'year_' || yrs.y
        LEFT JOIN app_pages p ON p.id = a.page_id
        ORDER BY yrs.y
        "#,
        lede = virtues::api::wiki_maintainer::lede_sql("p.content")
    ))
    .bind(chapter_id)
    .fetch_all(pool)
    .await?;

    if rows.is_empty() {
        out.push_str(
            "\nTHE RECORD HAS NOTHING INSIDE THIS ERA. It happened before the box \
             existed, or nothing was collected. Their fields above are the whole \
             article; do not invent the rest of it.",
        );
        return Ok(out);
    }

    out.push_str(
        "\nTHE YEARS INSIDE IT, each with what is written up and the year \
         article's opening line. Start here, then go looking for what runs \
         ACROSS them — a thread confined to one of these years belongs on that \
         year's page, not this one:\n",
    );
    for r in &rows {
        let y: i32 = r.try_get("y")?;
        let narrated: i64 = r.try_get("narrated")?;
        let year_title: Option<String> = r.try_get("year_title")?;
        let lede: Option<String> = r.try_get("lede")?;
        out.push_str(&format!("- {y}"));
        if let Some(t) = year_title.as_deref().filter(|t| !t.trim().is_empty()) {
            out.push_str(&format!(" \"{}\"", t.trim()));
        }
        out.push_str(&format!(" — {narrated} days written up"));
        match lede.as_deref().filter(|l| !l.trim().is_empty()) {
            Some(l) => out.push_str(&format!("; the year's article opens: {}\n", l.trim())),
            None => out.push_str("; no year article yet\n"),
        }
    }
    Ok(out)
}
