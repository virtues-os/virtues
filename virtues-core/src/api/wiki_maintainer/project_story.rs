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
//! A story is revised by [`revise`]: the editor is shown the story as it
//! stands and only the records that came in since it last looked, and what
//! it returns goes through the editor's own door (`revise_article`), which
//! keeps the person's sentences. [`pass`] takes up each project whose
//! records or goal have moved since the editor last looked, at most once a
//! day, and [`spawn`] runs it in the small hours. What the editor last saw
//! is on the project (`story_fingerprint`, `story_checked_at`), so a
//! project it found nothing to say about is not paid for again.
//!
//! The wiki maintainer's agent phase writes a story the same way, through
//! the `revise_article` tool: [`hand_over`] prints the run's material with
//! its closing instruction ([`agent_task`]) and stores the run's list on the
//! project (`story_marks`), and [`revise_story`] checks the story it hands
//! back against that list, turns the marks into links and keeps it. The
//! pass above still writes the nightly stories until the skill takes them
//! over (agents/plan/wiki-maintainer-plan.md, slice 4).
//!
//! The page reads a story with [`read`] and asks for one with
//! [`write_now`] (`GET` and `POST /api/projects/:id/story`).
//!
//! Three of the brief's rules are checked in code as well, because a model
//! weighs a prompt rule against its other rules and cannot weigh a refusal:
//! a sentence with no mark, a mark that was not handed over, and a sentence
//! that rests on recordings alone (a recording does not say who spoke).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::{PgPool, Row};
use virtues_registry::models::ModelSlot;

use super::{sentences, with_brief};
use crate::error::{Error, Result};
use crate::server::yjs::YjsState;
use crate::skill_runner::RunnerDeps;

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

/// What one run hands the one-shot writer ([`ask_checked`]): the run's
/// material, then how to reply.
pub fn run_task(
    project: &StoryProject,
    records: &[StoryRecord],
    standing: Option<(&str, usize)>,
    today: NaiveDate,
) -> String {
    let mut t = material(project, records, standing, today);
    t.push_str(&format!(
        "\nReply with the whole story as it should now read, or with `{NOTHING}`. After the \
         story put a line holding only `{SUMMARY_RULE}`, then your one-line summary of what \
         you changed.\n"
    ));
    t
}

/// What the wiki maintainer's agent phase is handed for one project: the
/// run's material, then how to write it through `revise_article`.
pub fn agent_task(
    project_id: &str,
    project: &StoryProject,
    records: &[StoryRecord],
    standing: Option<(&str, usize)>,
    today: NaiveDate,
) -> String {
    let mut t = material(project, records, standing, today);
    t.push_str(&format!(
        "\nThe records above are all you need: do not look anything up. Write the whole \
         story as it should now read, with its marks, and call `revise_article` once with \
         subject_type=project, subject_id={project_id}, the story as `article`, and a \
         one-line `summary` of what you changed. Your server turns each mark into a link to \
         its record. If the records show no step, do not call it: reply `{NOTHING}`.\n"
    ));
    t
}

