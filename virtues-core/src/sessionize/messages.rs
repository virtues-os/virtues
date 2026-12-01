//! Message sessionization: messages → conversation-days, with exchanges inside.
//!
//! A message arrives as one row. A person thinks in conversations: "my messages
//! with David on Tuesday evening". This rolls each conversation's messages into
//! **sessions** of one conversation-day, written to `data_message_session`, and
//! cuts each session into **exchanges**, written to `data_session_exchange`.
//! See `agents/plan/sessions-plan.md`.
//!
//! **Boundaries.** Message timing has one clear break, overnight; inside a day
//! the gaps fall off steadily with no natural cut. So:
//!
//!   - a session splits at a recorded sleep start between two messages, or at
//!     4am in that day's time zone on a night with no sleep recorded ([`Nights`]);
//!   - an exchange splits where the gap between two messages passes the
//!     exchange gap: this server's own, fitted from its gap labels when it has
//!     enough of them ([`super::labels::fit_gap`]), else an hour;
//!   - reactions (tapbacks) are members, but never start an exchange, because
//!     they crowd the short gaps without being a turn.
//!
//! **Ids.** A session's id is minted once and carried by overlap: a re-cut
//! pairs each new session with the old one that shares the most members, and
//! that session keeps its id ([`carry`]). Backfill, deletions and new sleep data
//! all change a session's members; none of them changes its id unless the
//! session is gone. Exchanges carry their ids the same way inside their session.
//!
//! **Membership is a rule.** A message belongs to the session of its
//! conversation whose span holds its time. Nothing is written onto messages.
//!
//! **Open and closed.** A session is open while new messages can still join it.
//! It closes at the night boundary after its last message once that boundary
//! has passed and its source has delivered a message from after it: a collector
//! that was offline delivers late, and only its own rows show that it has caught
//! up. A source that stays quiet for [`CLOSE_AFTER_QUIET`] past the boundary
//! closes it too.
//!
//! **What changes when members are lost.** A carried session or exchange that
//! lost a member, or any of its words, keeps its id but drops its title,
//! summary and heading, which were written from words that are gone, and the
//! reasons on its links. A
//! session that is gone takes its links with it. Text written by a model
//! never outlives the messages it was written from.
//!
//! The cut is mechanical, like every sessionizer here: no model call. Titles,
//! summaries, headings and links are written afterwards by [`super::summaries`].

use std::collections::HashMap;

use chrono::{DateTime, Datelike as _, Duration, NaiveDate, TimeZone, Utc};
use sqlx::{PgPool, Row};

use super::carry::{carry, lost_members, lost_words, mint, overlaps};
#[cfg(test)]
use super::carry::holder;
use crate::error::Result;

/// The ontology name of a message session, and what an exchange's
/// `session_ontology` says.
pub const ONTOLOGY: &str = "message_session";

/// The exchange gap when this server has too few labels to fit its own.
pub const DEFAULT_EXCHANGE_GAP: Duration = Duration::hours(1);

/// Sleep this long or longer is a night. A shorter stretch is a nap, and a nap
/// does not end a conversation-day.
const NIGHT_SLEEP: Duration = Duration::hours(3);

/// How far either side of 4am the fallback looks for a recorded sleep start
/// belonging to the same night. A night with one splits at the sleep start
/// instead, so it does not split twice.
const NIGHT_WINDOW: Duration = Duration::hours(8);

/// How far before the earliest changed message a re-cut reaches. Every 24
/// hours hold a split, so a session that ends further back than this cannot
/// gain or lose members from the change.
const RECUT_SLACK: Duration = Duration::hours(48);

/// A session closes this long after its night boundary even if its source
/// never writes again.
const CLOSE_AFTER_QUIET: Duration = Duration::hours(48);

/// How often the background pass runs.
pub(super) const TICK: std::time::Duration = std::time::Duration::from_secs(900);

/// A pass reads rows changed since the last pass started, less this, so a row
/// committed while the last pass was reading is not missed.
pub(super) const SINCE_SLACK: Duration = Duration::minutes(5);

/// One message, as the sessionizer reads it.
#[derive(Debug, Clone)]
pub struct Msg {
    pub id: String,
    pub at: DateTime<Utc>,
    pub is_reaction: bool,
    pub is_group: bool,
    pub from_me: bool,
    pub from_name: Option<String>,
    /// The sender's phone number, address or handle, as the source gave it.
    pub from_handle: Option<String>,
    pub body: Option<String>,
    pub provider: String,
}

/// Why a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    /// A recorded sleep start.
    Sleep,
    /// 4am on a night with no sleep recorded.
    Night,
}

impl Boundary {
    fn as_str(self) -> &'static str {
        match self {
            Boundary::Sleep => "sleep",
            Boundary::Night => "night",
        }
    }
}

/// Every instant a conversation-day ends: each recorded night's sleep start,
/// and 4am on nights with none. Sorted.
#[derive(Debug, Clone, Default)]
pub struct Nights {
    splits: Vec<(DateTime<Utc>, Boundary)>,
}

impl Nights {
    /// From recorded sleep starts and the 4am of each day. A 4am with a sleep
    /// start within [`NIGHT_WINDOW`] of it is dropped: that night splits at the
    /// sleep start.
    pub fn from_parts(mut sleep_starts: Vec<DateTime<Utc>>, four_ams: Vec<DateTime<Utc>>) -> Self {
        sleep_starts.sort();
        let near_sleep = |b: DateTime<Utc>| {
            let i = sleep_starts.partition_point(|s| *s < b - NIGHT_WINDOW);
            sleep_starts.get(i).is_some_and(|s| *s <= b + NIGHT_WINDOW)
        };
        let mut splits: Vec<(DateTime<Utc>, Boundary)> = sleep_starts.iter().map(|s| (*s, Boundary::Sleep)).collect();
        splits.extend(four_ams.into_iter().filter(|b| !near_sleep(*b)).map(|b| (b, Boundary::Night)));
        splits.sort_by_key(|(t, _)| *t);
        splits.dedup_by_key(|(t, _)| *t);
        Nights { splits }
    }

