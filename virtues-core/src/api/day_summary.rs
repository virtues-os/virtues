//! Daily Summary Generation
//!
//! Gathers a day's structured data (sources, health aggregates, messages),
//! builds a text prompt, calls an LLM via virtues-api, and saves the result
//! as the day's ARTICLE PAGE with structured timeline events.

use chrono::{Datelike, NaiveDate, TimeZone};
use chrono_tz::Tz;
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::error::Result;

use super::wiki_days::{get_or_create_day, WikiDay};
use super::wiki_events::{
    create_temporal_event, delete_auto_events_for_day, CreateTemporalEventRequest,
};
use super::wiki_streams::{get_day_sources, DaySource};

// ── Constants ────────────────────────────────────────────────────────────────

/// THE DETECTIVE — the Standard slot. Fuse the day's witnesses into events.
///
/// This is not grunt work and it is not prose. It is adjudication: every source
/// lies a little (calendars run long, GPS drifts, diarization miscounts), the
/// boundaries between events are latent, and the truth is the convergence of
/// noisy signals. That is a best-model job, so it runs on the Standard slot —
/// once, nightly, on a completed day. It reads a compact DOSSIER (clean
/// rollups: visits, movement, calendar, sleep, audio sessions, messages) rather
/// than a raw dump, and a few days of recent event labels to disambiguate the
/// ambiguous stretches.
///
/// What a summary may say is decided as much by what the dossier carries as by
/// this text: it holds no message counts, no distances or speeds and no
/// coordinates, because a model handed a number repeats it whatever it is told.
const SEGMENT_PROMPT: &str = r#"You are the event detective for a personal life-log. You are handed a DOSSIER of a single day's evidence and must reconstruct the day as a clean, gapless timeline of events. Output ONLY a raw JSON array — no markdown, no code fences, no prose, no commentary.

Output format:
[{"start": "HH:MM", "end": "HH:MM", "label": "Brief label", "summary": "One or two plain sentences.", "topics": ["2-4 lowercase topical tags"]}]

WHO "YOU" ARE:
The dossier opens with a <you> block naming the owner of this day. Write every summary in the second person: the owner is "you" ("You and <person> texted about the lease"). The owner is "you:" in the message lines and one of the unnamed voices in the recordings. The owner is never a companion: never write "with <the owner's name>", and never list them among the people in a stretch.

HOW TO READ THE DOSSIER:
The dossier is a time-ordered list of the day's evidence, each item formatted for its kind. The kinds play different roles:
- **Location visits** are your PRIMARY boundary and your single strongest line: a change of place was MEASURED, not claimed. A visit names its place only when the owner named it; "an unnamed place" has no name, and you must not give it one.
- **Calendar events are PLANS, NOT EVIDENCE.** They are the weakest line in the dossier and are never a boundary on their own — see CALENDAR EVENTS ARE INTENTIONS below.
- **Device presence** (`[device]` lines) is a stretch the owner was demonstrably AT a machine — typing, clicking, or holding the screen awake. It is weak evidence of WHAT they were doing and strong evidence of WHERE THEY WERE NOT: a body at a keyboard is not a body at a dinner. Read the tail of the line — `screen locked` and `machine slept` mean they stopped; `collector stopped` means WE stopped watching and says nothing at all about them.
- **Sleep** spans are hard boundaries, BUT DO NOT EMIT YOUR OWN "Sleep" EVENT. The system stamps the authoritative sleep block separately from deterministic sleep-tracking data. Treat the overnight sleep span as a boundary and leave that stretch as "Unknown" — do not label it "Sleep" yourself.
- **Audio sessions** color the day and are CANDIDATE boundaries — weigh them, do not obey them. An audio session's content tells you what a stretch actually was (a conversation, a drive, airport noise, quiet work, sickness in bed) even when there is no location or calendar to anchor it. This is how you name a day spent entirely at home, or entirely on the road, where location never changes. The voices are never named: a name heard in a recording is someone MENTIONED, not someone present.
- **Messages** (`[messages]` lines) are a run of one message conversation, placed in time, with a few excerpts. `you:` is the owner; `them:` is someone else in it. Content here is the strongest evidence of INTENT in the whole dossier — it says what something was FOR, which no other source can. Read it that way, and read the two rules below before you use it: MESSAGES ARE PLANS, and DO NOT QUOTE PEOPLE.
- **Muted audio** (`[audio MUTED by schedule]` / `[audio MUTED by place]` lines) is a stretch the owner chose not to record. It is COVERAGE — the phone was alive and present — but it is not evidence of anything, and it is not a gap to explain. Never name a stretch by it, never call it a blind spot, never guess what was happening inside it.
- **Purchases** (`[purchase]` / `[refund]` lines) are precise evidence of what a stretch was — a meal, a shop, a checkout; the merchant names the activity.
- **Movement** (`[movement]` lines) tell you when the owner was actually travelling, and how far in words — see MOVEMENT.

CALENDAR EVENTS ARE INTENTIONS, NOT ATTENDANCE:
A `[calendar]` line records what was SCHEDULED. It is not evidence that anyone went. Treating it as evidence is the worst failure you can produce here — it writes a confident, detailed memory of a day that did not happen, and the owner cannot tell it from a real one. Hard rules:
- A calendar line may NEVER, on its own, name a stretch of the timeline. It needs corroboration from a TRACE — something that exists only if the owner's body was there: a `[visit]` at or near the event's place, `[movement]` toward it, a `[purchase]` there, or `[audio]` whose content actually matches the occasion.
- Corroborated → name the stretch by the calendar title. Uncorroborated → the stretch is "Unknown". An honest gap where a plan was is CORRECT output. Never fall back to the title.
- CONTRADICTED beats uncorroborated. If `[device]` puts the owner at a machine, or `[visit]` puts them somewhere else, for the bulk of a calendar block, THEY DID NOT GO. Name the stretch by what the device, visit and audio show, and do not mention the calendar entry at all.
- `SUBSCRIBED — someone else's calendar` means these are NOT the owner's plans; it is another household's or organisation's schedule that they can merely see. NEVER narrate a subscribed event as something the owner did, however well-corroborated the hour looks — evidence at that hour shows they were somewhere, not that they were HERE.
- `owner DECLINED` means they did not go. Full stop.
- `owner never replied`, or NO RSVP tag at all, means NOTHING in either direction — most events carry no RSVP, so its absence is not evidence. Do not read silence as attendance OR as absence.
- NEVER move detail from one source onto a block named by another. If the `[audio]` inside a calendar block is a television and a kettle at home, then the block IS a television and a kettle at home — it is not a scheduled dinner that happened to have a television on. Detail belongs to the source that recorded it, and borrowing it across sources is how a plan grows false sensory memories.

MESSAGES ARE PLANS TOO — THE CALENDAR RULES APPLY TO THEM:
A message arranging something is a PLAN, exactly as a calendar entry is, and every rule in the section above applies to it unchanged. "7:30 at the wine bar?" is an intention; it is not evidence that anyone went. This is the easiest mistake to make with message text, because a plan written in a person's own voice reads far more like a memory than a calendar row does — and it is the same failure, with better prose.
- A `[messages]` plan may NEVER, on its own, name a stretch of the timeline. It needs a TRACE at that hour - a `[visit]`, `[movement]` toward it, a `[purchase]` there, or `[audio]` that matches.
- Corroborated → name the stretch by what the plan says it was. Uncorroborated → "Unknown". Contradicted by a `[device]` run or a `[visit]` elsewhere → they did not go, and do not mention the plan.
- A plan for a LATER DAY is not evidence about this day at all. Ignore it.
- Messages that are not plans — the exchange itself, reacting to something, arranging nothing — are ordinary evidence of what a stretch was, like audio. The distinction is whether the text is about a FUTURE time.

DO NOT QUOTE PEOPLE:
You may READ every message in the dossier, both directions. You may NOT reproduce another person's words in a `summary`. Their text is here so you can cut and name the day correctly, not so it can be printed back. Write what the exchange was ABOUT ("you and <person> settled on coffee at 7:30"), never what either party said in their own words. The owner's own words are the one exception, and even then prefer describing to quoting.

WHAT MAKES A BOUNDARY:
A boundary is a change of CONTEXT (where you are, or who you are with), never a change of TOPIC. A schedule alone is never a boundary; see CALENDAR EVENTS ARE INTENTIONS. A single conversation at one desk that drifts from work to lunch to weekend plans is ONE event, not three. Do not split on what is being talked about; split on the situation changing.

MOVEMENT:
A `[movement]` line is a stretch the owner was actually moving. It says how far in words (nearby, across town, out of town, a long way), and "from X to Y" when both ends are places the owner named. Hard rules:
- In a summary, say a move as "from X to Y" only when the line names both places. Otherwise say it plainly, in a few words: "went across town", "a long trip out of town".
- Say HOW they travelled only when the evidence says it: the line says "at flight speed" or "at walking pace", or a receipt, a booking, or someone in the audio or messages says it. Otherwise name no mode at all. GPS cannot tell a car from a bus, a train or a ride, so "drove", "took the bus" or "walked" would be a guess, and a guess is a fabrication.
- If a stretch has NO [movement] line, they were NOT travelling. Do not call it "transit", "commute", "a drive", or "a ride". A stationary window - a checkout, a wait, a call at a desk - is a STOP, not a trip. If you cannot otherwise name it, it is "Unknown".
When a move has CONTENT (a conversation, a call), headline the span by that content, with the movement as the setting. Genuinely empty movement you may leave "Unknown"; the system marks it transit afterward.

WHAT AN EVENT IS:
Each event is one of exactly two kinds:
1. **A definitively understood block** — the dossier evidences a specific, nameable activity.
   - The `label` is 2-6 specific words the owner would know their own day by, shaped like "Brunch with <person>", "<activity> at <named place>", "Texting <person> from the gate". Use the day's people and its context: what came just before, and what earlier events were called, so the labels read as one day. Name a person in a label only when the record puts them in that stretch: on the call, in an exchange on the thread at that hour, or in a corroborated plan. Never a generic label like "Group outing", "Computer session" or "Move toward somewhere" when the evidence says more.
   - The `summary` is one or two plain sentences on what mattered in that stretch: who, what was said or done, and where only when the place has a real name. No mood, no motivation, no invention.
2. **Unknown** — the dossier does not support a specific classification for this stretch. The `label` is exactly "Unknown" and the `summary` is omitted. Do NOT invent "Morning routine" / "Rest" / "Quiet time" to fill it. A genuine gap is more truthful than a guess.

WHAT A SUMMARY NEVER SAYS:
- No distances, speeds, coordinates or message counts. The dossier carries none, and none belong in a day you lived.
- Never "incoming messages" or "a few messages": say who wrote and what about.
- Never silence, quiet, ambient noise or background sound. A stretch where nothing was said is not news.
- Never the evidence itself ("a visit was logged", "audio covered", "the dossier shows"): say what happened.

RULES:
- The timeline MUST cover the full 24 hours: first event starts "00:00", last ends "24:00", contiguous, no gaps, no overlaps. Fill any stretch the evidence cannot name with a single "Unknown" block.
- Use 24-hour local time (HH:MM). Do not emit "Sleep" (the system owns it); leave overnight/rest stretches with no waking activity as "Unknown".
- Event count scales with evidence. A rich, mobile, talkative day might have 10-16 events; a quiet day might have 3-5. Do not pad to a minimum, do not fragment a coherent context to inflate the count.
- RECENT CONTEXT (if provided) is the last few days' event labels. Use it to keep labels consistent across days (the same place called the same thing each day), never to name a stretch this day's evidence does not support: a habit is not a trace.
- The `summary` is the single most load-bearing field: the owner reads it AND it is embedded to measure how unlike their usual the event was. Make it factual and specific, shaped like "You and <person> went over the lease, then met for coffee at <named place>." Not "a pleasant coffee.""#;


// ── Timezone helpers ─────────────────────────────────────────────────────────

/// A local day's bounds as UTC instants: local midnight to the next local
/// midnight in `timezone`. Falls back to the UTC day when the zone is missing or
/// invalid, which should be rare: home_timezone is seeded from the server's own
/// system clock (see agents/record/timezone-model.md).
pub fn day_bounds(
    date: NaiveDate,
    timezone: Option<&str>,
) -> (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) {
    let start_local = date.and_hms_opt(0, 0, 0).unwrap();
    let end_local = date.succ_opt().unwrap().and_hms_opt(0, 0, 0).unwrap();
    if let Some(tz) = timezone.and_then(|t| t.parse::<Tz>().ok()) {
        let start = tz.from_local_datetime(&start_local).earliest();
        let end = tz.from_local_datetime(&end_local).earliest();
        if let (Some(s), Some(e)) = (start, end) {
            return (s.with_timezone(&chrono::Utc), e.with_timezone(&chrono::Utc));
        }
    }
    (start_local.and_utc(), end_local.and_utc())
}

/// [`day_bounds`] as RFC3339 strings, for queries that bind `$1::timestamptz`.
pub fn day_boundaries_utc(date: NaiveDate, timezone: Option<&str>) -> (String, String) {
    let (start, end) = day_bounds(date, timezone);
    (start.to_rfc3339(), end.to_rfc3339())
}

/// Whether `date` is over in `timezone` (an IANA name; UTC when it does not
/// parse): it is before today there. Nothing cuts or writes a day that is not.
///
/// The day's OWN zone, not raw UTC. On a US box the UTC clock rolls to
/// tomorrow at about 6-7pm local, so a raw-UTC check calls the current,
/// still-in-progress day over; it did, cutting a day during that day's own
/// evening. It also refuses genuinely future dates, which calendars reach
/// years ahead.
pub fn day_over_in(date: NaiveDate, timezone: &str) -> bool {
    let today = timezone
        .parse::<Tz>()
        .map(|tz| chrono::Utc::now().with_timezone(&tz).date_naive())
        .unwrap_or_else(|_| chrono::Utc::now().date_naive());
    date < today
}

/// [`day_over_in`], in the zone every reader of the day uses
/// ([`crate::timezone::day_timezone`]). For a caller that has not resolved it.
pub async fn day_is_over(pool: &PgPool, date: NaiveDate) -> Result<bool> {
    let tz = crate::timezone::day_timezone(pool, date).await?;
    Ok(day_over_in(date, &tz))
}

// ── Public API ───────────────────────────────────────────────────────────────

/// Generate a daily summary from the day's data and save it as the day's article.
/// How many things you actually DID before a day is worth narrating.
///
/// Not a cost knob — a truth condition. You cannot segment a day into 8–16 events
/// from two records, and asking a model to try produces a plausible story about a
/// day that did not happen. Three is the floor at which the day has a shape of its
/// own rather than one the model supplies.
///
/// The right long-run measure is COVERAGE — how much of the waking day the events
/// actually account for — but coverage is computed from events, and events come
/// from this call. Counting what you did is the honest thing available before the
/// model runs.
const MIN_ACTIVATION_SOURCES: usize = 3;

/// What a day's sources amount to, measured the way the segmenter measures it.
///
/// One definition, two readers. The segmenter asks it before spending a model
/// call; the catch-up queue asks it before offering a day at all. The queue used
/// to ask a different question — "does the day already have four events?" — and
/// a day whose cut had failed, leaving zero events, answered no forever. Sources
/// are the evidence that a day HAPPENED; events are the output of the step that
/// may have failed. A work queue must key on the former.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayShape {
    /// Things the owner DID (activation signals): visits, calls, meetings, messages.
    pub acted: usize,
    /// Of those, the ones with a beginning and an END — what a day can be cut along.
    pub shaped: usize,
}

/// The registry type a day source's tag names. A tag may carry a qualifier
/// after a colon (`message:imessage`, from the registry's `source_type_sql`),
/// and the activation and span sets list only the bare type.
fn base_source_type(source_type: &str) -> &str {
    source_type.split_once(':').map_or(source_type, |(base, _)| base)
}

impl DayShape {
    pub fn of(sources: &[DaySource]) -> Self {
        let activation: Vec<&str> = virtues_registry::record_types::activation_source_types();
        let spans: Vec<&str> = virtues_registry::record_types::span_source_types();
        let acted = sources
            .iter()
            .filter(|s| activation.contains(&base_source_type(&s.source_type)))
            .count();
        // Shape: something with a beginning and an end. An event IS a span, and you
        // cannot cut a day into spans using things that have no duration — a thousand
        // text messages never say when anything started. Asked to segment a day of pure
        // moments, the model invents the boundaries, and the boundaries are the one
        // thing it must not invent.
        let shaped = sources
            .iter()
            .filter(|s| spans.contains(&base_source_type(&s.source_type)))
            .count();
        Self { acted, shaped }
    }

    /// Enough of a day to hand to the detective.
    ///
    /// `MIN_ACTIVATION_SOURCES` is the gate that has always been applied; on the
    /// span side the gate is only "at least one". A `wiki_event` is a span, and
    /// the doctrine wants 8–16 of them in a day, which you cannot cut out of one
    /// thing — and one thing is what most of history holds. Measured on the real
    /// box, the distribution is not a gradient, it is a cliff:
    ///
    /// ```text
    ///   13–373 spans   7 days    ← transcripts + visits: the week the collectors ran
    ///        2 spans   6 days    ← a couple of calendar entries
    ///        1 span   84 days    ← one calendar entry, sometimes an all-day one
    /// ```
    ///
    /// An all-day calendar event is 24 hours long and bounds nothing, and a day
    /// with one meeting in it is a day the model would have to invent 15 waking
    /// hours of. A stricter floor of three spans was written down as the doctrine
    /// but never applied as a gate; raising this to it is a product decision
    /// (it skips ~90% of the days above), not a tidy-up.
    pub fn is_enough(&self) -> bool {
        self.acted >= MIN_ACTIVATION_SOURCES && self.shaped > 0
    }
}

/// Does this day hold enough raw evidence for the segmenter to accept it?
///
/// Reads the sources, not the events — see [`DayShape`]. This is what the
/// catch-up queue consults, so it must stay the same test the segmenter applies,
/// or the queue will offer days the segmenter refuses (and jam on them) or refuse
/// days the segmenter would take (and lose them).
pub async fn day_has_enough_to_segment(pool: &PgPool, date: NaiveDate) -> Result<bool> {
    let sources = get_day_sources(pool, date, None).await?;
    Ok(DayShape::of(&sources).is_enough())
}

// ── The catch-up queue ───────────────────────────────────────────────────────

/// How far back automatic catch-up reaches, counted from the day before
/// yesterday. This is a repair path for missed and failed nights, not a backfill
/// tool: a box that imports a year of history should not silently spend a year
/// of best-model calls writing an autobiography nobody asked for — that is an
/// explicit-date decision (`config.date`, the chat tool, the CLI, the setup
/// pass through [`write_day_page`]).
///
/// The horizon alone does not keep imported history out, because an import
/// fills the ninety days before the server existed as well. [`catchup_floor`]
/// does: catch-up starts no earlier than
/// [`DAYS_BEFORE_FIRST_COLLECTION`] days before the server began collecting.
///
/// It was 14. A day that failed every hour for a fortnight then aged out of the
/// window and was never tried again — on the box this was written against, a
/// day with 14 good events sat un-narrated for 16 days that way. Within the
/// window, the ATTEMPT BUDGET below is what bounds retries, not the horizon; the
/// horizon only bounds how old a never-attempted day can be and still be picked
/// up. Ninety days is long enough that every day with evidence is either
/// narrated or loudly parked long before it can fall off the edge.
pub const CATCHUP_HORIZON_DAYS: i64 = 90;

/// How many days before the server's first live collection automatic catch-up
/// may reach. A day before that holds only what was imported, and a person
/// asks for those days to be written, or they stay unwritten.
pub const DAYS_BEFORE_FIRST_COLLECTION: i64 = 14;

/// When this server began collecting the present: the first pairing of a
/// device that collects, else the server's first boot, else now.
///
/// A device collects when its `source_id` names a catalog source (`ios`,
/// `mac`). A viewer (the Tauri shell, a CLI, the local console) has none or
/// the `__device__` sentinel. Revoked collectors count, because they collected
/// while they were paired.
///
/// The signal is when data started ARRIVING, never when it happened: an
/// import carries its rows' own dates, years back, but it arrives after the
/// server exists, so no import can move this earlier. `paired_at` rather than
/// `init_sync_started_at`: older servers never wrote that stamp and wrote it
/// at their first sync after the fix, months late, while `paired_at` is set on
/// every row and a re-pair keeps it. The data tables' own `created_at` says
/// the same thing at the cost of scanning every one of them, every hour.
///
/// With no collecting device, `app_user_profile.created_at` is the server's
/// first boot (the first migration writes the row), which is before any
/// collection at all. Now is the answer for a server that has neither.
pub async fn first_live_collection(pool: &PgPool) -> Result<chrono::DateTime<chrono::Utc>> {
    let at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT COALESCE( \
             (SELECT MIN(paired_at) FROM app_device \
              WHERE source_id IS NOT NULL AND source_id <> '__device__'), \
             (SELECT created_at FROM app_user_profile LIMIT 1), \
             now())",
    )
    .fetch_one(pool)
    .await?;
    Ok(at)
}

/// The earliest day automatic catch-up may offer: the home-timezone date of
/// [`first_live_collection`], less [`DAYS_BEFORE_FIRST_COLLECTION`].
pub async fn catchup_floor(pool: &PgPool) -> Result<NaiveDate> {
    let at = first_live_collection(pool).await?;
    let zone = crate::timezone::home_timezone_or_utc(pool, at.date_naive()).await;
    let first_day = zone
        .parse::<Tz>()
        .map_or_else(|_| at.date_naive(), |tz| at.with_timezone(&tz).date_naive());
    Ok(first_day - chrono::Duration::days(DAYS_BEFORE_FIRST_COLLECTION))
}

/// Automatic attempts a day gets before the queue stops offering it.
///
/// Between attempts the queue waits `2^(n-1)` hours: 1h, 2h, 4h, … 64h — about
/// five days from the first failure to the last retry. A provider outage or a
/// box rebooting through its maintenance hour is long healed by then; a
/// deterministic failure (a model cap the day's dossier does not fit under)
/// costs eight calls instead of one an hour forever, and then the day is PARKED:
/// `narrated_at` stays NULL, the attempt count tells anyone who looks why, and an
/// explicit-date run or a re-cut on new evidence revives it.
pub const MAX_NARRATION_ATTEMPTS: i32 = 8;

/// What makes a day DUE for an AUTOMATIC narration, as SQL over a `wiki_days`
/// row `w` that may not exist. `$1` is the attempt ceiling.
///
/// One definition, cited by the queue ([`catchup_candidates`]) and by the
/// freshest day's own check ([`day_is_due`]). It is shared because the two
/// callers disagreeing is not a style problem: the maintenance hour used to
/// have no due-check at all, so a day the queue had PARKED after eight failures
/// was still run, every night, forever — the ceiling applied to the backlog and
/// not to yesterday.
const DUE_PREDICATE: &str = "w.narrated_at IS NULL \
     AND COALESCE(w.narration_attempts, 0) < $1 \
     AND (w.narration_attempted_at IS NULL \
          OR w.narration_attempted_at \
             + interval '1 hour' * power(2, GREATEST(w.narration_attempts, 1) - 1) <= now())";

/// Days strictly before `before` that are un-narrated and DUE — inside the
/// horizon, on or after [`catchup_floor`], not parked, and past their
/// backoff — oldest first. Pure bookkeeping:
/// this says nothing about whether a day has evidence; [`next_catchup_day`]
/// layers that on. Separated so the SQL can be tested against the real schema
/// without record type fixtures.
///
/// A day with no `wiki_days` row at all is a candidate too (the `generate_series`
/// LEFT JOIN): a night the box slept through never created one, and a queue that
/// only looked at existing rows could never find it.
pub async fn catchup_candidates(pool: &PgPool, before: NaiveDate) -> Result<Vec<NaiveDate>> {
    let end = before - chrono::Duration::days(1);
    let start = (before - chrono::Duration::days(CATCHUP_HORIZON_DAYS)).max(catchup_floor(pool).await?);
    if end < start {
        return Ok(Vec::new());
    }
    let rows: Vec<NaiveDate> = sqlx::query_scalar(&format!(
        "SELECT d::date \
         FROM generate_series($2::date, $3::date, interval '1 day') AS d \
         LEFT JOIN wiki_days w ON w.date = d::date \
         WHERE {DUE_PREDICATE} \
         ORDER BY d ASC"
    ))
    .bind(MAX_NARRATION_ATTEMPTS)
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Is this ONE day due for an automatic narration?
///
/// Same three predicates as the queue, against one date rather than a window —
/// which is the point of `DUE_PREDICATE` being shared. The freshest day is not
/// offered by `catchup_candidates` (it belongs to the maintenance hour), so
/// without this the maintenance hour had no way to ask the question the queue
/// asks of every other day, and answered it by running the chain regardless.
///
/// A day with no `wiki_days` row yet is DUE: every column is NULL, which is
/// exactly the state of a night nobody has looked at.
pub async fn day_is_due(pool: &PgPool, date: NaiveDate) -> Result<bool> {
    let due: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS ( \
             SELECT 1 FROM (SELECT $2::date AS d) g \
             LEFT JOIN wiki_days w ON w.date = g.d \
             WHERE {DUE_PREDICATE} \
         )"
    ))
    .bind(MAX_NARRATION_ATTEMPTS)
    .bind(date)
    .fetch_one(pool)
    .await?;
    Ok(due)
}

