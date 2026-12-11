//! What a phone says its streams are doing, and the items that follow.
//!
//! Counting what arrives cannot tell a stream that is off from one that
//! broke: both are an empty hour. So the phone says what each collector is
//! doing with every upload, in the `X-Virtues-Streams` header
//! (`apps/web/plugins/reach/src/stream_state.rs`):
//!
//! ```text
//! X-Virtues-Streams: location=on; microphone=recording
//! ```
//!
//! [`record`] keeps the newest report on the phone's `app_device` row, under
//! `device_info.streams`:
//!
//! ```json
//! { "at": "…", "states": { "microphone": { "state": "down", "since": "…", "changed": "…" } } }
//! ```
//!
//! `changed` is when the stream first reported this state. `since` is when it
//! entered its current condition (see [`condition`]), so a recorder that was
//! paused for the car and then found down has been stopped since the pause
//! began. A stream a request does not list keeps its last state: a collector
//! answers only once it has started in the app's current process.
//!
//! [`items`] reads the microphone's state. A recorder that stopped without
//! being turned off, muted or put on a call is one item, which the notice
//! list sends to the phone (`api::notices`). Opening the app starts the
//! recorder again, so the notice says to do that. The other streams are
//! stored and not judged here: they arrive too sparsely for a clock to say
//! one is late.
//!
//! The server learns a state only when the phone next sends a request. In
//! the background on cellular the phone holds its uploads for up to fifteen
//! minutes (`CONSTRAINED_DRAIN_SECS` in the reach plugin) and its drain timer
//! runs every five, so a state here can be twenty minutes behind the phone.
//! [`BEHIND`] is that, with a margin, and every wait below is at least as long.
//!
//! Audio rows and location fixes do not name their phone. With two phones,
//! one that records or moves can hide the other's stopped recorder.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use sqlx::PgPool;

use super::AttentionItem;
use crate::database::Database;
use crate::Result;

pub(crate) const HEADER: &str = "x-virtues-streams";

/// The longest stream name or state accepted, and the most streams in one
/// header.
const WORD_MAX: usize = 32;
const STREAMS_MAX: usize = 16;

/// A report that changes nothing is written again only after this long, to
/// keep `at` current without a write per upload.
const REFRESH: Duration = Duration::seconds(60);

/// The longest a stored state may trail the phone (see the module doc).
const BEHIND: Duration = Duration::minutes(25);
/// How long a recorder may say `down` before it is an item. A restart takes
/// seconds, and the next request, which may be this long away, says
/// `recording`.
const DOWN_GRACE: Duration = BEHIND;
/// How long another app may hold the microphone before the recorder counts
/// as stopped. iOS does not always say when an interruption ended.
const INTERRUPTION_MAX: Duration = Duration::hours(1);
/// A drive is over when no fix has shown the phone moving for this long.
/// On the road the newest fix the server has can be this old.
const STILL: Duration = BEHIND;
/// Metres per second. Faster than a walk.
const MOVING_SPEED: f64 = 3.0;
/// With location off the server cannot see the drive end, so a pause for
/// the car this long is treated as over.
const DRIVE_MAX: Duration = Duration::hours(2);
/// A running recorder sends a row at least every hour: a chunk every five
/// minutes, or a quiet or muted row that the phone may keep for half an hour
/// before it uploads. No row for this long means it is not running.
const SILENT: Duration = Duration::minutes(90);
/// The phone must have reached the server this long after the last row, or
/// it may only be offline with the rows waiting on it.
const SEEN_AFTER: Duration = Duration::minutes(5);
/// And that request must be this old. A phone back from hours offline is
/// seen before its waiting rows are stored, and for those minutes it looks
/// like a recorder that runs and sends nothing.
const SETTLED: Duration = Duration::minutes(5);
/// Past this the day-scale items for a quiet stream or source
/// (`super::stream_items`) say it, and this one stops.
const STOPPED_MAX: Duration = Duration::days(3);

/// The states in a request's header, by stream. `None` without the header,
/// or when any part of it is not `word=word`.
pub(crate) fn parse(headers: &axum::http::HeaderMap) -> Option<BTreeMap<String, String>> {
    parse_value(headers.get(HEADER)?.to_str().ok()?)
}

