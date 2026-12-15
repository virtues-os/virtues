//! The day's cover: a painting for each finished day's page, drawn as a wide
//! band above the page's title.
//!
//! Only what an image model can draw truthfully, and what says this day
//! and no other: the thing the day turned on. The subjects are the day's
//! scout's ([`Seen`]): it reads the whole record and hands over, in the order
//! to try them, the thing the lede turned on, then the thing of each moment,
//! then a public place, each a dish, a game, an object, a pet, a place or the
//! symbol of an occasion, with the scene for the painter and the label. Never
//! a particular person, a home or a medical place, and nothing from a hard
//! part of the day. A day where nothing passes gets no cover: there is no
//! fallback subject.
//!
//! Every cover is an oil painting. The owner turns covers off with
//! `day_pictures` in the assistant profile's `ui_preferences`.
//!
//! 1. **Take** the subjects the day kept (`wiki_days.picture_subjects`), in
//!    the scout's order.
//! 2. **Check** each in code ([`check_subject`], [`check_seen`], [`stale`]):
//!    no person, no home or medical place, nothing no cover shows, no veiled
//!    hard matter in the subject, the scene or the label, and no subject a
//!    cover of the last month shows. The first that passes is painted. A
//!    subject kept before the scout wrote words gets them from one Lite call
//!    ([`write_words`]).
//! 3. **Paint** on the Image slot: the recipe, the subject, the scene, the
//!    light the day's weather and the subject's time give ([`day_light`],
//!    [`light_at`]), and how it should feel. The picture is wide and is
//!    stored whole.
//! 4. **Set** it into the page as a `figure` block after the Abstract,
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
//! the hour. A page with nothing to paint is asked about again when its text
//! changes or after [`DECLINE_FOR`]. The owner asks for one from the day
//! page's menu (`paint_day`), which paints again over a cover the page
//! already has, and the menu offers the day's other subjects
//! ([`other_subjects`]).

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{Duration, NaiveDate, NaiveTime, Timelike};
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
/// The feature the Lite call that writes a subject's words is recorded under.
const WORDS_FEATURE: &str = "day_picture_words";

/// The feature the Lite call that reads an animal's likeness from its
/// article is recorded under.
const LIKENESS_FEATURE: &str = "day_picture_likeness";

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
/// How far back earlier covers keep a subject from being painted again.
const RECENT_DAYS: i64 = 30;
/// The scout is asked for 60; past this the scene is not a scene.
const SCENE_MAX_WORDS: usize = 90;
const SUBJECT_MAX_CHARS: usize = 80;
/// Longest side of the stored picture, in pixels.
const MAX_SIDE: u32 = 1792;
const JPEG_QUALITY: u8 = 82;

// ── The painter ──────────────────────────────────────────────────────────────

/// What the painter is asked for. It says what the picture is for and how
/// it should feel, and leaves the rest to the painter: a long list of rules
/// about surfaces and edges made every cover the same picture. What is in
/// the picture, and where, comes from the day, in the scout's scene.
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
/// how an animal looks when its article says ([`likeness`]: the painter has
/// never seen it), then the day's light when the weather is known.
fn paint_prompt(subject: &str, scene: &str, looks: Option<&str>, light: Option<&str>) -> String {
    let looks = looks.map(|l| format!(" How it looks: {l}.")).unwrap_or_default();
    let light = light.map(|l| format!(" The light: {l}.")).unwrap_or_default();
    format!("{PAINTING} The picture: {scene} It is a picture of {subject}.{looks}{light} {MOOD} {FORMAT} {NEVER}")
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

/// The part of the day a time falls in, as the painter is told it.
fn part_of_day(time: NaiveTime) -> &'static str {
    match time.hour() {
        5..=7 => "early in the morning",
        8..=10 => "in the morning",
        11..=13 => "around midday",
        14..=16 => "in the afternoon",
        17..=20 => "in the evening",
        _ => "at night",
    }
}

/// The light the painter is told: the day's weather ([`day_light`]) and the
/// part of the day the subject was there, either alone when the other is not
/// known.
fn light_at(weather: Option<String>, time: Option<NaiveTime>) -> Option<String> {
    match (weather, time.map(part_of_day)) {
        (Some(w), Some(part)) => Some(format!("{w}, {part}")),
        (Some(w), None) => Some(w),
        (None, Some(part)) => Some(part.to_string()),
        (None, None) => None,
    }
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
/// in its name costs the day one subject; painting someone's house costs more.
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
/// glass costs the day one subject, and a painted bottle above the page of
/// someone who is not drinking costs more.
static PRIVATE_THING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(baby|babies|child|children|kids?|mother|father|mom|dad|grandmother|grandfather|grandma|grandpa|wife|husband|girlfriend|boyfriend|urns?|caskets?|coffins?|graves?|ashes|pills?|medications?|medicines?|prescriptions?|syringes?|needles?|test results?|pregnancy tests?|beers?|wines?|whiske?ys?|vodka|tequila|bourbon|liquor|cocktails?|champagne|cigarettes?|cigars?|vapes?|joints?|weed|marijuana|cannabis|edibles?|guns?|pistols?|rifles?)\b",
    )
    .expect("static regex")
});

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
                heading,
                key: heading_key(h),
                start: i,
                end: lines.len(),
                has_picture: false,
            });
        }
    }
    out.extend(open);
    out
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