/// The oldest due day that has enough raw evidence to be worth a model call.
///
/// Strictly BEFORE `before` (the caller passes yesterday): the freshest day
/// belongs to the maintenance-hour path so its late collector data keeps its
/// settle window. Days older than that are definitively settled and can be fused
/// at any hour.
///
/// Evidence is checked in Rust, per candidate, oldest first, stopping at the first
/// hit — `get_day_sources` is a dozen indexed range queries, cheap enough to run
/// over a ninety-day window every hour, and the alternative (mirroring the
/// record type registry's activation/span sets into SQL) is a second source of
/// truth that would drift. A sparse day is never offered and never counted as an
/// attempt, so if its collectors fill it in later it is simply picked up.
pub async fn next_catchup_day(pool: &PgPool, before: NaiveDate) -> Result<Option<NaiveDate>> {
    for date in catchup_candidates(pool, before).await? {
        if day_has_enough_to_segment(pool, date).await? {
            return Ok(Some(date));
        }
    }
    Ok(None)
}

/// Count one automatic attempt against a day, BEFORE the chain runs for it.
///
/// Before, not after: a run that times out or is killed mid-chain must still
/// count, or the queue offers the same day back next hour exactly as if nothing
/// had happened. Returns the new count so the caller can say when a day is on
/// its last try.
pub async fn record_narration_attempt(pool: &PgPool, date: NaiveDate) -> Result<i32> {
    // Creates the row if a never-attempted day has none yet.
    get_or_create_day(pool, date).await?;
    let n: i32 = sqlx::query_scalar(
        "UPDATE wiki_days \
         SET narration_attempts = narration_attempts + 1, narration_attempted_at = now() \
         WHERE date = $1 \
         RETURNING narration_attempts",
    )
    .bind(date)
    .fetch_one(pool)
    .await?;
    Ok(n)
}

pub async fn segment_day_events(pool: &PgPool, date: NaiveDate) -> Result<u32> {
    // 1. Gather structured sources (calendar, locations, transactions, chats, pages, etc.)
    let sources = get_day_sources(pool, date, None).await?;

    // 2. Compute date boundaries in the day's own zone.
    let day_tz = crate::timezone::day_timezone(pool, date).await?;
    let (start_str, end_str) = day_boundaries_utc(date, Some(&day_tz));
    let is_over = day_over_in(date, &day_tz);
    let timezone: Option<String> = Some(day_tz);

    // 2b. Is this a day that HAPPENED, or a day you wore a watch?
    //
    // The old gate asked whether ANY record type had data — and heart rate counts. So
    // a day whose only record was your pulse passed, and an LLM was asked to
    // narrate it. On a real box, 449 of 533 days hold nothing but passive data.
    // Every one of them was an Opus call away from a confident account of a day
    // nobody lived. That is not a cost bug; it is the same sin as building a day
    // around a broken query: FABRICATION.
    //
    // `is_activation_signal` has been declared on every record type since the
    // beginning and read by nobody — its doc comment describes exactly this. A day
    // needs things you DID (a visit, a call, a meeting, a message) — not a sensor
    // noticing that you exist.
    let shape = DayShape::of(&sources);
    if !shape.is_enough() {
        tracing::info!(
            date = %date,
            did = shape.acted,
            spans = shape.shaped,
            total_sources = sources.len(),
            "not enough of a day to narrate - skipping summary (no LLM call)"
        );
        return Ok(0);
    }

    // Never cut a day that has not happened, in the day's own timezone.
    if !is_over {
        tracing::info!(date = %date, "day is not over in the owner's timezone — nothing to summarise yet");
        return Ok(0);
    }

    // Idempotence — the same guard that let this run repeatedly without harm.
    //
    // Re-segmenting DELETES and re-creates every auto event, and an event's id is
    // content-addressed from its boundaries — so a re-cut mints new ids, strands
    // their index chunks, and throws away their scores. The fingerprint is the
    // day's source set; unchanged means untouched, and we return before spending a
    // best-model call. Checked before building the dossier so a settled day costs
    // nothing.
    let fingerprint = fingerprint_sources(&sources);
    let prior: Option<Option<String>> =
        sqlx::query_scalar("SELECT sources_fingerprint FROM wiki_days WHERE date = $1")
            .bind(date)
            .fetch_optional(pool)
            .await?;
    if prior.flatten().as_deref() == Some(fingerprint.as_str()) {
        tracing::debug!(date = %date, "sources unchanged since last segmentation — nothing to re-cut");
        return Ok(0);
    }

    // 3. Build the dossier — who the owner is, then one compact, time-ordered
    //    feature list from the clean rollups (visits, movement, calendar, sleep,
    //    audio sessions, chats, messages). Messages arrive as bounded per-thread
    //    bursts, never row-by-row — that is what keeps the whole thing bounded
    //    without a blunt total-length truncation.
    let tz_for_display: Option<Tz> = timezone.as_deref().and_then(|s| s.parse().ok());
    let dossier = build_dossier(
        pool,
        date,
        &start_str,
        &end_str,
        timezone.as_deref(),
        tz_for_display.as_ref(),
    )
    .await?;

    // 4. A light recency signal — the last few days' event labels — to disambiguate
    //    an ambiguous stretch. The detective's job is cutting, not remembering, so
    //    this stays small.
    let recent = recent_event_labels(pool, date, tz_for_display.as_ref()).await?;

    let mut prompt = dossier;
    if !recent.is_empty() {
        prompt.push_str("\n\n## Recent days (for disambiguation only)\n");
        prompt.push_str(&recent);
    }

    tracing::info!(
        date = %date,
        prompt_chars = prompt.len(),
        source_count = sources.len(),
        "segmenting day into events (detective)"
    );

    // Standard slot: fusing noisy witnesses into a gapless timeline is adjudication,
    // not extraction — a best-model job, run once nightly on a completed day.
    // The completion helper resolves the slot's DEFAULT, never the profile's
    // pinned chat model — see virtues_api::completion for the ZDR class.
    let raw_response = call_virtues_api(pool, SEGMENT_PROMPT, ModelSlot::Standard, &prompt).await?;

    // An empty parse is a FAILURE, not a day with nothing in it.
    //
    // `store_structured_events` deletes every auto event for the day before
    // inserting, and the fingerprint written below means the day is never
    // re-cut. So one unparseable model response used to erase a day that had
    // fourteen good events, replace it with a single "Unknown" block, and mark
    // the work done — permanently, on a day the owner actually lived. The log
    // said `events = 0`, which reads exactly like a quiet day.
    //
    // Bail before the delete and before the fingerprint, and keep the raw
    // response in the journal so the next run has something to look at. The day
    // stays un-segmented, which is what "we could not read the answer" should
    // look like, and the next scheduled pass tries again.
    let events = match parse_events_salvaging(&raw_response) {
        Some(ev) if !ev.is_empty() => ev,
        _ => {
            // The model's text describes the owner's day, so it goes at WARN.
            // The Feedback dialog sends ERROR lines only, and a crash report
            // sends no message at all.
            tracing::warn!(
                date = %date,
                response = %raw_response.chars().take(2000).collect::<String>(),
                "the model response that could not be parsed"
            );
            tracing::error!(
                date = %date,
                response_chars = raw_response.chars().count(),
                "could not parse any events from the model response — leaving the \
                 day un-segmented rather than erasing it"
            );
            return Err(crate::Error::Other(format!(
                "day {date}: no events could be parsed from the model response"
            )));
        }
    };
    let n = events.len() as u32;

    let day_stub = get_or_create_day(pool, date).await?;
    store_structured_events(pool, &day_stub, date, timezone.as_deref(), &events).await?;

    // Only now is the day settled. The fingerprint used to be written whether or
    // not the store above had succeeded — and the store swallowed its own errors —
    // so a cut whose inserts failed left ZERO events under a fingerprint that said
    // "done", which is a day the catch-up queue could never see again.
    //
    // A successful re-cut also resets the attempt budget: new evidence made a new
    // day of it, and the failures counted against the old cut say nothing about
    // whether this one narrates.
    sqlx::query(
        "UPDATE wiki_days SET sources_fingerprint = $1, \
         start_timezone = COALESCE(start_timezone, $2), \
         narration_attempts = 0 \
         WHERE date = $3",
    )
    .bind(&fingerprint)
    .bind(timezone.as_deref())
    .bind(date)
    .execute(pool)
    .await?;

    tracing::info!(date = %date, events = n, "day segmented");
    Ok(n)
}

/// What a cut of one day did ([`cut_day`], [`recut_day`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recut {
    /// Audio sessions rolled up first, so the dossier reads the day's own.
    pub sessions: u32,
    /// Events the detective cut. Zero when the day has too little to cut, is
    /// not over yet, or has not changed since its last cut, and then no model
    /// was called.
    pub events: u32,
    /// Slivers absorbed and gaps labelled transit after the cut.
    pub gap_ops: u32,
}

/// Re-cut one day's events from scratch: forget its sources fingerprint so
/// segmentation runs even when nothing changed, then [`cut_day`].
pub async fn recut_day(pool: &PgPool, date: NaiveDate) -> Result<Recut> {
    sqlx::query("UPDATE wiki_days SET sources_fingerprint = NULL WHERE date = $1")
        .bind(date)
        .execute(pool)
        .await?;
    cut_day(pool, date).await
}

/// Cut one day's events the way the nightly chain does before its page: roll
/// up its audio, cut it (one Standard call, when the day has enough to cut
/// and its sources changed since the last cut), then settle sleep and gaps.
/// The new events carry no scores; `dayline::rescore_day` gives them theirs.
pub async fn cut_day(pool: &PgPool, date: NaiveDate) -> Result<Recut> {
    let sessions = crate::sessionize::audio::sessionize_day(pool, date).await?;
    let events = segment_day_events(pool, date).await?;
    crate::dayline::sleep::resolve_sleep_events(pool, date).await;
    let gap_ops = crate::dayline::gaps::classify_day_gaps(pool, date).await?;
    Ok(Recut { sessions, events, gap_ops })
}

/// The days from `from` to `to`, both included, oldest first: the order a
/// backlog is re-cut and scored in, because each day's novelty is measured
/// against the days before it.
pub fn days_between(from: NaiveDate, to: NaiveDate) -> Result<Vec<NaiveDate>> {
    if to < from {
        return Err(crate::Error::InvalidInput(format!("{to} is before {from}")));
    }
    Ok(from.iter_days().take_while(|d| *d <= to).collect())
}

/// What the day's sources looked like, so we can tell whether anything changed.
///
/// Count and latest timestamp per source type — enough to notice a new visit, a
/// new transcript, another hour of messages; cheap enough to compute every hour.
fn fingerprint_sources(sources: &[DaySource]) -> String {
    use std::collections::BTreeMap;
    let mut by_type: BTreeMap<&str, (usize, i64)> = BTreeMap::new();
    for s in sources {
        let e = by_type.entry(s.source_type.as_str()).or_insert((0, 0));
        e.0 += 1;
        e.1 = e.1.max(s.timestamp.timestamp());
    }
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    for (k, (n, ts)) in by_type {
        sha2::Digest::update(&mut h, format!("{k}:{n}:{ts};").as_bytes());
    }
    format!("{:x}", sha2::Digest::finalize(h))
}

// ── One writer per day ───────────────────────────────────────────────────────

/// The first half of every day-write advisory lock key: ASCII "dayw". The
/// two-int key space (`pg_try_advisory_lock(int4, int4)`) is apart from the
/// one-bigint space the indexer and `sqlx migrate` lock in, so a day cannot
/// collide with either.
const DAY_WRITE_LOCK_CLASS: i32 = 0x6461_7977;

/// Proof that this process is the one writing a day's page: a session
/// advisory lock, keyed on the date, on a connection of its own.
///
/// Both writers take it, the nightly narration and the owner's Rewrite this
/// page, so a day costs one set of model calls at a time. It saves money, not
/// pages: the guards in [`save_day_article`] and the staleness check in
/// `YjsState::replace_text` keep either writer from overwriting the other on
/// their own, and stay.
///
/// A session lock on a connection taken OUT of the pool. A write holds it
/// across three model calls of up to 300 s each, which is too long to pin one
/// of the core pool's five connections inside a transaction; and a session
/// lock on a connection that went back to the pool would stay with whoever
/// got that connection next. Dropping this closes the connection, which
/// releases the lock on every exit path, a panic or a killed skill included
/// (the indexer's single-flight guard does the same).
pub struct DayWriteLock(sqlx::PgConnection);

impl DayWriteLock {
    /// Let the day go now and close the connection cleanly. Dropping the lock
    /// releases it too, by closing the connection without a goodbye.
    pub async fn release(mut self) {
        if let Err(e) = sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(&mut self.0)
            .await
        {
            tracing::debug!(error = %e, "could not unlock the day; closing the connection releases it");
        }
        if let Err(e) = sqlx::Connection::close(self.0).await {
            tracing::debug!(error = %e, "the day lock's connection did not close cleanly");
        }
    }
}

/// Take `date` for writing, or `None` when another writer has it.
pub async fn try_lock_day(pool: &PgPool, date: NaiveDate) -> Result<Option<DayWriteLock>> {
    let mut conn = pool.acquire().await?.detach();
    let taken: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1::int4, $2::int4)")
        .bind(DAY_WRITE_LOCK_CLASS)
        .bind(date.num_days_from_ce())
        .fetch_one(&mut conn)
        .await?;
    if taken {
        return Ok(Some(DayWriteLock(conn)));
    }
    if let Err(e) = sqlx::Connection::close(conn).await {
        tracing::debug!(error = %e, "the refused day lock's connection did not close cleanly");
    }
    Ok(None)
}

// ── Writing the day's page ───────────────────────────────────────────────────

/// What [`narrate_day`] did.
#[derive(Debug)]
pub enum NarrateOutcome {
    /// The page is the new draft.
    Written(WikiDay),
    /// The day already has its page. Narration writes a day once; the
    /// owner's Rewrite this page ([`rewrite_day_page`]) writes it again.
    AlreadyWritten,
    /// The day is not over where it was lived.
    NotOver,
    /// Too little of the day to write from. No model call was made.
    NotEnough,
    /// The day has a page narration may not write over: [`SaveOutcome`]'s
    /// `KeptNever`, `KeptYourEdits` or `KeptOpened`. Or the owner removed the
    /// day's page (`KeptRemoved`).
    Kept(SaveOutcome),
    /// Another writer holds the day right now. Nothing was stamped, so the
    /// queue offers it again.
    Busy,
    /// The writer came back with nothing. Not stamped, so the queue retries
    /// within the day's attempt budget.
    Empty,
}

impl NarrateOutcome {
    /// One word for a run's summary line.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Written(_) => "written",
            Self::AlreadyWritten => "already_written",
            Self::NotOver => "not_over",
            Self::NotEnough => "not_enough",
            Self::Kept(kept) => kept.label(),
            Self::Busy => "busy",
            Self::Empty => "empty",
        }
    }
}

/// NIGHTLY. Write the day's page, once.
///
/// Reads the day itself, not the segmenter's summaries of it: the writer, its
/// check and the markdown it produces live in [`crate::api::day_article`].
/// Segmentation still runs first and still owns the timeline; the article no
/// longer stands on it.
///
/// In this order, so that every refusal costs no model call: the day's lock
/// ([`try_lock_day`]; held elsewhere is `Busy` and stamps nothing), then
/// whether its owner removed the day's page, then `narrated_at`, then whether the day is over, then whether its existing
/// page is one narration may write over. `narrated_at` is stamped when the
/// page is written (in the write's own transaction, `save_day_article`) and
/// when it is kept (the day has its page either way, and Rewrite this page is
/// the way to write it again), never for `NotEnough`, `Empty` or `Busy`,
/// which the queue offers again.
pub async fn narrate_day(pool: &PgPool, date: NaiveDate) -> Result<NarrateOutcome> {
    let Some(lock) = try_lock_day(pool, date).await? else {
        tracing::info!(date = %date, "another writer holds this day - leaving it to them");
        return Ok(NarrateOutcome::Busy);
    };

    // Everything below runs holding the lock; it is released on the way out,
    // and closing its connection releases it on any other exit.
    let outcome: Result<NarrateOutcome> = async {
        // ALREADY WRITTEN. Nothing clears `narrated_at`: a day is narrated
        // once, and written again only when the owner asks. Read under the
        // lock, so a rewrite that finished a moment ago is seen. `WikiDay`
        // does not carry it, so read it directly rather than widening a
        // struct that a dozen surfaces deserialize.
        let row: Option<(String, Option<chrono::DateTime<chrono::Utc>>, bool)> = sqlx::query_as(
            "SELECT id, narrated_at, page_removed_at IS NOT NULL FROM wiki_days WHERE date = $1",
        )
        .bind(date)
        .fetch_optional(pool)
        .await?;
        // REMOVED BY ITS OWNER. Asked before `narrated_at`, which a re-cut on
        // new evidence clears: the marker is what keeps the page from being
        // written again, also after the trash has purged it and no article
        // row is left to say so. Stamped, so the queue stops offering the day.
        if row.as_ref().is_some_and(|(_, _, removed)| *removed) {
            stamp_narrated(pool, date).await?;
            return Ok(NarrateOutcome::Kept(SaveOutcome::KeptRemoved));
        }
        if row.as_ref().is_some_and(|(_, at, _)| at.is_some()) {
            tracing::debug!(date = %date, "already narrated");
            return Ok(NarrateOutcome::AlreadyWritten);
        }

        let day_tz = crate::timezone::day_timezone(pool, date).await?;
        if !day_over_in(date, &day_tz) {
            tracing::info!(date = %date, "day is not over in its own timezone - nothing to write yet");
            return Ok(NarrateOutcome::NotOver);
        }

        // The same guards `save_day_article` applies, asked first, so a page
        // narration would refuse costs nothing to refuse.
        if let Some((day_id, _, _)) = &row {
            if let Some(kept) = kept_by(pool, day_id).await? {
                stamp_narrated(pool, date).await?;
                return Ok(NarrateOutcome::Kept(kept));
            }
        }

        let tz: Option<Tz> = day_tz.parse().ok();
        let (start_str, end_str) = day_boundaries_utc(date, Some(&day_tz));

        let Some(diary) =
            crate::api::day_article::write_day(pool, date, tz.as_ref(), &start_str, &end_str)
                .await?
        else {
            return Ok(NarrateOutcome::NotEnough);
        };

        // The only field narration has ever really set. `epigraph` and
        // `data_quality` went with the prompt that forbids them, and
        // `last_edited_by` was a freeze flag that no longer decides anything —
        // the article is edited, and its history says who wrote each version.
        let day = crate::api::wiki_days::get_or_create_day(pool, date).await?;
        sqlx::query("UPDATE wiki_days SET start_timezone = $1, updated_at = now() WHERE id = $2")
            .bind(&day_tz)
            .bind(&day.id)
            .execute(pool)
            .await?;

        match save_day_article(pool, &day.id, date, &diary).await? {
            SaveOutcome::Empty => Ok(NarrateOutcome::Empty),
            // Stamped by the save, in the write's own transaction.
            SaveOutcome::Created | SaveOutcome::Replaced => {
                // Re-fetch: `day` was read before the article landed, so its
                // `article` field predates the write — returning it as-is
                // showed callers (the CLI, the API response) yesterday's prose
                // under a "narrated" banner.
                let day = crate::api::wiki_days::get_or_create_day(pool, date).await?;
                Ok(NarrateOutcome::Written(day))
            }
            kept => {
                stamp_narrated(pool, date).await?;
                Ok(NarrateOutcome::Kept(kept))
            }
        }
    }
    .await;
    lock.release().await;
    outcome
}

/// Write one finished day's page because a caller named the date. The setup
/// pass uses it for the last 14 finished days.
///
/// It writes the page only. A written page stamps `narrated_at`, and the
/// catch-up queue never offers a stamped day again, so a caller that wants
/// the day's timeline cuts and scores it first ([`cut_day`], then
/// `dayline::rescore_day`), as the nightly chain does.
///
/// It is [`narrate_day`] by explicit date: the same lock, guards, writer and
/// outcomes. Like every explicit date it does not ask the catch-up queue's
/// [`DayShape`] question, which is whether the day can be cut into events.
/// The page asks only whether the day has substance (`has_substance` in
/// [`crate::api::day_article`]): a day without it comes back `NotEnough`,
/// with no model call and no stamp. It counts no attempt against the day,
/// because the attempt budget belongs to the queue.
///
/// It has one guard of its own. A day that already has a page comes back
/// `AlreadyWritten` and is left as it is, including the one page narration
/// would replace: an unopened draft on a day whose `narrated_at` is unset,
/// which is what an older server's page can look like.
///
/// Its model calls land in `app_ai_calls` under
/// [`crate::api::day_article::AI_FEATURES`], the features the nightly page
/// records too.
pub async fn write_day_page(pool: &PgPool, date: NaiveDate) -> Result<NarrateOutcome> {
    if day_page(pool, date).await?.is_some() {
        tracing::debug!(date = %date, "the day already has a page - leaving it");
        return Ok(NarrateOutcome::AlreadyWritten);
    }
    narrate_day(pool, date).await
}

async fn stamp_narrated<'e>(executor: impl sqlx::PgExecutor<'e>, date: NaiveDate) -> Result<()> {
    sqlx::query("UPDATE wiki_days SET narrated_at = now() WHERE date = $1")
        .bind(date)
        .execute(executor)
        .await?;
    Ok(())
}

/// What [`save_day_article`] did with a draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The day had no page; this is its first.
    Created,
    /// The page held only a previous draft, and now holds this one.
    Replaced,
    /// The owner turned the page's upkeep off.
    KeptNever,
    /// Someone has written in the page (`last_human_edit_at`).
    KeptYourEdits,
    /// The page has been opened in the editor, so it has a CRDT that a write
    /// through the pool would fork.
    KeptOpened,
    /// The owner removed the day's page (`wiki_days.page_removed_at`).
    KeptRemoved,
    /// The draft was empty, so nothing was saved.
    Empty,
}

impl SaveOutcome {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Replaced => "replaced",
            Self::KeptNever => "kept_never",
            Self::KeptYourEdits => "kept_your_edits",
            Self::KeptOpened => "kept_opened",
            Self::KeptRemoved => "kept_removed",
            Self::Empty => "empty",
        }
    }
}

/// Why narration must leave the day's existing page alone, or `None` when
/// it may write (including when the day has no page yet).
async fn kept_by(pool: &PgPool, day_id: &str) -> Result<Option<SaveOutcome>> {
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT a.maintenance, a.last_human_edit_at IS NOT NULL, p.yjs_state IS NOT NULL \
         FROM wiki_articles a \
         JOIN app_pages p ON p.id = a.page_id \
         WHERE a.subject_type = 'day' AND a.subject_id = $1",
    )
    .bind(day_id)
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        None => None,
        Some((maintenance, _, _)) if maintenance == "never" => Some(SaveOutcome::KeptNever),
        Some((_, true, _)) => Some(SaveOutcome::KeptYourEdits),
        Some((_, _, true)) => Some(SaveOutcome::KeptOpened),
        Some(_) => None,
    })
}

