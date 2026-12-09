//! The day's cover: a painting for each finished day's page, drawn as a wide
//! band above the page's title.
//!
//! Only what an image model can draw truthfully, and what says this day
//! and no other. The subjects come from two places: the things the day's
//! scout saw in the whole record ([`Seen`]: a dish, a game, an object, a pet,
//! a place, an occasion, an outing, the day's work, the city), and what the
//! page itself names (a public place, a setting its words cue, a thing in
//! its own words). Never a particular person, a home or a medical place,
//! and nothing from a hard part of the day. A day that offers nothing gets
//! no card: there is no fallback subject.
//!
//! What keeps the cards from repeating is memory, not a list of banned
//! subjects: the director reads the last month's cards, and code refuses a
//! subject one of them shows, or a general kind (an outing, work, the city)
//! one of the last few shows ([`stale`]).
//!
//! Every cover is an oil painting. The owner turns covers off with
//! `day_pictures` in the assistant profile's `ui_preferences`.
//!
//! 1. **Find** the candidates: the scout's subjects the day kept
//!    (`wiki_days.picture_subjects`), then in code ([`candidates`]) the
//!    places the page veils that read as names and are no person, home or
//!    medical place, and the generic settings its words cue.
//! 2. **Direct** on the Lite slot: read the page, footnotes stripped, the
//!    candidates and the last month's cards, and choose one candidate by its
//!    number or name a thing in the page's own words, with a scene for the
//!    painter and a caption.
//! 3. **Check** the pick in code ([`check_pick`], [`stale`]): no person, no
//!    home or medical place, nothing no cover shows, and no veiled hard
//!    matter reaches the painter or the caption; a subject from the page is
//!    on the page; it does not repeat a recent card. A failed check is asked
//!    once more, told why, and a second failure is nothing to paint.
//! 4. **Paint** on the Image slot: the recipe, the subject, the scene, the
//!    light the day's weather gives ([`day_light`]), and how it should feel.
//!    The scene carries the day's own setting, so no two days share one. The
//!    picture is wide and is stored whole.
//! 5. **Set** it into the page as a `figure` block after the Abstract,
//!    before the first section, through the editor's document the way a
//!    rewrite writes ([`set_into_page`]), and keep what was painted on the
//!    day (`wiki_days.picture`). A picture figure there whose `style` starts
//!    with `band` is the page's cover; any other is a card from before covers
//!    were bands, which the app does not draw and the next painting replaces.
//!    (A picture inside a section is an older page's, from when one was
//!    painted a week; it is still drawn where it sits.)
//!
//! An hourly tick ([`spawn`]) paints the last few finished days that have a
//! page and no cover, so a page the day summary writes gets its cover within
//! the hour. A page the director found nothing in is asked about again when
//! its text changes or after [`DECLINE_FOR`]. The owner asks for one from the day page's menu
//! (`paint_day`), which paints again over a cover the page already has.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{Duration, NaiveDate, NaiveTime};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use virtues_registry::models::ModelSlot;

use crate::api::day_summary::{self, DayPage};
use crate::api::drive::DriveConfig;
use crate::error::{Error, Result};
use crate::server::yjs::YjsState;
use crate::virtues_api::client::Purpose;
use crate::virtues_api::request::Thinking;

/// The key in `ui_preferences` that holds the owner's choice.
pub const PREFERENCE_KEY: &str = "day_pictures";
/// The description a picture's version carries in History.
pub const PICTURE_VERSION: &str = "Added a picture";
/// The feature the image call is recorded under in `app_ai_calls`.
const IMAGE_FEATURE: &str = "day_picture";

/// How far back the tick looks for a finished day whose page has no cover.
/// It bounds what a run of failures after a paid image can cost.
const LOOKBACK_DAYS: i64 = 3;
/// Days one tick may paint, and image calls the ticks may make in a day.
const MAX_DAYS_ASKED: usize = 3;
/// How often the tick looks for a page without a cover. The day summary runs
/// in its own process and cannot set a cover itself, so this is how soon after
/// a page is written its cover follows.
const TICK_EVERY: std::time::Duration = std::time::Duration::from_secs(3600);
/// A label is two lines of two to four words; past this it is no label.
const CAPTION_MAX_WORDS: usize = 12;
/// How far back the director is shown earlier covers, so one subject is not
/// painted day after day.
const RECENT_DAYS: i64 = 30;
/// The most words a thing the director names may have.
const THING_MAX_WORDS: usize = 5;
/// The director's tries at one day: its pick, and one more after a refusal.
const DIRECTOR_ATTEMPTS: usize = 2;
/// The most candidates the director is shown, places first.
const MAX_CANDIDATES: usize = 8;
/// The director is asked for 60; past this the scene is not a scene.
const SCENE_MAX_WORDS: usize = 90;
const SUBJECT_MAX_CHARS: usize = 80;
/// Longest side of the stored picture, in pixels.
const MAX_SIDE: u32 = 1792;
const JPEG_QUALITY: u8 = 82;

// ── The painter ──────────────────────────────────────────────────────────────

/// What the painter is asked for. It says what the picture is for and how
/// it should feel, and leaves the rest to the painter: a long list of rules
/// about surfaces and edges made every cover the same picture. What is in
/// the picture, and where, comes from the day, in the director's scene.
const PAINTING: &str = "An oil painting that opens one day's page in a person's journal, painted the way a nineteenth-century academic painter would paint a small study from life: finely observed, luminous, in fresh high-key color, with light and space you can believe and everything sitting naturally where it is.";

/// The subject is close and painted in detail, with a few things that were
/// there: a spare picture with the subject small in empty space read as an
/// empty room. The model invents a view through a window when the scene
/// leaves the background open, so the mood says not to.
const MOOD: &str = "It should feel like the quiet of a morning: light, calm and refreshing. The subject is close and large, in the middle of the picture, painted in loving detail: its materials, its colors, the small marks of use. With it are only two or three ordinary things that were there, and behind it the place it was in, as the picture describes it, softer and simpler. Never invent a view through a window, a sea, a harbor or a distant town. Keep the whole palette light and airy, even indoors and in the evening; the calm comes from that light.";

/// The app shows the picture cut to a wide band across the head of the page.
const FORMAT: &str = "The canvas is wide, more than twice as wide as it is tall, and painted to every edge. It is shown cropped to a wide band, so what matters sits in the middle of its height.";

/// What no cover shows, whatever the scene says. Someone who is not drinking
/// reads this page too.
const NEVER: &str = "No people, no lettering, and no alcohol, tobacco or medicine.";

/// The scene first, then the subject named on its own, so the painter never
/// has to infer what the picture is about from the scene's words (an
/// "airport gate" with no airport in the scene came back a garden gate), then
/// the day's light when the weather is known.
fn paint_prompt(subject: &str, scene: &str, light: Option<&str>) -> String {
    let light = light.map(|l| format!(" The light: {l}.")).unwrap_or_default();
    format!("{PAINTING} The picture: {scene} It is a picture of {subject}.{light} {MOOD} {FORMAT} {NEVER}")
}

/// The light a kind of weather gives a cover, by the WMO weather code the
/// weather source reports. Every kind is painted calm: a thunderstorm is a
/// rainy day's soft light. `None` for a code this does not know.
fn light_from(code: i32, high_c: Option<f64>) -> Option<String> {
    let sky = match code {
        0 | 1 => "a clear day, bright clean sunlight, a pale blue sky",
        2 => "a bright day, a few soft white clouds in a pale blue sky",
        3 => "an overcast day, soft even light, a pale grey sky",
        45 | 48 => "a misty day, soft diffused light, pale distances",
        51..=67 | 80..=82 | 95..=99 => "a rainy day, soft even light, a pale blue-grey sky, the ground a little wet",
        71..=77 | 85 | 86 => "a snowy day, soft white light, a pale sky, a little snow on the ground",
        _ => return None,
    };
    let air = match high_c {
        Some(h) if h < 5.0 => ", cold clear air, cool tones",
        Some(h) if h > 27.0 => ", warm air, warm tones",
        _ => "",
    };
    Some(format!("{sky}{air}"))
}

/// The light for `date`'s cover: the weather code its daytime readings show
/// most often, and the day's high. `None` when the day has no weather, and
/// the painter then chooses the light.
async fn day_light(pool: &PgPool, date: NaiveDate) -> Result<Option<String>> {
    let day_tz = crate::timezone::day_timezone(pool, date).await?;
    let (start, end) = day_summary::day_boundaries_utc(date, Some(&day_tz));
    let (code, high): (Option<i32>, Option<f64>) = sqlx::query_as(
        "SELECT (mode() WITHIN GROUP (ORDER BY weather_code) FILTER (WHERE is_day IS NOT FALSE))::int4, \
                max(temperature_c)::float8 \
         FROM data_environment_weather \
         WHERE occurred_at >= $1::timestamptz AND occurred_at < $2::timestamptz AND NOT is_forecast",
    )
    .bind(&start)
    .bind(&end)
    .fetch_one(pool)
    .await?;
    Ok(code.and_then(|c| light_from(c, high)))
}

/// Whether a saved `ui_preferences.day_pictures` leaves covers on. Only "off"
/// turns them off: unset is on, and so is the name of a style an earlier
/// release offered.
pub fn pictures_on_from(value: Option<&str>) -> bool {
    !value.is_some_and(|v| v.trim().eq_ignore_ascii_case("off"))
}

/// Whether the owner has covers on, as the profile holds it.
pub async fn pictures_on(pool: &PgPool) -> Result<bool> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT ui_preferences->>$1 FROM app_assistant_profile LIMIT 1")
            .bind(PREFERENCE_KEY)
            .fetch_optional(pool)
            .await?
            .flatten();
    Ok(pictures_on_from(value.as_deref()))
}

// ── Reading the page ─────────────────────────────────────────────────────────

static FOOTNOTE_MARK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\^([a-z]{2}-\d+)\]").expect("static regex"));
static FOOTNOTE_DEF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[\^([a-z]{2}-\d+)\]:\s*(.*)$").expect("static regex"));
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)\s]+\)").expect("static regex"));
static PERSON_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\(/person/([^)\s]+)\)").expect("static regex"));
static VEILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"⟦([^⟧]+)⟧").expect("static regex"));
/// A veiled name the page uses as a person: "you and ⟦Nick⟧", "with ⟦Nick⟧",
/// "⟦Nick⟧ and you", "⟦Nick⟧ said", "⟦Nick⟧'s". The page's own words say who
/// is a person where it links no one and the record knows them by another
/// spelling.
static PERSON_USE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:\b(?:you and|with|and you and|met|told|asked|called|texted|messaged|hugged|thanked)\s+⟦([^⟧]+)⟧)|(?:⟦([^⟧]+)⟧(?:'s|’s|\s+and you\b|\s+(?:said|says|told|asked|wanted|thought|felt|laughed|cried|called|texted|wrote|joined|came|arrived|left)\b))",
    )
    .expect("static regex")
});
/// A saint's name, as public places carry them ("St. Oriel's"): never a
/// person in the record, whoever else shares the name.
static SAINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:St\.?|Saint)\s+\p{Lu}[\p{L}'’]*").expect("static regex"));
/// A subject that is somebody's home or a medical place, whatever the page
/// calls it. Over-broad on purpose: refusing a public building with "house"
/// in its name costs the page one candidate; painting someone's house costs more.
static PRIVATE_PLACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(home|apartment|condo|bedroom|bathroom|kitchen|living room|backyard|garage|hospital|clinic|doctor|doctor's|dentist|therapist|therapy|pharmacy|urgent care|emergency room|medical|surgery|rehab|hospice)\b|\b(the|a|an|our|my|your|his|her|their)\s+house\b",
    )
    .expect("static regex")
});

/// A thing no cover shows, whatever the page says of it: a person named by
/// their role, what belongs to a death, and medicine, drink, smoke, drugs and
/// weapons. A subject that is only dull (a laptop, a phone, a desk) is not
/// refused here: the last month's cards keep it from coming round too often
/// ([`stale`]). Over-broad on purpose, as [`PRIVATE_PLACE`] is: a refused wine
/// glass costs the page one candidate, and a painted bottle above the page of
/// someone who is not drinking costs more.
static PRIVATE_THING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(baby|babies|child|children|kids?|mother|father|mom|dad|grandmother|grandfather|grandma|grandpa|wife|husband|girlfriend|boyfriend|urns?|caskets?|coffins?|graves?|ashes|pills?|medications?|medicines?|prescriptions?|syringes?|needles?|test results?|pregnancy tests?|beers?|wines?|whiske?ys?|vodka|tequila|bourbon|liquor|cocktails?|champagne|cigarettes?|cigars?|vapes?|joints?|weed|marijuana|cannabis|edibles?|guns?|pistols?|rifles?)\b",
    )
    .expect("static regex")
});

/// A setting a picture may show without the page naming a place.
struct Setting {
    /// The candidate's subject, and what the painter is told it paints.
    name: &'static str,
    /// The noun that tells the painter what the setting is: the scene and the
    /// caption carry it or the whole name, or the painter is left to guess
    /// (an "airport gate" with no airport in the scene came back a garden gate).
    key: &'static str,
    /// The words that say the chosen section was there.
    cues: &'static [&'static str],
}

const GENERIC_SETTINGS: &[Setting] = &[
    Setting { name: "an airport gate", key: "airport", cues: &["airport", "flight", "flew", "plane", "boarded", "boarding"] },
    Setting { name: "the view from a plane window", key: "plane window", cues: &["flight", "flew", "plane", "took off", "landed"] },
    Setting { name: "a train platform", key: "train", cues: &["train", "station"] },
    Setting { name: "a beach", key: "beach", cues: &["beach"] },
    Setting { name: "a park", key: "park", cues: &["park"] },
    Setting { name: "a rainy street", key: "street", cues: &["rain", "rained", "raining", "rainy"] },
    Setting { name: "a lakeshore", key: "lake", cues: &["lake", "lakefront", "lakeshore"] },
    Setting { name: "a hiking trail", key: "trail", cues: &["hike", "hiked", "hiking", "trail"] },
    Setting { name: "a church", key: "church", cues: &["mass", "church", "chapel", "adoration"] },
    Setting { name: "a car on a long drive", key: "car", cues: &["drove", "drive", "driving", "road trip"] },
];

/// One `##` section of a page.
#[derive(Debug, Clone, Default, PartialEq)]
struct Section {
    /// The heading as a reader sees it.
    heading: String,
    /// The heading as [`heading_key`] compares it.
    key: String,
    /// The heading's line, and the line after the section's last.
    start: usize,
    end: usize,
    has_picture: bool,
    /// The heading and the section's own lines as words, figures left out.
    words: String,
}

/// A line as words: footnote markers, link targets and veil marks removed,
/// and escapes and a hard line break read (`AT\&T` is `AT&T`): a page that
/// holds blocks is read as its export, which escapes what would read as
/// markup and ends a line that breaks with a backslash.
fn plain_line(line: &str) -> String {
    // A backslash ending the line is the export's hard line break.
    let trailing = line.len() - line.trim_end_matches('\\').len();
    let line = if trailing % 2 == 1 { &line[..line.len() - 1] } else { line };
    let s = FOOTNOTE_MARK.replace_all(line, "");
    let s = LINK.replace_all(&s, "$1");
    crate::api::wiki_maintainer::unescape(&s).replace(['⟦', '⟧'], "")
}

/// A veiled phrase as words: its escapes read, as [`plain_line`] reads the
/// sentence around it, so the subject a pick names is the one the page says.
fn veiled_words(raw: &str) -> String {
    crate::api::wiki_maintainer::unescape(raw.trim()).trim().to_string()
}

/// Text as it is compared: lowercase, straight quotes, single spaces.
fn fold(s: &str) -> String {
    s.to_lowercase()
        .replace(['’', '‘'], "'")
        .replace(['“', '”'], "\"")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A heading as a pick names it, whatever markup either carries.
fn heading_key(heading: &str) -> String {
    fold(&plain_line(heading.trim().trim_start_matches('#')))
}

/// A field line inside a figure block, as `(key, value)`.
fn figure_field(line: &str) -> Option<(String, &str)> {
    let (k, v) = line.split_once(':')?;
    Some((k.trim().to_ascii_lowercase(), v.trim()))
}

/// The page's `##` sections. The footnote definitions close the body, and a
/// fenced block (a figure, a table of code) is read as one thing.
fn sections(lines: &[&str]) -> Vec<Section> {
    let mut out = Vec::new();
    let mut open: Option<Section> = None;
    // Some(is_figure) while inside a fence.
    let mut fence: Option<bool> = None;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some(is_figure) = fence {
            if t == "```" {
                fence = None;
            } else if is_figure
                && figure_field(t).is_some_and(|(k, v)| k == "kind" && v.eq_ignore_ascii_case("picture"))
            {
                if let Some(s) = open.as_mut() {
                    s.has_picture = true;
                }
            }
            continue;
        }
        if t.starts_with("```") {
            fence = Some(t == crate::api::day_article::FIGURE_FENCE);
            continue;
        }
        let definition = FOOTNOTE_DEF.is_match(t);
        if definition || line.starts_with("# ") || line.starts_with("## ") {
            if let Some(mut s) = open.take() {
                s.end = i;
                out.push(s);
            }
        }
        if definition {
            return out;
        }
        if let Some(h) = line.strip_prefix("## ") {
            let heading = plain_line(h).split_whitespace().collect::<Vec<_>>().join(" ");
            open = Some(Section {
                words: heading.clone(),
                heading,
                key: heading_key(h),
                start: i,
                end: lines.len(),
                has_picture: false,
            });
        } else if let Some(s) = open.as_mut() {
            s.words.push('\n');
            s.words.push_str(&plain_line(line));
        }
    }
    out.extend(open);
    out
}

/// The page before its first section: the Abstract, and on a short page the
/// whole of it. Its key and heading are empty.
fn opening(lines: &[&str]) -> Section {
    let mut words = String::new();
    let mut end = lines.len();
    let mut fence = false;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if fence {
            fence = t != "```";
            continue;
        }
        if t.starts_with("```") {
            fence = true;
            continue;
        }
        if FOOTNOTE_DEF.is_match(t) || line.starts_with("# ") || line.starts_with("## ") {
            end = i;
            break;
        }
        words.push_str(&plain_line(line));
        words.push('\n');
    }
    Section { heading: String::new(), key: String::new(), start: 0, end, has_picture: false, words }
}

/// The lines of the picture figure before the page's first section,
/// `[start, end)`: its cover, or a card from before covers were bands
/// ([`is_band`] tells them apart). A picture inside a section is an older
/// page's, and neither.
fn cover_lines(lines: &[&str]) -> Option<(usize, usize)> {
    // While inside a fence: where it began, whether it is a figure, and
    // whether that figure is a picture.
    let mut fence: Option<(usize, bool, bool)> = None;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some((start, is_figure, is_picture)) = fence.as_mut() {
            if t == "```" {
                if *is_figure && *is_picture {
                    return Some((*start, i + 1));
                }
                fence = None;
            } else if *is_figure
                && figure_field(t).is_some_and(|(k, v)| k == "kind" && v.eq_ignore_ascii_case("picture"))
            {
                *is_picture = true;
            }
            continue;
        }
        if t.starts_with("```") {
            fence = Some((i, t == crate::api::day_article::FIGURE_FENCE, false));
        } else if FOOTNOTE_DEF.is_match(t) || line.starts_with("## ") {
            return None;
        }
    }
    None
}

