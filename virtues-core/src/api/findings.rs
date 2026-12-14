//! Findings: what your own history shows when one part of it is set beside
//! another. Setup's last step, "Meet yourself", shows at most two.
//!
//! Every rule here is code with no model. Each compares two groups of your
//! own nights and says something only when both groups have enough nights
//! and the gap between their medians is wider than the night-to-night
//! spread: a 95% bootstrap interval of the gap must leave out zero, and the
//! gap must be at least a set size. Otherwise the rule says nothing, and the
//! page shows nothing in its place.
//!
//! The rules, over the last three years:
//!
//! - Sleep on weeknights before a calendar entry that starts between 4 and
//!   9 AM, against other weeknights. All-day entries, declined invitations,
//!   cancelled entries and calendars you can only read (subscribed,
//!   holiday and birthday calendars from Google or Outlook) are left out.
//!   Calendars synced from an iPhone don't say whether you only read them,
//!   so their timed entries count, and the method line says so.
//! - A lasting move in bedtime: the week from which every four weeks of the
//!   next twelve had a later (or earlier) median bedtime than every four
//!   weeks of the twelve before.
//! - Sleep on weeknights when you sent a message between midnight and 4 AM,
//!   against other weeknights.
//! - Sleep from June to August against December to February, every night,
//!   once there are at least two of each. One summer against one winter
//!   would also catch a lasting change that happened in between, which the
//!   bedtime rule names instead. The months are named as months, so the
//!   sentence holds in either hemisphere.
//!
//! The first and third rule compare weeknights only. Early entries and late
//! messages fall unevenly across the week and weekend nights run longer, so
//! comparing every night would partly measure the weekend.
//!
//! A night belongs to the day you woke up on. Every day is read in the one
//! time zone the caller passes, so a trip abroad shifts that trip's clock
//! times; the medians absorb a few such nights.
//!
//! Sentences and method lines may give a sample size and a period. They
//! never count days in a row, tally anything up, or rank people.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc, Weekday};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgPool;

use crate::dayline::sleep::{self, Night};
use crate::error::Result;

