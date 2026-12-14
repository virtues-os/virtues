//! `answer_in_chat`: a question the owner asked their server out loud, by
//! name, is answered in that day's chat (agents/plan/semantic-resolution-plan.md,
//! slice 4).
//!
//! The always-on mic can be anyone near the phone, so what it starts may
//! only read. The question is written into the day's chat as the owner's
//! message, and the `answer-resolution` skill answers it there. That skill's
//! file lists the tools the answer may use, all of which read, and its run
//! is started as one said aloud (`skill_runner::said_aloud`), which is
//! offered no tool that writes: not its own memory, which every later
//! answer would read.
//!
//! The call returns as soon as the question is in the chat. The answer is
//! written when the skill's run ends, and one answer runs at a time, because
//! a skill has one run going at most and a second question would be skipped.
//!
//! System-only: a skill that listens for spoken requests is given it
//! (`skills/spoken-requests`).

use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::chats::{append_message, ChatMessage};
use crate::server::yjs::YjsState;
use crate::skill_runner::{RunnerDeps, SkillRunStatus};
use crate::types::Timestamp;

pub const ANSWER_TOOL: &str = "answer_in_chat";

/// The shipped skill that answers.
pub const ANSWER_SKILL: &str = "answer-resolution";

/// The longest question taken. A spoken question is a sentence.
const MAX_CHARS: usize = 500;

/// What the chat says when no answer could be written.
const NO_ANSWER: &str = "Your server could not answer this. Ask it again here.";

/// One answer at a time.
static ANSWERING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn answer(pool: &PgPool, yjs: Option<&YjsState>, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(question) = args.get("question").and_then(Value::as_str).map(str::trim).filter(|q| !q.is_empty()) else {
        return ToolResult::error("Pass `question`: what they asked, in their words.");
    };
    if question.chars().count() > MAX_CHARS {
        return ToolResult::error(format!("A question is at most {MAX_CHARS} characters. Keep what they asked."));
    }
    let source = match args.get("source").and_then(Value::as_str) {
        Some(route) => match super::tasks::record_source(pool, route).await.and_then(|r| context.from_this_run(&r).map(|_| r)) {
            Ok(route) => Some(route),
            Err(e) => return ToolResult::error(e),
        },
        None => None,
    };
    let asked_at = match &source {
        Some(route) => match super::notes::said_at(pool, route).await {
            Ok(at) => at,
            Err(e) => return ToolResult::error(e.to_string()),
        },
        None => None,
    }
    .unwrap_or_else(chrono::Utc::now);
    let zone = match context.timezone.clone() {
        Some(zone) => zone,
        None => crate::timezone::home_timezone_or_utc(pool, asked_at.date_naive()).await,
    };

    let chat_id = match day_chat(pool, asked_at, &zone).await {
        Ok(id) => id,
        Err(e) => return ToolResult::error(e.to_string()),
    };
    // The same question from the same record is asked once.
    let id = crate::ids::generate_id(crate::ids::MESSAGE_PREFIX, &["asked", source.as_deref().unwrap_or(""), question]);
    match has_message(pool, &id).await {
        Ok(true) => return ToolResult::success(json!({ "chat": format!("/chat/{chat_id}"), "already_asked": true })),
        Ok(false) => {}
        Err(e) => return ToolResult::error(e.to_string()),
    }
    // The model wrote these words from what the phone heard, and anyone near
    // the phone may have said them. The line says so, so neither you nor a
    // later turn in this chat takes it for something you typed.
    let heard = match &source {
        Some(_) => {
            let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
            format!("Heard at {}: “{question}”", asked_at.with_timezone(&zone).format("%-I:%M %P"))
        }
        None => format!("Heard: “{question}”"),
    };
    if let Err(e) = append_message(pool, chat_id.clone(), message("user", &heard, Some(id))).await {
        return ToolResult::error(e.to_string());
    }

    let deps = RunnerDeps { db: pool.clone(), yjs: yjs.cloned().unwrap_or_else(|| YjsState::new(pool.clone())) };
    write_answer_later(deps, chat_id.clone(), question.to_string(), source);
    ToolResult::success(json!({ "chat": format!("/chat/{chat_id}"), "asked": question }))
}