/// The page's cover image, `/api/drive/files/{id}/download`.
pub fn cover_src(md: &str) -> Option<String> {
    let lines: Vec<&str> = md.lines().collect();
    let (start, end) = cover_lines(&lines)?;
    lines[start..end]
        .iter()
        .filter_map(|l| figure_field(l.trim()))
        .find(|(k, _)| k == "src")
        .map(|(_, v)| v.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The caption on the page's cover, as words.
pub(crate) fn cover_caption(md: &str) -> Option<String> {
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

/// The page as the words for a cover are written from it: no footnotes, no figures, links as
/// their words, veil marks gone, and each section's time span (its `cx`
/// footnote) on the line under its heading.
fn page_words(md: &str) -> String {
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
        PageFacts { names, veiled }
    }
}

impl PageFacts {
    /// The facts with every name that is an animal's left out: the page
    /// links and veils a pet as it does a person, so [`PageFacts::read`]
    /// took its name for one. A name a human of the day also goes by
    /// (`people`) stays.
    pub(crate) fn without_animals(mut self, animals: &[Known], people: &[String]) -> Self {
        self.names.retain(|n| people.contains(n) || !animals.iter().any(|a| a.names.contains(n)));
        self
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

/// What the check knows about a day's page, and the animals that may be
/// painted.
async fn day_facts(pool: &PgPool, date: NaiveDate, md: &str) -> Result<(PageFacts, Vec<Known>)> {
    let people = day_names(pool, date, md).await?;
    let animals = animals(pool).await?;
    let facts = PageFacts::read(md, people.clone()).without_animals(&animals, &people);
    Ok((facts, animals))
}

/// Every name the day's people and the owner go by: each name in full, its
/// first word and aliases. Animals are left out: the cover may paint them.
/// A deny list: a common word that is also someone's name costs a picture,
/// never a leak.
async fn day_names(pool: &PgPool, date: NaiveDate, md: &str) -> Result<Vec<String>> {
    let linked: Vec<String> = PERSON_LINK
        .captures_iter(md)
        .filter_map(|c| Some(c.get(2)?.as_str().to_string()))
        .collect();
    let (start, end) = crate::timezone::day_window(pool, date).await?;
    let rows: Vec<(String, Vec<String>)> = sqlx::query_as(&format!(
        "SELECT p.name, {} FROM wiki_people p \
         WHERE NOT p.is_animal AND (p.id = ANY($1) \
            OR p.id = (SELECT self_person_id FROM app_user_profile LIMIT 1) \
            OR p.id IN (SELECT entity_id FROM wiki_refs \
                        WHERE entity_type = 'person' AND occurred_at >= $2 AND occurred_at < $3))",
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

// ── Animals and places with a page ───────────────────────────────────────────

/// An animal or a place your server keeps a page for, as the cover reads it.
/// An animal (`wiki_people.is_animal`, a pet is a person's row) is left out
/// of the day's people so the cover may paint it; either one's article says
/// how it looks ([`likeness`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Known {
    /// `person` for an animal, or `place`: the article's `subject_type`.
    subject_type: &'static str,
    id: String,
    /// Its name and every alias, as the page would write them.
    names: Vec<String>,
}

impl Known {
    fn new(subject_type: &'static str, id: String, name: &str, aliases: &[String]) -> Self {
        let mut names = vec![crate::api::day_article::clean_name(name)];
        names.extend(aliases.iter().map(|a| crate::api::day_article::clean_name(a)));
        names.retain(|n| n.chars().filter(|c| c.is_alphabetic()).count() >= 2);
        Known { subject_type, id, names }
    }
}

/// Every animal row, with the names it goes by.
async fn animals(pool: &PgPool) -> Result<Vec<Known>> {
    let rows: Vec<(String, String, Vec<String>)> = sqlx::query_as(&format!(
        "SELECT p.id, p.name, {} FROM wiki_people p WHERE p.is_animal",
        crate::api::aliases::list_sql("p.id")
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id, name, aliases)| Known::new("person", id, &name, &aliases)).collect())
}

/// Every place with an article, with the names it goes by: a place without
/// one has nothing to say about how it looks.
async fn places(pool: &PgPool) -> Result<Vec<Known>> {
    let rows: Vec<(String, String, Vec<String>)> = sqlx::query_as(&format!(
        "SELECT p.id, p.name, {} FROM wiki_places p \
         WHERE EXISTS (SELECT 1 FROM wiki_articles a JOIN app_pages pg ON pg.id = a.page_id \
                       WHERE a.subject_type = 'place' AND a.subject_id = p.id AND pg.deleted_at IS NULL)",
        crate::api::aliases::list_sql("p.id")
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(id, name, aliases)| Known::new("place", id, &name, &aliases)).collect())
}

/// The animal or place a subject names, by any of its names: "Rufus on the
/// porch", "the Ashgrove Museum".
fn known_in<'a>(subject: &str, known: &'a [Known]) -> Option<&'a Known> {
    known.iter().find(|k| k.names.iter().any(|n| has_phrase(subject, n, false)))
}

static THE_IT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bthe it\b").expect("static regex"));

/// What the Lite slot is told about reading a likeness, for an animal
/// (`person`) or a place.
fn likeness_prompt(subject_type: &str) -> String {
    let (what, details) = if subject_type == "place" {
        ("a place", "what kind of place it is, its building or setting, what it is made of, a feature anyone would notice")
    } else {
        ("an animal", "what kind of animal it is, its breed, its coat or color, its size, a mark anyone would notice")
    };
    format!(
        "You are given the opening of a wiki article about {what} in someone's life. Copy how it looks, as the article says it, in one line of at most 25 words: {details}. Do not name it or anyone else, and add nothing the article does not say. If the article does not say how it looks, answer with the single word none."
    )
}

/// How an animal or place looks, read from its article's opening on the
/// Lite slot: written once on its page and read by every cover that shows
/// it. `None` when it has no article, the article does not say, or the
/// answer names someone from the day.
async fn likeness(pool: &PgPool, known: &Known, facts: &PageFacts) -> Result<Option<String>> {
    let article: Option<Option<String>> = sqlx::query_scalar(
        "SELECT left(pg.content, 1500) FROM wiki_articles a JOIN app_pages pg ON pg.id = a.page_id \
         WHERE a.subject_type = $1 AND a.subject_id = $2 AND pg.deleted_at IS NULL",
    )
    .bind(known.subject_type)
    .bind(&known.id)
    .fetch_optional(pool)
    .await?;
    let Some(article) = article.flatten().filter(|a| !a.trim().is_empty()) else {
        return Ok(None);
    };
    let raw = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Lite,
        LIKENESS_FEATURE,
        &likeness_prompt(known.subject_type),
        &format!("<article>\n{}\n</article>\n", page_words(&article)),
        Thinking::Low,
        0.2,
    )
    .await?;
    Ok(read_likeness(&raw, known, facts))
}

/// The likeness as the painter gets it: one line of at most
/// [`LOOK_MAX_WORDS`] words, with the subject's own names taken out, or
/// nothing when the answer is "none", too long, or names a person.
fn read_likeness(raw: &str, known: &Known, facts: &PageFacts) -> Option<String> {
    let mut line = one_line(raw).replace(['⟦', '⟧'], "").trim().trim_end_matches('.').trim().to_string();
    if line.is_empty() || line.eq_ignore_ascii_case("none") || word_count(&line) > LOOK_MAX_WORDS {
        return None;
    }
    for name in &known.names {
        if let Some(re) = phrase_regex(name) {
            line = re.replace_all(&line, "it").into_owned();
        }
    }
    // "The Ashgrove Museum is..." became "The it is...".
    line = THE_IT.replace_all(&line, "it").into_owned();
    if facts.names.iter().any(|n| has_phrase(&line, n, true)) {
        return None;
    }
    Some(line)
}

// ── The day's subjects ───────────────────────────────────────────────────────

/// A thing from the day the cover could show, as the day's scout hands it
/// over (`skills/day-summary-eod/references/scout.md`, PICTURES), in the order
/// to try them: the thing the lede turned on, then the thing of each moment,
/// then a public place. The scout reads the whole day, so a subject here need
/// not be on the page.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Seen {
    #[serde(default)]
    pub subject: String,
    /// One of [`SEEN_KINDS`].
    #[serde(default)]
    pub kind: String,
    /// How it looks, from the record.
    #[serde(default)]
    pub look: String,
    /// Where it was that day, as a painter could show it.
    #[serde(default, rename = "where")]
    pub place: String,
    /// When it was there, "18:40", for the light. Empty when the record does
    /// not say, and from a scout that ran before it was asked for.
    #[serde(default)]
    pub time: String,
    /// The whole picture, written for the painter. Empty from a scout that ran
    /// before it was asked for; [`words_for`] writes it then.
    #[serde(default)]
    pub scene: String,
    /// The cover's label: two short lines joined by " / ". Empty when the
    /// scene is.
    #[serde(default)]
    pub caption: String,
}

/// The kinds a scout's subject comes in.
const SEEN_KINDS: &[&str] = &["dish", "game", "object", "pet", "place", "occasion"];
/// The most subjects kept from one scout.
const MAX_SEEN: usize = 6;
const LOOK_MAX_WORDS: usize = 40;
const WHERE_MAX_WORDS: usize = 30;

/// The scout's subjects as the day keeps them, in its order: one line each, a
/// known kind, no home or medical place and nothing no cover shows, no
/// subject twice, and a time only when it reads as one.
pub(crate) fn clean_seen(seen: &[Seen]) -> Vec<Seen> {
    let mut out: Vec<Seen> = Vec::new();
    for s in seen {
        let subject = one_line(&s.subject).replace(['⟦', '⟧'], "");
        let subject = subject.trim().trim_end_matches('.').trim().to_string();
        let kind = s.kind.trim().to_ascii_lowercase();
        if subject.is_empty()
            || subject.chars().count() > SUBJECT_MAX_CHARS
            || !SEEN_KINDS.contains(&kind.as_str())
            || PRIVATE_PLACE.is_match(&subject)
            || PRIVATE_THING.is_match(&subject)
            || out.iter().any(|o| fold(&o.subject) == fold(&subject))
        {
            continue;
        }
        let words = |text: &str, most: usize| one_line(&text.split_whitespace().take(most).collect::<Vec<_>>().join(" "));
        let time = NaiveTime::parse_from_str(s.time.trim(), "%H:%M").map(|t| t.format("%H:%M").to_string()).unwrap_or_default();
        out.push(Seen {
            subject,
            kind,
            look: words(&s.look, LOOK_MAX_WORDS),
            place: words(&s.place, WHERE_MAX_WORDS),
            time,
            scene: one_line(&s.scene),
            caption: one_line(&s.caption),
        });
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
    // the scout kept subjects. Both mean the day has nothing to paint.
    let kept: Option<serde_json::Value> = sqlx::query_scalar("SELECT picture_subjects FROM wiki_days WHERE date = $1")
        .bind(date)
        .fetch_optional(pool)
        .await?
        .flatten();
    let Some(kept) = kept else { return Ok(Vec::new()) };
    Ok(clean_seen(&serde_json::from_value::<Vec<Seen>>(kept)?))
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

/// Whether a phrase the page veils is a place a label may name: it reads as a name,
/// short enough to be a subject, and is no person and no home or medical
/// place by the same tests [`check_subject`] makes.
fn paintable_place(phrase: &str, facts: &PageFacts) -> bool {
    !phrase.is_empty()
        && phrase.chars().count() <= SUBJECT_MAX_CHARS
        && reads_as_name(phrase)
        && !PRIVATE_PLACE.is_match(phrase)
        && !subject_names_person(phrase, &facts.names)
}

/// One of the day's subjects, by its place in the scout's order from 1, with
/// the words to paint it. The cover's menu offers these and sends one back.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct Pick {
    /// The subject's place in the day's list, from 1.
    #[serde(default)]
    pub candidate: usize,
    /// Empty for a subject kept before the scout wrote words; they are
    /// written when it is painted.
    #[serde(default)]
    pub scene: String,
    #[serde(default)]
    pub caption: String,
}

// ── The check ────────────────────────────────────────────────────────────────

/// A subject that passed the check, ready for the painter and the page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Checked {
    /// What the painter is told it paints.
    pub subject: String,
    pub scene: String,
    /// The label, with what the page veils veiled the same way.
    pub caption: String,
    /// One of [`SEEN_KINDS`], or "asked" for one you typed.
    pub kind: String,
    /// When it was there that day, for the light.
    pub time: Option<NaiveTime>,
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

/// A phrase without its leading article.
fn unarticled(phrase: &str) -> &str {
    let lower = phrase.to_ascii_lowercase();
    ["the ", "a ", "an "].iter().find(|a| lower.starts_with(**a)).map_or(phrase, |a| &phrase[a.len()..])
}

/// Code's check on a subject of the day before any words are written for it:
/// no home or medical place, nothing no cover shows, no one from the day, and
/// nothing the page veils as a hard matter. `Err` says which rule refused it,
/// for the log.
pub(crate) fn check_subject(seen: &Seen, facts: &PageFacts) -> std::result::Result<(), &'static str> {
    let subject = seen.subject.as_str();
    if PRIVATE_PLACE.is_match(subject) {
        return Err("the subject is a home or a medical place");
    }
    if PRIVATE_THING.is_match(subject) {
        return Err("the thing is one no cover shows");
    }
    if subject_names_person(subject, &facts.names) {
        return Err("the subject names a person");
    }
    if facts
        .veiled
        .iter()
        .filter(|v| !reads_as_name(v))
        .any(|v| has_phrase(v, subject, false) || has_phrase(subject, v, false))
    {
        return Err("the thing is something the page veils");
    }
    Ok(())
}

/// Code's check on a subject of the day and the words for it: the subject
/// passes [`check_subject`], the scene and the label are of the right length,
/// neither names anyone from the day or a hard matter the page veils, and the
/// label veils what the page veils, so the page's "Hide names" hides it on the
/// picture too. Whether the subject was painted lately is [`stale`]'s to say.
pub(crate) fn check_seen(
    seen: &Seen,
    scene: &str,
    caption: &str,
    facts: &PageFacts,
) -> std::result::Result<Checked, &'static str> {
    check_subject(seen, facts)?;
    let subject = seen.subject.clone();
    let scene = one_line(scene).replace(['⟦', '⟧'], "");
    if scene.is_empty() || word_count(&scene) > SCENE_MAX_WORDS {
        return Err("the scene is empty or too long");
    }
    let caption = one_line(caption).replace(['⟦', '⟧'], "");
    if caption.is_empty() || word_count(&caption) > CAPTION_MAX_WORDS {
        return Err("the caption is empty or too long");
    }

    let subject_folded = fold(&subject);
    for text in [&scene, &caption] {
        let rest = without(text, unarticled(&subject));
        // A name inside the subject's own name, or a saint's, is not a person.
        let unsainted = SAINT.replace_all(&rest, " ");
        if facts.names.iter().any(|n| has_phrase(&unsainted, n, true)) {
            return Err("the scene or caption names a person");
        }
        // A veiled proper name (the city the day was in) may set the scene;
        // the name checks above already keep people out. What stays out is
        // the veil's other phrases, the hard matters.
        if facts
            .veiled
            .iter()
            .filter(|v| !subject_folded.contains(&fold(v)) && !reads_as_name(v))
            .any(|v| has_phrase(&rest, v, false))
        {
            return Err("the scene or caption names something the page veils");
        }
    }
    // The label sits on the page. A veiled phrase in it besides the subject
    // must be a place the page names, veiled there as the page veils it.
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
    // A subject the page veils (a title, a place's name) is veiled in the
    // label too, written with its article or without.
    let veiled_subject = facts.veiled.iter().any(|v| has_phrase(v, &subject, false) || has_phrase(&subject, v, false));
    let written = if has_phrase(&caption, &subject, false) { subject.as_str() } else { unarticled(&subject) };
    let mut caption = match phrase_regex(written) {
        Some(re) if veiled_subject => re.replace_all(&caption, "⟦$0⟧").into_owned(),
        _ => caption,
    };
    for place in places.iter().filter(|p| has_phrase(&caption_rest, p, false)) {
        if let Some(re) = phrase_regex(place) {
            caption = re.replace_all(&caption, "⟦$0⟧").into_owned();
        }
    }
    Ok(Checked {
        kind: seen.kind.clone(),
        time: NaiveTime::parse_from_str(&seen.time, "%H:%M").ok(),
        subject,
        scene,
        caption,
    })
}

