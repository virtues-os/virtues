//! What a skill that listens does with two kinds of thing it hears.
//!
//! # `tell_skill`
//!
//! A request said to the server by name that is for one of the owner's own
//! skills: "Virtues, log two glasses of water" (slice 7 of the plan below).
//! Called with no `skill`, it lists the skills that can take a request: the
//! ones the owner made, or had the assistant make, that are on, have a
//! prompt and run no program. Called with one, it starts that skill with the words as its message and returns; the
//! skill's run does the rest.
//!
//! The always-on mic can be anyone near the phone, so a run started this way
//! may only add. It is offered the tools that read and the one that adds rows
//! to the skill's own tables, and that tool takes an INSERT into those
//! tables alone (`ToolContext::add_only`, `tools_for_add_only_run`). A
//! program is not held to that, so the runner refuses to start one from
//! speech (`skill_runner::said_aloud`). A skill that needs more than adding to do
//! its job says so in its run, and does nothing.
//!
//! # `suggest_task`
//!
//! Something the owner said that sounded like a request, when the skill that
//! heard it is not sure it was one (agents/plan/semantic-resolution-plan.md,
//! slice 6). The per-conversation pass offers what reads like a task in a
//! message or email conversation the same way, through [`offer_task`]:
//! someone else wrote it, or the owner wrote it to someone else, so it is
//! only ever offered (`skills/semantic-resolution`).
//!
//! A request that is plainly theirs becomes a task (`create_task`). One the
//! skill is unsure of is offered: a suggestion with no project, resting on the
//! recording, which the Inbox lists and one tap adds. It goes through the
//! same gate as every suggestion (`api::suggestions::propose`), so it is not
//! made twice, not made for a task they already have, and held to a few a
//! day.
//!
//! The sentence and the evidence are written here from the record, never by
//! the model: it supplies the task's title and day and names the record.
//!
//! System-only: a skill that listens for spoken requests is given it
//! (`skills/spoken-requests`).

use chrono::NaiveDate;
use serde_json::{json, Value};
use sqlx::PgPool;

use super::{ToolContext, ToolResult};
use crate::api::suggestions::{self, Kind, NewSuggestion, Payload, Proposed};

pub const SUGGEST_TOOL: &str = "suggest_task";
pub const TELL_TOOL: &str = "tell_skill";

/// The longest request passed to a skill. A spoken request is a sentence.
const MAX_REQUEST_CHARS: usize = 500;

/// A skill that can take a spoken request.
#[derive(Debug, Clone, PartialEq, serde::Serialize, sqlx::FromRow)]
pub struct Listener {
    pub skill: String,
    pub name: String,
    pub description: Option<String>,
}

