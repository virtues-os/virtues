//! A project's story: the brief the editor writes it under, what one run is
//! handed, and the checks a story passes before it can be kept.
//!
//! A story is the written account of a project, on its page: an abstract of a
//! few sentences, then sections, each sentence resting on a record filed in
//! the project (agents/plan/project-story-plan.md). The editor is given the
//! project and its records with a mark on each (`r1`, `r2`, in the order
//! handed over), and ends every sentence with the marks of the records it
//! rests on.
//!
//! The parts, in the order a run uses them: the project's records
//! ([`gather`]), the prompt ([`system_prompt`]), the run's material
//! ([`run_task`]), reading the reply ([`read_reply`]), checking it
//! ([`check_story`]), and keeping it as the project's article
//! ([`first_write`]). A mark is a position in one run's list, so a kept
//! story has each mark turned into a link to its record ([`with_sources`]).
//!
//! The page reads a story with [`read`] and asks for one with
//! [`write_now`] (`GET` and `POST /api/projects/:id/story`). Nothing calls
//! [`first_write`] on a schedule yet, and nothing revises a story.
//!
//! Three of the brief's rules are checked in code as well, because a model
//! weighs a prompt rule against its other rules and cannot weigh a refusal:
//! a sentence with no mark, a mark that was not handed over, and a sentence
//! that rests on recordings alone (a recording does not say who spoke).

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::Serialize;
use sqlx::{PgPool, Row};
use virtues_registry::models::ModelSlot;

use super::{sentences, with_brief};
use crate::error::{Error, Result};

/// The brief for a project's story. Compiled in, so the file that is
/// reviewed is the text that runs.
pub const PROJECT_BRIEF: &str = include_str!("../../../prompts/wiki/project.md");

/// What the editor replies when a run gives the story nothing.
pub const NOTHING: &str = "nothing to write";

/// The kind of a recorded conversation, as a record's `kind` says it.
pub const RECORDING: &str = "recording";

/// The line that ends the story in a reply. The editor's one-line account of
/// what it changed follows it, so that account never lands in the story.
const SUMMARY_RULE: &str = "=====";

/// The project, as a run describes it to the editor.
#[derive(Debug, Clone)]
pub struct StoryProject {
    pub name: String,
    pub goal: Option<String>,
    pub ends_on: Option<NaiveDate>,
    /// What belongs in the project (`app_projects.instructions`).
    pub note: Option<String>,
}

/// One record filed in the project, as a run shows it to the editor.
#[derive(Debug, Clone)]
pub struct StoryRecord {
    pub date: NaiveDate,
    /// What it is, in the words the brief uses: "email", "calendar event",
    /// "conversation in messages", [`RECORDING`].
    pub kind: String,
    /// Who it is with or from, when the record says. Empty when it does not.
    pub who: String,
    /// A few lines of its own words.
    pub words: String,
}

/// The editor's system prompt for a project's story: the constitution, the
/// project brief, and the person's standing rules.
pub fn system_prompt(rules: &[String]) -> String {
    with_brief(PROJECT_BRIEF, rules)
}

/// The mark of the record at `index` in the list a run hands over.
pub fn mark(index: usize) -> String {
    format!("r{}", index + 1)
}

/// What one run hands the editor.
///
/// `records` is every record filed in the project, oldest first. On a first
/// write (`standing` is None) all of them are shown. On a revision the story
/// as it stands is shown with only the records from `since` on: the marks in
/// the story point at the earlier ones, and showing those again would invite
/// a rewrite of sections that stand.
pub fn run_task(
    project: &StoryProject,
    records: &[StoryRecord],
    standing: Option<(&str, usize)>,
    today: NaiveDate,
) -> String {
    let mut t = format!("Today is {today}.\n\nProject: {}\n", project.name);
    t.push_str(&format!("Goal: {}\n", project.goal.as_deref().unwrap_or("none")));
    match project.ends_on {
        Some(day) => t.push_str(&format!("Ends on: {day}\n")),
        None => t.push_str("Ends on: none\n"),
    }
    if let Some(note) = project.note.as_deref().filter(|n| !n.trim().is_empty()) {
        t.push_str(&format!("What belongs: {}\n", note.trim()));
    }
    let from = match standing {
        None => {
            t.push_str(
                "\nThis is a FIRST WRITE. The project has no story yet.\n\n\
                 Records filed in the project, oldest first:\n\n",
            );
            0
        }
        Some((story, since)) => {
            t.push_str(&format!(
                "\nThis is a REVISION. The story as it stands:\n\n<story>\n{}\n</story>\n\n\
                 Records that came in since, oldest first:\n\n",
                story.trim()
            ));
            since
        }
    };
    for (i, r) in records.iter().enumerate().skip(from) {
        let who = if r.who.trim().is_empty() { String::new() } else { format!(" · {}", r.who.trim()) };
        t.push_str(&format!(
            "[{}] {} · {}{who}\n    {}\n",
            mark(i),
            r.date,
            r.kind,
            r.words.split_whitespace().collect::<Vec<_>>().join(" ")
        ));
    }
    t.push_str(&format!(
        "\nReply with the whole story as it should now read, or with `{NOTHING}`. After the \
         story put a line holding only `{SUMMARY_RULE}`, then your one-line summary of what \
         you changed.\n"
    ));
    t
}

