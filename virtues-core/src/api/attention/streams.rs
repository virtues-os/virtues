//! What a phone says its streams are doing, and the items that follow.
//!
//! Counting what arrives cannot tell a stream that is off from one that
//! broke: both are an empty hour. So the phone says what each collector is
//! doing with every upload and every request for the notice list, in the
//! `X-Virtues-Streams` header (`apps/web/plugins/reach/src/stream_state.rs`):
//!
//! ```text
//! X-Virtues-Streams: location=on; microphone=recording waiting
//! ```
//!
//! `waiting` marks a stream with rows still on the phone: being sent, due, or
//! waiting to be sent again. [`record`] keeps the newest report on the
//! phone's `app_device` row, under `device_info.streams`:
//!
//! ```json
//! { "states": { "microphone": {
//!     "state": "down", "since": "…", "changed": "…", "said": "…", "clear": "…" } } }
//! ```
//!
//! - `changed` is when the stream first reported this state, and `said` is
//!   when it last did.
//! - `since` is when it entered its current condition (see [`condition`]),
//!   so a recorder that was paused for the car and then found down has been
//!   stopped since the pause began.
//! - `clear` is the last report with nothing waiting. Everything the stream
//!   made before then is stored here.
//!
//! A stream a request does not list keeps its last entry: a collector answers
//! only once it has started in the app's current process.
//!
//! [`items`] reads the microphone's entry. A recorder that stopped without
//! being turned off, muted or put on a call is one item, which the notice
//! list sends to the phone (`api::notices`). Opening the app starts the
//! recorder again, so the notice says to do that. The other streams are
//! stored and not judged here: they arrive too sparsely for a clock to say
//! one is late.
//!
//! The server learns a state only when the phone next sends a request, and
//! in a quiet room on cellular that can be more than an hour later. A
//! recorder that restarts a second after it reported `down` is still `down`
//! here for all that time. So every rule in [`stopped_at`] measures between
//! two things the phone said, and none waits on the server's clock: an
//! outage is an item once the phone has repeated it, and missing rows count
//! only as of a report that had nothing waiting.
//!
//! The phone posts a notice of its own five minutes into an outage
//! (`checkGapAndNudge` in the audio plugin). It leaves out a pause for the
//! car, so for a pause that outlives the drive this item is the only word.
//! For any other outage this item follows the phone's notice if the outage
//! is still open when the phone next reports.
//!
//! What this cannot see:
//!
//! - An app that was closed on a phone that then stays where it is sends
//!   nothing, and that looks the same as a phone that is off. The day-scale
//!   items for a quiet stream (`super::stream_items`) say it later.
//! - Audio rows and location fixes do not name their phone. With two phones,
//!   one that records or moves can hide the other's stopped recorder.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use sqlx::PgPool;

use super::AttentionItem;
use crate::database::Database;
use crate::Result;

pub(crate) const HEADER: &str = "x-virtues-streams";

/// The stream this module judges.
const MICROPHONE: &str = "microphone";
/// The mark on a stream with rows still on the phone.
const WAITING: &str = "waiting";
/// `app_device.kind` for a phone. Other devices are not judged, whatever
/// they send.
const PHONE: &str = "mobile_app";

/// The longest stream name or state accepted, and the most streams in one
/// header.
const WORD_MAX: usize = 32;
const STREAMS_MAX: usize = 16;

/// A report that changes nothing is written again only after this long, to
/// keep `said` and `clear` current without a write per upload.
const REFRESH: Duration = Duration::seconds(60);

/// A recorder is down once it has said `down` again this long after it
/// first did. A restart takes seconds.
const DOWN_CONFIRM: Duration = Duration::minutes(10);
/// How long another app may hold the microphone before the recorder counts
/// as stopped. iOS does not always say when an interruption ended.
const INTERRUPTION_MAX: Duration = Duration::hours(1);
/// A drive is over when the phone, still paused for the car, reports this
/// long after its last fix that showed it moving. Longer than a wait in
/// stopped traffic.
const STILL: Duration = Duration::minutes(25);
/// Metres per second. Faster than a walk.
const MOVING_SPEED: f64 = 3.0;
/// When no fix shows the drive (location is off, or its fixes carry no
/// speed), a pause for the car this long is treated as over.
const DRIVE_MAX: Duration = Duration::hours(2);
/// A running recorder ends a row at least every half hour (a chunk every
/// five minutes, or a quiet or muted row), and the phone may hold a quiet or
/// muted row for another half hour before it is due. A recorder with
/// nothing waiting whose newest row ended this long ago is not running.
const SILENT: Duration = Duration::minutes(90);
/// Past this the day-scale items for a quiet stream or source
/// (`super::stream_items`) say it, and this one stops.
const STOPPED_MAX: Duration = Duration::days(3);

