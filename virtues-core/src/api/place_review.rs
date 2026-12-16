//! "Help Virtues out": each place's title, the places the map can't name as
//! questions for the person, and their answers (`dayback/src/main.js:
//! 2113-2201`, `dayback/build.py:181-216` and `521-575`).
//!
//! A place's title is, in order: the name the person gave; Home or Work, as
//! the person set them; a place the map has there that the person paid at
//! during a stay (`paid_match`); the map's clear match (`maps::naming`); else
//! the city it lies in. A purchase or a clear match the person said was wrong
//! steps aside. Either is accepted without asking.
//!
//! Every other place is asked about only when it is likely to matter to the
//! story of a life, by one of three tests over the last `WINDOW_WEEKS` weeks
//! (`reason_for`, `one_a_trip`, `favorites`): you keep going back (stays on
//! `RETURN_DAYS` days or more), you slept there away from home (one place a
//! trip), or you marked a photo taken there as a favorite. A long visit, an
//! ordinary photo or a calendar event asks nothing by itself, so a trip of
//! museums and cafes is not a pile of questions; such a place keeps its
//! city as its title. A single stop under `SHORT_STOP_MS` is never asked
//! about. Home and Work come first, then places you keep going back to by
//! hours, then the other two tests, latest first.
//!
//! At most `SHOWN_AT_ONCE` questions are returned, the ones already shown
//! first, and at most `NEW_A_DAY` new ones a local day (`visible`). Reading
//! the list stamps `shown_at` on a question returned for the first time: that
//! stamp is what the daily limit counts. "Name more places" (`more`) returns
//! the next place past the limit, then places that passed no test, one at a
//! time, and stamps nothing. A place set aside with "Not now" `LATER_LIMIT`
//! times is not asked about again.
//!
//! Home and Work are never assumed, and asked about once. Where the time
//! went picks the place to ask about: "Is this home?" for the place with the
//! most nights, "Is this where you work?" for the place with the most time
//! otherwise, among places stayed at twice or more (`build.py:204-206`). On
//! "no" the person points to the right place on the map instead. Neither is
//! asked again unless a different place has led for most of the last four
//! weeks: then "Is this your home now?".
//!
//! An answer is written to the place's `wiki_places` row, the row "Name this
//! place" writes: a name and its category in their columns, "just passing
//! through" and a rejected match in its metadata. Answered once, a place is
//! never asked again. The map's match is worked out when a place is read and
//! never stored.
//!
//! "Not now" sets a question aside for `LATER_DAYS` (`ask_after` in the
//! metadata). Each question carries the last four weeks there, day by day,
//! so the person can see why it is asked, and one visit with what else
//! happened during it (`Visit`): what you paid for, your calendar, a recorded
//! conversation, a message you sent, the photos you took. Those clues are read
//! from your own records when the question is asked; nothing is stored.
//!
//! Naming a place joins the unnamed places beside it that the map puts at the
//! same spot, split where the phone's position drifted (`join_neighbors`),
//! and any place close by with the same name, or Home or Work when the name
//! means them (`entity_resolution::place_merge`). Undo of the name leaves
//! those joined.
//!
//! A name you typed that carries more than a name ("that hotel by the
//! station", "Corner Cup / the one by the park", `place_merge::noted_name`)
//! is asked about once: "Is this the right name?", with the map's names to
//! pick from. Any name you give, or "Keep this name", settles it
//! (`name_checked`).

use std::collections::HashMap;

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};

use crate::error::{Error, Result};
use crate::maps::naming::{Naming, Tiles};
#[cfg(test)]
use crate::maps::naming::Candidate;

/// Slept at this long, a place is someone's home: the question is whose
/// (`build.py:579`, `resid`).
const OVERNIGHT_MS: i64 = 60 * 60_000;
/// The local small hours that make a stay a night there (`build.py:181-193`).
const SMALL_HOURS: (u32, u32) = (1, 5);
/// A tap on the map this near a place with stays is that place.
const TAP_M: f64 = 150.0;
/// A place has taken over Home or Work when it leads this many of the last
/// `RECENT_WEEKS` weeks.
const RECENT_WEEKS: i64 = 4;
const LEAD_WEEKS: usize = 3;
/// How long "Not now" sets a question aside.
const LATER_DAYS: i64 = 7;
/// "Not now" this many times, and a place is not asked about again.
const LATER_LIMIT: i64 = 2;
/// The weeks the three tests read.
const WINDOW_WEEKS: i64 = 8;
/// Stays on this many separate local days: you keep going back.
const RETURN_DAYS: usize = 3;
/// Nights away whose stays are this many days apart or less are one trip.
const TRIP_GAP_DAYS: i64 = 2;
/// A night this far from home or farther is a night on a trip.
const TRIP_M: f64 = 50_000.0;
/// A place whose only stay is shorter than this is never asked about.
const SHORT_STOP_MS: i64 = 30 * 60_000;
/// A favorite photo this near a stay, during it, marks the place.
const MARK_M: f64 = 150.0;
/// How many questions the list returns at a time.
const SHOWN_AT_ONCE: usize = 1;
/// How many questions may be shown for the first time in one local day.
const NEW_A_DAY: usize = 1;
/// The most clues a question shows about its visit.
const MAX_CLUES: usize = 4;
/// A message you sent is quoted up to this many characters, cut at a word.
const WORDS_MAX: usize = 90;
/// An unnamed place this close to one you name can be the same place.
const NEIGHBOR_M: f64 = 150.0;
/// Two map places of one name this close together are the same place.
const SAME_SPOT_M: f64 = 25.0;
/// The most phone points a question carries for its map.
const POINTS_MAX: i64 = 300;

/// A place with stays, and where its time went.
#[derive(Clone)]
struct Place {
    id: String,
    name: String,
    is_named: bool,
    passing_through: bool,
    rejected_match: Option<String>,
    /// The person said it's where they work.
    is_work: bool,
    /// The person said it isn't home, or isn't where they work.
    not_home: bool,
    not_work: bool,
    /// "Not now": the place is not asked about before this.
    ask_after: Option<DateTime<Utc>>,
    /// How many times "Not now" was answered.
    later_count: i64,
    /// When its question was first returned, if it has been.
    shown_at: Option<DateTime<Utc>>,
    /// You gave or kept its name after seeing it as a question.
    name_checked: bool,
    /// The time-weighted centre of its stays.
    latitude: f64,
    longitude: f64,
    tz: Tz,
    /// Its stays, as `(start, end)`.
    stays: Vec<(DateTime<Utc>, DateTime<Utc>)>,
    total_ms: i64,
    /// Time in stays that run through the local small hours.
    night_ms: i64,
}

impl Place {
    fn hours(&self) -> f64 {
        (self.total_ms as f64 / 360_000.0).round() / 10.0
    }
}

/// Every place with stays, each stay counted at the place it links to now
/// (the newest link, as the Timeline's day reads it).
async fn places(pool: &PgPool) -> Result<Vec<Place>> {
    let rows = sqlx::query(
        r#"SELECT p.id, p.name, COALESCE(p.is_named, false) AS is_named,
                  COALESCE(p.metadata->>'passing_through' = 'true', false) AS passing_through,
                  p.metadata->>'rejected_match' AS rejected_match,
                  COALESCE(p.metadata->>'is_work' = 'true', false) AS is_work,
                  COALESCE(p.metadata->>'not_home' = 'true', false) AS not_home,
                  COALESCE(p.metadata->>'not_work' = 'true', false) AS not_work,
                  (p.metadata->>'ask_after')::timestamptz AS ask_after,
                  COALESCE((p.metadata->>'later_count')::bigint, 0) AS later_count,
                  (p.metadata->>'shown_at')::timestamptz AS shown_at,
                  COALESCE(p.metadata->>'name_checked' = 'true', false) AS name_checked,
                  v.latitude, v.longitude, v.started_at,
                  COALESCE(v.ended_at, v.started_at + make_interval(mins => COALESCE(v.duration_minutes, 0))) AS ended_at
           FROM data_location_visit v
           JOIN LATERAL (
               SELECT er.entity_id FROM wiki_refs er
               WHERE er.source_table = 'data_location_visit' AND er.source_id = v.id AND er.entity_type = 'place'
               ORDER BY er.created_at DESC LIMIT 1
           ) er ON TRUE
           JOIN wiki_places p ON p.id = er.entity_id
           WHERE v.deleted_at_source IS NULL AND NOT v.is_archived
           ORDER BY p.id, v.started_at"#,
    )
    .fetch_all(pool)
    .await?;
    let mut out: Vec<Place> = Vec::new();
    let mut sums: Vec<(f64, f64, f64)> = Vec::new();
    for r in &rows {
        let id: String = r.try_get("id")?;
        let (lat, lon): (f64, f64) = (r.try_get("latitude")?, r.try_get("longitude")?);
        let (s, e): (DateTime<Utc>, DateTime<Utc>) = (r.try_get("started_at")?, r.try_get("ended_at")?);
        if out.last().is_none_or(|p| p.id != id) {
            out.push(Place {
                id,
                name: r.try_get("name")?,
                is_named: r.try_get("is_named")?,
                passing_through: r.try_get("passing_through")?,
                rejected_match: r.try_get("rejected_match")?,
                is_work: r.try_get("is_work")?,
                not_home: r.try_get("not_home")?,
                not_work: r.try_get("not_work")?,
                ask_after: r.try_get("ask_after")?,
                later_count: r.try_get("later_count")?,
                shown_at: r.try_get("shown_at")?,
                name_checked: r.try_get("name_checked")?,
                latitude: lat,
                longitude: lon,
                tz: chrono_tz::UTC,
                stays: Vec::new(),
                total_ms: 0,
                night_ms: 0,
            });
            sums.push((0.0, 0.0, 0.0));
        }
        let (p, sum) = (out.last_mut().expect("pushed above"), sums.last_mut().expect("pushed above"));
        let w = (e - s).num_milliseconds().max(1) as f64;
        *sum = (sum.0 + lat * w, sum.1 + lon * w, sum.2 + w);
        p.stays.push((s, e));
    }
    for (p, (la, lo, w)) in out.iter_mut().zip(sums) {
        (p.latitude, p.longitude) = (la / w, lo / w);
        p.tz = crate::timezone::coords_to_tz(p.latitude, p.longitude)
            .and_then(|z| z.parse().ok())
            .unwrap_or(chrono_tz::UTC);
        for &(s, e) in &p.stays {
            let dur = (e - s).num_milliseconds().max(0);
            p.total_ms += dur;
            if covers_small_hours(s, e, p.tz) {
                p.night_ms += dur;
            }
        }
    }
    Ok(out)
}

fn local(t: DateTime<Utc>, tz: Tz) -> NaiveDateTime {
    t.with_timezone(&tz).naive_local()
}

/// Whether a stay runs through any local 01:00-05:00: the person slept there
/// (`build.py:181-193`), however late they arrived.
fn covers_small_hours(s: DateTime<Utc>, e: DateTime<Utc>, tz: Tz) -> bool {
    let mut day = local(s, tz).date();
    let last = local(e, tz).date();
    while day <= last {
        let at = |h: u32| day.and_hms_opt(h, 0, 0).and_then(|t| tz.from_local_datetime(&t).earliest());
        if let (Some(a), Some(b)) = (at(SMALL_HOURS.0), at(SMALL_HOURS.1)) {
            if s < b && e > a {
                return true;
            }
        }
        let Some(next) = day.succ_opt() else { break };
        day = next;
    }
    false
}

/// The place that led most of the last four weeks by `score` (time in that
/// week's stays, as the caller counts it), among `eligible` places.
fn taken_over<'a>(
    places: &'a [Place],
    now: DateTime<Utc>,
    score: impl Fn(&Place, DateTime<Utc>, DateTime<Utc>) -> i64,
    eligible: impl Fn(&Place) -> bool,
) -> Option<&'a Place> {
    let mut leads: HashMap<&str, usize> = HashMap::new();
    for k in 0..RECENT_WEEKS {
        let (a, b) = (now - chrono::Duration::weeks(k + 1), now - chrono::Duration::weeks(k));
        let lead = places
            .iter()
            .filter(|p| eligible(p))
            .map(|p| (p, score(p, a, b)))
            .filter(|(_, t)| *t > 0)
            .max_by_key(|(p, t)| (*t, std::cmp::Reverse(p.id.as_str())));
        if let Some((p, _)) = lead {
            *leads.entry(p.id.as_str()).or_default() += 1;
        }
    }
    let (id, n) = leads.into_iter().max_by_key(|(id, n)| (*n, std::cmp::Reverse(*id)))?;
    (n >= LEAD_WEEKS).then(|| places.iter().find(|p| p.id == id)).flatten()
}

/// Time in the stays begun in `[a, b)`, all of them or only the nights.
fn time_in(p: &Place, a: DateTime<Utc>, b: DateTime<Utc>, nights_only: bool) -> i64 {
    p.stays
        .iter()
        .filter(|(s, e)| *s >= a && *s < b && (!nights_only || covers_small_hours(*s, *e, p.tz)))
        .map(|(s, e)| (*e - *s).num_milliseconds().max(0))
        .sum()
}