/// The owner's own skills that can take a request: made by them or by the
/// assistant for them, on, and with a prompt to read the request. One that
/// runs a program is left out: a run started by speech may only add, and a
/// program is not held to that. `command` is a
/// JSON list in text; anything but none or an empty one counts as a program.
pub async fn listeners(pool: &PgPool) -> crate::error::Result<Vec<Listener>> {
    Ok(sqlx::query_as::<_, Listener>(
        "SELECT id AS skill, name, description FROM app_skills \
          WHERE owner IN ('user', 'ai') AND enabled AND archived_at IS NULL \
            AND agent IS NOT NULL AND btrim(agent) <> '' \
            AND (command IS NULL OR btrim(command) IN ('', '[]', 'null')) \
          ORDER BY name",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn tell(pool: &PgPool, yjs: Option<&crate::server::yjs::YjsState>, args: &Value, context: &ToolContext) -> ToolResult {
    let can_listen = match listeners(pool).await {
        Ok(list) => list,
        Err(e) => return ToolResult::error(e.to_string()),
    };
    let Some(skill) = args.get("skill").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        return ToolResult::success(json!({ "skills": can_listen }));
    };
    let Some(request) = args.get("request").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()) else {
        return ToolResult::error("Pass `request`: what they asked for, in their words.");
    };
    if request.chars().count() > MAX_REQUEST_CHARS {
        return ToolResult::error(format!("A request is at most {MAX_REQUEST_CHARS} characters. Keep what they asked."));
    }
    if !can_listen.iter().any(|l| l.skill == skill) {
        return ToolResult::error(format!(
            "`{skill}` is not one of their skills that can take a request. Call tell_skill with no `skill` to see the ones that can."
        ));
    }
    let source = match args.get("source").and_then(Value::as_str) {
        Some(route) => match super::tasks::record_source(pool, route).await.and_then(|r| context.from_this_run(&r).map(|_| r)) {
            Ok(route) => Some(route),
            Err(e) => return ToolResult::error(e),
        },
        None => None,
    };
    // A run that failed after passing this request on is tried again, and the
    // second try reads the same recording. The skill already had the words.
    if let Some(route) = &source {
        let started: bool = match sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM app_skill_runs WHERE skill_id = $1 AND said_source = $2 AND message = $3)",
        )
        .bind(skill)
        .bind(route)
        .bind(request)
        .fetch_one(pool)
        .await
        {
            Ok(started) => started,
            Err(e) => return ToolResult::error(e.to_string()),
        };
        if started {
            return ToolResult::success(json!({ "started": false, "already_started": true, "skill": skill }));
        }
    }

    let deps = crate::skill_runner::RunnerDeps {
        db: pool.clone(),
        yjs: yjs.cloned().unwrap_or_else(|| crate::server::yjs::YjsState::new(pool.clone())),
    };
    start_later(deps, skill.to_string(), request.to_string(), source);
    ToolResult::success(json!({ "started": true, "skill": skill }))
}

/// Start the skill with the request as its message, marked as said aloud,
/// with the recording it was heard in, in its own task. The future is boxed
/// with a named type: a skill's run starts this, and this starts a skill's
/// run.
///
/// A skill runs once at a time, and a start that finds it running is
/// skipped. A request is not dropped that way: it waits for the running one
/// to end, checking every [`WAIT_STEP`], for [`WAIT_AT_MOST`] at most.
fn start_later(deps: crate::skill_runner::RunnerDeps, skill: String, request: String, source: Option<String>) {
    let work: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
        let payload = json!({ "message": request, "said": true, "source": source });
        let mut waited = std::time::Duration::ZERO;
        loop {
            match crate::scheduler::skills::has_active_run(&deps.db, &skill).await {
                Ok(true) if waited < WAIT_AT_MOST => {
                    tokio::time::sleep(WAIT_STEP).await;
                    waited += WAIT_STEP;
                    continue;
                }
                Ok(true) => tracing::warn!(skill_id = %skill, "a spoken request waited for its skill's running run, which did not end; starting anyway"),
                Ok(false) => {}
                Err(e) => tracing::warn!(skill_id = %skill, error = %e, "could not check whether the skill is running"),
            }
            match crate::skill_runner::run_skill(&deps, &skill, "message", Some(&payload)).await {
                Ok(run) if run.status == crate::skill_runner::SkillRunStatus::Skipped
                    && run.summary == crate::skill_runner::STILL_RUNNING
                    && waited < WAIT_AT_MOST =>
                {
                    // Another start got in first: wait for it too.
                    tokio::time::sleep(WAIT_STEP).await;
                    waited += WAIT_STEP;
                }
                Ok(run) => {
                    tracing::info!(skill_id = %skill, status = ?run.status, summary = %run.summary, "a spoken request was passed to a skill");
                    return;
                }
                Err(e) => {
                    tracing::error!(skill_id = %skill, error = %e, "a spoken request could not start its skill");
                    return;
                }
            }
        }
    });
    tokio::spawn(work);
}

/// How often a request waiting for its skill checks again. Shorter in tests,
/// which wait for it.
const WAIT_STEP: std::time::Duration =
    if cfg!(test) { std::time::Duration::from_millis(200) } else { std::time::Duration::from_secs(15) };