/// What one stream said in a request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Said {
    state: String,
    /// Rows of this stream are still on the phone.
    waiting: bool,
}

/// What each stream said in a request's header. `None` without the header,
/// or when any part of it is not `word=word` or `word=word waiting`.
pub(crate) fn parse(headers: &axum::http::HeaderMap) -> Option<BTreeMap<String, Said>> {
    parse_value(headers.get(HEADER)?.to_str().ok()?)
}

fn parse_value(raw: &str) -> Option<BTreeMap<String, Said>> {
    let mut states = BTreeMap::new();
    for part in raw.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let (stream, said) = part.split_once('=')?;
        let mut words = said.split(' ');
        let state = words.next()?;
        let waiting = match words.next() {
            None => false,
            Some(WAITING) => true,
            Some(_) => return None,
        };
        if words.next().is_some() || !is_word(stream) || !is_word(state) {
            return None;
        }
        states.insert(stream.to_string(), Said { state: state.to_string(), waiting });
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
/// the car, a call, a mute, another app) to down is still stopped. So is one
/// that was down, took a call, and is down again: that is one outage and one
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
pub(crate) async fn record(pool: &PgPool, device_id: &str, states: &BTreeMap<String, Said>) {
    if let Err(e) = record_at(pool, device_id, states, Utc::now()).await {
        tracing::warn!(device_id, error = %e, "a phone's stream report was not stored");
    }
}

async fn record_at(
    pool: &PgPool,
    device_id: &str,
    states: &BTreeMap<String, Said>,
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
    let current = states.iter().all(|(stream, said)| {
        let was = &before["states"][stream];
        let recent = |key: &str| time(was, key).is_some_and(|t| now - t < REFRESH);
        was["state"].as_str() == Some(said.state.as_str()) && recent("said") && (said.waiting || recent("clear"))
    });
    if current {
        return Ok(());
    }
    // A recorder that was running and now is not stopped when its last row
    // ended, which can be hours before the phone says so.
    let was_running = before["states"][MICROPHONE]["state"].as_str().is_some_and(|s| condition(s) == "running");
    let stops = states.get(MICROPHONE).is_some_and(|said| condition(&said.state) == "stopped");
    let captured = if was_running && stops { newest_captured(pool).await? } else { None };
    let after = merged(&before, states, now, captured);
    sqlx::query("UPDATE app_device SET device_info = jsonb_set(device_info, '{streams}', $2) WHERE id = $1")
        .bind(device_id)
        .bind(&after)
        .execute(pool)
        .await?;
    Ok(())
}

/// When the newest microphone row from a phone ends: the last moment a
/// recorder is known to have run. The phone's clock, so a row that waited on
/// the phone still says when it was made.
async fn newest_captured(pool: &PgPool) -> Result<Option<DateTime<Utc>>> {
    // absent-ok: no phone has sent a microphone row yet.
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(ended_at, started_at) FROM data_audio_recording \
         WHERE source_provider = 'ios' ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await?)
}

/// The stored report after `states` arrives at `now`. A stream keeps
/// `changed` while its state is the same and `since` while its condition is.
/// A stream that `states` leaves out is kept as it was.
///
/// `mic_stopped` is the end of the newest microphone row, given when the
/// recorder goes from running to stopped. It is when the outage began, as
/// long as it falls inside the stretch the recorder was running.
fn merged(
    before: &Value,
    states: &BTreeMap<String, Said>,
    now: DateTime<Utc>,
    mic_stopped: Option<DateTime<Utc>>,
) -> Value {
    let mut out = before["states"].as_object().cloned().unwrap_or_default();
    for (stream, said) in states {
        let was = &before["states"][stream];
        let old = was["state"].as_str();
        let changed = match time(was, "changed") {
            Some(changed) if old == Some(said.state.as_str()) => changed,
            _ => now,
        };
        let since = match time(was, "since") {
            Some(since) if old.is_some_and(|old| condition(old) == condition(&said.state)) => since,
            Some(ran_from) if stream == MICROPHONE => {
                mic_stopped.filter(|end| (ran_from..=now).contains(end)).unwrap_or(now)
            }
            _ => now,
        };
        let mut entry = json!({
            "state": said.state,
            "since": since.to_rfc3339(),
            "changed": changed.to_rfc3339(),
            "said": now.to_rfc3339(),
        });
        let clear = if said.waiting { time(was, "clear") } else { Some(now) };
        if let Some(clear) = clear {
            entry["clear"] = json!(clear.to_rfc3339());
        }
        out.insert(stream.clone(), entry);
    }
    json!({ "states": out })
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
    /// When it last reported this state.
    said: DateTime<Utc>,
    /// Its last report with no microphone row waiting on the phone.
    clear: Option<DateTime<Utc>>,
    /// The phone's location collector is on, so fixes can show a drive.
    location_on: bool,
    /// The phone's last report with no fix waiting on it.
    location_clear: Option<DateTime<Utc>>,
}