/// The id of the answer to a question heard in a record, so an answer is
/// written once and a restart can tell whether it was.
fn answer_id(source: Option<&str>, question: &str) -> String {
    crate::ids::generate_id(crate::ids::MESSAGE_PREFIX, &["answer", source.unwrap_or(""), question])
}

/// Run the answering skill and write what it says into the chat. In its own
/// task, so the run that heard the question does not wait for the answer.
/// The future is boxed with a named type: a skill's run starts this, and
/// this starts a skill's run.
fn write_answer_later(deps: RunnerDeps, chat_id: String, question: String, source: Option<String>) {
    let work: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
        let _one = ANSWERING.lock().await;
        let id = answer_id(source.as_deref(), &question);
        match has_message(&deps.db, &id).await {
            Ok(false) => {}
            Ok(true) => return,
            Err(e) => {
                tracing::error!(chat_id = %chat_id, error = %e, "could not check whether a spoken question was answered");
                return;
            }
        }
        // Marked as said aloud, so the run is offered the tools that read
        // and nothing else, whatever the skill's file lists. The record goes
        // on the run, so a restart that cuts it off can start it again
        // ([`resume_cut_off`]).
        let payload = json!({ "message": question, "said": true, "source": source });
        let said = crate::skill_runner::run_skill(&deps, ANSWER_SKILL, "message", Some(&payload)).await;
        let reply = match said {
            Ok(run) if run.status == SkillRunStatus::Success && !run.summary.trim().is_empty() => run.summary,
            // A ceiling stopped it after it answered: the answer is the
            // summary and the reason is the error (`skill_runner`).
            Ok(run) if run.status == SkillRunStatus::BudgetExceeded && run.error.is_some() && !run.summary.trim().is_empty() => {
                run.summary
            }
            Ok(run) => {
                tracing::warn!(chat_id = %chat_id, status = ?run.status, error = ?run.error, "a spoken question got no answer");
                NO_ANSWER.to_string()
            }
            Err(e) => {
                tracing::error!(chat_id = %chat_id, error = %e, "the answering skill could not start");
                NO_ANSWER.to_string()
            }
        };
        if let Err(e) = append_message(&deps.db, chat_id.clone(), message("assistant", &reply, Some(id))).await {
            tracing::error!(chat_id = %chat_id, error = %e, "could not write the answer to a spoken question");
        }
    });
    tokio::spawn(work);
}

/// Start again the answers a restart cut off. On boot, a run of the
/// answering skill still marked running is marked interrupted
/// (`scheduler::skills::cleanup_stale_runs`), and its question waits in the
/// day's chat with no answer. Each such run from the last day whose answer
/// was never written is run again. Called once when the scheduler starts.
pub async fn resume_cut_off(deps: RunnerDeps) -> crate::error::Result<usize> {
    let cut_off: Vec<(String, String)> = sqlx::query_as(
        "SELECT message, said_source FROM app_skill_runs \
          WHERE skill_id = $1 AND status = 'error' AND error = 'interrupted by restart' \
            AND message IS NOT NULL AND said_source IS NOT NULL AND created_at > now() - interval '1 day'",
    )
    .bind(ANSWER_SKILL)
    .fetch_all(&deps.db)
    .await?;
    let mut resumed = 0;
    for (question, source) in cut_off {
        if has_message(&deps.db, &answer_id(Some(&source), &question)).await? {
            continue;
        }
        let asked_at = super::notes::said_at(&deps.db, &source).await?.unwrap_or_else(chrono::Utc::now);
        let zone = crate::timezone::home_timezone_or_utc(&deps.db, asked_at.date_naive()).await;
        let chat_id = day_chat(&deps.db, asked_at, &zone).await?;
        write_answer_later(deps.clone(), chat_id, question, Some(source));
        resumed += 1;
    }
    Ok(resumed)
}