    /// The nights between `from` and `to`, read from recorded sleep and each
    /// day's time zone.
    pub async fn load(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Self> {
        let sleep_starts: Vec<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT started_at FROM data_health_sleep \
             WHERE ended_at - started_at >= $1 AND started_at >= $2 AND started_at <= $3",
        )
        .bind(NIGHT_SLEEP)
        .bind(from - NIGHT_WINDOW)
        .bind(to + NIGHT_WINDOW)
        .fetch_all(pool)
        .await?;

        let mut four_ams = Vec::new();
        let mut date = (from - Duration::days(1)).date_naive();
        let last = (to + Duration::days(1)).date_naive();
        while date <= last {
            let tz = day_tz(pool, date).await?;
            if let Some(b) = tz.with_ymd_and_hms(date.year(), date.month(), date.day(), 4, 0, 0).earliest() {
                four_ams.push(b.with_timezone(&Utc));
            }
            let Some(next) = date.succ_opt() else { break };
            date = next;
        }
        Ok(Self::from_parts(sleep_starts, four_ams))
    }

    /// The first split after `t`.
    fn next_after(&self, t: DateTime<Utc>) -> Option<(DateTime<Utc>, Boundary)> {
        let i = self.splits.partition_point(|(s, _)| *s <= t);
        self.splits.get(i).copied()
    }

    /// Whether a split falls after `a` and at or before `b`.
    fn between(&self, a: DateTime<Utc>, b: DateTime<Utc>) -> bool {
        self.next_after(a).is_some_and(|(s, _)| s <= b)
    }
}

/// The zone a day is windowed in, as every reader of a day uses it.
pub(crate) async fn day_tz(pool: &PgPool, date: NaiveDate) -> Result<chrono_tz::Tz> {
    let name = crate::timezone::day_timezone(pool, date).await?;
    // An unknown zone name is read as UTC: the day still gets a boundary.
    Ok(name.parse().unwrap_or(chrono_tz::UTC))
}

/// The zone the local day holding `at` is windowed in. A day's zone is
/// looked up by its local date, and the UTC date is a day off for part of
/// every day away from UTC, so the date is checked in the zone it gives.
pub(crate) async fn zone_at(pool: &PgPool, at: DateTime<Utc>) -> Result<chrono_tz::Tz> {
    let utc_date = at.date_naive();
    let tz = day_tz(pool, utc_date).await?;
    let local_date = at.with_timezone(&tz).date_naive();
    if local_date == utc_date {
        return Ok(tz);
    }
    day_tz(pool, local_date).await
}

/// One session as a cut finds it: a range of the messages, and the exchanges
/// inside it as ranges of the same messages.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub members: std::ops::Range<usize>,
    pub exchanges: Vec<std::ops::Range<usize>>,
}

/// Cut one conversation's messages, in time order, into sessions and
/// exchanges.
pub fn cut(msgs: &[Msg], nights: &Nights, exchange_gap: Duration) -> Vec<Cut> {
    let mut out = Vec::new();
    let Some(first) = msgs.first() else { return out };
    let (mut start, mut ex_start) = (0, 0);
    let mut exchanges = Vec::new();
    // The last turn in the current session: reactions are not turns.
    let mut last_turn = (!first.is_reaction).then_some(first.at);
    for i in 1..msgs.len() {
        let cur = &msgs[i];
        if nights.between(msgs[i - 1].at, cur.at) {
            exchanges.push(ex_start..i);
            out.push(Cut { members: start..i, exchanges: std::mem::take(&mut exchanges) });
            (start, ex_start) = (i, i);
            last_turn = (!cur.is_reaction).then_some(cur.at);
            continue;
        }
        if cur.is_reaction {
            continue;
        }
        if last_turn.is_some_and(|t| cur.at - t >= exchange_gap) {
            exchanges.push(ex_start..i);
            ex_start = i;
        }
        last_turn = Some(cur.at);
    }
    exchanges.push(ex_start..msgs.len());
    out.push(Cut { members: start..msgs.len(), exchanges });
    out
}

/// What a pass needs besides the messages.
pub struct Context {
    nights: Nights,
    exchange_gap: Duration,
    /// The newest message time each source has delivered.
    source_latest: HashMap<String, DateTime<Utc>>,
    now: DateTime<Utc>,
}

impl Context {
    pub async fn load(pool: &PgPool, from: DateTime<Utc>) -> Result<Self> {
        let now = Utc::now();
        // A re-cut reaches back RECUT_SLACK and then to the start of the session
        // there, which can be a day longer; the nights cover both.
        let nights = Nights::load(pool, from - RECUT_SLACK - Duration::days(2), now + Duration::days(2)).await?;
        // One index probe per source: the sources are walked through the
        // (source_provider, occurred_at) index instead of grouping every message.
        let rows = sqlx::query(
            "WITH RECURSIVE p AS ( \
               (SELECT source_provider FROM data_communication_message ORDER BY source_provider LIMIT 1) \
               UNION ALL \
               SELECT (SELECT m.source_provider FROM data_communication_message m \
                       WHERE m.source_provider > p.source_provider ORDER BY m.source_provider LIMIT 1) \
               FROM p WHERE p.source_provider IS NOT NULL \
             ) \
             SELECT p.source_provider, \
                    (SELECT max(m.occurred_at) FROM data_communication_message m WHERE m.source_provider = p.source_provider) AS latest \
             FROM p WHERE p.source_provider IS NOT NULL",
        )
        .fetch_all(pool)
        .await?;
        let mut source_latest = HashMap::new();
        for r in rows {
            source_latest.insert(r.try_get::<String, _>("source_provider")?, r.try_get("latest")?);
        }
        Ok(Context { nights, exchange_gap: exchange_gap(), source_latest, now })
    }
}

/// This server's exchange gap: `VIRTUES_EXCHANGE_GAP_MINUTES` when set, else
/// the gap fitted from its labels, else [`DEFAULT_EXCHANGE_GAP`].
pub fn exchange_gap() -> Duration {
    if let Some(minutes) = std::env::var("VIRTUES_EXCHANGE_GAP_MINUTES").ok().and_then(|v| v.parse::<f64>().ok()) {
        return Duration::seconds((minutes * 60.0) as i64);
    }
    match super::labels::read_labels(&super::labels::labels_path()) {
        Ok(labels) => super::labels::fit_gap(&labels)
            .map(|s| Duration::seconds(s as i64))
            .unwrap_or(DEFAULT_EXCHANGE_GAP),
        Err(e) => {
            // A labels file that cannot be read leaves the default in place;
            // the warning names the file so it can be fixed.
            tracing::warn!(error = %e, "gap labels could not be read; using the default exchange gap");
            DEFAULT_EXCHANGE_GAP
        }
    }
}