/// What is stored, across phones: the rows do not name theirs.
#[derive(Debug, Clone, Copy, Default)]
struct Arrived {
    /// When the newest microphone row of any kind ends: audio, quiet or muted.
    captured: Option<DateTime<Utc>>,
    /// The newest fix that shows a phone moving faster than a walk.
    moving: Option<DateTime<Utc>>,
}

/// When the recorder stopped, if it has and nobody chose that. `off`, a
/// mute, a call and a missing permission are all someone's choice or already
/// reported elsewhere (`device_info.permissions`).
///
/// `down` and an interruption count from `changed`, when the state was first
/// reported, because `since` may be older: a recorder found down as a drive
/// ends has been stopped since the drive began, and is about to try again.
fn stopped_at(r: &Recorder, arrived: Arrived, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let at = match r.state.as_str() {
        "down" => (r.said - r.changed >= DOWN_CONFIRM).then_some(r.since),
        "paused:interruption" => (r.said - r.changed >= INTERRUPTION_MAX).then_some(r.since),
        "paused:carplay" => {
            // A fix from this drive, if the phone sends fixes that carry speed.
            let drove = arrived.moving.filter(|m| r.location_on && *m >= r.since - STILL);
            let over = match drove {
                // With no fix waiting on the phone, the newest moving fix
                // stored here is the newest there is.
                Some(moving) => r.location_clear.is_some_and(|clear| clear - moving.max(r.since) >= STILL),
                None => r.said - r.since >= DRIVE_MAX,
            };
            over.then_some(r.since)
        }
        // It says it is running. With no row waiting on the phone, the
        // newest row stored here is the newest it made. Counted from when it
        // started running, so a recorder just restarted after a long outage
        // has its time to make a row.
        s if condition(s) == "running" => {
            let last = arrived.captured?;
            r.clear.is_some_and(|clear| clear - last.max(r.since) >= SILENT).then_some(last)
        }
        _ => None,
    }?;
    (now - at <= STOPPED_MAX).then_some(at)
}