fn parse_value(raw: &str) -> Option<BTreeMap<String, String>> {
    let mut states = BTreeMap::new();
    for part in raw.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (stream, state) = part.split_once('=')?;
        if !is_word(stream) || !is_word(state) {
            return None;
        }
        states.insert(stream.to_string(), state.to_string());
    }
    (!states.is_empty() && states.len() <= STREAMS_MAX).then_some(states)
}

fn is_word(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= WORD_MAX
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
}

/// States that are one condition for `since`: a recorder that goes from
/// recording to muted is still running, and one that goes from paused (for
/// the car, a call, another app) to down is still stopped. So is one that
/// was down, took a call, and is down again: that is one outage and one
/// notice. Any other state is its own condition.
fn condition(state: &str) -> &str {
    match state {
        "recording" => "running",
        s if s.starts_with("muted:") => "running",
        "down" => "stopped",
        s if s.starts_with("paused:") => "stopped",
        s => s,
    }
}

/// Keep a phone's report. Never fails the request it rode on.
pub(crate) async fn record(pool: &PgPool, device_id: &str, states: &BTreeMap<String, String>) {
    if let Err(e) = record_at(pool, device_id, states, Utc::now()).await {
        tracing::warn!(device_id, error = %e, "a phone's stream report was not stored");
    }
}

async fn record_at(
    pool: &PgPool,
    device_id: &str,
    states: &BTreeMap<String, String>,
    now: DateTime<Utc>,
) -> Result<()> {
    // absent-ok: the device was revoked between the auth check and here.
    let Some(before): Option<Option<Value>> =
        sqlx::query_scalar("SELECT device_info->'streams' FROM app_device WHERE id = $1")
            .bind(device_id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(());
    };
    let before = before.unwrap_or(Value::Null);
    let after = merged(&before, states, now);
    let unchanged = before.get("states") == after.get("states");
    if unchanged && time(&before, "at").is_some_and(|at| now - at < REFRESH) {
        return Ok(());
    }
    sqlx::query("UPDATE app_device SET device_info = jsonb_set(device_info, '{streams}', $2) WHERE id = $1")
        .bind(device_id)
        .bind(&after)
        .execute(pool)
        .await?;
    Ok(())
}

/// The stored report after `states` arrives at `now`. A stream keeps
/// `changed` while its state is the same and `since` while its condition is.
/// A stream that `states` leaves out is kept as it was.
fn merged(before: &Value, states: &BTreeMap<String, String>, now: DateTime<Utc>) -> Value {
    let mut out = before["states"].as_object().cloned().unwrap_or_default();
    for (stream, state) in states {
        let was = &before["states"][stream];
        let old = was["state"].as_str();
        let changed = match time(was, "changed") {
            Some(changed) if old == Some(state.as_str()) => changed,
            _ => now,
        };
        let since = match time(was, "since") {
            Some(since) if old.is_some_and(|old| condition(old) == condition(state)) => since,
            _ => now,
        };
        out.insert(
            stream.clone(),
            json!({ "state": state, "since": since.to_rfc3339(), "changed": changed.to_rfc3339() }),
        );
    }
    json!({ "at": now.to_rfc3339(), "states": out })
}

fn time(v: &Value, key: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.get(key)?.as_str()?).ok().map(|t| t.to_utc())
}

/// What the server knows about one phone's recorder.
#[derive(Debug, Clone)]
struct Recorder {
    state: String,
    /// When it entered its current condition.
    since: DateTime<Utc>,
    /// When it first reported this state.
    changed: DateTime<Utc>,
    /// The phone's location collector is on, so fixes show a drive.
    location_on: bool,
    /// The phone's last request of any kind.
    last_seen: Option<DateTime<Utc>>,
}

/// What has arrived, across phones: audio rows do not name theirs.
#[derive(Debug, Clone, Copy, Default)]
struct Arrived {
    /// The newest microphone row of any kind: audio, quiet or muted.
    audio: Option<DateTime<Utc>>,
    /// The newest fix that shows a phone moving faster than a walk.
    moving: Option<DateTime<Utc>>,
}