/// A cover as it was painted on one of the last [`RECENT_DAYS`] days.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Recent {
    pub caption: String,
    /// What it showed, for a cover painted since the day kept it
    /// (`wiki_days.picture`).
    pub subject: Option<String>,
}

/// Why `subject` would repeat a recent cover: one of them shows it. A dull
/// subject is fine once; this is what keeps it from being every day.
pub(crate) fn stale(subject: &str, recent: &[Recent]) -> Option<&'static str> {
    let subject = unarticled(subject);
    let same = |r: &Recent| {
        r.subject.as_deref().is_some_and(|s| fold(unarticled(s)) == fold(subject)) || has_phrase(&r.caption, subject, false)
    };
    recent.iter().any(same).then_some("that subject was on a cover in the last month")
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
    /// cover and was not asked to paint over it, or no subject of the day
    /// passed the check.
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
    /// The first of the day's subjects, in the scout's order, that passes the
    /// check and was not on a recent cover.
    Scout,
    /// One of the other subjects the cover's menu offered ([`other_subjects`]),
    /// checked again. A recent subject may come again: you chose it.
    Offered(Pick),
    /// A subject you typed, in your own words. A Lite call writes its scene
    /// and label; your server still paints no person.
    Asked(String),
}

/// Paint one past day's cover, holding the day's lock so it never runs beside
/// a narration or a rewrite. One image call when a subject passes, and a Lite
/// call for each subject that has no words yet. With `replace`, a page that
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
    let (facts, animals) = day_facts(pool, date, &text).await?;
    let write = |subject: String| {
        let text = text.as_str();
        async move { write_words(pool, text, &subject).await }
    };
    let checked = match choice {
        Choice::Scout => {
            let seen = load_seen(pool, date).await?;
            let recent = recent_cards(pool, date).await?;
            match first_subject(date, &facts, &seen, &recent, write).await? {
                Some(checked) => checked,
                None => return Ok(PaintOutcome::NothingToPaint),
            }
        }
        Choice::Offered(pick) => {
            let seen = load_seen(pool, date).await?;
            let Some(subject) = pick.candidate.checked_sub(1).and_then(|i| seen.get(i)) else {
                tracing::info!(date = %date, candidate = pick.candidate, "the offered subject is not one of the day's");
                return Ok(PaintOutcome::NothingToPaint);
            };
            let offered = Seen { scene: pick.scene, caption: pick.caption, ..subject.clone() };
            let Some(words) = words_for(&offered, write).await? else {
                tracing::warn!(date = %date, "the words for the offered subject did not read - nothing to paint");
                return Ok(PaintOutcome::NothingToPaint);
            };
            match check_seen(&offered, &words.scene, &words.caption, &facts) {
                Ok(checked) => checked,
                Err(why) => {
                    tracing::info!(date = %date, why, "the offered subject did not pass");
                    return Ok(PaintOutcome::NothingToPaint);
                }
            }
        }
        Choice::Asked(words) => {
            let subject = match asked_subject(&words, &facts) {
                Ok(subject) => subject,
                Err(why) => {
                    tracing::info!(date = %date, why, "the asked subject is not painted");
                    return Ok(PaintOutcome::NotPaintable);
                }
            };
            match write_words(pool, &text, &subject).await?.map(|w| check_asked(&subject, &w, &facts)) {
                Some(Ok(checked)) => checked,
                Some(Err(why)) => {
                    tracing::info!(date = %date, why, "the asked subject's words did not pass");
                    return Ok(PaintOutcome::NothingToPaint);
                }
                None => {
                    tracing::warn!(date = %date, "the words for the asked subject did not read - nothing to paint");
                    return Ok(PaintOutcome::NothingToPaint);
                }
            }
        }
    };

    let light = light_at(day_light(pool, date).await?, checked.time);
    // A place is looked up only for a place, or a subject you typed: a dish
    // or a game may share a word with a place's name.
    let places = if matches!(checked.kind.as_str(), "place" | "asked") { places(pool).await? } else { Vec::new() };
    let looks = match known_in(&checked.subject, &animals).or_else(|| known_in(&checked.subject, &places)) {
        Some(known) => likeness(pool, known, &facts).await?,
        None => None,
    };
    let image = crate::api::image_gen::generate_image_via_gateway(
        pool,
        &paint_prompt(&checked.subject, &checked.scene, looks.as_deref(), light.as_deref()),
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

/// The covers on the pages of the [`RECENT_DAYS`] before `date`, newest
/// first. A page whose cover was removed is no cover, whatever the day kept.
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
            // The day's kept subject is this cover's only while the captions
            // agree: a subject you typed is painted over it.
            let subject = kept
                .filter(|k| k.get("caption").and_then(|c| c.as_str()) == Some(caption.as_str()))
                .and_then(|k| k.get("subject").and_then(|v| v.as_str()).map(str::to_string));
            Some(Recent { subject, caption })
        })
        .collect())
}