/// The project and its records, as one run shows them.
///
/// `records` is every record filed in the project, oldest first. On a first
/// write (`standing` is None) all of them are shown. On a revision the story
/// as it stands is shown with only the records from `since` on: the marks in
/// the story point at the earlier ones, and showing those again would invite
/// a rewrite of sections that stand.
fn material(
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
    /// When it was filed in the project.
    pub added_at: DateTime<Utc>,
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
        "SELECT url, source_table, source_id, added_at FROM wiki_project_records WHERE project_id = $1",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await?;
    let mut by_table: HashMap<String, Vec<(String, String, DateTime<Utc>)>> = HashMap::new();
    for link in &links {
        by_table.entry(link.try_get("source_table")?).or_default().push((
            link.try_get("source_id")?,
            link.try_get("url")?,
            link.try_get("added_at")?,
        ));
    }

    let mut records = Vec::with_capacity(links.len());
    for (table, linked) in by_table {
        let Some((kind, query)) = reader(&table) else { continue };
        let ids: Vec<String> = linked.iter().map(|(id, _, _)| id.clone()).collect();
        let urls: HashMap<&str, (&str, DateTime<Utc>)> =
            linked.iter().map(|(id, url, added_at)| (id.as_str(), (url.as_str(), *added_at))).collect();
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
            let (Some((url, added_at)), false) = (urls.get(id.as_str()), said.is_empty()) else { continue };
            records.push(Gathered {
                record: StoryRecord {
                    date: r.try_get("day")?,
                    kind: kind.to_string(),
                    who: r.try_get::<Option<String>, _>("who")?.unwrap_or_default(),
                    words: clip(&said, WORDS_MAX),
                },
                url: (*url).to_string(),
                added_at: *added_at,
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

/// A kept story with each link to a record turned back into that record's
/// mark, which is how the editor is shown it. The inverse of
/// [`with_sources`] over the same list.
pub fn with_marks(story: &str, urls: &[String]) -> String {
    let mut out = story.to_string();
    for (i, url) in urls.iter().enumerate() {
        out = out.replace(&format!("[{SOURCE_LABEL}]({url})"), &format!("[{}]", mark(i)));
    }
    out
}

/// The pages of the records a kept story links, each once, in the order
/// they first appear.
pub fn sources_in(story: &str) -> Vec<String> {
    let open = format!("[{SOURCE_LABEL}](");
    let mut out: Vec<String> = Vec::new();
    let mut rest = story;
    while let Some(at) = rest.find(&open) {
        let after = &rest[at + open.len()..];
        let Some(close) = after.find(')') else { break };
        let url = &after[..close];
        if !url.is_empty() && !out.iter().any(|u| u == url) {
            out.push(url.to_string());
        }
        rest = &after[close + 1..];
    }
    out
}

/// One run of the editor: ask, and send a reply that fails [`check_story`]
/// back once with what was wrong. A reply that fails twice is an error, and
/// nothing is kept.
async fn ask_checked(pool: &PgPool, task: &str, records: &[StoryRecord]) -> Result<StoryReply> {
    let system = system_prompt(&super::standing_rules(pool).await?);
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
    let task = format!("# This run\n\n{task}");
    let mut reply = read_reply(&ask(task.clone()).await?);
    if let StoryReply::Story { text, .. } = &reply {
        let faults = check_story(text, records);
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
    if let StoryReply::Story { text, .. } = &reply {
        let faults = check_story(text, records);
        if !faults.is_empty() {
            return Err(Error::InvalidInput(format!(
                "The story could not be kept: {}",
                faults.iter().map(|f| f.to_string()).collect::<Vec<_>>().join(" ")
            )));
        }
    }
    Ok(reply)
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
/// the project ([`ask_checked`]). When the editor finds nothing to write,
/// nothing is kept. The caller records that the editor looked
/// ([`mark_checked`]).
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

    let StoryReply::Story { text, .. } = ask_checked(pool, &run_task(&project, &records, None, today), &records).await? else {
        return Ok(FirstWrite::Nothing);
    };
    let kept = with_sources(&text, &urls);
    let article = crate::api::wiki_articles::create_article(pool, "project", project_id, &project.name, &kept).await?;
    super::record_edition(pool, &article.id, &kept).await?;
    Ok(FirstWrite::Wrote { page_id: article.page_id, text: kept })
}

// ── Revising ─────────────────────────────────────────────────────────────────

/// What a revision came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Revised {
    /// The project has no story to revise.
    NoStory,
    /// Nothing came in since the editor last looked, or what came in shows
    /// no step. The story stands as it was, which is the usual result.
    Unchanged,
    /// The story changed. The line is the editor's own account of what it
    /// changed.
    Rewrote { summary: String },
    /// The editor's door would not take the revision, usually because it
    /// lost a sentence the person wrote. The story stands as it was.
    Refused(String),
}

/// Revise a project's story from the records that came in since the editor
/// last looked.
///
/// The editor is shown the story with its links as marks and only the new
/// records, so earlier sections are not reopened. A record is new when it
/// was filed after the last look and no sentence rests on it yet. With none,
/// no model is called. What comes back goes through `revise_article`: the
/// person's own sentences are kept word for word, the page keeps its
/// history, and only what changed is written.
pub async fn revise(pool: &PgPool, yjs: &YjsState, project_id: &str, today: NaiveDate) -> Result<Revised> {
    let Some(story) = read(pool, project_id).await? else {
        return Ok(Revised::NoStory);
    };
    let (project, gathered) = gather(pool, project_id)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Project not found: {project_id}")))?;
    let since = looked_since(pool, project_id, &story).await?;
    let Some(RunList { records, urls, first_new }) = revision_list(&story.text, gathered, since, today) else {
        return Ok(Revised::Unchanged);
    };

    let standing = with_marks(&story.text, &urls);
    let task = run_task(&project, &records, Some((&standing, first_new)), today);
    let StoryReply::Story { text, summary } = ask_checked(pool, &task, &records).await? else {
        return Ok(Revised::Unchanged);
    };
    let kept = with_sources(&text, &urls);
    if kept.trim() == story.text.trim() {
        return Ok(Revised::Unchanged);
    }
    let summary = summary.unwrap_or_else(|| "Added what the new records show.".to_string());
    match super::revise_article(pool, yjs, "project", project_id, &kept, &summary).await {
        Ok(_) => Ok(Revised::Rewrote { summary }),
        Err(Error::InvalidInput(reason)) => Ok(Revised::Refused(reason)),
        Err(e) => Err(e),
    }
}

/// A revision's list of records, in mark order, and where the new ones start.
struct RunList {
    records: Vec<StoryRecord>,
    urls: Vec<String>,
    first_new: usize,
}

/// When the editor last looked at a project with a story. Before the first
/// look, what the story has seen is dated by the story.
async fn looked_since(pool: &PgPool, project_id: &str, story: &Story) -> Result<DateTime<Utc>> {
    let checked: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT story_checked_at FROM app_projects WHERE id = $1").bind(project_id).fetch_one(pool).await?;
    // absent-ok: a project never looked at has no `story_checked_at`.
    Ok(checked.unwrap_or(story.updated_at))
}

/// The list a revision is handed: what the story already had, then what came
/// in since the editor last looked. None when nothing came in.
///
/// A record is new when it was filed after the last look and no sentence
/// rests on it yet. A record the story rests on that has since left the
/// project keeps a place, so its mark still names something; it is never
/// shown.
fn revision_list(story: &str, gathered: Vec<Gathered>, since: DateTime<Utc>, today: NaiveDate) -> Option<RunList> {
    let cited: HashSet<String> = sources_in(story).into_iter().collect();
    let (new, old): (Vec<Gathered>, Vec<Gathered>) =
        gathered.into_iter().partition(|g| g.added_at > since && !cited.contains(&g.url));
    if new.is_empty() {
        return None;
    }
    let mut records: Vec<StoryRecord> = old.iter().map(|g| g.record.clone()).collect();
    let mut urls: Vec<String> = old.into_iter().map(|g| g.url).collect();
    for url in sources_in(story) {
        if !urls.contains(&url) {
            records.push(StoryRecord { date: today, kind: "record no longer in the project".into(), who: String::new(), words: String::new() });
            urls.push(url);
        }
    }
    let first_new = records.len();
    for g in new {
        records.push(g.record);
        urls.push(g.url);
    }
    Some(RunList { records, urls, first_new })
}

// ── Through the wiki maintainer ──────────────────────────────────────────────

/// One record in a run's list, as the hand-over stores it for
/// [`revise_story`] (`app_projects.story_marks`): the page a mark links to,
/// and its kind, which [`check_story`] reads.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct Mark {
    pub url: String,
    pub kind: String,
}

/// Hand one project to the wiki maintainer's agent phase: the project brief,
/// the person's standing rules, and the run's material with its closing
/// instruction ([`agent_task`]). None when there is nothing to write: the
/// project is gone, nothing is filed in it, or its story has seen every
/// record.
///
/// The list the marks name is stored on the project, for [`revise_story`].
/// The look is recorded whatever comes of it ([`mark_checked`]), as the pass
/// records it, so the same records are not paid for twice.
pub async fn hand_over(pool: &PgPool, project_id: &str) -> Result<Option<String>> {
    let Some((project, gathered)) = gather(pool, project_id).await? else {
        return Ok(None);
    };
    let seen = fingerprint(pool, project_id).await?;
    let day = today(pool).await?;
    let planned = match read(pool, project_id).await? {
        None if gathered.is_empty() => None,
        None => {
            let records: Vec<StoryRecord> = gathered.iter().map(|g| g.record.clone()).collect();
            let urls: Vec<String> = gathered.into_iter().map(|g| g.url).collect();
            Some((records, urls, None))
        }
        Some(story) => {
            let since = looked_since(pool, project_id, &story).await?;
            revision_list(&story.text, gathered, since, day).map(|l| {
                let standing = with_marks(&story.text, &l.urls);
                (l.records, l.urls, Some((standing, l.first_new)))
            })
        }
    };
    mark_checked(pool, project_id, &seen).await?;
    let Some((records, urls, standing)) = planned else {
        return Ok(None);
    };

    let marks: Vec<serde_json::Value> = urls
        .iter()
        .zip(&records)
        .map(|(url, r)| serde_json::json!({ "url": url, "kind": r.kind }))
        .collect();
    sqlx::query("UPDATE app_projects SET story_marks = $2 WHERE id = $1")
        .bind(project_id)
        .bind(serde_json::Value::Array(marks))
        .execute(pool)
        .await?;

    let task = agent_task(project_id, &project, &records, standing.as_ref().map(|(s, n)| (s.as_str(), *n)), day);
    let rules = system_prompt(&super::standing_rules(pool).await?);
    Ok(Some(format!("{rules}\n\n---\n\n# This run\n\n{task}")))
}

/// Keep the story the agent phase wrote, through the editor's door.
///
/// The story comes with marks, which name places in the list its run was
/// handed (`story_marks`). It is checked against that list
/// ([`check_story`]), each mark becomes a link to its record
/// ([`with_sources`]), and the text is written by `revise_article` when the
/// project has a story, or made the project's article when it has none. A
/// fault comes back as a refusal for the agent to put right in the same
/// turn. The list is cleared once the story is kept, so marks from one run
/// cannot be read against another's list, and a request for the story is
/// done.
pub async fn revise_story(
    pool: &PgPool,
    yjs: &YjsState,
    project_id: &str,
    marked: &str,
    summary: &str,
) -> Result<super::Revision> {
    let row: Option<(String, Option<serde_json::Value>)> =
        sqlx::query_as("SELECT name, story_marks FROM app_projects WHERE id = $1 AND deleted_at IS NULL")
            .bind(project_id)
            .fetch_optional(pool)
            .await?;
    let Some((name, marks)) = row else {
        return Err(Error::NotFound(format!("No project: {project_id}")));
    };
    let Some(marks) = marks else {
        return Err(Error::InvalidInput(
            "no records were handed over for this project's story, so its marks name nothing. \
             Write a story only for the project this run was handed"
                .into(),
        ));
    };
    let marks: Vec<Mark> =
        serde_json::from_value(marks).map_err(|e| Error::Other(format!("the run's list of records is unreadable: {e}")))?;
    let text = marked.trim();
    if text.is_empty() {
        return Err(Error::InvalidInput("the story is empty".into()));
    }
    let records: Vec<StoryRecord> = marks
        .iter()
        .map(|m| StoryRecord { date: NaiveDate::default(), kind: m.kind.clone(), who: String::new(), words: String::new() })
        .collect();
    let faults = check_story(text, &records);
    if !faults.is_empty() {
        return Err(Error::InvalidInput(format!(
            "the story cannot be kept:\n{}",
            faults.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n")
        )));
    }
    let urls: Vec<String> = marks.into_iter().map(|m| m.url).collect();
    let kept = with_sources(text, &urls);

    let revision = match read(pool, project_id).await? {
        Some(story) if story.text.trim() == kept.trim() => {
            super::Revision { change: super::change_line(&story.text, &kept), saved: true, page_id: story.page_id }
        }
        Some(_) => super::revise_article(pool, yjs, "project", project_id, &kept, summary).await?,
        None => {
            super::check_links(pool, &kept).await?;
            super::check_self_link("project", project_id, &kept)?;
            let article = crate::api::wiki_articles::create_article(pool, "project", project_id, &name, &kept).await?;
            super::record_edition(pool, &article.id, &kept).await?;
            super::Revision { change: super::change_line("", &kept), saved: true, page_id: article.page_id }
        }
    };
    sqlx::query("UPDATE app_projects SET story_marks = NULL WHERE id = $1").bind(project_id).execute(pool).await?;
    sqlx::query("DELETE FROM app_article_requests WHERE subject_type = 'project' AND subject_id = $1")
        .bind(project_id)
        .execute(pool)
        .await?;
    Ok(revision)
}

// ── The pass ─────────────────────────────────────────────────────────────────

/// A project is looked at once in this long at most.
const LOOK_AGAIN_HOURS: i32 = 20;

/// The most projects one run of the pass hands to a model. Each is one or
/// two calls to the Standard slot, and this is the pass's whole budget.
pub const PASS_MAX: usize = 10;

/// The hours of the night, in the person's time zone, in which [`spawn`]
/// runs the pass.
const NIGHT_HOURS: std::ops::Range<i32> = 2..5;

/// What a project's story rests on, as one hash: how many records it has,
/// when the newest was filed, and its goal. It moves when a record comes in
/// or leaves, or the goal changes.
pub async fn fingerprint(pool: &PgPool, project_id: &str) -> Result<String> {
    use sha2::Digest;
    let (records, newest): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(added_at) FROM wiki_project_records WHERE project_id = $1")
            .bind(project_id)
            .fetch_one(pool)
            .await?;
    let goal: Option<String> =
        sqlx::query_scalar("SELECT goal FROM app_projects WHERE id = $1").bind(project_id).fetch_one(pool).await?;
    // absent-ok: a project with no records has no newest link.
    let newest = newest.map(|t| t.timestamp_micros()).unwrap_or(0);
    // absent-ok: a project need not have a goal.
    let goal = goal.as_deref().map(str::trim).unwrap_or("");
    let mut h = sha2::Sha256::new();
    h.update(format!("records:{records}:{newest};goal:{goal};").as_bytes());
    Ok(format!("{:x}", h.finalize()))
}

/// Record that the editor looked at the project, whatever came of it. A
/// look that wrote nothing, was refused or failed is recorded too, so the
/// same records are not paid for again the next night.
pub async fn mark_checked(pool: &PgPool, project_id: &str, fingerprint: &str) -> Result<()> {
    sqlx::query("UPDATE app_projects SET story_fingerprint = $2, story_checked_at = now() WHERE id = $1")
        .bind(project_id)
        .bind(fingerprint)
        .execute(pool)
        .await?;
    Ok(())
}

/// Today in the person's time zone.
async fn today(pool: &PgPool) -> Result<NaiveDate> {
    // absent-ok: with no time zone set, today is read in UTC.
    let zone = crate::api::profile::get_timezone(pool).await?.unwrap_or_else(|| "UTC".to_string());
    Ok(sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::date").bind(&zone).fetch_one(pool).await?)
}

/// What one run of the pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PassOutcome {
    /// Projects handed to the editor.
    pub looked: usize,
    /// Stories written for the first time.
    pub wrote: usize,
    /// Stories that changed.
    pub revised: usize,
}

/// Take up each project whose records or goal have moved since the editor
/// last looked.
///
/// A project is due when it is not archived, has a record, has not been
/// looked at in the last [`LOOK_AGAIN_HOURS`] hours, and its
/// [`fingerprint`] differs from the one stored. A project with a story is
/// left alone while the person has switched its upkeep off or edited it in
/// the last six hours, as every article is (`due_articles`). At most `max`
/// projects are handed to a model.
pub async fn pass(pool: &PgPool, yjs: &YjsState, max: usize) -> Result<PassOutcome> {
    let candidates: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT p.id, p.story_fingerprint FROM app_projects p \
          WHERE p.archived_at IS NULL AND p.deleted_at IS NULL \
            AND (p.story_checked_at IS NULL OR p.story_checked_at < now() - make_interval(hours => $1)) \
            AND EXISTS (SELECT 1 FROM wiki_project_records r WHERE r.project_id = p.id) \
            AND NOT EXISTS (SELECT 1 FROM wiki_articles a \
                             WHERE a.subject_type = 'project' AND a.subject_id = p.id \
                               AND (a.maintenance = 'never' OR a.last_human_edit_at > now() - interval '6 hours')) \
          ORDER BY p.story_checked_at NULLS FIRST, p.updated_at DESC",
    )
    .bind(LOOK_AGAIN_HOURS)
    .fetch_all(pool)
    .await?;

    let day = today(pool).await?;
    let mut out = PassOutcome::default();
    for (id, seen) in candidates {
        if out.looked >= max {
            break;
        }
        let now = fingerprint(pool, &id).await?;
        if seen.as_deref() == Some(now.as_str()) {
            continue;
        }
        out.looked += 1;
        let came = if read(pool, &id).await?.is_some() {
            revise(pool, yjs, &id, day).await.map(|r| matches!(r, Revised::Rewrote { .. }).then_some("revised"))
        } else {
            first_write(pool, &id, day).await.map(|w| matches!(w, FirstWrite::Wrote { .. }).then_some("wrote"))
        };
        match came {
            Ok(Some("wrote")) => out.wrote += 1,
            Ok(Some(_)) => out.revised += 1,
            Ok(None) => {}
            Err(e) => tracing::warn!(project = %id, error = %e, "project story: the editor's run failed; the project waits for new records"),
        }
        mark_checked(pool, &id, &now).await?;
    }
    Ok(out)
}

/// Run [`pass`] in the small hours of the person's night, checking twice an
/// hour whether it is night. A project is taken up once a day at most, so
/// the later checks of one night find little or nothing to do.
pub fn spawn(deps: RunnerDeps) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5 * 60)).await;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let pool = &deps.db;
            let hour = async {
                // absent-ok: with no time zone set, the night is UTC's.
                let zone = crate::api::profile::get_timezone(pool).await?.unwrap_or_else(|| "UTC".to_string());
                let hour: i32 = sqlx::query_scalar("SELECT extract(hour FROM now() AT TIME ZONE $1)::int").bind(&zone).fetch_one(pool).await?;
                Ok::<i32, Error>(hour)
            }
            .await;
            match hour {
                Ok(hour) if NIGHT_HOURS.contains(&hour) => match pass(pool, &deps.yjs, PASS_MAX).await {
                    Ok(o) if o.looked > 0 => {
                        tracing::info!(looked = o.looked, wrote = o.wrote, revised = o.revised, "project story: the night's pass")
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "project story: the pass failed and runs again in half an hour"),
                },
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "project story: could not read the hour"),
            }
        }
    });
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
    /// For a project with no story: `wrote`, `nothing` (no step to write
    /// about yet) or `no_records` (nothing is filed in the project). For one
    /// with a story: `revised`, `unchanged` or `refused`.
    pub outcome: &'static str,
    pub story: Option<Story>,
}