/// What the editor answered.
#[derive(Debug, Clone, PartialEq)]
pub enum StoryReply {
    /// The run gives the story nothing, and it stays as it is.
    Nothing,
    Story {
        text: String,
        /// The editor's line on what it changed, when it gave one.
        summary: Option<String>,
    },
}

/// Read a reply: the story, and the summary after the rule when there is one.
pub fn read_reply(reply: &str) -> StoryReply {
    let (text, summary) = match reply.split_once(SUMMARY_RULE) {
        Some((text, summary)) => (text, Some(summary)),
        None => (reply, None),
    };
    let text = text.trim();
    let plain = text.trim_matches(|c: char| c == '`' || c == '.' || c.is_whitespace());
    if plain.is_empty() || plain.eq_ignore_ascii_case(NOTHING) {
        return StoryReply::Nothing;
    }
    StoryReply::Story {
        text: text.to_string(),
        summary: summary
            .map(|s| s.trim_matches(|c: char| c == '=' || c.is_whitespace()).to_string())
            .filter(|s| !s.is_empty()),
    }
}

/// Why a story cannot be kept as written.
#[derive(Debug, Clone, PartialEq)]
pub enum StoryFault {
    /// A sentence names no record.
    NoMark(String),
    /// A mark that was not handed over.
    UnknownMark(String),
    /// A sentence rests on recordings alone.
    OnlyRecordings(String),
}

impl std::fmt::Display for StoryFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoryFault::NoMark(s) => write!(f, "This sentence names no record: \"{s}\""),
            StoryFault::UnknownMark(m) => write!(f, "The mark [{m}] is not one of the records you were given."),
            StoryFault::OnlyRecordings(s) => {
                write!(f, "This sentence rests on a recording alone, which does not say who spoke: \"{s}\"")
            }
        }
    }
}

/// The story's prose, sentence by sentence, headings left out.
///
/// The editor's splitter ([`sentences`]) does not end a sentence at a period
/// that follows a bracket, which is where every sentence here ends
/// (`… on March 3 [r1].`). So each mark is swapped for a plain word while the
/// text is split, and put back after.
pub fn story_sentences(story: &str) -> Vec<String> {
    let prose: String = story
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let mut lifted = prose.clone();
    let marks: Vec<String> = marks_in(&prose).iter().map(|m| (*m).to_string()).collect();
    for m in &marks {
        lifted = lifted.replace(&format!("[{m}]"), &lifted_word(m));
    }
    lifted
        .split("\n\n")
        .flat_map(sentences)
        .map(|mut sentence| {
            for m in &marks {
                sentence = sentence.replace(&lifted_word(m), &format!("[{m}]"));
            }
            sentence
        })
        .collect()
}

/// The word that stands in for a mark while a story is split into sentences.
fn lifted_word(mark: &str) -> String {
    format!("QMARK{}Q", &mark[1..])
}

/// The section headings of a story, in order.
pub fn sections(story: &str) -> Vec<&str> {
    story.lines().filter_map(|line| line.strip_prefix("## ")).map(str::trim).collect()
}

/// The marks in a piece of text, as written (`r7`), in order.
pub fn marks_in(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("[r") {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else { break };
        let mark = &after[..close];
        if mark.len() > 1 && mark[1..].chars().all(|c| c.is_ascii_digit()) {
            out.push(mark);
        }
        rest = &after[close + 1..];
    }
    out
}

/// The position in the run's list of the record a mark names.
fn index_of(mark: &str, records: usize) -> Option<usize> {
    let n: usize = mark.strip_prefix('r')?.parse().ok()?;
    (1..=records).contains(&n).then(|| n - 1)
}

/// What is wrong with a story, checked against the records its run was
/// handed. Empty when it can be kept.
pub fn check_story(story: &str, records: &[StoryRecord]) -> Vec<StoryFault> {
    let mut faults = Vec::new();
    for sentence in story_sentences(story) {
        let marks = marks_in(&sentence);
        if marks.is_empty() {
            faults.push(StoryFault::NoMark(sentence));
            continue;
        }
        let mut known = Vec::new();
        for m in &marks {
            match index_of(m, records.len()) {
                Some(i) => known.push(i),
                None => faults.push(StoryFault::UnknownMark((*m).to_string())),
            }
        }
        if !known.is_empty() && known.iter().all(|&i| records[i].kind == RECORDING) {
            faults.push(StoryFault::OnlyRecordings(sentence));
        }
    }
    faults
}

// ── A project's records, for a run ───────────────────────────────────────────

/// The spend tag of a story's model calls.
pub const FEATURE: &str = "project_story";

/// The label of a link from a sentence to a record it rests on.
pub const SOURCE_LABEL: &str = "source";

/// The most of a record's own words a run is shown, in characters.
const WORDS_MAX: usize = 900;

/// One record filed in a project, with the page it opens on.
#[derive(Debug, Clone)]
pub struct Gathered {
    pub record: StoryRecord,
    pub url: String,
}

