//! `virtues session-check` and `virtues label-gaps`: the groundwork for message
//! conversations (`agents/plan/sessions-plan.md`, slice 0).
//!
//! Both read this server's own messages, and both keep what they find on this
//! server. The check prints aggregate counts only: how many rows each source has
//! and how many lack a conversation id, the shape of the gaps between messages,
//! and whether that shape matches the hypotheses the plan's message rule rests
//! on. The labeler shows message text on this terminal and appends its labels to
//! a file in this server's state root (`sessionize::labels::eval_dir`), which
//! never leaves it.

use std::collections::HashSet;
use std::io::{BufRead, Write as _};

use sqlx::{PgPool, Row};

use super::ui;
use crate::sessionize::labels::{labels_path, read_labels, GapLabel};

type CliResult = Result<(), Box<dyn std::error::Error>>;

/// A message that is a reaction (an iMessage tapback) is a row of its own. The
/// gap rule leaves reactions out, because they crowd the short gaps without
/// being a turn.
const NOT_A_REACTION: &str = "COALESCE(m.metadata->>'reaction_type', '0') IN ('0', '')";

/// Restricts a query on `m` to the last `$1` days, or to everything when `$1`
/// is NULL.
const WITHIN_DAYS: &str = "($1::int IS NULL OR m.occurred_at > now() - make_interval(days => $1))";

/// One gap between two consecutive messages in a conversation.
struct Gap {
    /// The conversation, as a rank: the id itself is never needed here.
    conversation: i64,
    is_group: bool,
    seconds: f64,
}

pub async fn check(pool: &PgPool, days: Option<i32>) -> CliResult {
    ui::section("Grouping keys");
    grouping_keys(pool, days).await?;
    email_thread_gaps(pool, days).await?;
    browsing_gaps(pool, days).await?;

    let gaps = message_gaps(pool, days).await?;
    if gaps.is_empty() {
        ui::skip("No message conversations with two or more messages, so there are no gaps to check.");
        return Ok(());
    }

    ui::section("Gaps between messages");
    for (name, group) in [("One-to-one", false), ("Group", true)] {
        let seconds: Vec<f64> = gaps.iter().filter(|g| g.is_group == group).map(|g| g.seconds).collect();
        if seconds.is_empty() {
            continue;
        }
        ui::subsection(&format!("{name} ({} gaps)", seconds.len()));
        print_histogram(&seconds);
    }

    ui::section("Hypotheses");
    let all: Vec<f64> = gaps.iter().map(|g| g.seconds).collect();
    let density = Density::of(&all);

    let peak = density.peak_seconds();
    if peak < 60.0 {
        ui::ok(&format!("Replies peak at seconds (the peak is at {}).", human(peak)));
    } else {
        ui::warn(&format!("Replies peak at {}, not at seconds.", human(peak)));
    }

    let valleys = density.valleys(0.2);
    let in_day: Vec<&Valley> = valleys.iter().filter(|v| v.seconds >= 60.0 && v.seconds < 6.0 * 3600.0).collect();
    match in_day.first() {
        None => ui::ok("No valley between a minute and six hours, so no exchange gap is natural."),
        Some(v) => ui::warn(&format!(
            "A valley at {} ({:.0}% deep): an exchange gap could sit there.",
            human(v.seconds),
            v.depth * 100.0
        )),
    }
    match valleys.iter().find(|v| v.seconds >= 6.0 * 3600.0 && v.seconds <= 36.0 * 3600.0) {
        Some(v) => ui::ok(&format!("A break before the overnight gaps, at {}.", human(v.seconds))),
        None => ui::warn("No clear break before the overnight gaps."),
    }

    per_conversation_valleys(&gaps);
    sleep_coverage(pool, days).await?;
    Ok(())
}

