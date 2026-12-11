//! `virtues search-eval`: score search against questions whose answers you know.
//!
//! The question set is a file in this server's state root
//! (`evals/questions.jsonl`, see `sessionize::labels::eval_dir`). It names
//! real records, so it stays on the server and never enters the repo. Each line
//! is one question:
//!
//! ```json
//! {"question": "What did David and I decide about the trip?",
//!  "expect": ["communication_message/msg_1", "communication_message/msg_2"]}
//! ```
//!
//! `expect` lists the records a good answer needs, as `<record_type>/<id>` (a
//! record link with or without its `/record/` prefix). Optional fields:
//! `queries` (the phrasings to search, in place of the question), `date_after`
//! and `date_before`.
//!
//! Each run prints, per question, how many expected records came back in the top
//! `k` and the rank of the first, then the set's hit rate, mean recall and mean
//! reciprocal rank. The run is saved beside the set, and the next run prints
//! its change against the last one, so a slice can be scored before and after.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sqlx::PgPool;

use super::ui;
use crate::search::query::SearchOptions;
use crate::search::SemanticSearchEngine;

type CliResult = Result<(), Box<dyn std::error::Error>>;

#[derive(Debug, serde::Deserialize)]
struct Question {
    question: String,
    #[serde(default)]
    queries: Vec<String>,
    expect: Vec<String>,
    date_after: Option<String>,
    date_before: Option<String>,
}

/// One question's result, as a run file keeps it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Scored {
    question: String,
    expected: usize,
    found: usize,
    /// 1-based rank of the first expected record, if any came back.
    first_rank: Option<usize>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Run {
    at: chrono::DateTime<chrono::Utc>,
    k: usize,
    questions: Vec<Scored>,
}

/// The set's three numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Summary {
    hit_rate: f64,
    recall: f64,
    mrr: f64,
}

impl Run {
    fn summary(&self) -> Summary {
        let n = self.questions.len().max(1) as f64;
        let hit_rate = self.questions.iter().filter(|q| q.found > 0).count() as f64 / n;
        let recall = self.questions.iter().map(|q| q.found as f64 / q.expected.max(1) as f64).sum::<f64>() / n;
        let mrr = self.questions.iter().map(|q| q.first_rank.map_or(0.0, |r| 1.0 / r as f64)).sum::<f64>() / n;
        Summary { hit_rate, recall, mrr }
    }
}

pub async fn run(pool: &PgPool, set: Option<PathBuf>, k: u32) -> CliResult {
    let dir = crate::sessionize::labels::eval_dir();
    let set = set.unwrap_or_else(|| dir.join("questions.jsonl"));
    let questions = match read_questions(&set)? {
        Some(q) if !q.is_empty() => q,
        _ => {
            ui::skip(&format!("No questions yet. Write them to {}, one JSON object per line:", set.display()));
            println!(
                "  {{\"question\": \"What did David and I decide about the trip?\", \
                 \"expect\": [\"communication_message/<id>\"]}}"
            );
            return Ok(());
        }
    };

    let k = k.clamp(1, 50) as usize;
    let engine = SemanticSearchEngine::new(Arc::new(pool.clone()));
    let mut scored = Vec::with_capacity(questions.len());

    ui::section(&format!("Search against {} questions, top {k}", questions.len()));
    for q in &questions {
        let queries = if q.queries.is_empty() { vec![q.question.clone()] } else { q.queries.clone() };
        let opts = SearchOptions {
            date_after: q.date_after.clone(),
            date_before: q.date_before.clone(),
            limit: Some(k as i64),
            ..Default::default()
        };
        let results = engine.search_multi(&queries, &opts).await?;
        let returned: Vec<String> = results.iter().map(|r| format!("{}/{}", r.record_type, r.record_id)).collect();
        let s = score(&q.question, &q.expect, &returned);
        let line = format!(
            "{}: {} of {}{}",
            ui::ellipsize_middle(&q.question, 60),
            s.found,
            s.expected,
            s.first_rank.map(|r| format!(", first at {r}")).unwrap_or_default()
        );
        if s.found == s.expected {
            ui::ok(&line);
        } else if s.found > 0 {
            ui::warn(&line);
        } else {
            ui::err(&line);
        }
        scored.push(s);
    }

    let this = Run { at: chrono::Utc::now(), k, questions: scored };
    let now = this.summary();
    ui::section("Summary");
    let previous = last_run(&dir, k)?;
    let change = |now: f64, then: Option<f64>| match then {
        Some(t) => format!("{now:.2} ({:+.2} since the last run)", now - t),
        None => format!("{now:.2}"),
    };
    let then = previous.as_ref().map(Run::summary);
    ui::kv("Questions with any expected record", &change(now.hit_rate, then.map(|s| s.hit_rate)));
    ui::kv("Mean recall", &change(now.recall, then.map(|s| s.recall)));
    ui::kv("Mean reciprocal rank", &change(now.mrr, then.map(|s| s.mrr)));

    let runs = dir.join("runs");
    std::fs::create_dir_all(&runs)?;
    let path = runs.join(format!("search-{}.json", this.at.format("%Y%m%dT%H%M%SZ")));
    std::fs::write(&path, serde_json::to_string_pretty(&this)?)?;
    ui::ok(&format!("Saved this run to {}.", path.display()));
    Ok(())
}