/// One item per phone whose recorder stopped. Keyed by when it stopped, so
/// one outage is one notification and the next outage is a new one.
pub(super) async fn items(db: &Database) -> Result<Vec<AttentionItem>> {
    let pool = db.pool();
    let phones: Vec<(String, String, Value)> = sqlx::query_as(
        "SELECT id, label, device_info->'streams'->'states' \
         FROM app_device \
         WHERE revoked_at IS NULL AND kind = $1 AND device_info->'streams'->'states' ? $2 \
         ORDER BY id",
    )
    .bind(PHONE)
    .bind(MICROPHONE)
    .fetch_all(pool)
    .await?;
    if phones.is_empty() {
        return Ok(Vec::new());
    }
    let now = Utc::now();
    let captured = newest_captured(pool).await?;
    let moving: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT max(occurred_at) FROM data_location_point WHERE occurred_at > $1 AND speed >= $2",
    )
    .bind(now - STOPPED_MAX - STILL)
    .bind(MOVING_SPEED)
    .fetch_one(pool)
    .await?;
    let arrived = Arrived { captured, moving };
    let tz = home_tz(pool, now).await;

    let mut out = Vec::new();
    for (id, label, states) in phones {
        let (mic, location) = (&states[MICROPHONE], &states["location"]);
        let (Some(state), Some(since), Some(changed), Some(said)) =
            (mic["state"].as_str(), time(mic, "since"), time(mic, "changed"), time(mic, "said"))
        else {
            continue;
        };
        let recorder = Recorder {
            state: state.to_string(),
            since,
            changed,
            said,
            clear: time(mic, "clear"),
            location_on: location["state"].as_str() == Some("on"),
            location_clear: time(location, "clear"),
        };
        if let Some(at) = stopped_at(&recorder, arrived, now) {
            out.push(item(&id, &label, at, now, tz));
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

fn item(device_id: &str, label: &str, at: DateTime<Utc>, now: DateTime<Utc>, tz: Tz) -> AttentionItem {
    let phone = match label.trim() {
        "" => "Your phone",
        l => l,
    };
    let (then, today) = (at.with_timezone(&tz), now.with_timezone(&tz).date_naive());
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

    /// A report with nothing waiting on the phone.
    fn states(pairs: &[(&str, &str)]) -> BTreeMap<String, Said> {
        pairs.iter().map(|(k, v)| (k.to_string(), Said { state: v.to_string(), waiting: false })).collect()
    }

    /// The same report with rows of every stream still on the phone.
    fn waiting(pairs: &[(&str, &str)]) -> BTreeMap<String, Said> {
        states(pairs).into_iter().map(|(k, said)| (k, Said { waiting: true, ..said })).collect()
    }

    fn mic(v: &Value, key: &str) -> Option<DateTime<Utc>> {
        time(&v["states"][MICROPHONE], key)
    }

    #[test]
    fn the_header_parses_or_is_refused_whole() {
        assert_eq!(
            parse_value("location=on; microphone=muted:schedule"),
            Some(states(&[("location", "on"), ("microphone", "muted:schedule")]))
        );
        assert_eq!(parse_value("microphone=recording;"), Some(states(&[("microphone", "recording")])));
        let marked = parse_value("location=on; microphone=recording waiting").unwrap();
        assert_eq!((marked["location"].waiting, marked["microphone"].waiting), (false, true));
        for bad in [
            "",
            "microphone",
            "microphone=",
            "micro phone=on",
            "microphone=on\u{e9}",
            "microphone=on later",
            "microphone=on waiting waiting",
            "microphone=on  waiting",
            "microphone= waiting",
        ] {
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
        let since = |v: &Value| mic(v, "since").unwrap();

        let first = merged(&Value::Null, &states(&[("microphone", "recording")]), t0, None);
        assert_eq!(since(&first), t0);
        // Muted is still running.
        let muted = merged(&first, &states(&[("microphone", "muted:schedule")]), t1, None);
        assert_eq!(since(&muted), t0);
        // The pause is where the stop began, and down after it is the same stop.
        let paused = merged(&muted, &states(&[("microphone", "paused:carplay")]), t1, None);
        let down = merged(&paused, &states(&[("microphone", "down")]), t2, None);
        assert_eq!((since(&paused), since(&down)), (t1, t1));
        assert_eq!(down["states"]["microphone"]["state"], "down");
        // `changed` moves with each new word and holds while the word repeats.
        let changed = |v: &Value| mic(v, "changed").unwrap();
        assert_eq!((changed(&muted), changed(&paused), changed(&down)), (t1, t1, t2));
        let again = merged(&down, &states(&[("microphone", "down")]), t2 + Duration::minutes(5), None);
        assert_eq!(changed(&again), t2);
        // `said` is the latest report.
        assert_eq!(mic(&again, "said"), Some(t2 + Duration::minutes(5)));
        // A relaunched app uploads a fix before its recorder has started, so
        // the request lists only location. The recorder's entry is kept.
        let relaunched = merged(&down, &states(&[("location", "on")]), t2 + Duration::minutes(5), None);
        assert_eq!(relaunched["states"]["microphone"], down["states"]["microphone"]);
        assert_eq!(relaunched["states"]["location"]["state"], "on");
    }

    #[test]
    fn clear_is_the_last_report_with_nothing_waiting() {
        let t0 = at("2030-01-09T08:00:00Z");
        let (t1, t2) = (t0 + Duration::minutes(5), t0 + Duration::minutes(10));
        let running = [("microphone", "recording")];
        // The first word comes with the rows it is uploading.
        let first = merged(&Value::Null, &waiting(&running), t0, None);
        assert_eq!(mic(&first, "clear"), None);
        let drained = merged(&first, &states(&running), t1, None);
        assert_eq!(mic(&drained, "clear"), Some(t1));
        // The next upload does not take it back.
        let next = merged(&drained, &waiting(&running), t2, None);
        assert_eq!((mic(&next, "clear"), mic(&next, "said")), (Some(t1), Some(t2)));
    }

    /// The phone says `down` hours after the app was closed. The outage
    /// began when the last row ended, and that is what keys the item, so the
    /// notice already sent for the silence is not sent again.
    #[test]
    fn a_recorder_found_stopped_stopped_when_its_last_row_ended() {
        let t0 = at("2030-01-09T20:00:00Z");
        let last_row = at("2030-01-09T23:15:00Z");
        let morning = at("2030-01-10T08:00:00Z");
        let running = merged(&Value::Null, &states(&[("microphone", "recording")]), t0, None);
        let down = [("microphone", "down")];
        assert_eq!(mic(&merged(&running, &states(&down), morning, Some(last_row)), "since"), Some(last_row));
        // No row from the stretch it was running, or none at all: when it said so.
        for none in [Some(t0 - Duration::hours(1)), Some(morning + Duration::minutes(1)), None] {
            assert_eq!(mic(&merged(&running, &states(&down), morning, none), "since"), Some(morning));
        }
        // Turned on and never started: no row says when.
        let off = merged(&Value::Null, &states(&[("microphone", "off")]), t0, None);
        assert_eq!(mic(&merged(&off, &states(&down), morning, None), "since"), Some(morning));
    }

    /// A recorder that has said `state` once, at `since`, with rows waiting.
    fn recorder(state: &str, since: DateTime<Utc>) -> Recorder {
        Recorder {
            state: state.into(),
            since,
            changed: since,
            said: since,
            clear: None,
            location_on: true,
            location_clear: None,
        }
    }

    /// The same recorder after it said the same thing again, `minutes` later.
    fn repeated(r: &Recorder, minutes: i64) -> Recorder {
        Recorder { said: r.changed + Duration::minutes(minutes), ..r.clone() }
    }

    #[test]
    fn a_recorder_is_down_once_it_has_said_so_again() {
        let since = at("2030-01-09T08:00:00Z");
        let r = recorder("down", since);
        // Said once. It may have restarted a second later, and the next
        // report can be an hour away, so no wait on the server's clock counts.
        assert_eq!(stopped_at(&r, Arrived::default(), since + Duration::hours(2)), None);
        assert_eq!(stopped_at(&repeated(&r, 9), Arrived::default(), since + Duration::hours(2)), None);
        assert_eq!(stopped_at(&repeated(&r, 10), Arrived::default(), since + Duration::minutes(10)), Some(since));
        // Later the day-scale items say it.
        assert_eq!(stopped_at(&repeated(&r, 10), Arrived::default(), since + Duration::days(4)), None);

        // Found down as a drive ends: stopped since the drive began, and the
        // repeat still counts from the first `down`, while the restart is tried.
        let arrived_at = since + Duration::minutes(30);
        let after_drive = Recorder { changed: arrived_at, said: arrived_at, ..r };
        assert_eq!(stopped_at(&after_drive, Arrived::default(), arrived_at + Duration::hours(1)), None);
        assert_eq!(
            stopped_at(&repeated(&after_drive, 10), Arrived::default(), arrived_at + Duration::hours(1)),
            Some(since)
        );
    }

    #[test]
    fn an_interruption_is_waited_out_for_an_hour() {
        let since = at("2030-01-09T08:00:00Z");
        let r = recorder("paused:interruption", since);
        let now = since + Duration::hours(3);
        // It ended a minute in and the phone has not reported since.
        assert_eq!(stopped_at(&r, Arrived::default(), now), None);
        assert_eq!(stopped_at(&repeated(&r, 59), Arrived::default(), now), None);
        assert_eq!(stopped_at(&repeated(&r, 60), Arrived::default(), now), Some(since));
    }

    #[test]
    fn a_choice_is_never_an_item() {
        let since = at("2030-01-09T08:00:00Z");
        let now = since + Duration::hours(5);
        for state in ["off", "denied", "paused:call", "paused:mute", "a-word-from-a-newer-app"] {
            let r = Recorder { clear: Some(now), location_clear: Some(now), ..repeated(&recorder(state, since), 240) };
            assert_eq!(stopped_at(&r, Arrived::default(), now), None, "{state}");
        }
    }

    /// A call in the middle of an outage is not an item while it lasts, and
    /// the outage after it is the one that began before it: the same `since`,
    /// so the same key and no second notice.
    #[test]
    fn a_call_in_the_middle_of_an_outage_does_not_start_a_new_one() {
        let t0 = at("2030-01-09T08:00:00Z");
        let (t1, t2) = (t0 + Duration::hours(1), t0 + Duration::hours(2));
        let down = merged(&Value::Null, &states(&[("microphone", "down")]), t0, None);
        let call = merged(&down, &states(&[("microphone", "paused:call")]), t1, None);
        let after = merged(&call, &states(&[("microphone", "down")]), t2, None);
        let times = |v: &Value| (mic(v, "since"), mic(v, "changed"));
        assert_eq!(times(&call), (Some(t0), Some(t1)));
        assert_eq!(times(&after), (Some(t0), Some(t2)));
        // Down through the night under a mute schedule: the same outage when the mute ends.
        let muted = merged(&after, &states(&[("microphone", "paused:mute")]), t2, None);
        let morning = merged(&muted, &states(&[("microphone", "down")]), t2 + Duration::hours(8), None);
        assert_eq!(times(&morning), (Some(t0), Some(t2 + Duration::hours(8))));
        // Turned off and on again is a choice, and what follows is new.
        let off = merged(&after, &states(&[("microphone", "off")]), t2, None);
        let later = merged(&off, &states(&[("microphone", "down")]), t2 + Duration::hours(1), None);
        assert_eq!(times(&later).0, Some(t2 + Duration::hours(1)));
    }

    #[test]
    fn a_pause_for_the_car_is_an_item_once_the_phone_reports_after_the_drive() {
        let since = at("2030-01-09T08:00:00Z");
        let r = recorder("paused:carplay", since);
        let moving = |minutes: i64| Arrived { captured: None, moving: Some(since + Duration::minutes(minutes)) };
        // The phone's last report with no fix left on it, `minutes` into the pause.
        let clear = |r: &Recorder, minutes: i64| Recorder {
            location_clear: Some(since + Duration::minutes(minutes)),
            ..repeated(r, minutes)
        };
        let late = since + Duration::hours(6);

        // On the road at 8:35, with everything uploaded then.
        assert_eq!(stopped_at(&clear(&r, 35), moving(35), since + Duration::minutes(40)), None);
        // A long stretch with no signal: nothing new from the phone, so
        // nothing says the drive is over, however old the last fix is.
        assert_eq!(stopped_at(&clear(&r, 35), moving(35), late), None);
        // Parked at 8:40. The phone, still paused, reports at 9:04 and 9:05.
        assert_eq!(stopped_at(&clear(&r, 64), moving(40), late), None);
        assert_eq!(stopped_at(&clear(&r, 65), moving(40), late), Some(since));
        // It reported at 9:05 with fixes still to send. They may show it moving.
        let uploading = Recorder { location_clear: Some(since + Duration::minutes(35)), ..repeated(&r, 65) };
        assert_eq!(stopped_at(&uploading, moving(40), late), None);
        // Connected in the driveway and never drove: counted from the pause.
        let before = Arrived { captured: None, moving: Some(since - Duration::minutes(10)) };
        assert_eq!(stopped_at(&clear(&r, 24), before, late), None);
        assert_eq!(stopped_at(&clear(&r, 25), before, late), Some(since));

        // No fix shows the drive: location is off, or its fixes carry no
        // speed, or the last moving fix is from an earlier day. Only the
        // length of the pause is left.
        let blind = Recorder { location_on: false, ..r.clone() };
        let old = Arrived { captured: None, moving: Some(since - Duration::days(1)) };
        for (r, arrived) in [(&blind, moving(40)), (&r, Arrived::default()), (&r, old)] {
            assert_eq!(stopped_at(&repeated(r, 119), arrived, late), None);
            assert_eq!(stopped_at(&repeated(r, 120), arrived, late), Some(since));
        }
    }

    #[test]
    fn a_recorder_that_says_it_runs_and_made_nothing_is_an_item() {
        let since = at("2030-01-09T06:00:00Z");
        let last = at("2030-01-09T08:00:00Z");
        let arrived = Arrived { captured: Some(last), moving: None };
        let now = last + Duration::hours(4);
        // Its last report with no microphone row left on the phone, `minutes` after the last row.
        let clear = |minutes: i64| Recorder {
            clear: Some(last + Duration::minutes(minutes)),
            ..recorder("recording", since)
        };

        assert_eq!(stopped_at(&clear(90), arrived, now), Some(last));
        assert_eq!(stopped_at(&clear(89), arrived, now), None);
        // Rows are still on the phone: offline for hours, or a send that
        // keeps failing. The last report with none left was at 8:00.
        assert_eq!(stopped_at(&clear(0), arrived, now), None);
        assert_eq!(stopped_at(&recorder("recording", since), arrived, now), None);
        // Restarted at 9:00 after the outage. By 10:29 it has not had the time.
        let restarted = |minutes: i64| Recorder { since: last + Duration::hours(1), ..clear(minutes) };
        assert_eq!(stopped_at(&restarted(149), arrived, now), None);
        assert_eq!(stopped_at(&restarted(150), arrived, now), Some(last));
        // A muted recorder makes muted rows, so the same holds for it.
        let muted = Recorder { state: "muted:place".into(), ..clear(90) };
        assert_eq!(stopped_at(&muted, arrived, now), Some(last));
        // Nothing was ever made, so nothing stopped.
        assert_eq!(stopped_at(&clear(90), Arrived::default(), now), None);
    }

    #[test]
    fn the_item_says_which_phone_and_when() {
        let tz: Tz = "America/Chicago".parse().unwrap();
        let stopped = at("2030-01-09T14:02:00Z");
        let same_day = item("dev_1", "Nick's iPhone", stopped, stopped + Duration::hours(1), tz);
        assert_eq!(same_day.key, format!("recorder:dev_1:{}", stopped.timestamp()));
        assert_eq!(
            same_day.body,
            "Nick's iPhone stopped recording at 8:02 AM. Open Virtues on it to start again."
        );
        let next_day = item("dev_1", " ", stopped, stopped + Duration::hours(20), tz);
        assert_eq!(
            next_day.body,
            "Your phone stopped recording yesterday at 8:02 AM. Open Virtues on it to start again."
        );
        let later = item("dev_1", "", stopped, stopped + Duration::days(2), tz);
        assert!(later.body.starts_with("Your phone stopped recording on January 9 at 8:02 AM."), "{}", later.body);
    }

    async fn phone(pool: &PgPool, id: &str, kind: &str) {
        sqlx::query("INSERT INTO app_device (id, user_id, kind, label) VALUES ($1, $2, $3, 'iPhone')")
            .bind(id)
            .bind(crate::middleware::http::OWNER_USER_ID)
            .bind(kind)
            .execute(pool)
            .await
            .unwrap();
    }

    /// A microphone row that ends at `ended`.
    async fn audio_row(pool: &PgPool, id: &str, ended: DateTime<Utc>) {
        sqlx::query(
            "INSERT INTO data_audio_recording (id, source_stream_id, started_at, ended_at, source_table, source_provider)
             VALUES ($1, $1, $2, $3, 'stream_ios_microphone', 'ios')",
        )
        .bind(id)
        .bind(ended - Duration::minutes(5))
        .bind(ended)
        .execute(pool)
        .await
        .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_report_is_stored_and_a_stopped_recorder_is_listed(pool: PgPool) {
        phone(&pool, "dev_phone", PHONE).await;
        let db = Database::from_pool(pool.clone());
        let now = Utc::now();

        // Recording two hours ago, then down forty minutes ago and again at twenty.
        let running = states(&[("location", "on"), ("microphone", "recording")]);
        record_at(&pool, "dev_phone", &running, now - Duration::hours(2)).await.unwrap();
        assert!(items(&db).await.unwrap().is_empty());

        let down = states(&[("location", "on"), ("microphone", "down")]);
        record_at(&pool, "dev_phone", &down, now - Duration::minutes(40)).await.unwrap();
        assert!(items(&db).await.unwrap().is_empty());
        record_at(&pool, "dev_phone", &down, now - Duration::minutes(20)).await.unwrap();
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

    /// Only a phone is judged. A Mac or an agent that sends the header is
    /// stored and never listed.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_device_that_is_not_a_phone_is_never_listed(pool: PgPool) {
        phone(&pool, "dev_mac", "desktop_app").await;
        let db = Database::from_pool(pool.clone());
        let now = Utc::now();
        let down = states(&[("microphone", "down")]);
        record_at(&pool, "dev_mac", &down, now - Duration::minutes(40)).await.unwrap();
        record_at(&pool, "dev_mac", &down, now - Duration::minutes(20)).await.unwrap();
        assert!(items(&db).await.unwrap().is_empty());
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_unchanged_report_is_written_again_only_after_a_minute(pool: PgPool) {
        phone(&pool, "dev_phone", PHONE).await;
        async fn stored(pool: &PgPool) -> Value {
            sqlx::query_scalar("SELECT device_info->'streams' FROM app_device WHERE id = 'dev_phone'")
                .fetch_one(pool)
                .await
                .unwrap()
        }
        let t0 = at("2030-01-09T08:00:00Z");
        let after = |seconds: i64| t0 + Duration::seconds(seconds);
        let running = [("microphone", "recording")];
        record_at(&pool, "dev_phone", &waiting(&running), t0).await.unwrap();
        record_at(&pool, "dev_phone", &waiting(&running), after(30)).await.unwrap();
        assert_eq!(mic(&stored(&pool).await, "said"), Some(t0));
        // The upload finished: that is news, and it is written at once.
        record_at(&pool, "dev_phone", &states(&running), after(40)).await.unwrap();
        assert_eq!(mic(&stored(&pool).await, "clear"), Some(after(40)));
        record_at(&pool, "dev_phone", &states(&running), after(70)).await.unwrap();
        assert_eq!(mic(&stored(&pool).await, "said"), Some(after(40)));
        record_at(&pool, "dev_phone", &states(&running), after(130)).await.unwrap();
        assert_eq!(mic(&stored(&pool).await, "said"), Some(after(130)));
        // A change is written at once.
        record_at(&pool, "dev_phone", &states(&[("microphone", "down")]), after(140)).await.unwrap();
        assert_eq!(mic(&stored(&pool).await, "said"), Some(after(140)));
    }

    /// The app was closed in the night. The silence is an item first, and
    /// the phone's `down` in the morning is the same outage under the same
    /// key, named for when the last row ended.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn silence_and_the_down_that_follows_are_one_outage(pool: PgPool) {
        phone(&pool, "dev_phone", PHONE).await;
        let db = Database::from_pool(pool.clone());
        let now = Utc::now();
        let ended = now - Duration::hours(9);
        audio_row(&pool, "rec_last", ended).await;
        let running = [("microphone", "recording")];
        record_at(&pool, "dev_phone", &states(&running), now - Duration::hours(12)).await.unwrap();

        // Its rows were all in by then, and a report two hours on still says
        // it records with nothing to send.
        record_at(&pool, "dev_phone", &states(&running), ended + Duration::hours(2)).await.unwrap();
        let silent = items(&db).await.unwrap();
        assert_eq!(silent.len(), 1, "{silent:?}");
        assert_eq!(silent[0].key, format!("recorder:dev_phone:{}", ended.timestamp()));

        // Relaunched in the morning, it says it is down, twice.
        let down = states(&[("microphone", "down")]);
        record_at(&pool, "dev_phone", &down, now - Duration::minutes(30)).await.unwrap();
        record_at(&pool, "dev_phone", &down, now - Duration::minutes(15)).await.unwrap();
        let found = items(&db).await.unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].key, silent[0].key);
        let tz = home_tz(&pool, now).await;
        let clock = ended.with_timezone(&tz).format("%-I:%M %p").to_string();
        assert!(found[0].body.contains(&clock), "{} should name {clock}", found[0].body);
    }

    /// A fix that shows the phone moving keeps a pause for the car quiet
    /// until the phone reports, with no fix left to send, long after it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_drive_is_read_from_the_fixes(pool: PgPool) {
        phone(&pool, "dev_phone", PHONE).await;
        let db = Database::from_pool(pool.clone());
        let now = Utc::now();
        // Paused for the car an hour ago, and the phone said so again ten
        // minutes ago with every fix uploaded.
        let paused = states(&[("location", "on"), ("microphone", "paused:carplay")]);
        record_at(&pool, "dev_phone", &paused, now - Duration::hours(1)).await.unwrap();
        record_at(&pool, "dev_phone", &paused, now - Duration::minutes(10)).await.unwrap();
        let fix = |id: &'static str, minutes: i64, speed: f64| {
            sqlx::query(
                "INSERT INTO data_location_point (id, latitude, longitude, speed, occurred_at, source_stream_id, source_table, source_provider)
                 VALUES ($1, 10.0, 20.0, $2, $3, $1, 'location', 'ios')",
            )
            .bind(id)
            .bind(speed)
            .bind(now - Duration::minutes(minutes))
        };

        // On the road until just before that report.
        fix("fix_moving", 12, 20.0).execute(&pool).await.unwrap();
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

        // The same report with fixes still on the phone says nothing yet.
        sqlx::query("UPDATE app_device SET device_info = device_info #- '{streams,states,location,clear}'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(items(&db).await.unwrap().is_empty());
    }
}