/// The gaps between consecutive emails of one thread, as a histogram, and how
/// many would start a new conversation at a few candidate rules. Each thread
/// is one conversation today; this is what decides whether a thread revived
/// after a long quiet should split (sessions-plan, open decision 2).
async fn email_thread_gaps(pool: &PgPool, days: Option<i32>) -> CliResult {
    let seconds: Vec<f64> = sqlx::query_scalar::<_, Option<f64>>(
        "SELECT EXTRACT(EPOCH FROM occurred_at - lag(occurred_at) OVER (PARTITION BY conversation_id ORDER BY occurred_at))::float8 \
         FROM data_communication_email \
         WHERE conversation_id IS NOT NULL AND deleted_at_source IS NULL \
           AND ($1::int IS NULL OR occurred_at > now() - make_interval(days => $1))",
    )
    .bind(days)
    .fetch_all(pool)
    .await?
    .into_iter()
    .flatten()
    .filter(|s: &f64| *s > 0.0)
    .collect();
    ui::section("Gaps inside email threads");
    if seconds.is_empty() {
        ui::skip("No email thread with two or more emails, so there are no gaps to check.");
        return Ok(());
    }
    ui::subsection(&format!("{} gaps", seconds.len()));
    print_histogram(&seconds);
    for days in [7.0, 30.0, 90.0] {
        let over = seconds.iter().filter(|s| **s >= days * 86_400.0).count();
        ui::kv(&format!("Split after {days:.0} quiet days"), &format!("{over} more conversations would start"));
    }
    Ok(())
}

/// The gaps between consecutive page visits, as a histogram, and how many runs
/// of browsing a few candidate gaps would make. Runs cut at 30 minutes today
/// (`sessionize::browsing`); this is what tunes it.
async fn browsing_gaps(pool: &PgPool, days: Option<i32>) -> CliResult {
    let seconds: Vec<f64> = sqlx::query_scalar::<_, Option<f64>>(
        "SELECT EXTRACT(EPOCH FROM occurred_at - lag(occurred_at) OVER (ORDER BY occurred_at))::float8 \
         FROM data_activity_web_browsing \
         WHERE deleted_at_source IS NULL AND ($1::int IS NULL OR occurred_at > now() - make_interval(days => $1))",
    )
    .bind(days)
    .fetch_all(pool)
    .await?
    .into_iter()
    .flatten()
    .filter(|s: &f64| *s > 0.0)
    .collect();
    ui::section("Gaps between page visits");
    if seconds.is_empty() {
        ui::skip("No browsing with two or more pages, so there are no gaps to check.");
        return Ok(());
    }
    ui::subsection(&format!("{} gaps", seconds.len()));
    print_histogram(&seconds);
    for minutes in [10.0, 20.0, 30.0, 60.0] {
        let runs = 1 + seconds.iter().filter(|s| **s > minutes * 60.0).count();
        ui::kv(&format!("Cut at {minutes:.0} minutes"), &format!("{runs} runs of browsing"));
    }
    Ok(())
}