/// The id of a day's chat. The first is the day's; a later one is made when
/// you deleted the one before.
fn day_chat_id(day: chrono::NaiveDate, nth: u32) -> String {
    match nth {
        0 => crate::ids::generate_id(crate::ids::CHAT_PREFIX, &["said", &day.to_string()]),
        n => crate::ids::generate_id(crate::ids::CHAT_PREFIX, &["said", &day.to_string(), &n.to_string()]),
    }
}

/// The chat for the day a question was asked, in the owner's zone, made on
/// the day's first question. Its name is the day's, "Said on Tuesday", and
/// chat titling leaves it. A chat you deleted is not written into: the
/// next question that day makes a new one.
async fn day_chat(pool: &PgPool, at: chrono::DateTime<chrono::Utc>, timezone: &str) -> crate::error::Result<String> {
    let zone: chrono_tz::Tz = timezone.parse().unwrap_or(chrono_tz::UTC);
    let day = at.with_timezone(&zone).date_naive();
    for nth in 0..20 {
        let id = day_chat_id(day, nth);
        sqlx::query(
            "INSERT INTO app_chats (id, title, title_source, message_count) VALUES ($1, $2, 'settled', 0) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(&id)
        .bind(format!("Said on {}", day.format("%A")))
        .execute(pool)
        .await?;
        let deleted: bool = sqlx::query_scalar("SELECT deleted_at IS NOT NULL FROM app_chats WHERE id = $1")
            .bind(&id)
            .fetch_one(pool)
            .await?;
        if !deleted {
            return Ok(id);
        }
    }
    Err(crate::error::Error::Other("every chat for that day was deleted".into()))
}

/// Whether a message with this id is already stored.
async fn has_message(pool: &PgPool, id: &str) -> crate::error::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM app_chat_messages WHERE id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await?)
}