/// The `style` a cover's figure carries: that it is a band, then how it was
/// painted. The mark rides in `style` because a new figure attribute needs a
/// new document contract version, and a client on the old version deletes
/// what it cannot read (`contract.json`).
const BAND_STYLE: &str = "band:oil";

/// Whether a picture figure's lines mark it as a band.
fn is_band(figure: &[&str]) -> bool {
    figure.iter().any(|l| figure_field(l.trim()).is_some_and(|(k, v)| k == "style" && v.to_ascii_lowercase().starts_with("band")))
}

/// Whether the page has its cover. A card from before covers were bands is
/// not one, so the tick paints over it.
pub(crate) fn holds_cover(md: &str) -> bool {
    let lines: Vec<&str> = md.lines().collect();
    cover_lines(&lines).is_some_and(|(start, end)| is_band(&lines[start..end]))
}

/// The caption on the page's cover, as words.
fn cover_caption(md: &str) -> Option<String> {
    let lines: Vec<&str> = md.lines().collect();
    let (start, end) = cover_lines(&lines)?;
    lines[start..end]
        .iter()
        .filter_map(|l| figure_field(l.trim()))
        .find(|(k, _)| k == "caption")
        .map(|(_, v)| plain_line(v))
        .filter(|c| !c.trim().is_empty())
}

/// The page's `cx` footnotes by id: each section's time span, "2:52 PM" or
/// "9:15 AM–11:40 AM".
fn cx_spans<'a>(lines: &[&'a str]) -> HashMap<&'a str, &'a str> {
    lines
        .iter()
        .copied()
        .filter_map(|l| FOOTNOTE_DEF.captures(l.trim()))
        .filter_map(|c| {
            let (id, text) = (c.get(1)?.as_str(), c.get(2)?.as_str().trim());
            id.starts_with("cx-").then_some((id, text))
        })
        .collect()
}

/// A heading line's time span, from its `cx` footnote.
fn heading_span<'a>(heading: &str, spans: &HashMap<&str, &'a str>) -> Option<&'a str> {
    FOOTNOTE_MARK
        .captures_iter(heading)
        .find_map(|c| spans.get(c.get(1)?.as_str()).copied())
}

/// When a span starts: "9:15 AM" of "9:15 AM–11:40 AM".
fn span_start(span: &str) -> Option<NaiveTime> {
    page_time(span.split('–').next()?)
}

/// The page as the director reads it: no footnotes, no figures, links as
/// their words, veil marks gone, and each section's time span (its `cx`
/// footnote) on the line under its heading.
fn director_page(md: &str) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let spans = cx_spans(&lines);
    let mut out: Vec<String> = Vec::new();
    let mut fence = false;
    for line in &lines {
        let t = line.trim();
        if fence {
            fence = t != "```";
            continue;
        }
        if t.starts_with("```") {
            fence = true;
            continue;
        }
        if FOOTNOTE_DEF.is_match(t) {
            continue;
        }
        let words = plain_line(line);
        if out.last().is_some_and(|l: &String| l.trim().is_empty()) && words.trim().is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix("## ") {
            out.push(words);
            if let Some(span) = heading_span(h, &spans) {
                out.push(format!("({span})"));
            }
            continue;
        }
        out.push(words);
    }
    out.join("\n").trim().to_string()
}

/// What the check needs to know about a page.
#[derive(Debug, Clone, Default)]
pub(crate) struct PageFacts {
    sections: Vec<Section>,
    /// The page before its first section.
    opening: Section,
    /// The page as words (see [`director_page`]).
    plain: String,
    /// The same, folded (see [`fold`]).
    words: String,
    /// The day's people, the owner and everyone the page links, by every name
    /// they go by: a name in a scene or a caption is a person.
    names: Vec<String>,
    /// Every phrase the page veils: the names of people and places, and the
    /// phrases about hard or intimate things.
    veiled: Vec<String>,
}

impl PageFacts {
    /// `names` is the day's people as the record knows them; the names the
    /// page links are added here.
    pub(crate) fn read(md: &str, names: Vec<String>) -> Self {
        let lines: Vec<&str> = md.lines().collect();
        let mut names = names;
        names.extend(PERSON_LINK.captures_iter(md).filter_map(|c| {
            let text = c.get(1)?.as_str().replace(['⟦', '⟧'], "");
            Some(veiled_words(&text))
        }));
        names.extend(PERSON_USE.captures_iter(md).filter_map(|c| {
            let name = c.get(1).or_else(|| c.get(2))?.as_str();
            // "with ⟦the museum's director⟧" is not a name; a person reads as one.
            reads_as_name(name).then(|| veiled_words(name))
        }));
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| n.chars().filter(|c| c.is_alphabetic()).count() >= 2 && seen.insert(n.clone()));
        let mut seen = std::collections::HashSet::new();
        let veiled = VEILED
            .captures_iter(md)
            .filter_map(|c| Some(veiled_words(c.get(1)?.as_str())))
            .filter(|v| !v.is_empty() && seen.insert(fold(v)))
            .collect();
        let plain = director_page(md);
        PageFacts {
            sections: sections(&lines),
            opening: opening(&lines),
            words: fold(&plain),
            plain,
            names,
            veiled,
        }
    }
}

/// A name's first word, when it can stand for the person: senders the record
/// keeps as people include "The Acme Team" and "My Bank", and "The" or "My"
/// would read as a name in every scene.
fn first_name(full: &str) -> Option<String> {
    const NOT_NAMES: &[&str] = &["the", "a", "an", "my", "our", "your", "mr", "mrs", "ms", "dr", "team"];
    let first = full.split_whitespace().next()?;
    let bare = first.trim_end_matches('.').to_lowercase();
    (full.split_whitespace().count() > 1 && first.chars().count() > 1 && !NOT_NAMES.contains(&bare.as_str()))
        .then(|| first.to_string())
}

/// Every name the day's people and the owner go by: each name in full, its
/// first word and aliases. A deny list: a common word that is
/// also someone's name costs a picture, never a leak.
async fn day_names(pool: &PgPool, date: NaiveDate, md: &str) -> Result<Vec<String>> {
    let linked: Vec<String> = PERSON_LINK
        .captures_iter(md)
        .filter_map(|c| Some(c.get(2)?.as_str().to_string()))
        .collect();
    let (start, end) = crate::timezone::day_window(pool, date).await?;
    let rows: Vec<(String, Vec<String>)> = sqlx::query_as(&format!(
        "SELECT p.name, {} FROM wiki_people p \
         WHERE p.id = ANY($1) \
            OR p.id = (SELECT self_person_id FROM app_user_profile LIMIT 1) \
            OR p.id IN (SELECT entity_id FROM wiki_refs \
                        WHERE entity_type = 'person' AND occurred_at >= $2 AND occurred_at < $3)",
        crate::api::aliases::list_sql("p.id")
    ))
    .bind(&linked)
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    let mut names = Vec::new();
    for (name, aliases) in rows {
        let full = crate::api::day_article::clean_name(&name);
        names.extend(first_name(&full));
        names.push(full);
        names.extend(aliases.iter().map(|a| crate::api::day_article::clean_name(a)));
    }
    Ok(names)
}

// ── The candidates ───────────────────────────────────────────────────────────

/// A thing from the day the card could show, as the day's scout hands it
/// over (`skills/day-summary-eod/references/scout.md`, PICTURES). The scout
/// reads the whole day, so a subject here need not be on the page.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Seen {
    #[serde(default)]
    pub subject: String,
    /// One of [`SEEN_KINDS`].
    #[serde(default)]
    pub kind: String,
    /// How the painter should draw it.
    #[serde(default)]
    pub look: String,
    /// Where it was that day, as a painter could show it. Empty from a scout
    /// that ran before this was asked for.
    #[serde(default, rename = "where")]
    pub place: String,
}

/// The kinds a scout's subject comes in.
const SEEN_KINDS: &[&str] = &["dish", "game", "object", "pet", "place", "occasion", "outing", "work", "city"];
/// Kinds that fit many days. One of these is not painted again while one of
/// the last [`GENERAL_GAP`] cards shows the same kind.
const GENERAL_KINDS: &[&str] = &["outing", "work", "city", "setting"];
const GENERAL_GAP: usize = 5;
/// The most subjects kept from one scout.
const MAX_SEEN: usize = 6;
const LOOK_MAX_WORDS: usize = 40;
const WHERE_MAX_WORDS: usize = 30;

/// The scout's subjects as the day keeps them: one line each, a known kind,
/// no home or medical place and nothing no cover shows, no subject twice.
pub(crate) fn clean_seen(seen: &[Seen]) -> Vec<Seen> {
    let mut out: Vec<Seen> = Vec::new();
    for s in seen {
        let subject = one_line(&s.subject).replace(['⟦', '⟧'], "");
        let subject = subject.trim().trim_end_matches('.').trim().to_string();
        let kind = s.kind.trim().to_ascii_lowercase();
        let look: Vec<&str> = s.look.split_whitespace().take(LOOK_MAX_WORDS).collect();
        if subject.is_empty()
            || subject.chars().count() > SUBJECT_MAX_CHARS
            || !SEEN_KINDS.contains(&kind.as_str())
            || PRIVATE_PLACE.is_match(&subject)
            || PRIVATE_THING.is_match(&subject)
            || out.iter().any(|o| fold(&o.subject) == fold(&subject))
        {
            continue;
        }
        let place: Vec<&str> = s.place.split_whitespace().take(WHERE_MAX_WORDS).collect();
        out.push(Seen { subject, kind, look: one_line(&look.join(" ")), place: one_line(&place.join(" ")) });
        if out.len() == MAX_SEEN {
            break;
        }
    }
    out
}

/// Keep the scout's subjects on the day, replacing what an earlier write
/// kept.
pub(crate) async fn keep_seen(pool: &PgPool, date: NaiveDate, seen: &[Seen]) -> Result<()> {
    sqlx::query("UPDATE wiki_days SET picture_subjects = $1 WHERE date = $2")
        .bind(serde_json::json!(clean_seen(seen)))
        .bind(date)
        .execute(pool)
        .await?;
    Ok(())
}

/// The subjects the day's scout kept. None for a day written before the
/// scout handed any over, or a day with no page.
async fn load_seen(pool: &PgPool, date: NaiveDate) -> Result<Vec<Seen>> {
    // absent-ok: no row is a date with no day, and NULL a day written before
    // the scout kept subjects. Both mean the page is all there is to pick from.
    let kept: Option<serde_json::Value> = sqlx::query_scalar("SELECT picture_subjects FROM wiki_days WHERE date = $1")
        .bind(date)
        .fetch_optional(pool)
        .await?
        .flatten();
    let Some(kept) = kept else { return Ok(Vec::new()) };
    Ok(clean_seen(&serde_json::from_value::<Vec<Seen>>(kept)?))
}

/// The scout's subjects ahead of what the page offers. A subject that names
/// one of the day's people is left out.
pub(crate) fn with_seen(seen: &[Seen], facts: &PageFacts, found: Vec<Candidate>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = seen
        .iter()
        .filter(|s| !subject_names_person(&s.subject, &facts.names))
        .map(|s| Candidate {
            section: String::new(),
            heading: String::new(),
            time: None,
            subject: s.subject.clone(),
            sentence: String::new(),
            setting: false,
            first: false,
            seen: Some(s.clone()),
        })
        .collect();
    out.extend(found.into_iter().filter(|c| !seen.iter().any(|s| fold(&s.subject) == fold(&c.subject))));
    out
}

/// Something a picture may show, found on the page by code. The director
/// only chooses among these; it never names a section or a subject itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Candidate {
    /// The section's [`heading_key`]; empty for the page's opening.
    section: String,
    /// The section's heading as a reader sees it; empty for the opening.
    heading: String,
    /// The section's time span as the page gives it, "9:15 AM–11:40 AM".
    time: Option<String>,
    /// The place as the page names it, or the setting's name.
    subject: String,
    /// The sentence it was found in, as words.
    sentence: String,
    /// A generic setting, not a place the page names.
    setting: bool,
    /// The day's first visit to this place in the record.
    first: bool,
    /// The scout's subject, when the candidate is one and not from the page.
    seen: Option<Seen>,
}

/// The words a place's name can hold in lowercase ("Salt & the Sea",
/// "National Museum of Ireland").
const NAME_SMALL_WORDS: &[&str] = &[
    "the", "of", "and", "at", "on", "in", "by", "for", "a", "an", "de", "del", "la", "le", "du", "da", "di", "van",
    "von",
];

/// Whether a veiled phrase reads as a proper name: a capitalized word, and
/// every other word capitalized, a number, or one of [`NAME_SMALL_WORDS`].
/// The page also veils hard matters ("his lost wallet", "the clinic"),
/// which read as ordinary words; a phrase that is not plainly a name is left
/// out.
fn reads_as_name(phrase: &str) -> bool {
    let mut capitalized = false;
    for word in phrase.split_whitespace() {
        let Some(first) = word.chars().find(|c| c.is_alphanumeric()) else {
            continue;
        };
        if first.is_uppercase() {
            capitalized = true;
        } else if !first.is_numeric() {
            let bare = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            if !NAME_SMALL_WORDS.contains(&bare.as_str()) {
                return false;
            }
        }
    }
    capitalized
}

/// Whether a phrase the page veils may be a candidate: it reads as a name,
/// short enough to be a subject, and is no person and no home or medical
/// place by the same tests [`check_pick`] makes.
fn paintable_place(phrase: &str, facts: &PageFacts) -> bool {
    !phrase.is_empty()
        && phrase.chars().count() <= SUBJECT_MAX_CHARS
        && reads_as_name(phrase)
        && !PRIVATE_PLACE.is_match(phrase)
        && !subject_names_person(phrase, &facts.names)
}

/// Words that end in a period without ending a sentence ("St. Oriel's Cathedral").
const ABBREVIATIONS: &[&str] = &["st", "mt", "ft", "mr", "mrs", "ms", "dr", "jr", "sr", "ave", "vs", "no"];

/// A line of words cut into its sentences.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let Some(&(next_at, next)) = chars.peek() else {
            break;
        };
        if !matches!(c, '.' | '!' | '?') || !next.is_whitespace() {
            continue;
        }
        let word = text[from..i].rsplit(|ch: char| !ch.is_alphanumeric()).next().unwrap_or_default();
        if c == '.' && ABBREVIATIONS.contains(&word.to_lowercase().as_str()) {
            continue;
        }
        out.push(text[from..=i].trim());
        from = next_at;
    }
    out.push(text[from..].trim());
    out.retain(|s| !s.is_empty());
    out
}

/// The first sentence of `words` that `holds` says yes to; the whole line
/// when only the line as a whole does (a name split by a period nobody
/// listed); `None` when the line does not.
fn sentence_in(words: &str, holds: impl Fn(&str) -> bool) -> Option<String> {
    if !holds(words) {
        return None;
    }
    let found = sentences(words).into_iter().find(|s| holds(s));
    Some(found.unwrap_or(words.trim()).to_string())
}

/// What the page offers a picture, in page order, places before settings,
/// at most [`MAX_CANDIDATES`]: for each section that holds no picture yet,
/// every phrase its own lines veil that is [`paintable_place`], and every
/// generic setting its own words cue, each once per section with the
/// sentence that holds it. Figures inside a section are not its lines.
pub(crate) fn candidates(md: &str, facts: &PageFacts, firsts: &[String]) -> Vec<Candidate> {
    let lines: Vec<&str> = md.lines().collect();
    let spans = cx_spans(&lines);
    let mut places = Vec::new();
    let mut settings = Vec::new();
    let mut seen_place = std::collections::HashSet::new();
    let mut seen_setting = std::collections::HashSet::new();
    let first_visits: Vec<String> = firsts.iter().map(|f| fold(f)).collect();
    // The sections before the opening: a place the Abstract and a section
    // both name is offered with its section's time and sentence.
    for section in facts.sections.iter().chain(std::iter::once(&facts.opening)) {
        let heading_line = (!section.key.is_empty()).then(|| lines.get(section.start).copied()).flatten();
        let time = heading_line.and_then(|h| heading_span(h, &spans)).map(str::to_string);
        let from = if section.key.is_empty() { section.start } else { section.start + 1 };
        let mut own: Vec<(&str, String)> = Vec::new();
        let mut fence = false;
        for &line in lines.get(from..section.end).unwrap_or_default() {
            let t = line.trim();
            if fence {
                fence = t != "```";
            } else if t.starts_with("```") {
                fence = true;
            } else {
                own.push((line, plain_line(line)));
            }
        }
        if let Some(h) = heading_line {
            own.push((h, section.heading.clone()));
        }
        let candidate = |subject: &str, sentence: String, setting: bool| Candidate {
            section: section.key.clone(),
            heading: section.heading.clone(),
            time: time.clone(),
            subject: subject.to_string(),
            sentence,
            setting,
            first: !setting && first_visits.contains(&fold(subject)),
            seen: None,
        };

        for (line, words) in &own {
            for c in VEILED.captures_iter(line) {
                let phrase = veiled_words(&c[1]);
                let phrase = phrase.as_str();
                if !paintable_place(phrase, facts) || !seen_place.insert(fold(phrase)) {
                    continue;
                }
                let sentence = sentence_in(words, |s| has_phrase(s, phrase, false)).unwrap_or_else(|| words.clone());
                places.push(candidate(phrase, sentence, false));
            }
        }
        for setting in GENERIC_SETTINGS {
            let cued = |s: &str| setting.cues.iter().any(|c| has_phrase(s, c, false));
            if !cued(&section.words) || !seen_setting.insert(setting.name) {
                continue;
            }
            let sentence = own
                .iter()
                .find_map(|(_, words)| sentence_in(words, cued))
                .unwrap_or_else(|| section.heading.clone());
            settings.push(candidate(setting.name, sentence, true));
        }
    }
    places.extend(settings);
    places.truncate(MAX_CANDIDATES);
    places
}

// ── The director ─────────────────────────────────────────────────────────────

const DIRECTOR_PROMPT: &str = r#"You choose the cover of one day's page: a wide, calm painting of one subject where the day had it, across the head of the page, with a short label under it. A painter who knows nothing about this person paints it from your words alone.

After the page comes a numbered list of candidates. Those marked "from the day" were seen in the day's whole record by someone who read all of it, so they are real even when the page does not mention them; each says what kind of thing it is and how it looks, and they are listed with the most telling first. The page tells only part of a day. When it is short, or about something no painter could draw, the candidates from the day are what the day had, and one of them is the cover. The rest are places the page names and settings it describes, each with its section, the section's time, and the sentence it comes from.

