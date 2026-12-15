//! `offer_task`: a task the per-conversation pass reads in a message or email
//! conversation you take part in (`sessionize::summaries`).
//!
//! Other people wrote much of what that pass reads, so a task it finds is
//! only offered: a suggestion with no project, resting on the conversation,
//! which the Inbox lists and one tap adds. It goes through the same gate as
//! every suggestion (`api::suggestions::propose`), so it is not made twice
//! and not made for a task you already have.
//!
//! The sentence and the evidence are written here from the record, never by
//! the model: it supplies the task's title and day.

use chrono::NaiveDate;
use sqlx::PgPool;

use crate::api::suggestions::{self, Kind, NewSuggestion, Payload, Proposed};

/// How long an offered task stays in the Inbox. What was said a week ago is
/// done or forgotten.
const WINDOW_DAYS: i64 = 7;

/// Offer `title` as a task resting on the record at `source`, through the
/// gate every suggestion goes through. `source` must be a record that exists.
/// `last_turn` is when the conversation's last turn was, which the offer
/// lasts a week from: a thread that began weeks ago would otherwise offer a
/// task already out of date. `zone` is the run's timezone, or None for the
/// home one.
///
/// The offer lasts a week from `last_turn`, or until the end of its due day
/// if that comes first. A task whose due day has already passed is not
/// offered at all, and nothing is stored: a stored suggestion that has
/// already ended would still count as a repeat and block the same task
/// offered later with the right day.
pub(crate) async fn offer_task(
    pool: &PgPool,
    title: &str,
    due_on: Option<NaiveDate>,
    source: &str,
    last_turn: chrono::DateTime<chrono::Utc>,
    zone: Option<String>,
) -> crate::error::Result<Proposed> {
    let evidence = suggestions::resolve_evidence(pool, &[source.to_string()]).await;
    let zone = match zone {
        Some(zone) => zone,
        None => crate::timezone::home_timezone_or_utc(pool, chrono::Utc::now().date_naive()).await,
    };
    let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let until = offer_ends(last_turn, due_on, zone);
    if until <= chrono::Utc::now() {
        return Err(crate::error::Error::InvalidInput(
            "Its due day has already passed, so the task would be late before it was added.".into(),
        ));
    }
    let new = NewSuggestion {
        kind: Kind::Task,
        project_id: None,
        sentence: sentence(source, title),
        evidence,
        payload: Payload { title: Some(title.to_string()), due_on, ..Default::default() },
        until: Some(until),
    };
    suggestions::propose(pool, new).await
}

/// When an offered task leaves the Inbox: a week after the last turn, or at
/// the end of its due day in `zone` if that comes first. Adding a task whose
/// day has passed would only make a late task.
fn offer_ends(last_turn: chrono::DateTime<chrono::Utc>, due_on: Option<NaiveDate>, zone: chrono_tz::Tz) -> chrono::DateTime<chrono::Utc> {
    use chrono::TimeZone;
    let week = last_turn + chrono::Duration::days(WINDOW_DAYS);
    let day_ends = due_on
        .and_then(|day| day.succ_opt())
        .and_then(|next| next.and_hms_opt(0, 0, 0))
        .and_then(|midnight| zone.from_local_datetime(&midnight).earliest())
        .map(|at| at.with_timezone(&chrono::Utc));
    day_ends.map_or(week, |ends| ends.min(week))
}