/// When the recorder stopped, if it has and nobody chose that. `off`, a
/// mute, a call and a missing permission are all someone's choice or already
/// reported elsewhere (`device_info.permissions`).
///
/// The two graces count from `changed`, when this state was first reported,
/// because `since` may be older: a recorder found down as a drive ends has
/// been stopped since the drive began, and is about to try again.
fn stopped_at(r: &Recorder, arrived: Arrived, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let at = match r.state.as_str() {
        "down" => (now - r.changed >= DOWN_GRACE).then_some(r.since),
        "paused:interruption" => (now - r.changed >= INTERRUPTION_MAX).then_some(r.since),
        "paused:carplay" => {
            let over = if r.location_on {
                now - r.since >= STILL && arrived.moving.is_none_or(|m| now - m >= STILL)
            } else {
                now - r.since >= DRIVE_MAX
            };
            over.then_some(r.since)
        }
        // It last said it was running. If the rows stopped and the phone has
        // been here since, it is not.
        s if condition(s) == "running" => {
            let last = arrived.audio?;
            let seen_since =
                r.last_seen.is_some_and(|seen| seen - last >= SEEN_AFTER && now - seen >= SETTLED);
            (now - last >= SILENT && seen_since).then_some(last)
        }
        _ => None,
    }?;
    (now - at <= STOPPED_MAX).then_some(at)
}

/// One item per phone whose recorder stopped. Keyed by when it stopped, so
/// one outage is one notification and the next outage is a new one.
pub(super) async fn items(db: &Database) -> Result<Vec<AttentionItem>> {
    let pool = db.pool();
    let phones: Vec<(String, String, Option<DateTime<Utc>>, Value)> = sqlx::query_as(
        "SELECT id, label, last_seen_at, device_info->'streams'->'states' \
         FROM app_device \
         WHERE revoked_at IS NULL AND device_info->'streams'->'states' ? 'microphone' \
         ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    if phones.is_empty() {
        return Ok(Vec::new());
    }
    let now = Utc::now();
    // Two index lookups: `(is_silent, created_at)` answers each half.
    let audio: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT GREATEST((SELECT max(created_at) FROM data_audio_recording WHERE is_silent), \
                         (SELECT max(created_at) FROM data_audio_recording WHERE NOT is_silent))",
    )
    .fetch_one(pool)
    .await?;
    let moving: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT max(occurred_at) FROM data_location_point WHERE occurred_at > $1 AND speed >= $2",
    )
    .bind(now - DRIVE_MAX)
    .bind(MOVING_SPEED)
    .fetch_one(pool)
    .await?;
    let arrived = Arrived { audio, moving };
    let tz = home_tz(pool, now).await;

    let mut out = Vec::new();
    for (id, label, last_seen, states) in phones {
        let mic = &states["microphone"];
        let (Some(state), Some(since), Some(changed)) =
            (mic["state"].as_str(), time(mic, "since"), time(mic, "changed"))
        else {
            continue;
        };
        let recorder = Recorder {
            state: state.to_string(),
            since,
            changed,
            location_on: states["location"]["state"].as_str() == Some("on"),
            last_seen,
        };
        if let Some(at) = stopped_at(&recorder, arrived, now) {
            out.push(item(&id, &label, at, shown_stop(at, arrived.audio), now, tz));
        }
    }
    Ok(out)
}

/// The zone the notice's clock time is in. The setting is text, and a name
/// this build does not know reads as UTC.
async fn home_tz(pool: &PgPool, now: DateTime<Utc>) -> Tz {
    let zone = crate::timezone::home_timezone_or_utc(pool, now.date_naive()).await;
    zone.parse().unwrap_or(Tz::UTC)
}

/// The time the notice names. The server learns of a stop from the phone's
/// next request, which can be hours after an app that was closed in the
/// night made its last row. That row's arrival is the better time when it
/// is the earlier one and within a day; older than that, the rows are from
/// before recording was last turned on.
fn shown_stop(at: DateTime<Utc>, last_audio: Option<DateTime<Utc>>) -> DateTime<Utc> {
    match last_audio {
        Some(last) if last < at && at - last <= Duration::days(1) => last,
        _ => at,
    }
}