struct OldSession {
    id: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    member_count: i32,
    content: String,
    title: Option<String>,
    summary: Option<String>,
    summary_model: Option<String>,
    summarized_at: Option<DateTime<Utc>>,
    summary_tried_at: Option<DateTime<Utc>>,
    is_title_yours: bool,
    opened_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

struct OldExchange {
    id: String,
    session_id: String,
    started_at: DateTime<Utc>,
    ended_at: DateTime<Utc>,
    member_count: i32,
    heading: Option<String>,
    created_at: DateTime<Utc>,
}

/// What a re-cut wrote.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub sessions: usize,
    pub exchanges: usize,
    pub removed: usize,
}

impl std::ops::AddAssign for Outcome {
    fn add_assign(&mut self, o: Self) {
        self.sessions += o.sessions;
        self.exchanges += o.exchanges;
        self.removed += o.removed;
    }
}

/// Re-cut one conversation from `from` on (everything when `None`).
pub async fn resessionize(pool: &PgPool, conversation_id: &str, from: Option<DateTime<Utc>>, ctx: &Context) -> Result<Outcome> {
    // Everything is read under the lock, so a rename or an opened mark lands
    // before the old rows are read or after the new ones are written.
    let mut tx = pool.begin().await?;
    super::carry::lock(&mut tx, ONTOLOGY, conversation_id).await?;
    let range_start: Option<DateTime<Utc>> = match from {
        None => None,
        Some(f) => {
            let reach = f - RECUT_SLACK;
            let earliest: Option<DateTime<Utc>> = sqlx::query_scalar(
                "SELECT min(started_at) FROM data_message_session WHERE conversation_id = $1 AND ended_at >= $2",
            )
            .bind(conversation_id)
            .bind(reach)
            .fetch_one(&mut *tx)
            .await?;
            Some(earliest.map_or(reach, |e| e.min(reach)))
        }
    };

    let msgs = load_messages(&mut *tx, conversation_id, range_start, None).await?;

    let old_rows = sqlx::query(
        "SELECT id, started_at, ended_at, member_count, content, title, summary, summary_model, summarized_at, \
                summary_tried_at, is_title_yours, opened_at, created_at \
         FROM data_message_session \
         WHERE conversation_id = $1 AND ($2::timestamptz IS NULL OR started_at >= $2) \
         ORDER BY started_at",
    )
    .bind(conversation_id)
    .bind(range_start)
    .fetch_all(&mut *tx)
    .await?;
    let mut old = Vec::with_capacity(old_rows.len());
    for r in &old_rows {
        old.push(OldSession {
            id: r.try_get("id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            member_count: r.try_get("member_count")?,
            content: r.try_get::<Option<String>, _>("content")?.unwrap_or_default(),
            title: r.try_get("title")?,
            summary: r.try_get("summary")?,
            summary_model: r.try_get("summary_model")?,
            summarized_at: r.try_get("summarized_at")?,
            summary_tried_at: r.try_get("summary_tried_at")?,
            is_title_yours: r.try_get("is_title_yours")?,
            opened_at: r.try_get("opened_at")?,
            created_at: r.try_get("created_at")?,
        });
    }
    let old_ids: Vec<String> = old.iter().map(|o| o.id.clone()).collect();

    let ex_rows = sqlx::query(
        "SELECT id, session_id, started_at, ended_at, member_count, heading, created_at \
         FROM data_session_exchange WHERE session_ontology = $1 AND session_id = ANY($2) \
         ORDER BY session_id, ordinal",
    )
    .bind(ONTOLOGY)
    .bind(&old_ids)
    .fetch_all(&mut *tx)
    .await?;
    let mut old_exchanges: HashMap<String, Vec<OldExchange>> = HashMap::new();
    for r in &ex_rows {
        let e = OldExchange {
            id: r.try_get("id")?,
            session_id: r.try_get("session_id")?,
            started_at: r.try_get("started_at")?,
            ended_at: r.try_get("ended_at")?,
            member_count: r.try_get("member_count")?,
            heading: r.try_get("heading")?,
            created_at: r.try_get("created_at")?,
        };
        old_exchanges.entry(e.session_id.clone()).or_default().push(e);
    }

    let ids: Vec<String> = msgs.iter().map(|m| m.id.clone()).collect();
    let ref_rows = sqlx::query(
        "SELECT source_id, entity_id FROM wiki_refs \
         WHERE source_table = 'data_communication_message' AND entity_type = 'person' AND source_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;
    let mut people: HashMap<String, Vec<String>> = HashMap::new();
    for r in &ref_rows {
        people.entry(r.try_get("source_id")?).or_default().push(r.try_get("entity_id")?);
    }

    let cuts = cut(&msgs, &ctx.nights, ctx.exchange_gap);
    let old_spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = old.iter().map(|o| (o.started_at, o.ended_at)).collect();
    let session_ranges: Vec<std::ops::Range<usize>> = cuts.iter().map(|c| c.members.clone()).collect();
    let times: Vec<DateTime<Utc>> = msgs.iter().map(|m| m.at).collect();
    let shared = overlaps(&times, &session_ranges, &old_spans);
    let carried = carry(&shared);

    sqlx::query("DELETE FROM data_session_exchange WHERE session_ontology = $1 AND session_id = ANY($2)")
        .bind(ONTOLOGY)
        .bind(&old_ids)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM data_message_session WHERE id = ANY($1)")
        .bind(&old_ids)
        .execute(&mut *tx)
        .await?;

    let mut outcome = Outcome::default();
    // Old ids that a new session kept, and those of them that lost members.
    let mut kept_ids: Vec<String> = Vec::new();
    let mut new_ids: Vec<String> = Vec::new();
    let mut lost_ids: Vec<String> = Vec::new();
    for (n, c) in cuts.iter().enumerate() {
        let members = &msgs[c.members.clone()];
        let first = &members[0];
        let last = &members[members.len() - 1];
        let kept = carried[n].map(|o| &old[o]);
        let text = content(members);
        // A carried session that lost a member or any of its words drops what
        // the model wrote from it. One that gained members is titled again
        // while you have not opened it, so a title you have read does not
        // change under you.
        let lost = lost_members(&shared[n], carried[n], |o| old[o].member_count)
            || kept.is_some_and(|o| lost_words(&o.content, &text, true));
        let grew = carried[n].is_some_and(|o| shared[n].get(&o).copied().unwrap_or(0) < members.len());
        let retitle = lost || (grew && kept.is_some_and(|o| o.opened_at.is_none()));
        let yours = kept.is_some_and(|o| o.is_title_yours);
        let id = kept.map_or_else(|| mint("msess", conversation_id), |o| o.id.clone());
        if kept.is_some() {
            kept_ids.push(id.clone());
            if lost {
                lost_ids.push(id.clone());
            }
        }

        let is_last = n + 1 == cuts.len();
        let boundary = ctx.nights.next_after(last.at);
        let closed = if !is_last {
            true
        } else {
            boundary.is_some_and(|(b, _)| {
                b <= ctx.now
                    && (ctx.source_latest.get(&last.provider).is_some_and(|latest| *latest > b)
                        || ctx.now - b >= CLOSE_AFTER_QUIET)
            })
        };
        let closed_by = if closed { boundary.map(|(_, k)| k.as_str()) } else { None };

        let mut participants: Vec<String> =
            members.iter().flat_map(|m| people.get(&m.id).into_iter().flatten().cloned()).collect();
        participants.sort();
        participants.dedup();

        let keep = |v: Option<&Option<String>>| if retitle { None } else { v.cloned().flatten() };
        sqlx::query(
            "INSERT INTO data_message_session \
               (id, conversation_id, is_group_message, started_at, ended_at, member_count, participant_ids, \
                content, title, summary, summary_model, summarized_at, is_open, closed_by, source_provider, \
                is_title_yours, opened_at, summary_tried_at, created_at, is_conversation, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, now())",
        )
        .bind(&id)
        .bind(conversation_id)
        .bind(members.iter().any(|m| m.is_group))
        .bind(first.at)
        .bind(last.at)
        .bind(members.len() as i32)
        .bind(&participants)
        .bind(&text)
        // Your title stays whatever happens to the members.
        .bind(if yours { kept.and_then(|o| o.title.clone()) } else { keep(kept.map(|o| &o.title)) })
        .bind(keep(kept.map(|o| &o.summary)))
        .bind(keep(kept.map(|o| &o.summary_model)))
        .bind(if retitle { None } else { kept.and_then(|o| o.summarized_at) })
        .bind(!closed)
        .bind(closed_by)
        .bind(&first.provider)
        .bind(yours)
        .bind(kept.and_then(|o| o.opened_at))
        // A failed title call waits its day even when a new message re-cuts
        // the session; only a session with new words is asked again at once.
        .bind(if retitle { None } else { kept.and_then(|o| o.summary_tried_at) })
        .bind(kept.map_or(ctx.now, |o| o.created_at))
        .bind(is_conversation(members))
        .execute(&mut *tx)
        .await?;
        outcome.sessions += 1;
        new_ids.push(id.clone());

        // Exchanges carry inside the session that kept the id.
        let olds: &[OldExchange] = kept.and_then(|o| old_exchanges.get(&o.id)).map_or(&[], |v| v.as_slice());
        let ex_spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = olds.iter().map(|e| (e.started_at, e.ended_at)).collect();
        let ex_shared = overlaps(&times, &c.exchanges, &ex_spans);
        let ex_carried = carry(&ex_shared);
        for (k, r) in c.exchanges.iter().enumerate() {
            let ex = &msgs[r.clone()];
            let kept_ex = ex_carried[k].map(|o| &olds[o]);
            let lost_ex = retitle || lost_members(&ex_shared[k], ex_carried[k], |o| olds[o].member_count);
            let ex_id = kept_ex.map_or_else(|| mint("exch", &id), |o| o.id.clone());
            sqlx::query(
                "INSERT INTO data_session_exchange \
                   (id, session_ontology, session_id, ordinal, started_at, ended_at, member_count, heading, \
                    source_provider, created_at, updated_at) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())",
            )
            .bind(&ex_id)
            .bind(ONTOLOGY)
            .bind(&id)
            .bind(k as i32)
            .bind(ex[0].at)
            .bind(ex[ex.len() - 1].at)
            .bind(ex.len() as i32)
            .bind(if lost_ex { None } else { kept_ex.and_then(|o| o.heading.clone()) })
            .bind(&first.provider)
            .bind(kept_ex.map_or(ctx.now, |o| o.created_at))
            .execute(&mut *tx)
            .await?;
            outcome.exchanges += 1;
        }
    }
    let gone = super::carry::settle(&mut tx, ONTOLOGY, &old_ids, &kept_ids, &lost_ids, &new_ids, &shared).await?;
    tx.commit().await?;
    outcome.removed = gone.len();
    Ok(outcome)
}

/// One conversation's messages in order, from `from` and up to `to` (each
/// open when `None`).
pub(crate) async fn load_messages<'e>(
    db: impl sqlx::PgExecutor<'e>,
    conversation_id: &str,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
) -> Result<Vec<Msg>> {
    let rows = sqlx::query(
        "SELECT id, occurred_at, \
                COALESCE(metadata->>'reaction_type', '0') NOT IN ('0', '') AS is_reaction, \
                COALESCE(is_group_message, false) AS is_group, \
                (metadata->>'is_from_me') = 'true' AS from_me, \
                from_name, from_identifier, body, source_provider \
         FROM data_communication_message \
         WHERE conversation_id = $1 AND deleted_at_source IS NULL \
           AND ($2::timestamptz IS NULL OR occurred_at >= $2) \
           AND ($3::timestamptz IS NULL OR occurred_at <= $3) \
         ORDER BY occurred_at, id",
    )
    .bind(conversation_id)
    .bind(from)
    .bind(to)
    .fetch_all(db)
    .await?;
    let mut msgs = Vec::with_capacity(rows.len());
    for r in &rows {
        msgs.push(Msg {
            id: r.try_get("id")?,
            at: r.try_get("occurred_at")?,
            is_reaction: r.try_get("is_reaction")?,
            is_group: r.try_get("is_group")?,
            // Absent outside iMessage: a sync that does not say treats every
            // message as someone else's, and the name says who.
            from_me: r.try_get::<Option<bool>, _>("from_me")?.unwrap_or(false),
            from_name: r.try_get("from_name")?,
            from_handle: r.try_get("from_identifier")?,
            body: r.try_get("body")?,
            provider: r.try_get("source_provider")?,
        });
    }
    Ok(msgs)
}

/// Whether two or more people spoke in a session: you are one speaker and
/// each other sender is one, by handle, or by name where a source gives no
/// handle. Reactions are not speech. One voice (a code from a short number,
/// an alert, a text you did not answer that day) is not a conversation; a
/// group chat you only read is, since the others spoke to each other.
pub fn is_conversation(members: &[Msg]) -> bool {
    let mut speakers = std::collections::HashSet::new();
    for m in members.iter().filter(|m| !m.is_reaction) {
        let who = if m.from_me { None } else { Some(m.from_handle.as_deref().or(m.from_name.as_deref()).unwrap_or("")) };
        speakers.insert(who);
        if speakers.len() >= 2 {
            return true;
        }
    }
    false
}

/// The session's words in order, for search: one line per turn, reactions
/// left out.
pub(crate) fn content(members: &[Msg]) -> String {
    members
        .iter()
        .filter(|m| !m.is_reaction)
        .map(|m| {
            let who = if m.from_me { "You" } else { m.from_name.as_deref().unwrap_or("Them") };
            let body = match m.body.as_deref().map(str::trim) {
                None | Some("") => "[attachment]".to_string(),
                Some(b) => b.replace('\n', " "),
            };
            format!("{who}: {body}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Which conversations a pass re-cuts.
pub enum Scope {
    /// Every conversation, from its first message.
    Everything,
    /// Conversations whose messages, sessions or nights changed after this time.
    Since(DateTime<Utc>),
    /// [`Scope::Since`] the newest session write, or [`Scope::Everything`] on a
    /// server with no sessions yet.
    Auto,
}

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassOutcome {
    pub conversations: usize,
    pub failed: usize,
    pub written: Outcome,
    /// The conversations that failed, for the next pass to try again.
    pub retry: Vec<super::Retry>,
}

/// Re-cut the conversations `scope` names, and the ones in `retry` that an
/// earlier pass failed. A conversation that fails is logged and counted; the
/// rest still run. It is returned in [`PassOutcome::retry`] until it has
/// failed [`super::MAX_TRIES`] passes in a row.
pub async fn run_pass(pool: &PgPool, scope: Scope, retry: Vec<super::Retry>) -> Result<PassOutcome> {
    let scope = match scope {
        Scope::Auto => {
            let newest: Option<DateTime<Utc>> =
                sqlx::query_scalar("SELECT max(updated_at) FROM data_message_session").fetch_one(pool).await?;
            match newest {
                Some(t) => Scope::Since(t - SINCE_SLACK),
                None => Scope::Everything,
            }
        }
        s => s,
    };

    let mut targets: HashMap<String, Option<DateTime<Utc>>> = HashMap::new();
    match scope {
        Scope::Auto => unreachable!("resolved above"),
        Scope::Everything => {
            let all: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT conversation_id FROM data_communication_message WHERE conversation_id IS NOT NULL",
            )
            .fetch_all(pool)
            .await?;
            for c in all {
                targets.insert(c, None);
            }
        }
        Scope::Since(since) => {
            let mut add = |c: String, from: DateTime<Utc>| {
                let e = targets.entry(c).or_insert(Some(from));
                if let Some(t) = e {
                    *t = (*t).min(from);
                }
            };
            // New, edited or tombstoned messages, from the earliest of them.
            // Every message's updated_at is set on insert, so it alone answers.
            for r in sqlx::query(
                "SELECT conversation_id, min(occurred_at) AS from_at FROM data_communication_message \
                 WHERE conversation_id IS NOT NULL AND updated_at > $1 GROUP BY 1",
            )
            .bind(since)
            .fetch_all(pool)
            .await?
            {
                add(r.try_get("conversation_id")?, r.try_get("from_at")?);
            }
            // Open sessions, which may now close.
            for r in sqlx::query(
                "SELECT conversation_id, min(started_at) AS from_at FROM data_message_session WHERE is_open GROUP BY 1",
            )
            .fetch_all(pool)
            .await?
            {
                add(r.try_get("conversation_id")?, r.try_get("from_at")?);
            }
            // Sleep recorded or changed since, which moves where nights split.
            let sleep = sqlx::query(
                "SELECT min(started_at) AS lo, max(started_at) AS hi FROM data_health_sleep \
                 WHERE created_at > $1 OR updated_at > $1",
            )
            .bind(since)
            .fetch_one(pool)
            .await?;
            let (lo, hi): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) = (sleep.try_get("lo")?, sleep.try_get("hi")?);
            if let (Some(lo), Some(hi)) = (lo, hi) {
                for r in sqlx::query(
                    "SELECT conversation_id, min(started_at) AS from_at FROM data_message_session \
                     WHERE ended_at >= $1 AND started_at <= $2 GROUP BY 1",
                )
                .bind(lo - NIGHT_WINDOW)
                .bind(hi + NIGHT_WINDOW)
                .fetch_all(pool)
                .await?
                {
                    add(r.try_get("conversation_id")?, r.try_get("from_at")?);
                }
            }
        }
    }

    let mut tries: HashMap<String, u32> = HashMap::new();
    for r in retry {
        let e = targets.entry(r.conversation.clone()).or_insert(r.from);
        *e = match (*e, r.from) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => None,
        };
        tries.insert(r.conversation, r.tries);
    }

    let mut outcome = PassOutcome::default();
    if targets.is_empty() {
        return Ok(outcome);
    }
    let earliest = match targets.values().copied().collect::<Option<Vec<_>>>() {
        Some(froms) => froms.into_iter().min().unwrap_or_else(Utc::now),
        // A conversation re-cut from its start needs nights back to the first message.
        None => sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
            "SELECT min(occurred_at) FROM data_communication_message WHERE conversation_id IS NOT NULL",
        )
        .fetch_one(pool)
        .await?
        // absent-ok: no messages at all means there is nothing before now to cover.
        .unwrap_or_else(Utc::now),
    };
    let ctx = Context::load(pool, earliest).await?;

    for (conversation, from) in targets {
        match resessionize(pool, &conversation, from, &ctx).await {
            Ok(o) => {
                outcome.conversations += 1;
                outcome.written += o;
            }
            Err(e) => {
                outcome.failed += 1;
                // The conversation id can hold a phone number, so the log
                // names it by a hash.
                tracing::warn!(conversation = %crate::ids::generate_id("conv", &[&conversation]), error = %e, "message sessions not rebuilt for a conversation");
                let tried = tries.get(&conversation).copied().unwrap_or(0);
                match super::Retry::again(conversation, from, tried) {
                    Some(r) => outcome.retry.push(r),
                    None => tracing::warn!("a conversation failed {} passes in a row; it is cut again when its messages change", super::MAX_TRIES),
                }
            }
        }
    }
    Ok(outcome)
}

/// Re-cut every conversation with a session overlapping `from..=to`: what a
/// deletion of messages in that span calls, so sessions follow their members.
/// A conversation that fails does not stop the rest; its sessions are taken
/// out of search and opened, so the next pass cuts them again.
pub async fn rebuild_span(pool: &PgPool, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<PassOutcome> {
    let conversations: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT conversation_id FROM data_message_session WHERE ended_at >= $1 AND started_at <= $2",
    )
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await?;
    let mut outcome = PassOutcome::default();
    if conversations.is_empty() {
        return Ok(outcome);
    }
    let ctx = Context::load(pool, from).await?;
    let mut first_error = None;
    for c in conversations {
        match resessionize(pool, &c, Some(from), &ctx).await {
            Ok(o) => {
                outcome.written += o;
                outcome.conversations += 1;
            }
            Err(e) => {
                // Opened again, the sessions are cut again by the next
                // background pass; out of search now, their words cannot be
                // found in the meantime.
                outcome.failed += 1;
                let ids: Vec<String> = sqlx::query_scalar(
                    "SELECT id FROM data_message_session WHERE conversation_id = $1 AND ended_at >= $2 AND started_at <= $3",
                )
                .bind(&c)
                .bind(from)
                .bind(to)
                .fetch_all(pool)
                .await?;
                super::carry::cut_again_later(pool, "data_message_session", ONTOLOGY, &ids).await?;
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(outcome),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn msg(id: &str, t: &str) -> Msg {
        Msg {
            id: id.into(),
            at: at(t),
            is_reaction: false,
            is_group: false,
            from_me: false,
            from_name: Some("David Okafor".into()),
            from_handle: Some("+15125550100".into()),
            body: Some("Invented".into()),
            provider: "invented".into(),
        }
    }

    fn reaction(id: &str, t: &str) -> Msg {
        Msg { is_reaction: true, ..msg(id, t) }
    }

    /// 4am UTC on 2 and 3 March 2026, and no sleep recorded.
    fn plain_nights() -> Nights {
        Nights::from_parts(vec![], vec![at("2026-03-02T04:00:00Z"), at("2026-03-03T04:00:00Z")])
    }

    #[test]
    fn a_night_splits_a_conversation_into_days() {
        let msgs = [msg("a", "2026-03-01T21:00:00Z"), msg("b", "2026-03-01T21:05:00Z"), msg("c", "2026-03-02T09:00:00Z")];
        let cuts = cut(&msgs, &plain_nights(), DEFAULT_EXCHANGE_GAP);
        assert_eq!(cuts.iter().map(|c| c.members.clone()).collect::<Vec<_>>(), vec![0..2, 2..3]);
    }

    #[test]
    fn a_late_chat_stays_with_its_evening() {
        // Talking past midnight, before 4am, is still the same conversation-day.
        let msgs = [msg("a", "2026-03-01T23:30:00Z"), msg("b", "2026-03-02T01:15:00Z")];
        assert_eq!(cut(&msgs, &plain_nights(), Duration::hours(6)).len(), 1);
    }

    #[test]
    fn a_recorded_sleep_moves_the_split_and_replaces_4am() {
        let nights = Nights::from_parts(vec![at("2026-03-02T05:30:00Z")], vec![at("2026-03-02T04:00:00Z")]);
        // Still talking at 4:30, asleep at 5:30: one session until the sleep.
        let msgs = [msg("a", "2026-03-02T03:00:00Z"), msg("b", "2026-03-02T04:30:00Z"), msg("c", "2026-03-02T10:00:00Z")];
        let cuts = cut(&msgs, &nights, Duration::hours(6));
        assert_eq!(cuts.iter().map(|c| c.members.clone()).collect::<Vec<_>>(), vec![0..2, 2..3]);
        assert_eq!(nights.next_after(at("2026-03-02T04:30:00Z")).map(|(_, k)| k), Some(Boundary::Sleep));
    }

    #[test]
    fn a_long_gap_inside_a_day_starts_an_exchange() {
        let msgs = [
            msg("a", "2026-03-01T09:00:00Z"),
            msg("b", "2026-03-01T09:01:00Z"),
            msg("c", "2026-03-01T13:00:00Z"),
            msg("d", "2026-03-01T13:02:00Z"),
        ];
        let cuts = cut(&msgs, &plain_nights(), DEFAULT_EXCHANGE_GAP);
        assert_eq!(cuts.len(), 1);
        assert_eq!(cuts[0].exchanges, vec![0..2, 2..4]);
    }

    #[test]
    fn a_reaction_never_starts_an_exchange() {
        // A tapback two hours later joins the exchange it reacts to; the next
        // message, measured from the last turn, starts a new one.
        let msgs = [
            msg("a", "2026-03-01T09:00:00Z"),
            reaction("r", "2026-03-01T11:00:00Z"),
            msg("b", "2026-03-01T11:10:00Z"),
        ];
        let cuts = cut(&msgs, &plain_nights(), DEFAULT_EXCHANGE_GAP);
        assert_eq!(cuts[0].exchanges, vec![0..2, 2..3]);
    }

    #[test]
    fn the_larger_half_of_a_split_keeps_the_id() {
        // Old session 0 held five members; it splits into two of three and two.
        let shared = vec![HashMap::from([(0, 2)]), HashMap::from([(0, 3)])];
        assert_eq!(carry(&shared), vec![None, Some(0)]);
    }

    #[test]
    fn each_old_id_goes_to_one_new_session() {
        let shared = vec![HashMap::from([(0, 4), (1, 1)]), HashMap::from([(1, 6)]), HashMap::new()];
        assert_eq!(carry(&shared), vec![Some(0), Some(1), None]);
    }

    #[test]
    fn a_message_is_held_by_the_span_that_covers_its_time() {
        let spans = [(at("2026-03-01T09:00:00Z"), at("2026-03-01T10:00:00Z")), (at("2026-03-02T09:00:00Z"), at("2026-03-02T09:30:00Z"))];
        assert_eq!(holder(&spans, at("2026-03-01T09:30:00Z")), Some(0));
        assert_eq!(holder(&spans, at("2026-03-01T12:00:00Z")), None);
        assert_eq!(holder(&spans, at("2026-03-02T09:30:00Z")), Some(1));
    }

    /// An invented message in conversation `conv`.
    async fn insert(pool: &PgPool, id: &str, conv: &str, t: &str) {
        sqlx::query(
            "INSERT INTO data_communication_message \
               (id, message_id, conversation_id, channel, body, from_identifier, from_name, occurred_at, \
                source_stream_id, source_table, source_provider) \
             VALUES ($1, $1, $2, 'imessage', 'Invented', '+15125550100', 'David Okafor', $3::timestamptz, \
                     'test:' || $1, 'test', 'test')",
        )
        .bind(id)
        .bind(conv)
        .bind(t)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn sessions(pool: &PgPool) -> Vec<(String, i32, Option<String>)> {
        sqlx::query_as("SELECT id, member_count, title FROM data_message_session ORDER BY started_at")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[sqlx::test]
    async fn ids_survive_a_backfill_and_a_deletion_drops_the_title(pool: PgPool) {
        // Two evenings, far in the past so both are closed.
        insert(&pool, "m1", "conv_a", "2025-03-01T20:00:00Z").await;
        insert(&pool, "m2", "conv_a", "2025-03-01T20:05:00Z").await;
        insert(&pool, "m3", "conv_a", "2025-03-02T20:00:00Z").await;
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        let first = sessions(&pool).await;
        assert_eq!(first.iter().map(|s| s.1).collect::<Vec<_>>(), vec![2, 1]);

        // A backfilled message lands inside the first evening; both ids stay.
        // You have opened the first, so its title stays.
        sqlx::query("UPDATE data_message_session SET title = 'Invented title'").execute(&pool).await.unwrap();
        sqlx::query("UPDATE data_message_session SET opened_at = now() WHERE id = $1")
            .bind(&first[0].0)
            .execute(&pool)
            .await
            .unwrap();
        let since = Utc::now() - Duration::minutes(1);
        insert(&pool, "m0", "conv_a", "2025-03-01T19:58:00Z").await;
        run_pass(&pool, Scope::Since(since), Vec::new()).await.unwrap();
        let grown = sessions(&pool).await;
        assert_eq!(grown.iter().map(|s| s.0.clone()).collect::<Vec<_>>(), first.iter().map(|s| s.0.clone()).collect::<Vec<_>>());
        assert_eq!(grown[0].1, 3);
        assert_eq!(grown[0].2.as_deref(), Some("Invented title"), "an opened session that only grew keeps its title");

        // Deleting a member re-cuts the session: the id stays, the title goes.
        crate::api::deletions::delete_rows(&pool, "data_communication_message", &["m2".to_string()]).await.unwrap();
        let after = sessions(&pool).await;
        assert_eq!(after[0].0, first[0].0);
        assert_eq!(after[0].1, 2);
        assert_eq!(after[0].2, None, "a title written from deleted words is dropped");
        assert_eq!(after[1].2.as_deref(), Some("Invented title"), "the untouched evening keeps its title");

        // The second evening was never opened, so one that grows is titled again.
        let since = Utc::now() - Duration::minutes(1);
        insert(&pool, "m4", "conv_a", "2025-03-02T19:58:00Z").await;
        run_pass(&pool, Scope::Since(since), Vec::new()).await.unwrap();
        assert_eq!(sessions(&pool).await[1].2, None, "an unopened session that grew is titled again");

        // Deleting the second evening's messages removes its session.
        crate::api::deletions::delete_rows(&pool, "data_communication_message", &["m3".to_string(), "m4".to_string()])
            .await
            .unwrap();
        assert_eq!(sessions(&pool).await.len(), 1);
    }

    #[sqlx::test]
    async fn a_closed_evening_is_closed_and_the_newest_waits_for_its_source(pool: PgPool) {
        insert(&pool, "m1", "conv_a", "2025-03-01T20:00:00Z").await;
        insert(&pool, "m2", "conv_a", "2025-03-02T20:00:00Z").await;
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        let rows: Vec<(bool, Option<String>)> =
            sqlx::query_as("SELECT is_open, closed_by FROM data_message_session ORDER BY started_at")
                .fetch_all(&pool)
                .await
                .unwrap();
        // The first is followed by another session; the second's night passed
        // long ago, so it closed on the quiet rule.
        assert_eq!(rows, vec![(false, Some("night".to_string())), (false, Some("night".to_string()))]);

        // A message now, with nothing from its source after tonight: open.
        insert(&pool, "m3", "conv_b", &Utc::now().to_rfc3339()).await;
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        let open: bool = sqlx::query_scalar("SELECT is_open FROM data_message_session WHERE conversation_id = 'conv_b'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(open);
    }

    #[sqlx::test]
    async fn a_message_deleted_at_its_source_leaves_its_conversation(pool: PgPool) {
        for (id, t) in [("m1", "2025-03-01T20:00:00Z"), ("m2", "2025-03-01T20:05:00Z"), ("m3", "2025-03-01T20:10:00Z")] {
            insert(&pool, id, "conv_a", t).await;
        }
        sqlx::query("UPDATE data_communication_message SET deleted_at_source = now() WHERE id = 'm2'")
            .execute(&pool)
            .await
            .unwrap();
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        assert_eq!(sessions(&pool).await[0].1, 2);
    }

    #[sqlx::test]
    async fn a_lost_message_takes_the_conversation_out_of_search_and_its_model_text_elsewhere(pool: PgPool) {
        for (id, t) in [("m1", "2025-03-01T20:00:00Z"), ("m2", "2025-03-01T20:05:00Z"), ("m3", "2025-03-01T20:10:00Z")] {
            insert(&pool, id, "conv_a", t).await;
        }
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        let id = sessions(&pool).await[0].0.clone();
        let route = format!("/conversation/{id}");
        for (sql, binds) in [
            (
                "INSERT INTO search_embeddings (id, ontology, record_id, model, chunk_index, content, bm25_len, doc_hash, created_at) \
                 VALUES ('message_session:' || $1 || ':0', 'message_session', $1, 'm', 0, 'Invented words', 2, 'h', now())",
                vec![id.clone()],
            ),
            ("INSERT INTO app_threads (id, name) VALUES ('t_1', 'Dinners'), ('t_2', 'Trips')", vec![]),
            (
                "INSERT INTO app_thread_items (thread_id, url, sort_order, role, added_by, reason) VALUES ('t_1', $1, 0, 'library', 'model', 'about dinner')",
                vec![route.clone()],
            ),
            (
                "INSERT INTO app_suggestions (id, key, kind, thread_id, sentence, evidence, payload, status) \
                 VALUES ('s_1', 'k_1', 'file', 't_2', 'File this here: an invented reason', \
                         jsonb_build_array(jsonb_build_object('text', 'Invented', 'route', $1::text)), \
                         jsonb_build_object('route', $1::text), 'open')",
                vec![route.clone()],
            ),
        ] {
            let mut q = sqlx::query(sql);
            for b in binds {
                q = q.bind(b);
            }
            q.execute(&pool).await.unwrap();
        }

        crate::api::deletions::delete_rows(&pool, "data_communication_message", &["m3".to_string()]).await.unwrap();
        let searchable: i64 = sqlx::query_scalar("SELECT count(*) FROM search_embeddings WHERE record_id = $1")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(searchable, 0, "out of search until it is embedded again from what is left");
        let reason: Option<String> = sqlx::query_scalar("SELECT reason FROM app_thread_items").fetch_one(&pool).await.unwrap();
        assert_eq!(reason, None, "the item stays, without the model's reason");
        let open: i64 = sqlx::query_scalar("SELECT count(*) FROM app_suggestions").fetch_one(&pool).await.unwrap();
        assert_eq!(open, 0, "a suggestion written from the deleted words goes");
    }

    #[sqlx::test]
    async fn a_deletion_and_a_backfill_in_one_re_cut_still_drop_the_title(pool: PgPool) {
        for (id, t) in [("m1", "2025-03-01T20:00:00Z"), ("m2", "2025-03-01T20:05:00Z"), ("m3", "2025-03-01T20:10:00Z")] {
            insert(&pool, id, "conv_a", t).await;
        }
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        sqlx::query("UPDATE data_message_session SET title = 'Invented title', opened_at = now()").execute(&pool).await.unwrap();
        // One message is edited at its source and another arrives in the same
        // span: the count and span stay as they were, the words do not.
        let since = Utc::now() - Duration::minutes(1);
        sqlx::query("UPDATE data_communication_message SET body = 'Different words', updated_at = now() WHERE id = 'm2'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE data_communication_message SET deleted_at_source = now(), updated_at = now() WHERE id = 'm3'")
            .execute(&pool)
            .await
            .unwrap();
        insert(&pool, "m4", "conv_a", "2025-03-01T20:10:00Z").await;
        run_pass(&pool, Scope::Since(since), Vec::new()).await.unwrap();
        let after = sessions(&pool).await;
        assert_eq!((after[0].1, after[0].2.as_deref()), (3, None));
    }

    #[sqlx::test]
    async fn a_conversation_handed_back_for_retry_is_cut_again(pool: PgPool) {
        insert(&pool, "m1", "conv_a", "2025-03-01T20:00:00Z").await;
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        // Nothing changed since, so only the retry names it.
        let quiet = run_pass(&pool, Scope::Since(Utc::now()), Vec::new()).await.unwrap();
        assert_eq!(quiet.conversations, 0);
        let retry = super::super::Retry { conversation: "conv_a".to_string(), from: None, tries: 1 };
        let again = run_pass(&pool, Scope::Since(Utc::now()), vec![retry]).await.unwrap();
        assert_eq!((again.conversations, again.retry.len()), (1, 0));
    }

    #[test]
    fn a_conversation_is_retried_until_it_has_used_its_tries() {
        let again = super::super::Retry::again("conv_a".into(), None, 0).unwrap();
        assert_eq!(again.tries, 1);
        assert_eq!(super::super::Retry::again("conv_a".into(), None, super::super::MAX_TRIES - 1), None);
    }

    #[sqlx::test]
    async fn a_failed_title_waits_its_day_across_a_re_cut(pool: PgPool) {
        insert(&pool, "m1", "conv_a", "2025-03-01T20:00:00Z").await;
        insert(&pool, "m2", "conv_a", "2025-03-01T20:05:00Z").await;
        run_pass(&pool, Scope::Everything, Vec::new()).await.unwrap();
        sqlx::query("UPDATE data_message_session SET summary_tried_at = now()").execute(&pool).await.unwrap();
        // A message the next evening re-cuts the evening before it.
        insert(&pool, "m3", "conv_a", "2025-03-02T20:00:00Z").await;
        run_pass(&pool, Scope::Since(chrono::Utc::now() - Duration::minutes(1)), Vec::new()).await.unwrap();
        let tried: Vec<bool> =
            sqlx::query_scalar("SELECT summary_tried_at IS NOT NULL FROM data_message_session ORDER BY started_at")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(tried, vec![true, false]);
    }

    #[sqlx::test]
    async fn sessions_cannot_be_deleted_directly(pool: PgPool) {
        let err = crate::api::deletions::delete_rows(&pool, "data_message_session", &["x".to_string()]).await;
        assert!(err.is_err());
    }

    #[test]
    fn a_conversation_needs_two_people_speaking() {
        let them = msg("a", "2026-03-01T09:00:00Z");
        let mut me = msg("b", "2026-03-01T09:01:00Z");
        me.from_me = true;
        let mut someone_else = msg("c", "2026-03-01T09:02:00Z");
        someone_else.from_handle = Some("+15125550101".into());
        let mut my_tapback = reaction("r", "2026-03-01T09:03:00Z");
        my_tapback.from_me = true;

        assert!(!is_conversation(&[them.clone(), them.clone()]), "one sender, however many messages");
        assert!(is_conversation(&[them.clone(), me]), "a reply");
        assert!(is_conversation(&[them.clone(), someone_else]), "a group chat you only read");
        assert!(!is_conversation(&[them, my_tapback]), "a tapback is not speech");
    }

    #[test]
    fn content_names_each_turn_and_leaves_reactions_out() {
        let mut mine = msg("a", "2026-03-01T09:00:00Z");
        mine.from_me = true;
        let mut photo = msg("c", "2026-03-01T09:02:00Z");
        photo.body = None;
        let text = content(&[mine, reaction("b", "2026-03-01T09:01:00Z"), photo]);
        assert_eq!(text, "You: Invented\nDavid Okafor: [attachment]");
    }
}