/// The first of the day's subjects, in the scout's order, that passes the
/// check and was not on a recent cover, or `None`: nothing to paint. `write`
/// writes the words for a subject the scout kept without them; a subject that
/// fails [`check_subject`] or is stale never costs that call.
async fn first_subject<F, Fut>(
    date: NaiveDate,
    facts: &PageFacts,
    seen: &[Seen],
    recent: &[Recent],
    mut write: F,
) -> Result<Option<Checked>>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Result<Option<Words>>>,
{
    if seen.is_empty() {
        tracing::info!(date = %date, "the day kept no subjects to paint");
    }
    for (at, subject) in seen.iter().enumerate() {
        let at = at + 1;
        if let Some(why) = check_subject(subject, facts).err().or_else(|| stale(&subject.subject, recent)) {
            tracing::info!(date = %date, at, why, "a subject of the day did not pass");
            continue;
        }
        let Some(words) = words_for(subject, &mut write).await? else {
            tracing::warn!(date = %date, at, "the words for a subject did not read");
            continue;
        };
        match check_seen(subject, &words.scene, &words.caption, facts) {
            Ok(checked) => return Ok(Some(checked)),
            Err(why) => tracing::info!(date = %date, at, why, "a subject of the day did not pass"),
        }
    }
    Ok(None)
}