Choose the one that says this day and no other, by its number. In this order:
1. A thing the day turned on: a dish, a game, an object, a pet, the symbol of the day's occasion.
2. A public place the person was at that day. Not a place someone mentioned, suggested or planned, and not one they only passed. A first visit comes before a place they have been before.
3. How they moved through the day or what the day's work was: an outing, a setting, the work on the desk.
4. The city the day was in.
When no candidate fits and the page itself names a thing the day turned on, in a light moment, answer with "thing": two to five words copied exactly from the page.

<recent>, when it is there, lists the last month's covers, newest first, some with their kind. A cover is dull when the reader has seen it before, so never choose a subject that is on that list, and prefer a kind the last few covers do not show. A laptop, a drive or a skyline is a good cover once and a poor one every week.

Never a person, someone's home, a medical place, or anything from a hard, private or intimate part of the day. Never medicine, alcohol, tobacco or drugs, and never a weapon (a sword from a game is an object from a story). A game, film or show is painted as an object from it, never as a screen.

The scene is the whole picture, written for the painter in at most 60 words. First the subject and how it looks (for a candidate from the day, its "Looks" line; otherwise as the page tells it: what kind, its colors, its state). Then where it is, as this day had it (for a candidate from the day, its "Where" line; otherwise from the page): the kind of place, what it rests on or stands in, the time of day, the season. The setting is what makes this day's cover unlike another day's, so take it from the day and never reach for a stock one. Keep it to one subject in one quiet setting that a painter takes in at a glance, with little else in it. A thing that was at home is set in an ordinary corner anyone might have, such as a table by a window, a windowsill or a doorstep, and never in a room described closely. The painter is given the day's weather, so leave the sky and the light to it. Invent nothing the day contradicts. No people. Name no person, and no place but the subject.

The caption is the cover's label: two short lowercase lines joined by " / ". The first names the subject in two to four words; the second says when or how, in two to four words, from the page. For example "plum cake / a sunday bake", "ashgrove museum / a first visit", "the dog / a long morning walk". Name no person, and do not say the subject twice.

Answer with JSON only, one of:
{"pick": {"candidate": <number>, "scene": "<the scene>", "caption": "<the caption>"}}
{"pick": {"thing": "<words from the page>", "scene": "<the scene>", "caption": "<the caption>"}}
{"pick": null}
Use null only when every candidate breaks a rule above and the page names no thing to paint. A quiet day still gets a cover: a pot of tea, a plant on the sill, a pair of running shoes."#;

fn director_prompt(
    date: NaiveDate,
    high_c: Option<f64>,
    low_c: Option<f64>,
    md: &str,
    candidates: &[Candidate],
    recent: &[String],
) -> String {
    let mut p = format!("<day>\n{}", date.format("%A, %B %-d, %Y"));
    if let (Some(h), Some(l)) = (high_c, low_c) {
        p.push_str(&format!(". High {h:.0}°C, low {l:.0}°C"));
    }
    p.push_str(".\n</day>\n\n");
    p.push_str(&format!("<page>\n{}\n</page>\n\n<candidates>\n", director_page(md)));
    for (i, c) in candidates.iter().enumerate() {
        if let Some(seen) = &c.seen {
            p.push_str(&format!("{}. {} (from the day: {})\n   Looks: {}\n", i + 1, seen.subject, seen.kind, seen.look));
            if !seen.place.is_empty() {
                p.push_str(&format!("   Where: {}\n", seen.place));
            }
            continue;
        }
        let kind = match (c.setting, c.first) {
            (true, _) => "a setting",
            (false, true) => "a place the page names, a first visit",
            (false, false) => "a place the page names",
        };
        let heading = if c.heading.is_empty() { "the page's opening" } else { c.heading.as_str() };
        let section = match &c.time {
            Some(time) => format!("{heading}, {time}"),
            None => heading.to_string(),
        };
        p.push_str(&format!(
            "{}. {} ({kind})\n   Section: {section}\n   Sentence: {}\n",
            i + 1,
            c.subject,
            c.sentence
        ));
    }
    p.push_str("</candidates>\n");
    if !recent.is_empty() {
        p.push_str("\n<recent>\n");
        for caption in recent {
            p.push_str(&format!("- {caption}\n"));
        }
        p.push_str("</recent>\n");
    }
    p
}

/// What the director chose: a candidate by its number as it was shown, from
/// 1, and the words for it. Everything else comes from the candidate.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct Pick {
    /// The candidate's number, or 0 with a `thing`.
    #[serde(default)]
    pub candidate: usize,
    /// A thing the day turned on, in the page's own words, in place of a
    /// candidate.
    #[serde(default)]
    pub thing: String,
    #[serde(default)]
    pub scene: String,
    #[serde(default)]
    pub caption: String,
}

#[derive(Deserialize)]
struct Answer {
    pick: Option<Pick>,
}

/// The director's JSON, from the first `{` to the last `}`. `None` when it
/// does not read; `Some(None)` when it chose nothing.
fn parse_answer(raw: &str) -> Option<Option<Pick>> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str::<Answer>(raw.get(s..=e)?).ok().map(|a| a.pick)
}

// ── The check ────────────────────────────────────────────────────────────────

/// A pick that passed the check, ready for the painter and the page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Checked {
    /// What the painter is told it paints: the place or the thing as the
    /// page names it, or the setting's own name.
    pub subject: String,
    pub scene: String,
    /// The subject veiled when it names a place, as the page veils it.
    pub caption: String,
    /// What kind of subject it is: one of [`SEEN_KINDS`], or "place",
    /// "setting", "thing", or "asked" for one you typed.
    pub kind: String,
}

/// One line: single spaces, no backticks (a figure field is one line, and a
/// backtick run could close its fence).
fn one_line(s: &str) -> String {
    s.replace('`', "").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Whether `needle` stands as a phrase of its own in `hay`: not inside a
/// longer word. Quotes are straightened on both sides first.
fn has_phrase(hay: &str, needle: &str, case_sensitive: bool) -> bool {
    let needle = needle.trim().replace(['’', '‘'], "'");
    if needle.is_empty() {
        return false;
    }
    let flags = if case_sensitive { "" } else { "(?i)" };
    let pattern = format!(r"{flags}(?:^|[^\p{{L}}\p{{N}}]){}(?:[^\p{{L}}\p{{N}}]|$)", regex::escape(&needle));
    Regex::new(&pattern).is_ok_and(|re| re.is_match(&hay.replace(['’', '‘'], "'")))
}

/// A pattern for `phrase` in any case, its apostrophes straight or curly.
fn phrase_regex(phrase: &str) -> Option<Regex> {
    let escaped = regex::escape(phrase.trim().replace(['’', '‘'], "'").as_str()).replace('\'', "['’‘]");
    Regex::new(&format!("(?i){escaped}")).ok()
}

/// `text` with every mention of `subject` taken out, so what is left is
/// everything the pick says besides its place.
fn without(text: &str, subject: &str) -> String {
    match phrase_regex(subject) {
        Some(re) => re.replace_all(text, " ").into_owned(),
        None => text.to_string(),
    }
}

/// The generic setting a subject is; `None` when it names a place instead.
fn generic_setting(subject: &str) -> Option<&'static Setting> {
    let bare = |s: &str| -> String {
        let f = fold(s);
        let f = f.trim_end_matches('.');
        ["a ", "an ", "the "]
            .iter()
            .find_map(|a| f.strip_prefix(a))
            .unwrap_or(f)
            .to_string()
    };
    let want = bare(subject);
    GENERIC_SETTINGS.iter().find(|s| bare(s.name) == want)
}

/// Whether `text` names what is painted: the place as the pick names it, or
/// the setting's name or its key noun.
fn names_subject(text: &str, subject: &str, setting: Option<&Setting>) -> bool {
    match setting {
        Some(s) => has_phrase(text, s.name, false) || has_phrase(text, s.key, false),
        // A label names a place without its article ("ashgrove museum").
        None => has_phrase(text, unarticled(subject), false),
    }
}

/// Whether a subject names a person: any name anyone in the day goes by,
/// a first name alone included ("Lunch with Nick at Salt & the Sea"),
/// since the scene and caption are checked with the subject taken out. A
/// saint's name is not a person ("St. Oriel's Cathedral" when someone is
/// called Oriel).
fn subject_names_person(subject: &str, names: &[String]) -> bool {
    let subject_folded = fold(subject);
    let unsainted = SAINT.replace_all(subject, " ");
    names
        .iter()
        .any(|n| has_phrase(&unsainted, n, true) || subject_folded == fold(n))
}

/// The candidate a pick chose, by the number the director was shown.
fn chosen<'a>(pick: &Pick, candidates: &'a [Candidate]) -> Option<&'a Candidate> {
    candidates.get(pick.candidate.checked_sub(1)?)
}

/// A phrase without its leading article.
fn unarticled(phrase: &str) -> &str {
    let lower = phrase.to_ascii_lowercase();
    ["the ", "a ", "an "].iter().find(|a| lower.starts_with(**a)).map_or(phrase, |a| &phrase[a.len()..])
}

/// The thing a pick names, held to the page: its words stand on the page as
/// a phrase, in a sentence that veils no hard matter, and are no person, no
/// home or medical place, and nothing the page veils (a veiled name is a
/// place, and comes as a candidate).
fn thing_subject(pick: &Pick, facts: &PageFacts) -> std::result::Result<String, &'static str> {
    let subject = one_line(&pick.thing).replace(['⟦', '⟧'], "");
    let subject = subject.trim().trim_end_matches('.').trim().to_string();
    if subject.is_empty() || word_count(&subject) > THING_MAX_WORDS || subject.chars().count() > SUBJECT_MAX_CHARS {
        return Err("the thing is not one to five words");
    }
    if !has_phrase(&facts.plain, &subject, false) {
        return Err("the thing is not on the page in those words");
    }
    if PRIVATE_PLACE.is_match(&subject) {
        return Err("the subject is a home or a medical place");
    }
    if PRIVATE_THING.is_match(&subject) {
        return Err("the thing is one no cover shows");
    }
    if subject_names_person(&subject, &facts.names) {
        return Err("the subject names a person");
    }
    // The page veils a title as it veils a name ("⟦Moonfall Saga⟧"),
    // and a title is still a thing to paint: the caption veils it in turn,
    // so "Hide names" blurs the card. A veiled phrase that does not read as
    // a name is a hard matter, and stays off the card.
    if facts
        .veiled
        .iter()
        .filter(|v| !reads_as_name(v))
        .any(|v| has_phrase(v, &subject, false) || has_phrase(&subject, v, false))
    {
        return Err("the thing is something the page veils");
    }
    // Every sentence that names the thing must be light. The opening is
    // judged only on a page with no sections: it sums up the whole day, so a
    // thing it names beside a hard matter is not in that matter.
    let hard: Vec<&String> = facts.veiled.iter().filter(|v| !reads_as_name(v)).collect();
    let body: Vec<&str> = if facts.sections.is_empty() {
        vec![facts.opening.words.as_str()]
    } else {
        facts.sections.iter().map(|s| s.words.as_str()).collect()
    };
    let naming_in = |texts: &[&str]| -> Vec<String> {
        texts
            .iter()
            .flat_map(|w| w.lines())
            .flat_map(sentences)
            .filter(|s| has_phrase(s, &subject, false))
            .map(str::to_string)
            .collect()
    };
    let mut naming = naming_in(&body);
    // A thing only the opening names in those words ("a slow-roasted
    // ham", where the section says "the ham") is judged by the
    // opening's own sentences.
    if naming.is_empty() && !facts.sections.is_empty() {
        naming = naming_in(&[facts.opening.words.as_str()]);
    }
    let light = !naming.is_empty() && naming.iter().all(|s| !hard.iter().any(|v| has_phrase(s, v, false)));
    if !light {
        return Err("the thing comes from a sentence about something the page veils");
    }
    Ok(subject)
}

/// Code's check on the director's pick, all of it again: code found the
/// candidate, or finds the thing on the page, and the check still holds it to
/// every rule. A scout's subject need not be on the page, so it is held to
/// the rules about what no card shows and not to the page's words. `Err`
/// says which rule refused it, for the log and the director's second try.
/// Whether the subject was painted lately is [`stale`]'s to say.
pub(crate) fn check_pick(
    pick: &Pick,
    candidates: &[Candidate],
    facts: &PageFacts,
) -> std::result::Result<Checked, &'static str> {
    let thing = pick.candidate == 0 && !pick.thing.trim().is_empty();
    let seen = if thing { None } else { chosen(pick, candidates).and_then(|c| c.seen.as_ref()) };
    let (subject, section, generic) = if thing {
        (thing_subject(pick, facts)?, None, None)
    } else if let Some(seen) = seen {
        let subject = seen.subject.clone();
        if PRIVATE_PLACE.is_match(&subject) {
            return Err("the subject is a home or a medical place");
        }
        if PRIVATE_THING.is_match(&subject) {
            return Err("the thing is one no cover shows");
        }
        if subject_names_person(&subject, &facts.names) {
            return Err("the subject names a person");
        }
        if facts
            .veiled
            .iter()
            .filter(|v| !reads_as_name(v))
            .any(|v| has_phrase(v, &subject, false) || has_phrase(&subject, v, false))
        {
            return Err("the thing is something the page veils");
        }
        (subject, None, None)
    } else {
        let candidate = chosen(pick, candidates).ok_or("the candidate number is not on the list")?;
        let section = if candidate.section.is_empty() {
            &facts.opening
        } else {
            facts
                .sections
                .iter()
                .find(|s| s.key == candidate.section)
                .ok_or("the section is not on the page")?
        };
        let subject = one_line(&candidate.subject).replace(['⟦', '⟧'], "");
        let subject = subject.trim_end_matches('.').trim().to_string();
        if subject.is_empty() || subject.chars().count() > SUBJECT_MAX_CHARS {
            return Err("no subject");
        }
        let generic = generic_setting(&subject);
        match generic {
            // The section's own words, not the page's: "boarding" in the
            // morning does not put the afternoon's lunch at an airport gate.
            Some(setting) => {
                if !setting.cues.iter().any(|c| has_phrase(&section.words, c, false)) {
                    return Err("the section does not say the day was in that setting");
                }
            }
            None => {
                if !facts.words.contains(&fold(&subject)) {
                    return Err("the subject is not on the page");
                }
                if PRIVATE_PLACE.is_match(&subject) {
                    return Err("the subject is a home or a medical place");
                }
                if subject_names_person(&subject, &facts.names) {
                    return Err("the subject names a person");
                }
            }
        }
        (subject, Some(section), generic)
    };

    let scene = one_line(&pick.scene).replace(['⟦', '⟧'], "");
    if scene.is_empty() || word_count(&scene) > SCENE_MAX_WORDS {
        return Err("the scene is empty or too long");
    }
    let caption = one_line(&pick.caption).replace(['⟦', '⟧'], "");
    if caption.is_empty() || word_count(&caption) > CAPTION_MAX_WORDS {
        return Err("the caption is empty or too long");
    }

    let subject_folded = fold(&subject);
    for text in [&scene, &caption] {
        let rest = without(text, unarticled(&subject));
        // A name inside the place's own name, or a saint's, is not a person.
        let unsainted = SAINT.replace_all(&rest, " ");
        if facts.names.iter().any(|n| has_phrase(&unsainted, n, true)) {
            return Err("the scene or caption names a person");
        }
        // A veiled place's proper name (the city the day was in) is setting,
        // and the name checks above already keep people out; what stays out
        // is the veil's other phrases, the hard matters said around.
        if facts
            .veiled
            .iter()
            .filter(|v| !subject_folded.contains(&fold(v)) && !reads_as_name(v))
            .any(|v| has_phrase(&rest, v, false))
        {
            return Err("the scene or caption names something the page veils");
        }
    }
    // A thing is named whatever article it takes: the page's "the chess
    // board" is the painter's "a chess board".
    let named = |text: &str| {
        if thing {
            has_phrase(text, unarticled(&subject), false)
        } else {
            names_subject(text, &subject, generic)
        }
    };
    // The painter is told a scout's subject on its own line, and its label
    // may call it what the day did ("the dog" as "a morning walk").
    if seen.is_none() && !named(&scene) {
        return Err("the scene does not name the subject");
    }
    if section.is_some_and(|s| !s.key.is_empty() && fold(&caption).trim_end_matches('.') == s.key) {
        return Err("the caption is only the section's heading");
    }
    if seen.is_none() && !named(&caption) {
        return Err("the caption does not name the subject");
    }
    // The caption sits on the page. A veiled phrase in it besides the subject
    // must be a place the page names (the city the day was in), and it is
    // veiled there as the page veils it; anything else the page veils (a
    // hard matter, a medical place) keeps the caption off the page.
    let caption_rest = without(&caption, unarticled(&subject));
    let places: Vec<&String> = facts
        .veiled
        .iter()
        .filter(|v| !subject_folded.contains(&fold(v)) && paintable_place(v, facts))
        .collect();
    if facts
        .veiled
        .iter()
        .filter(|v| !subject_folded.contains(&fold(v)) && !places.contains(v))
        .any(|v| has_phrase(&caption_rest, v, false))
    {
        return Err("the caption names something the page veils");
    }
    // A named place, or a thing the page veils (a title), is veiled in the
    // caption as the page veils it, so the page's "Hide names" hides it on
    // the picture too.
    // The subject as the label writes it, with its article or without.
    let loose = thing || seen.is_some();
    let veiled_thing = loose
        && facts.veiled.iter().any(|v| has_phrase(v, &subject, false) || has_phrase(&subject, v, false));
    let written = if has_phrase(&caption, &subject, false) { subject.as_str() } else { unarticled(&subject) };
    let mut caption = match (generic, phrase_regex(written)) {
        (None, Some(re)) if !loose || veiled_thing => re.replace_all(&caption, "⟦$0⟧").into_owned(),
        _ => caption,
    };
    for place in places.iter().filter(|p| has_phrase(&caption_rest, p, false)) {
        if let Some(re) = phrase_regex(place) {
            caption = re.replace_all(&caption, "⟦$0⟧").into_owned();
        }
    }

    let kind = match (seen, thing, generic) {
        (Some(seen), _, _) => seen.kind.clone(),
        (None, true, _) => "thing".to_string(),
        (None, false, Some(_)) => "setting".to_string(),
        (None, false, None) => "place".to_string(),
    };
    Ok(Checked {
        kind,
        subject: generic.map_or(subject, |s| s.name.to_string()),
        scene,
        caption,
    })
}

/// A card as it was painted on one of the last [`RECENT_DAYS`] days.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Recent {
    pub caption: String,
    /// What it showed and of what kind, for a card painted since the day
    /// kept them (`wiki_days.picture`).
    pub subject: Option<String>,
    pub kind: Option<String>,
}

impl Recent {
    /// The card as the director reads it in `<recent>`.
    fn line(&self) -> String {
        match &self.kind {
            Some(kind) => format!("{} ({kind})", self.caption),
            None => self.caption.clone(),
        }
    }
}