/// How long a request waits for its skill's running run to end.
const WAIT_AT_MOST: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// How long an offered task stays in the Inbox. What was said a week ago is
/// done or forgotten.
const WINDOW_DAYS: i64 = 7;

pub async fn suggest(pool: &PgPool, args: &Value, context: &ToolContext) -> ToolResult {
    let Some(title) = args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()) else {
        return ToolResult::error("Pass `title`: the task, in their words.");
    };
    let Some(route) = args.get("source").and_then(Value::as_str) else {
        return ToolResult::error("Pass `source`: the record they said it in. A suggestion names what it rests on.");
    };
    let source = match super::tasks::record_source(pool, route).await.and_then(|r| context.from_this_run(&r).map(|_| r)) {
        Ok(route) => route,
        Err(e) => return ToolResult::error(e),
    };
    let due_on = match args.get("due").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()) {
        Some(raw) => match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(day) => Some(day),
            Err(_) => return ToolResult::error(format!("\"{raw}\" is not a day. Pass `due` as 2026-10-23, or leave it out.")),
        },
        None => None,
    };

    match offer_task(pool, title, due_on, &source, None, context.timezone.clone()).await {
        Ok(Proposed::Made(id)) => ToolResult::success(json!({ "made": true, "id": id })),
        Ok(Proposed::Refused(why)) => ToolResult::error(why.reason()),
        Err(e) => ToolResult::error(format!("The suggestion could not be saved: {e}")),
    }
}

/// Offer `title` as a task resting on the record at `source`, through the
/// gate every suggestion goes through. `source` must be a record that exists.
/// What `suggest_task` does once its arguments are checked, and what the
/// per-conversation pass does with a task it reads in a conversation
/// (`sessionize::summaries`). `said_at` is when the words were said, which
/// the offer lasts a week from; None reads it from the record. A
/// conversation passes its last turn, because a thread that began weeks ago
/// would otherwise offer a task already out of date. `zone` is the run's
/// timezone, or None for the home one.
///
/// The offer lasts a week from `said_at`, or until the end of its due day if
/// that comes first. A task whose due day has already passed is not offered
/// at all, and nothing is stored: a stored suggestion that has already ended
/// would still count as a repeat and block the same task offered later with
/// the right day.
pub(crate) async fn offer_task(
    pool: &PgPool,
    title: &str,
    due_on: Option<NaiveDate>,
    source: &str,
    said_at: Option<chrono::DateTime<chrono::Utc>>,
    zone: Option<String>,
) -> crate::error::Result<Proposed> {
    let evidence = suggestions::resolve_evidence(pool, &[source.to_string()]).await;
    let said_at = match said_at {
        Some(at) => Some(at),
        None => super::notes::said_at(pool, source).await?,
    };
    let zone = match zone {
        Some(zone) => zone,
        None => crate::timezone::home_timezone_or_utc(pool, chrono::Utc::now().date_naive()).await,
    };
    let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let until = offer_ends(said_at.unwrap_or_else(chrono::Utc::now), due_on, zone);
    if until <= chrono::Utc::now() {
        return Err(crate::error::Error::InvalidInput(
            "Its due day has already passed, so the task would be late before it was added.".into(),
        ));
    }
    let new = NewSuggestion {
        kind: Kind::Task,
        project_id: None,
        sentence: sentence(source, said_at.map(|at| at.with_timezone(&zone)), title),
        evidence,
        payload: Payload { title: Some(title.to_string()), due_on, ..Default::default() },
        until: Some(until),
    };
    suggestions::propose(pool, new).await
}

/// When an offered task leaves the Inbox: a week after the words were said,
/// or at the end of its due day in `zone` if that comes first. Adding a task
/// whose day has passed would only make a late task.
fn offer_ends(said_at: chrono::DateTime<chrono::Utc>, due_on: Option<NaiveDate>, zone: chrono_tz::Tz) -> chrono::DateTime<chrono::Utc> {
    use chrono::TimeZone;
    let week = said_at + chrono::Duration::days(WINDOW_DAYS);
    let day_ends = due_on
        .and_then(|day| day.succ_opt())
        .and_then(|next| next.and_hms_opt(0, 0, 0))
        .and_then(|midnight| zone.from_local_datetime(&midnight).earliest())
        .map(|at| at.with_timezone(&chrono::Utc));
    day_ends.map_or(week, |ends| ends.min(week))
}