/// The words a subject is painted with: the scout's, or, for a subject kept
/// before the scout wrote them, `write`'s. `None` when they do not read.
async fn words_for<F, Fut>(seen: &Seen, mut write: F) -> Result<Option<Words>>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Result<Option<Words>>>,
{
    if !seen.scene.trim().is_empty() && !seen.caption.trim().is_empty() {
        return Ok(Some(Words { scene: seen.scene.clone(), caption: seen.caption.clone() }));
    }
    write(seen.subject.clone()).await
}

// ── Another subject ──────────────────────────────────────────────────────────

/// The most other subjects the cover's menu offers.
const MAX_OFFERS: usize = 3;
/// The most words a subject you type may have.
const ASKED_MAX_WORDS: usize = 8;

/// The rules for the words of one subject: one you typed, or one the scout
/// kept before it wrote words itself.
const WORDS_PROMPT: &str = r#"You write the cover of one day's page: a painting of one subject where the day had it, across the head of the page, with a short label under it. The subject is in <subject>. A painter who knows nothing about this person paints it from your words alone.

The scene is the whole picture, written for the painter in at most 60 words. First the subject, named in the words given, and how it looks as the page tells it, or plainly when the page does not say. Then where it is: as the page tells the day when the page says, and otherwise the plain setting such a thing belongs in. Then the two or three ordinary things that were there with it, and what is behind it. A thing at home is set in an ordinary corner anyone might have, never in a room described closely. The painter is given the day's weather and the time, so leave the sky and the light to it. No people. Name no person.

The caption is the cover's label: two short lowercase lines joined by " / ". The first names the subject in two to four words; the second says when or how, in two to four words, from the page when it can. Name no person.

Answer with JSON only: {"scene": "<the scene>", "caption": "<the caption>"}"#;

/// One other subject the cover's menu offers: its label's first line, as the
/// page veils it, and the pick to send back to paint it.
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    pub label: String,
    pub pick: Pick,
}

/// The scene and label for one subject.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub(crate) struct Words {
    #[serde(default)]
    pub scene: String,
    #[serde(default)]
    pub caption: String,
}

fn parse_words(raw: &str) -> Option<Words> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str(raw.get(s..=e)?).ok()
}

/// The scene and label for `subject`, written on the Lite slot from the page.
/// `None` when the answer does not read.
async fn write_words(pool: &PgPool, page: &str, subject: &str) -> Result<Option<Words>> {
    let prompt = format!("<page>\n{}\n</page>\n\n<subject>\n{subject}\n</subject>\n", page_words(page));
    let raw = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Lite,
        WORDS_FEATURE,
        WORDS_PROMPT,
        &prompt,
        Thinking::Low,
        0.3,
    )
    .await?;
    Ok(parse_words(&raw))
}

/// The day's other subjects for the cover's menu, in the scout's order: each
/// passes the check, none is the cover's current subject (`current`, its
/// label), and a recent subject may be offered: you are choosing. A subject
/// kept before the scout wrote words is offered by its name, and its words
/// are written when you choose it.
pub(crate) fn offers(seen: &[Seen], facts: &PageFacts, current: Option<&str>) -> Vec<Offer> {
    let mut out = Vec::new();
    for (at, subject) in seen.iter().enumerate() {
        if current.is_some_and(|c| has_phrase(c, unarticled(&subject.subject), false)) {
            continue;
        }
        let pick = Pick { candidate: at + 1, scene: subject.scene.clone(), caption: subject.caption.clone() };
        let label = if pick.scene.is_empty() || pick.caption.is_empty() {
            check_subject(subject, facts).ok().map(|()| subject.subject.clone())
        } else {
            check_seen(subject, &pick.scene, &pick.caption, facts)
                .ok()
                .map(|c| c.caption.split(" / ").next().unwrap_or("").trim().to_string())
        };
        let Some(label) = label.filter(|l| !l.is_empty()) else { continue };
        out.push(Offer { label, pick });
        if out.len() == MAX_OFFERS {
            break;
        }
    }
    out
}