/// Why a checked pick would repeat a recent card, newest first in `recent`:
/// the same subject as any of them, or a kind that fits many days
/// ([`GENERAL_KINDS`]) that one of the last [`GENERAL_GAP`] already shows.
/// A dull subject is fine once; this is what keeps it from being every day.
pub(crate) fn stale(checked: &Checked, recent: &[Recent]) -> Option<&'static str> {
    let subject = unarticled(&checked.subject);
    let same = |r: &Recent| {
        r.subject.as_deref().is_some_and(|s| fold(unarticled(s)) == fold(subject)) || has_phrase(&r.caption, subject, false)
    };
    if recent.iter().any(same) {
        return Some("that subject was on a cover in the last month, so choose another");
    }
    if GENERAL_KINDS.contains(&checked.kind.as_str())
        && recent.iter().take(GENERAL_GAP).any(|r| r.kind.as_deref() == Some(checked.kind.as_str()))
    {
        return Some("a cover of that kind was painted in the last few days, so choose another kind");
    }
    None
}

// ── The picture ──────────────────────────────────────────────────────────────

/// The model's image as the page stores it: a JPEG, its longest side at most
/// [`MAX_SIDE`]. CPU work; run it off the async threads.
pub(crate) fn to_jpeg(raw: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(raw)
        .map_err(|e| Error::ExternalApi(format!("the painted image could not be read: {e}")))?;
    let img = if img.width().max(img.height()) > MAX_SIDE {
        img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgb = img.to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|e| Error::Other(format!("could not encode the picture: {e}")))?;
    Ok(out)
}

/// The figure block a cover is set into the page as. Its style
/// ([`BAND_STYLE`]) is what tells the app to draw it as the band across the
/// head of the page.
fn figure_block(src: &str, caption: &str) -> String {
    crate::api::day_article::figure_block([("kind", "picture"), ("src", src), ("caption", caption), ("style", BAND_STYLE)])
}

/// The page with `block` as its cover: after the Abstract, the page's first
/// paragraph, and before the first section. `None` when the page holds a
/// cover already and `replace` is false; with `replace` the old cover gives
/// way to the new. A card from before covers were bands always gives way.
pub(crate) fn insert_cover(md: &str, block: &str, replace: bool) -> Option<String> {
    let mut lines: Vec<&str> = md.split('\n').collect();
    if let Some((start, end)) = cover_lines(&lines) {
        if !replace && is_band(&lines[start..end]) {
            return None;
        }
        // The old cover, and the blank line after it.
        let end = if lines.get(end).is_some_and(|l| l.trim().is_empty()) { end + 1 } else { end };
        lines.drain(start..end);
    }
    // The Abstract's last line, when the page opens on prose.
    let at = match lines.iter().position(|l| !l.trim().is_empty()) {
        Some(i) if !(lines[i].starts_with('#') || lines[i].trim().starts_with("```") || FOOTNOTE_DEF.is_match(lines[i].trim())) => {
            // The paragraph ends at a blank line, or where a heading, a
            // fence or the footnotes start straight under it.
            let mut k = i;
            while k < lines.len()
                && !lines[k].trim().is_empty()
                && !(k > i && (lines[k].starts_with('#') || lines[k].trim().starts_with("```") || FOOTNOTE_DEF.is_match(lines[k].trim())))
            {
                k += 1;
            }
            k
        }
        _ => 0,
    };
    let mut out: Vec<&str> = lines[..at].to_vec();
    if at > 0 {
        out.push("");
    }
    out.extend(block.lines());
    let tail = &lines[at..];
    match tail.first() {
        None => out.push(""),
        Some(next) if !next.trim().is_empty() => out.push(""),
        Some(_) => {}
    }
    out.extend_from_slice(tail);
    Some(out.join("\n"))
}

/// The page with `block` at the end of the section keyed `section` (after
/// its last line, before the blank lines and whatever follows), or `None`
/// when the page has no such section or the section already holds a picture.
/// Only a rewrite uses it, to keep an older page's picture in its section
/// ([`carry_pictures`]).
pub(crate) fn insert_picture(md: &str, section: &str, block: &str) -> Option<String> {
    let lines: Vec<&str> = md.split('\n').collect();
    let s = sections(&lines).into_iter().find(|s| s.key == section)?;
    if s.has_picture {
        return None;
    }
    let mut k = s.end;
    while k > s.start + 1 && lines[k - 1].trim().is_empty() {
        k -= 1;
    }
    let mut out: Vec<&str> = lines[..k].to_vec();
    out.push("");
    out.extend(block.lines());
    let tail = &lines[k..];
    match tail.first() {
        // The page ended on the section's last line.
        None => out.push(""),
        Some(next) if !next.trim().is_empty() => out.push(""),
        Some(_) => {}
    }
    out.extend_from_slice(tail);
    Some(out.join("\n"))
}

/// A picture figure as a page holds it.
struct PictureBlock {
    /// The fence and everything inside it, as the page wrote it.
    text: String,
    src: Option<String>,
    time: Option<NaiveTime>,
    /// Before the first section: the page's cover.
    cover: bool,
}

/// A clock time as a page writes it, "2:52 PM".
fn page_time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%I:%M %p").ok()
}

/// The page's picture figures, in page order.
fn picture_blocks(md: &str) -> Vec<PictureBlock> {
    let mut out = Vec::new();
    // While inside a fence: its lines, and whether it is a figure.
    let mut fence: Option<(Vec<&str>, bool)> = None;
    let mut in_section = false;
    for line in md.lines() {
        let t = line.trim();
        match fence.as_mut() {
            Some((lines, is_figure)) => {
                lines.push(line);
                if t != "```" {
                    continue;
                }
                let is_figure = *is_figure;
                let (lines, _) = fence.take().expect("inside a fence");
                if !is_figure {
                    continue;
                }
                let fields: HashMap<String, &str> = lines.iter().filter_map(|l| figure_field(l.trim())).collect();
                if fields.get("kind").is_some_and(|k| k.eq_ignore_ascii_case("picture")) {
                    out.push(PictureBlock {
                        text: lines.join("\n"),
                        src: fields.get("src").map(|s| s.to_string()),
                        time: fields.get("time").and_then(|t| page_time(t)),
                        cover: !in_section && !out.iter().any(|p: &PictureBlock| p.cover),
                    });
                }
            }
            None if t.starts_with("```") => {
                fence = Some((vec![line], t == crate::api::day_article::FIGURE_FENCE));
            }
            None if line.starts_with("## ") => in_section = true,
            None => {}
        }
    }
    out
}

/// When each section starts: its heading's `[^cx-N]` footnote, "2:52 PM" or
/// "9:15 AM–11:40 AM". `None` for a section the page gives no time.
fn section_starts(lines: &[&str], sections: &[Section]) -> Vec<Option<NaiveTime>> {
    let spans = cx_spans(lines);
    sections
        .iter()
        .map(|s| span_start(heading_span(lines[s.start], &spans)?))
        .collect()
}

/// `draft` with every picture figure `before` holds set in again, so a
/// rewrite never drops a painted picture. The cover goes back after the
/// draft's Abstract. A picture from inside a section (an older page's) goes
/// at the end of the draft's section whose time
/// holds the picture's: the last timed section starting at or before it,
/// else the first section; on a page with no timed sections, or for a
/// picture with no time, the last section. A section already holding a
/// picture is passed over, and a picture the draft already holds is not
/// set in twice.
pub(crate) fn carry_pictures(before: &str, draft: &str) -> String {
    let mut out = draft.to_string();
    for picture in picture_blocks(before) {
        let held = picture_blocks(&out).iter().any(|p| match (&p.src, &picture.src) {
            (Some(a), Some(b)) => a == b,
            _ => p.text == picture.text,
        });
        if held {
            continue;
        }
        if picture.cover {
            if let Some(next) = insert_cover(&out, &picture.text, false) {
                out = next;
            }
            continue;
        }
        let lines: Vec<&str> = out.split('\n').collect();
        let all = sections(&lines);
        let starts = section_starts(&lines, &all);
        let open: Vec<(&Section, Option<NaiveTime>)> =
            all.iter().zip(starts).filter(|(s, _)| !s.has_picture).collect();
        let timed = open.iter().any(|(_, start)| start.is_some());
        let target = match picture.time {
            Some(at) if timed => open
                .iter()
                .rev()
                .find(|(_, start)| start.is_some_and(|s| s <= at))
                .or(open.first()),
            _ => open.last(),
        };
        let Some((section, _)) = target else {
            continue;
        };
        if let Some(next) = insert_picture(&out, &section.key, &picture.text) {
            out = next;
        }
    }
    out
}

/// Whether the article's edition (`machine_text`) takes the picture too, so a
/// picture never makes a page look edited by its owner: when the page is the
/// edition, or when the page has no edition and nothing says the owner
/// touched it. On a page that holds blocks both texts come in as this server
/// compares them (`block_move::as_compared`).
pub(crate) fn edition_follows(live: &str, machine_text: Option<&str>, has_your_edits: bool) -> bool {
    match machine_text {
        Some(edition) => live == edition,
        None => !has_your_edits,
    }
}

// ── Painting a day ───────────────────────────────────────────────────────────

/// What [`paint_day`] did. Only `Painted` changed the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaintOutcome {
    /// The picture is on the page. `version` is the one it cut in History,
    /// `None` when cutting it failed.
    Painted { version: Option<i64> },
    /// Nothing was painted: no page, the day is not over, the page has its
    /// cover and was not asked to paint over it, the director chose nothing,
    /// or the check refused its pick.
    NothingToPaint,
    /// The subject you typed is one your server does not paint (a person).
    NotPaintable,
    /// Another writer holds the day.
    Busy,
    /// Billing refused a model call.
    Billing,
    Failed(String),
}

impl PaintOutcome {
    /// The code the page keys its copy on; `None` when it painted.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Painted { .. } => None,
            Self::NothingToPaint => Some("nothing_to_paint"),
            Self::NotPaintable => Some("not_paintable"),
            Self::Busy => Some("busy"),
            Self::Billing => Some("billing"),
            Self::Failed(_) => Some("failed"),
        }
    }
}

/// What a painting paints.
#[derive(Debug, Clone)]
pub enum Choice {
    /// The director chooses from the page.
    Director,
    /// One of the other subjects the card offered ([`other_subjects`]),
    /// checked again exactly as the director's pick is.
    Offered(Pick),
    /// A subject you typed, in your own words. The director writes its scene
    /// and label; your server still paints no person.
    Asked(String),
}

/// Paint one past day's cover, holding the day's lock so it never
/// runs beside a narration or a rewrite. Up to [`DIRECTOR_ATTEMPTS`] director
/// calls and, when a pick passes, one image call. With `replace`, a page that
/// has a cover is painted again and the new one takes its place.
pub async fn paint_day(
    pool: &PgPool,
    yjs: &YjsState,
    drive: &DriveConfig,
    date: NaiveDate,
    replace: bool,
    choice: Choice,
) -> PaintOutcome {
    let lock = match day_summary::try_lock_day(pool, date).await {
        Ok(Some(lock)) => lock,
        Ok(None) => return PaintOutcome::Busy,
        Err(e) => return PaintOutcome::Failed(e.to_string()),
    };
    let outcome = paint_locked(pool, yjs, drive, date, replace, choice).await;
    lock.release().await;
    let outcome = outcome.unwrap_or_else(|e| {
        if crate::virtues_api::client::is_payment_refusal(&e) {
            PaintOutcome::Billing
        } else {
            PaintOutcome::Failed(e.to_string())
        }
    });
    match &outcome {
        PaintOutcome::Painted { .. } => tracing::info!(date = %date, "day picture painted"),
        PaintOutcome::Failed(e) => tracing::warn!(date = %date, error = %e, "day picture failed"),
        other => tracing::info!(date = %date, outcome = ?other, "no day picture"),
    }
    outcome
}

async fn paint_locked(
    pool: &PgPool,
    yjs: &YjsState,
    drive: &DriveConfig,
    date: NaiveDate,
    replace: bool,
    choice: Choice,
) -> Result<PaintOutcome> {
    if !day_summary::day_is_over(pool, date).await? {
        return Ok(PaintOutcome::NothingToPaint);
    }
    let Some(page) = day_summary::day_page(pool, date).await? else {
        return Ok(PaintOutcome::NothingToPaint);
    };
    let text = yjs.read_text(&page.page_id).await.map_err(Error::Other)?;
    if !replace && holds_cover(&text) {
        return Ok(PaintOutcome::NothingToPaint);
    }
    let facts = PageFacts::read(&text, day_names(pool, date, &text).await?);
    let firsts: Vec<String> = crate::api::wiki::day_firsts(pool, date)
        .await?
        .places
        .into_iter()
        .filter_map(|p| p.name)
        .collect();
    let found = with_seen(&load_seen(pool, date).await?, &facts, candidates(&text, &facts, &firsts));
    let recent = recent_cards(pool, date).await?;
    let captions: Vec<String> = recent.iter().map(Recent::line).collect();
    let first = async {
        let weather = crate::api::day_article::day_facts(pool, date).await?;
        Ok::<_, Error>(director_prompt(
            date,
            weather.temperature_high_c,
            weather.temperature_low_c,
            &text,
            &found,
            &captions,
        ))
    };
    let ask = |prompt: String| async move {
        crate::virtues_api::completion::system_completion(
            pool,
            ModelSlot::Lite,
            "day_picture_director",
            DIRECTOR_PROMPT,
            &prompt,
            Thinking::Low,
            0.3,
        )
        .await
    };
    let checked = match choice {
        Choice::Director => match choose(date, &facts, &found, &recent, first, ask).await? {
            Some(checked) => checked,
            None => return Ok(PaintOutcome::NothingToPaint),
        },
        // You chose it, so a recent subject may come again.
        Choice::Offered(pick) => match check_pick(&pick, &found, &facts) {
            Ok(checked) => checked,
            Err(why) => {
                tracing::info!(date = %date, why, "the offered pick did not pass");
                return Ok(PaintOutcome::NothingToPaint);
            }
        },
        Choice::Asked(words) => {
            let subject = match asked_subject(&words, &facts) {
                Ok(subject) => subject,
                Err(why) => {
                    tracing::info!(date = %date, why, "the asked subject is not painted");
                    return Ok(PaintOutcome::NotPaintable);
                }
            };
            let prompt = format!("<page>\n{}\n</page>\n\n<asked>\n{subject}\n</asked>\n", director_page(&text));
            let raw = crate::virtues_api::completion::system_completion(
                pool,
                ModelSlot::Lite,
                "day_picture_director",
                ASKED_PROMPT,
                &prompt,
                Thinking::Low,
                0.3,
            )
            .await?;
            match parse_asked(&raw).map(|a| check_asked(&subject, &a, &facts)) {
                Some(Ok(checked)) => checked,
                Some(Err(why)) => {
                    tracing::info!(date = %date, why, "the asked subject's words did not pass");
                    return Ok(PaintOutcome::NothingToPaint);
                }
                None => {
                    tracing::warn!(date = %date, "the director's answer did not read - nothing to paint");
                    return Ok(PaintOutcome::NothingToPaint);
                }
            }
        }
    };

    let light = day_light(pool, date).await?;
    let image = crate::api::image_gen::generate_image_via_gateway(
        pool,
        &paint_prompt(&checked.subject, &checked.scene, light.as_deref()),
        crate::api::image_gen::ImageSize::Wide,
        IMAGE_FEATURE,
        Purpose::System,
    )
    .await?;
    let bytes = tokio::task::spawn_blocking(move || to_jpeg(&image))
        .await
        .map_err(|e| Error::Other(format!("the picture's encoder stopped: {e}")))??;
    let stored = crate::api::media::upload_media(
        pool,
        drive,
        "day-cover.jpg",
        Some("image/jpeg".to_string()),
        axum::body::Bytes::from(bytes),
    )
    .await?;
    let block = figure_block(&stored.url, &checked.caption);
    let outcome = set_into_page(pool, yjs, &page, &block, replace).await?;
    if matches!(outcome, PaintOutcome::Painted { .. }) {
        sqlx::query("UPDATE wiki_days SET picture = $1 WHERE date = $2")
            .bind(serde_json::json!({ "subject": checked.subject, "kind": checked.kind, "caption": checked.caption }))
            .bind(date)
            .execute(pool)
            .await?;
    }
    Ok(outcome)
}

/// The cards on the pages of the [`RECENT_DAYS`] before `date`, newest
/// first. A page whose cover was removed is no card, whatever the day kept.
async fn recent_cards(pool: &PgPool, date: NaiveDate) -> Result<Vec<Recent>> {
    let pages: Vec<(String, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT COALESCE(p.content, ''), d.picture FROM wiki_days d \
         JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = d.id \
         JOIN app_pages p ON p.id = a.page_id \
         WHERE d.date >= $1 AND d.date < $2 AND p.deleted_at IS NULL \
         ORDER BY d.date DESC",
    )
    .bind(date - Duration::days(RECENT_DAYS))
    .bind(date)
    .fetch_all(pool)
    .await?;
    Ok(pages
        .into_iter()
        .filter_map(|(md, kept)| {
            let caption = cover_caption(&md)?;
            // The day's kept card is this cover only while the captions agree:
            // a card you asked for by its subject is painted over it.
            let kept = kept.filter(|k| k.get("caption").and_then(|c| c.as_str()) == Some(caption.as_str()));
            let field = |key: &str| kept.as_ref().and_then(|k| k.get(key)).and_then(|v| v.as_str()).map(str::to_string);
            Some(Recent { subject: field("subject"), kind: field("kind"), caption })
        })
        .collect())
}

/// The director's checked choice among `candidates`, or `None`: nothing to
/// paint. `first` builds the director's prompt and `ask` is one director
/// call; with no candidates neither runs.
///
/// A pick that breaks a rule is asked for once more, told which rule: a Lite
/// call costs a fraction of a cent, and one slip (a name in the caption)
/// otherwise costs the day its picture. Code checks the second answer exactly
/// as it checked the first.
async fn choose<F, Fut>(
    date: NaiveDate,
    facts: &PageFacts,
    candidates: &[Candidate],
    recent: &[Recent],
    first: impl std::future::Future<Output = Result<String>>,
    mut ask: F,
) -> Result<Option<Checked>>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Result<String>>,
{
    let first = first.await?;
    let mut prompt = first.clone();
    for attempt in 0..DIRECTOR_ATTEMPTS {
        let raw = ask(prompt).await?;
        let pick = match parse_answer(&raw) {
            Some(Some(pick)) => pick,
            Some(None) => {
                tracing::info!(date = %date, "the director found nothing to paint");
                return Ok(None);
            }
            None => {
                tracing::warn!(date = %date, "the director's answer did not read - nothing to paint");
                return Ok(None);
            }
        };
        let why = match check_pick(&pick, candidates, facts) {
            Ok(checked) => match stale(&checked, recent) {
                None => return Ok(Some(checked)),
                Some(why) => why,
            },
            Err(why) => why,
        };
        tracing::info!(date = %date, why, attempt, "the director's pick did not pass");
        // The pick itself can hold names, so only at debug.
        let candidate = chosen(&pick, candidates);
        tracing::debug!(
            date = %date,
            candidate = pick.candidate,
            section = candidate.map_or("", |c| c.heading.as_str()),
            subject = candidate.map_or(pick.thing.as_str(), |c| c.subject.as_str()),
            scene = %pick.scene,
            caption = %pick.caption,
            "the refused pick"
        );
        prompt = format!(
            "{first}\n\nYour last answer was refused because {why}. Answer again with that fixed, or with {{\"pick\": null}}."
        );
    }
    Ok(None)
}

