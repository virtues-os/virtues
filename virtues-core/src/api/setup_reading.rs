//! The week Setup's reading draws while the first pass runs: when each
//! message, calendar event, place and heart reading of the pass's week
//! happened, by day. Read in code with no model call.
//!
//! Each day sends every kind's true count and at most [`MAX_DOTS`] of its
//! times, spread evenly through the day's records. The page polls this every
//! few seconds while the pass runs, and a week of minute-by-minute heart
//! readings would otherwise make each response large.

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgPool;

use crate::error::Result;

/// The most times one day sends for one kind of record.
const MAX_DOTS: usize = 120;

/// One kind of record on one day.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Kind {
    pub count: u32,
    /// When they happened, in minutes from the day's local midnight, earliest
    /// first. All of them up to [`MAX_DOTS`], else that many spread evenly.
    pub minutes: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Day {
    pub date: NaiveDate,
    pub messages: Kind,
    pub events: Kind,
    pub places: Kind,
    pub heart: Kind,
}

/// The `days` whole local days in `tz` starting on the day `since` falls on.
/// A day with nothing on it still comes back, with every count at zero.
pub async fn week(pool: &PgPool, since: DateTime<Utc>, days: i64, tz: Tz) -> Result<Vec<Day>> {
    let first = since.with_timezone(&tz).date_naive();
    let from = midnight(first, tz);
    let until = midnight(first + Duration::days(days), tz);

    let messages = per_minute(
        pool,
        "SELECT date_trunc('minute', occurred_at), count(*) FROM data_communication_message \
         WHERE occurred_at >= $1 AND occurred_at < $2 AND deleted_at_source IS NULL GROUP BY 1",
        from,
        until,
    )
    .await?;
    // The same events the wall's calendar week draws.
    let events = per_minute(
        pool,
        "SELECT date_trunc('minute', started_at), count(*) FROM data_calendar_event \
         WHERE NOT is_all_day AND started_at >= $1 AND started_at < $2 \
           AND deleted_at_source IS NULL \
           AND COALESCE(status, '') <> 'cancelled' \
           AND COALESCE(response_status, '') <> 'declined' \
         GROUP BY 1",
        from,
        until,
    )
    .await?;
    let heart = per_minute(
        pool,
        "SELECT date_trunc('minute', occurred_at), count(*) FROM data_health_heart_rate \
         WHERE occurred_at >= $1 AND occurred_at < $2 AND deleted_at_source IS NULL GROUP BY 1",
        from,
        until,
    )
    .await?;
    // A place is a stay, as the timeline and the wall's places read them.
    let places: Vec<(DateTime<Utc>, i64)> = crate::api::timeline::stays_between(pool, from, until)
        .await?
        .into_iter()
        .filter(|s| s.started_at >= from && s.started_at < until)
        .map(|s| (s.started_at, 1))
        .collect();

    Ok((0..days)
        .map(|n| {
            let date = first + Duration::days(n);
            Day {
                date,
                messages: kind(&messages, date, tz),
                events: kind(&events, date, tz),
                places: kind(&places, date, tz),
                heart: kind(&heart, date, tz),
            }
        })
        .collect())
}