/// What to ask about Home and Work, as `(place id, changed)`, `changed` when
/// the person already set it elsewhere (`build.py:204-206`, as questions).
/// Unset, the question is about the place with the most nights (Home) or the
/// most time otherwise among places stayed at twice or more (Work), unless
/// the person said no to it; then nothing, until a different place leads
/// most of the last four weeks. Set, only such a place is asked about.
fn to_ask(places: &[Place], home: Option<&str>, now: DateTime<Utc>) -> (Option<(String, bool)>, Option<(String, bool)>) {
    let pick = |lead: Option<&Place>, recent: Option<&Place>, set: Option<&str>, no: fn(&Place) -> bool| -> Option<(String, bool)> {
        match set {
            None => match lead {
                Some(l) if !no(l) => Some((l.id.clone(), false)),
                _ => recent.filter(|r| !no(r) && Some(r.id.as_str()) != lead.map(|l| l.id.as_str())).map(|r| (r.id.clone(), false)),
            },
            Some(h) => recent.filter(|r| r.id != h && !no(r)).map(|r| (r.id.clone(), true)),
        }
    };
    let lead_home = places.iter().filter(|p| p.night_ms > 0).max_by_key(|p| (p.night_ms, std::cmp::Reverse(p.id.as_str())));
    let recent_home = taken_over(places, now, |p, a, b| time_in(p, a, b, true), |_| true);
    let ask_home = pick(lead_home, recent_home, home, |p| p.not_home);

    let work = places.iter().find(|p| p.is_work).map(|p| p.id.as_str());
    // Never the place slept at most, set as Home or not, as the prototype
    // leaves Home out of Work.
    let slept = lead_home.map(|p| p.id.as_str());
    let eligible = |p: &Place| {
        p.stays.len() >= 2
            && Some(p.id.as_str()) != home
            && Some(p.id.as_str()) != slept
            && Some(&p.id) != ask_home.as_ref().map(|(id, _)| id)
    };
    let lead_work = places.iter().filter(|p| eligible(p)).max_by_key(|p| (p.total_ms, std::cmp::Reverse(p.id.as_str())));
    let recent_work = taken_over(places, now, |p, a, b| time_in(p, a, b, false), eligible);
    let ask_work = pick(lead_work, recent_work, work, |p| p.not_work);
    (ask_home, ask_work)
}

/// The city home most likely is, and its zone, for Setup to offer before
/// anyone has said: the place set as Home, else the place with the most
/// nights the person hasn't said isn't home. `None` without such a place, or
/// when the box's map names no city there.
pub async fn home_city(pool: &PgPool) -> Result<Option<(String, Tz)>> {
    let all = places(pool).await?;
    let home = set_home(pool).await?;
    let pick = match home.as_deref().and_then(|h| all.iter().find(|p| p.id == h)) {
        Some(p) => Some(p),
        None => all
            .iter()
            .filter(|p| p.night_ms > 0 && !p.not_home)
            .max_by_key(|p| (p.night_ms, std::cmp::Reverse(p.id.as_str()))),
    };
    let Some(p) = pick else { return Ok(None) };
    let naming = Tiles::default().name(p.latitude, p.longitude).await;
    Ok(naming.city.map(|c| (c, p.tz)))
}

async fn set_home(pool: &PgPool) -> Result<Option<String>> {
    Ok(sqlx::query_scalar::<_, Option<String>>("SELECT home_place_id FROM app_user_profile LIMIT 1")
        .fetch_optional(pool)
        .await?
        .flatten())
}

/// A place's title, and where it came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceTitle {
    pub title: String,
    /// `named` (the person's own), `home` and `work` (as the person set
    /// them), `purchase` (a place the map has there that the person paid
    /// at), `map` (a clear match), `city`, or `none`.
    pub source: &'static str,
}

fn title(p: &Place, naming: &Naming, home: Option<&str>, paid: &[String]) -> PlaceTitle {
    let t = |title: &str, source| PlaceTitle { title: title.to_string(), source };
    if p.is_named {
        return t(&p.name, "named");
    }
    if home == Some(p.id.as_str()) {
        return t("Home", "home");
    }
    if p.is_work {
        return t("Work", "work");
    }
    // Slept at, with a hotel near: the person is asked whether it was the
    // hotel, never told it was the restaurant next door.
    let hotel_night = p.night_ms > OVERNIGHT_MS && naming.lodging.as_ref().is_some_and(|l| Some(&l.name) != naming.name.as_ref());
    if !hotel_night {
        if let Some(n) = paid_match(naming, paid).filter(|n| p.rejected_match.as_deref() != Some(n.as_str())) {
            return t(&n, "purchase");
        }
    }
    match (&naming.name, &naming.city) {
        (Some(n), _) if naming.tier == "confident" && p.rejected_match.as_deref() != Some(n) && !hotel_night => t(n, "map"),
        (_, Some(c)) => t(c, "city"),
        _ => t("Unnamed place", "none"),
    }
}

/// The titles of `ids`, by place id: what a stay at each place is called.
pub async fn titles(pool: &PgPool, ids: &[String]) -> Result<HashMap<String, PlaceTitle>> {
    let all = places(pool).await?;
    let home = set_home(pool).await?;
    let wanted: Vec<&Place> = all.iter().filter(|p| ids.contains(&p.id)).collect();
    let unset: Vec<&Place> = wanted.iter().copied().filter(|p| !p.is_named && !p.is_work && home.as_deref() != Some(p.id.as_str())).collect();
    let paid = purchases(pool, &unset).await?;
    let mut tiles = Tiles::default();
    let mut out = HashMap::new();
    for p in wanted {
        let naming = tiles.name(p.latitude, p.longitude).await;
        out.insert(p.id.clone(), title(p, &naming, home.as_deref(), paid_at(&paid, p)));
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct Review {
    /// The questions to show now, in order: at most `SHOWN_AT_ONCE`, or one
    /// for "Name more places".
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Question {
    /// `home`: "Is this home?"; `work`: "Is this where you work?"; `place`:
    /// what the place was.
    pub ask: &'static str,
    /// For `home` and `work`: the person set it elsewhere, and this place has
    /// led since: "Is this your home now?".
    pub changed: bool,
    pub id: String,
    pub latitude: f64,
    pub longitude: f64,
    pub hours: f64,
    pub stop_count: usize,
    /// Slept at: the question is whose home it was.
    pub overnight: bool,
    pub naming: Naming,
    /// The map's match the person said was wrong, left out of the choices.
    pub rejected_match: Option<String>,
    /// The place's title until it's answered: its city.
    pub title: String,
    /// When the person was there, in words: "the weekend of Jul 25-26,
    /// mostly overnight".
    pub recall: String,
    /// The day with the most time there: "See that full day".
    pub best_day: Option<NaiveDate>,
    /// A typical week there, from the first stay to the last (a week at the
    /// least): hours, and nights.
    pub hours_a_week: f64,
    pub nights_a_week: f64,
    /// The last four weeks there, a day each, oldest first, ending today.
    pub days: Vec<PlaceDay>,
    /// Which test made your server ask, and the day that shows it. Home and
    /// Work questions carry one when the place also passes a test.
    pub reason: Option<Reason>,
    /// Where your phone was during its recent stays, `[lat, lon]`, thinned to
    /// `POINTS_MAX`, for the map.
    pub points: Vec<[f64; 2]>,
    /// A nearby place your calendar names: an event during a stay whose
    /// location starts with that place's name. Offered first.
    pub suggested: Option<String>,
    /// One stay there and what else happened during it, so you can tell
    /// where you were. None for a place with no stay to show.
    pub visit: Option<Visit>,
}

/// Why a place is asked about.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reason {
    /// `returns` (stays on several days), `night` (a night there, away from
    /// home, at the trip's main place), `favorite` (a favorite photo taken
    /// there), or `name` (the name you typed carries a note; `day` is your
    /// longest stay there).
    pub test: &'static str,
    /// For `returns` the first of those days, otherwise the latest day that
    /// passed the test, in the place's own time.
    pub day: NaiveDate,
    /// For `returns`: on how many days.
    pub days: usize,
}

/// The visit a question shows: one stay at the place, and what else happened
/// during it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Visit {
    pub started_at: DateTime<Utc>,
    pub ended_at: DateTime<Utc>,
    /// The place's time zone, so the times read as they did there.
    pub tz: String,
    /// At most `MAX_CLUES`, in order of time.
    pub clues: Vec<Clue>,
}

/// One thing that happened during a visit.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Clue {
    pub at: DateTime<Utc>,
    /// `paid` (`name` is the merchant, with `cents` and `currency`), `event`
    /// (`name` is its title), `talked` (`name` is the recorded conversation's
    /// title), `sent` (`words` is your message and `name` who it went to,
    /// unless it went to a group), or `photos` (`count`, and `favorites`).
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cents: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favorites: Option<i64>,
}

/// The stays begun in the last `WINDOW_WEEKS` weeks, or still running then.
fn window_stays(p: &Place, now: DateTime<Utc>) -> impl Iterator<Item = &(DateTime<Utc>, DateTime<Utc>)> {
    let from = now - chrono::Duration::weeks(WINDOW_WEEKS);
    p.stays.iter().filter(move |(_, e)| *e > from)
}

/// Never asked about: a place whose only stay is a short stop.
fn too_brief(p: &Place) -> bool {
    p.stays.len() == 1 && p.total_ms < SHORT_STOP_MS
}

/// The first two tests, which need nothing but the place's stays: you keep
/// going back, or you slept there away from home (`one_a_trip` then keeps
/// one place a trip). The third (`favorites`) reads photos.
fn reason_for(p: &Place, home: Option<&str>, now: DateTime<Utc>) -> Option<Reason> {
    let mut days: Vec<NaiveDate> = window_stays(p, now).map(|(s, _)| local(*s, p.tz).date()).collect();
    days.sort();
    days.dedup();
    if days.len() >= RETURN_DAYS {
        return Some(Reason { test: "returns", day: days[0], days: days.len() });
    }
    if home == Some(p.id.as_str()) {
        return None;
    }
    window_stays(p, now)
        .filter(|&&(s, e)| covers_small_hours(s, e, p.tz))
        .map(|(s, _)| *s)
        .max()
        .map(|s| Reason { test: "night", day: local(s, p.tz).date(), days: 0 })
}

/// One place a trip. A trip is nights at places at least `TRIP_M` from
/// `home` (anywhere, when home is not known yet) whose stays lie at most
/// `TRIP_GAP_DAYS` apart. The place with the most time in a trip is its
/// main place, whichever test it passed (three nights at a hotel is also
/// "you keep going back"), and the trip's other places lose their `night`
/// reason. A phone that puts one hotel in two places, or a trip that moves
/// on, asks once. A night near home, at a friend's, is no trip and keeps
/// its reason.
fn one_a_trip(places: &[&Place], reasons: &mut HashMap<String, Reason>, home: Option<(f64, f64)>, now: DateTime<Utc>) {
    let far = |p: &Place| home.is_none_or(|(lat, lon)| crate::geo::haversine_distance(lat, lon, p.latitude, p.longitude) >= TRIP_M);
    let travel: Vec<&Place> =
        places.iter().copied().filter(|p| far(p) && reasons.get(&p.id).is_some_and(|r| matches!(r.test, "night" | "returns"))).collect();
    // (first day, last day, place, length) for each night stay.
    let mut nights: Vec<(NaiveDate, NaiveDate, &str, i64)> = travel
        .iter()
        .flat_map(|p| {
            window_stays(p, now)
                .filter(|&&(s, e)| covers_small_hours(s, e, p.tz))
                .map(|&(s, e)| (local(s, p.tz).date(), local(e, p.tz).date(), p.id.as_str(), (e - s).num_milliseconds()))
        })
        .collect();
    nights.sort();
    let mut keep = std::collections::HashSet::new();
    let mut trip: HashMap<&str, i64> = HashMap::new();
    let mut trip_end: Option<NaiveDate> = None;
    let mut close = |trip: &mut HashMap<&str, i64>| {
        if let Some((id, _)) = trip.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))) {
            keep.insert(id.to_string());
        }
        trip.clear();
    };
    for (first, last, id, ms) in nights {
        if trip_end.is_some_and(|end| (first - end).num_days() > TRIP_GAP_DAYS) {
            close(&mut trip);
        }
        *trip.entry(id).or_default() += ms;
        trip_end = Some(trip_end.map_or(last, |end| end.max(last)));
    }
    close(&mut trip);
    reasons.retain(|id, r| r.test != "night" || keep.contains(id) || !travel.iter().any(|p| p.id == *id));
}

/// Hours in the window, for the order among places you keep going back to.
fn window_ms(p: &Place, now: DateTime<Utc>) -> i64 {
    window_stays(p, now).map(|(s, e)| (*e - *s).num_milliseconds().max(0)).sum()
}