/// The suggestion's sentence, written here from the record and never by the
/// model. It says where the task was read; its evidence line names the
/// conversation.
fn sentence(source: &str, title: &str) -> String {
    let record_type = crate::api::record_refs::record_table(source).map(|(table, _)| table).unwrap_or_default();
    match record_type.as_str() {
        "data_message_session" => format!("A possible task from your messages: {title}"),
        "data_email_session" => format!("A possible task from your email: {title}"),
        _ => format!("A possible task: {title}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_says_where_it_came_from() {
        assert_eq!(sentence("/record/message_session/ms_1", "Send Nick the slides"), "A possible task from your messages: Send Nick the slides");
        assert_eq!(sentence("/record/email_session/es_1", "Reply to David"), "A possible task from your email: Reply to David");
    }

    /// An offer ends at the end of its due day when that comes before the
    /// week is up, in the run's timezone, and a week after the last turn
    /// otherwise.
    #[test]
    fn an_offered_task_ends_with_its_due_day() {
        let last_turn = chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2030, 1, 3, 17, 40, 0).unwrap();
        let chicago: chrono_tz::Tz = "America/Chicago".parse().unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2030, 1, d);
        // Due Saturday the 5th: gone at midnight Chicago time, 06:00 UTC on the 6th.
        assert_eq!(offer_ends(last_turn, day(5), chicago).to_rfc3339(), "2030-01-06T06:00:00+00:00");
        // Due after the week is up, or with no day: the week decides.
        assert_eq!(offer_ends(last_turn, day(20), chicago), last_turn + chrono::Duration::days(WINDOW_DAYS));
        assert_eq!(offer_ends(last_turn, None, chicago), last_turn + chrono::Duration::days(WINDOW_DAYS));
        // Due before the last turn: already over.
        assert!(offer_ends(last_turn, day(1), chicago) < last_turn);
    }

    /// An invented message conversation for an offer to rest on.
    async fn conversation(pool: &PgPool) -> &'static str {
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider) \
             VALUES ('ms_a', 'ms_a', now() - interval '3 hours', now() - interval '2 hours', 2, \
                     E'Nick: Can you bring the charger tomorrow?\nYou: Sure', true, 'imessage')",
        )
        .execute(pool)
        .await
        .unwrap();
        "/record/message_session/ms_a"
    }

    /// An offered task has no project and rests on its conversation, and
    /// accepting it adds the task with that conversation as its source.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_offered_task_is_added_with_one_tap(pool: PgPool) {
        let source = conversation(&pool).await;
        let due = NaiveDate::from_ymd_opt(2099, 1, 4);
        let made = offer_task(&pool, "Bring the charger", due, source, chrono::Utc::now(), Some("UTC".into())).await.unwrap();
        assert!(matches!(made, Proposed::Made(_)));

        let open = suggestions::list_open(&pool).await.unwrap();
        assert_eq!(open.len(), 1);
        let s = &open[0];
        assert_eq!((s.kind.as_str(), s.project_id.as_deref(), s.project_name.as_deref()), ("task", None, None));
        assert_eq!(s.sentence, "A possible task from your messages: Bring the charger");
        assert_eq!(s.evidence.0.iter().map(|e| e.route.as_str()).collect::<Vec<_>>(), [source]);
        assert!(s.until.is_some());

        let done = suggestions::accept(&pool, &s.id).await.unwrap();
        assert_eq!(done.project_id, None);
        let (title, project, task_source, due_on): (String, Option<String>, Option<String>, Option<NaiveDate>) =
            sqlx::query_as("SELECT title, project_id, source_url, due_on FROM app_tasks WHERE id = $1")
                .bind(done.task_id.as_deref().unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((title.as_str(), project, task_source.as_deref()), ("Bring the charger", None, Some(source)));
        assert_eq!(due_on, due);
        assert!(suggestions::list_open(&pool).await.unwrap().is_empty());
    }

    /// A task whose due day has passed is refused and leaves nothing behind,
    /// so the same task offered later with the right day still goes through.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_task_whose_day_has_passed_is_not_offered(pool: PgPool) {
        let source = conversation(&pool).await;
        let now = chrono::Utc::now();
        let late = offer_task(&pool, "Send Nick the slides", NaiveDate::from_ymd_opt(2020, 1, 3), source, now, Some("UTC".into())).await;
        assert!(late.is_err());
        let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM app_suggestions").fetch_one(&pool).await.unwrap();
        assert_eq!(stored, 0);

        let right = offer_task(&pool, "Send Nick the slides", NaiveDate::from_ymd_opt(2099, 1, 3), source, now, Some("UTC".into())).await.unwrap();
        assert!(matches!(right, Proposed::Made(_)));
    }

    /// With no project there is no daily limit: every task offered in a day
    /// is kept, because one refused would never be offered again.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn every_task_offered_in_a_day_is_kept(pool: PgPool) {
        let source = conversation(&pool).await;
        for n in 0..8 {
            let made = offer_task(&pool, &format!("Errand number {n}"), None, source, chrono::Utc::now(), None).await.unwrap();
            assert!(matches!(made, Proposed::Made(_)), "{n}");
        }
        assert_eq!(suggestions::list_open(&pool).await.unwrap().len(), 8);
    }
}