/// How far back the rules read.
const LOOKBACK_DAYS: i64 = 3 * 365;
/// The most findings shown.
const MAX_FINDINGS: usize = 2;
/// Each group of nights needs at least this many.
const MIN_GROUP_NIGHTS: usize = 20;
/// A gap in time asleep smaller than this is not worth a sentence, however
/// sure it is.
const MIN_SLEEP_GAP_MINUTES: f64 = 20.0;
/// The same for a move in bedtime.
const MIN_BEDTIME_SHIFT_MINUTES: f64 = 30.0;
/// The season rule needs nights from this many different summers and as
/// many winters.
const MIN_SEASONS: usize = 2;
/// An entry starting in `[EARLY_FROM_HOUR, EARLY_BEFORE_HOUR)` local time is
/// early. Before 4 AM it is more likely a mistimed or overnight entry than a
/// morning one.
const EARLY_FROM_HOUR: i32 = 4;
const EARLY_BEFORE_HOUR: i32 = 9;
/// A message sent from midnight to this hour belongs to the night before.
const LATE_BEFORE_HOUR: i32 = 4;
/// The bedtime rule compares spans of this many weeks, this many each side.
const SPAN_WEEKS: i64 = 4;
const SPANS_EACH_SIDE: i64 = 3;
/// Each span needs at least this many nights.
const MIN_SPAN_NIGHTS: usize = 14;
/// Bootstrap resamples, and the fixed seed that makes every read give the
/// same answer.
const RESAMPLES: usize = 2000;
const SEED: u64 = 0x5EED_F1D1_0000_0001;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Finding {
    /// Stable while the finding holds: the rule, and for a bedtime move its
    /// week.
    pub id: String,
    /// The finding, in one sentence.
    pub sentence: String,
    /// The period and how many nights were compared.
    pub method: String,
    pub chart: Option<Chart>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Chart {
    /// Always `bars`.
    pub kind: &'static str,
    pub unit: String,
    /// One bar per group: the group's median.
    pub series: Vec<Bar>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Bar {
    pub label: String,
    pub value: f64,
}

/// A finding and how far its gap stands above the spread, for picking the
/// strongest.
struct Found {
    finding: Finding,
    strength: f64,
}

/// At most two findings against the owner's own history, strongest first.
/// `tz` is the home zone every day is read in.
pub async fn setup_findings(pool: &PgPool, tz: Tz) -> Result<Vec<Finding>> {
    setup_findings_at(pool, tz, Utc::now()).await
}

pub async fn setup_findings_at(pool: &PgPool, tz: Tz, now: DateTime<Utc>) -> Result<Vec<Finding>> {
    let from = now - Duration::days(LOOKBACK_DAYS);
    let nights = sleep::full_night_per_day(sleep::nights_ending_between(pool, from, now).await?, tz);
    if nights.is_empty() {
        return Ok(Vec::new());
    }
    let mut found: Vec<Found> = Vec::new();
    if let Some(days) = early_entry_days(pool, from, now, tz).await? {
        found.extend(early_entry_sleep(&nights, &days));
    }
    found.extend(bedtime_shift(&nights, tz));
    if let Some(days) = late_message_days(pool, from, now, tz).await? {
        found.extend(late_message_sleep(&nights, &days));
    }
    found.extend(season_sleep(&nights));
    found.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    Ok(found.into_iter().take(MAX_FINDINGS).map(|f| f.finding).collect())
}

/// Days a source covers, and the ones it marks.
struct MarkedDays {
    first: NaiveDate,
    last: NaiveDate,
    marked: HashSet<NaiveDate>,
    /// Some marking entry came from a calendar that doesn't say whether you
    /// only read it.
    is_role_unknown: bool,
}

/// The days with a timed calendar entry of yours, and those with one that
/// starts early. `None` when the calendar has nothing in the window.
async fn early_entry_days(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>, tz: Tz) -> Result<Option<MarkedDays>> {
    let rows: Vec<(NaiveDate, bool, bool)> = sqlx::query_as(
        "SELECT day, bool_or(is_early), bool_or(is_early AND calendar_access_role IS NULL)
         FROM (
             SELECT (started_at AT TIME ZONE $3)::date AS day,
                    extract(hour FROM started_at AT TIME ZONE $3)::int >= $4
                        AND extract(hour FROM started_at AT TIME ZONE $3)::int < $5 AS is_early,
                    calendar_access_role
             FROM data_calendar_event
             WHERE started_at >= $1 AND started_at < $2
               AND NOT is_all_day AND deleted_at_source IS NULL
               AND (status IS NULL OR status <> 'cancelled')
               AND (response_status IS NULL OR response_status <> 'declined')
               AND (calendar_access_role IS NULL OR calendar_access_role NOT IN ('reader', 'freeBusyReader'))
         ) e
         GROUP BY day
         ORDER BY day",
    )
    .bind(from)
    .bind(to)
    .bind(tz.name())
    .bind(EARLY_FROM_HOUR)
    .bind(EARLY_BEFORE_HOUR)
    .fetch_all(pool)
    .await?;
    let is_role_unknown = rows.iter().any(|r| r.2);
    Ok(marked_days(rows.into_iter().map(|(day, is_early, _)| (day, is_early)).collect(), is_role_unknown))
}

/// The days you sent a message, and those you sent one between midnight and
/// 4 AM. `None` when you sent none in the window.
async fn late_message_days(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>, tz: Tz) -> Result<Option<MarkedDays>> {
    let rows: Vec<(NaiveDate, bool)> = sqlx::query_as(
        "SELECT (occurred_at AT TIME ZONE $3)::date AS day,
                bool_or(extract(hour FROM occurred_at AT TIME ZONE $3)::int < $4)
         FROM data_communication_message
         WHERE occurred_at >= $1 AND occurred_at < $2
           AND deleted_at_source IS NULL
           AND metadata->>'is_from_me' = 'true'
         GROUP BY 1
         ORDER BY 1",
    )
    .bind(from)
    .bind(to)
    .bind(tz.name())
    .bind(LATE_BEFORE_HOUR)
    .fetch_all(pool)
    .await?;
    Ok(marked_days(rows, false))
}

/// `rows` are `(day, is_marked)`, oldest first.
fn marked_days(rows: Vec<(NaiveDate, bool)>, is_role_unknown: bool) -> Option<MarkedDays> {
    let (first, last) = (rows.first()?.0, rows.last()?.0);
    Some(MarkedDays {
        first,
        last,
        is_role_unknown,
        marked: rows.into_iter().filter(|r| r.1).map(|r| r.0).collect(),
    })
}

fn is_weeknight(woke_on: NaiveDate) -> bool {
    !matches!(woke_on.weekday(), Weekday::Sat | Weekday::Sun)
}

/// Minutes asleep on the weeknights inside the source's days, split into
/// marked and other, with the first and last day compared.
struct Split {
    marked: Vec<f64>,
    other: Vec<f64>,
    first: NaiveDate,
    last: NaiveDate,
}

fn split_weeknights(nights: &BTreeMap<NaiveDate, Night>, days: &MarkedDays) -> Option<Split> {
    let (mut marked, mut other) = (Vec::new(), Vec::new());
    let mut range: Option<(NaiveDate, NaiveDate)> = None;
    for (day, night) in nights.range(days.first..=days.last).filter(|(d, _)| is_weeknight(**d)) {
        let asleep = night.asleep_minutes as f64;
        if days.marked.contains(day) { marked.push(asleep) } else { other.push(asleep) }
        range = Some(range.map_or((*day, *day), |(f, _)| (f, *day)));
    }
    let (first, last) = range?;
    (marked.len() >= MIN_GROUP_NIGHTS && other.len() >= MIN_GROUP_NIGHTS).then_some(Split { marked, other, first, last })
}

fn early_entry_sleep(nights: &BTreeMap<NaiveDate, Night>, days: &MarkedDays) -> Option<Found> {
    let split = split_weeknights(nights, days)?;
    let gap = sleep_gap(&split)?;
    let left_out = if days.is_role_unknown {
        "All-day entries and declined invitations were left out. Some of your calendars don't say whether \
         you only subscribe to them, so their entries were counted."
    } else {
        "All-day entries, declined invitations and calendars you only subscribe to were left out."
    };
    Some(Found {
        strength: gap.strength(),
        finding: Finding {
            id: "early_entry_sleep".into(),
            sentence: format!(
                "On weeknights before an event that starts before 9 AM, you slept {} {} than on other weeknights.",
                about(gap.diff),
                more_or_less(gap.diff)
            ),
            method: format!("{} {left_out}", compared_sleep(&split)),
            chart: Some(sleep_chart(&split, "Before an early event")),
        },
    })
}

fn late_message_sleep(nights: &BTreeMap<NaiveDate, Night>, days: &MarkedDays) -> Option<Found> {
    let split = split_weeknights(nights, days)?;
    let gap = sleep_gap(&split)?;
    Some(Found {
        strength: gap.strength(),
        finding: Finding {
            id: "late_message_sleep".into(),
            sentence: format!(
                "On weeknights when you sent messages after midnight, you slept {} {} than on other weeknights.",
                about(gap.diff),
                more_or_less(gap.diff)
            ),
            method: format!(
                "{} A late night is one when you sent a message between midnight and 4 AM.",
                compared_sleep(&split)
            ),
            chart: Some(sleep_chart(&split, "After a late message")),
        },
    })
}

/// Time asleep from June to August against December to February, over every
/// night in the lookback.
fn season_sleep(nights: &BTreeMap<NaiveDate, Night>) -> Option<Found> {
    let (mut summer, mut winter) = (Vec::new(), Vec::new());
    // A winter is named by its December's year.
    let (mut summers, mut winters) = (HashSet::new(), HashSet::new());
    let mut range: Option<(NaiveDate, NaiveDate)> = None;
    for (day, night) in nights {
        let asleep = night.asleep_minutes as f64;
        match day.month() {
            6..=8 => {
                summer.push(asleep);
                summers.insert(day.year());
            }
            12 | 1 | 2 => {
                winter.push(asleep);
                winters.insert(if day.month() == 12 { day.year() } else { day.year() - 1 });
            }
            _ => continue,
        }
        range = Some(range.map_or((*day, *day), |(f, _)| (f, *day)));
    }
    let (first, last) = range?;
    if summer.len() < MIN_GROUP_NIGHTS || winter.len() < MIN_GROUP_NIGHTS {
        return None;
    }
    if summers.len() < MIN_SEASONS || winters.len() < MIN_SEASONS {
        return None;
    }
    let split = Split { marked: summer, other: winter, first, last };
    let gap = sleep_gap(&split)?;
    Some(Found {
        strength: gap.strength(),
        finding: Finding {
            id: "season_sleep".into(),
            sentence: format!(
                "From June to August you sleep {} {} than from December to February.",
                about(gap.diff),
                more_or_less(gap.diff)
            ),
            method: format!(
                "Compared the median time asleep across {} nights {}, June to August against December to February.",
                split.marked.len() + split.other.len(),
                period(first, last)
            ),
            chart: Some(Chart {
                kind: "bars",
                unit: "hours".into(),
                series: vec![
                    Bar { label: "June to August".into(), value: hours(median(split.marked.clone())) },
                    Bar { label: "December to February".into(), value: hours(median(split.other.clone())) },
                ],
            }),
        },
    })
}

fn sleep_gap(split: &Split) -> Option<Gap> {
    let gap = median_gap(&split.marked, &split.other);
    (gap.diff.abs() >= MIN_SLEEP_GAP_MINUTES && gap.excludes_zero()).then_some(gap)
}

fn compared_sleep(split: &Split) -> String {
    format!(
        "Compared the median time asleep across {} weeknights {}.",
        split.marked.len() + split.other.len(),
        period(split.first, split.last)
    )
}

fn sleep_chart(split: &Split, marked_label: &str) -> Chart {
    Chart {
        kind: "bars",
        unit: "hours".into(),
        series: vec![
            Bar { label: marked_label.into(), value: hours(median(split.marked.clone())) },
            Bar { label: "Other weeknights".into(), value: hours(median(split.other.clone())) },
        ],
    }
}

/// The week from which bedtime moved and stayed moved, if there is one.
fn bedtime_shift(nights: &BTreeMap<NaiveDate, Night>, tz: Tz) -> Option<Found> {
    let beds: Vec<(NaiveDate, f64)> =
        nights.iter().map(|(d, n)| (*d, sleep::since_noon(n.start, tz) as f64)).collect();
    let (first, last) = (beds.first()?.0, beds.last()?.0);
    let side = Duration::weeks(SPAN_WEEKS * SPANS_EACH_SIDE);

    // Every Monday with a full side of history before it and after it. The
    // week whose spans part most cleanly is the one the move began in; a
    // tie goes to the later week.
    let mut week = first + side;
    week += Duration::days(i64::from((7 - week.weekday().num_days_from_monday()) % 7));
    let mut best: Option<(f64, NaiveDate)> = None;
    while week + side <= last + Duration::days(1) {
        let parted = span_separation(&beds, week).filter(|_| {
            (median(between(&beds, week, week + side)) - median(between(&beds, week - side, week))).abs()
                >= MIN_BEDTIME_SHIFT_MINUTES
        });
        if let Some(sep) = parted {
            if best.is_none_or(|(b, _)| sep >= b) {
                best = Some((sep, week));
            }
        }
        week += Duration::weeks(1);
    }
    let (_, week) = best?;

    let before = between(&beds, week - side, week);
    let after = between(&beds, week, week + side);
    let gap = median_gap(&after, &before);
    if gap.diff.abs() < MIN_BEDTIME_SHIFT_MINUTES || !gap.excludes_zero() {
        return None;
    }
    let (was, became) = (median(before.clone()), median(after.clone()));
    let direction = if gap.diff > 0.0 { "later" } else { "earlier" };
    let day = week.format("%B %-d").to_string();
    Some(Found {
        strength: gap.strength(),
        finding: Finding {
            id: format!("bedtime_shift:{week}"),
            sentence: format!(
                "From the week of {}, you went to bed {} {direction}, around {} instead of {}.",
                week.format("%B %-d, %Y"),
                about(gap.diff),
                clock(became),
                clock(was)
            ),
            method: format!(
                "Compared {} nights {}, four weeks at a time. Every four weeks after that week had a {direction} \
                 median bedtime than every four weeks before it.",
                before.len() + after.len(),
                period(week - side, week + side - Duration::days(1))
            ),
            chart: Some(Chart {
                kind: "bars",
                unit: "hours after 6 PM".into(),
                series: vec![
                    Bar { label: format!("Before {day}"), value: hours(was - 360.0) },
                    Bar { label: format!("From {day}"), value: hours(became - 360.0) },
                ],
            }),
        },
    })
}

/// How cleanly the spans after `week` part from the spans before it: the
/// smallest gap between a span's median on one side and a span's median on
/// the other, when every span after lies the same way from every span
/// before. `None` when they overlap or a span has too few nights.
fn span_separation(beds: &[(NaiveDate, f64)], week: NaiveDate) -> Option<f64> {
    let span = Duration::weeks(SPAN_WEEKS);
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for k in 0..SPANS_EACH_SIDE as i32 {
        let b = between(beds, week - span * (k + 1), week - span * k);
        let a = between(beds, week + span * k, week + span * (k + 1));
        if b.len() < MIN_SPAN_NIGHTS || a.len() < MIN_SPAN_NIGHTS {
            return None;
        }
        before.push(median(b));
        after.push(median(a));
    }
    let lowest = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
    let highest = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let later = lowest(&after) - highest(&before);
    let earlier = lowest(&before) - highest(&after);
    let sep = later.max(earlier);
    (sep > 0.0).then_some(sep)
}

/// The values of the nights that woke up in `[from, to)`.
fn between(beds: &[(NaiveDate, f64)], from: NaiveDate, to: NaiveDate) -> Vec<f64> {
    let lo = beds.partition_point(|(d, _)| *d < from);
    let hi = beds.partition_point(|(d, _)| *d < to);
    beds[lo..hi].iter().map(|(_, v)| *v).collect()
}

/// The gap between two groups' medians, with its 95% bootstrap interval.
#[derive(Debug, Clone, Copy)]
struct Gap {
    diff: f64,
    low: f64,
    high: f64,
    /// The spread of the resampled gaps.
    spread: f64,
}

impl Gap {
    fn excludes_zero(&self) -> bool {
        self.low > 0.0 || self.high < 0.0
    }

    /// How many spreads the gap stands from zero. Used only to order
    /// findings; a gap with no spread at all counts one minute of it.
    fn strength(&self) -> f64 {
        self.diff.abs() / self.spread.max(1.0)
    }
}

/// `median(a) - median(b)`, with the 2.5th and 97.5th percentiles of the
/// same gap over resamples of both groups.
fn median_gap(a: &[f64], b: &[f64]) -> Gap {
    let diff = median(a.to_vec()) - median(b.to_vec());
    let mut rng = SplitMix(SEED);
    let (mut ra, mut rb) = (vec![0.0; a.len()], vec![0.0; b.len()]);
    let mut gaps = Vec::with_capacity(RESAMPLES);
    for _ in 0..RESAMPLES {
        ra.iter_mut().for_each(|x| *x = a[rng.below(a.len())]);
        rb.iter_mut().for_each(|x| *x = b[rng.below(b.len())]);
        gaps.push(median_in_place(&mut ra) - median_in_place(&mut rb));
    }
    gaps.sort_by(f64::total_cmp);
    let mean = gaps.iter().sum::<f64>() / RESAMPLES as f64;
    let spread = (gaps.iter().map(|g| (g - mean).powi(2)).sum::<f64>() / RESAMPLES as f64).sqrt();
    Gap { diff, low: gaps[RESAMPLES * 25 / 1000], high: gaps[RESAMPLES * 975 / 1000 - 1], spread }
}

fn median(mut v: Vec<f64>) -> f64 {
    median_in_place(&mut v)
}

fn median_in_place(v: &mut [f64]) -> f64 {
    v.sort_unstable_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// A small fixed-seed generator, so a finding reads the same on every read
/// and on every build.
struct SplitMix(u64);

impl SplitMix {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

/// A gap in minutes, in words, to the nearest five: "about 40 minutes",
/// "about an hour and 15 minutes".
fn about(minutes: f64) -> String {
    let m = ((minutes.abs() / 5.0).round() * 5.0) as i64;
    match (m / 60, m % 60) {
        (0, m) => format!("about {m} minutes"),
        (1, 0) => "about an hour".into(),
        (1, m) => format!("about an hour and {m} minutes"),
        (h, 0) => format!("about {h} hours"),
        (h, m) => format!("about {h} hours and {m} minutes"),
    }
}

fn more_or_less(diff: f64) -> &'static str {
    if diff < 0.0 { "less" } else { "more" }
}

/// Minutes after local noon as a clock time, to the nearest five minutes.
fn clock(since_noon: f64) -> String {
    let m = (((since_noon / 5.0).round() * 5.0) as i64 + 720).rem_euclid(1440);
    let (h, min) = (m / 60, m % 60);
    let (h12, half) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12}:{min:02} {half}")
}

fn hours(minutes: f64) -> f64 {
    (minutes / 60.0 * 100.0).round() / 100.0
}

fn period(first: NaiveDate, last: NaiveDate) -> String {
    let (f, l) = (first.format("%B %Y").to_string(), last.format("%B %Y").to_string());
    if f == l { format!("in {f}") } else { format!("from {f} to {l}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const TZ: Tz = chrono_tz::America::Chicago;
    /// Wake-up days run for a year up to `NOW`.
    const DAYS: i64 = 365;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2030, 6, 1, 18, 0, 0).unwrap()
    }

    fn first_day() -> NaiveDate {
        now().with_timezone(&TZ).date_naive() - Duration::days(DAYS)
    }

    /// `minutes` after local midnight at the start of `day` (negative for
    /// the evening before), in Chicago.
    fn local(day: NaiveDate, minutes: i64) -> DateTime<Utc> {
        let naive = day.and_hms_opt(0, 0, 0).unwrap() + Duration::minutes(minutes);
        TZ.from_local_datetime(&naive).earliest().unwrap().with_timezone(&Utc)
    }

    /// Spread that has nothing to do with any rule.
    fn jitter(i: i64, by: i64, m: i64) -> i64 {
        (i * by + 11) % m - m / 2
    }

    /// One invented year of nights. `night(i, day)` gives each night's
    /// bedtime and wake-up as minutes from that day's midnight.
    async fn seed_nights(pool: &PgPool, night: impl Fn(i64, NaiveDate) -> (i64, i64)) {
        seed_nights_from(pool, first_day(), DAYS, night).await;
    }

    /// `days` invented nights from `first`.
    async fn seed_nights_from(pool: &PgPool, first: NaiveDate, days: i64, night: impl Fn(i64, NaiveDate) -> (i64, i64)) {
        let (mut ids, mut starts, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..days {
            let day = first + Duration::days(i);
            let (bed, wake) = night(i, day);
            ids.push(format!("sl_{i}"));
            starts.push(local(day, bed));
            ends.push(local(day, wake));
        }
        sqlx::query(
            "INSERT INTO data_health_sleep (id, started_at, ended_at, source_stream_id, source_table, source_provider)
             SELECT id, s, e, 'stream_' || id, 'healthkit_sleep', 'ios'
             FROM unnest($1::text[], $2::timestamptz[], $3::timestamptz[]) AS t(id, s, e)",
        )
        .bind(&ids)
        .bind(&starts)
        .bind(&ends)
        .execute(pool)
        .await
        .unwrap();
    }

    /// A calendar entry: its start, whether it is all day, its calendar's
    /// access role and your RSVP.
    type Entry = (DateTime<Utc>, bool, Option<&'static str>, Option<&'static str>);

    async fn seed_entries(pool: &PgPool, entries: &[Entry]) {
        for (n, (start, all_day, role, rsvp)) in entries.iter().enumerate() {
            sqlx::query(
                "INSERT INTO data_calendar_event
                     (id, title, started_at, ended_at, is_all_day, calendar_access_role, response_status,
                      source_stream_id, source_table, source_provider)
                 VALUES ($1, 'Planning call', $2, $2 + interval '30 minutes', $3, $4, $5,
                         'stream_' || $1, 'google_calendar', 'google')",
            )
            .bind(format!("ev_{n}"))
            .bind(start)
            .bind(all_day)
            .bind(role)
            .bind(rsvp)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    /// Messages you sent at these times, with ids from `prefix`.
    async fn seed_sent(pool: &PgPool, prefix: &str, at: &[DateTime<Utc>]) {
        sqlx::query(
            "INSERT INTO data_communication_message
                 (id, message_id, channel, body, from_identifier, occurred_at,
                  source_stream_id, source_table, source_provider, metadata)
             SELECT $1 || n, $1 || n, 'imessage', 'See you tomorrow', 'me', at,
                    'stream_' || $1 || n, 'imessage', 'mac', '{\"is_from_me\": true}'
             FROM unnest($2::timestamptz[]) WITH ORDINALITY AS t(at, n)",
        )
        .bind(prefix)
        .bind(at)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Owner entries: early on every third weekday, mid-morning on the rest.
    /// Subscribed, declined and all-day entries land early on other days and
    /// must not count.
    fn calendar_year() -> Vec<Entry> {
        let mut out = Vec::new();
        for i in 0..DAYS {
            let day = first_day() + Duration::days(i);
            if !is_weeknight(day) {
                continue;
            }
            if i % 3 == 0 {
                out.push((local(day, 7 * 60 + 30), false, Some("owner"), Some("accepted")));
            } else {
                out.push((local(day, 10 * 60), false, Some("owner"), None));
                match i % 3 {
                    1 => out.push((local(day, 6 * 60), false, Some("reader"), None)),
                    _ => out.push((local(day, 6 * 60 + 30), false, Some("owner"), Some("declined"))),
                }
                out.push((local(day, 5 * 60), true, Some("owner"), None));
            }
        }
        out
    }

    fn ordinary(i: i64) -> (i64, i64) {
        (-60 + jitter(i, 37, 61), 7 * 60 + jitter(i, 53, 41))
    }

    /// Over three summers and two winters, nights from June to August run
    /// 45 minutes longer than nights from December to February: the season
    /// rule finds it, named by months. A single summer and winter is not
    /// enough (the bedtime test covers why).
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_planted_summer_gap_is_found_by_month(pool: PgPool) {
        let first = now().with_timezone(&TZ).date_naive() - Duration::days(2 * 365 + 60);
        seed_nights_from(&pool, first, 2 * 365 + 60, |i, day| {
            let (bed, wake) = ordinary(i);
            if (6..=8).contains(&day.month()) { (bed, wake + 45) } else { (bed, wake) }
        })
        .await;
        let found = setup_findings_at(&pool, TZ, now()).await.unwrap();
        let season = found.iter().find(|f| f.id == "season_sleep").expect("the season finding");
        assert_eq!(season.sentence, "From June to August you sleep about 45 minutes more than from December to February.");
        let chart = season.chart.as_ref().unwrap();
        assert_eq!(chart.series[0].label, "June to August");
        assert!(chart.series[0].value > chart.series[1].value);
    }

    /// Nights before an early entry run 40 minutes short: a gap the early
    /// rule finds, and only that rule.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_planted_gap_before_early_entries_is_found(pool: PgPool) {
        seed_nights(&pool, |i, day| {
            let (bed, wake) = ordinary(i);
            if is_weeknight(day) && i % 3 == 0 { (bed, wake - 40) } else { (bed, wake) }
        })
        .await;
        seed_entries(&pool, &calendar_year()).await;

        let found = setup_findings_at(&pool, TZ, now()).await.unwrap();
        assert_eq!(found.len(), 1, "{found:#?}");
        let f = &found[0];
        assert_eq!(f.id, "early_entry_sleep");
        assert!(
            f.sentence.starts_with("On weeknights before an event that starts before 9 AM, you slept about")
                && f.sentence.ends_with("minutes less than on other weeknights."),
            "{}",
            f.sentence
        );
        assert!(f.method.starts_with("Compared the median time asleep across "), "{}", f.method);
        assert!(f.method.contains("from June 2029 to May 2030"), "{}", f.method);
        assert!(f.method.ends_with("calendars you only subscribe to were left out."), "{}", f.method);
        // Had the subscribed or declined entries counted, a third of the
        // "early" nights would be ordinary and the gap would shrink.
        let chart = f.chart.as_ref().unwrap();
        assert_eq!((chart.kind, chart.unit.as_str()), ("bars", "hours"));
        let gap = chart.series[1].value - chart.series[0].value;
        assert!((0.5..=0.85).contains(&gap), "gap {gap} hours");

        // The same nights from a calendar that doesn't say what you only
        // read: its entries count, and the method says so.
        sqlx::query("UPDATE data_calendar_event SET calendar_access_role = NULL WHERE calendar_access_role = 'owner'")
            .execute(&pool)
            .await
            .unwrap();
        let found = setup_findings_at(&pool, TZ, now()).await.unwrap();
        assert!(found[0].method.contains("don't say whether you only subscribe"), "{}", found[0].method);
    }

    /// The same entries and late messages over nights they don't change:
    /// nothing is said.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn no_difference_returns_nothing(pool: PgPool) {
        seed_nights(&pool, |i, _| ordinary(i)).await;
        seed_entries(&pool, &calendar_year()).await;
        let late: Vec<DateTime<Utc>> = (0..DAYS)
            .filter(|i| i % 4 == 1)
            .map(|i| local(first_day() + Duration::days(i), 40))
            .collect();
        seed_sent(&pool, "late_", &late).await;
        let daytime: Vec<DateTime<Utc>> =
            (0..DAYS).map(|i| local(first_day() + Duration::days(i), 13 * 60)).collect();
        seed_sent(&pool, "day_", &daytime).await;

        assert!(setup_findings_at(&pool, TZ, now()).await.unwrap().is_empty());
    }

    /// Bedtime moves an hour and a quarter later from a Monday in January
    /// and stays there: the rule names that week.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_lasting_bedtime_move_is_found_with_its_week(pool: PgPool) {
        let moved = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();
        seed_nights(&pool, |i, day| {
            let (bed, wake) = ordinary(i);
            if day >= moved { (bed + 75, wake) } else { (bed, wake) }
        })
        .await;

        let found = setup_findings_at(&pool, TZ, now()).await.unwrap();
        assert_eq!(found.len(), 1, "{found:#?}");
        let f = &found[0];
        let week: NaiveDate = f.id.strip_prefix("bedtime_shift:").unwrap().parse().unwrap();
        assert!((week - moved).num_days().abs() <= 7, "{}", f.id);
        assert!(f.sentence.contains(" later, around 12:"), "{}", f.sentence);
        assert!(f.sentence.contains("instead of 11:0") || f.sentence.contains("instead of 10:5"), "{}", f.sentence);
        assert!(f.method.contains("four weeks at a time"), "{}", f.method);
        let chart = f.chart.as_ref().unwrap();
        assert!(chart.series[1].value > chart.series[0].value);
    }

    /// Weeknights after a message sent past midnight start late and run
    /// short; with the early-entry gap and a bedtime move also planted,
    /// only the two strongest are shown.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn late_messages_are_found_and_at_most_two_are_shown(pool: PgPool) {
        let is_late = |i: i64, day: NaiveDate| is_weeknight(day) && i % 4 == 1;
        seed_nights(&pool, move |i, day| {
            let (bed, wake) = ordinary(i);
            if is_late(i, day) { (60 + jitter(i, 29, 31), wake) } else { (bed, wake) }
        })
        .await;
        let late: Vec<DateTime<Utc>> = (0..DAYS)
            .filter(|i| is_late(*i, first_day() + Duration::days(*i)))
            .map(|i| local(first_day() + Duration::days(i), 40))
            .collect();
        seed_sent(&pool, "late_", &late).await;
        let found = setup_findings_at(&pool, TZ, now()).await.unwrap();
        assert_eq!(found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["late_message_sleep"], "{found:#?}");
        assert!(found[0].sentence.ends_with("you slept about 2 hours less than on other weeknights."), "{}", found[0].sentence);
        assert!(found[0].method.ends_with("between midnight and 4 AM."), "{}", found[0].method);

        // Add the early-entry gap and a lasting bedtime move.
        sqlx::query("DELETE FROM data_health_sleep").execute(&pool).await.unwrap();
        let moved = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();
        seed_nights(&pool, move |i, day| {
            let (mut bed, mut wake) = ordinary(i);
            if day >= moved {
                bed += 75;
            }
            if is_weeknight(day) && i % 3 == 0 {
                wake -= 40;
            }
            if is_late(i, day) {
                bed = bed.max(60 + jitter(i, 29, 31));
            }
            (bed, wake)
        })
        .await;
        seed_entries(&pool, &calendar_year()).await;
        let found = setup_findings_at(&pool, TZ, now()).await.unwrap();
        assert_eq!(found.len(), 2, "{found:#?}");
    }

    #[test]
    fn gaps_are_said_to_the_nearest_five_minutes() {
        assert_eq!(about(-41.0), "about 40 minutes");
        assert_eq!(about(58.0), "about an hour");
        assert_eq!(about(76.0), "about an hour and 15 minutes");
        assert_eq!(about(121.0), "about 2 hours");
        assert_eq!(clock(630.0), "10:30 PM");
        assert_eq!(clock(737.0), "12:15 AM");
        assert_eq!(period(NaiveDate::from_ymd_opt(2030, 1, 2).unwrap(), NaiveDate::from_ymd_opt(2030, 1, 30).unwrap()), "in January 2030");
    }

    #[test]
    fn the_interval_leaves_out_zero_only_for_a_real_gap() {
        let a: Vec<f64> = (0..40).map(|i| 420.0 + f64::from(i % 13) * 4.0).collect();
        let shifted: Vec<f64> = a.iter().map(|v| v - 40.0).collect();
        let same: Vec<f64> = a.iter().rev().copied().collect();
        let real = median_gap(&shifted, &a);
        assert!(real.excludes_zero() && (real.diff + 40.0).abs() < 1e-9, "{real:?}");
        assert!(!median_gap(&same, &a).excludes_zero());
        // Every read gives the same interval.
        let again = median_gap(&shifted, &a);
        assert_eq!((real.low, real.high), (again.low, again.high));
    }
}