/// The third test, for `places`: a photo you marked as a favorite, taken
/// within `MARK_M` of a place during one of its stays in the window, with
/// the latest such day.
async fn favorites(pool: &PgPool, places: &[&Place], now: DateTime<Utc>) -> Result<HashMap<String, Reason>> {
    let (mut ids, mut starts, mut ends, mut lats, mut lons) = (vec![], vec![], vec![], vec![], vec![]);
    for p in places {
        for &(s, e) in window_stays(p, now) {
            ids.push(p.id.clone());
            starts.push(s);
            ends.push(e);
            lats.push(p.latitude);
            lons.push(p.longitude);
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    // A degree of latitude is about 111 km; longitude narrows by cos(lat).
    let deg = MARK_M / 111_000.0;
    let rows = sqlx::query(
        "WITH s AS (SELECT * FROM unnest($1::text[], $2::timestamptz[], $3::timestamptz[], $4::float8[], $5::float8[]) \
         AS s(place, started_at, ended_at, lat, lon)) \
         SELECT s.place, max(ph.occurred_at) AS at FROM s \
         JOIN data_content_photo ph ON ph.occurred_at >= s.started_at AND ph.occurred_at < s.ended_at \
         AND ph.is_favorite AND ph.kind <> 'screenshot' AND ph.deleted_at_source IS NULL AND NOT ph.is_archived \
         AND abs(ph.latitude - s.lat) < $6 AND abs(ph.longitude - s.lon) < $6 / greatest(cos(radians(s.lat)), 0.01) \
         GROUP BY s.place",
    )
    .bind(&ids)
    .bind(&starts)
    .bind(&ends)
    .bind(&lats)
    .bind(&lons)
    .bind(deg)
    .fetch_all(pool)
    .await?;
    let mut out = HashMap::new();
    for r in rows {
        let id: String = r.try_get("place")?;
        let at: DateTime<Utc> = r.try_get("at")?;
        // absent-ok: this is a lookup in `places`, not a query result. The ids
        // sent to the query came from `places`, so the place is found.
        let tz = places.iter().find(|p| p.id == id).map(|p| p.tz).unwrap_or(chrono_tz::UTC);
        out.insert(id, Reason { test: "favorite", day: local(at, tz).date(), days: 0 });
    }
    Ok(out)
}

/// The calendar events that name a location during `stays` (`(place, start,
/// end)`), as their location in lower case and their start, by place. Not
/// cancelled, not declined, not all day.
async fn located_events(pool: &PgPool, stays: &[(String, DateTime<Utc>, DateTime<Utc>)]) -> Result<HashMap<String, Vec<(String, DateTime<Utc>)>>> {
    if stays.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<&str> = stays.iter().map(|(p, _, _)| p.as_str()).collect();
    let starts: Vec<DateTime<Utc>> = stays.iter().map(|(_, s, _)| *s).collect();
    let ends: Vec<DateTime<Utc>> = stays.iter().map(|(_, _, e)| *e).collect();
    let rows = sqlx::query(
        "SELECT DISTINCT s.place, lower(trim(e.location_name)) AS location, e.started_at FROM data_calendar_event e \
         JOIN unnest($1::text[], $2::timestamptz[], $3::timestamptz[]) AS s(place, a, b) ON e.started_at < s.b AND e.ended_at > s.a \
         WHERE nullif(trim(e.location_name), '') IS NOT NULL AND NOT e.is_all_day \
         AND e.deleted_at_source IS NULL AND NOT e.is_archived \
         AND lower(coalesce(e.status, '')) <> 'cancelled' AND lower(coalesce(e.response_status, '')) <> 'declined'",
    )
    .bind(&ids)
    .bind(&starts)
    .bind(&ends)
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<String, Vec<(String, DateTime<Utc>)>> = HashMap::new();
    for r in rows {
        out.entry(r.try_get("place")?).or_default().push((r.try_get("location")?, r.try_get("started_at")?));
    }
    Ok(out)
}

/// The latest event whose location starts with the name of a place the map
/// has near the stay, as that place's name and the event's start: the place
/// a question offers first.
fn calendar_match(naming: &Naming, events: &[(String, DateTime<Utc>)]) -> Option<(String, DateTime<Utc>)> {
    events
        .iter()
        .filter_map(|(location, at)| naming.candidates.iter().find(|c| location.starts_with(&c.name.to_lowercase())).map(|c| (c.name.clone(), *at)))
        .max_by_key(|(_, at)| *at)
}

/// The merchants paid during `places`' stays, by place: card purchases with
/// a time of day. A purchase stamped exactly midnight UTC carries a date and
/// no time, so it cannot say which stay it was made in.
async fn purchases(pool: &PgPool, places: &[&Place]) -> Result<HashMap<String, Vec<String>>> {
    let (mut ids, mut starts, mut ends) = (vec![], vec![], vec![]);
    for p in places {
        for &(s, e) in &p.stays {
            ids.push(p.id.clone());
            starts.push(s);
            ends.push(e);
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        "SELECT DISTINCT s.place, t.merchant_name FROM unnest($1::text[], $2::timestamptz[], $3::timestamptz[]) AS s(place, a, b) \
         JOIN data_financial_transaction t ON t.occurred_at >= s.a AND t.occurred_at < s.b \
         WHERE nullif(trim(t.merchant_name), '') IS NOT NULL AND t.amount > 0 AND NOT t.is_archived \
         AND (t.occurred_at AT TIME ZONE 'UTC')::time <> '00:00'",
    )
    .bind(&ids)
    .bind(&starts)
    .bind(&ends)
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for r in rows {
        out.entry(r.try_get("place")?).or_default().push(r.try_get("merchant_name")?);
    }
    Ok(out)
}

/// A place's merchants out of `purchases`.
fn paid_at<'a>(paid: &'a HashMap<String, Vec<String>>, p: &Place) -> &'a [String] {
    paid.get(&p.id).map(Vec::as_slice).unwrap_or(&[])
}

/// The place the map has there that the person paid at, when exactly one
/// matches. A merchant names a place when their words are the same, or when
/// one's words begin the other's and the shorter has two words or more: the
/// merchant "Harbor Grill - Pier Market" is the map's "Harbor Grill". One
/// word must match whole, so a merchant does not name a place that is only
/// called "Cafe". A purchase made online during a stay matches nothing the
/// map has there.
fn paid_match(naming: &Naming, paid: &[String]) -> Option<String> {
    let words = |s: &str| crate::maps::naming::same_name(s).split_whitespace().map(str::to_string).collect::<Vec<_>>();
    let same = |a: &[String], b: &[String]| {
        let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
        !short.is_empty() && long.starts_with(short) && (short.len() >= 2 || short.len() == long.len())
    };
    let merchants: Vec<Vec<String>> = paid.iter().map(|m| words(m)).collect();
    let mut found: Vec<&str> = naming
        .candidates
        .iter()
        .filter(|c| merchants.iter().any(|m| same(m, &words(&c.name))))
        .map(|c| c.name.as_str())
        .collect();
    found.dedup();
    match found.as_slice() {
        [one] => Some(one.to_string()),
        _ => None,
    }
}

/// Which of the queue to return, by index: the questions already shown keep
/// their place first, then new ones in order while today's `NEW_A_DAY` lasts,
/// up to `SHOWN_AT_ONCE` in all. `queue` says, in order, whether each was
/// shown before.
fn visible(queue: &[bool], new_today: usize) -> Vec<usize> {
    let mut out: Vec<usize> = queue.iter().enumerate().filter(|(_, shown)| **shown).map(|(i, _)| i).take(SHOWN_AT_ONCE).collect();
    let mut budget = NEW_A_DAY.saturating_sub(new_today);
    for (i, shown) in queue.iter().enumerate() {
        if out.len() >= SHOWN_AT_ONCE || budget == 0 {
            break;
        }
        if !shown {
            out.push(i);
            budget -= 1;
        }
    }
    out.sort();
    out
}

/// Where the phone was during a place's recent stays (all its stays when none
/// is recent), thinned evenly to `POINTS_MAX`.
async fn stay_points(pool: &PgPool, p: &Place, now: DateTime<Utc>) -> Result<Vec<[f64; 2]>> {
    let recent: Vec<_> = window_stays(p, now).copied().collect();
    let stays = if recent.is_empty() { p.stays.clone() } else { recent };
    let (starts, ends): (Vec<_>, Vec<_>) = stays.into_iter().unzip();
    let rows = sqlx::query(
        "WITH s AS (SELECT * FROM unnest($1::timestamptz[], $2::timestamptz[]) AS s(a, b)), \
         pts AS (SELECT p.latitude, p.longitude, row_number() OVER (ORDER BY p.occurred_at) AS n, count(*) OVER () AS total \
         FROM data_location_point p JOIN s ON p.occurred_at >= s.a AND p.occurred_at < s.b \
         WHERE p.deleted_at_source IS NULL AND NOT p.is_archived) \
         SELECT latitude, longitude FROM pts WHERE (n - 1) % greatest(1, ceil(total::float8 / $3)::bigint) = 0 ORDER BY n",
    )
    .bind(&starts)
    .bind(&ends)
    .bind(POINTS_MAX as f64)
    .fetch_all(pool)
    .await?;
    rows.iter().map(|r| Ok([r.try_get("latitude")?, r.try_get("longitude")?])).collect()
}

/// The start of today in the server's home zone.
async fn start_of_today(pool: &PgPool, now: DateTime<Utc>) -> Result<DateTime<Utc>> {
    let zone = crate::timezone::day_timezone(pool, now.date_naive()).await?;
    // absent-ok: a zone that does not parse is read as UTC, as `DayClock` reads it.
    let tz: Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let today = now.with_timezone(&tz).date_naive();
    Ok(today
        .and_hms_opt(0, 0, 0)
        .and_then(|t| tz.from_local_datetime(&t).earliest())
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or(now))
}

/// One day at a place, in the place's own time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceDay {
    pub date: NaiveDate,
    /// Time there that day, to a tenth of an hour.
    pub hours: f64,
    /// The night before this morning was spent there: a stay ran through
    /// that morning's small hours.
    pub slept: bool,
}

/// The last `RECENT_WEEKS` weeks at a place, a day each, ending on `now`'s
/// local day. A stay that crosses midnight counts toward both days.
fn recent_days(p: &Place, now: DateTime<Utc>) -> Vec<PlaceDay> {
    let today = local(now, p.tz).date();
    let start_of = |d: NaiveDate, h: u32| {
        d.and_hms_opt(h, 0, 0).and_then(|t| p.tz.from_local_datetime(&t).earliest()).map(|t| t.with_timezone(&Utc))
    };
    let overlap = |a: DateTime<Utc>, b: DateTime<Utc>| -> i64 {
        p.stays.iter().map(|&(s, e)| (e.min(b) - s.max(a)).num_milliseconds().max(0)).sum()
    };
    (0..RECENT_WEEKS * 7)
        .rev()
        .filter_map(|back| {
            let date = today - chrono::Duration::days(back);
            let (from, to) = (start_of(date, 0)?, start_of(date.succ_opt()?, 0)?);
            let (night_from, night_to) = (start_of(date, SMALL_HOURS.0)?, start_of(date, SMALL_HOURS.1)?);
            Some(PlaceDay {
                date,
                hours: (overlap(from, to) as f64 / 360_000.0).round() / 10.0,
                slept: overlap(night_from, night_to) > 0,
            })
        })
        .collect()
}

/// Hours and nights a week at a place, over the weeks from its first stay to
/// its last, a week at the least.
fn per_week(p: &Place) -> (f64, f64) {
    let (Some(first), Some(last)) = (p.stays.iter().map(|s| s.0).min(), p.stays.iter().map(|s| s.1).max()) else {
        return (0.0, 0.0);
    };
    // Whole days, first to last, both counted: three weeks of daily visits
    // are three weeks, not the 20 days and 3 hours between first and last.
    let days = (local(last, p.tz).date() - local(first, p.tz).date()).num_days() + 1;
    let weeks = (days as f64 / 7.0).max(1.0);
    let nights: std::collections::HashSet<NaiveDate> = p
        .stays
        .iter()
        .filter(|(s, e)| covers_small_hours(*s, *e, p.tz))
        .map(|(_, e)| local(*e, p.tz).date())
        .collect();
    let round = |v: f64| (v * 10.0).round() / 10.0;
    (round(p.total_ms as f64 / 3_600_000.0 / weeks), round(nights.len() as f64 / weeks))
}

/// The stay a question shows. After a night or a favorite photo, the longest
/// stay begun that day; otherwise the latest stay in the window that is more
/// than a short stop, else the longest of all.
fn visit_stay(p: &Place, reason: Option<&Reason>, now: DateTime<Utc>) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let span = |s: &&(DateTime<Utc>, DateTime<Utc>)| s.1 - s.0;
    reason
        .filter(|r| r.test != "returns")
        .and_then(|r| p.stays.iter().filter(|(s, _)| local(*s, p.tz).date() == r.day).max_by_key(span))
        .or_else(|| window_stays(p, now).filter(|(s, e)| (*e - *s).num_milliseconds() >= SHORT_STOP_MS).max_by_key(|(s, _)| *s))
        .or_else(|| p.stays.iter().max_by_key(span))
        .copied()
}

