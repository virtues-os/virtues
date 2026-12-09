//! What is worth a notification on your Mac and your phone: a short list
//! your server works out on each read (agents/plan/inbox-tasks-threads-plan.md,
//! slice 8). The apps ask for it on their own schedule and show what they
//! have not shown before. A notice is keyed like the thing it is about, so a
//! new message from the same person is a new notice, and a notice whose
//! thing has settled drops off the list.
//!
//! Five kinds, and nothing else:
//!
//! - `attention`: your server needs a look to keep running (`api::attention`),
//!   leaving out the kinds that only inform.
//! - `message`: a message that asks you something and waits on your reply
//!   (rule B in `api::inbox`), from the last day. Your Inbox rules, Done and
//!   Later apply, since it comes from the same list.
//! - `invite`: an invite you have not answered, for today or tomorrow in
//!   your home zone.
//! - `reminder`: a reminder you set on an open task, come due in the last day.
//! - `answer`: the reply to something you asked your assistant out loud that
//!   finished after the conversation ended (`api::voice`), from the last day.
//!
//! Mail and insights wait for the Inbox. A notice never carries a count.
//!
//! On a phone your server can reach through Apple push, it sends the notices
//! itself ([`push`]), and the list tells the phone which ones not to post.

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::{PgPool, Row};

use crate::database::Database;
use crate::error::Result;

pub mod push;

/// How long a message or a reminder stays worth a notification. An app that
/// was off longer than this does not buzz for it later; the Inbox has it.
const FRESH_HOURS: i64 = 24;

/// Attention kinds that tell you what is happening without asking anything.
const INFORM_ONLY: &[&str] = &["search"];

/// The longest body a notice carries. A long message is cut at a word.
const BODY_CHARS: usize = 200;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Notice {
    /// Stable for one thing: `attention:…`, `message:…`, `invite:…`,
    /// `reminder:…`, `answer:…`.
    pub key: String,
    /// `attention` | `message` | `invite` | `reminder` | `answer`.
    pub kind: &'static str,
    pub title: String,
    pub body: String,
    /// The in-app page that opens it.
    pub route: String,
    /// Your server sends this one to the asking phone through Apple push,
    /// so the phone does not post it ([`push::mark`]). Always false outside
    /// [`for_device`].
    pub pushed: bool,
}

/// The list as one device asks for it, with `pushed` set for that device.
pub async fn for_device(db: &Database, device_id: &str) -> Result<Vec<Notice>> {
    let mut list = notices(db).await?;
    push::mark(db.pool(), device_id, &mut list, push::ready()).await?;
    Ok(list)
}

pub async fn notices(db: &Database) -> Result<Vec<Notice>> {
    let attention = crate::api::attention::attention(db).await?;
    let mut out: Vec<Notice> = attention
        .into_iter()
        .filter(|a| !INFORM_ONLY.contains(&a.kind))
        .map(|a| Notice {
            key: format!("attention:{}", a.key),
            kind: "attention",
            title: a.title,
            body: a.body,
            route: a.route,
            pushed: false,
        })
        .collect();
    let now = Utc::now();
    out.extend(notices_at(db.pool(), now).await?);
    out.extend(answer_notices(now));
    Ok(out)
}

/// Replies to things asked out loud that finished after the conversation
/// ended (`api::voice::answers_at`).
fn answer_notices(now: DateTime<Utc>) -> Vec<Notice> {
    crate::api::voice::answers_at(now)
        .into_iter()
        .map(|a| Notice {
            key: format!("answer:{}", a.user_message_id),
            kind: "answer",
            title: "Your answer is ready".into(),
            body: clip(&a.reply),
            route: format!("/chat/{}", a.chat_id),
            pushed: false,
        })
        .collect()
}