// ── Another subject ──────────────────────────────────────────────────────────

/// The most other subjects the card offers.
const MAX_OFFERS: usize = 3;
/// How many picks the director is asked for, so that [`MAX_OFFERS`] still
/// pass when some fail the check.
const ASKED_PICKS: usize = 5;
/// The most words a subject you type may have.
const ASKED_MAX_WORDS: usize = 8;

/// The director's rules, asked for other subjects than the card's.
static OFFERS_PROMPT: LazyLock<String> = LazyLock::new(|| {
    format!(
        "{DIRECTOR_PROMPT}\n\nThis time the page already has a cover, named in <current>, and the person wants to see what else it could be. Instead of choosing one, give {ASKED_PICKS} other picks when the page has that many, and at least three whenever it can: a page that names a dish, a game, a gift, an object, a place and a setting has six to choose from. Each is a different subject from the others and from the current one: the things the day turned on first, then the places, then the settings, of different kinds where the page allows. Every pick keeps the rules above, except that a subject in <recent> may be offered again: the person is choosing. Answer with JSON only: {{\"picks\": [{{\"candidate\": <number>, \"scene\": \"...\", \"caption\": \"...\"}}, {{\"thing\": \"<words from the page>\", \"scene\": \"...\", \"caption\": \"...\"}}]}}, or {{\"picks\": []}}."
    )
});

const ASKED_PROMPT: &str = r#"You write the cover of one day's page: a wide, calm painting of one subject where the day had it, across the head of the page, with a short label under it. The person whose day it is chose the subject themselves, in <asked>. A painter who knows nothing about this person paints it from your words alone.

The scene is the whole picture, written for the painter in at most 60 words. First the subject, named in the person's words, and how it looks as the page tells it, or plainly when the page does not say. Then where it is: as the page tells the day when the page says, and otherwise the plain setting such a thing belongs in. Keep it to one subject in one quiet setting, with little else in it. A thing at home is set in an ordinary corner anyone might have, never in a room described closely. The painter is given the day's weather, so leave the sky and the light to it. No people. Name no person.

The caption is the cover's label: two short lowercase lines joined by " / ". The first names the subject in two to four words; the second says when or how, in two to four words, from the page when it can. Name no person.

Answer with JSON only: {"scene": "<the scene>", "caption": "<the caption>"}"#;

/// One other subject the card offers: its label's first line, as the page
/// veils it, and the pick to send back to paint it.
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    pub label: String,
    pub pick: Pick,
}

#[derive(Deserialize)]
struct Offers {
    #[serde(default)]
    picks: Vec<serde_json::Value>,
}

/// The director's list of picks. A pick may come bare or wrapped as
/// `{"pick": {...}}`, as the single-pick answer is; one that does not read
/// is left out.
fn parse_offers(raw: &str) -> Vec<Pick> {
    let Some(json) = raw.find('{').zip(raw.rfind('}')).and_then(|(s, e)| raw.get(s..=e)) else {
        return Vec::new();
    };
    let Ok(offers) = serde_json::from_str::<Offers>(json) else {
        return Vec::new();
    };
    offers
        .picks
        .into_iter()
        .filter_map(|v| {
            let v = match v.get("pick") {
                Some(inner) => inner.clone(),
                None => v,
            };
            serde_json::from_value::<Pick>(v).ok()
        })
        .collect()
}

/// The scene and caption the director wrote for a subject you typed.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub(crate) struct AskedWords {
    #[serde(default)]
    pub scene: String,
    #[serde(default)]
    pub caption: String,
}

fn parse_asked(raw: &str) -> Option<AskedWords> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str(raw.get(s..=e)?).ok()
}

/// The checked offers in the director's order: each passes [`check_pick`],
/// none paints the card's current subject, and no two paint the same one.
pub(crate) fn checked_offers(picks: &[Pick], candidates: &[Candidate], facts: &PageFacts, current: Option<&str>) -> Vec<Offer> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for pick in picks {
        let checked = match check_pick(pick, candidates, facts) {
            Ok(checked) => checked,
            Err(why) => {
                tracing::info!(why, candidate = pick.candidate, has_thing = !pick.thing.is_empty(), of = candidates.len(), "an offered pick did not pass");
                continue;
            }
        };
        let key = fold(&checked.subject);
        let first = checked.caption.split(" / ").next().unwrap_or("").trim().to_string();
        let current_names = current.is_some_and(|c| has_phrase(c, unarticled(&checked.subject), false));
        if seen.contains(&key) || current_names || first.is_empty() {
            continue;
        }
        seen.push(key);
        out.push(Offer { label: first, pick: pick.clone() });
        if out.len() == MAX_OFFERS {
            break;
        }
    }
    out
}

/// Up to [`MAX_OFFERS`] other subjects for a day's card, from one director
/// call; none when the day has no page or is not over.
pub async fn other_subjects(pool: &PgPool, yjs: &YjsState, date: NaiveDate) -> Result<Vec<Offer>> {
    if !day_summary::day_is_over(pool, date).await? {
        return Ok(Vec::new());
    }
    let Some(page) = day_summary::day_page(pool, date).await? else {
        return Ok(Vec::new());
    };
    let text = yjs.read_text(&page.page_id).await.map_err(Error::Other)?;
    let facts = PageFacts::read(&text, day_names(pool, date, &text).await?);
    let firsts: Vec<String> = crate::api::wiki::day_firsts(pool, date)
        .await?
        .places
        .into_iter()
        .filter_map(|p| p.name)
        .collect();
    let found = with_seen(&load_seen(pool, date).await?, &facts, candidates(&text, &facts, &firsts));
    let current = cover_caption(&text);
    let weather = crate::api::day_article::day_facts(pool, date).await?;
    let mut prompt = director_prompt(date, weather.temperature_high_c, weather.temperature_low_c, &text, &found, &[]);
    if let Some(c) = &current {
        prompt.push_str(&format!("\n<current>\n{c}\n</current>\n"));
    }
    let raw = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Lite,
        "day_picture_director",
        &OFFERS_PROMPT,
        &prompt,
        Thinking::Low,
        0.5,
    )
    .await?;
    Ok(checked_offers(&parse_offers(&raw), &found, &facts, current.as_deref()))
}

/// A subject you typed, as the painter is told it: one line, one to
/// [`ASKED_MAX_WORDS`] words, naming no person from the day, since your
/// server paints no person and sends no one's name to the painter.
pub(crate) fn asked_subject(words: &str, facts: &PageFacts) -> std::result::Result<String, &'static str> {
    let subject = one_line(words).replace(['⟦', '⟧'], "");
    let subject = subject.trim().trim_end_matches('.').trim().to_string();
    if subject.is_empty() || word_count(&subject) > ASKED_MAX_WORDS || subject.chars().count() > SUBJECT_MAX_CHARS {
        return Err("the subject is not one to eight words");
    }
    if subject_names_person(&subject, &facts.names) {
        return Err("the subject names a person");
    }
    Ok(subject)
}

/// The director's words for a subject you typed, held to the same limits as
/// a pick's: a scene and a label of the right length that name no person,
/// with every phrase the page veils veiled in the label too.
pub(crate) fn check_asked(subject: &str, words: &AskedWords, facts: &PageFacts) -> std::result::Result<Checked, &'static str> {
    let scene = one_line(&words.scene).replace(['⟦', '⟧'], "");
    if scene.is_empty() || word_count(&scene) > SCENE_MAX_WORDS {
        return Err("the scene is empty or too long");
    }
    let caption = one_line(&words.caption).replace(['⟦', '⟧'], "");
    if caption.is_empty() || word_count(&caption) > CAPTION_MAX_WORDS {
        return Err("the caption is empty or too long");
    }
    for text in [&scene, &caption] {
        let unsainted = SAINT.replace_all(text, " ");
        if facts.names.iter().any(|n| has_phrase(&unsainted, n, true)) {
            return Err("the scene or caption names a person");
        }
    }
    let mut caption = caption;
    for phrase in &facts.veiled {
        if has_phrase(&caption, phrase, false) {
            if let Some(re) = phrase_regex(phrase) {
                caption = re.replace_all(&caption, "⟦$0⟧").into_owned();
            }
        }
    }
    Ok(Checked { subject: subject.to_string(), scene, caption, kind: "asked".to_string() })
}

/// Set a figure block into the page as its cover, through the editor's
/// document, as `day_summary::apply_day_rewrite` writes: the page's write
/// turn, the page read live, a restore point, the change (by line, or on a
/// block page the figure's one block), and a version credited to the server.
/// The edition follows only as [`edition_follows`] says, and is then what
/// the write left. A page that holds a cover by now is nothing to paint,
/// unless `replace` asks for the new one in its place.
pub(crate) async fn set_into_page(
    pool: &PgPool,
    yjs: &YjsState,
    page: &DayPage,
    block: &str,
    replace: bool,
) -> Result<PaintOutcome> {
    use crate::server::yjs::TextWriteError;

    let _turn = yjs.write_turn(&page.page_id).await;
    let current = yjs
        .text_and_state(&page.page_id)
        .await
        .map_err(|e| Error::Other(format!("could not read the page: {e}")))?;
    let live = current.text;
    let Some(next) = insert_cover(&live, block, replace) else {
        return Ok(PaintOutcome::NothingToPaint);
    };
    // Read after the page: building its document can move an article nobody
    // had opened to blocks, which rebases its edition.
    let machine_text: Option<String> =
        sqlx::query_scalar("SELECT machine_text FROM wiki_articles WHERE id = $1")
            .bind(&page.article_id)
            .fetch_one(pool)
            .await?;
    let Some(now) = day_summary::day_page(pool, page.date).await? else {
        return Ok(PaintOutcome::NothingToPaint);
    };
    let format = if current.tree.is_some() {
        crate::api::pages::PageFormat::Tree
    } else {
        crate::api::pages::PageFormat::Markdown
    };
    let follows = match machine_text {
        Some(edition) => {
            let both = crate::api::block_move::compared(format, true, vec![live.clone(), edition]).await;
            edition_follows(&both[0], Some(&both[1]), now.has_your_edits)
        }
        None => edition_follows(&live, None, now.has_your_edits),
    };

    crate::api::pages::cut_restore_point(pool, yjs, &page.page_id).await?;
    let (written, saved) = match yjs.replace_text(&page.page_id, &live, &next).await {
        Ok(written) => (written, true),
        Err(TextWriteError::Stale) => {
            return Ok(PaintOutcome::Failed(
                "the page changed while your server was setting the picture in".into(),
            ))
        }
        // On the page and queued to save, so it is recorded as made.
        Err(TextWriteError::NotSaved { written, error }) => {
            tracing::error!(date = %page.date, error = %error, "the picture is on the page but not saved yet");
            (written, false)
        }
        Err(e @ (TextWriteError::SuggestionKept | TextWriteError::Other(_))) => {
            return Ok(PaintOutcome::Failed(e.to_string()))
        }
    };

    // The page has changed: nothing below may say it did not.
    let version =
        crate::api::pages::cut_version(pool, &page.page_id, &written, "ai", Some(PICTURE_VERSION)).await;
    if follows {
        if let Err(e) = crate::api::wiki_maintainer::record_edition(pool, &page.article_id, &written.text).await {
            tracing::error!(date = %page.date, error = %e, "the picture is on the page, but the edition was not updated");
        }
    }
    if !saved {
        tracing::warn!(date = %page.date, "the picture's save is queued");
    }
    Ok(PaintOutcome::Painted { version })
}

// ── The tick ─────────────────────────────────────────────────────────────────

/// The finished days of the [`LOOKBACK_DAYS`] before `today` (the owner's own
/// date) whose page has no cover, newest first. A page whose upkeep the owner
/// turned off is left alone.
pub(crate) async fn uncovered(pool: &PgPool, today: NaiveDate) -> Result<Vec<(NaiveDate, String)>> {
    let pages: Vec<(NaiveDate, String)> = sqlx::query_as(
        "SELECT d.date, p.content FROM wiki_days d \
         JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = d.id \
         JOIN app_pages p ON p.id = a.page_id \
         WHERE d.date >= $1 AND d.date < $2 \
           AND a.maintenance <> 'never' AND p.deleted_at IS NULL \
           AND NULLIF(TRIM(p.content), '') IS NOT NULL \
         ORDER BY d.date DESC",
    )
    .bind(today - Duration::days(LOOKBACK_DAYS))
    .bind(today)
    .fetch_all(pool)
    .await?;
    Ok(pages.into_iter().filter(|(_, md)| !holds_cover(md)).collect())
}

/// What one tick did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TickOutcome {
    /// The owner turned pictures off.
    Off,
    Painted(Vec<NaiveDate>),
    /// No day it asked about was painted; `asked` is 0 when every recent page
    /// has its cover.
    NothingPainted { asked: usize },
    /// A day's painting failed or billing refused it; the tick stopped there.
    Stopped { date: NaiveDate, outcome: PaintOutcome },
}

/// How long the tick leaves a page the director found nothing in. The
/// director's answer on a short page varies from one call to the next, so one
/// "nothing" must not cost the day its cover for good; asking once a day keeps
/// it to a few Lite calls within [`LOOKBACK_DAYS`].
const DECLINE_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// The pages the director found nothing in, by day: the page's text then and
/// when. The tick does not ask about such a page again until its text changes
/// or [`DECLINE_FOR`] has passed. It lives in memory, so a restart asks once
/// more.
pub(crate) type Declined = HashMap<NaiveDate, (String, std::time::Instant)>;

/// The uncovered `days` to ask about at `now`: each one `declined` does not
/// hold as its page reads now, from less than [`DECLINE_FOR`] ago. A day no
/// longer uncovered, or declined longer ago than that, is forgotten.
fn undeclined(
    days: Vec<(NaiveDate, String)>,
    declined: &mut Declined,
    now: std::time::Instant,
) -> Vec<(NaiveDate, String)> {
    declined.retain(|date, (_, at)| {
        now.duration_since(*at) < DECLINE_FOR && days.iter().any(|(day, _)| day == date)
    });
    days.into_iter().filter(|(date, md)| declined.get(date).is_none_or(|(seen, _)| seen != md)).collect()
}

/// One tick: when pictures are on, paint the recent finished days whose page
/// has no cover, newest first, at most [`MAX_DAYS_ASKED`] of them, leaving out
/// a page `declined` holds as it reads now. A failure stops the tick. Image
/// calls already paid for in the last day count against [`MAX_DAYS_ASKED`],
/// whether or not their picture reached a page, so a fault after the paid
/// call (the upload, a page that moved) costs that many images a day at most,
/// however often the tick runs.
pub async fn tick(pool: &PgPool, yjs: &YjsState, drive: &DriveConfig, declined: &mut Declined) -> Result<TickOutcome> {
    if !pictures_on(pool).await? {
        return Ok(TickOutcome::Off);
    }
    let now = std::time::Instant::now();
    let days = undeclined(uncovered(pool, crate::timezone::home_today(pool).await).await?, declined, now);
    let paid: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM app_ai_calls WHERE feature = $1 AND created_at > now() - interval '1 day'",
    )
    .bind(IMAGE_FEATURE)
    .fetch_one(pool)
    .await?;
    let room = MAX_DAYS_ASKED.saturating_sub(paid as usize);
    let mut asked = 0;
    let mut painted = Vec::new();
    for (date, md) in days.into_iter().take(room) {
        asked += 1;
        match paint_day(pool, yjs, drive, date, false, Choice::Director).await {
            PaintOutcome::Painted { .. } => painted.push(date),
            PaintOutcome::NothingToPaint => {
                declined.insert(date, (md, now));
            }
            PaintOutcome::Busy => continue,
            outcome => return Ok(TickOutcome::Stopped { date, outcome }),
        }
    }
    Ok(if painted.is_empty() { TickOutcome::NothingPainted { asked } } else { TickOutcome::Painted(painted) })
}