/// What a record's table is called in a run, and the query that reads its
/// title, who it is from, its words and its day. `$1` is the ids and `$2`
/// the person's time zone. An all-day event is stored at midnight UTC of
/// its date, so its day is read in UTC.
fn reader(table: &str) -> Option<(&'static str, &'static str)> {
    Some(match table {
        "data_message_session" => (
            "conversation in messages",
            "SELECT id, title, NULL::text AS who, \
                    concat_ws(' ', NULLIF(btrim(summary), ''), 'In its words: ' || left(content, 600)) AS words, \
                    (started_at AT TIME ZONE $2)::date AS day \
               FROM data_message_session WHERE id = ANY($1)",
        ),
        "data_email_session" => (
            "email",
            "SELECT id, COALESCE(title, subject) AS title, \
                    CASE WHEN is_automated THEN 'automated' END AS who, \
                    concat_ws(' ', NULLIF(btrim(summary), ''), 'In its words: ' || left(content, 600)) AS words, \
                    (started_at AT TIME ZONE $2)::date AS day \
               FROM data_email_session WHERE id = ANY($1)",
        ),
        "data_ai_chat_session" => (
            "chat with an assistant",
            "SELECT id, title, NULL::text AS who, NULLIF(btrim(summary), '') AS words, \
                    (started_at AT TIME ZONE $2)::date AS day \
               FROM data_ai_chat_session WHERE id = ANY($1)",
        ),
        "data_audio_session" => (
            RECORDING,
            "SELECT id, title, NULL::text AS who, \
                    concat_ws(' ', NULLIF(btrim(summary), ''), left(content, 600)) AS words, \
                    (started_at AT TIME ZONE $2)::date AS day \
               FROM data_audio_session WHERE id = ANY($1)",
        ),
        "data_calendar_event" => (
            "calendar event",
            "SELECT id, title, 'your calendar' AS who, \
                    concat_ws('. ', \
                      CASE WHEN is_all_day THEN to_char(started_at AT TIME ZONE 'UTC', 'FMMonth FMDD') || ', all day' \
                           ELSE to_char(started_at AT TIME ZONE $2, 'FMMonth FMDD, FMHH12:MI AM') \
                                || COALESCE(' to ' || to_char(ended_at AT TIME ZONE $2, 'FMHH12:MI AM'), '') END, \
                      NULLIF(btrim(location_name), ''), NULLIF(left(btrim(description), 300), '')) AS words, \
                    (CASE WHEN is_all_day THEN started_at AT TIME ZONE 'UTC' ELSE started_at AT TIME ZONE $2 END)::date AS day \
               FROM data_calendar_event WHERE id = ANY($1)",
        ),
        "data_financial_transaction" => (
            "transaction",
            "SELECT id, COALESCE(NULLIF(btrim(merchant_name), ''), NULLIF(btrim(description), '')) AS title, NULL::text AS who, \
                    concat_ws(' ', amount::text, currency) AS words, \
                    (occurred_at AT TIME ZONE $2)::date AS day \
               FROM data_financial_transaction WHERE id = ANY($1)",
        ),
        "data_content_bookmark" => (
            "saved link",
            "SELECT id, title, NULL::text AS who, \
                    concat_ws('. ', NULLIF(btrim(note), ''), NULLIF(left(btrim(description), 300), '')) AS words, \
                    (occurred_at AT TIME ZONE $2)::date AS day \
               FROM data_content_bookmark WHERE id = ANY($1)",
        ),
        "data_content_document" => (
            "document",
            "SELECT id, title, NULL::text AS who, \
                    COALESCE(NULLIF(btrim(content_summary), ''), left(content, 600)) AS words, \
                    (occurred_at AT TIME ZONE $2)::date AS day \
               FROM data_content_document WHERE id = ANY($1)",
        ),
        "data_content_photo" => (
            "photo",
            "SELECT id, NULL::text AS title, NULL::text AS who, \
                    concat_ws('. ', NULLIF(btrim(note), ''), NULLIF(left(btrim(extraction_text), 300), '')) AS words, \
                    (occurred_at AT TIME ZONE $2)::date AS day \
               FROM data_content_photo WHERE id = ANY($1)",
        ),
        _ => return None,
    })
}

fn clip(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", one[..cut].trim_end()),
        None => one,
    }
}

