//! semantic_resolution: one read of each conversation once it goes quiet.
//!
//! The subprocess wrapper for `virtues::sessionize::summaries::run_background_pass`,
//! which holds the work: one Lite call per message conversation, email thread,
//! AI chat or recorded conversation with two or more voices, which writes its title, summary, headings and `continues` link,
//! files it into your projects, links it to the people, places, organizations
//! and objects it is about, and offers the tasks it holds in your Inbox.
//! The prompt is `references/conversation.md` beside this folder's SKILL.md.
//!
//! It runs every 15 minutes, and the skill's gate keeps it from starting when
//! no conversation is due and no new record waits. A conversation is due when
//! it has been quiet for an hour and has not been read since it last grew.
//! The order of the steps before it is in
//! `agents/plan/resolution-pipeline-plan.md`.
//!
//! After the conversations it files the single records that arrived since
//! its last run into the projects they are clearly about
//! (`virtues::api::project_records::file_new_records`): calendar events,
//! transactions, saved links, documents and photo favorites. Where it read to
//! is kept in this skill's state.

use anyhow::Result;
use virtues::api::project_records::{self, FiledNew, ReadThrough};
use virtues::sessionize::{arcs, summaries, Kind};
use virtues_helpers::{connect_from_env, output_with_records, read_input};

/// Where the new-records step read to, in this skill's state.
const RECORDS_KEY: &str = "records_through";

#[tokio::main]
async fn main() -> Result<()> {
    virtues_skills::init_tracing();

    let mut input = read_input()?;
    let pool = connect_from_env("virtues-action-semantic_resolution").await?;

    let mut total = summaries::PassOutcome::default();
    let mut notes: Vec<String> = Vec::new();
    for kind in Kind::READ {
        match summaries::run_background_pass(&pool, kind).await {
            Ok(o) => {
                total.asked += o.asked;
                total.written += o.written;
                total.tasks_offered += o.tasks_offered;
                total.linked += o.linked;
                total.questions += o.questions;
                total.moved += o.moved;
                total.failed += o.failed;
            }
            Err(e) => {
                tracing::warn!(kind = kind.record_type(), error = %e, "conversations not read");
                notes.push(format!("{} not read: {e}", noun(kind)));
            }
        }
    }

    // A chain of conversations that continue each other and are filed
    // nowhere is offered as a suggestion, at most one a day. It reads the
    // `continues` links the reads above write.
    if let Err(e) = arcs::suggest(&pool).await {
        tracing::warn!(error = %e, "linked conversations not checked");
        notes.push(format!("linked conversations not checked: {e}"));
    }

    // Absent on the first run, and unreadable after a change to its shape.
    // Either way the step starts from now, and earlier records are left to a
    // project's look back.
    let mut through: Option<ReadThrough> =
        input.config.get(RECORDS_KEY).filter(|v| !v.is_null()).and_then(|v| serde_json::from_value(v.clone()).ok());
    let filed = match project_records::file_new_records(&pool, &mut through).await {
        Ok(filed) => filed,
        Err(e) => {
            tracing::warn!(error = %e, "new records not filed");
            notes.push(format!("new records not filed: {e}"));
            FiledNew::default()
        }
    };
    input.config[RECORDS_KEY] = serde_json::to_value(&through)?;

    output_with_records(&summary(&total, filed, &notes), &input.config, (total.asked + filed.read) as i64)
}

/// The run's one-line summary.
fn summary(o: &summaries::PassOutcome, filed: FiledNew, notes: &[String]) -> String {
    let mut clauses = vec![if o.asked == 0 {
        "no conversations to read".to_string()
    } else {
        format!("read {} {}", o.asked, plural(o.asked, "conversation", "conversations"))
    }];
    if o.written > 0 {
        clauses.push(format!("titled {}", o.written));
    }
    if o.linked > 0 {
        clauses.push(format!("linked {} to what {} about", o.linked, plural(o.asked, "it is", "they are")));
    }
    if o.questions > 0 {
        clauses.push(format!("asked who {} {} in the Inbox", o.questions, plural(o.questions, "name means", "names mean")));
    }
    if o.tasks_offered > 0 {
        clauses.push(format!("offered {} {}", o.tasks_offered, plural(o.tasks_offered, "task", "tasks")));
    }
    if o.moved > 0 {
        clauses.push(format!("{} changed while being read and {} read again later", o.moved, plural(o.moved, "is", "are")));
    }
    if o.failed > 0 {
        clauses.push(format!("{} failed and {} asked again in a day", o.failed, plural(o.failed, "is", "are")));
    }
    if filed.read > 0 {
        clauses.push(format!(
            "read {} new {} and added {} to your projects",
            filed.read,
            plural(filed.read, "record", "records"),
            filed.filed
        ));
    }
    clauses.extend(notes.iter().cloned());
    clauses.join("; ")
}

fn noun(kind: Kind) -> &'static str {
    match kind {
        Kind::Messages => "message conversations",
        Kind::Email => "email threads",
        Kind::AiChat => "AI chats",
        Kind::Audio => "recorded conversations",
    }
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_what_happened() {
        assert_eq!(summary(&summaries::PassOutcome::default(), FiledNew::default(), &[]), "no conversations to read");
        let o = summaries::PassOutcome { asked: 4, written: 3, tasks_offered: 1, linked: 2, questions: 0, moved: 0, failed: 1 };
        assert_eq!(
            summary(&o, FiledNew::default(), &[]),
            "read 4 conversations; titled 3; linked 2 to what they are about; offered 1 task; 1 failed and is asked again in a day"
        );
        assert_eq!(
            summary(&summaries::PassOutcome::default(), FiledNew { read: 12, filed: 2 }, &[]),
            "no conversations to read; read 12 new records and added 2 to your projects"
        );
    }
}