async fn grouping_keys(pool: &PgPool, days: Option<i32>) -> CliResult {
    let sql = format!(
        "SELECT COALESCE(m.source_provider, 'unknown') AS source, COALESCE(m.channel, 'unknown') AS channel, \
                count(*) AS n, \
                count(*) FILTER (WHERE m.conversation_id IS NULL) AS no_key, \
                count(DISTINCT m.conversation_id) AS keys, \
                count(*) FILTER (WHERE NOT ({NOT_A_REACTION})) AS reactions \
         FROM data_communication_message m WHERE {WITHIN_DAYS} \
         GROUP BY 1, 2 ORDER BY 3 DESC"
    );
    for r in sqlx::query(&sql).bind(days).fetch_all(pool).await? {
        let (source, channel): (String, String) = (r.try_get("source")?, r.try_get("channel")?);
        let (n, no_key, keys, reactions): (i64, i64, i64, i64) =
            (r.try_get("n")?, r.try_get("no_key")?, r.try_get("keys")?, r.try_get("reactions")?);
        ui::kv(
            &format!("Messages, {source} {channel}"),
            &format!("{n} rows, {keys} conversations, {no_key} without a conversation id, {reactions} reactions"),
        );
    }

    let sql = "SELECT COALESCE(m.source_provider, 'unknown') AS source, count(*) AS n, \
                      count(*) FILTER (WHERE m.conversation_id IS NULL) AS no_key, \
                      count(DISTINCT m.conversation_id) AS keys \
               FROM data_communication_email m WHERE ($1::int IS NULL OR m.occurred_at > now() - make_interval(days => $1)) \
               GROUP BY 1 ORDER BY 2 DESC";
    for r in sqlx::query(sql).bind(days).fetch_all(pool).await? {
        let source: String = r.try_get("source")?;
        let (n, no_key, keys): (i64, i64, i64) = (r.try_get("n")?, r.try_get("no_key")?, r.try_get("keys")?);
        ui::kv(&format!("Email, {source}"), &format!("{n} rows, {keys} threads, {no_key} without a conversation id"));
    }

    let sql = "SELECT COALESCE(m.provider, 'unknown') AS source, count(*) AS n, \
                      count(*) FILTER (WHERE m.conversation_id IS NULL) AS no_key, \
                      count(DISTINCT m.conversation_id) AS keys \
               FROM data_content_conversation m WHERE ($1::int IS NULL OR m.occurred_at > now() - make_interval(days => $1)) \
               GROUP BY 1 ORDER BY 2 DESC";
    for r in sqlx::query(sql).bind(days).fetch_all(pool).await? {
        let source: String = r.try_get("source")?;
        let (n, no_key, keys): (i64, i64, i64) = (r.try_get("n")?, r.try_get("no_key")?, r.try_get("keys")?);
        ui::kv(&format!("AI chats, {source}"), &format!("{n} messages, {keys} chats, {no_key} without a conversation id"));
    }
    Ok(())
}

/// Every positive gap between consecutive messages in a conversation,
/// reactions left out.
async fn message_gaps(pool: &PgPool, days: Option<i32>) -> Result<Vec<Gap>, sqlx::Error> {
    let sql = format!(
        "WITH m AS ( \
            SELECT dense_rank() OVER (ORDER BY m.conversation_id) AS c, \
                   COALESCE(m.is_group_message, false) AS g, m.occurred_at AS t, m.id \
            FROM data_communication_message m \
            WHERE m.conversation_id IS NOT NULL AND {NOT_A_REACTION} AND {WITHIN_DAYS} \
         ), x AS ( \
            SELECT c, g, EXTRACT(EPOCH FROM t - lag(t) OVER (PARTITION BY c ORDER BY t, id))::float8 AS s FROM m \
         ) \
         SELECT c, g, s FROM x WHERE s > 0"
    );
    let rows = sqlx::query(&sql).bind(days).fetch_all(pool).await?;
    rows.iter()
        .map(|r| Ok(Gap { conversation: r.try_get("c")?, is_group: r.try_get("g")?, seconds: r.try_get("s")? }))
        .collect()
}

/// Per conversation with enough gaps to fit: where its deepest valley falls.
fn per_conversation_valleys(gaps: &[Gap]) {
    /// Fewer gaps than this and a conversation's own histogram is too thin to
    /// have a valley worth naming.
    const ENOUGH: usize = 300;
    let mut by_conversation: std::collections::BTreeMap<i64, Vec<f64>> = Default::default();
    for g in gaps {
        by_conversation.entry(g.conversation).or_default().push(g.seconds);
    }
    let fitted: Vec<Vec<f64>> = by_conversation.into_values().filter(|s| s.len() >= ENOUGH).collect();
    if fitted.is_empty() {
        ui::skip(&format!("No conversation has {ENOUGH} gaps yet, so none has a valley of its own to fit."));
        return;
    }
    let (mut under_hour, mut hours, mut overnight, mut none) = (0, 0, 0, 0);
    for seconds in &fitted {
        let deepest = Density::of(seconds)
            .valleys(0.3)
            .into_iter()
            .filter(|v| v.seconds >= 60.0 && v.seconds <= 36.0 * 3600.0)
            .max_by(|a, b| a.depth.total_cmp(&b.depth));
        match deepest {
            None => none += 1,
            Some(v) if v.seconds < 3600.0 => under_hour += 1,
            Some(v) if v.seconds < 6.0 * 3600.0 => hours += 1,
            Some(_) => overnight += 1,
        }
    }
    let line = format!(
        "Of {} busy conversations, the deepest valley falls overnight in {overnight}, \
         between one and six hours in {hours}, under an hour in {under_hour}, and {none} have none.",
        fitted.len()
    );
    if overnight >= hours + under_hour {
        ui::ok(&line);
    } else {
        ui::warn(&line);
    }
}