/// The suggestion's sentence, written here from the record and never by the
/// model. What the phone heard says when; a conversation in messages or
/// email says where, and its evidence line names the conversation.
fn sentence(source: &str, said_at: Option<chrono::DateTime<chrono_tz::Tz>>, title: &str) -> String {
    let record_type = crate::api::record_refs::record_table(source).map(|(table, _)| table).unwrap_or_default();
    match (record_type.as_str(), said_at) {
        ("data_message_session", _) => format!("A possible task from your messages: {title}"),
        ("data_email_session", _) => format!("A possible task from your email: {title}"),
        (_, Some(at)) => format!("Heard something like a request at {}: {title}", at.format("%-I:%M %P")),
        (_, None) => format!("Heard something like a request: {title}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run's tools may cite only the records its gate handed it; outside
    /// such a run any record passes.
    #[test]
    fn a_run_cites_only_the_records_it_was_given() {
        let given = ToolContext { run_sources: Some(vec!["/record/communication_transcription/tr_1".into()]), ..Default::default() };
        assert!(given.from_this_run("/record/communication_transcription/tr_1").is_ok());
        assert!(given.from_this_run("/record/communication_transcription/tr_2").is_err());
        assert!(ToolContext::default().from_this_run("/record/communication_transcription/tr_2").is_ok());
    }

    #[test]
    fn a_suggestion_says_where_it_came_from() {
        let at = chrono::TimeZone::with_ymd_and_hms(&chrono_tz::UTC, 2030, 1, 3, 17, 40, 0).unwrap();
        assert_eq!(
            sentence("/record/communication_transcription/tr_1", Some(at), "Bring the charger"),
            "Heard something like a request at 5:40 pm: Bring the charger"
        );
        assert_eq!(sentence("/record/message_session/ms_1", Some(at), "Send Nick the slides"), "A possible task from your messages: Send Nick the slides");
        assert_eq!(sentence("/record/email_session/es_1", None, "Reply to David"), "A possible task from your email: Reply to David");
    }

    /// An offer ends at the end of its due day when that comes before the
    /// week is up, in the run's timezone, and a week after it was said
    /// otherwise.
    #[test]
    fn an_offered_task_ends_with_its_due_day() {
        let said = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2030, 1, 3, 17, 40, 0).unwrap();
        let chicago: chrono_tz::Tz = "America/Chicago".parse().unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2030, 1, d);
        // Due Saturday the 5th: gone at midnight Chicago time, 06:00 UTC on the 6th.
        assert_eq!(offer_ends(said, day(5), chicago).to_rfc3339(), "2030-01-06T06:00:00+00:00");
        // Due after the week is up, or with no day: the week decides.
        assert_eq!(offer_ends(said, day(20), chicago), said + chrono::Duration::days(WINDOW_DAYS));
        assert_eq!(offer_ends(said, None, chicago), said + chrono::Duration::days(WINDOW_DAYS));
        // Due before it was said: already over.
        assert!(offer_ends(said, day(1), chicago) < said);
    }

    async fn heard(pool: &PgPool, id: &str, text: &str) {
        sqlx::query(
            "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, $2, now() - interval '10 minutes', $1, 'stream_ios_microphone', 'ios')",
        )
        .bind(id)
        .bind(text)
        .execute(pool)
        .await
        .unwrap();
    }

    /// A request the skill was unsure of is offered with no project, resting
    /// on the recording, and accepting it adds the task with that recording
    /// as its source. Every line is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_unsure_request_is_offered_and_one_tap_adds_it(pool: PgPool) {
        heard(&pool, "tr_1", "[Speaker]: remind me to bring the charger tomorrow.").await;
        let ctx = ToolContext { timezone: Some("UTC".into()), ..Default::default() };
        let source = "/record/communication_transcription/tr_1";
        let made = suggest(&pool, &json!({ "title": "Bring the charger", "due": "2030-01-04", "source": source }), &ctx).await;
        assert!(made.success, "{:?}", made.error);

        let open = suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        let s = &open[0];
        assert_eq!((s.kind.as_str(), s.project_id.as_deref(), s.project_name.as_deref()), ("task", None, None));
        assert!(s.sentence.starts_with("Heard something like a request at ") && s.sentence.ends_with(": Bring the charger"), "{}", s.sentence);
        assert_eq!(s.evidence.0.iter().map(|e| e.route.as_str()).collect::<Vec<_>>(), [source]);
        assert!(s.until.is_some());

        // The same request is not offered twice, and one they already have
        // as a task is not offered at all.
        let again = suggest(&pool, &json!({ "title": "bring the charger.", "source": source }), &ctx).await;
        assert!(!again.success);

        let done = suggestions::accept(&pool, &s.id).await.unwrap();
        assert_eq!(done.project_id, None);
        let (title, project, task_source, due): (String, Option<String>, Option<String>, Option<NaiveDate>) =
            sqlx::query_as("SELECT title, project_id, source_url, due_on FROM app_tasks WHERE id = $1")
                .bind(done.task_id.as_deref().unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((title.as_str(), project, task_source.as_deref()), ("Bring the charger", None, Some(source)));
        assert_eq!(due, NaiveDate::from_ymd_opt(2030, 1, 4));
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }

    /// A task whose due day has passed is refused and leaves nothing behind,
    /// so the same task offered later with the right day still goes through.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_whose_day_has_passed_is_not_offered(pool: PgPool) {
        heard(&pool, "tr_1", "[Speaker]: send Nick the slides by Friday.").await;
        let ctx = ToolContext { timezone: Some("UTC".into()), ..Default::default() };
        let source = "/record/communication_transcription/tr_1";
        let late = suggest(&pool, &json!({ "title": "Send Nick the slides", "due": "2020-01-03", "source": source }), &ctx).await;
        assert!(!late.success);
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM app_suggestions").fetch_one(&pool).await.unwrap();
        assert_eq!(stored, 0);

        let right = suggest(&pool, &json!({ "title": "Send Nick the slides", "due": "2099-01-03", "source": source }), &ctx).await;
        assert!(right.success, "{:?}", right.error);
    }

    /// With no project there is no daily limit: every task offered in a day
    /// is kept, because one refused would never be offered again.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn every_task_offered_in_a_day_is_kept(pool: PgPool) {
        heard(&pool, "tr_1", "A long afternoon of maybes.").await;
        let ctx = ToolContext::default();
        let source = "/record/communication_transcription/tr_1";
        for n in 0..8 {
            let made = suggest(&pool, &json!({ "title": format!("Errand number {n}"), "source": source }), &ctx).await;
            assert!(made.success, "{n}: {:?}", made.error);
        }
        assert_eq!(suggestions::list_open(&pool).await.unwrap().len(), 8);
    }

    async fn skill(pool: &PgPool, id: &str, owner: &str, prompt: Option<&str>, enabled: bool) {
        sqlx::query(
            "INSERT INTO app_skills (id, name, description, owner, agent, triggers, enabled) \
             VALUES ($1, $1, 'Keeps a count of what you drink.', $2, $3, '[\"manual\",\"message\"]', $4)",
        )
        .bind(id)
        .bind(owner)
        .bind(prompt)
        .bind(enabled)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Only the owner's own skills take a spoken request: on, with a prompt,
    /// and not the ones that came with the server. A request for one starts
    /// its run with the words as the message.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_request_goes_to_one_of_their_own_skills(pool: PgPool) {
        skill(&pool, "water-log", "user", Some("Log what they drank."), true).await;
        skill(&pool, "trip-budget", "ai", Some("Add the spend."), true).await;
        skill(&pool, "morning-brief", "system", Some("Write the brief."), true).await;
        skill(&pool, "old-log", "user", Some("Log it."), false).await;
        skill(&pool, "water-chart", "user", None, true).await;

        let listed = tell(&pool, None, &json!({}), &ToolContext::default()).await;
        let names: Vec<&str> = listed.data["skills"].as_array().unwrap().iter().filter_map(|s| s["skill"].as_str()).collect();
        assert_eq!(names, ["trip-budget", "water-log"]);

        for not_theirs in ["morning-brief", "old-log", "water-chart", "nothing"] {
            let refused = tell(&pool, None, &json!({ "skill": not_theirs, "request": "log two glasses of water" }), &ToolContext::default()).await;
            assert!(!refused.success, "{not_theirs} should be refused");
        }
        assert!(!tell(&pool, None, &json!({ "skill": "water-log" }), &ToolContext::default()).await.success, "a request is needed");

        let started = tell(&pool, None, &json!({ "skill": "water-log", "request": "log two glasses of water" }), &ToolContext::default()).await;
        assert!(started.success, "{:?}", started.error);
        let mut said: Option<String> = None;
        for _ in 0..100 {
            said = crate::scheduler::skills::last_run(&pool, "water-log").await.unwrap().and_then(|r| r.message);
            if said.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(said.as_deref(), Some("log two glasses of water"));
    }

    /// A run that fails after passing a request on is tried again from the
    /// same recording. The skill already had those words, so it is not
    /// started again. The same words heard in another recording are a new
    /// request.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_second_try_from_the_same_recording_starts_the_skill_once(pool: PgPool) {
        skill(&pool, "water-log", "user", Some("Log what they drank."), true).await;
        for (id, text) in [("tr_1", "Virtues, log two glasses of water."), ("tr_2", "Virtues, log two glasses of water.")] {
            sqlx::query(
                "INSERT INTO data_communication_transcription (id, text, started_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, now(), $1, 'stream_ios_microphone', 'ios')",
            )
            .bind(id)
            .bind(text)
            .execute(&pool)
            .await
            .unwrap();
        }
        let ask = |tr: &str| json!({ "skill": "water-log", "request": "log two glasses of water", "source": format!("/record/communication_transcription/{tr}") });
        let runs_from = |tr: &'static str| {
            let pool = pool.clone();
            async move {
                let mut n: i64 = 0;
                for _ in 0..100 {
                    n = sqlx::query_scalar("SELECT count(*) FROM app_skill_runs WHERE skill_id = 'water-log' AND said_source = $1")
                        .bind(format!("/record/communication_transcription/{tr}"))
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                    if n > 0 {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                n
            }
        };

        assert_eq!(tell(&pool, None, &ask("tr_1"), &ToolContext::default()).await.data["started"], true);
        assert_eq!(runs_from("tr_1").await, 1);
        let again = tell(&pool, None, &ask("tr_1"), &ToolContext::default()).await;
        assert_eq!((again.data["started"].clone(), again.data["already_started"].clone()), (json!(false), json!(true)));

        // The skill may still be running the first request; the second
        // waits for it and is not dropped.
        assert_eq!(tell(&pool, None, &ask("tr_2"), &ToolContext::default()).await.data["started"], true, "another recording is a new request");
        assert_eq!(runs_from("tr_2").await, 1);
        let refused = tell(&pool, None, &json!({ "skill": "water-log", "request": "log water", "source": "/record/communication_transcription/tr_none" }), &ToolContext::default()).await;
        assert!(!refused.success, "a made-up source is refused");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn it_needs_a_title_and_a_real_record(pool: PgPool) {
        let ctx = ToolContext::default();
        assert!(!suggest(&pool, &json!({ "source": "/record/communication_transcription/tr_1" }), &ctx).await.success);
        assert!(!suggest(&pool, &json!({ "title": "Bring the charger" }), &ctx).await.success);
        let made_up = json!({ "title": "Bring the charger", "source": "/record/communication_transcription/tr_none" });
        assert!(!suggest(&pool, &made_up, &ctx).await.success);
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }
}