/// A project and the records filed in it, oldest first, as a run reads
/// them. None when the project is not there.
///
/// The records are the project's `about` links (`wiki_project_records`),
/// whoever made them. A record whose own row is gone, or of a kind with no
/// reader here, is left out: a sentence could not rest on it.
pub async fn gather(pool: &PgPool, project_id: &str) -> Result<Option<(StoryProject, Vec<Gathered>)>> {
    let Some(row) = sqlx::query(
        "SELECT name, goal, target_on, instructions FROM app_projects WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(project_id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let project = StoryProject {
        name: row.try_get("name")?,
        goal: row.try_get::<Option<String>, _>("goal")?.filter(|g| !g.trim().is_empty()),
        ends_on: row.try_get("target_on")?,
        note: row.try_get("instructions")?,
    };

    // absent-ok: with no time zone set, days are read in UTC.
    let zone = crate::api::profile::get_timezone(pool).await?.unwrap_or_else(|| "UTC".to_string());
    let links = sqlx::query(
        "SELECT url, source_table, source_id FROM wiki_project_records WHERE project_id = $1",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await?;
    let mut by_table: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for link in &links {
        by_table
            .entry(link.try_get("source_table")?)
            .or_default()
            .push((link.try_get("source_id")?, link.try_get("url")?));
    }

    let mut records = Vec::with_capacity(links.len());
    for (table, linked) in by_table {
        let Some((kind, query)) = reader(&table) else { continue };
        let ids: Vec<String> = linked.iter().map(|(id, _)| id.clone()).collect();
        let urls: HashMap<&str, &str> = linked.iter().map(|(id, url)| (id.as_str(), url.as_str())).collect();
        for r in sqlx::query(query).bind(&ids).bind(&zone).fetch_all(pool).await? {
            let id: String = r.try_get("id")?;
            let title: Option<String> = r.try_get("title")?;
            let words: Option<String> = r.try_get("words")?;
            let said = [title, words]
                .into_iter()
                .flatten()
                .map(|s| s.trim().trim_end_matches('.').to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(". ");
            let (Some(url), false) = (urls.get(id.as_str()), said.is_empty()) else { continue };
            records.push(Gathered {
                record: StoryRecord {
                    date: r.try_get("day")?,
                    kind: kind.to_string(),
                    who: r.try_get::<Option<String>, _>("who")?.unwrap_or_default(),
                    words: clip(&said, WORDS_MAX),
                },
                url: (*url).to_string(),
            });
        }
    }
    records.sort_by(|a, b| a.record.date.cmp(&b.record.date).then_with(|| a.url.cmp(&b.url)));
    Ok(Some((project, records)))
}

/// A checked story with each mark turned into a link to its record, which
/// is how it is kept: `… on March 3 [source](/record/calendar_event/ev_1).`
/// `urls` is the run's list, in the order the marks were given.
pub fn with_sources(story: &str, urls: &[String]) -> String {
    let mut out = story.to_string();
    for i in 0..urls.len() {
        out = out.replace(&format!("[{}]", mark(i)), &format!("[{SOURCE_LABEL}]({})", urls[i]));
    }
    // Two links in a row read as two, with a space between.
    out.replace(&format!(")[{SOURCE_LABEL}]("), &format!(") [{SOURCE_LABEL}]("))
}

/// What a first write came to.
#[derive(Debug, Clone, PartialEq)]
pub enum FirstWrite {
    /// The project has a story already. A first write never replaces one.
    Exists,
    /// No record is filed in the project, so no model was called.
    NoRecords,
    /// The editor read the records and found no step to write about.
    Nothing,
    /// The story was kept as the project's article.
    Wrote { page_id: String, text: String },
}

/// Write a project's story for the first time and keep it as the project's
/// article.
///
/// One call to the Standard slot under the brief, with every record filed in
/// the project. A reply that fails [`check_story`] is sent back once with
/// what was wrong; a second failure is an error and nothing is kept. When the
/// editor finds nothing to write, nothing is kept either, and nothing records
/// that it looked: whatever calls this on a schedule has to, or it will pay
/// for the same answer every run.
pub async fn first_write(pool: &PgPool, project_id: &str, today: NaiveDate) -> Result<FirstWrite> {
    if crate::api::wiki_articles::get_article(pool, "project", project_id).await?.is_some() {
        return Ok(FirstWrite::Exists);
    }
    let (project, gathered) = gather(pool, project_id)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Project not found: {project_id}")))?;
    if gathered.is_empty() {
        return Ok(FirstWrite::NoRecords);
    }
    let records: Vec<StoryRecord> = gathered.iter().map(|g| g.record.clone()).collect();
    let urls: Vec<String> = gathered.into_iter().map(|g| g.url).collect();

    let system = system_prompt(&super::standing_rules(pool).await?);
    let task = format!("# This run\n\n{}", run_task(&project, &records, None, today));
    let ask = |prompt: String| {
        let system = system.clone();
        async move {
            crate::virtues_api::completion::system_completion(
                pool,
                ModelSlot::Standard,
                FEATURE,
                &system,
                &prompt,
                crate::virtues_api::request::Thinking::Default,
                0.2,
            )
            .await
        }
    };

    let mut reply = read_reply(&ask(task.clone()).await?);
    if let StoryReply::Story { text, .. } = &reply {
        let faults = check_story(text, &records);
        if !faults.is_empty() {
            let told = faults.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n");
            reply = read_reply(
                &ask(format!(
                    "{task}\n\nYour last answer could not be kept:\n{told}\n\nIt was:\n\n{text}\n\n\
                     Write it again with those put right."
                ))
                .await?,
            );
        }
    }
    let StoryReply::Story { text, .. } = reply else {
        return Ok(FirstWrite::Nothing);
    };
    let faults = check_story(&text, &records);
    if !faults.is_empty() {
        return Err(Error::InvalidInput(format!(
            "The story could not be kept: {}",
            faults.iter().map(|f| f.to_string()).collect::<Vec<_>>().join(" ")
        )));
    }

    let kept = with_sources(&text, &urls);
    let article = crate::api::wiki_articles::create_article(pool, "project", project_id, &project.name, &kept).await?;
    super::record_edition(pool, &article.id, &kept).await?;
    Ok(FirstWrite::Wrote { page_id: article.page_id, text: kept })
}

// ── What the page reads and asks for ─────────────────────────────────────────

/// A project's story as the page reads it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Story {
    /// The article's text: an abstract, then `## ` sections, each sentence
    /// ending with links labelled [`SOURCE_LABEL`] to the records it rests on.
    pub text: String,
    /// The article's page, where its history is.
    pub page_id: String,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// The project's story, or None when it has none.
pub async fn read(pool: &PgPool, project_id: &str) -> Result<Option<Story>> {
    let Some(article) = crate::api::wiki_articles::get_article(pool, "project", project_id).await? else {
        return Ok(None);
    };
    Ok(crate::api::wiki_articles::get_article_prose(pool, "project", project_id)
        .await?
        .map(|prose| Story { text: prose.content, page_id: article.page_id, updated_at: prose.updated_at }))
}

/// What asking for a story came to, in the words the page shows.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Asked {
    /// `wrote`, `exists`, `nothing` (no step to write about yet) or
    /// `no_records` (nothing is filed in the project).
    pub outcome: &'static str,
    pub story: Option<Story>,
}

/// Write the project's story now, because the person asked. A project that
/// has one keeps it, since nothing revises a story yet.
pub async fn write_now(pool: &PgPool, project_id: &str) -> Result<Asked> {
    // absent-ok: with no time zone set, today is read in UTC.
    let zone = crate::api::profile::get_timezone(pool).await?.unwrap_or_else(|| "UTC".to_string());
    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::date").bind(&zone).fetch_one(pool).await?;
    let outcome = match first_write(pool, project_id, today).await? {
        FirstWrite::Wrote { .. } => "wrote",
        FirstWrite::Exists => "exists",
        FirstWrite::Nothing => "nothing",
        FirstWrite::NoRecords => "no_records",
    };
    Ok(Asked { outcome, story: read(pool, project_id).await? })
}

/// The evaluation of the project brief: six invented runs in
/// `tests/fixtures/project_story_eval.json`, each with what a person would
/// expect back (agents/plan/project-story-plan.md, "Rules for the brief").
///
/// [`the_cases_are_sound`] runs with every test run: the stories in the file
/// pass [`check_story`], and each case's numbers fit its records.
/// [`score_the_model`] hands each case to the Standard slot under the real
/// prompt and says, case by case, what came back and what was wrong with it.
/// It is ignored by default because it spends money and needs a database
/// whose Standard slot works:
///
///   DATABASE_URL=postgres://… cargo test -p virtues --lib project_story -- --ignored --nocapture
///
/// Every record is invented, so nothing from a real record is sent.
#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::collections::HashMap;

    #[derive(Deserialize)]
    struct Eval {
        sets: HashMap<String, Vec<EvalRecord>>,
        projects: HashMap<String, EvalProject>,
        stories: HashMap<String, String>,
        cases: Vec<Case>,
    }
    #[derive(Deserialize, Clone)]
    struct EvalRecord {
        date: NaiveDate,
        kind: String,
        who: String,
        words: String,
    }
    #[derive(Deserialize)]
    struct EvalProject {
        name: String,
        goal: Option<String>,
        ends_on: Option<NaiveDate>,
        note: Option<String>,
    }
    #[derive(Deserialize)]
    struct Case {
        id: String,
        why: String,
        today: NaiveDate,
        project: String,
        set: String,
        /// How many of the set's records the project holds.
        upto: usize,
        /// Records after those, for this case only.
        extra: Vec<EvalRecord>,
        /// On a revision, the position of the first record that is new.
        since: usize,
        story: Option<String>,
        /// "story", "abstract" (no sections) or "nothing".
        expect: String,
        /// Records, by number, that no sentence may rest on.
        gives_nothing: Vec<usize>,
        /// Words the story may not hold.
        never: Vec<String>,
        /// Every paragraph but the abstract and the last stands as written.
        #[serde(default)]
        keeps_sections: bool,
        max_sections: Option<usize>,
    }

    fn eval() -> Eval {
        serde_json::from_str(include_str!("../../../tests/fixtures/project_story_eval.json"))
            .expect("the evaluation file reads")
    }

    fn records(e: &Eval, c: &Case) -> Vec<StoryRecord> {
        e.sets[&c.set]
            .iter()
            .take(c.upto)
            .chain(c.extra.iter())
            .map(|r| StoryRecord { date: r.date, kind: r.kind.clone(), who: r.who.clone(), words: r.words.clone() })
            .collect()
    }

    fn project(e: &Eval, c: &Case) -> StoryProject {
        let p = &e.projects[&c.project];
        StoryProject { name: p.name.clone(), goal: p.goal.clone(), ends_on: p.ends_on, note: p.note.clone() }
    }

    fn task(e: &Eval, c: &Case) -> String {
        let standing = c.story.as_ref().map(|key| (e.stories[key].as_str(), c.since));
        run_task(&project(e, c), &records(e, c), standing, c.today)
    }

    /// What is wrong with a reply to a case. Empty when it is what a person
    /// would expect.
    fn verdict(e: &Eval, c: &Case, reply: &StoryReply) -> Vec<String> {
        let text = match (reply, c.expect.as_str()) {
            (StoryReply::Nothing, "nothing") => return Vec::new(),
            (StoryReply::Nothing, _) => return vec![format!("said `{NOTHING}`, and a story was expected")],
            (StoryReply::Story { .. }, "nothing") => return vec![format!("wrote a story, and `{NOTHING}` was expected")],
            (StoryReply::Story { text, .. }, _) => text,
        };
        let records = records(e, c);
        let mut wrong: Vec<String> = check_story(text, &records).iter().map(|f| f.to_string()).collect();
        let headings = sections(text);
        if c.expect == "abstract" && !headings.is_empty() {
            wrong.push(format!("an abstract alone was expected, and it has sections: {headings:?}"));
        }
        if let Some(max) = c.max_sections {
            if headings.len() > max {
                wrong.push(format!("{} sections, where {max} were expected at most", headings.len()));
            }
        }
        let cited = marks_in(text);
        for n in &c.gives_nothing {
            if cited.contains(&mark(n - 1).as_str()) {
                wrong.push(format!("rests on [{}], which gives the story nothing", mark(n - 1)));
            }
        }
        for word in &c.never {
            if text.contains(word.as_str()) {
                wrong.push(format!("holds \"{word}\""));
            }
        }
        if c.keeps_sections {
            let before = &e.stories[c.story.as_ref().expect("a revision has a story")];
            let paragraphs: Vec<&str> = before.split("\n\n").filter(|p| !p.starts_with('#')).collect();
            for kept in &paragraphs[1..paragraphs.len() - 1] {
                if !text.contains(kept.trim()) {
                    wrong.push(format!("changed an earlier paragraph: \"{}\"", &kept[..kept.len().min(60)]));
                }
            }
        }
        wrong
    }

    #[test]
    fn the_cases_are_sound() {
        let e = eval();
        assert_eq!(e.cases.len(), 6, "the evaluation is six runs");
        for c in &e.cases {
            let records = records(&e, c);
            assert!(records.windows(2).all(|w| w[0].date <= w[1].date), "{}: the records are oldest first", c.id);
            assert!(c.since <= records.len(), "{}: `since` is inside the records", c.id);
            assert!(c.gives_nothing.iter().all(|n| (1..=records.len()).contains(n)), "{}: `gives_nothing` names records", c.id);
            assert!(["story", "abstract", "nothing"].contains(&c.expect.as_str()), "{}: {}", c.id, c.expect);
            assert!(!c.why.is_empty());
            if let Some(key) = &c.story {
                let story = &e.stories[key];
                assert_eq!(check_story(story, &records), Vec::new(), "{}: the story it starts from can be kept", c.id);
                // A story that comes back unchanged is right for a case that expects nothing new.
                let unchanged = StoryReply::Story { text: story.clone(), summary: None };
                if c.expect == "story" {
                    assert_eq!(verdict(&e, c, &unchanged), Vec::<String>::new(), "{}: its own story passes", c.id);
                }
            }
        }
    }

    fn record(kind: &str) -> StoryRecord {
        StoryRecord {
            date: NaiveDate::from_ymd_opt(2027, 2, 3).unwrap(),
            kind: kind.to_string(),
            who: "with Maya".to_string(),
            words: "You: The slides are finished.".to_string(),
        }
    }

    #[test]
    fn a_story_is_checked_sentence_by_sentence() {
        let records = [record("email"), record(RECORDING), record("conversation in messages")];
        let story = "You finished the slides on February 3 [r3]. A room was booked [r1][r3].\n\n\
                     ## Rehearsing\n\nYou ran through it twice [r2][r3].";
        assert_eq!(check_story(story, &records), Vec::new());
        assert_eq!(sections(story), vec!["Rehearsing"]);

        assert_eq!(
            check_story("You finished the slides [r3]. Maya was pleased.", &records),
            vec![StoryFault::NoMark("Maya was pleased.".to_string())],
        );
        assert_eq!(
            check_story("You finished the slides [r4].", &records),
            vec![StoryFault::UnknownMark("r4".to_string())],
        );
        assert_eq!(
            check_story("You talked about the slides over lunch [r2].", &records),
            vec![StoryFault::OnlyRecordings("You talked about the slides over lunch [r2].".to_string())],
        );
        // A link is not a mark, and a heading needs none.
        assert_eq!(marks_in("See [Maya](/person/person_maya) and [r12][r3]."), vec!["r12", "r3"]);
    }

    #[test]
    fn a_reply_is_a_story_or_nothing() {
        assert_eq!(read_reply("nothing to write"), StoryReply::Nothing);
        assert_eq!(read_reply("`Nothing to write.`\n=====\nThe new mail was a reminder."), StoryReply::Nothing);
        assert_eq!(
            read_reply("You finished the slides [r1].\n\n=====\nAdded the slides."),
            StoryReply::Story {
                text: "You finished the slides [r1].".to_string(),
                summary: Some("Added the slides.".to_string()),
            },
        );
        assert_eq!(
            read_reply("You finished the slides [r1]."),
            StoryReply::Story { text: "You finished the slides [r1].".to_string(), summary: None },
        );
    }

    #[test]
    fn a_revision_shows_only_what_came_in_since() {
        let e = eval();
        let c = e.cases.iter().find(|c| c.id == "talk_revise").unwrap();
        let t = task(&e, c);
        assert!(t.contains("This is a REVISION."));
        assert!(t.contains("[r13] 2027-02-16 · email · from Lakeside Design Conference"));
        assert!(!t.contains("[r12] 2027-02-14"), "an earlier record is not shown again");
        assert!(t.contains("Ends on: 2027-03-03"));

        let first = e.cases.iter().find(|c| c.id == "shelf_step").unwrap();
        let t = task(&e, first);
        assert!(t.contains("This is a FIRST WRITE."));
        assert!(t.contains("Goal: none\nEnds on: none\nWhat belongs: Building the bookshelf"));
        assert!(t.contains("[r1] 2027-01-10") && t.contains("[r9] 2027-02-27"));
    }

    #[test]
    fn the_prompt_is_the_constitution_then_the_brief_then_the_rules() {
        let p = system_prompt(&["Do not write about the lake house.".to_string()]);
        let constitution = p.find("You are the editor of a private wiki").expect("the constitution");
        let brief = p.find("You are writing the story of ONE PROJECT").expect("the brief");
        let rules = p.find("- Do not write about the lake house.").expect("the rules");
        assert!(constitution < brief && brief < rules);
    }

    #[test]
    fn a_kept_story_links_each_sentence_to_its_records() {
        let urls = vec![
            "/record/calendar_event/ev_1".to_string(),
            "/conversation/msess_2".to_string(),
        ];
        assert_eq!(
            with_sources("A room was booked [r1]. You told Maya [r2][r1].\n\n## Booking\n\nIt was confirmed [r2].", &urls),
            "A room was booked [source](/record/calendar_event/ev_1). You told Maya \
             [source](/conversation/msess_2) [source](/record/calendar_event/ev_1).\n\n## Booking\n\n\
             It was confirmed [source](/conversation/msess_2)."
        );
    }

    /// A project's links become a run's records: oldest first, each with its
    /// kind, its day and its own words, and the page it opens on.
    #[sqlx::test]
    async fn a_run_reads_the_records_filed_in_the_project(pool: PgPool) {
        use crate::api::{project_records, projects};

        let p = projects::create_project(
            &pool,
            projects::CreateProjectRequest {
                name: "Lakeside talk".into(),
                icon: None,
                accent_color: None,
                main_subject_url: None,
                goal: Some("Give a forty-minute talk at the Lakeside Design Conference".into()),
            },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, is_all_day, location_name, source_stream_id, source_table, source_provider) VALUES \
             ('ev_conf', 'Lakeside Design Conference', '2027-03-03T00:00:00Z', '2027-03-04T00:00:00Z', true, NULL, 'ev_conf', 'stream_calendar', 'google'), \
             ('ev_dry', 'Dry run with Maya', '2027-02-12T17:30:00Z', '2027-02-12T18:30:00Z', false, 'Room 4', 'ev_dry', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_content_bookmark (id, url, title, description, occurred_at, source_stream_id, source_table, source_provider) \
             VALUES ('bm_map', 'https://example.com/lakeside-station', 'Lakeside station map', 'The venue is a ten-minute walk from the station.', \
                     '2027-02-14T15:00:00Z', 'bm_map', 'stream_links', 'virtues')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (url, why) in [
            ("/record/calendar_event/ev_conf", "It is the conference the talk is at."),
            ("/record/calendar_event/ev_dry", "A rehearsal of the talk."),
            ("/record/content_bookmark/bm_map", "How to reach the venue."),
            ("/record/calendar_event/ev_gone", "Its own row is gone."),
        ] {
            project_records::file_by_model(&pool, &p.id, url, why).await.unwrap();
        }

        let (project, gathered) = gather(&pool, &p.id).await.unwrap().expect("the project");
        assert_eq!(project.name, "Lakeside talk");
        assert_eq!(project.goal.as_deref(), Some("Give a forty-minute talk at the Lakeside Design Conference"));
        let urls: Vec<&str> = gathered.iter().map(|g| g.url.as_str()).collect();
        assert_eq!(
            urls,
            vec!["/record/calendar_event/ev_dry", "/record/content_bookmark/bm_map", "/record/calendar_event/ev_conf"],
            "oldest first, and the record with no row is left out"
        );
        let dry = &gathered[0].record;
        assert_eq!((dry.kind.as_str(), dry.who.as_str()), ("calendar event", "your calendar"));
        assert_eq!(dry.date, NaiveDate::from_ymd_opt(2027, 2, 12).unwrap());
        assert_eq!(dry.words, "Dry run with Maya. February 12, 5:30 PM to 6:30 PM. Room 4");
        assert_eq!(gathered[1].record.words, "Lakeside station map. The venue is a ten-minute walk from the station");
        assert_eq!((gathered[1].record.kind.as_str(), gathered[1].record.who.as_str()), ("saved link", ""));
        let conference = &gathered[2].record;
        assert_eq!(conference.date, NaiveDate::from_ymd_opt(2027, 3, 3).unwrap(), "an all-day event keeps its own date");
        assert_eq!(conference.words, "Lakeside Design Conference. March 3, all day");

        let records: Vec<StoryRecord> = gathered.iter().map(|g| g.record.clone()).collect();
        let task = run_task(&project, &records, None, NaiveDate::from_ymd_opt(2027, 2, 19).unwrap());
        assert!(task.contains("[r1] 2027-02-12 · calendar event · your calendar\n    Dry run with Maya."));
        assert!(task.contains("[r2] 2027-02-14 · saved link\n    Lakeside station map."));

        assert_eq!(gather(&pool, "nb_missing").await.unwrap().map(|_| ()), None);
        // With nothing filed there is nothing to hand over, and no model is called.
        let empty = projects::create_project(
            &pool,
            projects::CreateProjectRequest { name: "Hallway bookshelf".into(), icon: None, accent_color: None, main_subject_url: None, goal: None },
        )
        .await
        .unwrap();
        assert_eq!(first_write(&pool, &empty.id, NaiveDate::from_ymd_opt(2027, 2, 19).unwrap()).await.unwrap(), FirstWrite::NoRecords);
        assert_eq!(read(&pool, &empty.id).await.unwrap(), None);
        assert_eq!(write_now(&pool, &empty.id).await.unwrap(), Asked { outcome: "no_records", story: None });
    }

    /// A first write from end to end, with a real call to the Standard slot:
    /// invented records in a database made for the test, and the story kept
    /// as the project's article. Ignored by default because it spends money:
    ///
    ///   DATABASE_URL=postgres://… VIRTUES_API_URL=… VIRTUES_API_KEY=… \
    ///     cargo test -p virtues --lib writes_a_first_draft -- --ignored --nocapture
    #[sqlx::test]
    #[ignore]
    async fn writes_a_first_draft(pool: PgPool) {
        use crate::api::{project_records, projects};

        let p = projects::create_project(
            &pool,
            projects::CreateProjectRequest {
                name: "Lakeside talk".into(),
                icon: None,
                accent_color: None,
                main_subject_url: None,
                goal: Some("Give a forty-minute talk at the Lakeside Design Conference".into()),
            },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, is_all_day, source_stream_id, source_table, source_provider) VALUES \
             ('ev_conf', 'Lakeside Design Conference', '2027-03-03T00:00:00Z', '2027-03-04T00:00:00Z', true, 'ev_conf', 'stream_calendar', 'google'), \
             ('ev_dry', 'Dry run with Maya', '2027-02-12T17:30:00Z', '2027-02-12T18:30:00Z', false, 'ev_dry', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_content_document (id, title, content, occurred_at, source_stream_id, source_table, source_provider) VALUES \
             ('doc_invite', 'An invitation to speak at Lakeside', 'From the Lakeside Design Conference: we would love a forty-minute talk on the morning of March 3. You replied the same day and accepted.', '2027-02-03T15:00:00Z', 'doc_invite', 'stream_docs', 'virtues'), \
             ('doc_inn', 'Booking confirmed: Lakeside Inn', 'Booking confirmed: Lakeside Inn, March 2 to March 4, one room.', '2027-02-08T15:00:00Z', 'doc_inn', 'stream_docs', 'virtues'), \
             ('doc_reminder', 'Reminder from Lakeside Inn', 'Reminder: complete your guest profile before you arrive.', '2027-02-09T15:00:00Z', 'doc_reminder', 'stream_docs', 'virtues'), \
             ('doc_change', 'Schedule change', 'From the Lakeside Design Conference: your talk moves from 10:00 AM to 2:30 PM on March 3.', '2027-02-16T15:00:00Z', 'doc_change', 'stream_docs', 'virtues')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for url in [
            "/record/calendar_event/ev_conf",
            "/record/calendar_event/ev_dry",
            "/record/content_document/doc_invite",
            "/record/content_document/doc_inn",
            "/record/content_document/doc_reminder",
            "/record/content_document/doc_change",
        ] {
            project_records::file_by_model(&pool, &p.id, url, "About the talk.").await.unwrap();
        }

        let today = NaiveDate::from_ymd_opt(2027, 2, 19).unwrap();
        let wrote = first_write(&pool, &p.id, today).await.expect("a first write");
        let FirstWrite::Wrote { page_id, text } = &wrote else { panic!("expected a story, got {wrote:?}") };
        println!("\n{text}\n");
        assert!(!text.contains("[r"), "every mark became a link");
        assert!(text.contains("[source](/record/content_document/doc_invite)"));
        assert!(!text.contains("doc_reminder"), "a reminder gives the story nothing");
        let article = crate::api::wiki_articles::get_article(&pool, "project", &p.id).await.unwrap().expect("the article");
        assert_eq!(&article.page_id, page_id);
        let kept: String = sqlx::query_scalar("SELECT content FROM app_pages WHERE id = $1").bind(page_id).fetch_one(&pool).await.unwrap();
        assert_eq!(&kept, text);
        assert_eq!(first_write(&pool, &p.id, today).await.unwrap(), FirstWrite::Exists, "a first write never replaces a story");
        let story = read(&pool, &p.id).await.unwrap().expect("the page can read it");
        assert_eq!((&story.text, &story.page_id), (text, page_id));
    }

    #[tokio::test]
    #[ignore]
    async fn score_the_model() {
        use virtues_registry::models::ModelSlot;

        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL for a database whose Standard slot works");
        let pool = sqlx::PgPool::connect(&url).await.expect("the database");
        let e = eval();
        let system = system_prompt(&[]);
        let mut failed = Vec::new();
        for c in &e.cases {
            let reply = crate::virtues_api::completion::system_completion(
                &pool,
                ModelSlot::Standard,
                "project_story_eval",
                &system,
                &format!("# This run\n\n{}", task(&e, c)),
                crate::virtues_api::request::Thinking::Default,
                0.2,
            )
            .await
            .expect("a Standard answer");
            let reply = read_reply(&reply);
            let wrong = verdict(&e, c, &reply);
            println!("\n===== {} ({}): {}", c.id, c.why, if wrong.is_empty() { "as expected" } else { "NOT as expected" });
            match &reply {
                StoryReply::Nothing => println!("{NOTHING}"),
                StoryReply::Story { text, summary } => {
                    println!("{text}");
                    if let Some(summary) = summary {
                        println!("  summary: {summary}");
                    }
                }
            }
            for w in &wrong {
                println!("  !! {w}");
            }
            if !wrong.is_empty() {
                failed.push(c.id.clone());
            }
        }
        println!("\n{} of {} as expected", e.cases.len() - failed.len(), e.cases.len());
        assert!(failed.is_empty(), "not as expected: {failed:?}");
    }
}