/// How often a gap of a day or more contains a recorded sleep start, inside the
/// span sleep is recorded for. Every such gap crosses a night, so anything
/// below all of them is nights with no sleep recorded.
async fn sleep_coverage(pool: &PgPool, days: Option<i32>) -> CliResult {
    let sql = format!(
        "WITH bounds AS (SELECT min(started_at) AS lo, max(started_at) AS hi FROM data_health_sleep), \
         m AS ( \
            SELECT m.conversation_id AS c, m.occurred_at AS t, m.id FROM data_communication_message m \
            WHERE m.conversation_id IS NOT NULL AND {NOT_A_REACTION} AND {WITHIN_DAYS} \
         ), x AS ( \
            SELECT lag(t) OVER (PARTITION BY c ORDER BY t, id) AS prev, t FROM m \
         ) \
         SELECT count(*) AS n, \
                count(*) FILTER (WHERE EXISTS ( \
                    SELECT 1 FROM data_health_sleep z WHERE z.started_at > x.prev AND z.started_at < x.t)) AS slept \
         FROM x, bounds \
         WHERE x.prev IS NOT NULL AND x.t - x.prev >= interval '24 hours' \
           AND x.prev >= bounds.lo AND x.t <= bounds.hi"
    );
    let r = sqlx::query(&sql).bind(days).fetch_one(pool).await?;
    let (n, slept): (i64, i64) = (r.try_get("n")?, r.try_get("slept")?);
    if n == 0 {
        ui::skip("No recorded sleep spans any gap of a day or more, so sleep cannot split conversations here yet.");
    } else {
        let share = slept as f64 / n as f64;
        let line = format!(
            "Recorded sleep marks {:.0}% of the gaps of a day or more, so the 4am fallback splits the rest.",
            share * 100.0
        );
        if share >= 0.9 {
            ui::ok(&line);
        } else {
            ui::warn(&line);
        }
    }
    Ok(())
}

/// Histogram bins of a fifth of a decade, from one second up.
fn print_histogram(seconds: &[f64]) {
    const PER_DECADE: f64 = 5.0;
    const BAR: usize = 40;
    let mut bins: std::collections::BTreeMap<i64, usize> = Default::default();
    for &s in seconds {
        let b = (s.max(1.0).log10() * PER_DECADE).floor() as i64;
        *bins.entry(b).or_default() += 1;
    }
    let most = bins.values().copied().max().unwrap_or(1);
    for (b, n) in bins {
        let from = 10f64.powf(b as f64 / PER_DECADE);
        let bar = "#".repeat(((n * BAR) as f64 / most as f64).round() as usize);
        println!("  {:>8}  {:>7}  {bar}", human(from), n);
    }
}

/// A duration in the unit a person would use.
fn human(seconds: f64) -> String {
    let (value, unit) = if seconds >= 86400.0 {
        (seconds / 86400.0, "d")
    } else if seconds >= 3600.0 {
        (seconds / 3600.0, "h")
    } else if seconds >= 60.0 {
        (seconds / 60.0, "min")
    } else {
        (seconds, "s")
    };
    if value >= 10.0 {
        format!("{value:.0} {unit}")
    } else {
        format!("{value:.1} {unit}")
    }
}

/// A valley in a gap density: where it falls and how deep it is, as the share
/// it sits below the lower of the highest points on either side.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Valley {
    seconds: f64,
    depth: f64,
}