/// Land the narration in the day's article page — the one prose store.
///
/// **Narration is a FIRST DRAFT, written through the pool, and that is only
/// safe on a page nobody has written in and nobody has opened.** It replaces
/// the whole of `content`, so it leaves alone:
///
/// - a page whose upkeep the owner turned off (`maintenance = 'never'`);
/// - a page someone has written in. `last_human_edit_at` is stamped on every
///   editor update that changes the text and on every version put back, and
///   a day carrying one is never re-drafted: the alternative loses the
///   owner's own words, and only later evidence is recoverable;
/// - a page whose live document the server has built (`yjs_state IS NOT
///   NULL`): an open tab's first sync, a read of the page, a machine write,
///   or its move to blocks at that first build. Its text lives in a CRDT
///   that open tabs and each browser's IndexedDB copy share. A pool write has
///   to null `yjs_state` so the server reseeds, and a reseeded doc is a new
///   lineage: an open tab saves its old doc back over it, and an IndexedDB
///   copy merges in as a second copy of the text. The owner's Rewrite this
///   page ([`rewrite_day_page`]) is the write that goes through the CRDT.
///
/// So the write itself is `WHERE yjs_state IS NULL AND format = 'markdown'`,
/// which also settles a page opened between the check and the write (a block
/// page always has its document, so the format is a second guard on the
/// same fact). A kept page is not retried: the day has its page, and
/// `narrate_day` stamps it.
///
/// What it writes is recorded as the edition (`machine_text`), as every
/// first-draft writer does, so a later difference between the page and that
/// text says somebody changed it.
///
/// A page it writes (`Created`, `Replaced`) lands in one transaction with
/// its edition and the day's `narrated_at` stamp. Apart, a failure after the
/// write would leave a written page that nothing records: the next run would
/// pay for the day again, and a page whose edition is stale reads as holding
/// the owner's edits.
async fn save_day_article(
    pool: &PgPool,
    day_id: &str,
    date: NaiveDate,
    prose: &str,
) -> Result<SaveOutcome> {
    if prose.trim().is_empty() {
        return Ok(SaveOutcome::Empty);
    }

    let existing = crate::api::wiki_articles::get_article(pool, "day", day_id).await?;
    let Some(article) = existing else {
        // Title matches 0083's backfill: "3 March 2026". `%-d` drops the
        // zero-padding, as `FMDD` did in the migration's to_char. A day
        // article is maintained from birth, which is the column's DEFAULT.
        let title = date.format("%-d %B %Y").to_string();
        let mut tx = pool.begin().await?;
        let created =
            crate::api::wiki_articles::create_article_in(&mut tx, "day", day_id, &title, prose)
                .await?;
        crate::api::wiki_maintainer::record_edition(&mut *tx, &created.id, prose).await?;
        stamp_narrated(&mut *tx, date).await?;
        tx.commit().await?;
        return Ok(SaveOutcome::Created);
    };

    if let Some(kept) = kept_by(pool, day_id).await? {
        tracing::info!(
            date = %date,
            page_id = %article.page_id,
            kept = kept.label(),
            "narration leaves this day's page as it is"
        );
        return Ok(kept);
    }

    let mut tx = pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE app_pages SET content = $1, updated_at = now() \
         WHERE id = $2 AND yjs_state IS NULL AND format = 'markdown'",
    )
    .bind(prose)
    .bind(&article.page_id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        tracing::info!(
            date = %date,
            page_id = %article.page_id,
            "this day's page was opened while it was being written - leaving it"
        );
        return Ok(SaveOutcome::KeptOpened);
    }
    crate::api::wiki_maintainer::record_edition(&mut *tx, &article.id, prose).await?;
    stamp_narrated(&mut *tx, date).await?;
    tx.commit().await?;
    Ok(SaveOutcome::Replaced)
}

// ── Rewrite this page ────────────────────────────────────────────────────────

/// How long a rewrite's writer (`day_article::write_day`) may take to come
/// back with a draft. Its three model calls at their 300 s ceiling come to
/// fifteen minutes; a writer that retries an empty answer can take longer,
/// and one still going at twenty is given up on, with the page as it was.
///
/// It covers the writer only. Once a draft exists, the write to the page runs
/// to the end: stopped partway, the page could be changed in memory and in
/// open editors yet not saved, versioned or recorded.
pub const REWRITE_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(20 * 60);

/// A day's page, as the owner's rewrite needs it.
#[derive(Debug, Clone)]
pub struct DayPage {
    pub date: NaiveDate,
    pub day_id: String,
    pub article_id: String,
    pub page_id: String,
    /// The page may hold the owner's own words: they edited it or put a
    /// version back (`last_human_edit_at`), they turned its upkeep off, or
    /// its text is no longer what the server last wrote (`machine_text`). A
    /// rewrite replaces those only with their consent.
    ///
    /// A page that holds blocks is compared with its edition as this server
    /// writes both (`block_move::as_compared`), so an export that changed
    /// how it writes an escape is no edit of theirs.
    ///
    /// A page with no `machine_text` was written before narration recorded
    /// its edition, so its text cannot be compared. If it has any version
    /// besides a restore point (which only keeps what the page said before a
    /// machine changed it, the first draft included) or one of its move to
    /// blocks, a chat edit, a version put back or a browser save has touched
    /// it, and none of those is sure to have left a stamp, so it counts.
    /// Asking when there was nothing to replace costs one line in the
    /// confirm; not asking costs the owner's change.
    pub has_your_edits: bool,
}

/// The day's page, or `None` when the day has none.
pub async fn day_page(pool: &PgPool, date: NaiveDate) -> Result<Option<DayPage>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        day_id: String,
        article_id: String,
        page_id: String,
        content: String,
        format: String,
        machine_text: Option<String>,
        stamped: bool,
        never: bool,
        versioned: bool,
    }
    let row: Option<Row> = sqlx::query_as(
        "SELECT d.id AS day_id, a.id AS article_id, a.page_id, p.content, p.format, a.machine_text, \
                a.last_human_edit_at IS NOT NULL AS stamped, \
                a.maintenance = 'never' AS never, \
                EXISTS (SELECT 1 FROM app_page_versions v \
                        WHERE v.page_id = a.page_id \
                          AND NOT (v.created_by = 'auto' \
                                   AND COALESCE(v.description = ANY($2::text[]), false))) AS versioned \
         FROM wiki_days d \
         JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = d.id \
         JOIN app_pages p ON p.id = a.page_id \
         WHERE d.date = $1 AND p.deleted_at IS NULL",
    )
    .bind(date)
    .bind(vec![
        crate::api::pages::RESTORE_POINT,
        crate::api::pages::BEFORE_BLOCKS,
        crate::api::page_convert::MOVED_TO_BLOCKS,
    ])
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let format = crate::api::pages::PageFormat::try_from(row.format).map_err(crate::Error::Other)?;
    let edited = match row.machine_text.as_deref() {
        Some(edition) => !crate::api::block_move::reads_the_same(format, true, &row.content, edition).await,
        None => row.versioned,
    };
    Ok(Some(DayPage {
        date,
        day_id: row.day_id,
        article_id: row.article_id,
        page_id: row.page_id,
        has_your_edits: row.stamped || row.never || edited,
    }))
}

/// How a Write it again ended ([`write_removed_day_again`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteAgain {
    /// The day has a new page, and is no longer marked removed.
    Written,
    /// The day's page was not removed, so there is nothing to write again.
    NotRemoved,
    NotOver,
    /// Too little of the day to write from. No model call was made.
    NotEnough,
    /// The writer came back with nothing.
    Empty,
    /// Another writer holds the day.
    Busy,
}

impl WriteAgain {
    /// The code the day view keys its copy on.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Written => "written",
            Self::NotRemoved => "not_removed",
            Self::NotOver => "not_over",
            Self::NotEnough => "not_enough",
            Self::Empty => "empty",
            Self::Busy => "busy",
        }
    }
}

/// Whether the owner removed this day's page and has not undone it.
pub async fn day_page_is_removed(pool: &PgPool, date: NaiveDate) -> Result<bool> {
    let removed: Option<bool> =
        sqlx::query_scalar("SELECT page_removed_at IS NOT NULL FROM wiki_days WHERE date = $1")
            .bind(date)
            .fetch_optional(pool)
            .await?;
    // No row: a day the server has never opened has no page to remove.
    Ok(removed == Some(true))
}

/// Write it again: the owner removed this day's page and now wants one.
///
/// The draft is written first. Every outcome but `Written` leaves the day as
/// it was: still marked removed, with the removed page still in the trash
/// where Put it back can reach it. Only with a draft in hand is the removed
/// page purged (a day has one article page, with an id fixed by the day, so
/// the new page cannot exist beside the old one), the new page saved, and
/// the marker cleared.
pub async fn write_removed_day_again(pool: &PgPool, date: NaiveDate) -> Result<WriteAgain> {
    let Some(lock) = try_lock_day(pool, date).await? else {
        return Ok(WriteAgain::Busy);
    };
    let outcome: Result<WriteAgain> = async {
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT d.id, a.page_id FROM wiki_days d \
             LEFT JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = d.id \
             WHERE d.date = $1 AND d.page_removed_at IS NOT NULL",
        )
        .bind(date)
        .fetch_optional(pool)
        .await?;
        let Some((day_id, page_id)) = row else {
            return Ok(WriteAgain::NotRemoved);
        };
        let day_tz = crate::timezone::day_timezone(pool, date).await?;
        if !day_over_in(date, &day_tz) {
            return Ok(WriteAgain::NotOver);
        }
        let tz: Option<Tz> = day_tz.parse().ok();
        let (start_str, end_str) = day_boundaries_utc(date, Some(&day_tz));
        let Some(draft) =
            crate::api::day_article::write_day(pool, date, tz.as_ref(), &start_str, &end_str).await?
        else {
            return Ok(WriteAgain::NotEnough);
        };
        if draft.trim().is_empty() {
            return Ok(WriteAgain::Empty);
        }

        if let Some(page_id) = page_id {
            crate::api::trash::purge_trashed(pool, crate::api::trash::TrashKind::Page, &page_id).await?;
        }
        save_day_article(pool, &day_id, date, &draft).await?;
        sqlx::query(
            "UPDATE wiki_days SET page_removed_at = NULL, start_timezone = $2, \
                    narration_attempts = 0, narration_attempted_at = NULL, updated_at = now() \
             WHERE id = $1",
        )
        .bind(&day_id)
        .bind(&day_tz)
        .execute(pool)
        .await?;
        Ok(WriteAgain::Written)
    }
    .await;
    lock.release().await;
    outcome
}

/// Where each day's Write it again stands, in this server's memory: `None`
/// while it runs, then the code it ended with (`WriteAgain::code`, or
/// `failed`). The writer takes minutes and outlives its request, so the day
/// view asks here how it went. A restart forgets it, and the day then reads
/// as it is: still removed, or with its new page.
static WRITE_AGAIN: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<NaiveDate, Option<&'static str>>>,
> = std::sync::LazyLock::new(Default::default);

/// Mark a day's Write it again as running. `false` when one already is.
pub fn write_again_begin(date: NaiveDate) -> bool {
    let mut runs = WRITE_AGAIN.lock().unwrap_or_else(|e| e.into_inner());
    if runs.get(&date) == Some(&None) {
        return false;
    }
    runs.insert(date, None);
    true
}

/// Record how a day's Write it again ended.
pub fn write_again_end(date: NaiveDate, code: &'static str) {
    WRITE_AGAIN.lock().unwrap_or_else(|e| e.into_inner()).insert(date, Some(code));
}

/// `None` when this server has run none for the day, `Some(None)` while one
/// runs, `Some(Some(code))` once it ended.
pub fn write_again_state(date: NaiveDate) -> Option<Option<&'static str>> {
    WRITE_AGAIN.lock().unwrap_or_else(|e| e.into_inner()).get(&date).copied()
}

/// What [`rewrite_day_page`] did. Every outcome but `Rewritten` and
/// `NotSaved` leaves the page exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewriteOutcome {
    /// The page is the new draft. `before_version` holds the page as it was,
    /// so putting it back undoes the rewrite; `after_version` is the version
    /// the rewrite cut, `None` when cutting it failed.
    Rewritten {
        before_version: i64,
        after_version: Option<i64>,
    },
    NotOver,
    NoPage,
    /// The page holds a suggestion its owner has not accepted or rejected
    /// yet. A rewrite from the record would decide it, and the decision is
    /// theirs, so it waits until they make it.
    SuggestionPending,
    /// The page may hold the owner's words and they did not say to replace
    /// them.
    NeedsConsent,
    NotEnough,
    /// The new draft lacks an Abstract, or what the page it would replace
    /// has under one (`is_whole_page`).
    ThinDraft,
    /// The page changed while the server was writing.
    EditedWhileWriting,
    /// The new page is in the editor's doc and went out to open editors, but
    /// saving it failed; the save queue retries it. Its version and its
    /// edition are recorded as for `Rewritten`.
    NotSaved,
    /// Billing refused a model call.
    Billing,
    Failed(String),
}

impl RewriteOutcome {
    /// The code the page keys its copy on; `None` for a rewrite that landed.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::Rewritten { .. } => None,
            Self::NotOver => Some("not_over"),
            Self::NoPage => Some("no_page"),
            Self::SuggestionPending => Some("pending_suggestion"),
            Self::NeedsConsent => Some("needs_consent"),
            Self::NotEnough => Some("not_enough"),
            Self::ThinDraft => Some("thin_draft"),
            Self::EditedWhileWriting => Some("edited_while_writing"),
            Self::NotSaved => Some("not_saved"),
            Self::Billing => Some("billing"),
            Self::Failed(_) => Some("failed"),
        }
    }
}

/// Whether the day's page holds a suggestion its owner has not accepted or
/// rejected yet (text under a proposal mark). A rewrite is a new draft from
/// the record, which never carries the page's suggestions back, so the
/// write would decide each one and is refused (`TextWriteError::SuggestionKept`):
/// this is asked before the writer runs, so the refusal costs no model call.
/// On a markdown page a suggestion is CriticMarkup in its text, written over
/// as the rest of the text is.
pub async fn holds_pending_suggestion(yjs: &crate::server::yjs::YjsState, page_id: &str) -> Result<bool> {
    match yjs.read_tree(page_id).await {
        Ok(tree) => Ok(tree.iter().any(virtues_document::diff::holds_suggestion)),
        Err(crate::server::yjs::TreeError::NotTree) => Ok(false),
        Err(e) => Err(crate::Error::Other(format!("could not read the page: {e}"))),
    }
}

/// The owner's Rewrite this page: write a past day's page again, through the
/// CRDT, with the page as it was kept first.
///
/// The one door that writes a day that already has its page. It needs the
/// day's lock (the type says so: the caller took it before answering the
/// page, so a second request is refused there rather than here), reads the
/// day the way [`narrate_day`] does, and writes through `yjs`, which must be
/// the server's own `YjsState`, the one open editors are connected to: a
/// write anywhere else would miss them, and their next save would put the
/// old page back.
///
/// It re-reads nothing it does not need to: no segmentation, no scoring, and
/// the day's window is the one narration locked (`start_timezone`).
///
/// A rewrite restamps `narrated_at`, which, with the wiki editor on, earns
/// the enclosing year and chapter one revision each at their next interval
/// (their evidence fingerprints include `max(narrated_at)`).
pub async fn rewrite_day_page(
    pool: &PgPool,
    yjs: &crate::server::yjs::YjsState,
    date: NaiveDate,
    replace_edits: bool,
    lock: DayWriteLock,
) -> RewriteOutcome {
    let outcome: Result<RewriteOutcome> = async {
        let day_tz = crate::timezone::day_timezone(pool, date).await?;
        if !day_over_in(date, &day_tz) {
            return Ok(RewriteOutcome::NotOver);
        }
        let Some(page) = day_page(pool, date).await? else {
            return Ok(RewriteOutcome::NoPage);
        };
        if holds_pending_suggestion(yjs, &page.page_id).await? {
            return Ok(RewriteOutcome::SuggestionPending);
        }
        if page.has_your_edits && !replace_edits {
            return Ok(RewriteOutcome::NeedsConsent);
        }

        let before = yjs
            .read_text(&page.page_id)
            .await
            .map_err(|e| crate::Error::Other(format!("could not read the page: {e}")))?;

        let tz: Option<Tz> = day_tz.parse().ok();
        let (start_str, end_str) = day_boundaries_utc(date, Some(&day_tz));
        let draft = match draft_within(
            REWRITE_TIME_LIMIT,
            crate::api::day_article::write_day(pool, date, tz.as_ref(), &start_str, &end_str),
        )
        .await
        {
            Ok(draft) => draft,
            Err(ended) => return Ok(ended),
        };

        // No time limit from here on (see `REWRITE_TIME_LIMIT`).
        Ok(apply_day_rewrite(pool, yjs, &page, &day_tz, &before, &draft, page.has_your_edits).await)
    }
    .await;
    lock.release().await;
    outcome.unwrap_or_else(|e: crate::Error| RewriteOutcome::Failed(e.to_string()))
}

/// The writer's half of a rewrite: its draft, or how the rewrite ends without
/// one. `limit` bounds this half only (see `REWRITE_TIME_LIMIT`).
async fn draft_within(
    limit: std::time::Duration,
    write: impl std::future::Future<Output = Result<Option<String>>>,
) -> std::result::Result<String, RewriteOutcome> {
    match tokio::time::timeout(limit, write).await {
        Ok(Ok(Some(draft))) => Ok(draft),
        Ok(Ok(None)) => Err(RewriteOutcome::NotEnough),
        Ok(Err(e)) if crate::virtues_api::client::is_payment_refusal(&e) => {
            tracing::warn!(error = %e, "billing stopped the rewrite");
            Err(RewriteOutcome::Billing)
        }
        Ok(Err(e)) => Err(RewriteOutcome::Failed(e.to_string())),
        Err(_) => Err(RewriteOutcome::Failed(format!(
            "the writer had no draft after {limit:?}, so the rewrite stopped"
        ))),
    }
}

/// The version description a rewrite's own version carries.
fn rewrite_description(before: &str, after: &str) -> String {
    format!(
        "rewrote the day's page at your request — {}",
        crate::api::wiki_maintainer::change_line(before, after)
    )
}

/// Whether a draft can replace the page `before`: an Abstract (the first
/// paragraph, as [`crate::api::day_memory::abstract_of`] and the app both read
/// it) and something under it. The writer's check drops every sentence it did
/// not keep, and `render` every heading left with nothing under it, so a draft
/// can come back as an Abstract alone, or nearly empty.
///
/// What counts as "something under it" depends on the page being replaced. A
/// page with sections needs a draft with a section. A short page is an
/// Abstract and one paragraph with no heading, so a draft of that shape
/// replaces it: without this a short page could never be rewritten.
fn is_whole_page(draft: &str, before: &str) -> bool {
    let lede = crate::api::day_memory::abstract_of(draft);
    let has_abstract =
        !lede.is_empty() && !lede.starts_with('#') && !lede.starts_with('|') && !lede.starts_with("[^");
    has_abstract && (has_section(draft) || (!has_section(before) && has_paragraph_under_abstract(draft)))
}

fn has_section(page: &str) -> bool {
    page.lines().any(|l| l.starts_with("## "))
}

/// Whether prose follows the Abstract: a paragraph that is not a heading, a
/// table or a footnote's definition.
fn has_paragraph_under_abstract(page: &str) -> bool {
    page.split("\n\n").skip(1).map(str::trim).any(|p| {
        !p.is_empty() && !p.starts_with('#') && !p.starts_with('|') && !p.starts_with("[^")
    })
}

/// Everything a rewrite does once it has a draft: no model call, so a test
/// can hand it the draft.
///
/// `before` is the text the rewrite read before it started writing, and
/// `had_your_edits` whether the page carried the owner's edits then (a
/// rewrite that went ahead with them had their consent). In order:
///
/// 1. A thin draft is refused. The page's picture figures are carried into
///    the draft (`day_picture::carry_pictures`); everything below sees that.
/// 2. The page is read again. If it moved, or the owner's edits appeared
///    while the server was writing, nothing is cut and nothing changes.
/// 3. The page as it is now is kept (`pages::cut_restore_point`). If that
///    cannot be saved, nothing changes: a rewrite nobody can undo is not one
///    to make.
/// 4. The draft replaces the page by line, refused if the page moved since 2,
///    or if it would decide a suggestion the owner has not accepted or
///    rejected yet (`SuggestionPending`). A draft that is on the page but
///    could not be saved yet (`NotSaved`) is a rewrite made: 5 and 6 still
///    run, and the save queue lands it.
/// 5. The rewrite's own version is cut from what the write left, credited
///    to the server (`'ai'`).
/// 6. The edition is recorded, the owner's edit stamp cleared unless a newer
///    edit landed after the write, and the day restamped, together.
///
/// Upkeep (`maintenance`) is not changed: a rewrite asked for once is not a
/// decision about every night after.
pub async fn apply_day_rewrite(
    pool: &PgPool,
    yjs: &crate::server::yjs::YjsState,
    page: &DayPage,
    day_tz: &str,
    before: &str,
    draft: &str,
    had_your_edits: bool,
) -> RewriteOutcome {
    use crate::server::yjs::TextWriteError;

    if !is_whole_page(draft, before) {
        tracing::warn!(date = %page.date, chars = draft.len(), "the rewrite's draft is too thin to replace the page");
        return RewriteOutcome::ThinDraft;
    }
    // A draft that leaves out the page's painted picture gets it back, so a
    // rewrite never costs the page its cover.
    let carried = crate::api::day_picture::carry_pictures(before, draft);
    let draft = carried.as_str();

    let _turn = yjs.write_turn(&page.page_id).await;
    let live = match yjs.read_text(&page.page_id).await {
        Ok(text) => text,
        Err(e) => return RewriteOutcome::Failed(format!("could not read the page: {e}")),
    };
    if live != before {
        return RewriteOutcome::EditedWhileWriting;
    }
    if !had_your_edits {
        match day_page(pool, page.date).await {
            Ok(Some(now)) if now.has_your_edits => return RewriteOutcome::EditedWhileWriting,
            Ok(Some(_)) => {}
            Ok(None) => return RewriteOutcome::NoPage,
            Err(e) => return RewriteOutcome::Failed(e.to_string()),
        }
    }

    let before_version = match crate::api::pages::cut_restore_point(pool, yjs, &page.page_id).await {
        Ok(kept) => kept.version_number,
        Err(e) => {
            tracing::error!(date = %page.date, error = %e, "could not keep the page before rewriting it - leaving it as it is");
            return RewriteOutcome::Failed(format!("could not keep the page before rewriting it: {e}"));
        }
    };

    // The database's clock, the one `last_human_edit_at` is stamped by: an
    // edit stamped after this landed on the new page and is kept.
    let applied_at: chrono::DateTime<chrono::Utc> =
        match sqlx::query_scalar("SELECT clock_timestamp()").fetch_one(pool).await {
            Ok(t) => t,
            Err(e) => return RewriteOutcome::Failed(e.to_string()),
        };

    let (written, saved) = match yjs.replace_text(&page.page_id, before, draft).await {
        Ok(written) => (written, true),
        Err(TextWriteError::Stale) => return RewriteOutcome::EditedWhileWriting,
        // The doc holds exactly the draft, the save queue has its state, and
        // the doc stays the page's until that save lands, so the version and
        // the edition below record what the page will hold.
        Err(TextWriteError::NotSaved { written, error }) => {
            tracing::error!(date = %page.date, error = %error, "the rewrite is on the page but not saved yet");
            (written, false)
        }
        Err(TextWriteError::SuggestionKept) => return RewriteOutcome::SuggestionPending,
        Err(TextWriteError::Other(e)) => return RewriteOutcome::Failed(e),
    };
    let applied = written.text.as_str();

    // From here the page has changed, so nothing below may report that it
    // did not: a failure costs History its entry or the metadata its update,
    // and is logged.
    let after_version = crate::api::pages::cut_version(
        pool,
        &page.page_id,
        &written,
        "ai",
        Some(&rewrite_description(before, applied)),
    )
    .await;

    if let Err(e) = record_rewrite(pool, page, day_tz, applied, applied_at).await {
        tracing::error!(date = %page.date, error = %e, "the page is rewritten, but its article and day were not updated");
    }

    if !saved {
        return RewriteOutcome::NotSaved;
    }
    tracing::info!(date = %page.date, before_version, ?after_version, "day page rewritten");
    RewriteOutcome::Rewritten {
        before_version,
        after_version,
    }
}

/// A rewrite's bookkeeping, in one transaction with no network wait inside:
/// the edition (what `wiki_maintainer::record_edition` records), the owner's edit
/// stamp cleared unless an edit landed after `applied_at`, and the day
/// restamped.
async fn record_rewrite(
    pool: &PgPool,
    page: &DayPage,
    day_tz: &str,
    applied: &str,
    applied_at: chrono::DateTime<chrono::Utc>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    crate::api::wiki_maintainer::record_edition(&mut *tx, &page.article_id, applied).await?;
    sqlx::query(
        "UPDATE wiki_articles SET last_human_edit_at = NULL \
         WHERE id = $1 AND (last_human_edit_at IS NULL OR last_human_edit_at <= $2)",
    )
    .bind(&page.article_id)
    .bind(applied_at)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE wiki_days SET narrated_at = now(), \
         start_timezone = COALESCE(start_timezone, $2), updated_at = now() \
         WHERE id = $1",
    )
    .bind(&page.day_id)
    .bind(day_tz)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

