//! The pictures Meet yourself draws from what a computer sends, read in
//! code with no model call: the week on your calendar, the hours of the day
//! you write messages, and the people you talked with, each with the record
//! it rests on.
//!
//! None of it counts anything on the page. The hours are each hour's share
//! of the busiest hour, drawn as shade. The people are chosen by how much
//! they wrote and then listed by name, with their latest message as the
//! receipt.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::error::Result;

/// The most people the card shows.
const MAX_PEOPLE: usize = 6;
/// Fewer sent messages than this in the week draws no hours.
const MIN_SENT: usize = 20;
/// A receipt's message is cut to this many characters.
const RECEIPT_CHARS: usize = 90;
/// The most messages read to choose the people.
const READ_MESSAGES: i64 = 3000;

/// One record, as a card shows it beside what rests on it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Receipt {
    /// "Message · Tue 6:42 pm"
    pub label: String,
    /// The record's own words, cut short. Empty when the label says it all.
    pub text: String,
    pub route: String,
}

/// One timed calendar event, in minutes from that day's local midnight.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Block {
    pub start_min: u16,
    pub end_min: u16,
    pub title: String,
    pub route: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WeekDay {
    pub date: NaiveDate,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Person {
    pub name: String,
    /// Their latest message in the week.
    pub receipt: Receipt,
}

/// The week from `since`: each day with its timed events, or `None` when
/// the calendar has none in the week. All-day, cancelled and declined events
/// are left out.
pub async fn week(pool: &PgPool, since: DateTime<Utc>, days: i64, tz: Tz) -> Result<Option<Vec<WeekDay>>> {
    let first = since.with_timezone(&tz).date_naive();
    let until = since + Duration::days(days);
    let rows: Vec<(String, String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, title, started_at, ended_at FROM data_calendar_event \
         WHERE NOT is_all_day AND started_at >= $1 AND started_at < $2 \
           AND deleted_at_source IS NULL \
           AND COALESCE(status, '') <> 'cancelled' \
           AND COALESCE(response_status, '') <> 'declined' \
         ORDER BY started_at",
    )
    .bind(since)
    .bind(until)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut out: Vec<WeekDay> = (0..days).map(|n| WeekDay { date: first + Duration::days(n), blocks: Vec::new() }).collect();
    for (id, title, started, ended) in rows {
        let s = started.with_timezone(&tz);
        let e = ended.with_timezone(&tz);
        let Some(day) = out.iter_mut().find(|d| d.date == s.date_naive()) else { continue };
        let start_min = (s.hour() * 60 + s.minute()) as u16;
        // An event that runs past midnight is drawn to the end of its day.
        let end_min = if e.date_naive() == s.date_naive() { (e.hour() * 60 + e.minute()) as u16 } else { 1440 };
        day.blocks.push(Block {
            start_min,
            end_min: end_min.max(start_min + 15),
            title,
            route: format!("/record/calendar_event/{id}"),
        });
    }
    Ok(Some(out))
}

/// The hours of the day you sent messages in the week from `since`, each
/// hour as its share of the busiest one (0 to 1). `None` with too few to
/// draw, or when the messages do not say who sent them.
pub async fn hours(pool: &PgPool, since: DateTime<Utc>, tz: Tz) -> Result<Option<Vec<f32>>> {
    let sent: Vec<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT occurred_at FROM data_communication_message \
         WHERE occurred_at >= $1 AND deleted_at_source IS NULL \
           AND (metadata->>'is_from_me') = 'true'",
    )
    .bind(since)
    .fetch_all(pool)
    .await?;
    Ok(shares(sent.iter().map(|t| t.with_timezone(&tz).hour() as usize)))
}

fn shares(hours: impl Iterator<Item = usize>) -> Option<Vec<f32>> {
    let mut by_hour = [0usize; 24];
    let mut total = 0;
    for h in hours {
        by_hour[h % 24] += 1;
        total += 1;
    }
    let most = *by_hour.iter().max()?;
    if total < MIN_SENT || most == 0 {
        return None;
    }
    Some(by_hour.iter().map(|n| *n as f32 / most as f32).collect())
}