/// What else happened during a stay, from your own records: purchases with a
/// time of day (as `purchases` reads them), a calendar event, a recorded
/// conversation, the longest message you sent, and the photos you took. When
/// there are more than `MAX_CLUES`, they are kept in that order.
async fn visit(pool: &PgPool, p: &Place, (from, to): (DateTime<Utc>, DateTime<Utc>)) -> Result<Visit> {
    let mut found: Vec<Clue> = Vec::new();
    let paid = sqlx::query(
        "SELECT occurred_at, merchant_name, amount, currency FROM data_financial_transaction \
         WHERE occurred_at >= $1 AND occurred_at < $2 AND nullif(trim(merchant_name), '') IS NOT NULL \
         AND amount > 0 AND NOT is_archived AND (occurred_at AT TIME ZONE 'UTC')::time <> '00:00' \
         ORDER BY occurred_at LIMIT 2",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    for r in paid {
        found.push(Clue {
            at: r.try_get("occurred_at")?,
            kind: "paid",
            name: r.try_get("merchant_name")?,
            cents: Some(r.try_get("amount")?),
            currency: Some(r.try_get("currency")?),
            ..Clue::default()
        });
    }
    let event = sqlx::query(
        "SELECT greatest(started_at, $1) AS at, title FROM data_calendar_event \
         WHERE started_at < $2 AND ended_at > $1 AND NOT is_all_day AND deleted_at_source IS NULL AND NOT is_archived \
         AND lower(coalesce(status, '')) <> 'cancelled' AND lower(coalesce(response_status, '')) <> 'declined' \
         AND nullif(trim(title), '') IS NOT NULL ORDER BY started_at LIMIT 1",
    )
    .bind(from)
    .bind(to)
    .fetch_optional(pool)
    .await?;
    if let Some(r) = event {
        found.push(Clue { at: r.try_get("at")?, kind: "event", name: r.try_get("title")?, ..Clue::default() });
    }
    let talked = sqlx::query(
        "SELECT greatest(started_at, $1) AS at, title FROM data_audio_session \
         WHERE started_at < $2 AND ended_at > $1 AND nullif(trim(title), '') IS NOT NULL \
         ORDER BY least(ended_at, $2) - greatest(started_at, $1) DESC LIMIT 1",
    )
    .bind(from)
    .bind(to)
    .fetch_optional(pool)
    .await?;
    if let Some(r) = talked {
        found.push(Clue { at: r.try_get("at")?, kind: "talked", name: r.try_get("title")?, ..Clue::default() });
    }
    // Who a message went to is the last other person who wrote in that
    // conversation under a name. A group has no one name.
    let sent = sqlx::query(
        "SELECT m.occurred_at, m.body, m.is_group_message, \
                (SELECT o.from_name FROM data_communication_message o \
                 WHERE o.conversation_id = m.conversation_id AND coalesce(o.metadata->>'is_from_me', '') <> 'true' \
                 AND o.from_name ~ '[[:alpha:]]' ORDER BY o.occurred_at DESC LIMIT 1) AS other \
         FROM data_communication_message m \
         WHERE m.occurred_at >= $1 AND m.occurred_at < $2 AND m.metadata->>'is_from_me' = 'true' \
         AND m.deleted_at_source IS NULL AND NOT m.is_archived \
         AND coalesce(m.metadata->>'reaction_type', '0') IN ('0', '') AND length(trim(coalesce(m.body, ''))) >= 12 \
         ORDER BY length(m.body) DESC, m.occurred_at LIMIT 1",
    )
    .bind(from)
    .bind(to)
    .fetch_optional(pool)
    .await?;
    if let Some(r) = sent {
        let body: String = r.try_get("body")?;
        let group: bool = r.try_get("is_group_message")?;
        let other: Option<String> = r.try_get("other")?;
        found.push(Clue {
            at: r.try_get("occurred_at")?,
            kind: "sent",
            name: other.filter(|_| !group),
            words: Some(crate::api::setup_wall::clip(&body, WORDS_MAX)),
            ..Clue::default()
        });
    }
    let photos = sqlx::query(
        "SELECT min(occurred_at) AS at, count(*) AS n, count(*) FILTER (WHERE is_favorite) AS fav FROM data_content_photo \
         WHERE occurred_at >= $1 AND occurred_at < $2 AND kind <> 'screenshot' AND deleted_at_source IS NULL AND NOT is_archived \
         HAVING count(*) > 0",
    )
    .bind(from)
    .bind(to)
    .fetch_optional(pool)
    .await?;
    if let Some(r) = photos {
        found.push(Clue { at: r.try_get("at")?, kind: "photos", count: Some(r.try_get("n")?), favorites: Some(r.try_get("fav")?), ..Clue::default() });
    }
    found.truncate(MAX_CLUES);
    found.sort_by_key(|c| c.at);
    Ok(Visit { started_at: from, ended_at: to, tz: p.tz.name().to_string(), clues: found })
}

/// The place questions to show now. `more` is "Name
/// more places": the next place past the limit, one at a time, stamped as
/// nothing.
pub async fn review(pool: &PgPool, more: bool) -> Result<Review> {
    let mut all = places(pool).await?;
    all.sort_by(|a, b| b.total_ms.cmp(&a.total_ms).then(a.id.cmp(&b.id)));
    let home = set_home(pool).await?;
    let now = Utc::now();
    let (ask_home, ask_work) = to_ask(&all, home.as_deref(), now);
    let role = |p: &Place| match (&ask_home, &ask_work) {
        (Some((h, c)), _) if *h == p.id => ("home", *c),
        (_, Some((w, c))) if *w == p.id => ("work", *c),
        _ => ("place", false),
    };

    // Named by the person, or Home or Work: nothing to ask, unless the name
    // carries a note and you have not seen it as a question.
    let mut open: Vec<&Place> = Vec::new();
    let mut reasons: HashMap<String, Reason> = HashMap::new();
    for p in &all {
        let (ask, _) = role(p);
        let set = p.is_named || home.as_deref() == Some(p.id.as_str()) || p.is_work;
        let noted = p.is_named && !p.name_checked && crate::entity_resolution::place_merge::noted_name(&p.name);
        if set && ask == "place" && !noted {
            continue;
        }
        let waiting = p.ask_after.is_some_and(|t| t > now);
        let retired = ask == "place" && (p.later_count >= LATER_LIMIT || (!noted && (p.passing_through || too_brief(p))));
        if waiting || retired {
            continue;
        }
        open.push(p);
        if noted && ask == "place" {
            if let Some(&(s, _)) = p.stays.iter().max_by_key(|(s, e)| (*e - *s, *s)) {
                reasons.insert(p.id.clone(), Reason { test: "name", day: local(s, p.tz).date(), days: 0 });
            }
        }
    }

    // The three tests, for the places with no name. Home and Work are asked
    // whatever they pass.
    let unnamed: Vec<&Place> = open.iter().copied().filter(|p| !reasons.contains_key(&p.id)).collect();
    for p in &unnamed {
        if let Some(r) = reason_for(p, home.as_deref(), now) {
            reasons.insert(p.id.clone(), r);
        }
    }
    // Trips are read without the place asked about as Home or Work.
    let home_at = home.as_deref().or(ask_home.as_ref().map(|(h, _)| h.as_str())).and_then(|h| all.iter().find(|p| p.id == h)).map(|p| (p.latitude, p.longitude));
    let others: Vec<&Place> = unnamed.iter().copied().filter(|p| role(p).0 == "place").collect();
    one_a_trip(&others, &mut reasons, home_at, now);
    let unmarked: Vec<&Place> = open.iter().copied().filter(|p| !reasons.contains_key(&p.id)).collect();
    for (id, r) in favorites(pool, &unmarked, now).await? {
        reasons.insert(id, r);
    }
    let mut tiles = Tiles::default();
    let rank = |p: &Place| -> (u8, i64) {
        match (role(p).0, reasons.get(&p.id)) {
            ("home", _) => (0, 0),
            ("work", _) => (1, 0),
            (_, Some(r)) if r.test == "returns" => (2, -window_ms(p, now)),
            (_, Some(r)) if r.test == "night" => (3, -r.day.num_days_from_ce() as i64),
            (_, Some(r)) if r.test == "name" => (5, -r.day.num_days_from_ce() as i64),
            (_, Some(r)) => (4, -r.day.num_days_from_ce() as i64),
            _ => (6, -p.total_ms),
        }
    };
    let mut queue: Vec<&Place> = open.iter().copied().filter(|p| role(p).0 != "place" || reasons.contains_key(&p.id)).collect();
    queue.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.id.cmp(&b.id)));

    // A place the map names clearly, or one paid at, is not asked about;
    // that takes a lookup, so only places that would be asked are looked up.
    let paid = purchases(pool, &queue).await?;
    let mut asked: Vec<(&Place, Naming, PlaceTitle)> = Vec::new();
    for p in queue {
        let naming = tiles.name(p.latitude, p.longitude).await;
        let t = title(p, &naming, home.as_deref(), paid_at(&paid, p));
        if !matches!(t.source, "map" | "purchase") || role(p).0 != "place" {
            asked.push((p, naming, t));
        }
    }

    let chosen: Vec<(&Place, Naming, PlaceTitle)> = if more {
        // The first one the limit held back, else the biggest place that
        // passed no test and that the map does not name.
        let shown = visible(&asked.iter().map(|(p, _, _)| p.shown_at.is_some()).collect::<Vec<_>>(), 0);
        let held = asked.into_iter().enumerate().find(|(i, _)| !shown.contains(i)).map(|(_, a)| a);
        match held {
            Some(a) => vec![a],
            None => {
                let mut rest: Vec<&Place> = open.iter().copied().filter(|p| role(p).0 == "place" && !reasons.contains_key(&p.id)).collect();
                rest.sort_by(|a, b| b.total_ms.cmp(&a.total_ms).then(a.id.cmp(&b.id)));
                let paid = purchases(pool, &rest).await?;
                let mut found = None;
                for p in rest {
                    let naming = tiles.name(p.latitude, p.longitude).await;
                    let t = title(p, &naming, home.as_deref(), paid_at(&paid, p));
                    if !matches!(t.source, "map" | "purchase") {
                        found = Some((p, naming, t));
                        break;
                    }
                }
                found.into_iter().collect()
            }
        }
    } else {
        let day_start = start_of_today(pool, now).await?;
        let new_today: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_places WHERE (metadata->>'shown_at')::timestamptz >= $1")
            .bind(day_start)
            .fetch_one(pool)
            .await?;
        let picks = visible(&asked.iter().map(|(p, _, _)| p.shown_at.is_some()).collect::<Vec<_>>(), new_today as usize);
        let first: Vec<String> = picks.iter().filter(|i| asked[**i].0.shown_at.is_none()).map(|i| asked[*i].0.id.clone()).collect();
        if !first.is_empty() {
            sqlx::query(
                "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) || jsonb_build_object('shown_at', $2::text) \
                 WHERE id = ANY($1) AND NOT (COALESCE(metadata, '{}'::jsonb) ? 'shown_at')",
            )
            .bind(&first)
            .bind(now.to_rfc3339())
            .execute(pool)
            .await?;
        }
        asked.into_iter().enumerate().filter(|(i, _)| picks.contains(i)).map(|(_, a)| a).collect()
    };

    let mut questions = Vec::new();
    for (p, naming, t) in chosen {
        let all: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = p.stays.iter().map(|&(s, e)| (p.id.clone(), s, e)).collect();
        let suggested = located_events(pool, &all).await?.get(&p.id).and_then(|ev| calendar_match(&naming, ev)).map(|(name, _)| name);
        let (ask, changed) = role(p);
        let (recall, best_day) = recall_line(&p.stays, p.tz);
        let (hours_a_week, nights_a_week) = per_week(p);
        let visit = match visit_stay(p, reasons.get(&p.id), now) {
            Some(stay) => Some(visit(pool, p, stay).await?),
            None => None,
        };
        questions.push(Question {
            ask,
            changed,
            id: p.id.clone(),
            latitude: p.latitude,
            longitude: p.longitude,
            hours: p.hours(),
            stop_count: p.stays.len(),
            overnight: p.night_ms > OVERNIGHT_MS,
            suggested,
            naming,
            rejected_match: p.rejected_match.clone(),
            title: t.title,
            recall,
            best_day,
            hours_a_week,
            nights_a_week,
            days: recent_days(p, now),
            reason: reasons.get(&p.id).cloned(),
            points: stay_points(pool, p, now).await?,
            visit,
        });
    }
    Ok(Review { questions })
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn md(d: NaiveDate) -> String {
    format!("{} {}", MONTHS[d.month0() as usize], d.day())
}

fn dow(d: NaiveDate) -> &'static str {
    match d.weekday() {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

/// The stays at a place in words, and the day with the most time there
/// (`build.py:530-562`): "Thu, Jul 23 - in the afternoon", "the weekend of
/// Jul 25-26, mostly overnight", "5 days between Jul 21 and Aug 3, evenings".
fn recall_line(stays: &[(DateTime<Utc>, DateTime<Utc>)], tz: Tz) -> (String, Option<NaiveDate>) {
    let mut by_date: HashMap<NaiveDate, i64> = HashMap::new();
    let (mut night, mut total, mut weighted, mut weights) = (0, 0, 0.0, 0.0);
    for &(a, d) in stays {
        let dur = (d - a).num_milliseconds().max(0);
        total += dur;
        *by_date.entry(local(a, tz).date()).or_default() += dur;
        if covers_small_hours(a, d, tz) {
            night += dur;
        }
        let mid = local(a + (d - a) / 2, tz).hour();
        weighted += f64::from(mid) * dur as f64;
        weights += dur as f64;
    }
    let mut dates: Vec<NaiveDate> = by_date.keys().copied().collect();
    dates.sort();
    let (Some(&first), Some(&last)) = (dates.first(), dates.last()) else {
        return (String::new(), None);
    };
    let best_day = by_date.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|(d, _)| *d);
    let one = dates.len() == 1;
    let night_share = if total > 0 { night as f64 / total as f64 } else { 0.0 };
    let mean_hour = if weights > 0.0 { weighted / weights } else { 12.0 };
    let when = if night_share >= 0.5 {
        if one { "overnight".to_string() } else { "mostly overnight".to_string() }
    } else {
        let part = match mean_hour {
            h if h < 11.0 => "morning",
            h if h < 14.0 => "midday",
            h if h < 17.0 => "afternoon",
            h if h < 21.0 => "evening",
            _ => "night",
        };
        match (one, part) {
            (true, "midday") => "at midday".into(),
            (_, "night") => "at night".into(),
            (true, p) => format!("in the {p}"),
            (false, "midday") => "around midday".into(),
            (false, p) => format!("{p}s"),
        }
    };
    if one {
        return (format!("{}, {} - {}", dow(first), md(first), when), best_day);
    }
    let n = dates.len();
    let contiguous = (last - first).num_days() == n as i64 - 1;
    let weekend = dates.iter().any(|d| matches!(d.weekday(), Weekday::Sat | Weekday::Sun));
    let range = if first.month() == last.month() {
        format!("{}-{}", md(first), last.day())
    } else {
        format!("{} - {}", md(first), md(last))
    };
    let base = if contiguous && n <= 4 && weekend {
        format!("the weekend of {range}")
    } else if contiguous {
        range
    } else {
        format!("{n} days between {} and {}", md(first), md(last))
    };
    (format!("{base}, {when}"), best_day)
}

/// One answer to a place question.
#[derive(Debug, Clone, Deserialize)]
pub struct Answer {
    /// `name`: what the place was (and its category); `passing`: just passing
    /// through; `not_this`: the map's match is wrong; `home` / `not_home` and
    /// `work` / `not_work`: whether it's home, or where the person works;
    /// `home_here` / `work_here`: not this place, but the one at `lat`,
    /// `lon`, tapped on the map; `later`: "Not now", which sets the question
    /// aside for `LATER_DAYS`; `reopen`: Undo of the answer in `undoes`.
    pub kind: String,
    pub name: Option<String>,
    pub category: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    /// For `reopen`, the answer being undone (`name`, `passing`, `not_this`,
    /// `home`, `not_home`, `work`, `not_work` or `later`). Only that answer's change
    /// is reversed, so undoing Home on a place the person named keeps its
    /// name. Without it, every answer flag and Home are cleared and the name
    /// is kept.
    pub undoes: Option<String>,
    /// For `name`: whose home the place is, a person's page. The place is
    /// linked to them (`metadata.home_of`).
    #[serde(default)]
    pub person_id: Option<String>,
}