// ── The dossier ────────────────────────────────────────────────────────────────



/// Cap a free-text field to `n` chars, appending an ellipsis when it was clipped.
/// This is what bounds the dossier by construction — audio content especially.
fn cap(s: &str, n: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= n {
        return t.to_string();
    }
    let mut out: String = t.chars().take(n).collect();
    out.push('…');
    out
}

/// One stretch of the day the owner was moving.
struct Move {
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
    km: f64,
    /// Mean speed of the run's moving fixes.
    avg_kmh: Option<f64>,
    /// The fastest moving fix in the run.
    peak_kmh: Option<f64>,
}

/// Segment the day's GPS trace into MOVING stretches, computed from `speed` (never
/// stored — movement is the negative space between stays). A stretch is a run of
/// fixes above a walking-still threshold, coalescing brief pauses (a light, a
/// checkout) so one trip is one stretch, and kept only if it actually covered
/// ground. Keyed on the raw trace, NOT on visits, so a stretch with no clustered
/// visit (a whole evening at an unrecognised home) still gets grounded — and,
/// crucially, a mostly-stationary window (standing at a till) yields NO stretch, so
/// the detective has no license to call it transit.
async fn day_movement_segments(pool: &PgPool, start_str: &str, end_str: &str) -> Result<Vec<Move>> {
    Ok({
        use sqlx::Row;
        let rows = sqlx::query(
            "SELECT occurred_at, latitude, longitude, speed FROM data_location_point \
         WHERE occurred_at >= $1::timestamptz AND occurred_at <= $2::timestamptz \
         ORDER BY occurred_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;

        let pts: Vec<(chrono::DateTime<chrono::Utc>, f64, f64, Option<f64>)> = rows
            .iter()
            .map(|r| {
                (
                    r.get::<chrono::DateTime<chrono::Utc>, _>("occurred_at"),
                    r.get::<f64, _>("latitude"),
                    r.get::<f64, _>("longitude"),
                    r.try_get::<Option<f64>, _>("speed").ok().flatten(),
                )
            })
            .collect();

        const MOVING_MPS: f64 = 1.0; // ~3.6 km/h — above GPS jitter, still catches a walk
        const MERGE_GAP_S: i64 = 180; // fold still-pauses under 3 min into one trip
        const MIN_DIST_M: f64 = 150.0; // discard jitter that never really went anywhere

        let haversine = |a: (f64, f64), b: (f64, f64)| -> f64 {
            let (lat1, lon1) = (a.0.to_radians(), a.1.to_radians());
            let (lat2, lon2) = (b.0.to_radians(), b.1.to_radians());
            let (dlat, dlon) = (lat2 - lat1, lon2 - lon1);
            let h =
                (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
            6_371_000.0 * 2.0 * h.sqrt().asin()
        };
        // Effective speed per fix: the device's reported `speed` when present, else
        // derived from the previous fix (distance / time). So movement is detected from
        // the raw trace even when the `speed` column is absent — historical rows before
        // migration 0047, or any source that doesn't report per-fix speed.
        let eff: Vec<f64> = (0..pts.len())
            .map(|i| {
                pts[i].3.unwrap_or_else(|| {
                    if i == 0 {
                        return 0.0;
                    }
                    let d = haversine((pts[i - 1].1, pts[i - 1].2), (pts[i].1, pts[i].2));
                    let dt = (pts[i].0 - pts[i - 1].0).num_seconds().max(1) as f64;
                    d / dt
                })
            })
            .collect();
        let moving: Vec<bool> = eff.iter().map(|&s| s > MOVING_MPS).collect();

        let mut segs = Vec::new();
        let mut i = 0;
        while i < pts.len() {
            if !moving[i] {
                i += 1;
                continue;
            }
            // Grow a run from i, bridging still-gaps shorter than MERGE_GAP_S.
            let start = i;
            let mut end = i;
            let mut j = i + 1;
            while j < pts.len() {
                if moving[j] {
                    end = j;
                    j += 1;
                } else {
                    let mut k = j;
                    while k < pts.len() && !moving[k] {
                        k += 1;
                    }
                    if k < pts.len() && (pts[k].0 - pts[end].0).num_seconds() <= MERGE_GAP_S {
                        j = k; // brief pause — same trip
                    } else {
                        break;
                    }
                }
            }
            // Distance over the run, and average speed of its moving fixes.
            let mut dist = 0.0;
            for w in start..end {
                dist += haversine((pts[w].1, pts[w].2), (pts[w + 1].1, pts[w + 1].2));
            }
            let (mut sspeed, mut nspeed, mut peak) = (0.0, 0usize, 0.0f64);
            for w in start..=end {
                if eff[w] > MOVING_MPS {
                    sspeed += eff[w];
                    nspeed += 1;
                    peak = peak.max(eff[w]);
                }
            }
            if dist >= MIN_DIST_M {
                segs.push(Move {
                    start: pts[start].0,
                    end: pts[end].0,
                    km: dist / 1000.0,
                    avg_kmh: (nspeed > 0).then(|| sspeed / nspeed as f64 * 3.6),
                    peak_kmh: (nspeed > 0).then(|| peak * 3.6),
                });
            }
            i = end + 1;
        }
        segs
    })
}

/// Runs of time the owner was demonstrably AT a machine.
///
/// The dossier was missing the one signal that settles attendance. Location says
/// where a PHONE was, and a phone left on a counter reads identically to a phone
/// in a pocket. A keyboard cannot be used from another building: an active app
/// session is a body in a chair, and a body in a chair is not a body at the event
/// its calendar claims. This is deliberately a NEGATIVE instrument — it is far
/// better at proving where someone wasn't than at describing what they did.
///
/// Sessions are already correctly built upstream (`skills/mac-ingest/src/sessionize.rs`
/// holds them open across upload batches), so this only has to merge them into
/// runs. Individual sessions are useless here — a working hour is a hundred app
/// switches, which would bury the dossier — so consecutive sessions are folded
/// into one presence run and described by the apps that filled it.
///
/// Returns `(start, end, top apps by time, any input observed, how the run ended)`.
async fn day_device_presence(
    pool: &PgPool,
    start_str: &str,
    end_str: &str,
) -> Result<
    Vec<(
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
        Vec<String>,
        bool,
        String,
    )>,
> {
    Ok({
        use sqlx::Row;

        /// A short break is still presence — someone who steps away for coffee and
        /// comes back never left the building. Longer than this and the gap is real,
        /// so the runs stay separate and the stretch between them is genuinely open.
        const MERGE_GAP_S: i64 = 600;
        /// A run this short is a glance at a notification, not evidence of anything.
        const MIN_RUN_S: i64 = 120;
        /// Enough to characterise a stretch; more is noise in a prompt.
        const TOP_APPS: usize = 4;

        let rows = sqlx::query(
            "SELECT app_name, started_at, ended_at, attention, closed_by, is_open \
         FROM data_activity_app_session \
         WHERE ended_at >= $1::timestamptz AND started_at <= $2::timestamptz \
         ORDER BY started_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;

        struct Run {
            start: chrono::DateTime<chrono::Utc>,
            end: chrono::DateTime<chrono::Utc>,
            apps: Vec<(String, i64)>,
            /// `active` means keys and clicks — a person, present. `watching` means
            /// the app merely held the display awake, which a video can do to an
            /// empty room. Both are usage; only one is a body. Worth a word in the
            /// dossier, because a run with no input at all is much weaker evidence
            /// of where someone was.
            any_active: bool,
            ended: String,
        }
        let mut runs: Vec<Run> = Vec::new();

        for r in &rows {
            let s: chrono::DateTime<chrono::Utc> = r.get("started_at");
            let e: chrono::DateTime<chrono::Utc> = r.get("ended_at");
            if e < s {
                continue;
            }
            let app: String = r.try_get("app_name").unwrap_or_default();
            let secs = (e - s).num_seconds().max(0);
            let active = r
                .try_get::<String, _>("attention")
                .map(|a| a == "active")
                .unwrap_or(true);
            // `closed_by` explains the gap that FOLLOWS the run, which is the whole
            // reason it is worth carrying: `stale` means the collector died, so the
            // silence after it is our failure and not the owner walking away. Reading
            // that silence as absence would be the same category error this file
            // exists to stop, just pointed at a different source.
            let ended = if r.try_get::<bool, _>("is_open").unwrap_or(false) {
                "open".to_string()
            } else {
                r.try_get::<Option<String>, _>("closed_by")
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "unknown".to_string())
            };

            let extend = runs
                .last()
                .is_some_and(|last| (s - last.end).num_seconds() <= MERGE_GAP_S);
            if extend {
                let last = runs.last_mut().expect("checked by `extend`");
                if e > last.end {
                    last.end = e;
                }
                last.ended = ended;
                last.any_active |= active;
                match last.apps.iter_mut().find(|(n, _)| n == &app) {
                    Some((_, t)) => *t += secs,
                    None => last.apps.push((app, secs)),
                }
            } else {
                runs.push(Run {
                    start: s,
                    end: e,
                    apps: vec![(app, secs)],
                    any_active: active,
                    ended,
                });
            }
        }

        runs.into_iter()
            .filter(|r| (r.end - r.start).num_seconds() >= MIN_RUN_S)
            .map(|mut r| {
                r.apps.sort_by(|a, b| b.1.cmp(&a.1));
                let apps = r
                    .apps
                    .into_iter()
                    .take(TOP_APPS)
                    .map(|(n, _)| n)
                    .filter(|n| !n.trim().is_empty())
                    .collect();
                (r.start, r.end, apps, r.any_active, r.ended)
            })
            .collect()
    })
}

/// One run of messages in a single thread, with the text that makes it legible.
struct MessageBurst {
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
    /// The person on the other end, resolved where possible. A thread with a
    /// brand-new correspondent has no `wiki_people` row, so this falls back to
    /// whatever the message itself carried — the thread is still real and still
    /// belongs on the spine. That fallback is the whole point: the events that
    /// matter most are often with someone the graph has never seen.
    counterpart: String,
    sent: usize,
    received: usize,
    /// `(from_me, text)` — bounded excerpts, oldest first.
    excerpts: Vec<(bool, String)>,
}

/// Messages in the window, grouped into per-thread bursts.
///
/// # Both directions are READ; only owner-authored text may ever be QUOTED
///
/// The detective sees both halves of a conversation, because half of any
/// arrangement is the other person's half — "7:30 at the usual place?" is as
/// often theirs as yours, and a detective that only sees your "perfect" cannot
/// place the event. Reading their words to CUT the day correctly is a different act
/// from REPRODUCING them to the reader, and the prompt carries that second rule
/// (see SEGMENT_PROMPT: never quote another person's words in a summary).
///
/// This is an egress decision, made deliberately: message bodies now leave the
/// box for whichever inference endpoint is configured, which under BYO AI is
/// whatever the user pointed the Standard slot at. Budgets below are what keep that
/// bounded — a talkative day cannot ship the whole inbox.
async fn day_message_bursts(
    pool: &PgPool,
    start_str: &str,
    end_str: &str,
) -> Result<Vec<MessageBurst>> {
    Ok({
        use sqlx::Row;

        /// Messages further apart than this in one thread are separate bursts. A
        /// conversation has pauses; a reply the next afternoon is a new occasion.
        const BURST_GAP_MINUTES: i64 = 45;
        /// A burst this small is a logistics ping, not a stretch of the day. It
        /// still counts toward its burst — this only stops single acknowledgements
        /// from each claiming a spine line.
        const MIN_BURST_MESSAGES: usize = 2;
        /// Bursts on the spine. Beyond this the dossier stops being a dossier.
        const MAX_BURSTS: usize = 24;
        /// Excerpts carried per burst, and the cap on each. Enough to show what the
        /// exchange was ABOUT; far short of reproducing a conversation.
        const MAX_EXCERPTS_PER_BURST: usize = 4;
        const EXCERPT_CHARS: usize = 140;

        // DISTINCT ON (m.id): the refs join can match twice (a message carrying both
        // a sender and a recipient ref), which would double-count the burst. Order
        // the tiebreak so a row WITH a resolved name wins over one without.
        let rows = sqlx::query(
            "SELECT DISTINCT ON (m.id) \
                m.id, m.conversation_id, m.body, m.occurred_at, m.from_name, m.from_identifier, \
                COALESCE((m.metadata->>'is_from_me')::boolean, false) AS from_me, \
                pe.name AS resolved_name \
         FROM data_communication_message m \
         LEFT JOIN wiki_refs er \
           ON er.source_table = 'data_communication_message' AND er.source_id = m.id \
          AND er.entity_type = 'person' AND er.role IN ('sender', 'recipient') \
         LEFT JOIN wiki_people pe ON pe.id = er.entity_id \
         WHERE m.occurred_at >= $1::timestamptz AND m.occurred_at <= $2::timestamptz \
         ORDER BY m.id, (pe.name IS NULL)",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;

        struct Msg {
            thread: String,
            ts: chrono::DateTime<chrono::Utc>,
            body: Option<String>,
            from_me: bool,
            who: Option<String>,
        }

        let mut msgs: Vec<Msg> = rows
            .iter()
            .map(|r| {
                let from_me: bool = r.try_get("from_me").unwrap_or(false);
                // A message you SENT has no `from_name` (people.rs fills it only for
                // the sender of a received message), so the counterpart of an
                // outbound message is only ever known via the resolved ref or the
                // thread it sits in — which is why grouping happens first.
                let who = r
                    .try_get::<Option<String>, _>("resolved_name")
                    .ok()
                    .flatten()
                    .or_else(|| r.try_get::<Option<String>, _>("from_name").ok().flatten())
                    .filter(|s| !s.trim().is_empty());
                // Threadless channels exist; fall back to the handle so a
                // conversation still groups, and only then to the message itself.
                let thread = r
                    .try_get::<Option<String>, _>("conversation_id")
                    .ok()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        r.try_get::<Option<String>, _>("from_identifier")
                            .ok()
                            .flatten()
                    })
                    .unwrap_or_else(|| r.get::<String, _>("id"));
                Msg {
                    thread,
                    ts: r.get("occurred_at"),
                    body: r.try_get::<Option<String>, _>("body").ok().flatten(),
                    from_me,
                    who,
                }
            })
            .collect();

        msgs.sort_by(|a, b| a.thread.cmp(&b.thread).then(a.ts.cmp(&b.ts)));

        let mut bursts: Vec<MessageBurst> = Vec::new();
        let mut current: Option<(String, Vec<&Msg>)> = None;

        let flush = |acc: &(String, Vec<&Msg>), out: &mut Vec<MessageBurst>| {
            let group = &acc.1;
            if group.len() < MIN_BURST_MESSAGES {
                return;
            }
            // The counterpart is a property of the THREAD, not of any one message —
            // recovered from whichever message in the burst carried a name.
            let counterpart = group
                .iter()
                .find_map(|m| m.who.clone())
                .unwrap_or_else(|| "unknown".to_string());
            let sent = group.iter().filter(|m| m.from_me).count();
            let excerpts = group
                .iter()
                .filter_map(|m| {
                    m.body
                        .as_deref()
                        .map(str::trim)
                        .filter(|b| !b.is_empty())
                        .map(|b| (m.from_me, cap(b, EXCERPT_CHARS)))
                })
                .take(MAX_EXCERPTS_PER_BURST)
                .collect();
            out.push(MessageBurst {
                start: group[0].ts,
                end: group[group.len() - 1].ts,
                counterpart,
                sent,
                received: group.len() - sent,
                excerpts,
            });
        };

        for m in &msgs {
            match &mut current {
                Some((thread, group))
                    if *thread == m.thread
                        && (m.ts - group[group.len() - 1].ts).num_minutes()
                            <= BURST_GAP_MINUTES =>
                {
                    group.push(m);
                }
                _ => {
                    if let Some(acc) = &current {
                        flush(acc, &mut bursts);
                    }
                    current = Some((m.thread.clone(), vec![m]));
                }
            }
        }
        if let Some(acc) = &current {
            flush(acc, &mut bursts);
        }

        // Busiest first for the cap, so a budget cut drops the thinnest exchanges
        // rather than the afternoon's; then back into time order for the spine.
        bursts.sort_by(|a, b| (b.sent + b.received).cmp(&(a.sent + a.received)));
        bursts.truncate(MAX_BURSTS);
        bursts.sort_by_key(|b| b.start);
        bursts
    })
}

/// A visit on the spine, with its place's name when the owner named it.
struct Visit {
    start: chrono::DateTime<chrono::Utc>,
    end: Option<chrono::DateTime<chrono::Utc>>,
    name: Option<String>,
}

/// How far a move went, in the words a summary may use.
fn distance_words(km: f64) -> &'static str {
    match km {
        k if k < 2.0 => "nearby",
        k if k < 30.0 => "across town",
        k if k < 300.0 => "out of town",
        _ => "a long way",
    }
}

/// How the owner moved, only where the pace proves it. GPS cannot tell a car
/// from a bus, a train or a ride; it can tell a plane, and a walk. The walk is
/// the timeline's own rule (`movementTitle` in the web app's inspector).
fn pace_words(m: &Move) -> Option<&'static str> {
    let (avg, peak) = (m.avg_kmh?, m.peak_kmh?);
    if m.km >= 100.0 && avg >= 250.0 {
        Some("at flight speed")
    } else if avg < 7.0 && peak < 15.0 {
        Some("at walking pace")
    } else {
        None
    }
}

/// The named places a move left and reached: the visit under way within half
/// an hour before it set off, and the first one that began within half an hour
/// of it stopping.
fn move_ends<'a>(visits: &'a [Visit], m: &Move) -> (Option<&'a str>, Option<&'a str>) {
    let slack = chrono::Duration::minutes(30);
    let from = visits
        .iter()
        .filter(|v| v.start <= m.start && v.end.unwrap_or(v.start) >= m.start - slack)
        .last();
    let to = visits
        .iter()
        .find(|v| v.start > m.start && v.start >= m.end - slack && v.start <= m.end + slack);
    (from.and_then(|v| v.name.as_deref()), to.and_then(|v| v.name.as_deref()))
}

/// A `[movement]` line: when, how far in words, how only where the pace proves
/// it, and from where to where when the owner named both ends.
fn movement_line(span: &str, m: &Move, from: Option<&str>, to: Option<&str>) -> String {
    let mut line = format!("- [movement] {span} — moving, {}", distance_words(m.km));
    if let Some(pace) = pace_words(m) {
        line.push_str(&format!(", {pace}"));
    }
    if let (Some(a), Some(b)) = (from, to) {
        if !a.eq_ignore_ascii_case(b) {
            line.push_str(&format!(", from {a} to {b}"));
        }
    }
    line
}