fn message(role: &str, content: &str, id: Option<String>) -> ChatMessage {
    ChatMessage {
        id,
        role: role.to_string(),
        content: content.to_string(),
        timestamp: Timestamp::now(),
        model: None,
        provider: None,
        agent_id: None,
        parts: None,
        tool_calls: None,
        reasoning: None,
        intent: None,
        subject: None,
        reasoning_details: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn messages(pool: &PgPool) -> Vec<(String, String, String)> {
        sqlx::query_as(
            "SELECT c.title, m.role, m.content FROM app_chat_messages m JOIN app_chats c ON c.id = m.chat_id \
              ORDER BY m.sequence_num",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    /// The question lands in the chat of the day it was asked, as the
    /// owner's message, once. With no answering skill set up, as in a test,
    /// the chat says no answer could be written. Every line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_question_is_asked_once_in_the_days_chat(pool: PgPool) {
        // 03:30 UTC on Friday the 4th is Thursday evening in Chicago.
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'Virtues, what time is the dentist on Monday?', '2030-01-04T03:30:00Z', 'rec_1', \
                     'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let ctx = ToolContext { timezone: Some("America/Chicago".into()), ..Default::default() };
        let args = json!({ "question": "What time is the dentist on Monday?", "source": "/record/communication_transcription/tr_1" });

        let asked = answer(&pool, None, &args, &ctx).await;
        assert!(asked.success, "{:?}", asked.error);
        assert_eq!(asked.data["asked"], "What time is the dentist on Monday?");
        let again = answer(&pool, None, &args, &ctx).await;
        assert_eq!(again.data["already_asked"], true);
        assert_eq!(again.data["chat"], asked.data["chat"]);

        // The answer is written by its own task.
        let mut all = messages(&pool).await;
        for _ in 0..100 {
            if all.len() >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            all = messages(&pool).await;
        }
        let said = |role: &str, content: &str| ("Said on Thursday".to_string(), role.to_string(), content.to_string());
        assert_eq!(all, [said("user", "Heard at 9:30 pm: “What time is the dentist on Monday?”"), said("assistant", NO_ANSWER)]);
    }

    /// The day's chat is made once, named for the day, and chat titling
    /// leaves the name alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_day_has_one_chat_named_for_it(pool: PgPool) {
        let thursday: chrono::DateTime<chrono::Utc> = "2030-01-03T18:00:00Z".parse().unwrap();
        let first = day_chat(&pool, thursday, "UTC").await.unwrap();
        let again = day_chat(&pool, thursday + chrono::Duration::hours(2), "UTC").await.unwrap();
        assert_eq!(first, again);
        let (title, source): (String, String) =
            sqlx::query_as("SELECT title, title_source FROM app_chats WHERE id = $1").bind(&first).fetch_one(&pool).await.unwrap();
        assert_eq!((title.as_str(), source.as_str()), ("Said on Thursday", "settled"));
        assert_ne!(day_chat(&pool, thursday + chrono::Duration::days(1), "UTC").await.unwrap(), first);
        assert!(!has_message(&pool, "said_1").await.unwrap());
    }

    /// A day's chat you deleted is not written into: the day's next question
    /// makes a new one.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_deleted_day_chat_gets_no_more_questions(pool: PgPool) {
        let thursday: chrono::DateTime<chrono::Utc> = "2030-01-03T18:00:00Z".parse().unwrap();
        let first = day_chat(&pool, thursday, "UTC").await.unwrap();
        sqlx::query("UPDATE app_chats SET deleted_at = now() WHERE id = $1").bind(&first).execute(&pool).await.unwrap();
        let next = day_chat(&pool, thursday, "UTC").await.unwrap();
        assert_ne!(next, first);
        assert_eq!(day_chat(&pool, thursday, "UTC").await.unwrap(), next, "and then that one is the day's");
    }

    /// An answer a restart cut off is started again once, and an answer
    /// already written is not written again.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_answer_a_restart_cut_off_is_started_again(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ('tr_1', 'Virtues, when is the dentist?', now() - interval '1 hour', 'rec_1', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let source = "/record/communication_transcription/tr_1";
        sqlx::query("INSERT INTO app_skills (id, name, owner, agent, triggers) VALUES ($1, $1, 'system', 'Answer it.', '[\"message\"]')")
            .bind(ANSWER_SKILL)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO app_skill_runs (id, skill_id, status, trigger, message, said_source, error) \
             VALUES ('run_cut', $1, 'error', 'message', 'When is the dentist?', $2, 'interrupted by restart')",
        )
        .bind(ANSWER_SKILL)
        .bind(source)
        .execute(&pool)
        .await
        .unwrap();
        let deps = RunnerDeps { db: pool.clone(), yjs: YjsState::new(pool.clone()) };
        let has_answer = || async { has_message(&pool, &answer_id(Some(source), "When is the dentist?")).await.unwrap() };

        assert_eq!(resume_cut_off(deps.clone()).await.unwrap(), 1);
        for _ in 0..100 {
            if has_answer().await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(has_answer().await, "the answer was written");
        assert_eq!(resume_cut_off(deps).await.unwrap(), 0, "and is not written twice");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_empty_question_a_long_one_and_a_made_up_source_are_refused(pool: PgPool) {
        let ctx = ToolContext::default();
        assert!(!answer(&pool, None, &json!({ "question": "  " }), &ctx).await.success);
        assert!(!answer(&pool, None, &json!({ "question": "x".repeat(MAX_CHARS + 1) }), &ctx).await.success);
        let made_up = json!({ "question": "When is the dentist?", "source": "/record/communication_transcription/tr_none" });
        assert!(!answer(&pool, None, &made_up, &ctx).await.success);
        assert!(messages(&pool).await.is_empty());
    }

    /// The always-on mic may only start what reads. The answering skill's
    /// file is where that is kept, so it is held to tools that read.
    #[test]
    fn the_answering_skill_can_only_read() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills").join(ANSWER_SKILL).join("SKILL.md");
        let text = std::fs::read_to_string(&path).unwrap();
        let tools = crate::skill_templates::key_value(&text, "allowed-tools").expect("it lists its tools");
        for tool in tools.split_whitespace() {
            assert!(["think", "sql_query", "semantic_search"].contains(&tool), "`{tool}` is not a tool that only reads");
        }
        assert_eq!(crate::skill_templates::key_value(&text, "invoke").as_deref(), Some("none"));
    }
}