/// Messages, invites and reminders as of `now`.
pub async fn notices_at(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<Notice>> {
    let tz: Tz = crate::timezone::home_timezone_or_utc(pool, now.date_naive()).await.parse().unwrap_or(Tz::UTC);
    let today = now.with_timezone(&tz).date_naive();
    let fresh = now - Duration::hours(FRESH_HOURS);
    let mut out = Vec::new();

    for w in crate::api::inbox::asks_and_invites_at(pool, now).await? {
        match w.kind {
            "message" if w.occurred_at > fresh => out.push(Notice {
                key: w.key,
                kind: "message",
                title: w.who,
                body: clip(&w.title),
                route: "/inbox".into(),
                pushed: false,
            }),
            "invite" => {
                // An all-day event is stored at midnight UTC of its date,
                // which is a date and not a time in any zone.
                let starts = w.occurred_at.with_timezone(&tz);
                let date = if w.all_day { w.occurred_at.date_naive() } else { starts.date_naive() };
                let day = match (date - today).num_days() {
                    0 => "today",
                    1 => "tomorrow",
                    _ => continue,
                };
                let when = if w.all_day { day.to_string() } else { format!("{day} at {}", starts.format("%-I:%M %p")) };
                out.push(Notice {
                    key: w.key,
                    kind: "invite",
                    title: format!("{} invited you", w.who),
                    body: format!("{}, {when}", w.title.trim()),
                    route: "/inbox".into(),
                    pushed: false,
                });
            }
            _ => {}
        }
    }

    let reminders = sqlx::query(
        "SELECT r.id, t.id AS task_id, t.title
         FROM app_task_reminders r JOIN app_tasks t ON t.id = r.task_id
         WHERE t.status IN ('open', 'active') AND r.remind_at <= $1 AND r.remind_at > $2
         ORDER BY r.remind_at DESC",
    )
    .bind(now)
    .bind(fresh)
    .fetch_all(pool)
    .await?;
    for r in reminders {
        let task_id: String = r.try_get("task_id")?;
        out.push(Notice {
            key: format!("reminder:{}", r.try_get::<String, _>("id")?),
            kind: "reminder",
            title: r.try_get("title")?,
            body: "You asked to be reminded.".into(),
            route: format!("/task/{task_id}"),
            pushed: false,
        });
    }
    Ok(out)
}

/// A body short enough for a notification, cut at a word.
fn clip(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() <= BODY_CHARS {
        return t.to_string();
    }
    let cut: String = t.chars().take(BODY_CHARS).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn lists_a_fresh_ask_a_near_invite_and_a_due_reminder(pool: PgPool) {
        let now = at("2030-01-09T12:00:00Z");
        for (id, from_me, body, when) in [
            ("m1", true, "Long run on Sunday?", "2030-01-09T08:00:00Z"),
            ("m2", false, "Does 8 am work for you?", "2030-01-09T09:00:00Z"),
            ("o1", true, "See you at the lake", "2030-01-06T08:00:00Z"),
            ("o2", false, "Can you bring the map?", "2030-01-07T09:00:00Z"),
        ] {
            let conv = if id.starts_with('m') { "c_run" } else { "c_old" };
            sqlx::query(
                "INSERT INTO data_communication_message
                   (id, message_id, conversation_id, channel, body, from_identifier, from_name, from_handle,
                    is_group_message, occurred_at, metadata, source_stream_id, source_table, source_provider)
                 VALUES ($1, $1, $2, 'imessage', $3, '+15125550101', 'Maya', '+15125550101', false, $4,
                         jsonb_build_object('is_from_me', $5::boolean), 'stream_' || $1, 'imessage', 'mac')",
            )
            .bind(id)
            .bind(conv)
            .bind(body)
            .bind(at(when))
            .bind(from_me)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, response_status, organizer_identifier,
                                              source_stream_id, source_table, source_provider)
             VALUES ('ev_soon', 'Dinner at Nick''s', '2030-01-10T19:00:00Z', '2030-01-10T22:00:00Z', 'needsAction',
                     'nick@example.com', 'stream_ev1', 'google_calendar', 'google'),
                    ('ev_far', 'The party', '2030-01-20T19:00:00Z', '2030-01-20T22:00:00Z', 'needsAction',
                     'nick@example.com', 'stream_ev2', 'google_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        // An all-day event on the day itself: stored at midnight UTC, already
        // begun, and still today.
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, is_all_day, response_status,
                                              organizer_identifier, source_stream_id, source_table, source_provider)
             VALUES ('ev_day', 'Garden open day', '2030-01-09T00:00:00Z', '2030-01-10T00:00:00Z', true, 'needsAction',
                     'nick@example.com', 'stream_ev3', 'google_calendar', 'google')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for sql in [
            "INSERT INTO app_tasks (id, title, origin) VALUES ('task_stamps', 'Buy stamps', 'owner'), ('task_done', 'Call the plumber', 'owner')",
            "UPDATE app_tasks SET status = 'done', closed_at = now() WHERE id = 'task_done'",
            "INSERT INTO app_task_reminders (id, task_id, remind_at) VALUES
               ('rem_due', 'task_stamps', '2030-01-09T11:00:00Z'),
               ('rem_later', 'task_stamps', '2030-01-09T18:00:00Z'),
               ('rem_closed', 'task_done', '2030-01-09T11:30:00Z')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        let got = notices_at(&pool, now).await.unwrap();
        let keys: Vec<&str> = got.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, vec!["invite:ev_soon", "message:c_run:m2", "invite:ev_day", "reminder:rem_due"]);
        assert_eq!(got[2].body, "Garden open day, today");
        assert_eq!((got[1].title.as_str(), got[1].body.as_str()), ("Maya", "Does 8 am work for you?"));
        assert_eq!(got[0].title, "nick@example.com invited you");
        assert_eq!(got[0].body, "Dinner at Nick's, tomorrow at 7:00 PM");
        assert_eq!((got[3].title.as_str(), got[3].route.as_str()), ("Buy stamps", "/task/task_stamps"));
    }

    #[test]
    fn clips_a_long_body_at_a_word() {
        let long = "word ".repeat(60);
        let c = clip(&long);
        assert!(c.ends_with("word…"));
        assert!(c.chars().count() <= BODY_CHARS + 1);
        assert_eq!(clip(" short "), "short");
    }
}