async fn per_minute(pool: &PgPool, sql: &str, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<(DateTime<Utc>, i64)>> {
    Ok(sqlx::query_as(sql).bind(from).bind(until).fetch_all(pool).await?)
}

/// The first instant of `date` in `tz`. A zone that skips midnight on that
/// day (a clock change at 00:00) starts it an hour later, when it exists.
fn midnight(date: NaiveDate, tz: Tz) -> DateTime<Utc> {
    let local = date.and_time(NaiveTime::MIN);
    tz.from_local_datetime(&local)
        .earliest()
        .or_else(|| tz.from_local_datetime(&(local + Duration::hours(1))).earliest())
        .map(|t| t.with_timezone(&Utc))
        // No zone skips two hours at midnight; read the day as UTC if one does.
        .unwrap_or_else(|| Utc.from_utc_datetime(&local))
}

/// The records of `rows` (an instant and how many happened in that minute)
/// that fall on `date` in `tz`.
fn kind(rows: &[(DateTime<Utc>, i64)], date: NaiveDate, tz: Tz) -> Kind {
    let mut on_day: Vec<(u16, u32)> = rows
        .iter()
        .filter_map(|(at, n)| {
            let local = at.with_timezone(&tz);
            (local.date_naive() == date).then(|| ((local.hour() * 60 + local.minute()) as u16, (*n).max(0) as u32))
        })
        .collect();
    on_day.sort_unstable();
    let count: u32 = on_day.iter().map(|(_, n)| n).sum();
    Kind { count, minutes: spread(&on_day, count) }
}

/// Every record's minute when there are at most [`MAX_DOTS`], else
/// [`MAX_DOTS`] of them taken at even steps through the records in order.
fn spread(on_day: &[(u16, u32)], count: u32) -> Vec<u16> {
    let total = count as usize;
    let take = total.min(MAX_DOTS);
    let mut out = Vec::with_capacity(take);
    let mut rows = on_day.iter();
    let mut row = rows.next();
    // How many records come before the current row.
    let mut before = 0usize;
    for k in 0..take {
        let at = if total <= MAX_DOTS { k } else { (2 * k + 1) * total / (2 * MAX_DOTS) };
        while let Some((_, n)) = row {
            if at < before + *n as usize {
                break;
            }
            before += *n as usize;
            row = rows.next();
        }
        match row {
            Some((minute, _)) => out.push(*minute),
            None => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    const ZONE: Tz = chrono_tz::Europe::Lisbon;

    fn at(local: &str) -> DateTime<Utc> {
        let naive = NaiveDateTime::parse_from_str(local, "%Y-%m-%d %H:%M").unwrap();
        ZONE.from_local_datetime(&naive).unwrap().with_timezone(&Utc)
    }

    async fn message(pool: &PgPool, id: &str, when: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO data_communication_message \
               (id, message_id, conversation_id, channel, body, from_identifier, occurred_at, \
                source_stream_id, source_table, source_provider, metadata) \
             VALUES ($1, $1, 'conv_david', 'imessage', 'See you at the market', '+15125550100', $2, $1, 'imessage', 'apple', '{}')",
        )
        .bind(id)
        .bind(when)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn heart(pool: &PgPool, id: &str, when: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO data_health_heart_rate (id, bpm, occurred_at, source_stream_id, source_table, source_provider) \
             VALUES ($1, 64, $2, $1, 'heart_rate', 'apple')",
        )
        .bind(id)
        .bind(when)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn event(pool: &PgPool, id: &str, start: DateTime<Utc>, extra: &str) {
        sqlx::query(&format!(
            "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider{}) \
             VALUES ($1, 'Lunch with David', $2, $2 + interval '1 hour', $1, 'calendar', 'google'{})",
            if extra.is_empty() { "" } else { ", status" },
            if extra.is_empty() { String::new() } else { format!(", '{extra}'") },
        ))
        .bind(id)
        .bind(start)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Each record lands on its own local day at its local minute, and the
    /// week leaves out what falls outside it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn records_land_on_their_local_day_and_minute(pool: PgPool) {
        message(&pool, "m_before", at("2026-12-05 23:59")).await;
        message(&pool, "m_tue", at("2026-12-08 09:30")).await;
        message(&pool, "m_tue_late", at("2026-12-08 23:58")).await;
        message(&pool, "m_after", at("2026-12-13 00:01")).await;
        event(&pool, "e_fri", at("2026-12-11 13:00"), "").await;
        event(&pool, "e_cancelled", at("2026-12-11 15:00"), "cancelled").await;
        heart(&pool, "h_sun", at("2026-12-06 07:15")).await;

        let days = week(&pool, at("2026-12-06 15:00"), 7, ZONE).await.unwrap();
        assert_eq!(days.len(), 7);
        assert_eq!(days[0].date, NaiveDate::from_ymd_opt(2026, 12, 6).unwrap());
        assert_eq!(days[6].date, NaiveDate::from_ymd_opt(2026, 12, 12).unwrap());

        // The whole first day counts, not only the hours after `since`.
        assert_eq!(days[0].heart, Kind { count: 1, minutes: vec![7 * 60 + 15] });
        assert_eq!(days[2].messages, Kind { count: 2, minutes: vec![9 * 60 + 30, 23 * 60 + 58] });
        assert_eq!(days[5].events, Kind { count: 1, minutes: vec![13 * 60] }, "a cancelled event is left out");
        let messages: u32 = days.iter().map(|d| d.messages.count).sum();
        assert_eq!(messages, 2, "the day before the week and the day after it are left out");
        assert_eq!(days[3], Day { date: days[3].date, messages: Kind::default(), events: Kind::default(), places: Kind::default(), heart: Kind::default() });
    }

    /// A day of readings every minute keeps its true count and sends a
    /// bounded number of times, spread across the whole day.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_dense_day_sends_its_count_and_a_spread_of_times(pool: PgPool) {
        let start = at("2026-12-08 00:00");
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO data_health_heart_rate (id, bpm, occurred_at, source_stream_id, source_table, source_provider) \
             SELECT 'h' || n, 60, $1 + n * interval '1 minute', 'h' || n, 'heart_rate', 'apple' FROM generate_series(0, 1439) AS n",
        )
        .bind(start)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let days = week(&pool, at("2026-12-06 15:00"), 7, ZONE).await.unwrap();
        let tue = &days[2].heart;
        assert_eq!(tue.count, 1440);
        assert_eq!(tue.minutes.len(), MAX_DOTS);
        assert!(tue.minutes.windows(2).all(|w| w[0] <= w[1]), "earliest first");
        assert!(tue.minutes[0] < 15 && *tue.minutes.last().unwrap() > 1425, "spread over the whole day: {:?}", &tue.minutes);
    }

    #[test]
    fn spread_takes_every_record_when_there_are_few() {
        assert_eq!(spread(&[(60, 2), (90, 1)], 3), vec![60, 60, 90]);
        assert!(spread(&[], 0).is_empty());
    }
}