/// A smoothed density of gaps on a log scale, from one second up.
struct Density {
    /// Bin width, in decades.
    step: f64,
    values: Vec<f64>,
}

impl Density {
    /// Bins of a twentieth of a decade, smoothed with a triangular window so a
    /// single noisy bin is not read as a valley. Whole-second timestamps put
    /// gaps under ten seconds on integer steps, which the smoothing also hides.
    fn of(seconds: &[f64]) -> Self {
        const STEP: f64 = 0.05;
        const HALF_WIDTH: usize = 3;
        let logs: Vec<f64> = seconds.iter().map(|s| s.max(1.0).log10()).collect();
        let top = logs.iter().copied().fold(0.0, f64::max);
        let n = (top / STEP).floor() as usize + 1;
        let mut raw = vec![0.0; n];
        for l in &logs {
            raw[((l / STEP).floor() as usize).min(n - 1)] += 1.0;
        }
        let mut values = vec![0.0; n];
        for (i, v) in values.iter_mut().enumerate() {
            let (mut sum, mut weight) = (0.0, 0.0);
            for k in 0..=2 * HALF_WIDTH {
                let Some(j) = (i + k).checked_sub(HALF_WIDTH) else { continue };
                if j >= n {
                    continue;
                }
                let w = (HALF_WIDTH + 1 - k.abs_diff(HALF_WIDTH)) as f64;
                sum += raw[j] * w;
                weight += w;
            }
            *v = sum / weight;
        }
        Density { step: STEP, values }
    }

    /// The middle of bin `i`, in seconds. A fractional `i` names a point
    /// between bins.
    fn seconds_at(&self, i: f64) -> f64 {
        10f64.powf((i + 0.5) * self.step)
    }

    fn peak_seconds(&self) -> f64 {
        let i = (0..self.values.len()).max_by(|&a, &b| self.values[a].total_cmp(&self.values[b])).unwrap_or(0);
        self.seconds_at(i as f64)
    }

    /// Valleys at least `min_depth` deep. A valley is a bin, or a run of equal
    /// bins, lower than the bin before it and the bin after it; a flat-bottomed
    /// valley is placed at the middle of its run. Both rims must hold at least
    /// [`RIM_SHARE`] of the peak, so the sparse tail of long gaps, where single
    /// gaps sit between empty bins, is not read as a string of valleys.
    fn valleys(&self, min_depth: f64) -> Vec<Valley> {
        /// The least a rim may hold, as a share of the peak.
        const RIM_SHARE: f64 = 0.02;
        let v = &self.values;
        let peak = v.iter().copied().fold(0.0, f64::max);
        let mut out = Vec::new();
        let mut i = 1;
        while i + 1 < v.len() {
            if v[i] >= v[i - 1] {
                i += 1;
                continue;
            }
            let mut end = i;
            while end + 1 < v.len() && v[end + 1] == v[i] {
                end += 1;
            }
            if end + 1 < v.len() && v[end + 1] > v[i] {
                let left = v[..i].iter().copied().fold(0.0, f64::max);
                let right = v[end + 1..].iter().copied().fold(0.0, f64::max);
                let rim = left.min(right);
                if rim > 0.0 && rim >= RIM_SHARE * peak {
                    let depth = 1.0 - v[i] / rim;
                    if depth >= min_depth {
                        out.push(Valley { seconds: self.seconds_at((i + end) as f64 / 2.0), depth });
                    }
                }
            }
            i = end + 1;
        }
        out
    }
}

/// Gaps the labeler offers, between one minute and one day: shorter gaps are
/// replies and longer ones cross a night, so neither needs a person to judge.
const LABEL_MIN_SECONDS: f64 = 60.0;
const LABEL_MAX_SECONDS: f64 = 86400.0;