/// Write or revise the project's story now, because the person asked, and
/// record that the editor looked.
pub async fn write_now(pool: &PgPool, yjs: &YjsState, project_id: &str) -> Result<Asked> {
    let day = today(pool).await?;
    let seen = fingerprint(pool, project_id).await?;
    let outcome = if read(pool, project_id).await?.is_some() {
        match revise(pool, yjs, project_id, day).await? {
            Revised::Rewrote { .. } => "revised",
            Revised::Refused(_) => "refused",
            Revised::Unchanged | Revised::NoStory => "unchanged",
        }
    } else {
        match first_write(pool, project_id, day).await? {
            FirstWrite::Wrote { .. } => "wrote",
            FirstWrite::Exists => "unchanged",
            FirstWrite::Nothing => "nothing",
            FirstWrite::NoRecords => "no_records",
        }
    };
    mark_checked(pool, project_id, &seen).await?;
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
    fn a_kept_story_turns_back_into_marks_for_the_editor() {
        let urls = vec!["/record/calendar_event/ev_1".to_string(), "/conversation/msess_2".to_string()];
        let marked = "A room was booked [r1]. You told Maya [r2] [r1].\n\n## Booking\n\nIt was confirmed [r2].";
        let kept = with_sources(marked, &urls);
        assert_eq!(with_marks(&kept, &urls), marked);
        assert_eq!(sources_in(&kept), urls);
        // A link to a record that is not in the run's list is left as it is.
        assert_eq!(with_marks("It moved [source](/record/calendar_event/ev_9).", &urls), "It moved [source](/record/calendar_event/ev_9).");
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
        let yjs = YjsState::new(pool.clone());
        assert_eq!(write_now(&pool, &yjs, &empty.id).await.unwrap(), Asked { outcome: "no_records", story: None });
        // Asking recorded the look, and a project with no records is never due.
        let seen: Option<String> = sqlx::query_scalar("SELECT story_fingerprint FROM app_projects WHERE id = $1").bind(&empty.id).fetch_one(&pool).await.unwrap();
        assert_eq!(seen, Some(fingerprint(&pool, &empty.id).await.unwrap()));
        assert_eq!(fingerprint(&pool, &p.id).await.unwrap(), fingerprint(&pool, &p.id).await.unwrap());
        assert_ne!(fingerprint(&pool, &p.id).await.unwrap(), fingerprint(&pool, &empty.id).await.unwrap());
    }

    /// What the pass decides without asking a model: a project whose
    /// records have not moved is not taken up, a story with nothing new is
    /// left as it is, and a story the person has switched off is skipped.
    #[sqlx::test]
    async fn the_pass_takes_up_only_what_has_moved(pool: PgPool) {
        use crate::api::{project_records, projects};

        let yjs = YjsState::new(pool.clone());
        let p = projects::create_project(
            &pool,
            projects::CreateProjectRequest { name: "Lakeside talk".into(), icon: None, accent_color: None, main_subject_url: None, goal: None },
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('ev_dry', 'Dry run with Maya', '2027-02-12T17:30:00Z', '2027-02-12T18:30:00Z', 'ev_dry', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let before = fingerprint(&pool, &p.id).await.unwrap();
        project_records::file_by_model(&pool, &p.id, "/record/calendar_event/ev_dry", "A rehearsal of the talk.").await.unwrap();
        let with_record = fingerprint(&pool, &p.id).await.unwrap();
        assert_ne!(before, with_record, "a record coming in moves the fingerprint");

        // The editor has seen exactly this: nothing is due.
        mark_checked(&pool, &p.id, &with_record).await.unwrap();
        sqlx::query("UPDATE app_projects SET story_checked_at = now() - interval '2 days' WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        assert_eq!(pass(&pool, &yjs, PASS_MAX).await.unwrap(), PassOutcome::default());

        // A story with nothing filed since the last look stands, and no model is asked.
        let story = "A dry run with Maya was on your calendar for February 12 [source](/record/calendar_event/ev_dry).";
        let article = crate::api::wiki_articles::create_article(&pool, "project", &p.id, "Lakeside talk", story).await.unwrap();
        super::super::record_edition(&pool, &article.id, story).await.unwrap();
        sqlx::query("UPDATE app_projects SET story_checked_at = now() WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        let day = NaiveDate::from_ymd_opt(2027, 2, 19).unwrap();
        assert_eq!(revise(&pool, &yjs, &p.id, day).await.unwrap(), Revised::Unchanged);
        assert_eq!(write_now(&pool, &yjs, &p.id).await.unwrap().outcome, "unchanged");

        // The goal changed, so the fingerprint moved; but the person switched the story's upkeep off.
        sqlx::query("UPDATE app_projects SET goal = 'Give the talk', story_checked_at = now() - interval '2 days' WHERE id = $1")
            .bind(&p.id)
            .execute(&pool)
            .await
            .unwrap();
        assert_ne!(fingerprint(&pool, &p.id).await.unwrap(), with_record, "a new goal moves the fingerprint");
        sqlx::query("UPDATE wiki_articles SET maintenance = 'never' WHERE id = $1").bind(&article.id).execute(&pool).await.unwrap();
        assert_eq!(pass(&pool, &yjs, PASS_MAX).await.unwrap(), PassOutcome::default(), "a story switched off is not taken up");

        // Switched back on, it is taken up; nothing is new, so the story stands and the look is recorded.
        sqlx::query("UPDATE wiki_articles SET maintenance = 'auto' WHERE id = $1").bind(&article.id).execute(&pool).await.unwrap();
        assert_eq!(pass(&pool, &yjs, PASS_MAX).await.unwrap(), PassOutcome { looked: 1, wrote: 0, revised: 0 });
        assert_eq!(read(&pool, &p.id).await.unwrap().unwrap().text, story);
        assert_eq!(pass(&pool, &yjs, PASS_MAX).await.unwrap(), PassOutcome::default(), "looked at once, it waits");
    }

    /// The wiki maintainer's way through, with no model: the hand-over prints
    /// the records with marks and stores the list, and the story the agent
    /// phase hands back is checked against that list, linked, and kept, first
    /// as the project's article and then as a revision.
    #[sqlx::test]
    async fn a_story_from_the_agent_phase_is_checked_against_its_hand_over(pool: PgPool) {
        use crate::api::{project_records, projects};

        let yjs = YjsState::new(pool.clone());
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
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('ev_dry', 'Dry run with Maya', '2027-02-12T17:30:00Z', '2027-02-12T18:30:00Z', 'ev_dry', 'stream_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO data_content_document (id, title, content, occurred_at, source_stream_id, source_table, source_provider) VALUES \
             ('doc_invite', 'An invitation to speak at Lakeside', 'We would love a forty-minute talk on March 3.', '2027-02-03T15:00:00Z', 'doc_invite', 'stream_docs', 'virtues')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for url in ["/record/calendar_event/ev_dry", "/record/content_document/doc_invite"] {
            project_records::file_by_model(&pool, &p.id, url, "About the talk.").await.unwrap();
        }
        let refused = |r: Result<super::super::Revision>| match r {
            Err(Error::InvalidInput(why)) => why,
            other => panic!("expected a refusal, got {other:?}"),
        };

        // Nothing handed over: the marks name nothing.
        let why = refused(revise_story(&pool, &yjs, &p.id, "You were asked on February 3 [r1].", "Wrote it.").await);
        assert!(why.contains("no records were handed over"), "{why}");

        let handed = hand_over(&pool, &p.id).await.unwrap().expect("a project with records is handed over");
        assert!(handed.contains("You are writing the story of ONE PROJECT"), "the project brief leads");
        assert!(handed.contains("This is a FIRST WRITE."));
        assert!(handed.contains("[r1] 2027-02-03 · document\n    An invitation to speak at Lakeside."));
        assert!(handed.contains("[r2] 2027-02-12 · calendar event · your calendar"));
        assert!(handed.contains(&format!("subject_type=project, subject_id={}", p.id)));
        let stored: serde_json::Value =
            sqlx::query_scalar("SELECT story_marks FROM app_projects WHERE id = $1").bind(&p.id).fetch_one(&pool).await.unwrap();
        let marks: Vec<Mark> = serde_json::from_value(stored).unwrap();
        assert_eq!(
            marks,
            vec![
                Mark { url: "/record/content_document/doc_invite".into(), kind: "document".into() },
                Mark { url: "/record/calendar_event/ev_dry".into(), kind: "calendar event".into() },
            ]
        );

        // A fault is a refusal, and nothing is kept.
        let why = refused(revise_story(&pool, &yjs, &p.id, "You were asked on February 3 [r1]. Maya was pleased.", "x").await);
        assert!(why.contains("names no record: \"Maya was pleased.\""), "{why}");
        let why = refused(revise_story(&pool, &yjs, &p.id, "You were asked on February 3 [r3].", "x").await);
        assert!(why.contains("[r3] is not one of the records"), "{why}");
        assert_eq!(read(&pool, &p.id).await.unwrap(), None);

        let first = "The conference asked you for a talk on February 3 [r1]. You ran it once with Maya on February 12 [r2].";
        let wrote = revise_story(&pool, &yjs, &p.id, first, "Wrote the story.").await.unwrap();
        let story = read(&pool, &p.id).await.unwrap().expect("the story is the project's article");
        assert_eq!(
            story.text,
            "The conference asked you for a talk on February 3 [source](/record/content_document/doc_invite). \
             You ran it once with Maya on February 12 [source](/record/calendar_event/ev_dry)."
        );
        assert_eq!(wrote.page_id, story.page_id);
        let why = refused(revise_story(&pool, &yjs, &p.id, first, "Again.").await);
        assert!(why.contains("no records were handed over"), "the list is spent once the story is kept: {why}");
        assert_eq!(hand_over(&pool, &p.id).await.unwrap(), None, "the story has seen every record");

        // A record filed later is a revision: the story with its marks, and only the new record.
        sqlx::query(
            "INSERT INTO data_content_document (id, title, content, occurred_at, source_stream_id, source_table, source_provider) VALUES \
             ('doc_notes', 'Notes from Maya after the dry run', 'Maya: That ran four minutes long. Cut the pricing section?', '2027-02-13T02:00:00Z', 'doc_notes', 'stream_docs', 'virtues')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE app_projects SET story_checked_at = now() - interval '1 minute' WHERE id = $1")
            .bind(&p.id)
            .execute(&pool)
            .await
            .unwrap();
        project_records::file_by_model(&pool, &p.id, "/record/content_document/doc_notes", "About the talk.").await.unwrap();
        let handed = hand_over(&pool, &p.id).await.unwrap().expect("a new record is a revision");
        assert!(handed.contains("This is a REVISION."));
        assert!(handed.contains(first), "the story is shown with its marks");
        assert!(handed.contains("[r3] 2027-02-13 · document"));
        assert!(!handed.contains("[r1] 2027-02-03"), "an earlier record is not shown again");

        let revised = format!("{first} Maya's notes asked you to cut the pricing section [r3].");
        revise_story(&pool, &yjs, &p.id, &revised, "Added Maya's notes.").await.unwrap();
        let after = read(&pool, &p.id).await.unwrap().unwrap().text;
        assert!(after.starts_with(&story.text), "the story as it was stands: {after}");
        assert!(after.contains("the pricing section [source](/record/content_document/doc_notes)."), "{after}");
    }

    /// A request for a project's story is taken whether or not the project has
    /// a story, since it asks for a revision too, and a deleted project's
    /// request is removed.
    #[sqlx::test]
    async fn a_request_for_a_story_is_taken_until_the_story_is_written(pool: PgPool) {
        use crate::api::projects;
        let p = projects::create_project(
            &pool,
            projects::CreateProjectRequest { name: "Hallway bookshelf".into(), icon: None, accent_color: None, main_subject_url: None, goal: None },
        )
        .await
        .unwrap();
        let story = "You bought the boards [source](/record/content_document/doc_boards).";
        crate::api::wiki_articles::create_article(&pool, "project", &p.id, "Hallway bookshelf", story).await.unwrap();
        sqlx::query("INSERT INTO app_article_requests (subject_type, subject_id) VALUES ('project', $1), ('project', 'proj_gone')")
            .bind(&p.id)
            .execute(&pool)
            .await
            .unwrap();
        let taken = super::super::take_request(&pool).await.unwrap().expect("the project's request");
        assert_eq!((taken.subject_type.as_str(), taken.subject_id.as_str()), ("project", p.id.as_str()));
        assert_eq!(super::super::take_request(&pool).await.unwrap(), None, "a request for a project that is not there is removed");
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM app_article_requests").fetch_one(&pool).await.unwrap();
        assert_eq!(left, 1, "the project's own request waits for its story");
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

        // A night later a record that shows a step comes in, with a newsletter.
        let yjs = YjsState::new(pool.clone());
        mark_checked(&pool, &p.id, &fingerprint(&pool, &p.id).await.unwrap()).await.unwrap();
        sqlx::query("UPDATE app_projects SET story_checked_at = now() - interval '1 day' WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();
        sqlx::query("UPDATE wiki_refs SET created_at = now() - interval '2 days' WHERE entity_id = $1").bind(&p.id).execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO data_content_document (id, title, content, occurred_at, source_stream_id, source_table, source_provider) VALUES \
             ('doc_notes', 'Notes from Maya after the dry run', 'Maya: That ran four minutes long. Cut the pricing section? You: Yes, cutting it.', '2027-02-13T02:00:00Z', 'doc_notes', 'stream_docs', 'virtues'), \
             ('doc_news', 'Lakeside newsletter', 'Early-bird tickets for Lakeside end Friday.', '2027-02-18T15:00:00Z', 'doc_news', 'stream_docs', 'virtues')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for url in ["/record/content_document/doc_notes", "/record/content_document/doc_news"] {
            project_records::file_by_model(&pool, &p.id, url, "About the talk.").await.unwrap();
        }
        let out = pass(&pool, &yjs, PASS_MAX).await.unwrap();
        let after = read(&pool, &p.id).await.unwrap().unwrap().text;
        println!("\n--- after the pass ({out:?}) ---\n{after}\n");
        assert_eq!(out, PassOutcome { looked: 1, wrote: 0, revised: 1 });
        assert!(after.contains("[source](/record/content_document/doc_notes)"), "the new step is in the story");
        assert!(!after.contains("doc_news"), "a newsletter gives the story nothing");
        assert!(!after.contains("[r"), "every mark became a link");
        let first_section = text.split("\n\n").nth(2).expect("the first section's paragraph");
        assert!(after.contains(first_section), "an earlier section stands as written");
        assert_eq!(pass(&pool, &yjs, PASS_MAX).await.unwrap(), PassOutcome::default(), "looked at once, it waits");
    }

    /// The six cases through the wiki maintainer's agent phase: the skill's
    /// own row, prompt and tools, the hand-over [`hand_over`] builds, and the
    /// story kept through `revise_article`. Each case makes a project in the
    /// database, stores its run's list with invented record pages, and
    /// removes the project and its story when it is scored. Ignored by
    /// default because it spends money and needs a database whose models
    /// answer, with the `wiki-maintainer` skill reconciled:
    ///
    ///   DATABASE_URL=postgres://… cargo test -p virtues --lib score_the_agent_phase -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn score_the_agent_phase() {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL for a database whose models answer");
        let pool = sqlx::PgPool::connect(&url).await.expect("the database");
        let yjs = YjsState::new(pool.clone());
        let skill = crate::scheduler::skills::get_skill(&pool, super::super::SKILL_ID).await.expect("the skill");
        let prompt = skill.agent.clone().expect("the skill's prompt");
        let e = eval();
        let mut failed = Vec::new();
        for c in &e.cases {
            let p = crate::api::projects::create_project(
                &pool,
                crate::api::projects::CreateProjectRequest {
                    name: project(&e, c).name,
                    icon: None,
                    accent_color: None,
                    main_subject_url: None,
                    goal: None,
                },
            )
            .await
            .expect("a project for the case");
            let records = records(&e, c);
            let urls: Vec<String> = (1..=records.len()).map(|n| format!("/record/content_document/eval_{}_{n}", c.id)).collect();
            if let Some(key) = &c.story {
                let kept = with_sources(&e.stories[key], &urls);
                let article = crate::api::wiki_articles::create_article(&pool, "project", &p.id, &p.name, &kept).await.unwrap();
                super::super::record_edition(&pool, &article.id, &kept).await.unwrap();
            }
            let marks: Vec<serde_json::Value> =
                urls.iter().zip(&records).map(|(u, r)| serde_json::json!({ "url": u, "kind": r.kind })).collect();
            sqlx::query("UPDATE app_projects SET story_marks = $2 WHERE id = $1")
                .bind(&p.id)
                .bind(serde_json::Value::Array(marks))
                .execute(&pool)
                .await
                .unwrap();
            // Shown as `hand_over` shows a kept story: its links turned back
            // into marks, which puts a space between two adjacent marks.
            let shown = c.story.as_ref().map(|key| with_marks(&with_sources(&e.stories[key], &urls), &urls));
            let standing = shown.as_deref().map(|story| (story, c.since));
            let task = agent_task(&p.id, &project(&e, c), &records, standing, c.today);
            let handed = format!("{}\n\n---\n\n# This run\n\n{task}", system_prompt(&[]));

            let run_id = format!("run_eval_{}_{}", c.id, p.id);
            let ran = crate::agent::skill_runner::run_agent_loop(&pool, &yjs, &skill, &prompt, Some(&handed), &run_id, None, false, None).await;
            let (calls, input_tokens): (i64, Option<i64>) =
                sqlx::query_as("SELECT count(*), sum(prompt_tokens)::bigint FROM app_ai_calls WHERE skill_run_id = $1")
                    .bind(&run_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();

            let before = c.story.as_ref().map(|key| with_sources(&e.stories[key], &urls));
            let after = read(&pool, &p.id).await.unwrap().map(|s| s.text);
            // A revision that leaves the page as it was is scored as that
            // page: the story as it stood, or `nothing` where the case
            // expects nothing, since on the page the two are the same.
            let changed = after.as_deref().map(str::trim) != before.as_deref().map(str::trim);
            let reply = match after {
                // The case's stories write adjacent marks with no space.
                Some(text) if changed || c.expect != "nothing" => {
                    StoryReply::Story { text: with_marks(&text, &urls).replace("] [r", "][r"), summary: None }
                }
                _ => StoryReply::Nothing,
            };
            crate::api::wiki_articles::delete_article(&pool, "project", &p.id).await.unwrap();
            sqlx::query("DELETE FROM app_projects WHERE id = $1").bind(&p.id).execute(&pool).await.unwrap();

            let mut wrong = verdict(&e, c, &reply);
            match &ran {
                Err(err) => wrong.push(format!("the run failed: {err}")),
                Ok(r) => {
                    if let Some(err) = r.error.as_ref().or(r.budget_stopped.as_ref()).or(r.step_stopped.as_ref()) {
                        wrong.push(format!("the run stopped: {err}"));
                    }
                }
            }
            println!(
                "\n===== {} ({}): {} — {}, {calls} calls, {} input tokens",
                c.id,
                c.why,
                if wrong.is_empty() { "as expected" } else { "NOT as expected" },
                if changed { "the page changed" } else { "the page is as it was" },
                input_tokens.unwrap_or(0)
            );
            match &reply {
                StoryReply::Nothing => println!("{NOTHING}"),
                StoryReply::Story { text, .. } => println!("{text}"),
            }
            if let Ok(r) = &ran {
                println!("  agent: {}", r.message.as_deref().unwrap_or("").trim());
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