/// The people who wrote to you most in the week from `since`, listed by
/// name, each with their latest message. One-to-one conversations only;
/// short codes and no-reply senders are left out.
pub async fn talked(pool: &PgPool, since: DateTime<Utc>, tz: Tz) -> Result<Vec<Person>> {
    type Row = (String, Option<String>, String, Option<String>, DateTime<Utc>, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, from_name, from_identifier, body, occurred_at, \
                (metadata ? 'reaction_type' AND COALESCE(metadata->>'reaction_type', '') <> '') AS is_reaction \
         FROM data_communication_message \
         WHERE occurred_at >= $1 AND deleted_at_source IS NULL AND NOT is_group_message \
           AND COALESCE(metadata->>'is_from_me', 'false') <> 'true' \
         ORDER BY occurred_at DESC LIMIT $2",
    )
    .bind(since)
    .bind(READ_MESSAGES)
    .fetch_all(pool)
    .await?;
    Ok(choose_people(rows.into_iter().map(|(id, name, from, body, at, reaction)| Incoming { id, name, from, body, at, reaction }), tz))
}

struct Incoming {
    id: String,
    name: Option<String>,
    from: String,
    body: Option<String>,
    at: DateTime<Utc>,
    reaction: bool,
}

/// Newest first in, people by name out.
fn choose_people(rows: impl Iterator<Item = Incoming>, tz: Tz) -> Vec<Person> {
    let mut seen: HashMap<String, (usize, Option<Receipt>)> = HashMap::new();
    for m in rows {
        let name = m.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| m.from.clone());
        if !is_person(&name, &m.from) {
            continue;
        }
        let entry = seen.entry(name).or_insert((0, None));
        entry.0 += 1;
        let text = m.body.as_deref().map(str::trim).unwrap_or("");
        if entry.1.is_none() && !m.reaction && !text.is_empty() {
            entry.1 = Some(Receipt {
                label: format!("Message · {}", when(m.at, tz)),
                text: clip(text, RECEIPT_CHARS),
                route: format!("/record/communication_message/{}", m.id),
            });
        }
    }
    let mut people: Vec<(String, usize, Receipt)> =
        seen.into_iter().filter_map(|(name, (n, r))| r.map(|r| (name, n, r))).collect();
    people.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    people.truncate(MAX_PEOPLE);
    people.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    people.into_iter().map(|(name, _, receipt)| Person { name, receipt }).collect()
}

/// A sender a person would recognise as someone: not a short code (a bank's
/// or a login's) and not a no-reply address.
fn is_person(name: &str, from: &str) -> bool {
    let digits = from.chars().filter(char::is_ascii_digit).count();
    let short_code = !from.contains('@') && digits > 0 && digits <= 6;
    let no_reply = from.to_lowercase().contains("noreply") || from.to_lowercase().contains("no-reply");
    !name.trim().is_empty() && !short_code && !no_reply
}

/// A receipt for a record the model cited by its route: the kind of
/// record, and its words cut short.
pub(crate) fn receipt_for(route: &str, text: &str) -> Receipt {
    Receipt { label: kind_of(route).to_string(), text: clip(text, RECEIPT_CHARS), route: route.to_string() }
}

/// What kind of record a route opens, in the words a card uses.
pub(crate) fn kind_of(route: &str) -> &'static str {
    let table = route.strip_prefix("/record/").and_then(|r| r.split('/').next()).unwrap_or("");
    match table {
        "communication_email" => "Mail",
        "communication_message" => "Message",
        "calendar_event" => "Calendar",
        "activity_web_browsing" => "Safari",
        "content_photo" => "Photo",
        "location_visit" => "A place you went",
        "financial_transaction" => "Bank",
        _ if route.starts_with("/day/") => "Day page",
        _ if route.starts_with("/person/") => "Person",
        _ => "Record",
    }
}

/// "Tue 6:42 pm"
pub(crate) fn when(at: DateTime<Utc>, tz: Tz) -> String {
    at.with_timezone(&tz).format("%a %-I:%M %P").to_string()
}