/// The questions in `path`, or `None` when the file does not exist yet.
fn read_questions(path: &Path) -> Result<Option<Vec<Question>>, Box<dyn std::error::Error>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let q: Question = serde_json::from_str(line).map_err(|e| format!("{} line {}: {e}", path.display(), n + 1))?;
        if q.expect.is_empty() {
            return Err(format!("{} line {}: `expect` is empty", path.display(), n + 1).into());
        }
        out.push(q);
    }
    Ok(Some(out))
}

/// The newest saved run with the same `k`, to compare against.
fn last_run(dir: &Path, k: usize) -> Result<Option<Run>, Box<dyn std::error::Error>> {
    let runs = dir.join("runs");
    let entries = match std::fs::read_dir(&runs) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut names: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("search-")))
        .collect();
    // The names carry a sortable UTC time, so the newest sorts last.
    names.sort();
    for path in names.into_iter().rev() {
        let run: Run = serde_json::from_str(&std::fs::read_to_string(&path)?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if run.k == k {
            return Ok(Some(run));
        }
    }
    Ok(None)
}

/// A record link as `<record_type>/<id>`, from either form `expect` accepts.
fn normalize(link: &str) -> String {
    link.trim().trim_start_matches("/record/").to_string()
}

fn score(question: &str, expect: &[String], returned: &[String]) -> Scored {
    let expect: Vec<String> = expect.iter().map(|e| normalize(e)).collect();
    let ranks: Vec<usize> = returned
        .iter()
        .enumerate()
        .filter(|(_, r)| expect.contains(r))
        .map(|(i, _)| i + 1)
        .collect();
    Scored { question: question.to_string(), expected: expect.len(), found: ranks.len(), first_rank: ranks.first().copied() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn a_record_link_counts_with_or_without_its_prefix() {
        let got = score(
            "q",
            &s(&["/record/communication_message/msg_a", "communication_message/msg_b"]),
            &s(&["page/p1", "communication_message/msg_b", "communication_message/msg_a"]),
        );
        assert_eq!((got.expected, got.found, got.first_rank), (2, 2, Some(2)));
    }

    #[test]
    fn nothing_found_has_no_rank() {
        let got = score("q", &s(&["email/e1"]), &s(&["page/p1"]));
        assert_eq!((got.found, got.first_rank), (0, None));
    }

    #[test]
    fn the_summary_averages_over_questions() {
        let run = Run {
            at: chrono::Utc::now(),
            k: 10,
            questions: vec![
                Scored { question: "a".into(), expected: 2, found: 1, first_rank: Some(2) },
                Scored { question: "b".into(), expected: 1, found: 0, first_rank: None },
            ],
        };
        let sum = run.summary();
        assert_eq!(sum.hit_rate, 0.5);
        assert_eq!(sum.recall, 0.25);
        assert_eq!(sum.mrr, 0.25);
    }

    #[test]
    fn a_missing_set_is_none_and_an_empty_expect_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_questions(&dir.path().join("none.jsonl")).unwrap().is_none());
        let path = dir.path().join("q.jsonl");
        std::fs::write(&path, "{\"question\": \"q\", \"expect\": []}\n").unwrap();
        assert!(read_questions(&path).is_err());
    }

    #[test]
    fn the_last_run_is_the_newest_with_the_same_k() {
        let dir = tempfile::tempdir().unwrap();
        let runs = dir.path().join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        for (name, k, q) in [("search-20260101T000000Z.json", 10, "old"), ("search-20260102T000000Z.json", 10, "new"), ("search-20260103T000000Z.json", 5, "other k")] {
            let run = Run { at: chrono::Utc::now(), k, questions: vec![Scored { question: q.into(), expected: 1, found: 1, first_rank: Some(1) }] };
            std::fs::write(runs.join(name), serde_json::to_string(&run).unwrap()).unwrap();
        }
        let last = last_run(dir.path(), 10).unwrap().unwrap();
        assert_eq!(last.questions[0].question, "new");
    }
}