pub async fn label_gaps(pool: &PgPool, count: u32) -> CliResult {
    let path = labels_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let done: HashSet<String> = read_labels(&path).map_err(|e| e.to_string())?.into_iter().map(|l| l.after_id).collect();

    // Quarter-decade bins from a minute to a day, sampled evenly, so short and
    // long gaps get the same attention however many of each there are.
    let bins = ((LABEL_MAX_SECONDS.log10() - LABEL_MIN_SECONDS.log10()) * 4.0).ceil() as i64;
    let per_bin = (i64::from(count) + bins - 1) / bins + done.len() as i64;
    let sql = format!(
        "WITH m AS ( \
            SELECT m.id, m.conversation_id AS c, m.occurred_at AS t FROM data_communication_message m \
            WHERE m.conversation_id IS NOT NULL AND {NOT_A_REACTION} \
         ), x AS ( \
            SELECT c, id, lag(id) OVER w AS prev_id, \
                   EXTRACT(EPOCH FROM t - lag(t) OVER w)::float8 AS s \
            FROM m WINDOW w AS (PARTITION BY c ORDER BY t, id) \
         ), y AS ( \
            SELECT c, prev_id, id, s, \
                   row_number() OVER (PARTITION BY floor(log(s::numeric) * 4) ORDER BY random()) AS rn \
            FROM x WHERE s BETWEEN $1 AND $2 \
         ) \
         SELECT c, prev_id, id, s FROM y WHERE rn <= $3 ORDER BY random()"
    );
    let candidates = sqlx::query(&sql)
        .bind(LABEL_MIN_SECONDS)
        .bind(LABEL_MAX_SECONDS)
        .bind(per_bin)
        .fetch_all(pool)
        .await?;

    let tz = timezone(pool).await?;
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    let stdin = std::io::stdin();
    let mut labeled = 0u32;

    ui::section("Label gaps between messages");
    println!("  For each gap, say whether the messages after it continue the same conversation.");
    println!("  Labels are kept on this server, in {}.", path.display());

    for r in candidates {
        if labeled >= count {
            break;
        }
        let (conversation, before_id, after_id, seconds): (String, String, String, f64) =
            (r.try_get("c")?, r.try_get("prev_id")?, r.try_get("id")?, r.try_get("s")?);
        if done.contains(&after_id) {
            continue;
        }

        println!();
        ui::subsection(&format!("Gap {} of {count}: {} between these", labeled + 1, human(seconds)));
        for line in context(pool, &conversation, &before_id, true, &tz).await? {
            println!("  {line}");
        }
        println!("  {:-^60}", format!(" {} later ", human(seconds)));
        for line in context(pool, &conversation, &after_id, false, &tz).await? {
            println!("  {line}");
        }

        let same = loop {
            print!("  Same conversation? [s]ame, [n]ew, [k] skip, [q]uit: ");
            std::io::stdout().flush()?;
            let mut answer = String::new();
            if stdin.lock().read_line(&mut answer)? == 0 {
                return finish(labeled, &path);
            }
            match answer.trim() {
                "s" => break Some(true),
                "n" => break Some(false),
                "k" => break None,
                "q" => return finish(labeled, &path),
                _ => continue,
            }
        };
        let Some(same) = same else { continue };
        let label = GapLabel { before_id, after_id, gap_seconds: seconds, same, labeled_at: chrono::Utc::now() };
        writeln!(out, "{}", serde_json::to_string(&label)?)?;
        labeled += 1;
    }
    finish(labeled, &path)
}

fn finish(labeled: u32, path: &std::path::Path) -> CliResult {
    println!();
    let total = read_labels(path).map_err(|e| e.to_string())?.len();
    ui::ok(&format!("Labeled {labeled} gaps this time, {total} in all."));
    Ok(())
}

/// This server's home time zone, for showing times as the person lived them.
/// UTC when there is no profile row yet or it has no time zone: the times are
/// only for reading, so a missing zone shifts them and loses nothing.
async fn timezone(pool: &PgPool) -> Result<chrono_tz::Tz, Box<dyn std::error::Error>> {
    let tz: Option<Option<String>> = sqlx::query_scalar("SELECT home_timezone FROM app_user_profile LIMIT 1")
        .fetch_optional(pool)
        .await?;
    // absent-ok: the query's own error goes up through `?`; only a missing row,
    // a NULL zone or an unknown zone name falls back, and those mean "no zone set".
    Ok(tz.flatten().and_then(|t| t.parse().ok()).unwrap_or(chrono_tz::UTC))
}