/// The tick, every [`TICK_EVERY`]. Runs on a box (the installer writes
/// `ENVIRONMENT=production`) or with `VIRTUES_DAY_PICTURES=1`, and nowhere
/// else: each picture is a paid image call, and a dev checkout names its
/// environment several ways or not at all.
pub fn spawn(pool: PgPool, yjs: YjsState, drive: DriveConfig) {
    let production = std::env::var("ENVIRONMENT").is_ok_and(|e| e == "production");
    let forced = std::env::var("VIRTUES_DAY_PICTURES").is_ok_and(|v| v == "1");
    if !production && !forced {
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(if forced { 10 } else { 15 * 60 })).await;
        let mut every = tokio::time::interval(TICK_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut declined = Declined::new();
        loop {
            every.tick().await;
            match tick(&pool, &yjs, &drive, &mut declined).await {
                Ok(TickOutcome::Painted(days)) => tracing::info!(count = days.len(), "day covers: painted"),
                Ok(TickOutcome::Stopped { date, outcome }) => {
                    tracing::warn!(date = %date, ?outcome, "day covers: stopped")
                }
                Ok(other) => tracing::debug!(?other, "day covers: nothing to do"),
                Err(e) => tracing::warn!(error = %e, "day covers: the tick failed"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "You went to [⟦St. Oriel's Cathedral⟧](/place/place_1) with [⟦Nick⟧](/person/person_n), then lunch.[^ev-1]\n\n## Morning at the cathedral[^cx-1]\n\nYou sat near the back of ⟦St. Oriel's Cathedral⟧ while it rained.[^ev-2] Afterwards ⟦Nick⟧ talked about ⟦his lost wallet⟧.[^ev-3]\n\n```figure\nkind: quote\ntext: What a dome.\nwho: You\n```\n\n## The walk home[^cx-2]\n\nYou walked back along the river.[^ev-4]\n\n[^cx-1]: 10:00 AM–12:00 PM\n[^cx-2]: 12:30 PM–1:15 PM\n[^ev-1]: Recording · 10:02 AM\n[^ev-2]: Recording · 10:40 AM\n[^ev-3]: Recording · 11:50 AM\n[^ev-4]: Location · 12:40 PM\n";

    fn facts() -> PageFacts {
        PageFacts::read(PAGE, vec!["David Okafor".into(), "David".into(), "Oriel".into()])
    }

    /// A director's pick of `subject` under `heading`, as if code had found
    /// it there in a section starting at 10:40: the list it chose from, and
    /// its answer.
    struct Proposed {
        candidates: Vec<Candidate>,
        pick: Pick,
    }

    fn pick(heading: &str, subject: &str, scene: &str, caption: &str) -> Proposed {
        Proposed {
            candidates: vec![Candidate {
                section: heading_key(heading),
                heading: heading.into(),
                time: Some("10:40 AM–11:00 AM".into()),
                subject: subject.into(),
                sentence: String::new(),
                setting: generic_setting(subject).is_some(),
                first: false,
                seen: None,
            }],
            pick: Pick { thing: String::new(), candidate: 1, scene: scene.into(), caption: caption.into() },
        }
    }

    fn check(p: &Proposed, f: &PageFacts) -> std::result::Result<Checked, &'static str> {
        check_pick(&p.pick, &p.candidates, f)
    }

    const SCENE: &str = "The great domed front of St. Oriel's Cathedral on a rainy late morning in autumn, wet stone steps, grey light, a few small figures with umbrellas far off.";

    #[test]
    fn the_card_offers_other_subjects_that_pass_and_differ() {
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "st. oriel's cathedral / a wet morning");
        let again = Pick { caption: "st. oriel's cathedral / in the rain".into(), ..p.pick.clone() };
        let named = Pick { caption: "st. oriel's cathedral / with David".into(), ..p.pick.clone() };
        let offers = checked_offers(&[named, p.pick.clone(), again], &p.candidates, &facts(), None);
        assert_eq!(offers.len(), 1, "one that names a person is dropped, and the same subject is offered once");
        assert_eq!(offers[0].label, "⟦st. oriel's cathedral⟧", "the label's first line, veiled as the page veils it");
        assert_eq!(offers[0].pick, p.pick, "the pick goes back as it came");
        let current = Some("⟦st. oriel's cathedral⟧ / a first visit");
        assert!(checked_offers(&[p.pick.clone()], &p.candidates, &facts(), current).is_empty(), "the card's own subject is not offered");
    }

    #[test]
    fn the_picks_read_bare_or_wrapped() {
        let raw = r#"Here: {"picks": [{"candidate": 2, "scene": "s", "caption": "c"}, {"pick": {"thing": "a chess board", "scene": "s", "caption": "c"}}, "junk"]}"#;
        let picks = parse_offers(raw);
        assert_eq!(picks.len(), 2);
        assert_eq!(picks[0].candidate, 2);
        assert_eq!(picks[1].thing, "a chess board");
        assert!(parse_offers("no json").is_empty());
    }

    #[test]
    fn a_name_the_page_uses_as_a_person_is_a_person() {
        let page = "You and ⟦Mara⟧ walked to ⟦Ashgrove Museum⟧.\n\nLater ⟦Theo⟧'s bike broke, and ⟦Ivo⟧ said it was fine. You ate with ⟦Pell⟧ near ⟦Lindell Park⟧.";
        let f = PageFacts::read(page, Vec::new());
        for name in ["Mara", "Theo", "Ivo", "Pell"] {
            assert!(f.names.iter().any(|n| n == name), "{name} is a person");
        }
        assert!(!f.names.iter().any(|n| n == "Ashgrove Museum" || n == "Lindell Park"), "places stay places");
        let found = candidates(page, &f, &[]);
        assert!(!found.iter().any(|c| c.subject == "Mara"), "a person is never a place to paint");
        assert!(found.iter().any(|c| c.subject == "Ashgrove Museum"));
        assert!(asked_subject("Mara's scarf", &f).is_err(), "nor a subject you type");
    }

    #[test]
    fn a_subject_you_type_is_painted_unless_it_names_a_person() {
        assert_eq!(asked_subject("  a red kite. ", &facts()), Ok("a red kite".to_string()));
        assert!(asked_subject("David's old guitar", &facts()).is_err(), "your server paints no person");
        assert!(asked_subject("one two three four five six seven eight nine", &facts()).is_err());
        assert!(asked_subject("", &facts()).is_err());
    }

    #[test]
    fn the_words_for_a_typed_subject_name_no_person_and_veil_what_the_page_veils() {
        let ok = AskedWords { scene: "A red kite high in a pale sky, its tail loose.".into(), caption: "a red kite / after his lost wallet".into() };
        let c = check_asked("a red kite", &ok, &facts()).expect("passes");
        assert_eq!(c.caption, "a red kite / after ⟦his lost wallet⟧");
        assert_eq!(c.subject, "a red kite");
        let named = AskedWords { scene: "David's red kite in a pale sky.".into(), caption: "a red kite / a windy day".into() };
        assert!(check_asked("a red kite", &named, &facts()).is_err());
        let empty = AskedWords { scene: String::new(), caption: "a red kite / a windy day".into() };
        assert!(check_asked("a red kite", &empty, &facts()).is_err());
    }

    #[test]
    fn a_public_place_the_page_names_passes() {
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "A wet morning at St. Oriel's Cathedral.");
        let c = check(&p, &facts()).expect("passes");
        assert_eq!(c.caption, "A wet morning at ⟦St. Oriel's Cathedral⟧.", "the place is veiled as the page veils it");
        assert_eq!(c.subject, "St. Oriel's Cathedral");
        // A curly apostrophe is the same place.
        assert!(check(&pick("Morning at the cathedral", "St. Oriel’s Cathedral", SCENE, "A wet morning at St. Oriel’s Cathedral."), &facts()).is_ok());
    }

    /// A page that holds blocks is read as its export, which escapes what
    /// would read as markup (`⟦AT\&T Stadium⟧`). The place is offered, and
    /// passes, as the page says it: read as written, the subject carried
    /// the backslash, a caption naming the place plainly was refused, and
    /// one copying the backslash showed it under the picture.
    #[test]
    fn a_place_holding_an_escape_is_named_as_the_page_reads() {
        let written = "We went to the game.\n\n## At the game[^cx-1]\n\nYou watched the match at ⟦AT&T Stadium⟧ under the lights.[^ev-1]\n\n[^cx-1]: 7:00 PM–10:00 PM\n[^ev-1]: Location · 7:10 PM\n";
        let export = virtues_document::to_markdown(&virtues_document::parse_own_article_markdown(written).nodes);
        assert!(export.contains("⟦AT\\&T Stadium⟧"), "{export}");
        let facts = PageFacts::read(&export, Vec::new());
        let found = candidates(&export, &facts, &[]);
        let stadium = found.iter().find(|c| c.subject.contains("Stadium")).expect("the stadium is offered");
        assert_eq!(stadium.subject, "AT&T Stadium");
        assert_eq!(stadium.sentence, "You watched the match at AT&T Stadium under the lights.");
        assert!(!director_page(&export).contains('\\'), "{}", director_page(&export));
        let pick = Pick {
            thing: String::new(),
            candidate: found.iter().position(|c| c.subject == "AT&T Stadium").unwrap() + 1,
            scene: "AT&T Stadium at night under bright lights, a few small figures far off in the stands.".into(),
            caption: "A night game at AT&T Stadium.".into(),
        };
        let checked = check_pick(&pick, &found, &facts).expect("passes");
        assert_eq!(checked.caption, "A night game at ⟦AT&T Stadium⟧.");
    }

    #[test]
    fn a_first_name_inside_the_subject_is_a_person() {
        let names = vec!["Nick".to_string(), "Oriel".to_string()];
        assert!(subject_names_person("Lunch with Nick at Salt & the Sea", &names));
        assert!(subject_names_person("Nick's flat", &names));
        assert!(subject_names_person("nick", &names));
        assert!(!subject_names_person("St. Oriel's Cathedral", &names), "a saint is not a person");
        assert!(!subject_names_person("Saint Oriel Chapel", &names));
        assert!(!subject_names_person("Nickel Plate Depot", &names), "not inside a longer word");

        let mut f = facts();
        f.words.push_str(" lunch with nick at salt & the sea");
        let p = pick("The walk home", "Lunch with Nick at Salt & the Sea", "A busy dining room at noon.", "Lunch at Salt & the Sea.");
        assert_eq!(check(&p, &f), Err("the subject names a person"));
    }

    #[test]
    fn a_name_in_the_scene_is_refused() {
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", "Nick and a friend on the steps of St. Oriel's Cathedral in the rain.", "A wet morning.");
        assert_eq!(check(&p, &facts()), Err("the scene or caption names a person"));
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "David Okafor at the cathedral.");
        assert_eq!(check(&p, &facts()), Err("the scene or caption names a person"));
    }

    #[test]
    fn a_first_name_inside_the_place_is_not_a_person() {
        // Someone the owner knows is called Oriel; the cathedral is still a place.
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "Rain at St. Oriel's Cathedral.");
        assert!(check(&p, &facts()).is_ok());
        // Someone's own place is refused.
        let mut f = facts();
        f.words.push_str(" nick's flat");
        assert_eq!(check(&pick("The walk home", "Nick's flat", "A flat by a river at noon.", "Home."), &f), Err("the subject names a person"));
    }

    #[test]
    fn an_unknown_section_is_refused() {
        let p = pick("Dinner", "St. Oriel's Cathedral", SCENE, "A wet morning.");
        assert_eq!(check(&p, &facts()), Err("the section is not on the page"));
    }

    #[test]
    fn a_subject_neither_on_the_page_nor_generic_is_refused() {
        let p = pick("Morning at the cathedral", "Westminster Abbey", "A Gothic abbey in the rain.", "A wet morning.");
        assert_eq!(check(&p, &facts()), Err("the subject is not on the page"));
    }

    #[test]
    fn a_generic_setting_needs_its_section_to_have_been_there() {
        let rainy = pick("Morning at the cathedral", "a rainy street", "A rainy city street at noon, wet paving, grey light.", "A wet street by the cathedral.");
        let c = check(&rainy, &facts()).expect("the section says it rained");
        assert_eq!(c.subject, "a rainy street");
        let beach = pick("The walk home", "A beach", "A long beach at noon.", "A walk on the beach.");
        assert_eq!(check(&beach, &facts()), Err("the section does not say the day was in that setting"));
    }

    /// A day of travel: the boarding is in the morning, the lunch is not.
    const TRAVEL: &str = "A day of travel.[^ev-1]\n\n## Early start[^cx-1]\n\nYou were boarding by eight.[^ev-2]\n\n## Lunch talk[^cx-2]\n\nYou talked over lunch about the week.[^ev-3]\n\n[^cx-1]: 7:40 AM–8:10 AM\n[^cx-2]: 2:52 PM\n[^ev-1]: Location · 7:40 AM\n[^ev-2]: Recording · 7:55 AM\n[^ev-3]: Recording · 2:52 PM\n";

    #[test]
    fn a_settings_cue_in_another_section_does_not_count() {
        let f = PageFacts::read(TRAVEL, Vec::new());
        let gate = |section: &str| pick(section, "an airport gate", "An airport gate in thin morning light, rows of seats, a plane beyond the glass.", "Waiting at the airport gate.");
        assert_eq!(check(&gate("Lunch talk"), &f), Err("the section does not say the day was in that setting"));
        assert!(check(&gate("Early start"), &f).is_ok());
    }

    #[test]
    fn the_scene_names_the_subject_and_the_painter_hears_it_first() {
        let f = PageFacts::read(TRAVEL, Vec::new());
        let p = pick("Early start", "an airport gate", "A gate with tall windows in thin morning light.", "Waiting at the airport gate.");
        assert_eq!(check(&p, &f), Err("the scene does not name the subject"));
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", "A great dome on a rainy morning.", "Rain at St. Oriel's Cathedral.");
        assert_eq!(check(&p, &facts()), Err("the scene does not name the subject"));

        // The setting's key noun is enough, and the painter is told its name.
        let p = pick("Early start", "An airport gate.", "The airport at dawn, a gate with tall windows.", "Waiting at the airport.");
        let c = check(&p, &f).expect("passes");
        assert_eq!(c.subject, "an airport gate");
        let prompt = paint_prompt(&c.subject, &c.scene, None);
        let (scene_at, subject_at, mood_at) =
            (prompt.find(&c.scene).unwrap(), prompt.find("It is a picture of an airport gate.").unwrap(), prompt.find(MOOD).unwrap());
        assert!(scene_at < subject_at && subject_at < mood_at, "{prompt}");
    }

    #[test]
    fn the_caption_names_the_subject_and_is_not_the_heading() {
        let f = PageFacts::read(TRAVEL, Vec::new());
        let gate = |caption: &str| pick("Early start", "an airport gate", "An airport gate in thin morning light.", caption);
        assert_eq!(check(&gate("Early start."), &f), Err("the caption is only the section's heading"));
        assert_eq!(check(&gate("Up before eight."), &f), Err("the caption does not name the subject"));
        assert!(check(&gate("Boarding at the airport by eight."), &f).is_ok());

        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "Morning at the cathedral");
        assert_eq!(check(&p, &facts()), Err("the caption is only the section's heading"));
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "A wet morning.");
        assert_eq!(check(&p, &facts()), Err("the caption does not name the subject"));
    }

    #[test]
    fn a_long_caption_is_refused() {
        let long = "word ".repeat(CAPTION_MAX_WORDS + 1);
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, &long);
        assert_eq!(check(&p, &facts()), Err("the caption is empty or too long"));
    }

    #[test]
    fn a_veiled_phrase_other_than_the_subject_is_refused() {
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "A morning of talk about his lost wallet.");
        assert_eq!(check(&p, &facts()), Err("the scene or caption names something the page veils"));
    }

    #[test]
    fn a_home_or_a_medical_place_is_refused() {
        let mut f = facts();
        f.words.push_str(" the clinic");
        let p = pick("The walk home", "the clinic", "A brick clinic at noon.", "Noon.");
        assert_eq!(check(&p, &f), Err("the subject is a home or a medical place"));
    }

    /// A picture inside a section, as a page painted before covers holds it.
    fn section_picture(time: Option<&str>) -> String {
        let mut fields = vec![("kind", "picture"), ("src", "/api/drive/files/f_1/download"), ("caption", "Rain."), ("style", "oil")];
        if let Some(t) = time {
            fields.push(("time", t));
        }
        crate::api::day_article::figure_block(fields)
    }

    #[test]
    fn the_cover_sits_after_the_abstract() {
        let block = figure_block("/api/drive/files/f_1/download", "A wet morning at ⟦St. Oriel's Cathedral⟧.");
        assert_eq!(
            block,
            "```figure\nkind: picture\nsrc: /api/drive/files/f_1/download\ncaption: A wet morning at ⟦St. Oriel's Cathedral⟧.\nstyle: band:oil\n```"
        );

        let md = insert_cover(PAGE, &block, false).expect("inserted");
        assert!(md.contains(&format!("then lunch.[^ev-1]\n\n{block}\n\n## Morning at the cathedral[^cx-1]")), "{md}");
        assert!(holds_cover(&md) && !holds_cover(PAGE));
        assert_eq!(cover_caption(&md).as_deref(), Some("A wet morning at St. Oriel's Cathedral."));

        // Once is enough, unless the owner asked for another.
        assert_eq!(insert_cover(&md, &block, false), None);
        let again = figure_block("/api/drive/files/f_2/download", "Rain on the steps.");
        let replaced = insert_cover(&md, &again, true).expect("replaced");
        assert_eq!(replaced, md.replace(&block, &again), "the new cover takes the old one's place");

        // A short page: the Abstract, then its one paragraph.
        let short = "A quiet Sunday.\n\nYou set dinner for six thirty.[^ev-1]\n\n[^ev-1]: Message · 5:05 PM\n";
        assert_eq!(
            insert_cover(short, &block, false).unwrap(),
            format!("A quiet Sunday.\n\n{block}\n\nYou set dinner for six thirty.[^ev-1]\n\n[^ev-1]: Message · 5:05 PM\n")
        );
        // A page that is only its Abstract, with no newline.
        assert_eq!(insert_cover("A quiet Sunday.", &block, false).unwrap(), format!("A quiet Sunday.\n\n{block}\n"));

        // A page whose first section starts straight under the Abstract.
        assert_eq!(
            insert_cover("A day.\n## Out\nYou went out.", &block, false).unwrap(),
            format!("A day.\n\n{block}\n\n## Out\nYou went out.")
        );

        // A picture inside a section is an older page's, and no cover.
        let old = insert_picture(PAGE, "the walk home", &section_picture(None)).unwrap();
        assert!(!holds_cover(&old));
        assert!(insert_cover(&old, &block, false).unwrap().matches("kind: picture").count() == 2);
        assert_eq!(insert_picture(&old, "the walk home", &block), None, "a section takes one picture");
        assert_eq!(insert_picture(PAGE, "dinner", &block), None);
    }

    #[test]
    fn a_thing_is_named_in_the_pages_own_words() {
        let page = "A slow Sunday.[^ev-1]\n\n## Chess on the porch[^cx-1]\n\nYou and [⟦Nick⟧](/person/person_n) set up the chess board on the porch and played three games.[^ev-2] Afterwards you talked about ⟦his lost wallet⟧ over the teapot.[^ev-3]\n\n[^cx-1]: 2:00 PM–4:00 PM\n[^ev-1]: Recording · 2:00 PM\n[^ev-2]: Recording · 2:10 PM\n[^ev-3]: Recording · 3:40 PM\n";
        let f = PageFacts::read(page, vec!["Nick".into()]);
        let thing = |thing: &str, scene: &str, caption: &str| Pick { thing: thing.into(), candidate: 0, scene: scene.into(), caption: caption.into() };
        let scene = "A chess board mid-game on a wooden porch table in soft afternoon light, pieces casting long shadows.";

        let c = check_pick(&thing("the chess board", scene, "Three games on the chess board."), &[], &f).expect("passes");
        assert_eq!((c.subject.as_str(), c.caption.as_str()), ("the chess board", "Three games on the chess board."), "a thing is not veiled");

        let refused = |t: &str| check_pick(&thing(t, &format!("A still life of {t}."), &format!("An afternoon with {t}.")), &[], &f);
        assert_eq!(refused("a backgammon set"), Err("the thing is not on the page in those words"));
        assert_eq!(refused("Nick"), Err("the subject names a person"));
        assert_eq!(refused("his lost wallet"), Err("the thing is something the page veils"));
        assert_eq!(refused("the teapot"), Err("the thing comes from a sentence about something the page veils"));

        // The opening sums up the day, so a thing it names beside a hard
        // matter is still light when its own section is.
        let summed = "Chess, then a hard talk about ⟦his lost wallet⟧ and the chess board.[^ev-1]\n\n## Chess on the porch[^cx-1]\n\nYou and Nick played three games on the chess board.[^ev-2]\n\n[^cx-1]: 2:00 PM\n[^ev-1]: Recording · 2:00 PM\n[^ev-2]: Recording · 2:10 PM\n";
        let g = PageFacts::read(summed, vec!["Nick".into()]);
        assert!(check_pick(&thing("the chess board", scene, "Three games on the chess board."), &[], &g).is_ok());
        // A thing only the opening names in those words is judged by the
        // opening's sentences, on a page with sections too.
        let opened = "You cooked a slow-roasted ham and talked about ⟦his lost wallet⟧ later.[^ev-1] Then a walk.\n\n## The ham[^cx-1]\n\nYou read the ham instructions out loud.[^ev-2]\n\n[^cx-1]: 2:00 PM\n[^ev-1]: Recording · 2:00 PM\n[^ev-2]: Recording · 2:10 PM\n";
        let o = PageFacts::read(opened, Vec::new());
        let ham = thing("slow-roasted ham", "A slow-roasted ham on a platter.", "slow-roasted ham / a first try");
        assert_eq!(check_pick(&ham, &[], &o), Err("the thing comes from a sentence about something the page veils"), "its sentence holds a hard matter");
        let calm = opened.replace(" and talked about ⟦his lost wallet⟧ later", "");
        let o = PageFacts::read(&calm, Vec::new());
        assert!(check_pick(&ham, &[], &o).is_ok(), "named only in a light opening sentence");

        // Never a screen, medicine, drink or a weapon, though the page names it.
        let dinner = "A late dinner.[^ev-1]\n\n## Dinner on the porch[^cx-1]\n\nYou opened a bottle of wine and took your pills.[^ev-2]\n\n[^cx-1]: 7:00 PM\n[^ev-1]: Recording · 7:00 PM\n[^ev-2]: Recording · 7:10 PM\n";
        let d = PageFacts::read(dinner, Vec::new());
        for t in ["a bottle of wine", "your pills"] {
            let p = thing(t, &format!("A still life of {t}."), &format!("An evening with {t}."));
            assert_eq!(check_pick(&p, &[], &d), Err("the thing is one no cover shows"), "{t}");
        }

        // A title the page veils as a name is still a thing, and the caption
        // veils it in turn so "Hide names" blurs the card.
        let game = "A late night.[^ev-1]\n\n## Playing after dinner[^cx-1]\n\nYou played ⟦Moonfall Saga⟧ until midnight.[^ev-2]\n\n[^cx-1]: 9:00 PM\n[^ev-1]: Recording · 9:00 PM\n[^ev-2]: Recording · 9:10 PM\n";
        let m = PageFacts::read(game, Vec::new());
        let c = check_pick(&thing("Moonfall Saga", "A game controller beside a Moonfall Saga cartridge.", "moonfall saga / a late night"), &[], &m)
            .expect("a veiled title passes");
        assert_eq!(c.caption, "⟦moonfall saga⟧ / a late night");

        // The caption carries no veiled phrase but its subject, a name included.
        let named = thing("the chess board", scene, "The chess board, after Nick left.");
        assert_eq!(check_pick(&named, &[], &f), Err("the scene or caption names a person"));

        let other = thing("the chess board", "A wooden porch table in soft afternoon light.", "Three games on the porch.");
        assert_eq!(check_pick(&other, &[], &f), Err("the scene does not name the subject"));
        assert_eq!(refused("the chess board on the porch and played"), Err("the thing is not one to five words"));
    }

    #[test]
    fn a_recent_cards_subject_is_not_painted_again() {
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", SCENE, "Rain at St. Oriel's Cathedral.");
        let c = check_pick(&p.pick, &p.candidates, &facts()).expect("passes");
        assert_eq!(c.kind, "place");
        let card = |caption: &str, subject: Option<&str>, kind: Option<&str>| Recent {
            caption: caption.into(),
            subject: subject.map(str::to_string),
            kind: kind.map(str::to_string),
        };
        // By its caption, for a card painted before the day kept its subject,
        // and by its subject whatever the caption calls it.
        let again = Some("that subject was on a cover in the last month, so choose another");
        assert_eq!(stale(&c, &[card("the park / a walk", None, None), card("The dome of St. Oriel's Cathedral.", None, None)]), again);
        assert_eq!(stale(&c, &[card("the dome / a wet morning", Some("St. Oriel's Cathedral"), Some("place"))]), again);
        // Another place the day before is no repeat: a place is its own subject.
        assert_eq!(stale(&c, &[card("ashgrove museum / a first visit", Some("the Ashgrove Museum"), Some("place"))]), None);
    }

    #[test]
    fn a_general_kind_waits_until_the_last_few_cards_show_another() {
        let desk = Seen { subject: "a laptop and a mug".into(), kind: "work".into(), look: "a closed grey laptop beside a white mug".into(), place: "on a desk by a window, mid-morning".into() };
        let f = facts();
        let found = with_seen(&[desk.clone()], &f, Vec::new());
        let p = Pick { thing: String::new(), candidate: 1, scene: "A closed grey laptop beside a white mug, morning light.".into(), caption: "the desk / a long monday".into() };
        let c = check_pick(&p, &found, &f).expect("a scout's subject need not be on the page or in its label");
        assert_eq!((c.subject.as_str(), c.kind.as_str()), ("a laptop and a mug", "work"));

        let card = |subject: &str, kind: &str| Recent { caption: format!("{subject} / a day"), subject: Some(subject.into()), kind: Some(kind.into()) };
        assert_eq!(stale(&c, &[]), None, "a desk is a fine card once");
        let lately = vec![card("plum cake", "dish"), card("a notebook", "work")];
        assert_eq!(stale(&c, &lately), Some("a cover of that kind was painted in the last few days, so choose another kind"));
        let mut long_ago: Vec<Recent> = (0..GENERAL_GAP).map(|n| card(&format!("dish {n}"), "dish")).collect();
        long_ago.push(card("a notebook", "work"));
        assert_eq!(stale(&c, &long_ago), None);
        // A dish two days running is two different dishes.
        let cake = Checked { subject: "an apple tart".into(), scene: String::new(), caption: "apple tart / a bake".into(), kind: "dish".into() };
        assert_eq!(stale(&cake, &lately), None);
    }

    #[test]
    fn a_scouts_subject_keeps_the_rules_about_what_no_card_shows() {
        let seen = |subject: &str, kind: &str| Seen { subject: subject.into(), kind: kind.into(), look: "as it is".into(), place: String::new() };
        let kept = clean_seen(&[
            seen("the chess set.", "object"),
            seen("The Chess Set", "object"),
            seen("a bottle of wine", "dish"),
            seen("the living room", "place"),
            seen("a red kite", "toy"),
            seen("", "dish"),
            seen("the dog", "pet"),
        ]);
        let subjects: Vec<&str> = kept.iter().map(|s| s.subject.as_str()).collect();
        assert_eq!(subjects, vec!["the chess set", "the dog"], "one of each, a known kind, no drink and no home");

        // A subject that is one of the day's people, or a hard matter the
        // page veils, is not offered or not painted.
        let f = facts();
        let found = with_seen(&[seen("Nick", "pet"), seen("his lost wallet", "object"), seen("the dog", "pet")], &f, candidates(PAGE, &f, &[]));
        assert_eq!(found[0].subject, "his lost wallet", "a person's name is left out");
        let p = |n: usize| Pick { thing: String::new(), candidate: n, scene: "A small brown dog, sitting.".into(), caption: "the dog / a morning walk".into() };
        assert_eq!(check_pick(&p(1), &found, &f), Err("the thing is something the page veils"));
        assert_eq!(check_pick(&p(2), &found, &f).expect("passes").kind, "pet");
        let named = Pick { caption: "the dog / a walk with Nick".into(), ..p(2) };
        assert_eq!(check_pick(&named, &found, &f), Err("the scene or caption names a person"));

        let prompt = director_prompt(saturday_date(), None, None, PAGE, &found, &[]);
        assert!(prompt.contains("2. the dog (from the day: pet)\n   Looks: as it is\n"), "{prompt}");
    }

    #[test]
    fn the_edition_takes_the_picture_only_when_the_page_is_the_servers() {
        assert!(edition_follows("page", Some("page"), false));
        assert!(!edition_follows("page, edited", Some("page"), true));
        assert!(!edition_follows("page, edited", Some("page"), false), "the text decides, not the flag");
        assert!(edition_follows("page", None, false), "no edition, nobody's edits");
        assert!(!edition_follows("page", None, true));
    }

    #[test]
    fn the_director_reads_words_and_section_times() {
        let p = director_page(PAGE);
        assert!(p.starts_with("You went to St. Oriel's Cathedral with Nick, then lunch."), "{p}");
        assert!(p.contains("## Morning at the cathedral\n(10:00 AM–12:00 PM)\n"), "{p}");
        assert!(!p.contains("[^") && !p.contains("figure") && !p.contains("What a dome") && !p.contains('⟦') && !p.contains("/person/"), "{p}");
        assert!(p.ends_with("You walked back along the river."), "{p}");
    }

    #[test]
    fn the_directors_answer_reads_through_fences() {
        let raw = "```json\n{\"pick\": {\"candidate\": 2, \"scene\": \"x\", \"caption\": \"y\"}}\n```";
        assert_eq!(parse_answer(raw).unwrap().unwrap().candidate, 2);
        assert_eq!(parse_answer("{\"pick\": null}"), Some(None));
        assert_eq!(parse_answer("no"), None);
    }

    #[test]
    fn only_off_turns_covers_off() {
        assert!(pictures_on_from(None), "unset is on");
        assert!(!pictures_on_from(Some("off")) && !pictures_on_from(Some(" Off ")));
        // The name of a style an earlier release offered leaves covers on.
        assert!(pictures_on_from(Some("watercolor")) && pictures_on_from(Some("oil")));
    }

    #[test]
    fn the_painter_is_told_the_days_light() {
        assert_eq!(light_from(0, Some(18.0)).as_deref(), Some("a clear day, bright clean sunlight, a pale blue sky"));
        assert!(light_from(3, Some(-2.0)).unwrap().ends_with("cold clear air, cool tones"));
        assert!(light_from(2, Some(31.0)).unwrap().ends_with("warm air, warm tones"));
        // A thunderstorm is painted as a rainy day's soft light.
        assert_eq!(light_from(95, None), light_from(61, None));
        assert!(light_from(73, None).unwrap().starts_with("a snowy day"));
        assert_eq!(light_from(4, None), None, "a code the weather source does not use");

        let lit = paint_prompt("a plum cake", "A round plum cake on a white plate.", light_from(3, None).as_deref());
        assert!(lit.contains("It is a picture of a plum cake. The light: an overcast day, soft even light, a pale grey sky. It should feel"), "{lit}");
        let unlit = paint_prompt("a plum cake", "A round plum cake on a white plate.", None);
        assert!(!unlit.contains("The light:") && unlit.contains("a plum cake. It should feel"), "{unlit}");
    }

    #[test]
    fn a_card_from_before_bands_is_no_cover() {
        let card = crate::api::day_article::figure_block([
            ("kind", "picture"),
            ("src", "/api/drive/files/f_1/download"),
            ("caption", "plum cake / a sunday bake"),
            ("style", "watercolor"),
            ("ground", "clear"),
        ]);
        let old = insert_cover(PAGE, &card, false).expect("inserted");
        assert!(!holds_cover(&old), "the tick paints over a card");
        // The new cover takes the card's place without being asked to replace.
        let band = figure_block("/api/drive/files/f_2/download", "plum cake / a sunday bake");
        let now = insert_cover(&old, &band, false).expect("the card gives way");
        assert_eq!(now, old.replace(&card, &band));
        assert!(holds_cover(&now));
        assert_eq!(insert_cover(&now, &band, false), None, "a band stays until a new one is asked for");
    }

    #[test]
    fn the_stored_picture_is_a_bounded_jpeg() {
        let img = image::RgbImage::from_pixel(2100, 1400, image::Rgb([200, 120, 40]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let jpeg = to_jpeg(&png).unwrap();
        assert_eq!(image::guess_format(&jpeg).unwrap(), image::ImageFormat::Jpeg);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (1792, 1195));
    }

    // ── against the database ──

    async fn day_with_page(pool: &PgPool, date: NaiveDate, content: &str) -> DayPage {
        let day = crate::api::wiki_days::get_or_create_day(pool, date).await.unwrap();
        let article = crate::api::wiki_articles::create_article(pool, "day", &day.id, "A day", content)
            .await
            .unwrap();
        crate::api::wiki_maintainer::record_edition(pool, &article.id, content).await.unwrap();
        day_summary::day_page(pool, date).await.unwrap().expect("the day has its page")
    }

    async fn content(pool: &PgPool, page_id: &str) -> String {
        sqlx::query_scalar("SELECT content FROM app_pages WHERE id = $1")
            .bind(page_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn machine_text(pool: &PgPool, page: &DayPage) -> Option<String> {
        sqlx::query_scalar("SELECT machine_text FROM wiki_articles WHERE id = $1")
            .bind(&page.article_id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[sqlx::test]
    async fn a_picture_on_the_servers_page_moves_its_edition(pool: PgPool) {
        let page = day_with_page(&pool, NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(), PAGE).await;
        let yjs = YjsState::new(pool.clone());
        let block = figure_block("/api/drive/files/f_1/download", "Rain.");

        let out = set_into_page(&pool, &yjs, &page, &block, false).await.unwrap();
        assert!(matches!(out, PaintOutcome::Painted { version: Some(_) }), "{out:?}");
        let now = content(&pool, &page.page_id).await;
        assert!(holds_cover(&now) && now.contains("then lunch.[^ev-1]\n\n```figure"), "{now}");
        assert_eq!(machine_text(&pool, &page).await.as_deref(), Some(now.as_str()), "the edition takes the picture");
        let again = day_summary::day_page(&pool, page.date).await.unwrap().unwrap();
        assert!(!again.has_your_edits, "a picture does not read as the owner's edit");
        let described: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM app_page_versions WHERE page_id = $1 AND created_by = 'ai' AND description = $2",
        )
        .bind(&page.page_id)
        .bind(PICTURE_VERSION)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(described, 1);

        // The page has its cover now.
        let out = set_into_page(&pool, &yjs, &page, &block, false).await.unwrap();
        assert_eq!(out, PaintOutcome::NothingToPaint);
        assert_eq!(content(&pool, &page.page_id).await, now, "and the page is as it was");

        // Asked to paint again, the new cover takes its place.
        let again = figure_block("/api/drive/files/f_2/download", "Sun.");
        let out = set_into_page(&pool, &yjs, &page, &again, true).await.unwrap();
        assert!(matches!(out, PaintOutcome::Painted { .. }), "{out:?}");
        let now = content(&pool, &page.page_id).await;
        assert!(now.contains("f_2/download") && !now.contains("f_1/download"), "{now}");
    }

    #[sqlx::test]
    async fn a_picture_on_an_edited_page_leaves_the_edition(pool: PgPool) {
        let page = day_with_page(&pool, NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(), PAGE).await;
        let edited = PAGE.replace("then lunch.", "then a long lunch.");
        sqlx::query("UPDATE app_pages SET content = $2 WHERE id = $1")
            .bind(&page.page_id)
            .bind(&edited)
            .execute(&pool)
            .await
            .unwrap();
        let yjs = YjsState::new(pool.clone());
        let block = figure_block("/api/drive/files/f_1/download", "Rain.");

        let out = set_into_page(&pool, &yjs, &page, &block, false).await.unwrap();
        assert!(matches!(out, PaintOutcome::Painted { .. }), "{out:?}");
        assert!(content(&pool, &page.page_id).await.contains("a long lunch"), "the owner's words stay");
        assert_eq!(machine_text(&pool, &page).await.as_deref(), Some(PAGE), "the edition stays the server's");
    }

    #[test]
    fn a_declined_page_is_asked_about_again_when_its_text_changes_or_a_day_passes() {
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 9, d).unwrap();
        let start = std::time::Instant::now();
        let short = || (day(18), "a short page".to_string());
        let mut declined =
            Declined::from([(day(18), ("a short page".to_string(), start)), (day(17), ("old".to_string(), start))]);
        let days = vec![(day(19), "new page".to_string()), short()];
        let asked: Vec<_> = undeclined(days, &mut declined, start).into_iter().map(|(d, _)| d).collect();
        assert_eq!(asked, vec![day(19)], "the declined page as it reads now is left out");
        assert!(!declined.contains_key(&day(17)), "a day no longer uncovered is forgotten");

        let rewritten = vec![(day(18), "a longer page after a rewrite".to_string())];
        assert_eq!(undeclined(rewritten, &mut declined, start).len(), 1, "a rewritten page is asked about again");

        let hour = std::time::Duration::from_secs(3600);
        assert!(undeclined(vec![short()], &mut declined, start + 23 * hour).is_empty(), "within a day it is left out");
        assert_eq!(undeclined(vec![short()], &mut declined, start + 24 * hour).len(), 1, "after a day it is asked again");
        assert!(declined.is_empty(), "the old decline is forgotten");
    }

    #[sqlx::test]
    async fn the_recent_days_without_a_cover_are_painted_newest_first(pool: PgPool) {
        let today = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
        let yesterday = day_with_page(&pool, today - Duration::days(1), PAGE).await;
        let before = day_with_page(&pool, today - Duration::days(2), PAGE).await;
        let covered = day_with_page(&pool, today - Duration::days(3), PAGE).await;
        day_with_page(&pool, today - Duration::days(LOOKBACK_DAYS + 1), PAGE).await; // too far back
        day_with_page(&pool, today, PAGE).await; // not over

        let yjs = YjsState::new(pool.clone());
        let block = figure_block("/api/drive/files/f_1/download", "A grey sky over a quiet day.");
        set_into_page(&pool, &yjs, &covered, &block, false).await.unwrap();
        let dates = |days: Vec<(NaiveDate, String)>| days.into_iter().map(|(d, _)| d).collect::<Vec<_>>();
        assert_eq!(dates(uncovered(&pool, today).await.unwrap()), vec![yesterday.date, before.date]);

        // A page whose upkeep the owner turned off is left alone.
        sqlx::query("UPDATE wiki_articles SET maintenance = 'never' WHERE id = $1")
            .bind(&before.article_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(dates(uncovered(&pool, today).await.unwrap()), vec![yesterday.date]);

        // The cards of the days before, newest first, for the director. A
        // card painted before the day kept its subject has only its caption.
        let card = |subject: Option<&str>| Recent { caption: "A grey sky over a quiet day.".into(), subject: subject.map(str::to_string), kind: subject.map(|_| "setting".to_string()) };
        assert_eq!(recent_cards(&pool, today).await.unwrap(), vec![card(None)]);
        // What the day kept counts only while it is the cover on the page.
        let keep = |caption: &'static str| {
            sqlx::query("UPDATE wiki_days SET picture = $1 WHERE date = $2")
                .bind(serde_json::json!({"subject": "a park", "kind": "setting", "caption": caption}))
                .bind(covered.date)
                .execute(&pool)
        };
        keep("A grey sky over a quiet day.").await.unwrap();
        assert_eq!(recent_cards(&pool, today).await.unwrap(), vec![card(Some("a park"))]);
        keep("An older card.").await.unwrap();
        assert_eq!(recent_cards(&pool, today).await.unwrap(), vec![card(None)]);
    }

    /// A rewrite's draft of [`PAGE`]: new words, new sections, its own times.
    const DRAFT: &str = "A slower day than it looked.[^ev-1]\n\n## The cathedral[^cx-1]\n\nYou sat at the back while it rained.[^ev-2]\n\n## Lunch by the river[^cx-2]\n\nYou ate outside.[^ev-3]\n\n## Evening[^cx-3]\n\nYou read.[^ev-4]\n\n[^cx-1]: 10:00 AM–12:00 PM\n[^cx-2]: 12:35 PM\n[^cx-3]: 6:00 PM–9:00 PM\n[^ev-1]: Recording · 10:02 AM\n[^ev-2]: Recording · 10:40 AM\n[^ev-3]: Location · 12:40 PM\n[^ev-4]: Location · 7:00 PM\n";

    /// [`PAGE`] with a picture painted at `time`, and the picture's block.
    fn painted(time: &str) -> (String, String) {
        let block = section_picture(Some(time));
        (insert_picture(PAGE, "the walk home", &block).unwrap(), block)
    }

    #[test]
    fn a_rewrite_keeps_the_cover_after_the_new_abstract() {
        let block = figure_block("/api/drive/files/f_9/download", "A wet morning at ⟦St. Oriel's Cathedral⟧.");
        let before = insert_cover(PAGE, &block, false).unwrap();
        let out = carry_pictures(&before, DRAFT);
        assert!(out.contains(&format!("A slower day than it looked.[^ev-1]\n\n{block}\n\n## The cathedral[^cx-1]")), "{out}");
        assert_eq!(carry_pictures(&before, &out), out, "and is not set twice");
    }

    #[test]
    fn a_rewrite_keeps_the_picture_in_the_section_of_its_time() {
        let (before, block) = painted("12:40 PM");
        let out = carry_pictures(&before, DRAFT);
        assert!(out.contains(&format!("You ate outside.[^ev-3]\n\n{block}\n\n## Evening[^cx-3]")), "{out}");
        assert_eq!(out.matches("kind: picture").count(), 1, "{out}");

        // Earlier than every section: the first.
        let (before, block) = painted("9:05 AM");
        let out = carry_pictures(&before, DRAFT);
        assert!(out.contains(&format!("while it rained.[^ev-2]\n\n{block}\n\n## Lunch by the river")), "{out}");

        // At the last section's start: that section, before the footnotes.
        let (before, block) = painted("6:00 PM");
        let out = carry_pictures(&before, DRAFT);
        assert!(out.contains(&format!("You read.[^ev-4]\n\n{block}\n\n[^cx-1]:")), "{out}");
    }

    #[test]
    fn a_page_with_no_times_takes_the_picture_last() {
        let (before, block) = painted("10:40 AM");
        let draft = "A day.\n\n## Out\n\nYou went out.\n\n## Back\n\nYou came back.\n";
        assert_eq!(
            carry_pictures(&before, draft),
            format!("A day.\n\n## Out\n\nYou went out.\n\n## Back\n\nYou came back.\n\n{block}\n")
        );
    }

    #[test]
    fn a_picture_the_draft_holds_is_not_set_twice() {
        let (before, block) = painted("12:40 PM");
        let once = carry_pictures(&before, DRAFT);
        assert_eq!(carry_pictures(&before, &once), once);
        // The draft kept it, in another section: still once.
        let kept = insert_picture(DRAFT, "evening", &block).unwrap();
        assert_eq!(carry_pictures(&before, &kept), kept);
    }

    #[test]
    fn a_page_without_a_picture_leaves_the_draft_alone() {
        assert_eq!(carry_pictures(PAGE, DRAFT), DRAFT);
    }

    /// A museum, then lunch. The lunch section veils a restaurant someone only
    /// suggested; code cannot tell it from a place the owner was, and the
    /// director is told to.
    const SATURDAY: &str = "A museum, then a long lunch.[^ev-1]\n\n## Leaving the museum[^cx-1]\n\nYou walked out of ⟦the Ashgrove Museum⟧ into the rain with [⟦Nick⟧](/person/person_n).[^ev-2] He was on his way to ⟦Elmstead Pharmacy⟧ about ⟦his lost wallet⟧.[^ev-3]\n\n## Lunch at ⟦the Blue Heron⟧[^cx-2]\n\n⟦David⟧ suggested ⟦Osteria Nova⟧ for Friday in the group chat.[^ev-4] You ate at ⟦the Blue Heron⟧ by the window.[^ev-5]\n\n```figure\nkind: quote\ntext: Best eggs in ⟦Tallinn⟧.\nwho: You\n```\n\n[^cx-1]: 11:05 AM–11:40 AM\n[^cx-2]: 12:10 PM\n[^ev-1]: Recording · 11:05 AM\n[^ev-2]: Recording · 11:10 AM\n[^ev-3]: Recording · 11:20 AM\n[^ev-4]: Message · 12:15 PM\n[^ev-5]: Recording · 12:30 PM\n";

    /// Nothing to paint: a person, and a hard matter.
    const QUIET: &str = "A quiet day.[^ev-1]\n\n## Reading[^cx-1]\n\nYou read with [⟦Nick⟧](/person/person_n) and talked about ⟦her new job⟧.[^ev-2]\n\n[^cx-1]: 2:00 PM\n[^ev-1]: Recording · 2:00 PM\n[^ev-2]: Recording · 2:10 PM\n";

    fn saturday() -> PageFacts {
        PageFacts::read(SATURDAY, vec!["David Okafor".into(), "David".into()])
    }

    fn saturday_date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 11, 8).unwrap()
    }

    const MUSEUM_SCENE: &str = "The stone front of the Ashgrove Museum on a cold rainy late morning in autumn, wet steps, grey light, a few small figures with umbrellas far off.";

    #[test]
    fn the_candidates_are_each_sections_places_then_its_settings() {
        let f = saturday();
        let found = candidates(SATURDAY, &f, &["The Ashgrove Museum".to_string()]);
        let listed: Vec<(&str, &str, bool)> =
            found.iter().map(|c| (c.heading.as_str(), c.subject.as_str(), c.setting)).collect();
        // Not Nick or David (people), Elmstead Pharmacy (medical), the lost
        // wallet (a hard matter), Tallinn (inside a figure), or the Blue Heron
        // twice (heading and prose).
        assert_eq!(
            listed,
            vec![
                ("Leaving the museum", "the Ashgrove Museum", false),
                ("Lunch at the Blue Heron", "Osteria Nova", false),
                ("Lunch at the Blue Heron", "the Blue Heron", false),
                ("Leaving the museum", "a rainy street", true),
            ]
        );
        assert!(found[0].first && !found[2].first, "the museum is a first visit");
        let museum = "You walked out of the Ashgrove Museum into the rain with Nick.";
        assert_eq!((found[0].time.as_deref(), found[0].sentence.as_str()), (Some("11:05 AM–11:40 AM"), museum));
        assert_eq!(found[2].sentence, "You ate at the Blue Heron by the window.");
        assert_eq!(found[3].sentence, museum, "the sentence with the cue");

        // Listed after the page, numbered as the answer names them.
        let recent = vec!["A grey sky over a quiet day.".to_string()];
        let prompt = director_prompt(saturday_date(), Some(12.0), Some(6.0), SATURDAY, &found, &recent);
        let listed_at = prompt
            .find(&format!("1. the Ashgrove Museum (a place the page names, a first visit)\n   Section: Leaving the museum, 11:05 AM–11:40 AM\n   Sentence: {museum}\n"))
            .expect(&prompt);
        assert!(prompt.find("</page>").unwrap() < listed_at, "{prompt}");
        assert!(prompt.contains("4. a rainy street (a setting)\n"), "{prompt}");
        assert!(prompt.contains("4. a rainy street (a setting)\n   Section: Leaving the museum, 11:05 AM–11:40 AM\n"), "{prompt}");
        assert!(prompt.contains("</candidates>\n\n<recent>\n- A grey sky over a quiet day.\n</recent>\n"), "{prompt}");
        assert!(!director_prompt(saturday_date(), None, None, SATURDAY, &found, &[]).contains("<recent>"));

        // The obvious pick passes, its subject the candidate's.
        let p = Pick { thing: String::new(), candidate: 1, scene: MUSEUM_SCENE.into(), caption: "Out of the Ashgrove Museum into the rain.".into() };
        let c = check_pick(&p, &found, &f).expect("passes");
        assert_eq!(c.subject, "the Ashgrove Museum");
        assert_eq!(c.caption, "Out of ⟦the Ashgrove Museum⟧ into the rain.");
    }

    #[test]
    fn a_short_page_offers_what_its_opening_names() {
        let short = "A day at ⟦the Ashgrove Museum⟧ in the rain.[^ev-1]\n\nYou stayed until it closed.[^ev-2]\n\n[^ev-1]: Location · 2:00 PM\n[^ev-2]: Location · 5:00 PM\n";
        let f = PageFacts::read(short, Vec::new());
        let found = candidates(short, &f, &[]);
        let listed: Vec<(&str, &str)> = found.iter().map(|c| (c.heading.as_str(), c.subject.as_str())).collect();
        assert_eq!(listed, vec![("", "the Ashgrove Museum"), ("", "a rainy street")]);
        let prompt = director_prompt(saturday_date(), None, None, short, &found, &[]);
        assert!(prompt.contains("1. the Ashgrove Museum (a place the page names)\n   Section: the page's opening\n"), "{prompt}");
        let p = Pick { thing: String::new(), candidate: 1, scene: MUSEUM_SCENE.into(), caption: "Rain at the Ashgrove Museum.".into() };
        assert_eq!(check_pick(&p, &found, &f).expect("passes").caption, "Rain at ⟦the Ashgrove Museum⟧.");
    }

    #[test]
    fn places_come_first_and_the_list_is_capped() {
        let places: Vec<String> = (1..=10).map(|n| format!("⟦Pier {n}⟧")).collect();
        let md = format!("A day.\n\n## Out in the rain\n\nYou walked past {}.\n", places.join(", "));
        let found = candidates(&md, &PageFacts::read(&md, Vec::new()), &[]);
        assert_eq!(found.len(), MAX_CANDIDATES);
        assert!(found.iter().all(|c| !c.setting), "the setting is the first left off");
    }

    #[test]
    fn a_hard_phrase_does_not_read_as_a_name() {
        for name in ["St. Oriel's Cathedral", "the Blue Heron", "Salt & the Sea", "National Museum of Ireland", "O’Connell Street", "Pier 39"] {
            assert!(reads_as_name(name), "{name}");
        }
        for phrase in ["his lost wallet", "the clinic", "Her divorce", "the", "a hard talk about money"] {
            assert!(!reads_as_name(phrase), "{phrase}");
        }
    }

    #[tokio::test]
    async fn a_quiet_page_offers_nothing_and_a_null_pick_is_no_card() {
        let f = PageFacts::read(QUIET, Vec::new());
        let found = candidates(QUIET, &f, &[]);
        assert!(found.is_empty(), "a person and a hard matter are nothing to paint, and no day falls back to a sky");
        // The director is still asked: the page may name a thing in its own
        // words. Its null is a day with no card.
        let mut calls = 0;
        let first = async { Ok::<_, Error>(String::new()) };
        let ask = |_: String| {
            calls += 1;
            async { Ok::<_, Error>(r#"{"pick": null}"#.to_string()) }
        };
        assert_eq!(choose(saturday_date(), &f, &found, &[], first, ask).await.unwrap(), None);
        assert_eq!(calls, 1);
    }

    #[tokio::test]
    async fn the_director_chooses_by_number() {
        let f = saturday();
        let found = candidates(SATURDAY, &f, &[]);
        let mut asked = Vec::new();
        let answer = format!(r#"{{"pick": {{"candidate": 1, "scene": "{MUSEUM_SCENE}", "caption": "Out of the Ashgrove Museum into the rain."}}}}"#);
        let ask = |prompt: String| {
            asked.push(prompt);
            let answer = answer.clone();
            async move { Ok::<_, Error>(answer) }
        };
        let first = async { Ok::<_, Error>("the page".to_string()) };
        let c = choose(saturday_date(), &f, &found, &[], first, ask).await.unwrap().expect("painted");
        assert_eq!((c.subject.as_str(), asked.len()), ("the Ashgrove Museum", 1));
    }

    #[tokio::test]
    async fn a_number_off_the_list_is_nothing_to_paint() {
        let f = saturday();
        let found = candidates(SATURDAY, &f, &[]);
        for n in [0, found.len() + 1] {
            let p = Pick { thing: String::new(), candidate: n, scene: MUSEUM_SCENE.into(), caption: "The Ashgrove Museum.".into() };
            assert_eq!(check_pick(&p, &found, &f), Err("the candidate number is not on the list"));
        }

        let mut asked = Vec::new();
        let ask = |prompt: String| {
            asked.push(prompt);
            async { Ok::<_, Error>(r#"{"pick": {"candidate": 9, "scene": "The Ashgrove Museum in the rain.", "caption": "The Ashgrove Museum."}}"#.to_string()) }
        };
        let first = async { Ok::<_, Error>("the page".to_string()) };
        assert_eq!(choose(saturday_date(), &f, &found, &[], first, ask).await.unwrap(), None);
        assert_eq!(asked.len(), DIRECTOR_ATTEMPTS, "asked once more, told why");
        assert!(asked[1].ends_with("refused because the candidate number is not on the list. Answer again with that fixed, or with {\"pick\": null}."), "{}", asked[1]);
    }

    #[test]
    fn a_senders_article_is_not_a_first_name() {
        assert_eq!(first_name("Nick Halden").as_deref(), Some("Nick"));
        assert_eq!(first_name("The Acme Team"), None);
        assert_eq!(first_name("My Bank"), None);
        // A one-word name is pushed whole; its first word adds nothing.
        assert_eq!(first_name("Nick"), None);
    }


    #[test]
    fn a_veiled_city_may_set_the_scene_and_is_veiled_in_the_caption() {
        let mut f = facts();
        f.veiled.push("Tallinn".into());
        let scene = "A clear morning in Tallinn, sun on the front of St. Oriel's Cathedral, a few small figures far off.";
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", scene, "St. Oriel's Cathedral on a clear morning.");
        assert!(check(&p, &f).is_ok());
        let p = pick("Morning at the cathedral", "St. Oriel's Cathedral", scene, "St. Oriel's Cathedral in Tallinn.");
        assert_eq!(check(&p, &f).expect("passes").caption, "⟦St. Oriel's Cathedral⟧ in ⟦Tallinn⟧.");
    }

    /// A cover set into a day page that holds blocks is one new block: every
    /// block already there keeps its id, and the figure lands after the
    /// Abstract.
    #[sqlx::test]
    async fn a_picture_on_a_tree_page_is_one_insert(pool: PgPool) {
        let page = day_with_page(&pool, NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(), PAGE).await;
        let yjs = YjsState::with_tree_articles(pool.clone(), true);
        let before = yjs.read_tree(&page.page_id).await.unwrap();
        let block = figure_block("/api/drive/files/f_1/download", "Rain.");

        let out = set_into_page(&pool, &yjs, &page, &block, false).await.unwrap();
        assert!(matches!(out, PaintOutcome::Painted { version: Some(_) }), "{out:?}");
        let after = yjs.read_tree(&page.page_id).await.unwrap();
        let ids = |tree: &[virtues_document::Node]| -> Vec<String> {
            tree.iter().filter_map(|n| n.id().map(str::to_string)).collect()
        };
        assert_eq!(after.len(), before.len() + 1);
        let new: Vec<&virtues_document::Node> = after
            .iter()
            .filter(|n| !ids(&before).iter().any(|id| Some(id.as_str()) == n.id()))
            .collect();
        assert_eq!(new.len(), 1, "one new block");
        assert_eq!(new[0].kind, "figure");
        assert_eq!(after.get(1).map(|n| n.kind.as_str()), Some("figure"), "after the Abstract");
        let mut kept = ids(&after);
        kept.retain(|id| Some(id.as_str()) != new[0].id());
        assert_eq!(kept, ids(&before), "every block already there keeps its id");
        let now = content(&pool, &page.page_id).await;
        assert!(holds_cover(&now), "{now}");
        assert_eq!(machine_text(&pool, &page).await.as_deref(), Some(now.as_str()), "the edition takes the picture");
    }

    /// A cover set into the page leaves the owner's pending suggestion in a
    /// section as it was: the page is written back through its export,
    /// which says the suggestion as CriticMarkup, and a block that export
    /// shows as it stands is left alone, suggestion and all. Read as a
    /// writer's, the suggestion came back accepted, deciding it for the
    /// owner with no model involved.
    #[sqlx::test]
    async fn a_picture_leaves_a_pending_suggestion_as_it_was(pool: PgPool) {
        let with = PAGE.replace(
            "You walked back along the river.[^ev-4]",
            "You walked back {--along the river--}{++by the canal++}.[^ev-4]",
        );
        let page = day_with_page(&pool, NaiveDate::from_ymd_opt(2026, 9, 14).unwrap(), &with).await;
        let yjs = YjsState::with_tree_articles(pool.clone(), true);
        let suggested = |tree: &[virtues_document::Node]| {
            let html = virtues_document::to_html(tree, false);
            html.contains(">along the river</virtues-del>") && html.contains(">by the canal</virtues-ins>")
        };
        assert!(suggested(&yjs.read_tree(&page.page_id).await.unwrap()), "the move keeps it a suggestion");

        let block = figure_block("/api/drive/files/f_1/download", "Rain.");
        let out = set_into_page(&pool, &yjs, &page, &block, false).await.unwrap();
        assert!(matches!(out, PaintOutcome::Painted { .. }), "{out:?}");
        let after = yjs.read_tree(&page.page_id).await.unwrap();
        assert!(suggested(&after), "{}", virtues_document::to_html(&after, false));
        let now = content(&pool, &page.page_id).await;
        assert!(holds_cover(&now), "{now}");
        assert!(now.contains("You walked back {--along the river--}{++by the canal++}."), "{now}");
    }

    /// The edition follows a picture on a page that holds blocks whenever
    /// the page is the edition as this server writes both, whatever the
    /// spelling the edition was recorded in.
    #[sqlx::test]
    async fn the_edition_follows_on_a_tree_page(pool: PgPool) {
        let page = day_with_page(&pool, NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(), PAGE).await;
        let yjs = YjsState::with_tree_articles(pool.clone(), true);
        let export = yjs.read_text(&page.page_id).await.unwrap();
        assert_ne!(export, PAGE, "the export writes the notes in the order the page cites them");
        // An edition as the writer spelled it, not as the export does.
        sqlx::query("UPDATE wiki_articles SET machine_text = $2 WHERE id = $1")
            .bind(&page.article_id)
            .bind(PAGE)
            .execute(&pool)
            .await
            .unwrap();
        assert!(!day_summary::day_page(&pool, page.date).await.unwrap().unwrap().has_your_edits);

        let block = figure_block("/api/drive/files/f_1/download", "Rain.");
        let out = set_into_page(&pool, &yjs, &page, &block, false).await.unwrap();
        assert!(matches!(out, PaintOutcome::Painted { .. }), "{out:?}");
        let now = content(&pool, &page.page_id).await;
        assert_eq!(machine_text(&pool, &page).await.as_deref(), Some(now.as_str()));
        assert!(!day_summary::day_page(&pool, page.date).await.unwrap().unwrap().has_your_edits);
    }
}
