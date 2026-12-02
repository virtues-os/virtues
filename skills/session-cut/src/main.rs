//! session_cut: records cut into conversations and runs of browsing.
//!
//! The subprocess wrapper for `virtues::sessionize::run_pass`, which holds the
//! work and says what it cuts. It runs after entity resolution, after a chat
//! import, and every 15 minutes (`skills/session-cut/SKILL.md`). The schedule
//! is what closes a conversation that went quiet, because no new record
//! announces that.
//!
//! Where each kind's last pass left off is kept in this skill's state as
//! `cursors`; the runner saves it only when the run succeeds. A pass that
//! covers rows a second time cuts them the same way, so that is safe.
//!
//! It calls no model. The `semantic-resolution` skill reads each conversation
//! once it has been quiet for an hour (`agents/plan/resolution-pipeline-plan.md`).

use anyhow::Result;
use virtues::sessionize::{self, Cursors, Kind, PassReport};
use virtues_helpers::{connect_from_env, output_with_records, read_input};

/// Where the cursors live in this skill's state.
const CURSORS_KEY: &str = "cursors";

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-session_cut").await?;

    // Absent on the first run, and unreadable after a change to their shape.
    // Either way each kind resumes from its newest write, which only repeats
    // work.
    let mut cursors: Cursors = input
        .config
        .get(CURSORS_KEY)
        .filter(|v| !v.is_null())
        .and_then(|v| match serde_json::from_value(v.clone()) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::warn!(error = %e, "stored cursors unreadable; resuming from the newest writes");
                None
            }
        })
        .unwrap_or_default();

    let report = sessionize::run_pass(&pool, &mut cursors).await;
    input.config[CURSORS_KEY] = serde_json::to_value(&cursors)?;

    let records = report.cut.values().sum::<usize>() + report.browsing_runs + report.audio_days;
    output_with_records(&summary(&report), &input.config, records as i64)
}

/// The run's one-line summary: what was cut and what failed.
fn summary(report: &PassReport) -> String {
    let count = |n: usize, kind: Kind| format!("{n} {}", noun(kind, n));
    let cut: Vec<String> = Kind::ALL
        .into_iter()
        .filter_map(|k| report.cut.get(&k).copied().filter(|n| *n > 0).map(|n| count(n, k)))
        .collect();
    let mut clauses = vec![if cut.is_empty() { "no conversations to cut".to_string() } else { format!("cut {}", list(&cut)) }];
    if report.browsing_runs > 0 {
        clauses.push(format!("wrote {} {} of browsing", report.browsing_runs, plural(report.browsing_runs, "run", "runs")));
    }
    if report.audio_days > 0 {
        clauses.push(format!("cut {} old audio {} again", report.audio_days, plural(report.audio_days, "day", "days")));
    }
    for kind in Kind::ALL {
        if let Some(n) = report.failed.get(&kind).copied().filter(|n| *n > 0) {
            clauses.push(format!("{} failed and {} tried again next run", count(n, kind), plural(n, "is", "are")));
        }
    }
    clauses.extend(report.notes.iter().cloned());
    clauses.join("; ")
}

fn noun(kind: Kind, n: usize) -> &'static str {
    match kind {
        Kind::Messages => plural(n, "message conversation", "message conversations"),
        Kind::Email => plural(n, "email thread", "email threads"),
        Kind::AiChat => plural(n, "AI chat", "AI chats"),
        Kind::Audio => plural(n, "recorded conversation", "recorded conversations"),
    }
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

/// "a", "a and b", "a, b and c".
fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_run_says_so() {
        assert_eq!(summary(&PassReport::default()), "no conversations to cut");
    }

    #[test]
    fn a_busy_run_names_each_part() {
        let mut report = PassReport::default();
        report.cut.insert(Kind::Messages, 3);
        report.cut.insert(Kind::Email, 1);
        report.cut.insert(Kind::AiChat, 0);
        report.failed.insert(Kind::Messages, 1);
        report.browsing_runs = 2;
        report.notes.push("browsing check failed: invented".to_string());
        assert_eq!(
            summary(&report),
            "cut 3 message conversations and 1 email thread; wrote 2 runs of browsing; \
             1 message conversation failed and is tried again next run; browsing check failed: invented"
        );
    }
}