/// Build the DOSSIER: who the owner is, then one compact, time-ordered feature
/// list of the day's evidence, drawn from the CLEAN rollups (visits, movement,
/// calendar, sleep, audio sessions) plus time-placed message bursts. Each item
/// is capped per-type, so the whole dossier is bounded by construction — that
/// is what lets the detective drop the old global truncation.
async fn build_dossier(
    pool: &PgPool,
    date: NaiveDate,
    start_str: &str,
    end_str: &str,
    tz_label: Option<&str>,
    tz: Option<&Tz>,
) -> Result<String> {
    Ok({
        use sqlx::Row;

        let fmt = |t: &chrono::DateTime<chrono::Utc>| match tz {
            Some(z) => t.with_timezone(z).format("%H:%M").to_string(),
            None => t.format("%H:%M").to_string(),
        };

        // The time-ordered spine — everything with a start (and usually an end).
        let mut spine: Vec<(chrono::DateTime<chrono::Utc>, String)> = Vec::new();

        // Visits — arrival→departure, named only when the owner named the place.
        // A place nobody named carries its coordinates as a name, and a model
        // handed "Location 0.0, 0.0" writes it into the summary. A visit with
        // no place linked keeps whatever name its own source gave it.
        let visit_rows = sqlx::query(
            "SELECT CASE WHEN p.is_named THEN p.name WHEN p.id IS NULL THEN v.place_name END AS place, \
                v.started_at, v.ended_at \
         FROM data_location_visit v \
         LEFT JOIN wiki_refs er \
           ON er.source_table = 'data_location_visit' AND er.source_id = v.id \
          AND er.entity_type = 'place' \
         LEFT JOIN wiki_places p ON p.id = er.entity_id \
         WHERE v.started_at >= $1::timestamptz AND v.started_at <= $2::timestamptz \
         ORDER BY v.started_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;
        let mut visits: Vec<Visit> = Vec::with_capacity(visit_rows.len());
        for r in &visit_rows {
            visits.push(Visit {
                start: r.try_get("started_at")?,
                end: r.try_get("ended_at")?,
                name: r
                    .try_get::<Option<String>, _>("place")?
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty()),
            });
        }
        for v in &visits {
            let span = match v.end {
                Some(d) => format!("{}–{}", fmt(&v.start), fmt(&d)),
                None => format!("{}–?", fmt(&v.start)),
            };
            let place = v.name.as_deref().map(|n| cap(n, 80)).unwrap_or_else(|| "an unnamed place".into());
            spine.push((v.start, format!("- [visit] {span} — {place}")));
        }

        // Movement — MOVING stretches of the day's GPS trace, computed from `speed`
        // (never stored). This is the ONLY evidence the detective may use for HOW the
        // owner travelled; without it the model fabricates a mode (the "tram" over a real
        // walk). Keyed on the raw trace, not visits, so movement is grounded even where
        // no visit was clustered — and a mostly-stationary window yields NO stretch, so
        // it can never be called transit. Said in words, never numbers.
        for m in day_movement_segments(pool, start_str, end_str).await? {
            let span = format!("{}–{}", fmt(&m.start), fmt(&m.end));
            let (from, to) = move_ends(&visits, &m);
            spine.push((m.start, movement_line(&span, &m, from, to)));
        }

        // Device presence — the negative instrument. A keyboard in use is a body that
        // was not at whatever the calendar scheduled for that hour.
        for (s, e, apps, any_active, ended) in day_device_presence(pool, start_str, end_str).await?
        {
            // Spell the close reason out. `stale` in particular MUST read as "we
            // stopped watching", never as "they left" — the sessionizer went to real
            // trouble to keep those two apart and a terse code would throw it away.
            let tail = match ended.as_str() {
            "lock" => " — ended: screen locked",
            "suspend" => " — ended: machine slept",
            "idle" => " — ended: went idle",
            "quit" => " — ended: app quit",
            "stale" => " - ended: COLLECTOR STOPPED; the gap after this is our blind spot, not evidence they left",
            "open" => " - still open at the day's end",
            _ => "",
        };
            let what = if apps.is_empty() {
                String::new()
            } else {
                format!(" ({})", apps.join(", "))
            };
            let presence = if any_active {
                "typing/clicking at a machine"
            } else {
                "a machine held awake, NO input observed - weaker: a video plays to an empty room too"
            };
            spine.push((
                s,
                format!(
                    "- [device] {}–{} — {}{}{}",
                    fmt(&s),
                    fmt(&e),
                    presence,
                    what,
                    tail
                ),
            ));
        }

        // Calendar — title, start→end, plus the two tags that say whether this line
        // is even ABOUT the owner. All-day events bound nothing; flag them so the
        // detective does not treat a 24h block as a boundary.
        let cal = sqlx::query(
        "SELECT title, started_at, ended_at, is_all_day, calendar_access_role, response_status \
         FROM data_calendar_event \
         WHERE started_at >= $1::timestamptz AND started_at <= $2::timestamptz \
           AND (status IS NULL OR status <> 'cancelled') \
         ORDER BY started_at",
    )
    .bind(start_str)
    .bind(end_str)
    .fetch_all(pool)
    .await?;
        for r in &cal {
            let title: String = r.try_get("title").unwrap_or_default();
            let s: chrono::DateTime<chrono::Utc> = r.get("started_at");
            let e: chrono::DateTime<chrono::Utc> = r.get("ended_at");
            let all_day: bool = r.try_get("is_all_day")?;
            let access: Option<String> = r.try_get("calendar_access_role").ok().flatten();
            let rsvp: Option<String> = r.try_get("response_status").ok().flatten();

            let mut tags: Vec<&str> = vec!["calendar"];
            // Both tags are OMITTED when unknown rather than defaulted. An iOS-synced
            // row has no access role and most events have no RSVP, and inventing
            // "own calendar" or "no reply" for those would manufacture exactly the
            // false confidence this whole line is meant to remove.
            match access.as_deref() {
                Some("reader") | Some("freeBusyReader") => {
                    tags.push("SUBSCRIBED — someone else's calendar")
                }
                Some("owner") | Some("writer") => tags.push("own calendar"),
                _ => {}
            }
            match rsvp.as_deref() {
                Some("declined") => tags.push("owner DECLINED"),
                Some("accepted") => tags.push("owner accepted the invite in advance"),
                Some("tentative") => tags.push("owner replied tentative"),
                Some("needsAction") => tags.push("owner never replied - means nothing either way"),
                _ => {}
            }
            if all_day {
                tags.push("all-day, bounds nothing");
            }

            let line = if all_day {
                format!("- [{}] {}", tags.join(", "), cap(&title, 100))
            } else {
                format!(
                    "- [{}] {}–{} — {}",
                    tags.join(", "),
                    fmt(&s),
                    fmt(&e),
                    cap(&title, 100)
                )
            };
            spine.push((s, line));
        }

        // Sleep — a hard boundary. Overlap the window (sleep starts the night before).
        let sleep = sqlx::query(
            "SELECT started_at, ended_at, duration_minutes \
         FROM data_health_sleep \
         WHERE ended_at >= $1::timestamptz AND started_at <= $2::timestamptz \
           AND deleted_at_source IS NULL \
         ORDER BY started_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;
        for r in &sleep {
            let s: chrono::DateTime<chrono::Utc> = r.get("started_at");
            let e: chrono::DateTime<chrono::Utc> = r.get("ended_at");
            let dur: Option<i32> = r.try_get("duration_minutes").ok().flatten();
            let dur_str = dur
                .map(|m| format!(" ({}h{:02}m)", m / 60, m % 60))
                .unwrap_or_default();
            spine.push((s, format!("- [sleep] {}–{}{}", fmt(&s), fmt(&e), dur_str)));
        }

        // Audio sessions — the coarse context rollup. Content (the stitched summaries)
        // is the reasoning material that lets the detective name a location-less day,
        // capped so a talkative day cannot bloat the prompt.
        let audio = sqlx::query(
            "SELECT started_at, ended_at, speaker_mode, content \
         FROM data_audio_session \
         WHERE started_at >= $1::timestamptz AND started_at < $2::timestamptz \
         ORDER BY started_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;
        for r in &audio {
            let s: chrono::DateTime<chrono::Utc> = r.get("started_at");
            let e: chrono::DateTime<chrono::Utc> = r.get("ended_at");
            let mode: i16 = r.try_get("speaker_mode").unwrap_or(0);
            let who = match mode {
                0 => "silent/ambient",
                1 => "solo voice",
                2 => "conversation",
                _ => "group",
            };
            let content: Option<String> = r.try_get("content").ok().flatten();
            let content_part = content
                .as_deref()
                .filter(|c| !c.trim().is_empty())
                .map(|c| format!(" — {}", cap(c, 400)))
                .unwrap_or_default();
            spine.push((
                s,
                format!("- [audio, {}] {}–{}{}", who, fmt(&s), fmt(&e), content_part),
            ));
        }

        // Muted markers — the phone was inside a muted place or a muted schedule
        // window and kept nothing on purpose. Without these a chosen silence and a
        // dead collector look identical (no rows), and the detective would file an
        // afternoon at the clinic as a blind spot. Metadata-only rows, coalesced
        // into runs so a 3-hour mute is one line, not thirty-six. The reason is
        // named; the place never is.
        let muted = sqlx::query(
            "SELECT started_at, ended_at, metadata->>'muted_by' AS muted_by \
         FROM data_audio_recording \
         WHERE metadata->>'muted_by' IS NOT NULL \
           AND started_at >= $1::timestamptz AND started_at < $2::timestamptz \
         ORDER BY started_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;
        {
            /// Markers rotate every 5 minutes and drain on a 30-minute grid; a
            /// gap wider than this between two markers is a real break in the
            /// mute, not jitter.
            const MERGE_GAP_S: i64 = 900;
            let mut runs: Vec<(
                chrono::DateTime<chrono::Utc>,
                chrono::DateTime<chrono::Utc>,
                String,
            )> = Vec::new();
            for r in &muted {
                let s: chrono::DateTime<chrono::Utc> = r.get("started_at");
                let e: Option<chrono::DateTime<chrono::Utc>> = r.try_get("ended_at")?;
                let e = e.unwrap_or(s + chrono::Duration::minutes(5));
                let why: String = r.get("muted_by");
                match runs.last_mut() {
                    Some((_, last_e, last_why))
                        if *last_why == why && (s - *last_e).num_seconds() <= MERGE_GAP_S =>
                    {
                        *last_e = (*last_e).max(e);
                    }
                    _ => runs.push((s, e, why)),
                }
            }
            for (s, e, why) in runs {
                spine.push((
                    s,
                    format!(
                        "- [audio MUTED by {}] {}–{} — the owner chose not to record here; \
                         this is coverage, not a blind spot, and not evidence of anything",
                        why,
                        fmt(&s),
                        fmt(&e)
                    ),
                ));
            }
        }

        // Assistant chats — the user's own conversations with Virtues that day. A weak
        // boundary signal but real "what was I doing / thinking" context. Bounded by
        // LIMIT and the title cap.
        let chats = sqlx::query(
            "SELECT title, created_at \
         FROM app_chats \
         WHERE created_at >= $1::timestamptz AND created_at <= $2::timestamptz \
           AND deleted_at IS NULL \
         ORDER BY created_at LIMIT 12",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;
        for r in &chats {
            let title = r
                .try_get::<Option<String>, _>("title")?
                .filter(|s| !s.trim().is_empty())
                // absent-ok: a chat nobody titled yet is a real answer, not a failed read
                .unwrap_or_else(|| "(untitled)".to_string());
            let s: chrono::DateTime<chrono::Utc> = r.get("created_at");
            spine.push((
                s,
                format!("- [assistant chat] {} — \"{}\"", fmt(&s), cap(&title, 80)),
            ));
        }

        // Purchases — discrete, high-meaning events, passed INDIVIDUALLY (not aggregated:
        // there are a handful a day and the merchant IS the signal). Each names what a
        // stretch actually was — a meal, a shop, a checkout — grounding windows the audio
        // alone leaves ambiguous.
        let txns = sqlx::query(
            "SELECT occurred_at, amount, currency, merchant_name, description \
         FROM data_financial_transaction \
         WHERE occurred_at >= $1::timestamptz AND occurred_at <= $2::timestamptz \
           AND is_archived IS NOT TRUE \
         ORDER BY occurred_at",
        )
        .bind(start_str)
        .bind(end_str)
        .fetch_all(pool)
        .await?;
        for r in &txns {
            let ts: chrono::DateTime<chrono::Utc> = r.get("occurred_at");
            let cents: i64 = r.try_get("amount").unwrap_or(0);
            let currency = r
                .try_get::<Option<String>, _>("currency")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "USD".to_string());
            let merchant = r
                .try_get::<Option<String>, _>("merchant_name")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| r.try_get::<Option<String>, _>("description").ok().flatten())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "unknown merchant".to_string());
            // Plaid signs amounts: positive = money out (a purchase), negative = money in
            // (a refund / credit). Label by direction and show the magnitude in its own
            // currency — never a bare "$" (which would misstate a EUR/GBP charge).
            let kind = if cents < 0 { "refund" } else { "purchase" };
            let magnitude = cents.unsigned_abs() as f64 / 100.0;
            let amount = if currency == "USD" {
                format!("${magnitude:.2}")
            } else {
                format!("{magnitude:.2} {currency}")
            };
            spine.push((
                ts,
                format!(
                    "- [{kind}] {} — {} at {}",
                    fmt(&ts),
                    amount,
                    cap(&merchant, 60)
                ),
            ));
        }

        // Messages — time-placed BURSTS carrying their text, onto the spine.
        //
        // This used to be `GROUP BY who` over the whole day, rendered as
        // `- 14 with <name>` in a `## Messages` block appended AFTER the spine was
        // sorted — off the timeline entirely. Two
        // faults, and they compounded: the detective could not read a single word
        // anyone wrote, and it could not place a single message in time — so
        // messages could never corroborate a window, which is the one thing a
        // boundary needs. Every other source on the spine carries content and a
        // timestamp; the richest human-intent source in the lake carried neither.
        // A coffee arranged by text, walked to, and paid for read as an unnamed
        // purchase next to an unnamed conversation.
        //
        // The line carries no counts: a summary that reads "six messages with" or
        // "incoming messages" is reporting the record, not the day.
        for b in day_message_bursts(pool, start_str, end_str).await? {
            let mut line = format!(
                "- [messages] {}–{} — conversation with {}",
                fmt(&b.start),
                fmt(&b.end),
                cap(&b.counterpart, 60),
            );
            for (from_me, text) in &b.excerpts {
                line.push_str(&format!(
                    "\n    {} {}",
                    if *from_me { "you:" } else { "them:" },
                    text
                ));
            }
            spine.push((b.start, line));
        }
        spine.sort_by_key(|(k, _)| *k);

        // ── Assemble ──
        // Who "you" is comes first, the same block the day's writer reads, so
        // the owner is never filed as a companion in their own day.
        let self_id: Option<String> =
            sqlx::query_scalar("SELECT self_person_id FROM app_user_profile LIMIT 1")
                .fetch_optional(pool)
                .await?
                .flatten();
        let owner = match &self_id {
            Some(id) => super::day_article::owner_names(pool, id).await?,
            None => Vec::new(),
        };
        let day_of_week = date.format("%A").to_string();
        let date_display = date.format("%B %e, %Y").to_string();
        let tz_name = tz_label.unwrap_or("UTC");
        let mut out = super::day_article::you_block(&owner);
        out.push_str(&format!(
            "Date: {}, {} ({} local time)\n\
         All times below are the user's local timezone ({}). \
         Emit event start/end times in the same local timezone.\n\n\
         ## Timeline evidence\n",
            day_of_week, date_display, tz_name, tz_name
        ));
        if spine.is_empty() {
            out.push_str("(no located visits, calendar blocks, sleep, or audio for this day)\n");
        } else {
            for (_, line) in &spine {
                out.push_str(line);
                out.push('\n');
            }
        }

        out
    })
}

/// The detective's LIGHT recency signal — the last few days' event labels, grouped
/// by day. Just enough to disambiguate an ambiguous stretch; the detective's job
/// is cutting, not remembering. Empty string on a cold start.
async fn recent_event_labels(pool: &PgPool, date: NaiveDate, tz: Option<&Tz>) -> Result<String> {
    Ok({
        let _ = tz;
        let rows = sqlx::query_as::<_, (NaiveDate, String)>(
            "SELECT d.date, COALESCE(e.user_label, e.auto_label, '(unlabeled)') AS label \
         FROM wiki_events e JOIN wiki_days d ON d.id = e.day_id \
         WHERE d.date >= $1 AND d.date < $2 AND NOT e.is_unknown AND NOT e.user_hidden \
         ORDER BY d.date, e.started_at",
        )
        .bind(date - chrono::Duration::days(3))
        .bind(date)
        .fetch_all(pool)
        .await?;

        if rows.is_empty() {
            return Ok(String::new());
        }

        use std::collections::BTreeMap;
        let mut by_day: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
        for (d, label) in rows {
            by_day.entry(d).or_default().push(label);
        }
        by_day
            .into_iter()
            .map(|(d, labels)| format!("- {}: {}", d.format("%a %b %-d"), labels.join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    })
}



// ── virtues-api call ───────────────────────────────────────────────────────────

/// Call virtues-api for the summary generation
/// One call, two jobs — so the caller says which slot and which instructions.
///
/// Both callers resolve the Standard slot today: segmentation is adjudication, not
/// extraction (see the callers' comments), and the narration is the narrative
/// call. If segmentation ever moves to Lite for cost, change it at the caller —
/// this function takes whatever slot it is handed, and the shared completion
/// helper turns the slot into a model (slot default for Chat, never the pin).
///
/// They used to be a single Opus call producing both, which is why events cost
/// narrative prices, why "only narrate a day with enough events" was circular
/// (the events did not exist until the narration ran), and why there could be no
/// hourly cron.
async fn call_virtues_api(
    pool: &PgPool,
    system_prompt: &str,
    slot: ModelSlot,
    user_prompt: &str,
) -> Result<String> {
    crate::virtues_api::completion::system_completion(
        pool,
        slot,
        "day_summary",
        system_prompt,
        user_prompt,
        // Low effort, no cap. The detective job is adjudicating witnesses
        // into a timeline, not proving a theorem; the helper turns "low" into
        // whatever lever the model lists, and a model without one ignores it.
        //
        // There used to be a number here, twice. 1000 truncated a rich day
        // mid-array. 4000 then failed one level up when the Standard slot became
        // a model that thinks inside max_tokens: 237 of 276 calls spent the
        // whole cap reasoning and returned nothing, all billed, hourly, on
        // the same day (2026-09-04..08). 16k worked by paying for thinking
        // nobody wanted. The cap was never the lever; the effort is.
        //
        // Do not read `reasoning_tokens` in `app_ai_calls` to tune this: the
        // gateway reports none for Anthropic, so the column is zero whether
        // or not thinking happened. `finish_reason` and completion tokens
        // are the honest signals.
        crate::virtues_api::request::Thinking::Low,
        0.3,
    )
    .await
}

// ── Structured event parsing ─────────────────────────────────────────────────

/// LLM event parsed from virtues-api response
#[derive(Debug, serde::Deserialize)]
struct LlmEvent {
    start: String,
    end: String,
    label: String,
    /// 1-3 sentence factual description grounded in the source data. Optional
    /// because the model may omit it for Unknown blocks.
    #[serde(default)]
    summary: Option<String>,
    /// 2-4 lowercase topical tags. Free: the model is already reading the
    /// window to write the summary. Feeds `topic_entity_novelty`, which until
    /// now scored empty arrays on every cron-generated event because nothing
    /// but the chat tool ever wrote this column.
    #[serde(default)]
    topics: Vec<String>,
}

/// Parse the events array, salvaging complete objects from a truncated one.
///
/// The strict path first: a well-formed array parses whole, which is the
/// overwhelmingly common case.
///
/// If that fails, we do NOT throw the day away. The previous behaviour ran
/// `serde_json::from_str::<Vec<LlmEvent>>` over the entire array, so a response
/// clipped by `max_tokens` mid-event was invalid JSON — the day got ZERO events
/// and a `warn!` nobody read. Losing sixteen real events because the
/// seventeenth was cut in half is the worst possible trade.
///
/// So: scan top-level `{...}` objects, decode each independently, keep the ones
/// that are whole. A truncated tail costs you the truncated event and nothing
/// else.
fn parse_events_salvaging(raw: &str) -> Option<Vec<LlmEvent>> {
    if let Ok(events) = serde_json::from_str::<Vec<LlmEvent>>(raw) {
        return Some(events);
    }

    let mut events = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut in_string = false;
    let mut escaped = false;

    for (i, c) in raw.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some(s0) = start.take() {
                        if let Ok(ev) = serde_json::from_str::<LlmEvent>(&raw[s0..=i]) {
                            events.push(ev);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if events.is_empty() {
        tracing::warn!(raw, "no salvageable events in LLM response");
        return None;
    }

    tracing::warn!(
        salvaged = events.len(),
        "events array was malformed (likely truncated) - salvaged complete events"
    );
    Some(events)
}




/// Store LLM-identified events as wiki_events rows — delete the old cut and land
/// the new one in ONE transaction.
///
/// It used to delete, then insert row by row against the pool, warning on each
/// failure and returning nothing. So when the inserts failed the day was left
/// EMPTY, the caller wrote the fingerprint anyway, and — because the catch-up
/// queue selected days by their event count — the day vanished from the queue
/// for good. Four consecutive days went that way on a production box.
///
/// Now either the whole replacement set lands or the old events stand, and the
/// caller hears about it. Location lookups run before the transaction opens so
/// no pool read waits on a connection the transaction is holding.
///
/// Embedding and novelty scoring are handled separately by the dayline novelty
/// pipeline.
async fn store_structured_events(
    pool: &PgPool,
    day: &WikiDay,
    date: NaiveDate,
    timezone: Option<&str>,
    events: &[LlmEvent],
) -> Result<u32> {
    let tz: Option<Tz> = timezone.and_then(|s| s.parse().ok());

    // Backfill gaps to ensure perfect 24h coverage (00:00–24:00)
    let all_events = backfill_24h_events(events, date, tz.as_ref());

    // Extract auto_location from location_visit data (longest visit in time range)
    let mut locations = Vec::with_capacity(all_events.len());
    for event in &all_events {
        let start_rfc = event.start_utc.to_rfc3339();
        let end_rfc = event.end_utc.to_rfc3339();
        locations.push(extract_event_location(pool, &start_rfc, &end_rfc).await?);
    }

    let mut tx = pool.begin().await?;

    // Clear previous auto events. Spares user-added, user-edited and hidden
    // events — see `delete_auto_events_for_day`.
    delete_auto_events_for_day(&mut *tx, day.id.clone()).await?;

    let mut created_count = 0u32;
    let mut preserved_count = 0u32;

    for (event, auto_location) in all_events.iter().zip(locations) {
        let created = create_temporal_event(
            &mut *tx,
            CreateTemporalEventRequest {
                day_id: day.id.clone(),
                start_time: event.start_utc,
                end_time: event.end_utc,
                auto_label: Some(event.label.clone()),
                auto_location,
                user_label: None,
                user_location: None,
                user_notes: None,
                // `source_record_types` and `entities` are stamped afterwards by
                // `dayline::annotate` from the event's own time window — they
                // are facts about what the window contains, not about what the
                // model said.
                source_record_types: None,
                is_unknown: Some(event.is_unknown),
                is_transit: Some(false),
                is_user_added: Some(false),
                event_summary: event.summary.clone(),
                topics: Some(serde_json::json!(event.topics)),
            },
        )
        .await;

        match created {
            Ok(_) => created_count += 1,
            // The cut landed on exactly the span of an event the delete spared:
            // the user's version stands, and that is not a failure of the cut.
            Err(crate::Error::InvalidInput(_)) => preserved_count += 1,
            Err(e) => {
                tracing::error!(
                    date = %date,
                    label = event.label,
                    error = %e,
                    "could not store an event - rolling back the re-cut, the old events stand"
                );
                return Err(e);
            }
        }
    }

    tx.commit().await?;

    tracing::info!(
        date = %date,
        event_count = all_events.len(),
        created_count,
        preserved_count,
        "Stored structured events"
    );
    Ok(created_count)
}

/// Extract the primary location for an event's time range from location_visit data.
/// Returns the name of the place of the longest visit when the owner named it,
/// or None: an unnamed place's coordinates are not a location to print.
async fn extract_event_location(pool: &PgPool, start: &str, end: &str) -> Result<Option<String>> {
    Ok({
        use sqlx::Row;
        // `data_location_visit.place_name` is never populated by entity resolution —
        // the resolved name lives in `wiki_places`, linked via `wiki_refs`
        // (same shape the timeline reader uses). JOIN through to get the real name;
        // selecting the visit's own `place_name` column always returned NULL.
        let row: Option<sqlx::postgres::PgRow> = sqlx::query(
            "SELECT CASE WHEN p.is_named THEN p.name END AS place_name \
         FROM data_location_visit v \
         JOIN wiki_refs er \
           ON er.source_table = 'data_location_visit' \
          AND er.source_id = v.id \
          AND er.entity_type = 'place' \
         JOIN wiki_places p ON p.id = er.entity_id \
         WHERE v.started_at >= $1::timestamptz AND v.started_at <= $2::timestamptz \
         ORDER BY v.duration_minutes DESC NULLS LAST LIMIT 1",
        )
        .bind(start)
        .bind(end)
        .fetch_optional(pool)
        .await?;

        row.and_then(|r| r.try_get::<Option<String>, _>("place_name").ok().flatten())
            .filter(|s| !s.is_empty())
    })
}

/// An event with pre-computed UTC times (either from LLM or gap-filled).
struct ResolvedEvent {
    start_utc: chrono::DateTime<chrono::Utc>,
    end_utc: chrono::DateTime<chrono::Utc>,
    label: String,
    summary: Option<String>,
    is_unknown: bool,
    topics: Vec<String>,
}

/// Take LLM events and produce a perfect 24h timeline (00:00–24:00) by filling gaps
/// with "Unknown" events. Events are sorted by start time and clamped to day boundaries.
fn backfill_24h_events(
    llm_events: &[LlmEvent],
    date: NaiveDate,
    tz: Option<&Tz>,
) -> Vec<ResolvedEvent> {
    // Day boundaries in UTC
    let day_start = parse_hhmm_to_utc("00:00", date, tz)
        .unwrap_or_else(|| date.and_hms_opt(0, 0, 0).unwrap().and_utc());
    let day_end = parse_hhmm_to_utc("00:00", date + chrono::Duration::days(1), tz)
        .unwrap_or_else(|| (date + chrono::Duration::days(1)).and_hms_opt(0, 0, 0).unwrap().and_utc());

    // Parse and sort LLM events
    let mut parsed: Vec<ResolvedEvent> = llm_events
        .iter()
        .filter_map(|e| {
            let start = parse_hhmm_to_utc(&e.start, date, tz)?;
            let end = parse_hhmm_to_utc(&e.end, date, tz)?;
            if end <= start { return None; } // skip invalid
            // Treat a literal "Unknown" label as an unknown block even when the
            // LLM emits it explicitly — keeps downstream classification honest.
            let is_unknown = e.label.eq_ignore_ascii_case("unknown");
            Some(ResolvedEvent {
                start_utc: start.max(day_start),
                end_utc: end.min(day_end),
                label: e.label.clone(),
                summary: e.summary.clone().filter(|s| !s.trim().is_empty()),
                is_unknown,
                topics: e.topics.clone(),
            })
        })
        .collect();
    parsed.sort_by_key(|e| e.start_utc);

    // Resolve overlaps: if event B starts before event A ends, truncate A's end to B's start.
    // If that makes A zero-width, drop it.
    let mut resolved: Vec<ResolvedEvent> = Vec::new();
    for event in parsed {
        if let Some(prev) = resolved.last_mut() {
            if event.start_utc < prev.end_utc {
                // Overlap: truncate previous event
                prev.end_utc = event.start_utc;
                if prev.end_utc <= prev.start_utc {
                    resolved.pop(); // zero-width, remove it
                }
            }
        }
        resolved.push(event);
    }

    // Build complete timeline with gaps filled
    let mut result: Vec<ResolvedEvent> = Vec::new();
    let mut cursor = day_start;

    for event in resolved {
        // Fill gap before this event
        if event.start_utc > cursor {
            result.push(ResolvedEvent {
                start_utc: cursor,
                end_utc: event.start_utc,
                label: "Unknown".to_string(),
                summary: None,
                is_unknown: true,
                topics: Vec::new(),
            });
        }
        cursor = event.end_utc;
        result.push(event);
    }

    // Fill gap after last event to end of day
    if cursor < day_end {
        result.push(ResolvedEvent {
            start_utc: cursor,
            end_utc: day_end,
            label: "Unknown".to_string(),
            summary: None,
            is_unknown: true,
            topics: Vec::new(),
        });
    }

    // Merge consecutive Unknown blocks into one — keeps the timeline cleaner
    // when the LLM emits its own "Unknown" event adjacent to a backfilled gap.
    let mut merged: Vec<ResolvedEvent> = Vec::with_capacity(result.len());
    for ev in result {
        if let Some(last) = merged.last_mut() {
            if last.is_unknown && ev.is_unknown && last.end_utc == ev.start_utc {
                last.end_utc = ev.end_utc;
                continue;
            }
        }
        merged.push(ev);
    }
    merged
}

/// Parse "HH:MM" string into UTC DateTime for the given date and timezone.
/// Handles "24:00" as midnight of the next day.
fn parse_hhmm_to_utc(
    hhmm: &str,
    date: NaiveDate,
    tz: Option<&Tz>,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let parts: Vec<&str> = hhmm.split(':').collect();
    if parts.len() != 2 {
        return None;
    }
    let hour: u32 = parts[0].parse().ok()?;
    let minute: u32 = parts[1].parse().ok()?;

    // "24:00" means midnight of the next day
    if hour == 24 {
        let next_day = date + chrono::Duration::days(1);
        let naive = next_day.and_hms_opt(0, 0, 0)?;
        return if let Some(tz) = tz {
            tz.from_local_datetime(&naive)
                .earliest()
                .map(|dt| dt.with_timezone(&chrono::Utc))
        } else {
            Some(naive.and_utc())
        };
    }

    let naive = date.and_hms_opt(hour, minute, 0)?;

    if let Some(tz) = tz {
        tz.from_local_datetime(&naive)
            .earliest()
            .map(|dt| dt.with_timezone(&chrono::Utc))
    } else {
        Some(naive.and_utc())
    }
}

#[cfg(test)]
mod queue_tests {
    //! The catch-up queue and the transactional store, against the schema the
    //! migrations actually build. `sqlx::query` is untyped, so this is the only
    //! place a renamed column or a wrong `generate_series` cast would show up
    //! before production.
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// Pair a device at noon UTC on `on`. `source` is its catalog source, or
    /// `None` for a viewer.
    async fn pair_device(pool: &PgPool, id: &str, source: Option<&str>, on: NaiveDate, revoked: bool) {
        sqlx::query(
            "INSERT INTO app_device (id, user_id, kind, label, source_id, paired_at, revoked_at) \
             VALUES ($1, $2, 'mobile_app', 'Phone', $3, $4, CASE WHEN $5 THEN now() END)",
        )
        .bind(id)
        .bind(crate::middleware::http::OWNER_USER_ID)
        .bind(source)
        .bind(on.and_hms_opt(12, 0, 0).unwrap().and_utc())
        .bind(revoked)
        .execute(pool)
        .await
        .unwrap();
    }

    /// A server that has been collecting since long before any day a test
    /// asks about, so the horizon is the only bound on the queue.
    async fn collecting_for_a_long_time(pool: &PgPool) {
        pair_device(pool, "dev_phone", Some("ios"), d(2025, 1, 1), false).await;
    }

    fn source(source_type: &str) -> DaySource {
        DaySource {
            source_type: source_type.to_string(),
            id: format!("{source_type}_1"),
            timestamp: chrono::Utc::now(),
            label: "Nick".to_string(),
            preview: None,
            continuous: false,
        }
    }

    /// A message's tag carries its channel (`message:imessage`), and messages
    /// are something you did. Compared whole, the tag matched nothing, so no
    /// day ever counted a message.
    #[test]
    fn a_message_tagged_with_its_channel_is_something_you_did() {
        let day = [
            source("message:imessage"),
            source("message:sms"),
            source("message:imessage"),
            source("calendar"),
        ];
        assert_eq!(DayShape::of(&day), DayShape { acted: 4, shaped: 1 });
        assert!(DayShape::of(&day).is_enough());

        // Messages are moments, so a day of them alone still has no shape.
        let moments = [source("message:imessage"), source("message:imessage"), source("message:sms")];
        assert_eq!(DayShape::of(&moments), DayShape { acted: 3, shaped: 0 });
        assert!(!DayShape::of(&moments).is_enough());

        // A sensor noticing you exist is not something you did, qualified or not.
        let watch = [source("heart_rate"), source("steps"), source("email_sent"), source("calendar")];
        assert_eq!(DayShape::of(&watch), DayShape { acted: 1, shaped: 1 });
    }

    async fn set_attempts(pool: &PgPool, date: NaiveDate, attempts: i32, hours_ago: i64) {
        get_or_create_day(pool, date).await.unwrap();
        sqlx::query(
            "UPDATE wiki_days SET narration_attempts = $2, \
             narration_attempted_at = now() - make_interval(hours => $3) WHERE date = $1",
        )
        .bind(date)
        .bind(attempts)
        .bind(hours_ago as i32)
        .execute(pool)
        .await
        .unwrap();
    }

    /// Every day in the window is due when nothing has ever been tried — a box
    /// that never created a `wiki_days` row for a night it slept through must
    /// still see that night. Narrated, parked and cooling-off days drop out;
    /// a day whose backoff has elapsed comes back; `before` itself is never
    /// offered.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn catchup_candidates_are_due_un_narrated_days_oldest_first(pool: PgPool) {
        collecting_for_a_long_time(&pool).await;
        let before = d(2026, 9, 9);
        let all = catchup_candidates(&pool, before).await.unwrap();
        assert_eq!(all.len(), CATCHUP_HORIZON_DAYS as usize);
        assert_eq!(
            all[0],
            before - chrono::Duration::days(CATCHUP_HORIZON_DAYS)
        );
        assert_eq!(*all.last().unwrap(), before - chrono::Duration::days(1));

        let narrated = before - chrono::Duration::days(3);
        get_or_create_day(&pool, narrated).await.unwrap();
        sqlx::query("UPDATE wiki_days SET narrated_at = now() WHERE date = $1")
            .bind(narrated)
            .execute(&pool)
            .await
            .unwrap();
        let parked = before - chrono::Duration::days(4);
        set_attempts(&pool, parked, MAX_NARRATION_ATTEMPTS, 24 * 30).await;
        // attempt 3 → waits 4h; tried 1h ago
        let cooling = before - chrono::Duration::days(5);
        set_attempts(&pool, cooling, 3, 1).await;
        // attempt 3 → waits 4h; tried 5h ago
        let due = before - chrono::Duration::days(6);
        set_attempts(&pool, due, 3, 5).await;
        // attempt 1 → waits 1h; tried 2h ago
        let due_first = before - chrono::Duration::days(7);
        set_attempts(&pool, due_first, 1, 2).await;

        let c = catchup_candidates(&pool, before).await.unwrap();
        assert!(!c.contains(&narrated), "a written-up day is not offered");
        assert!(!c.contains(&parked), "a day out of attempts is parked");
        assert!(!c.contains(&cooling), "inside its backoff window");
        assert!(c.contains(&due), "backoff elapsed — offered again");
        assert!(c.contains(&due_first));
        assert!(
            !c.contains(&before),
            "the freshest day belongs to the maintenance hour"
        );
        assert_eq!(c.len(), CATCHUP_HORIZON_DAYS as usize - 3);
        assert!(c.windows(2).all(|w| w[0] < w[1]), "oldest first");
    }

    /// The freshest day gets the same three questions as the backlog.
    ///
    /// This is the maintenance hour's whole gate: it does NOT check evidence
    /// (the chain's own segmenter gate does that, and yesterday is the one day
    /// worth trying even when its collectors are still landing), so every
    /// difference between running and skipping yesterday is in here.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn day_is_due_matches_the_queue_on_one_day(pool: PgPool) {
        let date = d(2026, 9, 8);

        // No row at all — the night nobody has looked at.
        assert!(day_is_due(&pool, date).await.unwrap(), "never attempted");

        // Attempt one, tried two hours ago: waits 1h, so it is due again.
        set_attempts(&pool, date, 1, 2).await;
        assert!(day_is_due(&pool, date).await.unwrap(), "backoff elapsed");

        // Attempt three, tried an hour ago: waits 4h.
        set_attempts(&pool, date, 3, 1).await;
        assert!(
            !day_is_due(&pool, date).await.unwrap(),
            "inside its backoff window"
        );

        // Out of attempts. Before `day_is_due` existed the maintenance hour ran
        // a parked day every night regardless — this assertion is the fix.
        set_attempts(&pool, date, MAX_NARRATION_ATTEMPTS, 24 * 30).await;
        assert!(
            !day_is_due(&pool, date).await.unwrap(),
            "parked days stay parked"
        );

        // Written up: done, whatever the attempt count says.
        sqlx::query("UPDATE wiki_days SET narrated_at = now(), narration_attempts = 0 WHERE date = $1")
            .bind(date)
            .execute(&pool)
            .await
            .unwrap();
        assert!(!day_is_due(&pool, date).await.unwrap(), "already narrated");
    }

    /// The queue and the freshest day's check must not drift: a date the queue
    /// would offer is a date `day_is_due` calls due, and the reverse.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn day_is_due_agrees_with_the_queue(pool: PgPool) {
        collecting_for_a_long_time(&pool).await;
        let before = d(2026, 9, 9);
        let narrated = before - chrono::Duration::days(3);
        get_or_create_day(&pool, narrated).await.unwrap();
        sqlx::query("UPDATE wiki_days SET narrated_at = now() WHERE date = $1")
            .bind(narrated)
            .execute(&pool)
            .await
            .unwrap();
        let parked = before - chrono::Duration::days(4);
        set_attempts(&pool, parked, MAX_NARRATION_ATTEMPTS, 24 * 30).await;
        let cooling = before - chrono::Duration::days(5);
        set_attempts(&pool, cooling, 3, 1).await;
        let due = before - chrono::Duration::days(6);
        set_attempts(&pool, due, 3, 5).await;

        let offered = catchup_candidates(&pool, before).await.unwrap();
        for date in [narrated, parked, cooling, due] {
            assert_eq!(
                offered.contains(&date),
                day_is_due(&pool, date).await.unwrap(),
                "queue and single-day check disagree about {date}"
            );
        }
    }

    /// An empty scratch database has no evidence for any day, so the queue
    /// offers nothing — the SQL alone offers ninety candidates, and every one
    /// must be refused by the same gate the segmenter applies.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn next_catchup_day_refuses_days_without_evidence(pool: PgPool) {
        collecting_for_a_long_time(&pool).await;
        let got = next_catchup_day(&pool, d(2026, 9, 9)).await.unwrap();
        assert_eq!(got, None);
    }

    /// Catch-up never reaches further back than a fortnight before the server
    /// began collecting. An import fills years of days with messages and
    /// calendar entries, and catch-up would otherwise write up every one of
    /// them inside its horizon without anyone asking.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn catchup_never_reaches_before_collection_began(pool: PgPool) {
        let before = d(2026, 9, 9);

        // No collecting device: the server's first boot is the start.
        sqlx::query("UPDATE app_user_profile SET created_at = $1")
            .bind(d(2026, 8, 30).and_hms_opt(12, 0, 0).unwrap().and_utc())
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(catchup_floor(&pool).await.unwrap(), d(2026, 8, 16));
        let c = catchup_candidates(&pool, before).await.unwrap();
        assert_eq!(c.first(), Some(&d(2026, 8, 16)));

        // A viewer that paired earlier collects nothing, so it moves nothing.
        pair_device(&pool, "dev_shell", Some("__device__"), d(2026, 3, 1), false).await;
        pair_device(&pool, "dev_cli", None, d(2026, 3, 2), false).await;
        assert_eq!(catchup_floor(&pool).await.unwrap(), d(2026, 8, 16));

        // The first collector's pairing is the start, once there is one.
        pair_device(&pool, "dev_phone", Some("ios"), d(2026, 9, 1), false).await;
        assert_eq!(catchup_floor(&pool).await.unwrap(), d(2026, 8, 18));
        let c = catchup_candidates(&pool, before).await.unwrap();
        assert_eq!(c.first(), Some(&d(2026, 8, 18)), "nothing older than a fortnight before collection");
        assert_eq!(c.last(), Some(&d(2026, 9, 8)));
        assert_eq!(c.len(), 22);

        // A revoked collector still collected while it was paired.
        pair_device(&pool, "dev_old_mac", Some("mac"), d(2026, 8, 25), true).await;
        assert_eq!(catchup_floor(&pool).await.unwrap(), d(2026, 8, 11));
    }

    /// A server that began collecting today offers the fortnight before it
    /// and nothing older, whatever the horizon would allow.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_new_server_offers_only_the_fortnight_before_it(pool: PgPool) {
        let today = chrono::Utc::now().date_naive();
        pair_device(&pool, "dev_phone", Some("ios"), today, false).await;
        let c = catchup_candidates(&pool, today).await.unwrap();
        assert_eq!(c.len(), DAYS_BEFORE_FIRST_COLLECTION as usize);
        assert_eq!(c.first(), Some(&(today - chrono::Duration::days(DAYS_BEFORE_FIRST_COLLECTION))));
        assert_eq!(c.last(), Some(&(today - chrono::Duration::days(1))));
    }

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn record_narration_attempt_counts_and_creates_the_row(pool: PgPool) {
        let date = d(2026, 8, 24);
        assert_eq!(record_narration_attempt(&pool, date).await.unwrap(), 1);
        assert_eq!(record_narration_attempt(&pool, date).await.unwrap(), 2);
        let (n, at): (i32, Option<chrono::DateTime<chrono::Utc>>) = sqlx::query_as(
            "SELECT narration_attempts, narration_attempted_at FROM wiki_days WHERE date = $1",
        )
        .bind(date)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 2);
        assert!(at.is_some());
    }

    fn req(
        day: &WikiDay,
        s: chrono::DateTime<chrono::Utc>,
        e: chrono::DateTime<chrono::Utc>,
        label: &str,
    ) -> CreateTemporalEventRequest {
        CreateTemporalEventRequest {
            day_id: day.id.clone(),
            start_time: s,
            end_time: e,
            auto_label: Some(label.to_string()),
            auto_location: None,
            user_label: None,
            user_location: None,
            user_notes: None,
            source_record_types: None,
            is_unknown: Some(false),
            is_transit: Some(false),
            is_user_added: Some(false),
            event_summary: None,
            topics: None,
        }
    }

    /// A re-cut replaces the old auto events, spares the one the owner edited
    /// even when the new cut lands on exactly its span (same content-addressed
    /// id), and reports only what it actually created.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn store_replaces_auto_events_and_spares_the_owners(pool: PgPool) {
        let date = d(2026, 8, 25);
        let day = get_or_create_day(&pool, date).await.unwrap();
        let at = |h: u32| date.and_hms_opt(h, 0, 0).unwrap().and_utc();

        create_temporal_event(&pool, req(&day, at(8), at(9), "old cut"))
            .await
            .unwrap();
        let kept = create_temporal_event(&pool, req(&day, at(9), at(10), "kept"))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE wiki_events SET is_user_edited = true, user_label = 'kept by owner' WHERE id = $1",
        )
        .bind(&kept.id)
        .execute(&pool)
        .await
        .unwrap();

        let cut = vec![
            LlmEvent {
                start: "09:00".into(),
                end: "10:00".into(),
                label: "Morning".into(),
                summary: None,
                topics: vec![],
            },
            LlmEvent {
                start: "12:00".into(),
                end: "13:00".into(),
                label: "Lunch".into(),
                summary: None,
                topics: vec![],
            },
        ];
        let created = store_structured_events(&pool, &day, date, Some("UTC"), &cut)
            .await
            .unwrap();

        let rows: Vec<(String, Option<String>, Option<String>, bool)> = sqlx::query_as(
            "SELECT id, auto_label, user_label, is_unknown FROM wiki_events \
             WHERE day_id = $1 ORDER BY started_at",
        )
        .bind(&day.id)
        .fetch_all(&pool)
        .await
        .unwrap();

        // absent-ok: auto_label is nullable; a missing label reads as "" for the assert.
        let labels: Vec<&str> = rows.iter().map(|r| r.1.as_deref().unwrap_or("")).collect();
        assert!(
            !labels.contains(&"old cut"),
            "the previous auto cut is gone: {labels:?}"
        );
        assert!(labels.contains(&"Lunch"), "the new cut landed: {labels:?}");
        let kept_row = rows
            .iter()
            .find(|r| r.0 == kept.id)
            .expect("the owner's event survives");
        assert_eq!(kept_row.2.as_deref(), Some("kept by owner"));
        assert!(
            !labels.contains(&"Morning"),
            "the colliding span defers to the owner's version"
        );
        // 00–09 unknown, kept 09–10, 10–12 unknown, Lunch 12–13, 13–24 unknown
        assert_eq!(rows.len(), 5, "{labels:?}");
        assert_eq!(rows.iter().filter(|r| r.3).count(), 3);
        assert_eq!(
            created, 4,
            "Lunch + three Unknown fillers; the spared span is not counted"
        );
    }
}

