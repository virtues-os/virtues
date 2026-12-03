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
//! This module is the part that needs no storage: the prompt
//! ([`system_prompt`]), the run's material ([`run_task`]), reading the reply
//! ([`read_reply`]) and checking it ([`check_story`]). Nothing writes, keeps
//! or schedules a story yet. The marks are positions in one run's list, so
//! whatever keeps a story must keep each sentence's records by their urls.
//!
//! Three of the brief's rules are checked in code as well, because a model
//! weighs a prompt rule against its other rules and cannot weigh a refusal:
//! a sentence with no mark, a mark that was not handed over, and a sentence
//! that rests on recordings alone (a recording does not say who spoke).

use chrono::NaiveDate;

use super::{sentences, with_brief};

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
    /// Who it is with or from.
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
        t.push_str(&format!(
            "[{}] {} · {} · {}\n    {}\n",
            mark(i),
            r.date,
            r.kind,
            r.who,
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