/// The place an answer set Home or Work on, when it wasn't the one asked
/// about.
#[derive(Debug, Clone, Serialize)]
pub struct Answered {
    pub place_id: Option<String>,
}

/// The place at a tap on the map: the nearest place within 150 m, else a new
/// one there, named as the resolver names a place nobody has named.
async fn place_at(pool: &PgPool, lat: f64, lon: f64) -> Result<String> {
    let near: Vec<(String, f64, f64)> = sqlx::query_as("SELECT id, latitude, longitude FROM wiki_places").fetch_all(pool).await?;
    let nearest = near
        .into_iter()
        .map(|(id, la, lo)| (crate::geo::haversine_distance(lat, lon, la, lo), id))
        .filter(|(d, _)| *d <= TAP_M)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, id)) = nearest {
        return Ok(id);
    }
    let id = crate::ids::generate_id(crate::ids::WIKI_PLACE_PREFIX, &["tapped", &format!("{lat:.5},{lon:.5}")]);
    sqlx::query("INSERT INTO wiki_places (id, name, latitude, longitude, radius_m) VALUES ($1, $2, $3, $4, 100.0) ON CONFLICT (id) DO NOTHING")
        .bind(&id)
        .bind(stub(lat, lon))
        .bind(lat)
        .bind(lon)
        .execute(pool)
        .await?;
    Ok(id)
}

/// The resolver's name for a place nobody has named
/// (`entity_resolution/places.rs`, `reverse_geocode_stub`).
fn stub(lat: f64, lon: f64) -> String {
    format!("Location {:.4}, {:.4}", lat, lon)
}

/// Writes an answer to the place's `wiki_places` row.
pub async fn answer(pool: &PgPool, id: &str, a: &Answer) -> Result<Answered> {
    let name = a.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    if !matches!(
        a.kind.as_str(),
        "name" | "keep_name" | "passing" | "not_this" | "home" | "not_home" | "work" | "not_work" | "home_here" | "work_here" | "later" | "reopen"
    ) {
        return Err(Error::InvalidInput(format!("unknown answer `{}`", a.kind)));
    }
    if matches!(a.kind.as_str(), "name" | "not_this") && name.is_none() {
        return Err(Error::InvalidInput(format!("a `{}` answer needs a name", a.kind)));
    }
    if let ("home_here" | "work_here", Some(lat), Some(lon)) = (a.kind.as_str(), a.lat, a.lon) {
        // Not this place: it's the one tapped on the map.
        let role = &a.kind[..4];
        let no = Answer { kind: format!("not_{role}"), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None };
        Box::pin(answer(pool, id, &no)).await?;
        let there = place_at(pool, lat, lon).await?;
        let yes = Answer { kind: role.to_string(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None };
        Box::pin(answer(pool, &there, &yes)).await?;
        return Ok(Answered { place_id: Some(there) });
    }
    if matches!(a.kind.as_str(), "home_here" | "work_here") {
        return Err(Error::InvalidInput(format!("a `{}` answer needs where on the map", a.kind)));
    }
    let q = match a.kind.as_str() {
        "name" => sqlx::query(
            "UPDATE wiki_places SET name = $2, category = COALESCE($3, category), is_named = true, \
             metadata = (COALESCE(metadata, '{}'::jsonb) - 'passing_through' - 'rejected_match' - 'named_with' - 'name_before' - 'home_of') \
                 || '{\"source\": \"user\", \"name_checked\": true}'::jsonb \
                 || CASE WHEN $4::text IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('home_of', $4::text) END, \
             updated_at = NOW() WHERE id = $1",
        )
        .bind(id)
        .bind(name)
        .bind(a.category.as_deref().filter(|c| !c.trim().is_empty()))
        .bind(a.person_id.as_deref().filter(|p| !p.trim().is_empty())),
        "keep_name" => sqlx::query(
            "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) || '{\"name_checked\": true}'::jsonb, \
             updated_at = NOW() WHERE id = $1",
        )
        .bind(id),
        "passing" => sqlx::query(
            "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) || '{\"passing_through\": true}'::jsonb, \
             updated_at = NOW() WHERE id = $1",
        )
        .bind(id),
        "home" => {
            // Home is the profile's, the one place every reader of Home shares.
            let mut tx = pool.begin().await?;
            let cleared = sqlx::query(
                "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) - 'not_home', updated_at = NOW() WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            if cleared.rows_affected() == 0 {
                return Err(Error::NotFound(format!("No place {id}")));
            }
            if sqlx::query("UPDATE app_user_profile SET home_place_id = $1").bind(id).execute(&mut *tx).await?.rows_affected() == 0 {
                return Err(Error::NotFound("No profile to set Home on".into()));
            }
            tx.commit().await?;
            return Ok(Answered { place_id: None });
        }
        "work" => {
            // One place is where the person works: the new one replaces it.
            let mut tx = pool.begin().await?;
            sqlx::query("UPDATE wiki_places SET metadata = metadata - 'is_work', updated_at = NOW() WHERE metadata ? 'is_work' AND id <> $1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            let set = sqlx::query(
                "UPDATE wiki_places SET metadata = (COALESCE(metadata, '{}'::jsonb) - 'not_work') || '{\"is_work\": true}'::jsonb, \
                 updated_at = NOW() WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            if set.rows_affected() == 0 {
                return Err(Error::NotFound(format!("No place {id}")));
            }
            tx.commit().await?;
            return Ok(Answered { place_id: None });
        }
        "not_home" | "not_work" => sqlx::query(
            "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) || jsonb_build_object($2::text, true), \
             updated_at = NOW() WHERE id = $1",
        )
        .bind(id)
        .bind(a.kind.as_str()),
        "not_this" => sqlx::query(
            "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) || jsonb_build_object('rejected_match', $2::text), \
             updated_at = NOW() WHERE id = $1",
        )
        .bind(id)
        .bind(name),
        "later" => sqlx::query(
            "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) \
                 || jsonb_build_object('ask_after', (NOW() + make_interval(days => $2::int))::text, \
                    'later_count', COALESCE((metadata->>'later_count')::int, 0) + 1), \
             updated_at = NOW() WHERE id = $1",
        )
        .bind(id)
        .bind(LATER_DAYS as i32),
        _ => match a.undoes.as_deref() {
            // A name is only undoable on a place that had none
            // (`reviewState.svelte.ts` offers no Undo once a place is named),
            // so it goes back to the resolver's stub.
            Some("name") => {
                let (lat, lon): (f64, f64) = sqlx::query_as("SELECT latitude, longitude FROM wiki_places WHERE id = $1")
                    .bind(id)
                    .fetch_optional(pool)
                    .await?
                    .ok_or_else(|| Error::NotFound(format!("No place {id}")))?;
                sqlx::query(
                    "UPDATE wiki_places SET name = $2, is_named = false, \
                     metadata = COALESCE(metadata, '{}'::jsonb) - 'source' - 'home_of', updated_at = NOW() WHERE id = $1",
                )
                .bind(id)
                .bind(stub(lat, lon))
            }
            Some("home") => {
                sqlx::query("UPDATE app_user_profile SET home_place_id = NULL WHERE home_place_id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
                sqlx::query("UPDATE wiki_places SET updated_at = NOW() WHERE id = $1").bind(id)
            }
            // Undoing "Not now" takes back its count too.
            Some("later") => sqlx::query(
                "UPDATE wiki_places SET metadata = (COALESCE(metadata, '{}'::jsonb) - 'ask_after') \
                     || jsonb_build_object('later_count', greatest(COALESCE((metadata->>'later_count')::int, 0) - 1, 0)), \
                 updated_at = NOW() WHERE id = $1",
            )
            .bind(id),
            Some(kind @ ("passing" | "not_this" | "work" | "not_work" | "not_home" | "keep_name")) => sqlx::query(
                "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) - $2::text, updated_at = NOW() WHERE id = $1",
            )
            .bind(id)
            .bind(match kind {
                "passing" => "passing_through",
                "not_this" => "rejected_match",
                "work" => "is_work",
                "keep_name" => "name_checked",
                other => other,
            }),
            Some(other) => return Err(Error::InvalidInput(format!("can't undo `{other}`"))),
            None => {
                sqlx::query("UPDATE app_user_profile SET home_place_id = NULL WHERE home_place_id = $1")
                    .bind(id)
                    .execute(pool)
                    .await?;
                sqlx::query(
                    "UPDATE wiki_places SET metadata = COALESCE(metadata, '{}'::jsonb) - 'passing_through' - 'rejected_match' \
                         - 'is_work' - 'not_home' - 'not_work' - 'ask_after' - 'later_count', \
                     updated_at = NOW() WHERE id = $1",
                )
                .bind(id)
            }
        },
    };
    if q.execute(pool).await?.rows_affected() == 0 {
        return Err(Error::NotFound(format!("No place {id}")));
    }
    if let ("name", Some(name)) = (a.kind.as_str(), name) {
        join_neighbors(pool, id, name).await?;
        // The name may be one you gave a place close by, or mean Home or
        // Work: then this place joins that one, and the answer says which.
        let merged = crate::entity_resolution::place_merge::merge_same_places(pool).await?;
        let mut now_at = id.to_string();
        while let Some((keep, _)) = merged.iter().find(|(_, absorbed)| *absorbed == now_at) {
            now_at = keep.clone();
        }
        if now_at != id {
            return Ok(Answered { place_id: Some(now_at) });
        }
    }
    Ok(Answered { place_id: None })
}

/// Which of `near` (unnamed places, how far each is from the place named
/// `name`, and what the map has around it) are that same place: those within
/// `NEIGHBOR_M` whose map has a place of that name within `SAME_SPOT_M` of
/// the one beside the named place. A name the map does not have there names
/// nothing else.
fn same_place<'a>(name: &str, here: &Naming, near: &'a [(String, f64, Naming)]) -> Vec<&'a str> {
    let want = crate::maps::naming::same_name(name);
    let Some(spot) = here.candidates.iter().chain(&here.nearby).find(|c| crate::maps::naming::same_name(&c.name) == want) else {
        return Vec::new();
    };
    near.iter()
        .filter(|(_, m, n)| {
            *m <= NEIGHBOR_M
                && n.candidates.iter().any(|c| {
                    crate::maps::naming::same_name(&c.name) == want
                        && crate::geo::haversine_distance(c.lat, c.lon, spot.lat, spot.lon) <= SAME_SPOT_M
                })
        })
        .map(|(id, _, _)| id.as_str())
        .collect()
}