/// Three messages ending at `id` (`up_to`) or starting at it, as lines.
async fn context(
    pool: &PgPool,
    conversation: &str,
    id: &str,
    up_to: bool,
    tz: &chrono_tz::Tz,
) -> Result<Vec<String>, sqlx::Error> {
    const AROUND: i64 = 3;
    const LONGEST: usize = 200;
    let (cmp, order) = if up_to { ("<=", "DESC") } else { (">=", "ASC") };
    let sql = format!(
        "SELECT m.occurred_at, m.from_name, (m.metadata->>'is_from_me') = 'true' AS mine, m.body \
         FROM data_communication_message m, \
              (SELECT occurred_at, id FROM data_communication_message WHERE id = $2) AS anchor \
         WHERE m.conversation_id = $1 AND {NOT_A_REACTION} \
           AND (m.occurred_at, m.id) {cmp} (anchor.occurred_at, anchor.id) \
         ORDER BY m.occurred_at {order}, m.id {order} LIMIT {AROUND}"
    );
    let rows = sqlx::query(&sql).bind(conversation).bind(id).fetch_all(pool).await?;
    let mut lines = Vec::with_capacity(rows.len());
    for r in rows {
        let at: chrono::DateTime<chrono::Utc> = r.try_get("occurred_at")?;
        let mine: Option<bool> = r.try_get("mine")?;
        let who = if mine == Some(true) {
            "You".to_string()
        } else {
            r.try_get::<Option<String>, _>("from_name")?.unwrap_or_else(|| "Them".to_string())
        };
        let body: Option<String> = r.try_get("body")?;
        let body = match body.as_deref().map(str::trim) {
            None | Some("") => "[attachment]".to_string(),
            Some(b) if b.chars().count() > LONGEST => format!("{}…", b.chars().take(LONGEST).collect::<String>()),
            Some(b) => b.replace('\n', " "),
        };
        lines.push(format!("{}  {who}: {body}", at.with_timezone(tz).format("%a %-d %b %H:%M")));
    }
    if up_to {
        lines.reverse();
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Invented gaps: a cluster of replies around ten seconds and a cluster of
    /// overnight pauses around twelve hours, with nothing between.
    fn two_humps() -> Vec<f64> {
        let mut s = Vec::new();
        for i in 0..400 {
            s.push(5.0 + (i % 20) as f64);
        }
        for i in 0..100 {
            s.push(36000.0 + (i % 20) as f64 * 600.0);
        }
        s
    }

    #[test]
    fn the_density_peaks_at_the_reply_cluster() {
        let d = Density::of(&two_humps());
        let peak = d.peak_seconds();
        assert!((3.0..60.0).contains(&peak), "peak at {peak}");
    }

    #[test]
    fn a_valley_sits_between_the_two_clusters() {
        let valleys = Density::of(&two_humps()).valleys(0.5);
        assert!(
            valleys.iter().any(|v| v.seconds > 60.0 && v.seconds < 36000.0),
            "valleys: {valleys:?}"
        );
    }

    #[test]
    fn a_steady_fall_has_no_valley() {
        // Counts that only fall as gaps grow, like replies tailing off.
        let mut s = Vec::new();
        for decade in 0..5 {
            let n = 20000 >> (decade * 2);
            for i in 0..n {
                s.push(10f64.powf(decade as f64 + (i as f64 / n as f64)));
            }
        }
        assert!(Density::of(&s).valleys(0.2).is_empty());
    }

    #[test]
    fn durations_read_in_the_unit_a_person_would_use() {
        assert_eq!(human(12.0), "12 s");
        assert_eq!(human(150.0), "2.5 min");
        assert_eq!(human(5400.0), "1.5 h");
        assert_eq!(human(3.0 * 86400.0), "3.0 d");
    }
}