pub(crate) fn clip(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{}…", cut.rsplit_once(' ').map(|(head, _)| head).unwrap_or(&cut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn msg(id: &str, name: Option<&str>, from: &str, body: &str, hour: u32) -> Incoming {
        Incoming {
            id: id.into(),
            name: name.map(Into::into),
            from: from.into(),
            body: Some(body.into()),
            at: Utc.with_ymd_and_hms(2030, 3, 5, hour, 0, 0).unwrap(),
            reaction: false,
        }
    }

    #[test]
    fn people_are_chosen_by_how_much_they_wrote_and_listed_by_name() {
        let mut rows = vec![
            msg("m1", Some("Maya"), "+15125550101", "Can you bring the pie dish on Thursday?", 18),
            msg("m2", Some("Maya"), "+15125550101", "Earlier one", 9),
            msg("m3", Some("David Okafor"), "david@example.com", "Lunch Monday?", 12),
            msg("m4", None, "72345", "Your code is 123456", 8),
            msg("m5", Some("Alerts"), "noreply@example.com", "Your statement is ready", 7),
        ];
        rows.push(Incoming { reaction: true, ..msg("m0", Some("Ana"), "+15125550104", "Loved a message", 20) });
        let people = choose_people(rows.into_iter(), chrono_tz::UTC);
        let names: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["David Okafor", "Maya"], "a short code, a no-reply sender and a reaction alone are left out");
        assert_eq!(people[1].receipt.text, "Can you bring the pie dish on Thursday?");
        assert_eq!(people[1].receipt.route, "/record/communication_message/m1");
        assert_eq!(people[1].receipt.label, "Message · Tue 6:00 pm");
    }

    #[test]
    fn hours_are_shares_of_the_busiest_hour_and_need_enough_messages() {
        assert_eq!(shares([20usize; 5].into_iter()), None);
        let mut hours = vec![20usize; 20];
        hours.extend([9usize; 10]);
        let s = shares(hours.into_iter()).unwrap();
        assert_eq!(s.len(), 24);
        assert_eq!(s[20], 1.0);
        assert_eq!(s[9], 0.5);
        assert_eq!(s[3], 0.0);
    }

    #[test]
    fn a_receipt_names_its_kind_of_record() {
        assert_eq!(kind_of("/record/communication_email/e1"), "Mail");
        assert_eq!(kind_of("/record/calendar_event/c1"), "Calendar");
        assert_eq!(kind_of("/day/day_2030-03-05"), "Day page");
        assert_eq!(kind_of("/somewhere"), "Record");
        assert_eq!(receipt_for("/record/communication_email/e1", "Your fare to Lisbon is confirmed").label, "Mail");
    }

    #[test]
    fn a_long_message_is_cut_at_a_word() {
        assert_eq!(clip("one two three four", 9), "one two…");
        assert_eq!(clip("  short  ", 90), "short");
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn the_week_places_each_timed_event_on_its_day(pool: PgPool) {
        let since = Utc.with_ymd_and_hms(2030, 3, 4, 0, 0, 0).unwrap();
        assert_eq!(week(&pool, since, 7, chrono_tz::UTC).await.unwrap(), None);
        for (id, title, start, end, all_day) in [
            ("c1", "Standup", (2030, 3, 5, 9, 30), (2030, 3, 5, 10, 0), false),
            ("c2", "Dinner at Maya's", (2030, 3, 7, 19, 30), (2030, 3, 7, 22, 0), false),
            ("c3", "A holiday", (2030, 3, 6, 0, 0), (2030, 3, 7, 0, 0), true),
        ] {
            let at = |t: (i32, u32, u32, u32, u32)| Utc.with_ymd_and_hms(t.0, t.1, t.2, t.3, t.4, 0).unwrap();
            sqlx::query(
                "INSERT INTO data_calendar_event (id, title, started_at, ended_at, is_all_day, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, $3, $4, $5, 's_' || $1, 'calendar', 'test')",
            )
            .bind(id)
            .bind(title)
            .bind(at(start))
            .bind(at(end))
            .bind(all_day)
            .execute(&pool)
            .await
            .unwrap();
        }
        let days = week(&pool, since, 7, chrono_tz::UTC).await.unwrap().unwrap();
        assert_eq!(days.len(), 7);
        assert_eq!(days[1].blocks, [Block { start_min: 570, end_min: 600, title: "Standup".into(), route: "/record/calendar_event/c1".into() }]);
        assert_eq!(days[3].blocks[0].title, "Dinner at Maya's");
        assert!(days[2].blocks.is_empty(), "an all-day event is left out");
    }
}