/// Up to [`MAX_OFFERS`] other subjects for a day's cover, from what the day's
/// scout kept; none when the day has no page or is not over.
pub async fn other_subjects(pool: &PgPool, yjs: &YjsState, date: NaiveDate) -> Result<Vec<Offer>> {
    if !day_summary::day_is_over(pool, date).await? {
        return Ok(Vec::new());
    }
    let Some(page) = day_summary::day_page(pool, date).await? else {
        return Ok(Vec::new());
    };
    let text = yjs.read_text(&page.page_id).await.map_err(Error::Other)?;
    let (facts, _) = day_facts(pool, date, &text).await?;
    Ok(offers(&load_seen(pool, date).await?, &facts, cover_caption(&text).as_deref()))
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

/// The words written for a subject you typed, held to the same limits as
/// a pick's: a scene and a label of the right length that name no person,
/// with every phrase the page veils veiled in the label too.
pub(crate) fn check_asked(subject: &str, words: &Words, facts: &PageFacts) -> std::result::Result<Checked, &'static str> {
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
    Ok(Checked { subject: subject.to_string(), scene, caption, kind: "asked".to_string(), time: None })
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

/// How long the tick leaves a day none of whose subjects passed. Words for a
/// subject the scout kept without them vary from one call to the next, and
/// a subject on a recent cover ages out, so one "nothing" must not cost the
/// day its cover for good; asking once a day keeps it to a few Lite calls
/// within [`LOOKBACK_DAYS`].
const DECLINE_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// The days none of whose subjects passed, by day: the page's text then and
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
        match paint_day(pool, yjs, drive, date, false, Choice::Scout).await {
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

    /// A subject the scout kept, with its words.
    fn seen(subject: &str, kind: &str, scene: &str, caption: &str) -> Seen {
        Seen { subject: subject.into(), kind: kind.into(), scene: scene.into(), caption: caption.into(), ..Default::default() }
    }

    fn check(s: &Seen, f: &PageFacts) -> std::result::Result<Checked, &'static str> {
        check_seen(s, &s.scene, &s.caption, f)
    }

    const SCENE: &str = "The great domed front of St. Oriel's Cathedral on a rainy late morning in autumn, wet stone steps, grey light, a few small figures with umbrellas far off.";

    fn cathedral(caption: &str) -> Seen {
        seen("St. Oriel's Cathedral", "place", SCENE, caption)
    }

    #[test]
    fn the_menu_offers_the_days_other_subjects_that_pass() {
        let f = facts();
        let subjects = vec![
            cathedral("st. oriel's cathedral / a wet morning"),
            seen("a red kite", "object", "A red kite over a riverbank.", "a red kite / with David"),
            seen("the river path", "place", "", ""),
            seen("Nick", "pet", "", ""),
            seen("a lemon tart", "dish", "A lemon tart on a blue plate.", "lemon tart / after the walk"),
        ];
        let offered = offers(&subjects, &f, None);
        let labels: Vec<&str> = offered.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["⟦st. oriel's cathedral⟧", "the river path", "lemon tart"],
            "a label that names a person and a subject that is one are left out; a subject kept without words is offered by its name"
        );
        assert_eq!(offered[0].pick, Pick { candidate: 1, scene: SCENE.into(), caption: "st. oriel's cathedral / a wet morning".into() });
        assert_eq!((offered[1].pick.candidate, offered[1].pick.scene.as_str()), (3, ""));
        let current = Some("⟦st. oriel's cathedral⟧ / a first visit");
        assert!(!offers(&subjects, &f, current).iter().any(|o| o.pick.candidate == 1), "the cover's own subject is not offered");
    }

    #[test]
    fn a_name_the_page_uses_as_a_person_is_a_person() {
        let page = "You and ⟦Mara⟧ walked to ⟦Ashgrove Museum⟧.\n\nLater ⟦Theo⟧'s bike broke, and ⟦Ivo⟧ said it was fine. You ate with ⟦Pell⟧ near ⟦Lindell Park⟧.";
        let f = PageFacts::read(page, Vec::new());
        for name in ["Mara", "Theo", "Ivo", "Pell"] {
            assert!(f.names.iter().any(|n| n == name), "{name} is a person");
        }
        assert!(!f.names.iter().any(|n| n == "Ashgrove Museum" || n == "Lindell Park"), "places stay places");
        assert_eq!(check_subject(&seen("Mara", "pet", "", ""), &f), Err("the subject names a person"));
        assert!(check_subject(&seen("Ashgrove Museum", "place", "", ""), &f).is_ok());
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
        let ok = Words { scene: "A red kite high in a pale sky, its tail loose.".into(), caption: "a red kite / after his lost wallet".into() };
        let c = check_asked("a red kite", &ok, &facts()).expect("passes");
        assert_eq!(c.caption, "a red kite / after ⟦his lost wallet⟧");
        assert_eq!((c.subject.as_str(), c.time), ("a red kite", None));
        let named = Words { scene: "David's red kite in a pale sky.".into(), caption: "a red kite / a windy day".into() };
        assert!(check_asked("a red kite", &named, &facts()).is_err());
        let empty = Words { scene: String::new(), caption: "a red kite / a windy day".into() };
        assert!(check_asked("a red kite", &empty, &facts()).is_err());
    }

    #[test]
    fn a_public_place_is_veiled_in_the_label_as_the_page_veils_it() {
        let c = check(&cathedral("A wet morning at St. Oriel's Cathedral."), &facts()).expect("passes");
        assert_eq!(c.caption, "A wet morning at ⟦St. Oriel's Cathedral⟧.");
        assert_eq!((c.subject.as_str(), c.kind.as_str()), ("St. Oriel's Cathedral", "place"));
        // A curly apostrophe is the same place.
        let curly = seen("St. Oriel’s Cathedral", "place", SCENE, "A wet morning at St. Oriel’s Cathedral.");
        assert!(check(&curly, &facts()).is_ok());
    }

    /// A page that holds blocks is read as its export, which escapes what
    /// would read as markup (`⟦AT\&T Stadium⟧`). The page's words and its
    /// veiled names read as written, so a label naming the place plainly is
    /// veiled as the page veils it.
    #[test]
    fn a_page_holding_an_escape_reads_as_written() {
        let written = "We went to the game.\n\n## At the game[^cx-1]\n\nYou watched the match at ⟦AT&T Stadium⟧ under the lights.[^ev-1]\n\n[^cx-1]: 7:00 PM–10:00 PM\n[^ev-1]: Location · 7:10 PM\n";
        let export = virtues_document::to_markdown(&virtues_document::parse_own_article_markdown(written).nodes);
        assert!(export.contains("⟦AT\\&T Stadium⟧"), "{export}");
        assert!(!page_words(&export).contains('\\'), "{}", page_words(&export));
        let facts = PageFacts::read(&export, Vec::new());
        let stadium = seen("AT&T Stadium", "place", "AT&T Stadium at night under bright lights, the stands far off.", "A night game at AT&T Stadium.");
        assert_eq!(check(&stadium, &facts).expect("passes").caption, "A night game at ⟦AT&T Stadium⟧.");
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

        let lunch = seen("Lunch with Nick at Salt & the Sea", "place", "A busy dining room at noon.", "Lunch at Salt & the Sea.");
        assert_eq!(check(&lunch, &facts()), Err("the subject names a person"));
    }

    #[test]
    fn a_name_in_the_scene_is_refused() {
        let steps = Seen { scene: "Nick and a friend on the steps of St. Oriel's Cathedral in the rain.".into(), ..cathedral("A wet morning.") };
        assert_eq!(check(&steps, &facts()), Err("the scene or caption names a person"));
        assert_eq!(check(&cathedral("David Okafor at the cathedral."), &facts()), Err("the scene or caption names a person"));
    }

    #[test]
    fn a_first_name_inside_the_place_is_not_a_person() {
        // Someone the owner knows is called Oriel; the cathedral is still a place.
        assert!(check(&cathedral("Rain at St. Oriel's Cathedral."), &facts()).is_ok());
        // Someone's own place is refused.
        let flat = seen("Nick's flat", "place", "A flat by a river at noon.", "Home.");
        assert_eq!(check(&flat, &facts()), Err("the subject names a person"));
    }

    #[test]
    fn the_painter_hears_the_scene_then_the_subject_then_the_mood() {
        let prompt = paint_prompt("a lemon tart", "A lemon tart on a blue plate.", None, None);
        let at = |s: &str| prompt.find(s).unwrap_or_else(|| panic!("{s} in {prompt}"));
        assert!(at("A lemon tart on a blue plate.") < at("It is a picture of a lemon tart.") && at("It is a picture of a lemon tart.") < at(MOOD));
    }

    #[test]
    fn a_long_caption_is_refused() {
        let long = "word ".repeat(CAPTION_MAX_WORDS + 1);
        assert_eq!(check(&cathedral(&long), &facts()), Err("the caption is empty or too long"));
    }

    #[test]
    fn a_veiled_phrase_other_than_the_subject_is_refused() {
        let talk = cathedral("A morning of talk about his lost wallet.");
        assert_eq!(check(&talk, &facts()), Err("the scene or caption names something the page veils"));
    }

    #[test]
    fn a_home_or_a_medical_place_is_refused() {
        let clinic = seen("the clinic", "place", "A brick clinic at noon.", "the clinic / noon");
        assert_eq!(check(&clinic, &facts()), Err("the subject is a home or a medical place"));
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
    fn a_recent_covers_subject_is_not_painted_again() {
        let card = |caption: &str, subject: Option<&str>| Recent { caption: caption.into(), subject: subject.map(str::to_string) };
        let again = Some("that subject was on a cover in the last month");
        let subject = "St. Oriel's Cathedral";
        // By its caption, for a cover painted before the day kept its subject,
        // and by its subject whatever the caption calls it.
        assert_eq!(stale(subject, &[card("the park / a walk", None), card("The dome of St. Oriel's Cathedral.", None)]), again);
        assert_eq!(stale(subject, &[card("the dome / a wet morning", Some("St. Oriel's Cathedral"))]), again);
        // Another place the day before is no repeat, and two dishes are two subjects.
        assert_eq!(stale(subject, &[card("ashgrove museum / a first visit", Some("the Ashgrove Museum"))]), None);
        assert_eq!(stale("an apple tart", &[card("plum cake / a bake", Some("a plum cake"))]), None);
    }

    #[test]
    fn a_scouts_subject_keeps_the_rules_about_what_no_cover_shows() {
        let raw = |subject: &str, kind: &str| Seen { subject: subject.into(), kind: kind.into(), look: "as it is".into(), ..Default::default() };
        let kept = clean_seen(&[
            raw("the chess set.", "object"),
            raw("The Chess Set", "object"),
            raw("a bottle of wine", "dish"),
            raw("the living room", "place"),
            raw("a red kite", "toy"),
            raw("a laptop and a mug", "work"),
            raw("", "dish"),
            raw("the dog", "pet"),
        ]);
        let subjects: Vec<&str> = kept.iter().map(|s| s.subject.as_str()).collect();
        assert_eq!(subjects, vec!["the chess set", "the dog"], "one of each, a known kind, no drink, no home and no desk");
        let timed = clean_seen(&[Seen { time: "07:05".into(), ..raw("a lemon tart", "dish") }, Seen { time: "late".into(), ..raw("the dog", "pet") }]);
        assert_eq!((timed[0].time.as_str(), timed[1].time.as_str()), ("07:05", ""), "a time is kept only when it reads as one");

        // A subject that is one of the day's people, or a hard matter the
        // page veils, is not painted, and neither is a label naming someone.
        let f = facts();
        assert_eq!(check(&seen("Nick", "pet", "A dog.", "nick / a walk"), &f), Err("the subject names a person"));
        let wallet = seen("his lost wallet", "object", "A brown wallet.", "the wallet / a long day");
        assert_eq!(check(&wallet, &f), Err("the thing is something the page veils"));
        let dog = seen("the dog", "pet", "A small brown dog, sitting.", "the dog / a morning walk");
        assert_eq!(check(&dog, &f).expect("passes").kind, "pet");
        let named = Seen { caption: "the dog / a walk with Nick".into(), ..dog.clone() };
        assert_eq!(check(&named, &f), Err("the scene or caption names a person"));
        // Its time reaches the painter's light.
        let timed = Seen { time: "18:40".into(), ..dog };
        assert_eq!(check(&timed, &f).expect("passes").time, NaiveTime::from_hms_opt(18, 40, 0));
    }

    fn rufus() -> Known {
        Known { subject_type: "person", id: "person_r".into(), names: vec!["Rufus".into()] }
    }

    fn museum() -> Known {
        Known { subject_type: "place", id: "place_a".into(), names: vec!["Ashgrove Museum".into(), "the Ashgrove".into()] }
    }

    #[test]
    fn an_animal_the_page_links_like_a_person_may_be_painted() {
        let page = "You walked [⟦Rufus⟧](/person/person_r) with [⟦Nick⟧](/person/person_n) along the river.";
        let people = vec!["Nick".to_string()];
        let f = PageFacts::read(page, people.clone());
        assert!(f.names.iter().any(|n| n == "Rufus"), "the page links an animal as it links a person");
        let dog = seen("Rufus", "pet", "Rufus, a dog, lying on a wooden porch beside a water bowl.", "rufus / a long walk");
        assert_eq!(check(&dog, &f), Err("the subject names a person"));

        let f = f.without_animals(&[rufus()], &people);
        assert!(!f.names.iter().any(|n| n == "Rufus") && f.names.iter().any(|n| n == "Nick"));
        let c = check(&dog, &f).expect("an animal passes");
        assert!(c.caption.contains("⟦rufus⟧"), "veiled as the page veils it: {}", c.caption);
        let named = Seen { caption: "rufus / a walk with Nick".into(), ..dog };
        assert_eq!(check(&named, &f), Err("the scene or caption names a person"), "the people with it are still people");

        // A person of the day who shares the name stays a person.
        let both = vec!["Nick".to_string(), "Rufus".to_string()];
        assert!(PageFacts::read(page, both.clone()).without_animals(&[rufus()], &both).names.iter().any(|n| n == "Rufus"));
    }

    #[test]
    fn an_animal_is_found_by_its_name_in_the_subject() {
        let animals = [rufus()];
        assert_eq!(known_in("Rufus on the porch", &animals), Some(&animals[0]));
        assert_eq!(known_in("rufus", &animals), Some(&animals[0]));
        assert_eq!(known_in("a rufous fox", &animals), None, "not inside a longer word");
        assert_eq!(known_in("the dog", &animals), None);
        let places = [museum()];
        assert_eq!(known_in("the Ashgrove Museum", &places), Some(&places[0]));
        assert_eq!(known_in("the ashgrove", &places), Some(&places[0]), "by an alias");
        assert_eq!(known_in("Ashgrove Park", &places), None);
    }

    #[test]
    fn the_likeness_is_one_line_naming_no_one() {
        let f = facts();
        assert_eq!(read_likeness("A cream goldendoodle with a curly coat.", &rufus(), &f).as_deref(), Some("A cream goldendoodle with a curly coat"));
        assert_eq!(read_likeness("Rufus is a cream goldendoodle.", &rufus(), &f).as_deref(), Some("it is a cream goldendoodle"), "the painter is not told its name");
        assert_eq!(read_likeness(" none ", &rufus(), &f), None);
        assert_eq!(read_likeness("A cream goldendoodle that sleeps on Nick's bed.", &rufus(), &f), None, "a person's name never reaches the painter");
        assert_eq!(read_likeness(&"curly ".repeat(LOOK_MAX_WORDS + 1), &rufus(), &f), None);

        let place = read_likeness("The Ashgrove Museum is a long sandstone building with a green copper dome.", &museum(), &f);
        assert_eq!(place.as_deref(), Some("it is a long sandstone building with a green copper dome"));
        assert!(likeness_prompt("place").contains("about a place") && likeness_prompt("person").contains("about an animal"));

        let prompt = paint_prompt("Rufus", "Rufus lying on a wooden porch.", Some("a cream goldendoodle with a curly coat"), Some("in the morning"));
        assert!(prompt.contains("It is a picture of Rufus. How it looks: a cream goldendoodle with a curly coat. The light: in the morning."), "{prompt}");
    }

    /// The day's names leave out its animals, which the cover reads apart.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn the_days_names_leave_its_animals_out(pool: PgPool) {
        sqlx::query("INSERT INTO wiki_people (id, name, is_animal) VALUES ('person_r', 'Rufus', true), ('person_n', 'Nick Halden', false)")
            .execute(&pool)
            .await
            .unwrap();
        let md = "You walked [⟦Rufus⟧](/person/person_r) with [⟦Nick⟧](/person/person_n).";
        let names = day_names(&pool, a_day(), md).await.unwrap();
        assert!(names.contains(&"Nick Halden".to_string()) && names.contains(&"Nick".to_string()), "{names:?}");
        assert!(!names.contains(&"Rufus".to_string()), "{names:?}");
        assert_eq!(animals(&pool).await.unwrap(), vec![rufus()]);

        // Only a place with an article has a likeness to read.
        sqlx::query("INSERT INTO wiki_places (id, name) VALUES ('place_a', 'Ashgrove Museum'), ('place_b', 'Lindell Park')")
            .execute(&pool)
            .await
            .unwrap();
        crate::api::wiki_articles::create_article(&pool, "place", "place_a", "Ashgrove Museum", "A long sandstone building.")
            .await
            .unwrap();
        let found = places(&pool).await.unwrap();
        assert_eq!(found.iter().map(|k| (k.subject_type, k.id.as_str())).collect::<Vec<_>>(), vec![("place", "place_a")]);
        let (facts, _) = day_facts(&pool, a_day(), md).await.unwrap();
        assert!(!facts.names.contains(&"Rufus".to_string()) && facts.names.contains(&"Nick".to_string()), "{:?}", facts.names);
    }

    /// A day for the tests that need one.
    fn a_day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 11, 8).unwrap()
    }

    #[tokio::test]
    async fn the_first_subject_that_passes_is_painted() {
        let f = facts();
        let recent = vec![Recent { caption: "lemon tart / a sunday".into(), subject: Some("a lemon tart".into()) }];
        let subjects = vec![
            seen("Nick", "pet", "A dog.", "nick / a walk"),
            seen("a lemon tart", "dish", "A lemon tart on a blue plate.", "lemon tart / again"),
            seen("a red kite", "object", "", ""),
            seen("the dog", "pet", "A small brown dog.", "the dog / a walk"),
        ];
        let mut written = Vec::new();
        let write = |subject: String| {
            written.push(subject);
            async { Ok::<_, Error>(Some(Words { scene: "A red kite high over a river.".into(), caption: "a red kite / a windy noon".into() })) }
        };
        let c = first_subject(a_day(), &f, &subjects, &recent, write).await.unwrap().expect("painted");
        assert_eq!((c.subject.as_str(), c.caption.as_str()), ("a red kite", "a red kite / a windy noon"));
        assert_eq!(written, vec!["a red kite"], "a person and a recent subject are passed over without a call");
    }

    #[tokio::test]
    async fn a_day_with_no_subject_that_passes_has_nothing_to_paint() {
        let f = facts();
        let unread = |_: String| async { Ok::<_, Error>(None) };
        assert_eq!(first_subject(a_day(), &f, &[], &[], unread).await.unwrap(), None);
        let kite = [seen("a red kite", "object", "", "")];
        assert_eq!(first_subject(a_day(), &f, &kite, &[], unread).await.unwrap(), None, "words that do not read paint nothing");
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
    fn the_words_are_written_from_the_pages_words_and_section_times() {
        let p = page_words(PAGE);
        assert!(p.starts_with("You went to St. Oriel's Cathedral with Nick, then lunch."), "{p}");
        assert!(p.contains("## Morning at the cathedral\n(10:00 AM–12:00 PM)\n"), "{p}");
        assert!(!p.contains("[^") && !p.contains("figure") && !p.contains("What a dome") && !p.contains('⟦') && !p.contains("/person/"), "{p}");
        assert!(p.ends_with("You walked back along the river."), "{p}");
    }

    #[test]
    fn the_words_read_through_fences() {
        let raw = "```json\n{\"scene\": \"x\", \"caption\": \"y\"}\n```";
        assert_eq!(parse_words(raw), Some(Words { scene: "x".into(), caption: "y".into() }));
        assert_eq!(parse_words("no"), None);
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

        let lit = paint_prompt("a plum cake", "A round plum cake on a white plate.", None, light_from(3, None).as_deref());
        assert!(lit.contains("It is a picture of a plum cake. The light: an overcast day, soft even light, a pale grey sky. It should feel"), "{lit}");
        let unlit = paint_prompt("a plum cake", "A round plum cake on a white plate.", None, None);
        assert!(!unlit.contains("The light:") && unlit.contains("a plum cake. It should feel"), "{unlit}");
        // The subject's time joins the weather.
        let at = |h| NaiveTime::from_hms_opt(h, 30, 0);
        assert_eq!(light_at(light_from(3, None), at(18)).as_deref(), Some("an overcast day, soft even light, a pale grey sky, in the evening"));
        assert_eq!(light_at(None, at(9)).as_deref(), Some("in the morning"));
        assert_eq!(light_at(light_from(3, None), None), light_from(3, None));
        assert_eq!(light_at(None, None), None);
        assert_eq!(part_of_day(NaiveTime::from_hms_opt(2, 0, 0).unwrap()), "at night");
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

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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

    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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

        // The covers of the days before, newest first, so a subject is not
        // painted again. A cover painted before the day kept its subject has
        // only its caption.
        let card = |subject: Option<&str>| Recent { caption: "A grey sky over a quiet day.".into(), subject: subject.map(str::to_string) };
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

    #[test]
    fn a_hard_phrase_does_not_read_as_a_name() {
        for name in ["St. Oriel's Cathedral", "the Blue Heron", "Salt & the Sea", "National Museum of Ireland", "O’Connell Street", "Pier 39"] {
            assert!(reads_as_name(name), "{name}");
        }
        for phrase in ["his lost wallet", "the clinic", "Her divorce", "the", "a hard talk about money"] {
            assert!(!reads_as_name(phrase), "{phrase}");
        }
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
        let clear = seen("St. Oriel's Cathedral", "place", scene, "St. Oriel's Cathedral on a clear morning.");
        assert!(check(&clear, &f).is_ok());
        let named = Seen { caption: "St. Oriel's Cathedral in Tallinn.".into(), ..clear };
        assert_eq!(check(&named, &f).expect("passes").caption, "⟦St. Oriel's Cathedral⟧ in ⟦Tallinn⟧.");
    }

    /// A cover set into a day page that holds blocks is one new block: every
    /// block already there keeps its id, and the figure lands after the
    /// Abstract.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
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