/// Gives `name` to the unnamed places beside `id` that are the same place
/// (`same_place`), leaving Home and Work alone. Each keeps its old name and
/// the place it was named with, so Undo can put it back. Returns how many.
async fn join_neighbors(pool: &PgPool, id: &str, name: &str) -> Result<usize> {
    let Some((lat, lon)): Option<(f64, f64)> =
        sqlx::query_as("SELECT latitude, longitude FROM wiki_places WHERE id = $1 AND latitude IS NOT NULL AND longitude IS NOT NULL")
            .bind(id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(0);
    };
    // A degree of latitude is about 111 km; longitude narrows by cos(lat).
    let deg = NEIGHBOR_M / 111_000.0;
    let rows: Vec<(String, f64, f64)> = sqlx::query_as(
        "SELECT id, latitude, longitude FROM wiki_places \
         WHERE id <> $1 AND NOT COALESCE(is_named, false) AND latitude IS NOT NULL AND longitude IS NOT NULL \
         AND abs(latitude - $2) < $4 AND abs(longitude - $3) < $4 / greatest(cos(radians($2)), 0.01) \
         AND NOT (COALESCE(metadata, '{}'::jsonb) ?| array['is_work', 'passing_through', 'rejected_match', 'not_home', 'not_work']) \
         AND id IS DISTINCT FROM (SELECT home_place_id FROM app_user_profile LIMIT 1)",
    )
    .bind(id)
    .bind(lat)
    .bind(lon)
    .bind(deg)
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut tiles = Tiles::default();
    let here = tiles.name(lat, lon).await;
    let mut near = Vec::new();
    for (other, la, lo) in rows {
        let m = crate::geo::haversine_distance(lat, lon, la, lo);
        if m <= NEIGHBOR_M {
            near.push((other, m, tiles.name(la, lo).await));
        }
    }
    let ids: Vec<&str> = same_place(name, &here, &near);
    if ids.is_empty() {
        return Ok(0);
    }
    for other in &ids {
        crate::entity_resolution::place_merge::merge(pool, id, other).await?;
    }
    Ok(ids.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn winnipeg() -> Tz {
        "America/Winnipeg".parse().unwrap()
    }
    fn at(m: u32, d: u32, h: u32) -> DateTime<Utc> {
        winnipeg().with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn one_afternoon_reads_as_its_day_and_part() {
        let (line, best) = recall_line(&[(at(7, 23, 14), at(7, 23, 16))], winnipeg());
        assert_eq!(line, "Thu, Jul 23 - in the afternoon");
        assert_eq!(best, NaiveDate::from_ymd_opt(2026, 7, 23));
    }

    #[test]
    fn a_weekend_of_nights_reads_as_the_weekend_mostly_overnight() {
        let stays = [(at(7, 24, 22), at(7, 25, 9)), (at(7, 25, 22), at(7, 26, 9))];
        let (line, best) = recall_line(&stays, winnipeg());
        assert_eq!(line, "the weekend of Jul 24-25, mostly overnight");
        assert_eq!(best, NaiveDate::from_ymd_opt(2026, 7, 24), "a tie goes to the earlier day");
    }

    #[test]
    fn scattered_days_read_as_a_count() {
        let stays = [(at(7, 21, 18), at(7, 21, 20)), (at(7, 28, 18), at(7, 28, 19)), (at(8, 3, 17), at(8, 3, 20))];
        let (line, best) = recall_line(&stays, winnipeg());
        assert_eq!(line, "3 days between Jul 21 and Aug 3, evenings");
        assert_eq!(best, NaiveDate::from_ymd_opt(2026, 8, 3));
        assert_eq!(recall_line(&[], winnipeg()), (String::new(), None));
    }

    #[test]
    fn a_night_is_any_stay_through_the_small_hours() {
        assert!(covers_small_hours(at(7, 24, 22), at(7, 25, 7), winnipeg()), "evening to morning");
        assert!(covers_small_hours(at(7, 25, 3), at(7, 25, 9), winnipeg()), "arrived at 3 AM");
        assert!(!covers_small_hours(at(7, 25, 6), at(7, 25, 23), winnipeg()), "a whole day, no night");
    }

    fn place(id: &str, stays: usize, total_h: i64, night_h: i64) -> Place {
        Place {
            id: id.into(),
            name: format!("Location {id}"),
            is_named: false,
            passing_through: false,
            rejected_match: None,
            is_work: false,
            not_home: false,
            not_work: false,
            ask_after: None,
            later_count: 0,
            shown_at: None,
            name_checked: false,
            latitude: 0.0,
            longitude: 0.0,
            tz: chrono_tz::UTC,
            stays: vec![(at(7, 1, 9), at(7, 1, 10)); stays],
            total_ms: total_h * 3_600_000,
            night_ms: night_h * 3_600_000,
        }
    }

    /// A place with a night there each of the last `nights` days before
    /// `now`, and a working day each of the last `days` days.
    fn lived(id: &str, nights: i64, days: i64, now: DateTime<Utc>) -> Place {
        let mut p = place(id, 0, 0, 0);
        p.stays.clear();
        for d in 1..=nights {
            let evening = now - chrono::Duration::days(d) - chrono::Duration::hours(10);
            p.stays.push((evening, evening + chrono::Duration::hours(10)));
        }
        for d in 1..=days {
            let morning = now - chrono::Duration::days(d) - chrono::Duration::hours(4);
            p.stays.push((morning, morning + chrono::Duration::hours(3)));
        }
        p.tz = chrono_tz::UTC;
        for &(a, b) in &p.stays {
            let dur = (b - a).num_milliseconds();
            p.total_ms += dur;
            if covers_small_hours(a, b, p.tz) {
                p.night_ms += dur;
            }
        }
        p
    }

    #[test]
    fn home_and_work_are_asked_once_never_assumed() {
        let now = chrono_tz::UTC.with_ymd_and_hms(2026, 10, 7, 12, 0, 0).unwrap().with_timezone(&Utc);
        // "now" is noon: a night runs 2 AM to noon, a working day 8 to 11 AM.
        let ps = [lived("bed", 60, 0, now), lived("desk", 0, 40, now), lived("cafe", 0, 1, now)];
        assert_eq!(to_ask(&ps, None, now), (Some(("bed".into(), false)), Some(("desk".into(), false))), "one visit is no Work");
        assert_eq!(to_ask(&ps, Some("bed"), now).0, None, "Home set: not asked again");
        let mut no = ps.clone();
        no[0].not_home = true;
        assert_eq!(to_ask(&no, None, now).0, None, "a no is final: the next place isn't asked");
        no[1].is_work = true;
        assert_eq!(to_ask(&no, None, now).1, None, "Work set: not asked");
    }

    #[test]
    fn a_place_that_takes_over_is_asked_about_again() {
        let now = chrono_tz::UTC.with_ymd_and_hms(2026, 10, 7, 12, 0, 0).unwrap().with_timezone(&Utc);
        // The old home has more nights in all, but the new one has had them
        // for the last four weeks.
        let mut old = lived("old", 0, 0, now);
        let start = now - chrono::Duration::days(300);
        for d in 0..200 {
            let e = start + chrono::Duration::days(d);
            old.stays.push((e, e + chrono::Duration::hours(10)));
            old.total_ms += 36_000_000;
            old.night_ms += 36_000_000;
        }
        let new = lived("new", 28, 0, now);
        assert_eq!(to_ask(&[old.clone(), new.clone()], Some("old"), now).0, Some(("new".into(), true)), "Is this your home now?");
        let mut said_no = new;
        said_no.not_home = true;
        assert_eq!(to_ask(&[old, said_no], Some("old"), now).0, None);
    }

    #[test]
    fn a_title_is_the_persons_then_home_or_work_then_the_map_then_the_city() {
        let naming = |tier: &'static str, name: Option<&str>, city: Option<&str>| Naming {
            tier,
            name: name.map(str::to_string),
            city: city.map(str::to_string),
            ..Naming::default()
        };
        let mut p = place("p", 2, 3, 0);
        let clear = naming("confident", Some("Corner Cafe"), Some("Riverton"));
        assert_eq!(title(&p, &clear, None, &[]).title, "Corner Cafe");
        assert_eq!(title(&p, &naming("ambiguous", None, Some("Riverton")), None, &[]).source, "city");
        assert_eq!(title(&p, &naming("none", None, None), None, &[]).title, "Unnamed place");
        assert_eq!(title(&p, &clear, Some("p"), &[]).title, "Home", "the person's Home beats the map");
        p.is_work = true;
        assert_eq!(title(&p, &clear, None, &[]).title, "Work");
        p.is_work = false;
        // A night there, with a hotel 146 m off: the restaurant is no answer.
        let mut slept = p.clone();
        slept.night_ms = 10 * 3_600_000;
        let hotel = Candidate { meters: 146.0, kind: "hotel".into(), category: "lodging", name: "Riverton Inn".into(), lat: 0.0, lon: 0.0 };
        let near_hotel = Naming { lodging: Some(hotel), ..clear.clone() };
        assert_eq!(title(&slept, &near_hotel, None, &[]).title, "Riverton", "asked about the hotel instead");
        assert_eq!(title(&p, &near_hotel, None, &[]).title, "Corner Cafe", "an afternoon there: the café");
        p.rejected_match = Some("Corner Cafe".into());
        assert_eq!(title(&p, &clear, None, &[]).title, "Riverton", "a rejected match steps aside");
        p.is_named = true;
        p.name = "The Farm".into();
        assert_eq!(title(&p, &clear, Some("p"), &[]).title, "The Farm", "the person's name beats all");
    }

    #[test]
    fn a_purchase_names_a_place_the_map_has_there() {
        let near = |name: &str| Candidate { meters: 20.0, kind: "cafe".into(), category: "dining", name: name.into(), lat: 0.0, lon: 0.0 };
        let naming = Naming {
            tier: "ambiguous",
            city: Some("Riverton".into()),
            candidates: vec![near("Harbor Grill"), near("Cafe"), near("Nick's Corner Bakery")],
            ..Naming::default()
        };
        let paid = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(paid_match(&naming, &paid(&["Harbor Grill - Pier Market"])).as_deref(), Some("Harbor Grill"));
        assert_eq!(paid_match(&naming, &paid(&["NICKS CORNER BAKERY"])).as_deref(), Some("Nick's Corner Bakery"));
        assert_eq!(paid_match(&naming, &paid(&["Cafe on Main"])), None, "one word must match whole");
        assert_eq!(paid_match(&naming, &paid(&["Streaming Co", "Online Shop"])), None, "bought online: nothing the map has there");
        assert_eq!(paid_match(&naming, &paid(&["Harbor Grill", "Nick's Corner Bakery"])), None, "two places paid at: no guess");

        let mut p = place("p", 1, 2, 0);
        let lunch = paid(&["Harbor Grill"]);
        assert_eq!(title(&p, &naming, None, &lunch), PlaceTitle { title: "Harbor Grill".into(), source: "purchase" });
        let clear = Naming { tier: "confident", name: Some("Cafe".into()), ..naming.clone() };
        assert_eq!(title(&p, &clear, None, &lunch).title, "Harbor Grill", "what you paid for beats the map's guess");
        p.rejected_match = Some("Harbor Grill".into());
        assert_eq!(title(&p, &naming, None, &lunch).source, "city", "a purchase the person said was wrong steps aside");
    }

    #[test]
    fn a_week_there_reads_in_hours_and_nights() {
        let now = chrono_tz::UTC.with_ymd_and_hms(2026, 10, 7, 12, 0, 0).unwrap().with_timezone(&Utc);
        // Three weeks of a 3-hour morning every day, and ten nights.
        let work = lived("desk", 0, 21, now);
        assert_eq!(per_week(&work), (21.0, 0.0), "21 hours a week, no nights");
        let home = lived("bed", 10, 0, now);
        assert_eq!(per_week(&home).1, 7.0, "10 nights over 10 days: every night");
        assert_eq!(per_week(&lived("one", 1, 0, now)), (10.0, 1.0), "less than a week counts as one");
    }

    /// A place out at sea (no map, so no match), with one four-hour stay
    /// yesterday afternoon (UTC) and a favorite photo taken during it, so it
    /// is asked about.
    async fn sea_place(pool: &PgPool) -> String {
        for q in [
            "INSERT INTO wiki_places (id, name, latitude, longitude, radius_m) VALUES ('place_sea', 'Location 0.5000, -30.5000', 0.5, -30.5, 100)",
            "INSERT INTO data_location_visit (id, latitude, longitude, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('visit_sea', 0.5, -30.5, date_trunc('day', NOW()) - interval '12 hours', date_trunc('day', NOW()) - interval '8 hours', \
             's', 'data_location_visit', 'test')",
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id) \
             VALUES ('ref_sea', 'place', 'place_sea', 'data_location_visit', 'visit_sea')",
        ] {
            sqlx::query(q).execute(pool).await.unwrap();
        }
        photo_at(pool, "visit_sea", true).await;
        "place_sea".into()
    }

    /// A photo taken ten minutes into a visit, where it was.
    async fn photo_at(pool: &PgPool, visit: &str, favorite: bool) {
        sqlx::query(
            "INSERT INTO data_content_photo (id, occurred_at, kind, is_favorite, latitude, longitude, source_stream_id, source_table, source_provider) \
             SELECT 'photo_' || v.id, v.started_at + interval '10 minutes', 'photo', $2, v.latitude, v.longitude, 'photo_' || v.id, 'photos', 'test' \
             FROM data_location_visit v WHERE v.id = $1",
        )
        .bind(visit)
        .bind(favorite)
        .execute(pool)
        .await
        .unwrap();
    }
    async fn row(pool: &PgPool, id: &str) -> (String, bool, Option<String>, Option<String>, Option<String>) {
        sqlx::query_as(
            "SELECT name, is_named, category, metadata->>'source', metadata->>'passing_through' FROM wiki_places WHERE id = $1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
    }
    fn undo(kind: &str) -> Answer {
        Answer { kind: "reopen".into(), name: None, category: None, lat: None, lon: None, undoes: Some(kind.into()), person_id: None }
    }
    fn named(name: &str) -> Answer {
        Answer { kind: "name".into(), name: Some(name.into()), category: Some("dining".into()), lat: None, lon: None, undoes: None, person_id: None }
    }

    /// "Someone's home": the place is named for them and their page lists
    /// it, until a plain name takes the link back. Names invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn someones_home_is_listed_on_their_page(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_nick', 'Nick')").execute(&pool).await.unwrap();
        let id = sea_place(&pool).await;
        let homes = || async { crate::api::wiki::get_person(&pool, "person_nick".into()).await.unwrap().homes };
        let home = Answer { person_id: Some("person_nick".into()), category: None, ..named("Nick's place") };
        answer(&pool, &id, &home).await.unwrap();
        let listed = homes().await;
        assert_eq!(listed.iter().map(|h| (h.id.as_str(), h.name.as_str())).collect::<Vec<_>>(), [(id.as_str(), "Nick's place")]);
        answer(&pool, &id, &named("The Boathouse")).await.unwrap();
        assert!(homes().await.is_empty(), "a plain name takes the link back");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_name_is_written_to_the_place_and_never_asked_again(pool: PgPool) {
        let id = sea_place(&pool).await;
        let r = review(&pool, false).await.unwrap();
        let q = r.questions.iter().find(|q| q.id == id).expect("asked");
        assert_eq!((q.hours, q.stop_count, q.overnight), (4.0, 1, false));
        assert!(q.best_day.is_some());
        assert_eq!(q.reason.as_ref().map(|r| r.test), Some("favorite"), "a favorite photo from there");
        answer(&pool, &id, &named("  The Boathouse ")).await.unwrap();
        let (name, is_named, category, source, _) = row(&pool, &id).await;
        assert_eq!((name.as_str(), is_named, category.as_deref(), source.as_deref()), ("The Boathouse", true, Some("dining"), Some("user")));
        let r = review(&pool, false).await.unwrap();
        assert!(r.questions.iter().all(|q| q.id != id));
        assert_eq!(titles(&pool, &[id.clone()]).await.unwrap()[&id].title, "The Boathouse");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn passing_through_is_kept_and_reopening_asks_again(pool: PgPool) {
        let id = sea_place(&pool).await;
        answer(&pool, &id, &Answer { kind: "passing".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        assert_eq!(row(&pool, &id).await.4.as_deref(), Some("true"));
        assert!(review(&pool, false).await.unwrap().questions.iter().all(|q| q.id != id));

        answer(&pool, &id, &named("Somewhere")).await.unwrap();
        answer(&pool, &id, &undo("name")).await.unwrap();
        let (name, is_named, _, source, passing) = row(&pool, &id).await;
        assert_eq!((name.as_str(), is_named, source, passing), ("Location 0.5000, -30.5000", false, None, None));
        assert!(review(&pool, false).await.unwrap().questions.iter().any(|q| q.id == id));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn home_is_asked_until_the_person_answers_and_a_no_is_kept(pool: PgPool) {
        let id = sea_place(&pool).await;
        sqlx::query(
            "UPDATE data_location_visit SET started_at = date_trunc('day', NOW()) - interval '22 hours', \
             ended_at = date_trunc('day', NOW()) - interval '15 hours'",
        )
            .execute(&pool)
            .await
            .unwrap();
        let asked = |r: &Review| r.questions.iter().find(|q| q.id == id).map(|q| q.ask);
        assert_eq!(asked(&review(&pool, false).await.unwrap()), Some("home"), "the most nights: asked, not assumed");
        assert_eq!(titles(&pool, &[id.clone()]).await.unwrap()[&id].title, "Unnamed place", "no Home until the person says so");

        answer(&pool, &id, &Answer { kind: "not_home".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        assert_eq!(asked(&review(&pool, false).await.unwrap()), Some("place"), "a no is kept: asked what it was instead");

        answer(&pool, &id, &Answer { kind: "home".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        let r = review(&pool, false).await.unwrap();
        assert!(r.questions.iter().all(|q| q.id != id), "Home: nothing left to ask");
        assert_eq!(titles(&pool, &[id.clone()]).await.unwrap()[&id].title, "Home");

        answer(&pool, &id, &undo("home")).await.unwrap();
        assert_eq!(asked(&review(&pool, false).await.unwrap()), Some("home"), "undone: Home is asked again");
    }

    /// Undo reverses only the answer it undoes: Home set on a place the
    /// person named and then undone leaves the name, and an old client's
    /// Undo without `undoes` never touches a name either.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn undoing_home_keeps_the_name_the_person_gave(pool: PgPool) {
        let id = sea_place(&pool).await;
        answer(&pool, &id, &named("Cedar Cabin")).await.unwrap();
        answer(&pool, &id, &Answer { kind: "home".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        answer(&pool, &id, &undo("home")).await.unwrap();
        let (name, is_named, _, source, _) = row(&pool, &id).await;
        assert_eq!((name.as_str(), is_named, source.as_deref()), ("Cedar Cabin", true, Some("user")));
        assert_eq!(set_home(&pool).await.unwrap(), None);

        answer(&pool, &id, &Answer { kind: "reopen".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        assert_eq!(row(&pool, &id).await.0, "Cedar Cabin");
        assert!(answer(&pool, &id, &undo("home_here")).await.is_err(), "a tap is undone as its two answers");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn no_and_a_tap_on_the_map_sets_home_there(pool: PgPool) {
        let id = sea_place(&pool).await;
        let tap = |kind: &str, at: Option<(f64, f64)>| Answer {
            kind: kind.into(),
            name: None,
            category: None,
            lat: at.map(|a| a.0),
            lon: at.map(|a| a.1),
            undoes: None,
            person_id: None,
        };
        assert!(answer(&pool, &id, &tap("home_here", None)).await.is_err(), "a tap needs where");
        let set = answer(&pool, &id, &tap("home_here", Some((0.0, -30.0)))).await.unwrap();
        let there = set.place_id.expect("a place at the tap");
        assert_ne!(there, id, "78 km from the sea place: a new place");
        assert_eq!(set_home(&pool).await.unwrap().as_deref(), Some(there.as_str()));
        let r = review(&pool, false).await.unwrap();
        assert!(r.questions.iter().find(|q| q.id == id).is_none_or(|q| q.ask == "place"), "said no to: never Home again");
        // A tap near a place with stays is that place.
        let again = answer(&pool, &there, &tap("work_here", Some((0.5005, -30.5)))).await.unwrap();
        assert_eq!(again.place_id.as_deref(), Some(id.as_str()), "55 m from it");
    }

    #[test]
    fn the_last_four_weeks_are_a_day_each_and_a_night_counts_toward_its_morning() {
        let mut p = place("p", 0, 0, 0);
        p.tz = winnipeg();
        // Evening of Jul 20 to the morning of Jul 21, then an afternoon on Jul 27.
        p.stays = vec![(at(7, 20, 22), at(7, 21, 7)), (at(7, 27, 13), at(7, 27, 16))];
        let days = recent_days(&p, at(7, 28, 12));
        assert_eq!(days.len(), 28);
        assert_eq!(days.last().map(|d| d.date), NaiveDate::from_ymd_opt(2026, 7, 28), "ends today");
        let day = |d: u32| days.iter().find(|x| x.date == NaiveDate::from_ymd_opt(2026, 7, d).unwrap()).unwrap();
        assert_eq!((day(20).hours, day(20).slept), (2.0, false), "two hours before midnight");
        assert_eq!((day(21).hours, day(21).slept), (7.0, true), "the night is its morning's");
        assert_eq!((day(27).hours, day(27).slept), (3.0, false));
        assert_eq!(day(28).hours, 0.0);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn not_now_sets_a_question_aside_for_a_week(pool: PgPool) {
        let id = sea_place(&pool).await;
        let later = Answer { kind: "later".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None };
        answer(&pool, &id, &later).await.unwrap();
        let r = review(&pool, false).await.unwrap();
        assert!(r.questions.iter().all(|q| q.id != id), "set aside");
        assert_eq!(titles(&pool, &[id.clone()]).await.unwrap()[&id].source, "none", "and not taken as answered");
        sqlx::query("UPDATE wiki_places SET metadata = metadata || '{\"ask_after\": \"2000-01-01 00:00:00+00\"}'::jsonb WHERE id = $1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        let q = review(&pool, false).await.unwrap().questions.into_iter().find(|q| q.id == id).expect("its week is up: asked again");
        assert_eq!(q.days.len(), 28);
        answer(&pool, &id, &later).await.unwrap();
        answer(&pool, &id, &undo("later")).await.unwrap();
        assert!(review(&pool, false).await.unwrap().questions.iter().any(|q| q.id == id), "Undo brings it back at once");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_wrong_match_is_kept_and_an_answer_needs_a_name(pool: PgPool) {
        let id = sea_place(&pool).await;
        answer(&pool, &id, &Answer { kind: "not_this".into(), name: Some("Riverside".into()), category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        let rejected: Option<String> = sqlx::query_scalar("SELECT metadata->>'rejected_match' FROM wiki_places WHERE id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rejected.as_deref(), Some("Riverside"));
        assert!(answer(&pool, &id, &Answer { kind: "name".into(), name: Some("  ".into()), category: None, lat: None, lon: None, undoes: None, person_id: None }).await.is_err());
        assert!(answer(&pool, &id, &Answer { kind: "shrug".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.is_err());
        assert!(answer(&pool, "place_none", &named("X")).await.is_err());
    }

    /// A place in Winnipeg with the given stays, `(month, day, hour, hours)`.
    fn stayed(id: &str, stays: &[(u32, u32, u32, i64)]) -> Place {
        let mut p = place(id, 0, 0, 0);
        p.tz = winnipeg();
        p.stays = stays.iter().map(|&(m, d, h, len)| (at(m, d, h), at(m, d, h) + chrono::Duration::hours(len))).collect();
        p.total_ms = p.stays.iter().map(|(a, b)| (*b - *a).num_milliseconds()).sum();
        p
    }

    #[test]
    fn three_days_back_in_eight_weeks_is_a_place_you_keep_going_back_to() {
        let now = at(11, 28, 12);
        let p = stayed("p", &[(11, 3, 9, 1), (11, 10, 9, 1), (11, 17, 9, 1)]);
        assert_eq!(reason_for(&p, None, now), Some(Reason { test: "returns", day: NaiveDate::from_ymd_opt(2026, 11, 3).unwrap(), days: 3 }));
        // Two of the three days are older than the window: no longer a return.
        let old = stayed("p", &[(8, 3, 9, 1), (8, 10, 9, 1), (11, 17, 9, 1)]);
        assert_eq!(reason_for(&old, None, now), None);
    }

    #[test]
    fn a_night_away_is_asked_about_and_a_long_visit_is_not() {
        let now = at(11, 28, 12);
        // A whole afternoon at a museum is not a question.
        assert_eq!(reason_for(&stayed("p", &[(11, 20, 13, 4)]), None, now), None);
        // Two hours after midnight: short, but a night.
        let night = stayed("p", &[(11, 21, 0, 2)]);
        assert_eq!(reason_for(&night, None, now).map(|r| r.test), Some("night"));
        // A night at home passes nothing: home is never "away".
        assert_eq!(reason_for(&night, Some("p"), now), None);
    }

    #[test]
    fn only_the_main_place_of_a_trip_is_asked_about() {
        let now = at(11, 28, 12);
        // Three nights at the hotel, one night the phone put across the
        // street, and a night at a cabin two weeks later: two trips.
        let hotel = stayed("hotel", &[(11, 3, 21, 11), (11, 4, 21, 11), (11, 6, 21, 11)]);
        let across = stayed("across", &[(11, 5, 21, 11)]);
        let cabin = stayed("cabin", &[(11, 20, 21, 11)]);
        let places = [&hotel, &across, &cabin];
        let mut reasons: HashMap<String, Reason> = places.iter().filter_map(|p| reason_for(p, None, now).map(|r| (p.id.clone(), r))).collect();
        reasons.insert("cafe".into(), Reason { test: "returns", day: NaiveDate::from_ymd_opt(2026, 11, 4).unwrap(), days: 3 });
        one_a_trip(&places, &mut reasons, None, now);
        let mut kept: Vec<&str> = reasons.keys().map(String::as_str).collect();
        kept.sort();
        assert_eq!(kept, vec!["cabin", "cafe", "hotel"], "the place across the street is the same trip; other tests are untouched");

        // With home known and every place near it, no night is a trip.
        let mut reasons: HashMap<String, Reason> = places.iter().filter_map(|p| reason_for(p, None, now).map(|r| (p.id.clone(), r))).collect();
        one_a_trip(&places, &mut reasons, Some((0.0, 0.0)), now);
        assert_eq!(reasons.len(), 3, "a night at a friend's in town keeps its reason");
    }

    #[test]
    fn a_single_short_stop_is_never_asked_about() {
        let mut p = stayed("p", &[(11, 22, 13, 1)]);
        p.total_ms = 20 * 60_000;
        assert!(too_brief(&p));
        p.total_ms = 40 * 60_000;
        assert!(!too_brief(&p));
    }

    #[test]
    fn one_shows_at_a_time_and_one_new_a_day() {
        // The one shown before stays until it is answered.
        assert_eq!(visible(&[false, true, false, true], 0), vec![1]);
        // Nothing shown yet: the first is new today.
        assert_eq!(visible(&[false, false, false], 0), vec![0]);
        // Today's new one is used: only what was shown before comes back.
        assert_eq!(visible(&[false, false], NEW_A_DAY), Vec::<usize>::new());
        assert_eq!(visible(&[false, true], NEW_A_DAY), vec![1]);
        assert_eq!(visible(&[], 0), Vec::<usize>::new());
    }

    /// A place out at sea with one stay, `hours` long, `days_ago` days back at noon UTC.
    async fn sea_stay(pool: &PgPool, id: &str, lon: f64, days_ago: i32, hours: i32) {
        sqlx::query("INSERT INTO wiki_places (id, name, latitude, longitude, radius_m) VALUES ($1, $1, 0.5, $2, 100)")
            .bind(id)
            .bind(lon)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO data_location_visit (id, latitude, longitude, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('v_' || $1, 0.5, $2, date_trunc('day', NOW()) - make_interval(days => $3) + interval '12 hours', \
             date_trunc('day', NOW()) - make_interval(days => $3) + make_interval(hours => 12 + $4), 's_' || $1, 'data_location_visit', 'test')",
        )
        .bind(id)
        .bind(lon)
        .bind(days_ago)
        .bind(hours)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id) VALUES ('r_' || $1, 'place', $1, 'data_location_visit', 'v_' || $1)")
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn one_is_shown_and_the_rest_wait_without_a_count(pool: PgPool) {
        for (i, id) in ["sea_a", "sea_b", "sea_c"].iter().enumerate() {
            sea_stay(&pool, id, -30.0 - i as f64, 1 + i as i32, 4).await;
            photo_at(&pool, &format!("v_{id}"), true).await;
        }
        sea_stay(&pool, "sea_brief", -40.0, 1, 0).await;
        photo_at(&pool, "v_sea_brief", true).await;
        // A whole afternoon with an ordinary photo: not a question.
        sea_stay(&pool, "sea_museum", -45.0, 1, 4).await;
        photo_at(&pool, "v_sea_museum", false).await;
        let r = review(&pool, false).await.unwrap();
        assert_eq!(r.questions.len(), SHOWN_AT_ONCE);
        assert_eq!(r.questions[0].reason.as_ref().map(|x| x.test), Some("favorite"));
        let stamped: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_places WHERE metadata ? 'shown_at'").fetch_one(&pool).await.unwrap();
        assert_eq!(stamped, 1, "the one returned is stamped as shown");
        // The same one comes back.
        let again: Vec<String> = review(&pool, false).await.unwrap().questions.into_iter().map(|q| q.id).collect();
        assert_eq!(again, vec![r.questions[0].id.clone()]);
        // "Name more places" offers the next, and stamps nothing; the brief
        // stop and the museum are never among them.
        let more = review(&pool, true).await.unwrap();
        assert_eq!(more.questions.len(), 1);
        assert_ne!(more.questions[0].id, r.questions[0].id);
        assert!(["sea_a", "sea_b", "sea_c"].contains(&more.questions[0].id.as_str()));
        let stamped: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_places WHERE metadata ? 'shown_at'").fetch_one(&pool).await.unwrap();
        assert_eq!(stamped, 1);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn only_purchases_with_a_time_during_a_stay_are_read(pool: PgPool) {
        sea_stay(&pool, "sea_lunch", -33.0, 2, 3).await;
        sqlx::query(
            "INSERT INTO data_financial_account (id, account_name, account_type, source_stream_id, source_table, source_provider) \
             VALUES ('acct', 'Card', 'credit', 's_acct', 'accounts', 'test')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (id, merchant, minutes, amount, midnight) in [
            ("t_lunch", "Harbor Grill", 30, 2400, false),
            ("t_refund", "Harbor Grill Refund", 40, -2400, false),
            ("t_dated", "Dated Only", 0, 900, true),
            ("t_after", "Later Shop", 600, 500, false),
        ] {
            sqlx::query(
                "INSERT INTO data_financial_transaction (id, account_id, transaction_id, amount, merchant_name, occurred_at, source_stream_id, source_table, source_provider) \
                 SELECT $1, 'acct', $1, $4, $2, CASE WHEN $5 THEN date_trunc('day', v.started_at) ELSE v.started_at + make_interval(mins => $3) END, \
                 's_' || $1, 'transactions', 'test' FROM data_location_visit v WHERE v.id = 'v_sea_lunch'",
            )
            .bind(id)
            .bind(merchant)
            .bind(minutes)
            .bind(amount as i64)
            .bind(midnight)
            .execute(&pool)
            .await
            .unwrap();
        }
        // The stay starts at noon UTC, so the dated row falls before it; move
        // the stay to cover midnight so only the missing time keeps it out.
        sqlx::query("UPDATE data_location_visit SET started_at = started_at - interval '13 hours' WHERE id = 'v_sea_lunch'")
            .execute(&pool)
            .await
            .unwrap();
        let all = places(&pool).await.unwrap();
        let lunch: Vec<&Place> = all.iter().filter(|p| p.id == "sea_lunch").collect();
        let paid = purchases(&pool, &lunch).await.unwrap();
        assert_eq!(paid.get("sea_lunch"), Some(&vec!["Harbor Grill".to_string()]), "a refund, a date with no time and a later purchase are left out");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn not_now_twice_and_a_place_is_not_asked_about_again(pool: PgPool) {
        let id = sea_place(&pool).await;
        let later = Answer { kind: "later".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None };
        let expire = "UPDATE wiki_places SET metadata = metadata || '{\"ask_after\": \"2000-01-01 00:00:00+00\"}'::jsonb WHERE id = $1";
        answer(&pool, &id, &later).await.unwrap();
        sqlx::query(expire).bind(&id).execute(&pool).await.unwrap();
        assert!(review(&pool, false).await.unwrap().questions.iter().any(|q| q.id == id), "once: back after its week");
        answer(&pool, &id, &later).await.unwrap();
        sqlx::query(expire).bind(&id).execute(&pool).await.unwrap();
        assert!(review(&pool, false).await.unwrap().questions.iter().all(|q| q.id != id), "twice: not asked again");
        answer(&pool, &id, &Answer { kind: "reopen".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None }).await.unwrap();
        assert!(review(&pool, false).await.unwrap().questions.iter().any(|q| q.id == id), "reopened: asked again");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_calendar_location_alone_does_not_mark_a_place(pool: PgPool) {
        // A one-hour stay passes no test, and a calendar event is no test.
        sea_stay(&pool, "sea_meeting", -32.0, 3, 1).await;
        sqlx::query(
            "INSERT INTO data_calendar_event (id, title, location_name, started_at, ended_at, source_stream_id, source_table, source_provider) \
             SELECT 'ev_meeting', 'Planning', 'Harbor Office, 4 Pier St', v.started_at + interval '10 minutes', v.started_at + interval '40 minutes', \
             's_ev_meeting', 'data_calendar_event', 'test' FROM data_location_visit v WHERE v.id = 'v_sea_meeting'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let r = review(&pool, false).await.unwrap();
        assert!(r.questions.iter().all(|q| q.id != "sea_meeting"), "a location the map does not have there marks nothing");
    }

    #[test]
    fn a_calendar_event_suggests_the_place_its_location_names() {
        let near = |name: &str| Candidate { meters: 20.0, kind: "office".into(), category: "work", name: name.into(), lat: 0.0, lon: 0.0 };
        let naming = Naming { candidates: vec![near("Harbor Office"), near("Corner Cup")], ..Default::default() };
        let (early, late) = (at(11, 3, 9), at(11, 10, 9));
        let events = vec![("harbor office, 4 pier st".to_string(), early), ("conference room b".to_string(), late), ("corner cup".to_string(), late)];
        assert_eq!(calendar_match(&naming, &events), Some(("Corner Cup".to_string(), late)), "the latest matching event");
        assert_eq!(calendar_match(&naming, &events[1..2]), None, "a room the map does not know suggests nothing");
        assert_eq!(calendar_match(&Naming::default(), &events), None);
    }

    #[test]
    fn a_visit_is_the_day_that_made_the_question_else_the_latest_real_stay() {
        // Jul 1 for two hours, Jul 3 for ten minutes, Jul 5 for an hour.
        let p = stayed("p", &[(7, 1, 14, 2), (7, 5, 9, 1)]);
        let mut short = p.clone();
        short.stays.push((at(7, 6, 9), at(7, 6, 9) + chrono::Duration::minutes(10)));
        let now = at(7, 7, 12);
        let night = Reason { test: "night", day: local(at(7, 1, 14), p.tz).date(), days: 0 };
        assert_eq!(visit_stay(&p, Some(&night), now).map(|s| s.0), Some(at(7, 1, 14)), "the night's own stay");
        let back = Reason { test: "returns", day: local(at(7, 1, 14), p.tz).date(), days: 3 };
        assert_eq!(visit_stay(&p, Some(&back), now).map(|s| s.0), Some(at(7, 5, 9)), "the latest stay");
        assert_eq!(visit_stay(&short, None, now).map(|s| s.0), Some(at(7, 5, 9)), "not a ten-minute stop");
        assert_eq!(visit_stay(&place("none", 0, 0, 0), None, now), None);
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_visit_brings_what_else_happened_in_order_of_time(pool: PgPool) {
        let id = sea_place(&pool).await;
        let visit_row = "FROM data_location_visit v WHERE v.id = 'visit_sea'";
        sqlx::query(
            "INSERT INTO data_financial_account (id, account_name, account_type, source_stream_id, source_table, source_provider) \
             VALUES ('acct', 'Card', 'credit', 's_acct', 'accounts', 'test')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for q in [
            format!(
                "INSERT INTO data_financial_transaction (id, account_id, transaction_id, amount, currency, merchant_name, occurred_at, source_stream_id, source_table, source_provider) \
                 SELECT 't_coffee', 'acct', 't_coffee', 640, 'USD', 'Corner Bakery', v.started_at + interval '30 minutes', 's_t', 'transactions', 'test' {visit_row}"
            ),
            format!(
                "INSERT INTO data_communication_message (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, metadata, source_stream_id, source_table, source_provider) \
                 SELECT 'm_nick', 'g_nick', 'c_nick', 'imessage', 'Where are you?', '+15125550100', 'Nick', v.started_at + interval '55 minutes', '{{}}'::jsonb, 's_m1', 'test', 'test' {visit_row}"
            ),
            format!(
                "INSERT INTO data_communication_message (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, metadata, source_stream_id, source_table, source_provider) \
                 SELECT 'm_me', 'g_me', 'c_nick', 'imessage', 'At the bakery by the ferry, come find us', 'me', 'Me', v.started_at + interval '60 minutes', \
                 '{{\"is_from_me\": true}}'::jsonb, 's_m2', 'test', 'test' {visit_row}"
            ),
            format!(
                "INSERT INTO data_audio_session (id, started_at, ended_at, speaker_mode, member_count, content, title, source_table, source_provider) \
                 SELECT 'a_talk', v.started_at + interval '90 minutes', v.started_at + interval '110 minutes', 0, 1, '', 'Plans for the weekend', 'data_audio_session', 'test' {visit_row}"
            ),
            format!(
                "INSERT INTO data_calendar_event (id, title, started_at, ended_at, source_stream_id, source_table, source_provider) \
                 SELECT 'ev_lunch', 'Lunch with Nick', v.started_at + interval '120 minutes', v.started_at + interval '180 minutes', 's_ev', 'data_calendar_event', 'test' {visit_row}"
            ),
        ] {
            sqlx::query(&q).execute(&pool).await.unwrap();
        }
        let r = review(&pool, false).await.unwrap();
        let visit = r.questions.iter().find(|q| q.id == id).and_then(|q| q.visit.clone()).expect("a visit");
        let kinds: Vec<&str> = visit.clues.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec!["paid", "sent", "talked", "event"], "four at most, the photos left out, in order of time");
        assert_eq!((visit.clues[0].name.as_deref(), visit.clues[0].cents), (Some("Corner Bakery"), Some(640)));
        assert_eq!(visit.clues[1].name.as_deref(), Some("Nick"), "who the message went to");
        assert_eq!(visit.clues[1].words.as_deref(), Some("At the bakery by the ferry, come find us"));
        assert_eq!(visit.clues[2].name.as_deref(), Some("Plans for the weekend"));
        assert_eq!(visit.clues[3].name.as_deref(), Some("Lunch with Nick"));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn photos_are_a_clue_with_their_count_and_favorites(pool: PgPool) {
        let id = sea_place(&pool).await;
        sqlx::query(
            "INSERT INTO data_content_photo (id, occurred_at, kind, is_favorite, latitude, longitude, source_stream_id, source_table, source_provider) \
             SELECT 'photo_second', v.started_at + interval '20 minutes', 'photo', false, v.latitude, v.longitude, 'photo_second', 'photos', 'test' \
             FROM data_location_visit v WHERE v.id = 'visit_sea'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let r = review(&pool, false).await.unwrap();
        let visit = r.questions.iter().find(|q| q.id == id).and_then(|q| q.visit.clone()).expect("a visit");
        assert_eq!(visit.clues.len(), 1);
        assert_eq!((visit.clues[0].kind, visit.clues[0].count, visit.clues[0].favorites), ("photos", Some(2), Some(1)));
    }

    #[test]
    fn a_neighbor_is_the_same_place_only_where_the_map_puts_that_place() {
        let at_spot = |name: &str, lat: f64| Candidate { meters: 30.0, kind: "bakery".into(), category: "dining", name: name.into(), lat, lon: 0.0 };
        let here = Naming { candidates: vec![at_spot("Corner Bakery", 0.0)], ..Default::default() };
        let near = |id: &str, m: f64, c: Candidate| (id.to_string(), m, Naming { candidates: vec![c], ..Default::default() });
        // 0.002 degrees of latitude is about 220 m: another branch.
        let all = vec![
            near("same", 120.0, at_spot("Corner Bakery", 0.0001)),
            near("branch", 120.0, at_spot("Corner Bakery", 0.002)),
            near("far", 200.0, at_spot("Corner Bakery", 0.0)),
            near("other", 60.0, at_spot("Reed Hardware", 0.0)),
        ];
        assert_eq!(same_place("corner bakery", &here, &all), vec!["same"]);
        assert!(same_place("Grandma's house", &here, &all).is_empty(), "a name the map does not have names nothing else");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn naming_a_place_as_one_close_by_joins_it(pool: PgPool) {
        let id = sea_place(&pool).await;
        for q in [
            "INSERT INTO wiki_places (id, name, latitude, longitude, radius_m, is_named, metadata) \
             VALUES ('place_corner', 'Corner Bakery', 0.5005, -30.5, 100, true, '{\"source\": \"user\"}')",
            "INSERT INTO data_location_visit (id, latitude, longitude, started_at, ended_at, source_stream_id, source_table, source_provider) \
             VALUES ('visit_corner', 0.5005, -30.5, NOW() - interval '3 days', NOW() - interval '3 days' + interval '1 hour', 's2', 'data_location_visit', 'test')",
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id) \
             VALUES ('ref_corner', 'place', 'place_corner', 'data_location_visit', 'visit_corner')",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        let got = answer(&pool, &id, &named("corner bakery / by the ferry")).await.unwrap();
        assert_eq!(got.place_id.as_deref(), Some("place_corner"), "the answer says which place it joined");
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_places WHERE id = $1").bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!(left, 0);
        let stays: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_refs WHERE entity_id = 'place_corner'").fetch_one(&pool).await.unwrap();
        assert_eq!(stays, 2);
        let (name, ..) = row(&pool, "place_corner").await;
        assert_eq!(name, "Corner Bakery");
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_name_with_a_note_is_asked_about_once(pool: PgPool) {
        let id = sea_place(&pool).await;
        sqlx::query("UPDATE wiki_places SET name = 'that bakery by the ferry', is_named = true, metadata = '{\"source\": \"user\"}' WHERE id = $1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        let r = review(&pool, false).await.unwrap();
        let q = r.questions.iter().find(|q| q.id == id).expect("asked about the name");
        assert_eq!(q.reason.as_ref().map(|r| r.test), Some("name"));
        assert_eq!(q.title, "that bakery by the ferry");
        answer(&pool, &id, &Answer { kind: "keep_name".into(), name: None, category: None, lat: None, lon: None, undoes: None, person_id: None })
            .await
            .unwrap();
        let r = review(&pool, true).await.unwrap();
        assert!(r.questions.iter().all(|q| q.id != id), "kept, it is not asked again");
        let (name, is_named, ..) = row(&pool, &id).await;
        assert_eq!((name.as_str(), is_named), ("that bakery by the ferry", true));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_name_you_give_is_not_asked_about_again(pool: PgPool) {
        let id = sea_place(&pool).await;
        answer(&pool, &id, &named("the bakery / by the ferry")).await.unwrap();
        let r = review(&pool, true).await.unwrap();
        assert!(r.questions.iter().all(|q| q.id != id));
    }
}