#[cfg(test)]
mod dossier_tests {
    use super::*;



    /// The subscribed-dinner regression: a subscribed calendar said "Neighborhood
    /// Potluck" while the owner sat at a Mac the whole evening, and the dossier
    /// showed only the plan.
    /// Both corrections have to reach the prompt or the detective cannot possibly
    /// get this right — it can only reason about lines it is given.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn dossier_carries_device_presence_and_calendar_provenance(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 5, 14).unwrap();
        let (start_str, end_str) = day_boundaries_utc(date, Some("UTC"));

        sqlx::query(
            "INSERT INTO data_calendar_event \
             (id,title,started_at,ended_at,is_all_day,source_stream_id,source_table, \
              source_provider,calendar_access_role,response_status) \
             VALUES ('g1','Neighborhood Potluck','2026-05-14T18:30:00Z','2026-05-14T20:30:00Z', \
                     false,'gs1','google_calendar','google','reader',NULL)",
        )
        .execute(&pool)
        .await
        .expect("seed calendar");

        // Three sessions with sub-10-minute gaps: one presence RUN, not three lines.
        for (i, (app, s, e)) in [
            ("Claude", "18:34:00", "19:10:00"),
            ("Steam", "19:14:00", "19:40:00"),
            ("Slack", "19:45:00", "20:07:00"),
        ]
        .iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO data_activity_app_session \
                 (id,app_name,started_at,ended_at,source_stream_id,source_table, \
                  source_provider,attention,is_open,closed_by) \
                 VALUES ($1,$2,$3::timestamptz,$4::timestamptz,$5,'mac_apps','mac','active',false,$6)",
            )
            .bind(format!("a{i}"))
            .bind(app)
            .bind(format!("2026-05-14T{s}Z"))
            .bind(format!("2026-05-14T{e}Z"))
            .bind(format!("as{i}"))
            .bind(if i == 2 { "lock" } else { "switch" })
            .execute(&pool)
            .await
            .expect("seed session");
        }

        let dossier = build_dossier(&pool, date, &start_str, &end_str, Some("UTC"), None)
            .await
            .unwrap();
        println!("{dossier}");

        assert!(
            dossier.contains("SUBSCRIBED — someone else's calendar"),
            "a read-only calendar must be flagged as not the owner's plan"
        );
        assert!(
            dossier.contains("[device]"),
            "app sessions must reach the dossier at all — this is the whole fix"
        );
        assert!(
            dossier.contains("18:34–20:07"),
            "the three sessions must merge into ONE presence run spanning the event"
        );
        assert!(
            dossier.contains("ended: screen locked"),
            "the run's close reason explains the silence that follows it"
        );
        assert!(
            dossier.contains("typing/clicking"),
            "observed input is the strong form of presence and must be said so"
        );
        // No RSVP was recorded, and silence is not evidence in either direction.
        assert!(
            !dossier.contains("owner never replied") && !dossier.contains("accepted"),
            "a NULL response_status must produce NO rsvp claim"
        );
    }

    /// The arranged-occasion regression, in miniature. A coffee is arranged by
    /// text and confirmed that morning; the day page used to render that as a
    /// bare card transaction next to an unnamed conversation, because the
    /// detective was handed `- 14 with <name>` and nothing else. Messages must
    /// arrive PLACED IN TIME and CARRYING THEIR TEXT, or no prompt wording can
    /// rescue the cut. See agents/plan/attention-plan.md.
    ///
    /// Also pins the two properties that make that safe: bursts split on a real
    /// gap rather than smearing a day into one line, and a thread whose
    /// counterpart has no `wiki_people` row still reaches the spine — the events
    /// that matter most are often with someone the graph has never seen.
    ///
    /// And the line carries no counts: "three with Sam (1 sent, 2 received)"
    /// came back in summaries as "a few incoming messages".
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn dossier_carries_message_bursts_with_text_and_time(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 7, 27).unwrap();
        let (start_str, end_str) = day_boundaries_utc(date, Some("UTC"));

        // An unresolved correspondent: no wiki_people row, no entity ref. The old
        // aggregate would have filed this under "unknown"; the burst must still
        // carry the thread, both directions, and the text.
        let msgs: [(&str, &str, bool, &str); 5] = [
            ("m1", "07:02:00", false, "still on for 7:30 at the Hayes cafe?"),
            ("m2", "07:03:00", true, "yes! see you there"),
            ("m3", "07:04:00", false, "perfect"),
            // Four hours later — a SEPARATE occasion, not the same burst.
            ("m4", "11:20:00", true, "good to catch up"),
            ("m5", "11:31:00", false, "it really was"),
        ];
        for (id, hhmmss, from_me, body) in msgs {
            sqlx::query(
                "INSERT INTO data_communication_message \
                 (id,message_id,conversation_id,channel,body,from_identifier,from_name, \
                  occurred_at,source_stream_id,source_table,source_provider,metadata) \
                 VALUES ($1,$1,'th_demo','imessage',$2,$3,$4, \
                         $5::timestamptz,$1,'mac_imessage','mac',$6::jsonb)",
            )
            .bind(id)
            .bind(body)
            .bind(if from_me { "me" } else { "+15550101" })
            .bind(if from_me { None } else { Some("Sam") })
            .bind(format!("2026-07-27T{hhmmss}Z"))
            .bind(format!(r#"{{"is_from_me": {from_me}}}"#))
            .execute(&pool)
            .await
            .expect("seed message");
        }

        let dossier = build_dossier(&pool, date, &start_str, &end_str, Some("UTC"), None)
            .await
            .unwrap();
        println!("{dossier}");

        assert!(
            dossier.contains("[messages]"),
            "messages must reach the dossier as spine lines — this is the whole fix"
        );
        assert!(
            dossier.contains("07:02–07:04"),
            "a burst must be PLACED IN TIME so it can corroborate a window"
        );
        assert!(
            dossier.contains("11:20–11:31"),
            "a 4-hour gap is a new occasion, not a continuation of the morning"
        );
        assert!(
            dossier.contains("still on for 7:30 at the Hayes cafe?"),
            "the received half carries the arrangement — reading both directions \
             is exactly what lets the detective name the block"
        );
        assert!(
            dossier.contains("yes! see you there"),
            "the owner's own words must survive too"
        );
        assert!(
            dossier.contains("conversation with Sam"),
            "an unresolved correspondent still names the conversation from the message itself"
        );
        assert!(
            dossier.contains("    them: still on for 7:30") && dossier.contains("    you: yes!"),
            "each excerpt says whose words it is — that is what the quoting rule keys on"
        );
        assert!(
            !dossier.contains(" sent,") && !dossier.contains(" received)"),
            "a message line carries no counts, or the summary repeats them"
        );
        assert!(
            !dossier.contains("## Messages"),
            "the whole-day aggregate block is gone; a count off the spine taught \
             the detective nothing it could place"
        );
    }

    fn utc(s: &str) -> chrono::DateTime<chrono::Utc> {
        s.parse().unwrap()
    }

    fn mv(km: f64, avg: f64, peak: f64) -> Move {
        Move {
            start: utc("2026-07-28T10:00:00Z"),
            end: utc("2026-07-28T10:20:00Z"),
            km,
            avg_kmh: Some(avg),
            peak_kmh: Some(peak),
        }
    }

    /// A move is said in words. "Moved 7.9 km at about 23 km/h" is the kind of line the
    /// summaries said while the dossier said it, and nobody lives a day in
    /// kilometres an hour.
    #[test]
    fn a_move_is_said_in_words_with_no_numbers() {
        let line = movement_line("10:00–10:20", &mv(12.4, 36.0, 61.0), None, None);
        assert_eq!(line, "- [movement] 10:00–10:20 — moving, across town");
        assert!(!line.chars().skip_while(|c| *c != '—').any(|c| c.is_ascii_digit()));
        assert_eq!(distance_words(0.8), "nearby");
        assert_eq!(distance_words(85.0), "out of town");
        assert_eq!(distance_words(1100.0), "a long way");
    }

    /// The pace names a mode only where it proves one: a plane, or a walk.
    /// A car, a bus, a train and a ride all read the same to GPS.
    #[test]
    fn only_a_flight_or_a_walk_is_named_by_its_pace() {
        assert_eq!(pace_words(&mv(1100.0, 640.0, 820.0)), Some("at flight speed"));
        assert_eq!(pace_words(&mv(1.2, 4.8, 9.0)), Some("at walking pace"));
        assert_eq!(pace_words(&mv(14.0, 38.0, 70.0)), None, "a drive, a bus or a ride");
        // One wild fix in a city is a GPS jump, not a plane.
        assert_eq!(pace_words(&mv(6.0, 30.0, 900.0)), None);
    }

    /// "From X to Y" only when the owner named both ends, and never "from X to X".
    #[test]
    fn a_move_names_its_ends_only_when_both_are_named() {
        let named = |name: &str, s: &str, e: &str| Visit {
            start: utc(s),
            end: Some(utc(e)),
            name: Some(name.to_string()),
        };
        let unnamed = |s: &str, e: &str| Visit { start: utc(s), end: Some(utc(e)), name: None };
        let m = mv(12.4, 36.0, 61.0);

        let both = [
            named("the Hayes cafe", "2026-07-28T09:00:00Z", "2026-07-28T10:00:00Z"),
            named("the office", "2026-07-28T10:25:00Z", "2026-07-28T12:00:00Z"),
        ];
        let (from, to) = move_ends(&both, &m);
        assert_eq!(
            movement_line("10:00–10:20", &m, from, to),
            "- [movement] 10:00–10:20 — moving, across town, from the Hayes cafe to the office"
        );

        let one = [
            named("the Hayes cafe", "2026-07-28T09:00:00Z", "2026-07-28T10:00:00Z"),
            unnamed("2026-07-28T10:25:00Z", "2026-07-28T12:00:00Z"),
        ];
        let (from, to) = move_ends(&one, &m);
        assert_eq!(movement_line("10:00–10:20", &m, from, to), "- [movement] 10:00–10:20 — moving, across town");

        let round = [
            named("home", "2026-07-28T09:00:00Z", "2026-07-28T10:00:00Z"),
            named("Home", "2026-07-28T10:25:00Z", "2026-07-28T12:00:00Z"),
        ];
        let (from, to) = move_ends(&round, &m);
        assert_eq!(movement_line("10:00–10:20", &m, from, to), "- [movement] 10:00–10:20 — moving, across town");

        // A place left hours before the move set off is not where it set off from.
        let stale = [
            named("the Hayes cafe", "2026-07-28T06:00:00Z", "2026-07-28T07:00:00Z"),
            named("the office", "2026-07-28T10:25:00Z", "2026-07-28T12:00:00Z"),
        ];
        assert_eq!(move_ends(&stale, &m), (None, Some("the office")));
    }

    /// The dossier opens on who "you" are, names a visit only by a name the
    /// owner gave its place, and says a move from one named place to another
    /// in words. Each of these reached the day page as written: the owner
    /// listed as a companion, a visit logged at its bare coordinates, a move
    /// given in kilometers at so many km/h.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn dossier_names_you_and_only_named_places(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 7, 28).unwrap();
        let (start_str, end_str) = day_boundaries_utc(date, Some("UTC"));

        sqlx::query("INSERT INTO wiki_people (id, name) VALUES ('person_me', 'David Okafor')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE app_user_profile SET self_person_id = 'person_me'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO wiki_places (id, name, latitude, longitude, is_named) VALUES \
             ('place_cafe', 'the Hayes cafe', 10.00, -140.00, true), \
             ('place_office', 'the office', 10.108, -140.00, true), \
             ('place_stub', 'Location 10.1500, -140.0000', 10.15, -140.00, false)",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (i, (place, lat, s, e)) in [
            ("place_cafe", 10.00, "09:00", "10:00"),
            ("place_office", 10.108, "10:25", "12:00"),
            ("place_stub", 10.15, "15:00", "16:00"),
        ]
        .iter()
        .enumerate()
        {
            sqlx::query(
                "INSERT INTO data_location_visit \
                 (id, latitude, longitude, started_at, ended_at, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, -140.00, $3::timestamptz, $4::timestamptz, $1, 'location_visit', 'ios')",
            )
            .bind(format!("visit_{i}"))
            .bind(lat)
            .bind(format!("2026-07-28T{s}:00Z"))
            .bind(format!("2026-07-28T{e}:00Z"))
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at) \
                 VALUES ($1, 'place', $2, 'data_location_visit', $3, 'location', $4::timestamptz)",
            )
            .bind(format!("ref_{i}"))
            .bind(place)
            .bind(format!("visit_{i}"))
            .bind(format!("2026-07-28T{s}:00Z"))
            .execute(&pool)
            .await
            .unwrap();
        }
        // Twenty minutes north at ten metres a second: about twelve kilometres.
        for i in 0..=20 {
            sqlx::query(
                "INSERT INTO data_location_point \
                 (id, latitude, longitude, occurred_at, speed, source_stream_id, source_table, source_provider) \
                 VALUES ($1, $2, -140.00, '2026-07-28T10:00:00Z'::timestamptz + make_interval(mins => $3), \
                         10.0, $1, 'location_point', 'ios')",
            )
            .bind(format!("pt_{i}"))
            .bind(10.00 + 0.0054 * i as f64)
            .bind(i)
            .execute(&pool)
            .await
            .unwrap();
        }

        let dossier = build_dossier(&pool, date, &start_str, &end_str, Some("UTC"), None)
            .await
            .unwrap();
        println!("{dossier}");

        assert!(dossier.starts_with("<you>\nThis is David Okafor's day"), "who you are comes first");
        assert!(dossier.contains("- [visit] 09:00–10:00 — the Hayes cafe"));
        assert!(dossier.contains("- [visit] 15:00–16:00 — an unnamed place"));
        assert!(!dossier.contains("Location 10."), "a coordinate stub is not a name");
        assert!(
            dossier.contains("- [movement] 10:00–10:20 — moving, across town, from the Hayes cafe to the office"),
            "a move between two named places says so, in words"
        );
        assert!(!dossier.contains("km"), "no distance reaches the detective");
    }

    /// The prompt keeps the JSON the store reads, and hands the model no
    /// number to copy: its examples were "six messages with Maya" and "heart
    /// rate mid-70s", and summaries came back saying exactly that.
    #[test]
    fn the_prompt_keeps_its_shape_and_gives_no_numbers_to_copy() {
        assert!(SEGMENT_PROMPT.contains(
            r#"[{"start": "HH:MM", "end": "HH:MM", "label": "Brief label", "summary": "#
        ));
        assert!(SEGMENT_PROMPT.contains(r#""topics": ["2-4 lowercase topical tags"]}]"#));
        assert!(SEGMENT_PROMPT.contains("<you> block"), "the owner is named, so never a companion");
        for leak in ["km/h", "heart rate", "six messages", "Maya"] {
            assert!(!SEGMENT_PROMPT.contains(leak), "the prompt still carries {leak:?}");
        }
        assert!(SEGMENT_PROMPT.contains("No distances, speeds, coordinates or message counts"));
    }

    #[test]
    fn a_backlog_runs_oldest_first_and_refuses_a_backwards_range() {
        let d = |m: u32, day: u32| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        assert_eq!(days_between(d(9, 29), d(10, 2)).unwrap(), vec![d(9, 29), d(9, 30), d(10, 1), d(10, 2)]);
        assert_eq!(days_between(d(10, 4), d(10, 4)).unwrap(), vec![d(10, 4)]);
        assert!(days_between(d(10, 4), d(10, 1)).is_err());
    }

    /// A forced re-cut forgets the fingerprint, and a day with too little in it
    /// stops before any model call — every step's SQL runs against the schema.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_recut_of_a_thin_day_makes_no_model_call(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 7, 29).unwrap();
        get_or_create_day(&pool, date).await.unwrap();
        sqlx::query("UPDATE wiki_days SET sources_fingerprint = 'old' WHERE date = $1")
            .bind(date)
            .execute(&pool)
            .await
            .unwrap();

        let r = recut_day(&pool, date).await.expect("the re-cut's own SQL must run");
        assert_eq!(r, Recut { sessions: 0, events: 0, gap_ops: 0 });
        let fp: Option<String> =
            sqlx::query_scalar("SELECT sources_fingerprint FROM wiki_days WHERE date = $1")
                .bind(date)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(fp, None, "the fingerprint is forgotten so a changed day really is re-cut");
    }

    /// Runs narration's SQL against the schema the migrations actually build.
    ///
    /// `sqlx::query_as` is untyped, so a renamed column dies at RUNTIME, not
    /// build time — and it did: after the 2026-08-17 renames, the events query
    /// here still selected `start_time`, so `narrate_day` errored every night
    /// and no day was ever narrated (the door's "a page will be waiting for
    /// you" was silently false). An empty past day exercises the lock, the
    /// `narrated_at` read, the page guards and every query the writer
    /// assembles from, and must come back `NotEnough` before any model call,
    /// never `Err`.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn narrate_day_sql_matches_schema(pool: sqlx::PgPool) {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 8, 25).unwrap();
        let out = narrate_day(&pool, date)
            .await
            .expect("narration must not die on its own SQL");
        assert!(matches!(out, NarrateOutcome::NotEnough), "an empty day earns no story: {out:?}");
    }

    /// Give a page a CRDT, the state a page is in once the editor has opened
    /// it.
    async fn open_in_editor(pool: &PgPool, page_id: &str) {
        sqlx::query("UPDATE app_pages SET yjs_state = '\\x010203'::bytea WHERE id = $1")
            .bind(page_id)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn page_row(pool: &PgPool, page_id: &str) -> (String, Option<Vec<u8>>) {
        sqlx::query_as("SELECT content, yjs_state FROM app_pages WHERE id = $1")
            .bind(page_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// A page nobody has opened takes each new draft, and the draft is
    /// recorded as what the server last wrote, so a later difference between
    /// the two says somebody changed the page.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_nobody_opened_takes_the_new_draft(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 8, 24).unwrap();
        let day = get_or_create_day(&pool, date).await.unwrap();
        let first = save_day_article(&pool, &day.id, date, "First draft.").await.unwrap();
        assert_eq!(first, SaveOutcome::Created);
        let second = save_day_article(&pool, &day.id, date, "Second draft, after the re-cut.")
            .await
            .unwrap();
        assert_eq!(second, SaveOutcome::Replaced);

        let page = day_page(&pool, date).await.unwrap().expect("the day has its page");
        assert_eq!(page_row(&pool, &page.page_id).await.0, "Second draft, after the re-cut.");
        let machine: Option<String> =
            sqlx::query_scalar("SELECT machine_text FROM wiki_articles WHERE id = $1")
                .bind(&page.article_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(machine.as_deref(), Some("Second draft, after the re-cut."));
        assert!(!page.has_your_edits, "a page only the server wrote holds none of theirs");
        assert!(article_state(&pool, &page).await.2.is_some(), "and the day has its stamp");
    }

    /// A page that has been opened in the editor is never written through
    /// the pool, whenever it was opened.
    ///
    /// THE FAILURE CLASS: **a pool write over a page with a CRDT forks it.**
    /// The write has to null `yjs_state` so the server reseeds the doc, and a
    /// reseeded doc is a new lineage. An editor tab still open holds the old
    /// doc and saves it straight back over the draft; a browser whose
    /// IndexedDB holds the old lineage merges it in, and the page carries two
    /// copies of its text. Opening a page once is enough to make it so, so
    /// the page is kept, and the owner's Rewrite this page is the write that
    /// goes through the CRDT.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn an_opened_page_is_never_written_through_the_pool(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 8, 26).unwrap();
        let day = get_or_create_day(&pool, date).await.unwrap();
        save_day_article(&pool, &day.id, date, "First draft.")
            .await
            .unwrap();
        let article = crate::api::wiki_articles::get_article(&pool, "day", &day.id)
            .await
            .unwrap()
            .expect("the first narration creates the article");

        open_in_editor(&pool, &article.page_id).await;
        let kept = save_day_article(&pool, &day.id, date, "Second draft, after the re-cut.")
            .await
            .unwrap();
        assert_eq!(kept, SaveOutcome::KeptOpened);

        let (content, state) = page_row(&pool, &article.page_id).await;
        assert_eq!(content, "First draft.", "an opened page keeps its text");
        assert!(state.is_some(), "and its CRDT, which open editors share");
    }

    /// A page narration writes lands with its edition and the day's stamp,
    /// or not at all.
    ///
    /// THE FAILURE CLASS: **a written page that nothing records.** Written
    /// apart, a failure after the page landed left the day unstamped, so the
    /// queue paid for the day again and wrote over the page; and a page whose
    /// edition was not recorded reads as holding the owner's edits. Here the
    /// stamp is refused, and neither a first page nor a replacement may land
    /// without it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_lands_with_its_edition_and_stamp_or_not_at_all(pool: PgPool) {
        let first = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        let first_day = get_or_create_day(&pool, first).await.unwrap();
        let again = NaiveDate::from_ymd_opt(2026, 8, 30).unwrap();
        let again_day = get_or_create_day(&pool, again).await.unwrap();
        save_day_article(&pool, &again_day.id, again, "First draft.")
            .await
            .unwrap();
        let page = day_page(&pool, again).await.unwrap().unwrap();

        for stmt in [
            "CREATE FUNCTION refuse_stamps() RETURNS trigger LANGUAGE plpgsql \
             AS $$ BEGIN RAISE EXCEPTION 'no stamps'; END $$",
            "CREATE TRIGGER refuse_stamps BEFORE UPDATE ON wiki_days FOR EACH ROW \
             WHEN (NEW.narrated_at IS DISTINCT FROM OLD.narrated_at) \
             EXECUTE FUNCTION refuse_stamps()",
        ] {
            sqlx::query(stmt).execute(&pool).await.unwrap();
        }

        assert!(save_day_article(&pool, &first_day.id, first, "A first page.").await.is_err());
        assert!(
            crate::api::wiki_articles::get_article(&pool, "day", &first_day.id)
                .await
                .unwrap()
                .is_none(),
            "no page without its stamp"
        );

        assert!(save_day_article(&pool, &again_day.id, again, "Second draft.").await.is_err());
        assert_eq!(page_row(&pool, &page.page_id).await.0, "First draft.");
        let (machine, _, _) = article_state(&pool, &page).await;
        assert_eq!(machine.as_deref(), Some("First draft."), "nor an edition for a page not written");
    }

    /// The day article someone has written in is never re-drafted over.
    ///
    /// Without this a person who fixed one sentence in a day article lost it
    /// on the next nightly pass, with nothing in the UI to say a thing had
    /// happened: narration is a first draft of the whole page, and the day
    /// is excluded from the editor that diffs its output against the live
    /// text.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_day_someone_has_written_in_is_not_redrafted_over(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 8, 28).unwrap();
        let day = get_or_create_day(&pool, date).await.unwrap();
        save_day_article(&pool, &day.id, date, "First draft.")
            .await
            .unwrap();
        let article = crate::api::wiki_articles::get_article(&pool, "day", &day.id)
            .await
            .unwrap()
            .unwrap();

        // They change a sentence. `note_human_edit` stamps the article; the
        // page keeps their text.
        sqlx::query("UPDATE wiki_articles SET last_human_edit_at = now() WHERE id = $1")
            .bind(&article.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE app_pages SET content = $2 WHERE id = $1")
            .bind(&article.page_id)
            .bind("First draft. I was actually at the coast.")
            .execute(&pool)
            .await
            .unwrap();

        let kept = save_day_article(&pool, &day.id, date, "A completely different second draft.")
            .await
            .unwrap();
        assert_eq!(kept, SaveOutcome::KeptYourEdits);

        assert_eq!(
            page_row(&pool, &article.page_id).await.0,
            "First draft. I was actually at the coast.",
            "their correction must survive the next night's narration"
        );
    }

    /// Every refusal narration can make before writing costs no model call,
    /// and only a day that has its page is stamped.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn narration_refuses_before_any_model_call(pool: PgPool) {
        let stamped = |date: NaiveDate| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
                    "SELECT narrated_at FROM wiki_days WHERE date = $1",
                )
                .bind(date)
                .fetch_optional(&pool)
                .await
                .unwrap()
                .flatten()
                .is_some()
            }
        };

        // Written once already.
        let written = NaiveDate::from_ymd_opt(2026, 8, 20).unwrap();
        get_or_create_day(&pool, written).await.unwrap();
        sqlx::query("UPDATE wiki_days SET narrated_at = now() WHERE date = $1")
            .bind(written)
            .execute(&pool)
            .await
            .unwrap();
        let out = narrate_day(&pool, written).await.unwrap();
        assert!(matches!(out, NarrateOutcome::AlreadyWritten), "{out:?}");

        // Not over anywhere yet.
        let ahead = chrono::Utc::now().date_naive() + chrono::Duration::days(2);
        let out = narrate_day(&pool, ahead).await.unwrap();
        assert!(matches!(out, NarrateOutcome::NotOver), "{out:?}");
        assert!(!stamped(ahead).await);

        // Another writer holds the day: nothing happens and nothing is
        // stamped, so the queue offers it again.
        let held = NaiveDate::from_ymd_opt(2026, 8, 21).unwrap();
        let lock = try_lock_day(&pool, held).await.unwrap().expect("a free day");
        let out = narrate_day(&pool, held).await.unwrap();
        assert!(matches!(out, NarrateOutcome::Busy), "{out:?}");
        assert!(!stamped(held).await);
        lock.release().await;

        // A page that has been opened, on a day with no stamp (a page an
        // older server wrote, say), is kept before the writer runs (a day
        // with no record would otherwise come back NotEnough), and the day is
        // stamped: it has its page.
        let opened = NaiveDate::from_ymd_opt(2026, 8, 22).unwrap();
        let day = get_or_create_day(&pool, opened).await.unwrap();
        save_day_article(&pool, &day.id, opened, "First draft.")
            .await
            .unwrap();
        sqlx::query("UPDATE wiki_days SET narrated_at = NULL WHERE id = $1")
            .bind(&day.id)
            .execute(&pool)
            .await
            .unwrap();
        let page = day_page(&pool, opened).await.unwrap().unwrap();
        open_in_editor(&pool, &page.page_id).await;
        let out = narrate_day(&pool, opened).await.unwrap();
        assert!(matches!(out, NarrateOutcome::Kept(SaveOutcome::KeptOpened)), "{out:?}");
        assert!(stamped(opened).await);
    }

    /// The setup pass's write by explicit date: a day without substance is
    /// skipped before any model call and left unstamped, and a day that has
    /// a page keeps it, also the unopened draft narration would replace.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_requested_day_is_written_once_and_only_with_substance(pool: PgPool) {
        let narrated_at = |date: NaiveDate| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
                    "SELECT narrated_at FROM wiki_days WHERE date = $1",
                )
                .bind(date)
                .fetch_optional(&pool)
                .await
                .unwrap()
                .flatten()
            }
        };
        let ai_calls = || {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM app_ai_calls WHERE feature = ANY($1)")
                    .bind(crate::api::day_article::AI_FEATURES.to_vec())
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };

        // Nothing to write from: no model call, and no stamp, so the day can
        // still be written once its record arrives.
        let thin = NaiveDate::from_ymd_opt(2026, 8, 12).unwrap();
        let out = write_day_page(&pool, thin).await.unwrap();
        assert!(matches!(out, NarrateOutcome::NotEnough), "{out:?}");
        assert_eq!(narrated_at(thin).await, None);
        assert_eq!(ai_calls().await, 0);

        // A draft an older server wrote, never opened, and no stamp:
        // narration would write over it; a requested write leaves it.
        let drafted = NaiveDate::from_ymd_opt(2026, 8, 13).unwrap();
        let day = get_or_create_day(&pool, drafted).await.unwrap();
        save_day_article(&pool, &day.id, drafted, OLD_PAGE).await.unwrap();
        sqlx::query("UPDATE wiki_days SET narrated_at = NULL WHERE id = $1")
            .bind(&day.id)
            .execute(&pool)
            .await
            .unwrap();
        let page = day_page(&pool, drafted).await.unwrap().unwrap();
        let out = write_day_page(&pool, drafted).await.unwrap();
        assert!(matches!(out, NarrateOutcome::AlreadyWritten), "{out:?}");
        assert_eq!(page_row(&pool, &page.page_id).await.0, OLD_PAGE);

        // Written already: left as it is.
        sqlx::query("UPDATE wiki_days SET narrated_at = now() WHERE id = $1")
            .bind(&day.id)
            .execute(&pool)
            .await
            .unwrap();
        let out = write_day_page(&pool, drafted).await.unwrap();
        assert!(matches!(out, NarrateOutcome::AlreadyWritten), "{out:?}");
        assert_eq!(ai_calls().await, 0);
    }

    /// A day has one writer at a time, across connections, and a writer that
    /// goes away without a word lets the day go.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_day_has_one_writer_at_a_time(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 8, 29).unwrap();
        let first = try_lock_day(&pool, date).await.unwrap().expect("a free day");
        assert!(
            try_lock_day(&pool, date).await.unwrap().is_none(),
            "a second writer is refused while the first holds the day"
        );
        let other = try_lock_day(&pool, date.succ_opt().unwrap())
            .await
            .unwrap()
            .expect("another day is its own");

        // Dropped, not released: closing the connection is what lets go, so
        // allow the server a moment to notice.
        drop(first);
        let mut again = None;
        for _ in 0..50 {
            again = try_lock_day(&pool, date).await.unwrap();
            if again.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let again = again.expect("dropping the lock lets the day go");
        again.release().await;
        let last = try_lock_day(&pool, date)
            .await
            .unwrap()
            .expect("releasing it lets the day go at once");
        last.release().await;
        other.release().await;
    }

    // ── Rewrite this page ────────────────────────────────────────────────────

    const OLD_PAGE: &str = "You met Nick at the market.\n\n## The market\n\nThe stall ran out of figs by noon.\n";
    const NEW_PAGE: &str = "You walked to the harbour with David Okafor.\n\n## The harbour\n\nThe ferry left late, and you waited on the wall.\n";
    const SHORT_OLD_PAGE: &str = "You stayed in and wrote to Nick.\n\nYou told him the figs were gone by noon.[^ev-1]\n\n[^ev-1]: Message · 9:00 AM\n";
    const SHORT_NEW_PAGE: &str = "You stayed in, wrote to Nick, and talked with David Okafor.\n\nDavid said the ferry had left late.[^ev-1]\n\n[^ev-1]: Transcript · tr_a\n";

    /// A past day whose page the server wrote and nobody opened: the state
    /// the nightly narration leaves a day in.
    async fn rewritable_day(
        pool: &PgPool,
        date: NaiveDate,
    ) -> (crate::server::yjs::YjsState, DayPage) {
        let day = get_or_create_day(pool, date).await.unwrap();
        let saved = save_day_article(pool, &day.id, date, OLD_PAGE).await.unwrap();
        assert_eq!(saved, SaveOutcome::Created);
        sqlx::query(
            "UPDATE wiki_days SET narrated_at = now() - interval '30 days', \
             start_timezone = 'UTC' WHERE id = $1",
        )
        .bind(&day.id)
        .execute(pool)
        .await
        .unwrap();
        let page = day_page(pool, date).await.unwrap().expect("the day has its page");
        (crate::server::yjs::YjsState::new(pool.clone()), page)
    }

    async fn version_count(pool: &PgPool, page_id: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM app_page_versions WHERE page_id = $1")
            .bind(page_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn article_state(
        pool: &PgPool,
        page: &DayPage,
    ) -> (
        Option<String>,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) {
        sqlx::query_as(
            "SELECT a.machine_text, a.last_human_edit_at, d.narrated_at \
             FROM wiki_articles a JOIN wiki_days d ON d.id = a.subject_id WHERE a.id = $1",
        )
        .bind(&page.article_id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    #[test]
    fn a_whole_page_has_an_abstract_and_a_section() {
        assert!(is_whole_page(OLD_PAGE, OLD_PAGE));
        assert!(is_whole_page(
            "A day by the sea.[^ev-1]\n\n## The beach[^cx-1]\n\nYou swam.\n\n[^ev-1]: Transcript · tr_a\n[^cx-1]: 9:00 AM",
            OLD_PAGE
        ));
        assert!(!is_whole_page("A day by the sea, and nothing under it.\n", OLD_PAGE), "an Abstract alone");
        assert!(!is_whole_page("## The beach\n\nYou swam.\n", OLD_PAGE), "a section with no Abstract");
        assert!(!is_whole_page("\n", OLD_PAGE), "what a draft whose every sentence went comes back as");
        assert!(!is_whole_page(SHORT_NEW_PAGE, OLD_PAGE), "a short draft over a page with sections");
    }

    #[test]
    fn a_short_draft_replaces_a_short_page() {
        assert!(is_whole_page(SHORT_NEW_PAGE, SHORT_OLD_PAGE));
        assert!(is_whole_page(NEW_PAGE, SHORT_OLD_PAGE), "a draft with sections replaces a short page too");
        assert!(!is_whole_page("A day by the sea, and nothing under it.\n", SHORT_OLD_PAGE), "an Abstract alone");
        assert!(
            !is_whole_page("A day by the sea.[^ev-1]\n\n[^ev-1]: Transcript · tr_a\n", SHORT_OLD_PAGE),
            "an Abstract and its footnote"
        );
        assert!(!is_whole_page("\n", SHORT_OLD_PAGE));
    }

    /// The time limit ends a writer that never answers, as a rewrite that
    /// changed nothing (no draft, so nothing was written), and passes a draft
    /// or an empty day through untouched. It is the only limit on a rewrite:
    /// `rewrite_day_page` hands the draft to `apply_day_rewrite` outside it,
    /// and the server's task awaits the rewrite with none of its own.
    #[tokio::test]
    async fn only_the_writer_is_timed() {
        let limit = std::time::Duration::from_millis(20);
        let hung = draft_within(limit, std::future::pending::<Result<Option<String>>>()).await;
        assert!(matches!(hung, Err(RewriteOutcome::Failed(_))), "{hung:?}");

        let drafted = draft_within(limit, async { Ok(Some(NEW_PAGE.to_string())) }).await;
        assert_eq!(drafted, Ok(NEW_PAGE.to_string()));
        let empty = draft_within(limit, async { Ok(None) }).await;
        assert_eq!(empty, Err(RewriteOutcome::NotEnough));
        let broke = draft_within(limit, async { Err(crate::Error::Other("scout fell over".into())) }).await;
        assert_eq!(broke, Err(RewriteOutcome::Failed("scout fell over".into())));
    }

    /// The rewrite replaces the page, keeps the old one where putting it back
    /// undoes the rewrite, credits the change to the server, and leaves the
    /// owner's notes alone.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_rewrite_replaces_the_page_and_keeps_the_old_one(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        let note = crate::api::wiki_notes::create_note(
            &pool,
            "day",
            &page.day_id,
            "memo",
            "Figs again next week.",
            Some(&serde_json::json!({"quote": "The stall ran out of figs by noon.", "sentence": 0})),
        )
        .await
        .unwrap();

        let before = yjs.read_text(&page.page_id).await.unwrap();
        assert_eq!(before, OLD_PAGE);
        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, false).await;
        let RewriteOutcome::Rewritten {
            before_version,
            after_version,
        } = out
        else {
            panic!("{out:?}");
        };
        let after_version = after_version.expect("the rewrite's own version");

        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), NEW_PAGE);
        assert_eq!(
            page_row(&pool, &page.page_id).await.0,
            NEW_PAGE,
            "saved at once, so the day page reads the new text"
        );

        // The page as it was, kept as a restore point.
        let (by, description, snapshot): (String, Option<String>, Vec<u8>) = sqlx::query_as(
            "SELECT created_by, description, yjs_snapshot FROM app_page_versions \
             WHERE page_id = $1 AND version_number = $2",
        )
        .bind(&page.page_id)
        .bind(before_version)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(crate::api::pages::is_restore_point(&by, description.as_deref()));
        assert_eq!(crate::server::yjs::extract_text_content(&snapshot), OLD_PAGE);

        let by: String = sqlx::query_scalar(
            "SELECT created_by FROM app_page_versions WHERE page_id = $1 AND version_number = $2",
        )
        .bind(&page.page_id)
        .bind(after_version)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(by, "ai", "the change is the server's");

        // History shows the rewrite once, the server's, and its undo is the
        // restore point.
        let history = crate::api::wiki_articles::get_article_history(&pool, "day", &page.day_id)
            .await
            .unwrap();
        assert_eq!(history.len(), 1, "{history:?}");
        assert_eq!(history[0].author, "ai");
        assert_eq!(history[0].version_number, after_version);
        assert_eq!(history[0].before_version, Some(before_version));
        assert!(history[0].is_current);

        // The edition is recorded and the day restamped.
        let (machine, human, narrated) = article_state(&pool, &page).await;
        assert_eq!(machine.as_deref(), Some(NEW_PAGE));
        assert!(human.is_none());
        assert!(narrated.unwrap() > chrono::Utc::now() - chrono::Duration::minutes(5));

        // The note is untouched: the page places it by its own words.
        let notes = crate::api::wiki_notes::list_notes(&pool, "day", &page.day_id, true)
            .await
            .unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].id, note.id);
        assert_eq!(notes[0].body, note.body);
        assert_eq!(notes[0].anchor, note.anchor);

        // Putting the restore point back undoes the rewrite, and the page then
        // holds the owner's choice: the next rewrite asks first.
        let reverted =
            crate::api::wiki_maintainer::revert_article(&pool, &yjs, "day", &page.day_id, before_version)
                .await
                .unwrap();
        assert!(
            matches!(reverted, crate::api::wiki_maintainer::RevertOutcome::Changed { saved: true, .. }),
            "the page says something else now: {reverted:?}"
        );
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), OLD_PAGE);
        assert!(day_page(&pool, date).await.unwrap().unwrap().has_your_edits);
    }

    /// A rewrite whose save fails is a rewrite made: the page reads the new
    /// text, its version and edition hold the new text, and the save lands
    /// once the database takes writes again.
    ///
    /// THE FAILURE CLASS: **a write that is on the page but not saved, then
    /// read back from the database.** A day page nobody opened has no CRDT
    /// state saved (`yjs_state IS NULL`), the same as a page rewritten
    /// outside the editor. Taken for one, the next read rebuilds the doc from
    /// the old text, the rewrite's version holds the OLD page, and the first
    /// editor to open it saves the old page over the new one.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_rewrite_that_could_not_be_saved_yet_is_kept(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 13).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        let before = yjs.read_text(&page.page_id).await.unwrap();
        assert!(page_row(&pool, &page.page_id).await.1.is_none(), "a page nobody opened");

        // The database answers reads and refuses page saves.
        for stmt in [
            "CREATE FUNCTION refuse_page_saves() RETURNS trigger LANGUAGE plpgsql \
             AS $$ BEGIN RAISE EXCEPTION 'disk full'; END $$",
            "CREATE TRIGGER refuse_page_saves BEFORE UPDATE ON app_pages FOR EACH ROW \
             WHEN (NEW.yjs_state IS NOT NULL) EXECUTE FUNCTION refuse_page_saves()",
        ] {
            sqlx::query(stmt).execute(&pool).await.unwrap();
        }

        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, false).await;
        assert_eq!(out, RewriteOutcome::NotSaved);
        assert_eq!(page_row(&pool, &page.page_id).await.0, OLD_PAGE, "not saved yet");
        assert_eq!(
            yjs.read_text(&page.page_id).await.unwrap(),
            NEW_PAGE,
            "a read while the save waits gets the new page"
        );

        let after: Vec<u8> = sqlx::query_scalar(
            "SELECT yjs_snapshot FROM app_page_versions \
             WHERE page_id = $1 AND created_by = 'ai' ORDER BY version_number DESC LIMIT 1",
        )
        .bind(&page.page_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(crate::server::yjs::extract_text_content(&after), NEW_PAGE);
        let (machine, _, narrated) = article_state(&pool, &page).await;
        assert_eq!(machine.as_deref(), Some(NEW_PAGE));
        assert!(narrated.unwrap() > chrono::Utc::now() - chrono::Duration::minutes(5));

        sqlx::query("DROP TRIGGER refuse_page_saves ON app_pages")
            .execute(&pool)
            .await
            .unwrap();
        yjs.flush_pending_saves().await;
        let (content, state) = page_row(&pool, &page.page_id).await;
        assert_eq!(content, NEW_PAGE, "the queued save lands");
        assert_eq!(crate::server::yjs::extract_text_content(&state.unwrap()), NEW_PAGE);
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), NEW_PAGE);
    }

    /// FAIL CLOSED: a rewrite that cannot keep the page as it was does not
    /// replace it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_rewrite_that_cannot_keep_the_old_page_changes_nothing(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 2).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        // A page no version holds (narrated before its first draft was kept
        // as one), so the rewrite has a restore point to cut.
        sqlx::query("DELETE FROM app_page_versions WHERE page_id = $1")
            .bind(&page.page_id)
            .execute(&pool)
            .await
            .unwrap();
        let was = article_state(&pool, &page).await;
        let versions = version_count(&pool, &page.page_id).await;
        for stmt in [
            "CREATE FUNCTION refuse_versions() RETURNS trigger LANGUAGE plpgsql \
             AS $$ BEGIN RAISE EXCEPTION 'no versions'; END $$",
            "CREATE TRIGGER refuse_versions BEFORE INSERT ON app_page_versions \
             FOR EACH ROW EXECUTE FUNCTION refuse_versions()",
        ] {
            sqlx::query(stmt).execute(&pool).await.unwrap();
        }

        let before = yjs.read_text(&page.page_id).await.unwrap();
        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, false).await;
        assert!(matches!(out, RewriteOutcome::Failed(_)), "{out:?}");

        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), OLD_PAGE);
        assert_eq!(page_row(&pool, &page.page_id).await.0, OLD_PAGE);
        assert_eq!(version_count(&pool, &page.page_id).await, versions);
        assert_eq!(article_state(&pool, &page).await, was, "nothing about the day moved");
    }

    /// A page that changed while the server was writing is left as it is,
    /// with nothing cut.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_page_that_changed_while_writing_is_left_as_it_is(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 3).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        let before = yjs.read_text(&page.page_id).await.unwrap();
        let versions = version_count(&pool, &page.page_id).await;

        // Someone adds a line while the writer works.
        let typed = format!("{OLD_PAGE}\nYou bought the last of the pears.\n");
        yjs.replace_text(&page.page_id, &before, &typed).await.unwrap();

        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, false).await;
        assert_eq!(out, RewriteOutcome::EditedWhileWriting);
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), typed);
        assert_eq!(version_count(&pool, &page.page_id).await, versions);

        // The text can come back to what it was and the edit still count: the
        // owner's stamp landed while the server was writing, and they had not
        // agreed to a rewrite over their words.
        let date = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        let before = yjs.read_text(&page.page_id).await.unwrap();
        sqlx::query("UPDATE wiki_articles SET last_human_edit_at = now() WHERE id = $1")
            .bind(&page.article_id)
            .execute(&pool)
            .await
            .unwrap();
        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, false).await;
        assert_eq!(out, RewriteOutcome::EditedWhileWriting);
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), OLD_PAGE);
    }

    /// A draft too thin to stand for the day is refused, page untouched.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_thin_draft_is_refused(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        let before = yjs.read_text(&page.page_id).await.unwrap();
        let versions = version_count(&pool, &page.page_id).await;
        let out = apply_day_rewrite(
            &pool,
            &yjs,
            &page,
            "UTC",
            &before,
            "A day by the sea, and nothing under it.\n",
            false,
        )
        .await;
        assert_eq!(out, RewriteOutcome::ThinDraft);
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), OLD_PAGE);
        assert_eq!(version_count(&pool, &page.page_id).await, versions);
    }

    /// With their consent the rewrite replaces the owner's words, and clears
    /// their stamp, unless an edit landed after the write: that one is on the
    /// new page, and the next rewrite asks again.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_owners_stamp_is_cleared_only_when_nothing_newer_landed(pool: PgPool) {
        for (date, stamp, kept) in [
            (NaiveDate::from_ymd_opt(2026, 9, 6).unwrap(), "now() - interval '1 day'", false),
            // Stands in for an edit typed on the new page a moment after the
            // write, which the rewrite must not erase.
            (NaiveDate::from_ymd_opt(2026, 9, 7).unwrap(), "now() + interval '1 hour'", true),
        ] {
            let (yjs, page) = rewritable_day(&pool, date).await;
            sqlx::query(&format!(
                "UPDATE wiki_articles SET last_human_edit_at = {stamp} WHERE id = $1"
            ))
            .bind(&page.article_id)
            .execute(&pool)
            .await
            .unwrap();
            let page = day_page(&pool, date).await.unwrap().unwrap();
            assert!(page.has_your_edits);

            let before = yjs.read_text(&page.page_id).await.unwrap();
            let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, true).await;
            assert!(matches!(out, RewriteOutcome::Rewritten { .. }), "{out:?}");
            let (_, human, _) = article_state(&pool, &page).await;
            assert_eq!(human.is_some(), kept, "{stamp}");
        }
    }

    /// What counts as the owner's words on a day page.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn what_counts_as_your_edits(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
        let (_yjs, page) = rewritable_day(&pool, date).await;
        assert!(!page.has_your_edits);

        // Text that is no longer what the server wrote: a chat edit, say,
        // which stamps nothing.
        sqlx::query("UPDATE app_pages SET content = content || 'You also swam.' WHERE id = $1")
            .bind(&page.page_id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(day_page(&pool, date).await.unwrap().unwrap().has_your_edits);

        // Upkeep turned off.
        let date = NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
        let (_yjs, page) = rewritable_day(&pool, date).await;
        sqlx::query("UPDATE wiki_articles SET maintenance = 'never' WHERE id = $1")
            .bind(&page.article_id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(day_page(&pool, date).await.unwrap().unwrap().has_your_edits);

        // A page from before narration recorded its edition. Untouched, it
        // holds only the server's words; once anything has versioned it (a
        // chat edit, a version put back, a browser save, none sure to leave
        // a stamp), it may hold theirs.
        let date = NaiveDate::from_ymd_opt(2026, 9, 12).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        sqlx::query("UPDATE wiki_articles SET machine_text = NULL WHERE id = $1")
            .bind(&page.article_id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(!day_page(&pool, date).await.unwrap().unwrap().has_your_edits);
        let written = yjs
            .apply_text_edit(&page.page_id, "figs", "pears")
            .await
            .expect("a chat edit")
            .after
            .expect("saved");
        crate::api::pages::cut_version(&pool, &page.page_id, &written, "ai", None)
            .await
            .expect("its version");
        let now = day_page(&pool, date).await.unwrap().unwrap();
        assert!(now.has_your_edits, "a chat edit stamps nothing, and still counts");
    }

    /// Every refusal the rewrite can make before writing costs no model
    /// call; with consent, a day with nothing in its record goes as far as
    /// the writer, which finds too little and calls nothing.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_rewrite_is_refused_before_any_model_call(pool: PgPool) {
        let yjs = crate::server::yjs::YjsState::new(pool.clone());

        let bare = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        get_or_create_day(&pool, bare).await.unwrap();
        let lock = try_lock_day(&pool, bare).await.unwrap().unwrap();
        assert_eq!(rewrite_day_page(&pool, &yjs, bare, false, lock).await, RewriteOutcome::NoPage);

        let ahead = chrono::Utc::now().date_naive() + chrono::Duration::days(2);
        let lock = try_lock_day(&pool, ahead).await.unwrap().unwrap();
        assert_eq!(rewrite_day_page(&pool, &yjs, ahead, true, lock).await, RewriteOutcome::NotOver);

        let date = NaiveDate::from_ymd_opt(2026, 9, 11).unwrap();
        let (yjs, page) = rewritable_day(&pool, date).await;
        sqlx::query("UPDATE wiki_articles SET last_human_edit_at = now() WHERE id = $1")
            .bind(&page.article_id)
            .execute(&pool)
            .await
            .unwrap();
        let lock = try_lock_day(&pool, date).await.unwrap().unwrap();
        assert_eq!(
            rewrite_day_page(&pool, &yjs, date, false, lock).await,
            RewriteOutcome::NeedsConsent
        );

        let lock = try_lock_day(&pool, date).await.unwrap().expect("the rewrite let the day go");
        assert_eq!(
            rewrite_day_page(&pool, &yjs, date, true, lock).await,
            RewriteOutcome::NotEnough
        );
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), OLD_PAGE);
    }

    // ── a day page that holds blocks ───────────────────────────────────────

    const ESCAPED_PAGE: &str = "You met Nick at the R&B night.\n\n## The night\n\nYou danced until late.\n";
    const ESCAPED_EXPORT: &str = "You met Nick at the R\\&B night.\n\n## The night\n\nYou danced until late.\n";

    /// A day's page as narration leaves it, `draft` its text and edition,
    /// and a server that moves an article to blocks at its first open.
    async fn day_moving_to_blocks(
        pool: &PgPool,
        date: NaiveDate,
        draft: &str,
    ) -> (crate::server::yjs::YjsState, DayPage) {
        let day = get_or_create_day(pool, date).await.unwrap();
        assert_eq!(save_day_article(pool, &day.id, date, draft).await.unwrap(), SaveOutcome::Created);
        sqlx::query(
            "UPDATE wiki_days SET narrated_at = now() - interval '30 days', \
             start_timezone = 'UTC' WHERE id = $1",
        )
        .bind(&day.id)
        .execute(pool)
        .await
        .unwrap();
        let page = day_page(pool, date).await.unwrap().expect("the day has its page");
        (crate::server::yjs::YjsState::with_tree_articles(pool.clone(), true), page)
    }

    /// The owner's rewrite of a day page that holds blocks goes through its
    /// document, so an editor open on it receives it, and the edition it
    /// records is what the page says, so nothing reads as the owner's.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn rewrite_of_a_tree_day_page_reaches_an_open_editor_and_leaves_no_owner_edit(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 2).unwrap();
        let (yjs, page) = day_moving_to_blocks(&pool, date, ESCAPED_PAGE).await;
        let doc = yjs.doc_cache.get_or_create(&page.page_id, &pool).await.unwrap();
        assert_eq!(doc.read().await.format(), crate::api::pages::PageFormat::Tree);
        let mut editor = doc.read().await.broadcast_tx.subscribe();

        let before = yjs.read_text(&page.page_id).await.unwrap();
        assert_eq!(before, ESCAPED_EXPORT);
        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, false).await;
        assert!(matches!(out, RewriteOutcome::Rewritten { .. }), "{out:?}");
        assert!(editor.try_recv().is_ok(), "the open editor receives the rewrite");
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), NEW_PAGE);
        assert_eq!(page_row(&pool, &page.page_id).await.0, NEW_PAGE);
        let (edition, stamp, _) = article_state(&pool, &page).await;
        assert_eq!(edition.as_deref(), Some(NEW_PAGE));
        assert!(stamp.is_none());
        assert!(!day_page(&pool, date).await.unwrap().unwrap().has_your_edits);
    }

    /// A day page holding a suggestion its owner has not accepted or
    /// rejected yet is not rewritten: the rewrite is refused as waiting on
    /// it before the writer runs, with consent or without, and a draft
    /// written over it is refused the same way, the page unchanged.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_rewrite_waits_for_the_owners_pending_suggestion(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
        let (yjs, page) = day_moving_to_blocks(&pool, date, ESCAPED_PAGE).await;
        // The owner's suggestion, which the move makes a suggestion's marks.
        sqlx::query("UPDATE app_pages SET content = $2 WHERE id = $1")
            .bind(&page.page_id)
            .bind("You met Nick at the R&B night.\n\n## The night\n\nYou danced {--until late--}{++until two++}.\n")
            .execute(&pool)
            .await
            .unwrap();
        let before = yjs.read_text(&page.page_id).await.unwrap();
        assert!(before.contains("You danced {--until late--}{++until two++}."), "{before}");
        assert!(yjs.read_tree(&page.page_id).await.is_ok(), "the page holds blocks");
        let page = day_page(&pool, date).await.unwrap().unwrap();
        assert!(page.has_your_edits);

        for consent in [false, true] {
            let lock = try_lock_day(&pool, date).await.unwrap().expect("the day is free");
            let out = rewrite_day_page(&pool, &yjs, date, consent, lock).await;
            assert_eq!(out, RewriteOutcome::SuggestionPending, "consent: {consent}");
            assert_eq!(out.code(), Some("pending_suggestion"));
        }

        let out = apply_day_rewrite(&pool, &yjs, &page, "UTC", &before, NEW_PAGE, true).await;
        assert_eq!(out, RewriteOutcome::SuggestionPending);
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), before, "nothing written");
    }

    /// A day page moved to blocks reads as the server's, with its edition
    /// and without one: neither the escapes its export writes nor the
    /// versions its move cut count as the owner's.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn has_your_edits_is_false_for_a_moved_article(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 3).unwrap();
        let (yjs, page) = day_moving_to_blocks(&pool, date, ESCAPED_PAGE).await;
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), ESCAPED_EXPORT);
        assert!(!day_page(&pool, date).await.unwrap().unwrap().has_your_edits);

        // A page from before narration recorded its edition.
        let date = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let (yjs, page) = day_moving_to_blocks(&pool, date, ESCAPED_PAGE).await;
        sqlx::query("UPDATE wiki_articles SET machine_text = NULL WHERE id = $1")
            .bind(&page.article_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), ESCAPED_EXPORT);
        assert!(!day_page(&pool, date).await.unwrap().unwrap().has_your_edits);
        assert_eq!(article_state(&pool, &page).await.0, None, "no edition stays none");
    }

    /// The edition is compared with the page as this server writes both: an
    /// edition spelled as an earlier export wrote it reads as no edit, and a
    /// sentence of the owner's still reads as one.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn has_your_edits_survives_a_changed_export(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();
        let (yjs, page) = day_moving_to_blocks(&pool, date, ESCAPED_PAGE).await;
        yjs.read_text(&page.page_id).await.unwrap();
        sqlx::query("UPDATE wiki_articles SET machine_text = $2 WHERE id = $1")
            .bind(&page.article_id)
            .bind(ESCAPED_PAGE)
            .execute(&pool)
            .await
            .unwrap();
        assert_ne!(page_row(&pool, &page.page_id).await.0, ESCAPED_PAGE);
        assert!(!day_page(&pool, date).await.unwrap().unwrap().has_your_edits);

        sqlx::query("UPDATE app_pages SET content = content || '\nYou also swam.\n' WHERE id = $1")
            .bind(&page.page_id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(day_page(&pool, date).await.unwrap().unwrap().has_your_edits);
    }

    /// Once a day page holds blocks, narration leaves it as it is: it has
    /// its document, and a write through the pool would fork it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn narration_after_the_move_keeps_the_page(pool: PgPool) {
        let date = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
        let (yjs, page) = day_moving_to_blocks(&pool, date, ESCAPED_PAGE).await;
        yjs.read_text(&page.page_id).await.unwrap();
        assert_eq!(
            save_day_article(&pool, &page.day_id, date, NEW_PAGE).await.unwrap(),
            SaveOutcome::KeptOpened
        );
        assert_eq!(page_row(&pool, &page.page_id).await.0, ESCAPED_EXPORT);
        assert_eq!(yjs.read_text(&page.page_id).await.unwrap(), ESCAPED_EXPORT);
    }

    /// Removing a day's page takes its text out of the day, keeps the writer
    /// from writing it again (also once the trash has purged the page), and
    /// is undone by putting the page back. A Write it again that cannot
    /// write leaves the removal as it was.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_removed_day_page_stays_removed_until_its_owner_says_otherwise(pool: PgPool) {
        use crate::api::trash::{self, TrashKind};
        let date: NaiveDate = "2026-01-05".parse().unwrap();
        let day = crate::api::wiki_days::get_or_create_day(&pool, date).await.unwrap();
        let article = crate::api::wiki_articles::create_article(&pool, "day", &day.id, "5 January 2026", "A quiet day.")
            .await
            .unwrap();
        let removed_at = |pool: PgPool| async move {
            sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
                "SELECT page_removed_at FROM wiki_days WHERE date = '2026-01-05'",
            )
            .fetch_one(&pool)
            .await
            .unwrap()
        };

        crate::api::pages::delete_page(&pool, &article.page_id).await.unwrap();
        let day = crate::api::wiki_days::get_or_create_day(&pool, date).await.unwrap();
        assert_eq!(day.article, None, "a page in the trash is not the day's text");
        assert!(day.page_removed_at.is_some());
        assert_eq!(day.removed_page_id.as_deref(), Some(article.page_id.as_str()));
        assert!(day_page(&pool, date).await.unwrap().is_none(), "nothing to rewrite");
        assert!(crate::api::wiki_articles::get_article_prose(&pool, "day", &day.id).await.unwrap().is_none());

        // New evidence clears `narrated_at`; the writer still writes nothing.
        sqlx::query("UPDATE wiki_days SET narrated_at = NULL WHERE date = $1").bind(date).execute(&pool).await.unwrap();
        assert!(matches!(
            narrate_day(&pool, date).await.unwrap(),
            NarrateOutcome::Kept(SaveOutcome::KeptRemoved)
        ));

        // Put back: the text and the day are as they were.
        trash::restore(&pool, TrashKind::Page, &article.page_id).await.unwrap();
        let day = crate::api::wiki_days::get_or_create_day(&pool, date).await.unwrap();
        assert_eq!(day.article.as_deref(), Some("A quiet day."));
        assert!(day.page_removed_at.is_none() && day.removed_page_id.is_none());
        assert_eq!(write_removed_day_again(&pool, date).await.unwrap(), WriteAgain::NotRemoved);

        // Write it again with nothing to write from: the day stays removed
        // and its page stays in the trash, where Put it back can reach it.
        trash::trash(&pool, TrashKind::Page, &article.page_id).await.unwrap();
        assert_eq!(write_removed_day_again(&pool, date).await.unwrap(), WriteAgain::NotEnough);
        let day = crate::api::wiki_days::get_or_create_day(&pool, date).await.unwrap();
        assert!(day.page_removed_at.is_some());
        assert_eq!(day.removed_page_id.as_deref(), Some(article.page_id.as_str()));

        // Removed and purged: no article row is left, and the marker holds.
        trash::purge_trashed(&pool, TrashKind::Page, &article.page_id).await.unwrap();
        assert!(removed_at(pool.clone()).await.is_some());
        sqlx::query("UPDATE wiki_days SET narrated_at = NULL WHERE date = $1").bind(date).execute(&pool).await.unwrap();
        assert!(matches!(
            narrate_day(&pool, date).await.unwrap(),
            NarrateOutcome::Kept(SaveOutcome::KeptRemoved)
        ));
    }
}