/// `at` keys the item and stays put for the whole outage; `shown` is the
/// time in the sentence.
fn item(
    device_id: &str,
    label: &str,
    at: DateTime<Utc>,
    shown: DateTime<Utc>,
    now: DateTime<Utc>,
    tz: Tz,
) -> AttentionItem {
    let phone = match label.trim() {
        "" => "Your phone",
        l => l,
    };
    let (then, today) = (shown.with_timezone(&tz), now.with_timezone(&tz).date_naive());
    let clock = then.format("%-I:%M %p");
    let when = match (today - then.date_naive()).num_days() {
        0 => format!("at {clock}"),
        1 => format!("yesterday at {clock}"),
        _ => format!("on {} at {clock}", then.format("%B %-d")),
    };
    AttentionItem {
        key: format!("recorder:{device_id}:{}", at.timestamp()),
        kind: "stream",
        title: "Recording stopped".into(),
        body: format!("{phone} stopped recording {when}. Open Virtues on it to start again."),
        route: "/sources".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    fn states(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn the_header_parses_or_is_refused_whole() {
        assert_eq!(
            parse_value("location=on; microphone=muted:schedule"),
            Some(states(&[("location", "on"), ("microphone", "muted:schedule")]))
        );
        assert_eq!(parse_value("microphone=recording;"), Some(states(&[("microphone", "recording")])));
        for bad in ["", "microphone", "microphone=", "micro phone=on", "microphone=on\u{e9}"] {
            assert_eq!(parse_value(bad), None, "{bad:?}");
        }
        assert_eq!(parse_value(&format!("microphone={}", "x".repeat(WORD_MAX + 1))), None);
        let many: Vec<String> = (0..=STREAMS_MAX).map(|i| format!("s{i}=on")).collect();
        assert_eq!(parse_value(&many.join("; ")), None);
    }

    #[test]
    fn since_holds_while_the_condition_does() {
        let t0 = at("2030-01-09T08:00:00Z");
        let t1 = at("2030-01-09T08:30:00Z");
        let t2 = at("2030-01-09T09:00:00Z");
        let since = |v: &Value| time(&v["states"]["microphone"], "since").unwrap();

        let first = merged(&Value::Null, &states(&[("microphone", "recording")]), t0);
        assert_eq!(since(&first), t0);
        // Muted is still running.
        let muted = merged(&first, &states(&[("microphone", "muted:schedule")]), t1);
        assert_eq!(since(&muted), t0);
        // The pause is where the stop began, and down after it is the same stop.
        let paused = merged(&muted, &states(&[("microphone", "paused:carplay")]), t1);
        let down = merged(&paused, &states(&[("microphone", "down")]), t2);
        assert_eq!((since(&paused), since(&down)), (t1, t1));
        assert_eq!(down["states"]["microphone"]["state"], "down");
        // `changed` moves with each new word and holds while the word repeats.
        let changed = |v: &Value| time(&v["states"]["microphone"], "changed").unwrap();
        assert_eq!((changed(&muted), changed(&paused), changed(&down)), (t1, t1, t2));
        let again = merged(&down, &states(&[("microphone", "down")]), t2 + Duration::minutes(5));
        assert_eq!(changed(&again), t2);
        // A relaunched app uploads a fix before its recorder has started, so
        // the request lists only location. The recorder's state is kept.
        let relaunched = merged(&down, &states(&[("location", "on")]), t2 + Duration::minutes(5));
        assert_eq!(relaunched["states"]["microphone"], down["states"]["microphone"]);
        assert_eq!(relaunched["states"]["location"]["state"], "on");
    }

    fn recorder(state: &str, since: DateTime<Utc>) -> Recorder {
        Recorder { state: state.into(), since, changed: since, location_on: true, last_seen: None }
    }

    #[test]
    fn a_recorder_that_is_down_is_an_item_after_the_grace() {
        let since = at("2030-01-09T08:00:00Z");
        let r = recorder("down", since);
        assert_eq!(stopped_at(&r, Arrived::default(), since + DOWN_GRACE - Duration::minutes(1)), None);
        assert_eq!(stopped_at(&r, Arrived::default(), since + DOWN_GRACE), Some(since));
        // Later the day-scale items say it.
        assert_eq!(stopped_at(&r, Arrived::default(), since + Duration::days(4)), None);

        // Found down as a drive ends: stopped since the drive began, and the
        // grace still runs from the first `down`, while the restart is tried.
        let arrived_at = since + Duration::minutes(30);
        let after_drive = Recorder { changed: arrived_at, ..r };
        assert_eq!(stopped_at(&after_drive, Arrived::default(), arrived_at + Duration::minutes(1)), None);
        assert_eq!(stopped_at(&after_drive, Arrived::default(), arrived_at + DOWN_GRACE), Some(since));
    }

    #[test]
    fn an_interruption_is_waited_out_for_an_hour() {
        let since = at("2030-01-09T08:00:00Z");
        let r = recorder("paused:interruption", since);
        assert_eq!(stopped_at(&r, Arrived::default(), since + Duration::minutes(59)), None);
        assert_eq!(stopped_at(&r, Arrived::default(), since + Duration::hours(1)), Some(since));
    }

    #[test]
    fn a_choice_is_never_an_item() {
        let since = at("2030-01-09T08:00:00Z");
        let now = since + Duration::hours(5);
        for state in ["off", "denied", "paused:call", "a-word-from-a-newer-app"] {
            assert_eq!(stopped_at(&recorder(state, since), Arrived::default(), now), None, "{state}");
        }
    }

    /// A call in the middle of an outage is not an item while it lasts, and
    /// the outage after it is the one that began before it: the same `since`,
    /// so the same key and no second notice.
    #[test]
    fn a_call_in_the_middle_of_an_outage_does_not_start_a_new_one() {
        let t0 = at("2030-01-09T08:00:00Z");
        let (t1, t2) = (t0 + Duration::hours(1), t0 + Duration::hours(2));
        let down = merged(&Value::Null, &states(&[("microphone", "down")]), t0);
        let call = merged(&down, &states(&[("microphone", "paused:call")]), t1);
        let after = merged(&call, &states(&[("microphone", "down")]), t2);
        let mic = |v: &Value| (time(&v["states"]["microphone"], "since"), time(&v["states"]["microphone"], "changed"));
        assert_eq!(mic(&call), (Some(t0), Some(t1)));
        assert_eq!(mic(&after), (Some(t0), Some(t2)));
        // Turned off and on again is a choice, and what follows is new.
        let off = merged(&after, &states(&[("microphone", "off")]), t2);
        let later = merged(&off, &states(&[("microphone", "down")]), t2 + Duration::hours(1));
        assert_eq!(mic(&later).0, Some(t2 + Duration::hours(1)));
    }

    #[test]
    fn a_pause_for_the_car_is_an_item_once_the_phone_is_still() {
        let since = at("2030-01-09T08:00:00Z");
        let r = recorder("paused:carplay", since);
        let driving = |minutes: i64| Arrived { audio: None, moving: Some(since + Duration::minutes(minutes)) };

        // On the road: a fix five minutes ago shows the phone moving.
        assert_eq!(stopped_at(&r, driving(35), since + Duration::minutes(40)), None);
        // On cellular the fixes come in batches, so the newest can be twenty minutes old.
        assert_eq!(stopped_at(&r, driving(35), since + Duration::minutes(55)), None);
        // Parked at 8:40, and still paused once that fix is `STILL` old.
        let parked = since + Duration::minutes(40);
        assert_eq!(stopped_at(&r, driving(40), parked + STILL - Duration::minutes(1)), None);
        assert_eq!(stopped_at(&r, driving(40), parked + STILL), Some(since));
        // A short hop: the pause itself must be that old too.
        assert_eq!(stopped_at(&r, Arrived::default(), since + STILL - Duration::minutes(1)), None);

        // With location off the drive's end is not seen, so only its length is.
        let blind = Recorder { location_on: false, ..r };
        assert_eq!(stopped_at(&blind, Arrived::default(), since + Duration::minutes(119)), None);
        assert_eq!(stopped_at(&blind, Arrived::default(), since + Duration::hours(2)), Some(since));
    }

    #[test]
    fn a_recorder_that_says_it_runs_and_sends_nothing_is_an_item() {
        let since = at("2030-01-09T06:00:00Z");
        let last = at("2030-01-09T08:00:00Z");
        let arrived = Arrived { audio: Some(last), moving: None };
        let now = last + SILENT;
        let seen = |minutes: i64| Recorder {
            last_seen: Some(last + Duration::minutes(minutes)),
            ..recorder("recording", since)
        };

        assert_eq!(stopped_at(&seen(30), arrived, now), Some(last));
        assert_eq!(stopped_at(&seen(30), arrived, now - Duration::minutes(1)), None);
        // Not seen since the last row: the phone may be offline with rows waiting.
        assert_eq!(stopped_at(&seen(0), arrived, now), None);
        assert_eq!(stopped_at(&recorder("recording", since), arrived, now), None);
        // Seen a minute ago, after hours offline: its rows are still on their way in.
        assert_eq!(stopped_at(&seen(89), arrived, now), None);
        // A muted recorder sends muted rows, so the same holds for it.
        let muted = Recorder { state: "muted:place".into(), ..seen(30) };
        assert_eq!(stopped_at(&muted, arrived, now), Some(last));
        // Nothing ever arrived, so nothing stopped.
        assert_eq!(stopped_at(&seen(30), Arrived::default(), now), None);
    }

    #[test]
    fn the_item_says_which_phone_and_when() {
        let tz: Tz = "America/Chicago".parse().unwrap();
        let stopped = at("2030-01-09T14:02:00Z");
        let same_day = item("dev_1", "Nick's iPhone", stopped, stopped, stopped + Duration::hours(1), tz);
        assert_eq!(same_day.key, format!("recorder:dev_1:{}", stopped.timestamp()));
        assert_eq!(
            same_day.body,
            "Nick's iPhone stopped recording at 8:02 AM. Open Virtues on it to start again."
        );
        let next_day = item("dev_1", " ", stopped, stopped, stopped + Duration::hours(20), tz);
        assert_eq!(
            next_day.body,
            "Your phone stopped recording yesterday at 8:02 AM. Open Virtues on it to start again."
        );
        let later = item("dev_1", "", stopped, stopped, stopped + Duration::days(2), tz);
        assert!(later.body.starts_with("Your phone stopped recording on January 9 at 8:02 AM."), "{}", later.body);

        // An app closed in the night is first heard from in the morning. The
        // sentence names its last row, and the key stays on the report.
        let heard = stopped + Duration::hours(5);
        let shown = shown_stop(heard, Some(stopped));
        let morning = item("dev_1", "iPhone", heard, shown, heard + Duration::minutes(10), tz);
        assert_eq!(morning.key, format!("recorder:dev_1:{}", heard.timestamp()));
        assert!(morning.body.starts_with("iPhone stopped recording at 8:02 AM."), "{}", morning.body);
        // Rows after the report are another phone's, and week-old rows are
        // from before recording was turned back on.
        assert_eq!(shown_stop(heard, Some(heard + Duration::minutes(3))), heard);
        assert_eq!(shown_stop(heard, Some(heard - Duration::days(7))), heard);
        assert_eq!(shown_stop(heard, None), heard);
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_report_is_stored_and_a_stopped_recorder_is_listed(pool: PgPool) {
        sqlx::query("INSERT INTO app_device (id, user_id, kind, label) VALUES ('dev_phone', $1, 'mobile_app', 'iPhone')")
            .bind(crate::middleware::http::OWNER_USER_ID)
            .execute(&pool)
            .await
            .unwrap();
        let db = Database::from_pool(pool.clone());
        let now = Utc::now();

        // Recording two hours ago, then down forty minutes ago.
        let running = states(&[("location", "on"), ("microphone", "recording")]);
        record_at(&pool, "dev_phone", &running, now - Duration::hours(2)).await.unwrap();
        assert!(items(&db).await.unwrap().is_empty());

        let down = states(&[("location", "on"), ("microphone", "down")]);
        record_at(&pool, "dev_phone", &down, now - Duration::minutes(40)).await.unwrap();
        let listed = items(&db).await.unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].title, "Recording stopped");
        assert!(listed[0].body.starts_with("iPhone stopped recording at "), "{}", listed[0].body);

        // The same report a little later keeps the key: one outage, one notice.
        record_at(&pool, "dev_phone", &down, now - Duration::minutes(5)).await.unwrap();
        assert_eq!(items(&db).await.unwrap()[0].key, listed[0].key);

        // Opened, so it records again and the item is gone.
        record_at(&pool, "dev_phone", &running, now).await.unwrap();
        assert!(items(&db).await.unwrap().is_empty());

        // A report for a device that is not there is not an error.
        record_at(&pool, "dev_gone", &running, now).await.unwrap();
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn an_unchanged_report_is_written_again_only_after_a_minute(pool: PgPool) {
        sqlx::query("INSERT INTO app_device (id, user_id, kind, label) VALUES ('dev_phone', $1, 'mobile_app', 'iPhone')")
            .bind(crate::middleware::http::OWNER_USER_ID)
            .execute(&pool)
            .await
            .unwrap();
        async fn stored_at(pool: &PgPool) -> DateTime<Utc> {
            let v: Value = sqlx::query_scalar("SELECT device_info->'streams' FROM app_device WHERE id = 'dev_phone'")
                .fetch_one(pool)
                .await
                .unwrap();
            time(&v, "at").unwrap()
        }
        let t0 = at("2030-01-09T08:00:00Z");
        let running = states(&[("microphone", "recording")]);
        record_at(&pool, "dev_phone", &running, t0).await.unwrap();
        record_at(&pool, "dev_phone", &running, t0 + Duration::seconds(30)).await.unwrap();
        assert_eq!(stored_at(&pool).await, t0);
        record_at(&pool, "dev_phone", &running, t0 + Duration::seconds(90)).await.unwrap();
        assert_eq!(stored_at(&pool).await, t0 + Duration::seconds(90));
        // A change is written at once.
        let down = states(&[("microphone", "down")]);
        record_at(&pool, "dev_phone", &down, t0 + Duration::seconds(100)).await.unwrap();
        assert_eq!(stored_at(&pool).await, t0 + Duration::seconds(100));
    }

    /// The two things `items` reads from the data: a fix that shows the phone
    /// moving keeps a pause for the car quiet, and the last audio row's
    /// arrival is the time the sentence names.
    #[sqlx::test(migrations = "./migrations")]
    async fn a_drive_is_read_from_the_fixes_and_the_stop_from_the_audio(pool: PgPool) {
        sqlx::query("INSERT INTO app_device (id, user_id, kind, label) VALUES ('dev_phone', $1, 'mobile_app', 'iPhone')")
            .bind(crate::middleware::http::OWNER_USER_ID)
            .execute(&pool)
            .await
            .unwrap();
        let db = Database::from_pool(pool.clone());
        let now = Utc::now();
        let paused = states(&[("location", "on"), ("microphone", "paused:carplay")]);
        record_at(&pool, "dev_phone", &paused, now - Duration::hours(1)).await.unwrap();
        sqlx::query(
            "INSERT INTO data_audio_recording (id, source_stream_id, started_at, is_silent, source_table, source_provider, created_at)
             VALUES ('rec_last', 'rec_last', $1, false, 'microphone', 'ios', $1)",
        )
        .bind(now - Duration::minutes(61))
        .execute(&pool)
        .await
        .unwrap();
        let fix = |id: &'static str, minutes: i64, speed: f64| {
            sqlx::query(
                "INSERT INTO data_location_point (id, latitude, longitude, speed, occurred_at, source_stream_id, source_table, source_provider)
                 VALUES ($1, 10.0, 20.0, $2, $3, $1, 'location', 'ios')",
            )
            .bind(id)
            .bind(speed)
            .bind(now - Duration::minutes(minutes))
        };

        // Still on the road five minutes ago.
        fix("fix_moving", 5, 20.0).execute(&pool).await.unwrap();
        assert!(items(&db).await.unwrap().is_empty());

        // Parked: the last moving fix is forty minutes old, and a slow one since does not count.
        sqlx::query("UPDATE data_location_point SET occurred_at = $1 WHERE id = 'fix_moving'")
            .bind(now - Duration::minutes(40))
            .execute(&pool)
            .await
            .unwrap();
        fix("fix_walking", 2, 1.2).execute(&pool).await.unwrap();
        let listed = items(&db).await.unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        let tz = home_tz(&pool, now).await;
        let clock = (now - Duration::minutes(61)).with_timezone(&tz).format("%-I:%M %p").to_string();
        assert!(listed[0].body.contains(&clock), "{} should name {clock}", listed[0].body);
    }
}
