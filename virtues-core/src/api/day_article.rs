//! The day's article, written from the day itself.
//!
//! The narrator used to read the segmenter's event summaries: transcript →
//! five-minute summary → a capped session rollup → a one-to-three sentence
//! event summary. Four lossy hops, each told to be factual, so each removed
//! what made the day matter, and the article described the machine ("desk,
//! apps, messages") instead of the day.
//!
//! Significance is the model's judgment, not a rubric computed here. What this
//! module owns is the shape of what the writer reads and the checks on what it
//! writes:
//!
//! 1. **Assemble** the day: full transcripts (silence dropped) grouped into
//!    conversations, messages by thread, the owner's own words, their chats
//!    and page edits, the day's people as the wiki knows them, their narrative
//!    identity, the pages for the days before, what earlier pages say about
//!    this day's people (`day_memory`), and the day's timeline.
//! 2. **Scout** on the Lite slot: read all of it and choose the page's size,
//!    the day's shape, its lede, and the moments worth keeping, each named by
//!    where it is in the record. Code attaches those chunks and messages word
//!    for word. A day with no recorded conversation gets a short page: the
//!    Abstract and one paragraph. The prompts for this step and the next are
//!    in the day summary skill's folder (`skills/day-summary-eod/references`).
//! 3. **Write** on the Standard slot from that brief. Every sentence ends with
//!    the time of the evidence it rests on.
//! 4. **Check** each sentence of a full page on the Lite slot against exactly
//!    that evidence (plus the rest of its conversation). Unsupported sentences
//!    are deleted, never repaired: repair and strictness turned pages into
//!    inventories. A short page skips this call and keeps each sentence that
//!    cites a time the record holds.
//! 5. **Names**: a person named on the page must be in the day's people or in
//!    the day's record, or the sentence goes.
//! 6. **Figures**: the writer may end with one quote or exchange from a light
//!    moment; code keeps it only if the record holds it word for word, or as
//!    messages in a row from one thread. It is a fenced `figure` block at the
//!    end of the section that holds its time. The page carries no route
//!    figure: the day page draws the day's map under its day line.
//! 7. **Render** markdown: the Abstract first, sections after, evidence as
//!    footnotes that close the sentence they support (`[^ev-N]`, opened in a
//!    card when the sentence is clicked), section time spans as context
//!    footnotes the page draws in its margin (`[^cx-N]`).
//!
//! The record of why, and what the spike measured, is
//! `agents/plan/day-article-plan.md`.

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Tz;
use sqlx::{PgPool, Row};

use crate::error::Result;
use crate::virtues_api::request::Thinking;
use virtues_registry::models::ModelSlot;

/// A transcript chunk shorter than this is a cough or a word; it carries no day.
const MIN_CHUNK_CHARS: usize = 40;
/// A silence in the recording longer than this is worth telling the scout, so
/// the day's shape says where the record goes quiet.
const GAP_MINUTES: i64 = 30;
/// A group conversation where the owner sent fewer than this is shown as a count, not
/// as its chatter.
const LURK_THRESHOLD: usize = 3;
/// Message bodies are cut here; the writer needs what a message was about.
const MESSAGE_CHARS: usize = 280;
/// A timeline line's summary is cut here: it says where and when, the
/// transcripts say what.
const TIMELINE_SUMMARY_CHARS: usize = 220;
/// The moments the writer gets, and the passages each carries. Beyond these
/// the brief is the whole day again, which is what the scout is for.
const MAX_MOMENTS: usize = 10;
const MAX_PASSAGES: usize = 6;
/// Three previous pages carry a thread forward; more is prompt weight.
const RECENT_PAGES: i64 = 3;

/// The `app_ai_calls.feature` of each model call [`write_day`] makes.
const SCOUT_FEATURE: &str = "day_article_scout";
const WRITER_FEATURE: &str = "day_article";
/// One call per batch of sentences, so a page can record several.
const CHECK_FEATURE: &str = "day_article_check";
/// One call per page whose sections changed after the check.
const TITLE_FEATURE: &str = "day_article_titles";

/// Every `app_ai_calls.feature` that writing a day's page records. What a set
/// of pages cost the wallet is the sum of `cost_micros` over these on
/// `route = 'wallet'`; a BYO row records tokens and no price.
pub const AI_FEATURES: [&str; 4] = [SCOUT_FEATURE, WRITER_FEATURE, CHECK_FEATURE, TITLE_FEATURE];

// ── What the writer reads ───────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct Chunk {
    pub id: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub hm: String,
    pub text: String,
    /// For a whole meeting from a meeting tool: its title and the tool, as
    /// the writer reads them ("Quarterly planning, from Fathom"). `None` for
    /// a chunk of this server's own audio.
    pub meeting: Option<String>,
    /// The audio session holding this chunk (`sessionize::audio`): chunks of
    /// one session are one conversation. `None` for a meeting.
    pub session: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Msg {
    pub id: String,
    /// Its thread, so an exchange set as a figure is proven to be one conversation.
    pub thread: String,
    pub hm: String,
    pub who: String,
    pub body: String,
    pub from_me: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Person {
    pub id: String,
    pub name: String,
}

pub(crate) struct DayInput {
    pub user_prompt: String,
    pub chunks: Vec<Chunk>,
    pub messages: Vec<Msg>,
    pub people: Vec<Person>,
    /// What the writer reads besides the brief: the date, who "you" is, their
    /// identity, the day's people, the pages just before, and what earlier
    /// pages say.
    pub writer_context: String,
    /// The owner's names (full name first), so the check knows who "you" is.
    pub owner: Vec<String>,
    /// Who each message thread is with, by thread id, so the check can tell
    /// who a message was written to.
    pub thread_with: HashMap<String, String>,
}

impl DayInput {
    /// Enough of the day to write about: a real conversation, or the owner
    /// writing to someone. Below this the page would be padding.
    pub fn has_substance(&self) -> bool {
        self.has_conversation() || self.messages.iter().filter(|m| m.from_me).count() >= 3
    }

    /// A recorded conversation long enough to write a scene from. Without one
    /// the day is its messages, and a page of messages is a short page.
    pub fn has_conversation(&self) -> bool {
        self.chunks.iter().any(|c| c.text.len() >= 400)
    }
}

/// Drop emoji and decoration from a display name ("Nick 🌷" → "Nick").
pub(crate) fn clean_name(s: &str) -> String {
    let kept: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '.' | ' ') { c } else { ' ' })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A sender's name that is a name, cleaned, or None for an address or a phone
/// number: what a prompt may say about who wrote something.
pub(crate) fn name_to_send(raw: &str) -> Option<String> {
    if raw.contains('@') || !raw.chars().any(char::is_alphabetic) {
        return None;
    }
    let name = clean_name(raw);
    (!name.is_empty()).then_some(name)
}

fn hm(t: &DateTime<Utc>, tz: Option<&Tz>) -> String {
    match tz {
        Some(z) => t.with_timezone(z).format("%H:%M").to_string(),
        None => t.format("%H:%M").to_string(),
    }
}

fn cut(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// Reactions ("Loved an image") are acknowledgements, not words.
fn is_reaction(body: &str) -> bool {
    const VERBS: [&str; 6] = ["Loved ", "Liked ", "Emphasized ", "Laughed at ", "Disliked ", "Questioned "];
    VERBS.iter().any(|v| body.starts_with(v))
}

/// "[Photo][Photo][Photo]" → "[3 photos]".
fn fold_photos(body: &str) -> String {
    let n = body.matches("[Photo]").count();
    if n < 2 {
        return body.to_string();
    }
    let rest = body.replace("[Photo]", "");
    format!("{}[{n} photos]", rest.trim_end())
}

/// Assemble everything the writer reads for one day.
pub(crate) async fn assemble(
    pool: &PgPool,
    date: NaiveDate,
    tz: Option<&Tz>,
    start: &str,
    end: &str,
) -> Result<DayInput> {
    // The owner, so they are not listed as someone in their own day.
    let self_id: Option<String> =
        sqlx::query_scalar("SELECT self_person_id FROM app_user_profile LIMIT 1")
            .fetch_optional(pool)
            .await?
            .flatten();

    // ── transcripts ──
    let rows = sqlx::query(
        "SELECT id, text, started_at, COALESCE(ended_at, started_at + interval '5 minutes') AS ended_at, \
                source_table, source_provider, title \
         FROM data_communication_transcription \
         WHERE started_at >= $1::timestamptz AND started_at < $2::timestamptz \
         ORDER BY started_at",
    )
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    let mut recorded: Vec<(DateTime<Utc>, DateTime<Utc>)> = Vec::new();
    let mut chunks = Vec::new();
    for r in &rows {
        let s: DateTime<Utc> = r.try_get("started_at")?;
        let e: DateTime<Utc> = r.try_get("ended_at")?;
        let meeting = if r.try_get::<String, _>("source_table")? == crate::transcript::MEETING_TABLE {
            Some(meeting_name(r.try_get("title")?, &r.try_get::<String, _>("source_provider")?))
        } else {
            // Only this server's own audio says when nothing was recorded.
            recorded.push((s, e));
            None
        };
        let text: String = r.try_get("text")?;
        let text = crate::transcript::flatten_speaker_tags(text.trim()).into_owned();
        if text.chars().count() < MIN_CHUNK_CHARS {
            continue; // silence: counted as coverage above, carries no words
        }
        chunks.push(Chunk { id: r.try_get("id")?, start: s, end: e, hm: hm(&s, tz), text, meeting, session: None });
    }
    // Which conversation each chunk of this server's audio is in: the audio
    // session whose span holds its start.
    let spans: Vec<(String, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, started_at, ended_at FROM data_audio_session \
         WHERE started_at < $2::timestamptz AND ended_at > $1::timestamptz ORDER BY started_at",
    )
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    for c in chunks.iter_mut().filter(|c| c.meeting.is_none()) {
        c.session = spans.iter().find(|(_, s, e)| *s <= c.start && c.start <= *e).map(|(id, _, _)| id.clone());
    }

    // ── who "you" is ──
    let owner = match &self_id {
        Some(id) => owner_names(pool, id).await?,
        None => Vec::new(),
    };

    // ── people ──
    let people_rows = sqlx::query(
        "SELECT p.id, p.name, p.metadata->'ios_relations' AS relations, \
                (SELECT left(pg.content, 900) FROM wiki_articles a JOIN app_pages pg ON pg.id = a.page_id \
                  WHERE a.subject_type = 'person' AND a.subject_id = p.id AND pg.deleted_at IS NULL) AS article \
         FROM wiki_people p \
         WHERE p.id IN (SELECT DISTINCT entity_id FROM wiki_refs \
                        WHERE entity_type = 'person' AND role IS DISTINCT FROM 'about' \
                          AND occurred_at >= $1::timestamptz AND occurred_at < $2::timestamptz) \
           AND (p.handles <> '[]'::jsonb OR EXISTS (SELECT 1 FROM wiki_articles a \
                 WHERE a.subject_type = 'person' AND a.subject_id = p.id)) \
         ORDER BY p.name",
    )
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    let mut people = Vec::new();
    let mut people_block = String::new();
    for r in &people_rows {
        let id: String = r.try_get("id")?;
        if Some(&id) == self_id.as_ref() {
            continue;
        }
        let name = clean_name(&r.try_get::<String, _>("name")?);
        // A second person row under the owner's own name is the owner, made
        // again by resolution. Listed here, the writer reads it as someone
        // else in the day and writes "you and <the owner>".
        if name.is_empty() || is_owner_name(&name, &owner) {
            continue;
        }
        people_block.push_str(&format!("- {name} (href: /person/{id})"));
        if let Some(rel) = r.try_get::<Option<serde_json::Value>, _>("relations")? {
            people_block.push_str(&format!("; related names on their contact card: {rel}"));
        }
        if let Some(a) = r.try_get::<Option<String>, _>("article")? {
            if !a.trim().is_empty() {
                people_block.push_str(&format!("\n  From their wiki page: {}", cut(&a, 900)));
            }
        }
        people_block.push('\n');
        people.push(Person { id, name });
    }

    // ── messages, by thread ──
    let rows = sqlx::query(
        "SELECT DISTINCT ON (m.id) m.id, m.conversation_id, m.body, m.occurred_at, m.from_name, m.from_identifier, \
                m.is_group_message, COALESCE((m.metadata->>'is_from_me')::boolean, false) AS from_me, \
                pe.name AS resolved_name \
         FROM data_communication_message m \
         LEFT JOIN wiki_refs er ON er.source_table = 'data_communication_message' AND er.source_id = m.id \
              AND er.entity_type = 'person' AND er.role = 'sender' \
         LEFT JOIN wiki_people pe ON pe.id = er.entity_id \
         WHERE m.occurred_at >= $1::timestamptz AND m.occurred_at < $2::timestamptz \
         ORDER BY m.id, (pe.name IS NULL)",
    )
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    let participants: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT m.conversation_id, p.name FROM data_communication_message m \
         JOIN wiki_refs r ON r.source_table = 'data_communication_message' AND r.source_id = m.id AND r.entity_type = 'person' \
         JOIN wiki_people p ON p.id = r.entity_id \
         WHERE m.occurred_at >= $1::timestamptz AND m.occurred_at < $2::timestamptz AND m.conversation_id IS NOT NULL \
           AND ($3::text IS NULL OR p.id <> $3)",
    )
    .bind(start)
    .bind(end)
    .bind(self_id.as_deref())
    .fetch_all(pool)
    .await?;
    let mut thread_names: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (t, n) in participants {
        let n = clean_name(&n);
        if !is_owner_name(&n, &owner) {
            thread_names.entry(t).or_default().insert(n);
        }
    }

    struct Raw {
        id: String,
        thread: String,
        at: DateTime<Utc>,
        who: String,
        body: String,
        from_me: bool,
        group: bool,
    }
    let mut raws = Vec::new();
    for r in &rows {
        let from_me: bool = r.try_get("from_me")?;
        let who = if from_me {
            "you".to_string()
        } else {
            let resolved: Option<String> = r.try_get("resolved_name")?;
            let from_name: Option<String> = r.try_get("from_name")?;
            let ident: String = r.try_get("from_identifier")?;
            clean_name(&resolved.or(from_name).unwrap_or(ident))
        };
        raws.push(Raw {
            id: r.try_get("id")?,
            thread: r.try_get::<Option<String>, _>("conversation_id")?.unwrap_or_default(),
            at: r.try_get("occurred_at")?,
            who,
            body: r.try_get::<Option<String>, _>("body")?.unwrap_or_default(),
            from_me,
            group: r.try_get("is_group_message")?,
        });
    }
    raws.sort_by_key(|m| m.at);

    let mut by_thread: Vec<(String, Vec<&Raw>)> = Vec::new();
    for m in &raws {
        match by_thread.iter_mut().find(|(t, _)| *t == m.thread) {
            Some((_, v)) => v.push(m),
            None => by_thread.push((m.thread.clone(), vec![m])),
        }
    }
    let mut messages = Vec::new();
    let mut thread_with: HashMap<String, String> = HashMap::new();
    let mut threads_block = String::new();
    let mut your_words = String::new();
    let mut automated = 0usize;
    for (thread, ms) in &by_thread {
        let names: Vec<String> = thread_names.get(thread).map(|s| s.iter().cloned().collect()).unwrap_or_default();
        if names.is_empty() && ms.iter().all(|m| !m.from_me) {
            automated += ms.len(); // codes, notices, a number nobody knows
            continue;
        }
        let group = ms.iter().any(|m| m.group) || names.len() > 1;
        if !names.is_empty() {
            thread_with.insert(thread.clone(), names.join(", "));
        }
        let mut reactions = 0usize;
        let mut lines = Vec::new();
        for m in ms {
            if is_reaction(&m.body) {
                reactions += 1;
                continue;
            }
            let body = cut(&fold_photos(&m.body), MESSAGE_CHARS);
            let t = hm(&m.at, tz);
            if m.from_me {
                your_words.push_str(&format!("[msg {t}] to {}: {body}\n", if names.is_empty() { "unknown".into() } else { names.join(", ") }));
            }
            messages.push(Msg {
                id: m.id.clone(),
                thread: thread.clone(),
                hm: t.clone(),
                who: m.who.clone(),
                body: body.clone(),
                from_me: m.from_me,
            });
            lines.push((t, m.who.clone(), body, m.from_me));
        }
        let sent = lines.iter().filter(|l| l.3).count();
        let with = if names.is_empty() { "unknown".to_string() } else { names.join(", ") };
        threads_block.push_str(&format!(
            "### {} with {with}: {} messages, you sent {sent}{}",
            if group { "Group" } else { "1:1" },
            ms.len(),
            if reactions > 0 { format!(", {reactions} reactions") } else { String::new() }
        ));
        if group && sent < LURK_THRESHOLD {
            // A group the owner barely spoke in: its size and their part, not its chatter.
            threads_block.push_str(" (you mostly read; only your messages shown)\n");
            for (t, w, b, me) in &lines {
                if *me {
                    threads_block.push_str(&format!("[msg {t}] {w}: {b}\n"));
                }
            }
        } else {
            threads_block.push('\n');
            for (t, w, b, _) in &lines {
                threads_block.push_str(&format!("[msg {t}] {w}: {b}\n"));
            }
        }
        threads_block.push('\n');
    }

    // ── the owner's chats with Virtues, and pages they edited ──
    let chat_rows = sqlx::query(
        "SELECT c.title, c.created_at, \
                (SELECT string_agg(left(m.content, 300), ' / ' ORDER BY m.sequence_num) FROM \
                   (SELECT content, sequence_num FROM app_chat_messages WHERE chat_id = c.id AND role = 'user' \
                    ORDER BY sequence_num LIMIT 3) m) AS asked \
         FROM app_chats c \
         WHERE c.created_at >= $1::timestamptz AND c.created_at < $2::timestamptz AND c.deleted_at IS NULL \
         ORDER BY c.created_at LIMIT 12",
    )
    .bind(start)
    .bind(end)
    .fetch_all(pool)
    .await?;
    let mut chats_block = String::new();
    for r in &chat_rows {
        let at: DateTime<Utc> = r.try_get("created_at")?;
        let title: Option<String> = r.try_get("title")?;
        let asked: Option<String> = r.try_get("asked")?;
        chats_block.push_str(&format!(
            "[chat {}] \"{}\": {}\n",
            hm(&at, tz),
            title.unwrap_or_else(|| "untitled".into()),
            cut(&asked.unwrap_or_default(), 600)
        ));
    }

    // ── the days before ──
    let recent: Vec<(NaiveDate, String)> = sqlx::query_as(
        "SELECT d.date, pg.content FROM wiki_days d \
         JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = d.id \
         JOIN app_pages pg ON pg.id = a.page_id \
         WHERE d.date < $1 AND d.date >= $1 - 7 AND pg.content <> '' AND pg.deleted_at IS NULL \
         ORDER BY d.date DESC LIMIT $2",
    )
    .bind(date)
    .bind(RECENT_PAGES)
    .fetch_all(pool)
    .await?;
    let recent_block: String = recent
        .iter()
        .map(|(d, c)| format!("#### {}\n{}\n", d.format("%A, %B %-d"), earlier_page(c)))
        .collect();

    // ── what the record already says about these people, and the weeks before ──
    let ids: Vec<String> = people.iter().map(|p| p.id.clone()).collect();
    let in_full: Vec<NaiveDate> = recent.iter().map(|(d, _)| *d).collect();
    let earlier = crate::api::day_memory::for_writer(pool, &ids, date, start, end, &in_full).await?;

    // ── what the record does not hold ──
    let gaps_text = gaps(&recorded, tz);

    // ── identity ──
    let identity = crate::api::wiki::get_narrative_identity(pool).await?.content;

    // ── the timeline: where the day went, as segmentation cut it ──
    let events: Vec<(DateTime<Utc>, DateTime<Utc>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT e.started_at, e.ended_at, COALESCE(e.user_label, e.auto_label), e.event_summary \
         FROM wiki_events e JOIN wiki_days d ON d.id = e.day_id \
         WHERE d.date = $1 ORDER BY e.started_at, e.id",
    )
    .bind(date)
    .fetch_all(pool)
    .await?;
    let timeline: String = events
        .iter()
        .map(|(s, e, label, summary)| {
            format!(
                "[{}–{}] {}{}\n",
                hm(s, tz),
                hm(e, tz),
                label.as_deref().unwrap_or("Unknown"),
                summary.as_deref().map(|x| format!(": {}", cut(x, TIMELINE_SUMMARY_CHARS))).unwrap_or_default()
            )
        })
        .collect();

    // ── what the writer reads besides the brief ──
    let mut w = format!("# {}\n\n", date.format("%A, %B %-d, %Y"));
    w.push_str(&you_block(&owner));
    if !identity.trim().is_empty() {
        w.push_str(&format!("<identity>\n{}\n</identity>\n\n", identity.trim()));
    }
    w.push_str(&format!("<people>\n{people_block}</people>\n\n"));
    if !recent_block.is_empty() {
        w.push_str(&format!("<recent_days>\nThe pages for the days just before, newest first.\n{recent_block}</recent_days>\n\n"));
    }
    if !earlier.is_empty() {
        w.push_str(&format!("<earlier>\nWhat their earlier days' pages already say, by each page's opening paragraph: the people this day was most with and the days that link them, then the rest of the last two weeks. Read this day against it.\n{earlier}</earlier>\n\n"));
    }

    // ── what the scout reads: all of that, and the whole day ──
    let mut p = w.clone();
    if !timeline.is_empty() {
        p.push_str(&format!("<timeline>\nMachine-written; use it for where and when, not for what mattered.\n{timeline}</timeline>\n\n"));
    }
    p.push_str(&format!("<gaps>\n{gaps_text}</gaps>\n\n"));
    p.push_str(&format!("<your_words>\nEverything you wrote to anyone this day.\n{your_words}</your_words>\n\n"));
    if !chats_block.is_empty() {
        p.push_str(&format!("<your_chats>\nWhat you asked Virtues this day.\n{chats_block}</your_chats>\n\n"));
    }
    p.push_str("<transcripts>\n");
    p.push_str(&conversations_block(&chunks));
    p.push_str("</transcripts>\n\n");
    p.push_str(&format!("<messages>\n{threads_block}</messages>\n"));
    if automated > 0 {
        p.push_str(&format!("\n({automated} automated texts left out.)\n"));
    }

    Ok(DayInput { user_prompt: p, writer_context: w, chunks, messages, people, owner, thread_with })
}

/// Whether a person's name is the owner's full name, whatever its case.
pub(crate) fn is_owner_name(name: &str, owner: &[String]) -> bool {
    owner.first().is_some_and(|full| full.eq_ignore_ascii_case(name.trim()))
}

/// The owner's name in a sentence, where the page only ever says "you": the
/// writer took a voice saying the owner's name for another person in the
/// room. The full name always counts. The first name and the aliases count
/// as whole words, unless someone else in the day has that name too.
fn names_owner(sentence: &str, input: &DayInput) -> Option<String> {
    let Some(full) = input.owner.first() else { return None };
    let plain: String = sentence.chars().filter(|c| !matches!(c, '⟦' | '⟧')).collect();
    if plain.contains(full.as_str()) {
        return Some(full.clone());
    }
    let word = regex::Regex::new(r"[\w'’\-]+").expect("static regex");
    let shared = |n: &str| input.people.iter().any(|p| word.find_iter(&p.name).any(|w| w.as_str().eq_ignore_ascii_case(n)));
    input.owner[1..]
        .iter()
        .filter(|n| !n.contains(' ') && !shared(n))
        .find(|n| word.find_iter(&plain).any(|w| w.as_str().trim_end_matches("'s").trim_end_matches("’s") == n.as_str()))
        .cloned()
}

/// The owner's names: their person record's name, its first word and their
/// aliases, in that order, without repeats.
pub(crate) async fn owner_names(pool: &PgPool, self_id: &str) -> Result<Vec<String>> {
    let row: Option<(String, Vec<String>)> = sqlx::query_as(&format!(
        "SELECT p.name, {} FROM wiki_people p WHERE p.id = $1",
        crate::api::aliases::list_sql("p.id")
    ))
    .bind(self_id)
    .fetch_optional(pool)
    .await?;
    let Some((name, aliases)) = row else { return Ok(Vec::new()) };
    let full = clean_name(&name);
    let mut names = vec![full.clone()];
    names.extend(full.split_whitespace().next().map(str::to_string));
    names.extend(aliases.iter().map(|a| clean_name(a)));
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| !n.is_empty() && seen.insert(n.to_lowercase()));
    Ok(names)
}

/// Who "you" is, for the scout and the writer. The page is in the second
/// person, and the recordings never say which voice is the owner's, so the
/// one fact that settles it is given outright: the owner's name. Someone who
/// says it is someone else, speaking to or about them.
pub(crate) fn you_block(names: &[String]) -> String {
    let Some(full) = names.first() else { return String::new() };
    let others: Vec<&str> = names[1..].iter().map(String::as_str).collect();
    let called = if others.is_empty() { String::new() } else { format!(" (also {})", others.join(", ")) };
    let first = names.get(1).unwrap_or(full);
    format!(
        "<you>\nThis is {full}'s day{called}, and the page calls them \"you\". They are one of the voices in the recordings and \"me\" in their messages. A speaker who says \"{first}\" is someone else, speaking to or about them: what that person says to or about {first} is said to or about you.\n</you>\n\n"
    )
}

/// An earlier day page as the writer reads it in its prompt: its prose,
/// footnotes and figures gone ([`strip_footnotes`]), and what a page that
/// has become a block page writes in its export to keep text from reading
/// as markup (`R\&B`, `user\_name`, `&#32;`, a `\` ending a hard-broken
/// line) read as the characters it stands for
/// (`wiki_maintainer::unescape`), so the writer reads the words the page
/// shows, as it read them before the page moved.
fn earlier_page(md: &str) -> String {
    crate::api::wiki_maintainer::unescape(&strip_footnotes(md))
}

/// Earlier pages feed the writer as prose; their footnotes and figures are
/// page furniture. Still markdown, escapes and all: a share renders it.
pub(crate) fn strip_footnotes(md: &str) -> String {
    let mut in_figure = false;
    let body: Vec<&str> = md
        .lines()
        .filter(|l| {
            let t = l.trim();
            if in_figure {
                in_figure = t != "```";
                return false;
            }
            if t == FIGURE_FENCE {
                in_figure = true;
                return false;
            }
            !t.starts_with("[^")
        })
        .collect();
    let joined = body.join("\n");
    let re = regex::Regex::new(r"\[\^[a-z]{2}-\d+\]").expect("static regex");
    re.replace_all(&joined, "").to_string()
}

/// How the writer reads a meeting's source: its title and the tool that
/// recorded it.
fn meeting_name(title: Option<String>, provider: &str) -> String {
    let tool = match provider {
        "fathom" => "Fathom",
        "fireflies" => "Fireflies.ai",
        "granola" => "Granola",
        other => other,
    };
    match title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        Some(t) => format!("{t}, from {tool}"),
        None => format!("a meeting, from {tool}"),
    }
}

/// Whether two chunks of this server's audio are one conversation: the same
/// audio session holds both. A chunk no session holds stands alone.
fn same_conversation(a: &Chunk, b: &Chunk) -> bool {
    a.session.is_some() && a.session == b.session
}

fn conversations_block(chunks: &[Chunk]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < chunks.len() {
        // A meeting is one whole call with its speakers named, so it stands
        // alone instead of joining the audio chunks around it.
        if let Some(name) = &chunks[i].meeting {
            let c = &chunks[i];
            out.push_str(&format!("## Meeting {}: {name}
### [{}]
{}
\n", c.hm, c.hm, c.text));
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < chunks.len() && chunks[j + 1].meeting.is_none() && same_conversation(&chunks[j], &chunks[j + 1]) {
            j += 1;
        }
        out.push_str(&format!("## Conversation {}–{}\n", chunks[i].hm, chunks[j].hm));
        for c in &chunks[i..=j] {
            out.push_str(&format!("### [{}]\n{}\n\n", c.hm, c.text));
        }
        i = j + 1;
    }
    out
}

fn gaps(recorded: &[(DateTime<Utc>, DateTime<Utc>)], tz: Option<&Tz>) -> String {
    if recorded.is_empty() {
        return "- Nothing was recorded this day.\n".into();
    }
    let mut out = format!("- Nothing was recorded before {}.\n", hm(&recorded[0].0, tz));
    for w in recorded.windows(2) {
        if (w[1].0 - w[0].1).num_minutes() > GAP_MINUTES {
            out.push_str(&format!("- Nothing was recorded between {} and {}.\n", hm(&w[0].1, tz), hm(&w[1].0, tz)));
        }
    }
    out
}

// ── The writer ─────────────────────────────────────────────────────────────

/// Lite's job: read the whole day against what the earlier pages say, and
/// choose the page's size and its moments. It names the moments by where they
/// are in the record; code attaches those chunks and messages word for word,
/// so nothing the writer reads was paraphrased on the way. The prompt lives in
/// the day summary skill's folder, beside its `SKILL.md`.
pub(crate) const SCOUT_PROMPT: &str = include_str!("../../../skills/day-summary-eod/references/scout.md");

/// Chat's job: tell the day from the brief, at the size the brief sets.
pub(crate) const WRITER_PROMPT: &str = include_str!("../../../skills/day-summary-eod/references/writer.md");

// ── The brief ─────────────────────────────────────────────────────────────

/// What the scout hands the writer. Anything it gets wrong in shape is
/// dropped, not guessed at: a moment with no times the record holds has
/// nothing for the writer to stand on.
#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct Brief {
    /// "short" or "full", as the scout judged the day. [`Brief::size`] is the
    /// size the page gets.
    #[serde(default, rename = "size")]
    pub asked_size: String,
    #[serde(default)]
    pub shape: Vec<Stretch>,
    #[serde(default)]
    pub lede: String,
    #[serde(default)]
    pub moments: Vec<Moment>,
    /// Things from the day the cover could show, in the order to try them,
    /// each with its scene and label, for `day_picture`. Kept on the day
    /// (`wiki_days.picture_subjects`).
    #[serde(default)]
    pub pictures: Vec<crate::api::day_picture::Seen>,
}

/// How long the page is. A short page is the Abstract and one paragraph, two
/// to four sentences in all; a full page has sections. On both, every
/// sentence after the Abstract carries its source. Only a full page's
/// sentences go to the model check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Size {
    Short,
    Full,
}

impl Brief {
    /// Full only when the scout asks for it and the day has a recorded
    /// conversation to write scenes from. A day of texts gets a short page
    /// however many texts there were, since writing it at length means
    /// retelling the messages. A brief that names no size is short.
    pub fn size(&self, input: &DayInput) -> Size {
        if self.asked_size.trim().eq_ignore_ascii_case("full") && input.has_conversation() {
            Size::Full
        } else {
            Size::Short
        }
    }
}

#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct Stretch {
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default, rename = "where")]
    pub place: String,
    #[serde(default)]
    pub with: String,
    #[serde(default)]
    pub what: String,
}

#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct Moment {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub at: Vec<String>,
}

/// The scout's JSON, from the first `{` to the last `}`: models wrap it in
/// fences and prose often enough that a strict parse fails good briefs.
pub(crate) fn parse_brief(raw: &str) -> Option<Brief> {
    let s = raw.find('{')?;
    let e = raw.rfind('}')?;
    serde_json::from_str(raw.get(s..=e)?).ok()
}

/// The writer's prompt: its context, the page's size, the shape and lede, and
/// each moment with the record it lives in, word for word. Times the record
/// does not hold are dropped, and so is a moment left with nothing.
pub(crate) fn writer_prompt(brief: &Brief, input: &DayInput) -> String {
    let mut p = input.writer_context.clone();
    // A short page still gets every moment the scout chose. Moments are in
    // the order they happened, so cutting the list would drop the evening's
    // news and keep the morning's errand. The writer picks what to say.
    let size = match brief.size(input) {
        Size::Short => "short: the Abstract and one paragraph of one to three sentences. If there are more moments than that, say only the most important.",
        Size::Full => "full: the Abstract and two to four sections",
    };
    p.push_str(&format!("<size>\n{size}\n</size>\n\n"));
    let shape: String = brief
        .shape
        .iter()
        .map(|s| {
            let with = if s.with.trim().is_empty() { String::new() } else { format!(" · with {}", s.with.trim()) };
            format!("- {}–{} · {}{with} · {}\n", s.from, s.to, s.place, s.what)
        })
        .collect();
    if !shape.is_empty() {
        p.push_str(&format!("<shape>\nWhere the day went.\n{shape}</shape>\n\n"));
    }
    if !brief.lede.trim().is_empty() {
        p.push_str(&format!("<lede>\n{}\n</lede>\n\n", brief.lede.trim()));
    }
    p.push_str("<moments>\nThe moments worth keeping, in order, each with the passages it lives in, word for word.\n");
    let moments = moment_passages(brief, input);
    if moments.is_empty() {
        p.push_str("None. Nothing from this day needs more than the Abstract.\n");
    }
    for (n, (m, passages)) in moments.iter().enumerate() {
        p.push_str(&format!("### {}. {}\n(why: {})\n{passages}", n + 1, m.title.trim(), m.why.trim()));
    }
    p.push_str("</moments>\n");
    p
}

/// Each moment the writer gets with its passages, word for word: every time
/// in `at` that the record holds, as `[time] text`. A moment left with no
/// passage is dropped.
fn moment_passages<'a>(brief: &'a Brief, input: &DayInput) -> Vec<(&'a Moment, String)> {
    let mut out = Vec::new();
    for m in brief.moments.iter().take(MAX_MOMENTS) {
        let mut seen: Vec<&str> = Vec::new();
        let mut passages = String::new();
        for at in m.at.iter().map(|a| a.trim()) {
            if seen.len() >= MAX_PASSAGES || seen.contains(&at) {
                continue;
            }
            let text = if let Some(t) = at.strip_prefix("msg ") {
                let lines: Vec<String> = input.messages.iter().filter(|x| x.hm == t).map(|x| format!("{}: {}", x.who, x.body)).collect();
                (!lines.is_empty()).then(|| lines.join("\n"))
            } else {
                input.chunks.iter().find(|c| c.hm == at).map(|c| c.text.clone())
            };
            if let Some(text) = text {
                seen.push(at);
                passages.push_str(&format!("[{at}] {text}\n\n"));
            }
        }
        if !passages.is_empty() {
            out.push((m, passages));
        }
    }
    out
}

/// Write the day. `None` when the day has no substance to write from.
///
/// Two calls, so neither has to hold the whole day and the page at once. The
/// scout (Lite) reads everything and chooses; the writer (Chat) reads the
/// choice and the record it points at, and writes. One call doing both took
/// long enough on a full day to outlast the completion timeout.
pub(crate) async fn write_day(pool: &PgPool, date: NaiveDate, tz: Option<&Tz>, start: &str, end: &str) -> Result<Option<String>> {
    // The transcripts are grouped by the day's audio sessions, so cut them
    // first rather than trust that another job already has. A re-cut keeps
    // every session's id.
    crate::sessionize::audio::sessionize_day(pool, date).await?;
    let input = assemble(pool, date, tz, start, end).await?;
    if !input.has_substance() {
        tracing::info!(date = %date, "not enough of the day to write from - no model call");
        return Ok(None);
    }
    // The scout hears the size the code will hold it to, so it chooses one to
    // three things for a short page instead of a full day's moments.
    let mut scout_input = input.user_prompt.clone();
    if !input.has_conversation() {
        scout_input.push_str("\n<size>\nshort: nothing was recorded in person this day.\n</size>\n");
    }
    let raw = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Lite,
        SCOUT_FEATURE,
        SCOUT_PROMPT,
        &scout_input,
        Thinking::Low,
        0.3,
    )
    .await?;
    // A brief with no moments is a day with nothing to keep: the page is its
    // Abstract. A reply with no moments and no lede is not a brief.
    let brief = parse_brief(&raw).filter(|b| !b.moments.is_empty() || !b.lede.trim().is_empty()).ok_or_else(|| {
        crate::error::Error::Other(format!("day article scout returned no brief for {date}"))
    })?;
    crate::api::day_picture::keep_seen(pool, date, &brief.pictures).await?;
    // The owner's units (Settings · Profile), so distances and temperatures
    // read the way they do everywhere else.
    let writer_system = format!("{WRITER_PROMPT}\n\n{}", crate::api::profile::get_units(pool).await?.instruction());
    let draft = crate::virtues_api::completion::system_completion(
        pool,
        ModelSlot::Standard,
        WRITER_FEATURE,
        &writer_system,
        &writer_prompt(&brief, &input),
        Thinking::Low,
        0.7,
    )
    .await?;
    let size = brief.size(&input);
    let (prose, chosen) = take_figure(&draft);
    // A short page carries no figure, even when the writer offers one.
    let chosen = chosen.filter(|_| size == Size::Full);
    let items = split_items(&prose);
    // A short page keeps its sources and skips the model check. Its sentences
    // say what came of several messages, and a check that reads one cited
    // passage at a time deleted true ones from run to run (44% of them on one
    // pass over eight days), often the day's main point. With two or three
    // sentences on the page, each loss shows. Each kept sentence still opens
    // the record it cites.
    let mut verdicts = match size {
        Size::Short => sourced(&items, &input),
        Size::Full => check(pool, &items, &input, &brief.shape).await?,
    };
    if size == Size::Full {
        one_message_sentence_a_section(&items, &mut verdicts, &input);
    }
    let names = known_names(&input);
    let figures: Vec<Figure> = chosen.as_ref().and_then(|f| verify_figure(f, &input)).into_iter().collect();
    if chosen.is_some() && figures.is_empty() {
        tracing::debug!(figure = ?chosen, "day article figure did not match the record - dropped");
    }
    let checked = items.iter().filter(|i| matches!(i, Item::Sentence { .. })).count();
    let (mut items, verdicts, changed) = arrange(&items, &verdicts, &input, &names);
    retitle(pool, &mut items, &changed, &input, &names).await?;
    let md = render(&items, &verdicts, &input, &names, &figures);
    tracing::info!(
        date = %date,
        moments = brief.moments.len(),
        size = ?size,
        sentences = checked,
        kept = items.iter().filter(|i| matches!(i, Item::Sentence { .. })).count(),
        retitled = changed.len(),
        figures = figures.len(),
        "day article written"
    );
    Ok(Some(md))
}

// ── Parsing the draft ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Abstract(String),
    Heading(String),
    /// One sentence and the evidence tags it ended with.
    Sentence { para: usize, text: String, tags: Vec<String> },
    /// A table block with the tags on the line after it.
    Table { text: String, tags: Vec<String> },
}

fn tag_re() -> regex::Regex {
    regex::Regex::new(r"\[((?:msg |chat )?\d{1,2}:\d{2}(?:\s*,\s*(?:msg |chat )?\d{1,2}:\d{2})*)\]").expect("static regex")
}

/// The tags inside one bracket. A bare time after a `msg` or `chat` tag is
/// that kind too: writers put the word once ("[msg 10:52, 13:15]"), and read
/// as a recording the second time finds no chunk and fails its sentence.
fn parse_tags(inner: &str) -> Vec<String> {
    let mut kind = "";
    inner
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            if t.starts_with("msg ") {
                kind = "msg ";
            } else if t.starts_with("chat ") {
                kind = "chat ";
            } else {
                return format!("{kind}{t}");
            }
            t.to_string()
        })
        .collect()
}

/// A block's sentences, each with the tags it carries. A sentence runs to a
/// tag that ends it, plus any closing punctuation after it; trailing text with
/// no tag is a sentence with none, which the check deletes.
///
/// A tag inside a sentence ("a gift for her [msg 17:05], and she said…")
/// does not end it. Split there, the check could delete the first clause and
/// keep the second, and the page would show a fragment starting with ", and".
/// So the clause after it stays in the sentence, the sentence carries both
/// tags, and the check keeps or deletes it whole.
fn tagged_sentences(b: &str, re: &regex::Regex) -> Vec<(String, Vec<String>)> {
    let ends_sentence = |s: &str| s.trim_end().trim_end_matches(['"', '”', '’', ')']).ends_with(['.', '!', '?']);
    let mut out = Vec::new();
    let mut pos = 0;
    let mut tags: Vec<String> = Vec::new();
    for m in re.find_iter(b) {
        let mut end = m.end();
        let mut closed = false;
        while let Some(ch) = b[end..].chars().next() {
            if matches!(ch, '.' | '!' | '?' | '"' | '”' | '’' | ')') {
                closed |= matches!(ch, '.' | '!' | '?');
                end += ch.len_utf8();
            } else {
                break;
            }
        }
        tags.extend(re.captures(&b[m.start()..m.end()]).map(|c| parse_tags(&c[1])).unwrap_or_default());
        let mid_sentence = !closed
            && !ends_sentence(&b[pos..m.start()])
            && b[end..].trim_start().chars().next().is_some_and(|c| c.is_lowercase() || matches!(c, ',' | ';' | ':'));
        if mid_sentence {
            continue;
        }
        let text = b[pos..end].trim().to_string();
        let tags = std::mem::take(&mut tags);
        if !text.is_empty() {
            out.push((text, tags));
        }
        pos = end;
    }
    let rest = b[pos..].trim();
    if !rest.is_empty() {
        out.push((rest.to_string(), tags));
    }
    out
}

/// Split the draft into the Abstract, headings, tagged sentences and tables.
pub(crate) fn split_items(draft: &str) -> Vec<Item> {
    let re = tag_re();
    let mut items = Vec::new();
    // A heading is its own block. A writer that starts the paragraph on the
    // line after a heading would otherwise have the whole paragraph read as
    // heading text, which skips the check and prints its tags.
    let spaced: String = draft
        .lines()
        .map(|l| if l.trim_start().starts_with("## ") { format!("\n\n{}\n\n", l.trim()) } else { format!("{l}\n") })
        .collect();
    let blocks: Vec<&str> = spaced.split("\n\n").map(str::trim).filter(|b| !b.is_empty()).collect();
    let mut para = 0usize;
    let mut k = 0;
    while k < blocks.len() {
        let b = blocks[k];
        if let Some(h) = b.strip_prefix("## ") {
            items.push(Item::Heading(h.trim().to_string()));
        } else if let Some(a) = b.strip_prefix("Abstract:") {
            // One item per sentence, so the check judges each like the body's.
            for (text, _) in tagged_sentences(a.trim(), &re) {
                items.push(Item::Abstract(text));
            }
        } else if b.starts_with('|') {
            // The table's lines, then its tags on their own line (same block or the next).
            let (table, tail): (Vec<&str>, Vec<&str>) = b.lines().partition(|l| l.trim_start().starts_with('|'));
            let mut tags: Vec<String> = tail.iter().flat_map(|l| re.captures_iter(l).map(|c| parse_tags(&c[1])).collect::<Vec<_>>()).flatten().collect();
            if tags.is_empty() {
                if let Some(next) = blocks.get(k + 1) {
                    if re.is_match(next) && re.replace_all(next, "").trim().is_empty() {
                        tags = re.captures_iter(next).flat_map(|c| parse_tags(&c[1])).collect();
                        k += 1;
                    }
                }
            }
            items.push(Item::Table { text: table.join("\n"), tags });
        } else {
            para += 1;
            for (text, tags) in tagged_sentences(b, &re) {
                items.push(Item::Sentence { para, text, tags });
            }
        }
        k += 1;
    }
    items
}

/// The text of a sentence without its tags.
fn untagged(text: &str) -> String {
    let t = tag_re().replace_all(text, "");
    // A bracket of times the tags do not take, such as a span copied from the
    // shape ("[09:40–10:00]"), cites nothing the check can read and would
    // print as it is.
    let t = regex::Regex::new(r"\[\s*(?:(?:msg |chat )?\d{1,2}:\d{2}(?:\s*[–-]\s*\d{1,2}:\d{2})?[\s,]*)+\]")
        .expect("static regex")
        .replace_all(&t, "");
    regex::Regex::new(r"\s+([.,;:!?])").expect("static regex").replace_all(t.trim(), "$1").to_string()
}

// ── The figure ─────────────────────────────────────────────────────────────

/// The fence a figure's block opens with. Its body is `key: value` lines,
/// which the page reads to draw the figure.
pub(crate) const FIGURE_FENCE: &str = "```figure";
/// A quote shorter than this is a word, not a voice; longer is a passage.
const QUOTE_MIN_WORDS: usize = 3;
const QUOTE_MAX_WORDS: usize = 35;
/// The messages on each side of a cited one that the check also reads, from
/// the same thread. A sentence saying what came of an exchange rests on more
/// than the one message it cites.
const MESSAGE_CONTEXT: usize = 5;
/// An exchange is a few messages in a row.
const EXCHANGE_MIN: usize = 2;
const EXCHANGE_MAX: usize = 4;

/// The figure the writer chose, as it wrote it on the last line of its output.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FigureDraft {
    Quote { text: String, tags: Vec<String> },
    Exchange { tags: Vec<String> },
}

/// A figure the page carries: the local time that places it in a section, and
/// its block's fields in order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Figure {
    pub at: String,
    pub fields: Vec<(&'static str, String)>,
}

impl Figure {
    fn markdown(&self) -> String {
        figure_block(self.fields.iter().map(|(k, v)| (*k, v.as_str())))
    }
}

/// A fenced `figure` block, each field on one line (a value's line breaks
/// would end its field).
pub(crate) fn figure_block<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut s = format!("{FIGURE_FENCE}\n");
    for (k, v) in fields {
        s.push_str(&format!("{k}: {}\n", v.split_whitespace().collect::<Vec<_>>().join(" ")));
    }
    s.push_str("```");
    s
}

/// The draft without its figure line, and the figure that line names. Every
/// figure line leaves the prose whether it reads or not: it is never a
/// sentence. The first one that reads is the figure.
pub(crate) fn take_figure(draft: &str) -> (String, Option<FigureDraft>) {
    let re = tag_re();
    let emphasis = |c: char| c == '*' || c == '_';
    let mut prose = Vec::new();
    let mut figure = None;
    for line in draft.lines() {
        let t = line.trim().trim_start_matches(emphasis);
        let read = if let Some(rest) = t.strip_prefix("Quote:") {
            Some(read_quote(rest.trim_start_matches(emphasis), &re))
        } else if let Some(rest) = t.strip_prefix("Exchange:") {
            Some(read_exchange(rest, &re))
        } else {
            None
        };
        match read {
            Some(f) => figure = figure.or(f),
            None => prose.push(line),
        }
    }
    (prose.join("\n"), figure)
}

/// `"<words>" [17:59]`: the words, and the passage's time from the last tag.
fn read_quote(rest: &str, re: &regex::Regex) -> Option<FigureDraft> {
    let m = re.find_iter(rest).last()?;
    let tags = re.captures(m.as_str()).map(|c| parse_tags(&c[1]))?;
    let text = rest[..m.start()].trim();
    let text = text.strip_prefix(|c: char| c == '"' || c == '“').unwrap_or(text);
    let text = text.strip_suffix(|c: char| c == '"' || c == '”').unwrap_or(text).trim();
    (!text.is_empty() && !tags.is_empty()).then(|| FigureDraft::Quote { text: text.to_string(), tags })
}

/// `[msg 21:44] [msg 21:45]`: message times only, each once.
fn read_exchange(rest: &str, re: &regex::Regex) -> Option<FigureDraft> {
    let mut tags: Vec<String> = Vec::new();
    for t in re.captures_iter(rest).flat_map(|c| parse_tags(&c[1])) {
        if !tags.contains(&t) {
            tags.push(t);
        }
    }
    (!tags.is_empty() && tags.iter().all(|t| t.starts_with("msg "))).then_some(FigureDraft::Exchange { tags })
}

/// What "exactly as the passage has it" compares: the words with the
/// writer's veil marks dropped, curly quotes straightened, and every run of
/// space made one.
fn verbatim(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|c| !matches!(c, '⟦' | '⟧'))
        .map(|c| match c {
            '‘' | '’' | 'ʼ' => '\'',
            '“' | '”' => '"',
            c => c,
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Spoken words a quote may leave out: they carry no meaning of the
/// speaker's, only the sound of talking.
const FILLERS: &[&str] = &["um", "uh", "uhm", "er", "erm", "ah", "like"];
/// How many spoken words one quote may leave out in all.
const MAX_LEFT_OUT: usize = 8;

/// Whether `quote` is what a recording said, cleaned the way a transcript
/// is for print: its words appear in the passage in order, one run, with
/// only fillers ("um", "like") and false starts left out between them. A
/// false start is a word the speaker repeats within a few words ("the ferry
/// was, the ferry was like an hour late"). Every word the quote keeps was
/// said, in that order, in one voice's turn; nothing is reworded.
fn said_cleanly(quote: &str, passage: &str) -> bool {
    let turn_mark = regex::Regex::new(r"\[[^\]]*\]:").expect("static regex");
    let said = turn_mark.split(passage).any(|turn| said_in_turn(quote, turn));
    said
}

fn said_in_turn(quote: &str, passage: &str) -> bool {
    let tokens = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .replace(['’', '‘', 'ʼ'], "'")
            .split(|c: char| !(c.is_alphanumeric() || c == '\''))
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let q = tokens(quote);
    let p = tokens(passage);
    if q.is_empty() {
        return false;
    }
    (0..p.len()).filter(|&start| p[start] == q[0]).any(|start| {
        let (mut i, mut j, mut left_out) = (start, 0, 0);
        while j < q.len() && i < p.len() {
            if p[i] == q[j] {
                j += 1;
            } else {
                let repeated = p[i.saturating_sub(3)..i].contains(&p[i]);
                if !(FILLERS.contains(&p[i].as_str()) || repeated) || left_out == MAX_LEFT_OUT {
                    return false;
                }
                left_out += 1;
            }
            i += 1;
        }
        j == q.len()
    })
}

/// The figure, proven against the record and ready for the page, or `None`
/// when the record does not bear it out: a quote stands word for word in a
/// passage it cites, an exchange is messages in a row from one thread.
pub(crate) fn verify_figure(draft: &FigureDraft, input: &DayInput) -> Option<Figure> {
    match draft {
        FigureDraft::Quote { text, tags } => verify_quote(text, tags, input),
        FigureDraft::Exchange { tags } => verify_exchange(tags, input),
    }
}

fn verify_quote(text: &str, tags: &[String], input: &DayInput) -> Option<Figure> {
    let words = verbatim(text);
    if !(QUOTE_MIN_WORDS..=QUOTE_MAX_WORDS).contains(&words.split_whitespace().count()) {
        return None;
    }
    let quote = |at: &str, who: String, r: String| Figure {
        at: at.to_string(),
        fields: vec![
            ("kind", "quote".into()),
            ("text", text.to_string()),
            ("who", who),
            ("ref", r),
            ("time", twelve_hour(at)),
        ],
    };
    for tag in tags {
        if let Some(t) = tag.strip_prefix("msg ") {
            if let Some(m) = input.messages.iter().find(|m| m.hm == t && verbatim(&m.body).contains(&words)) {
                let who = if m.from_me {
                    "You".to_string()
                } else if input.people.iter().any(|p| p.name == m.who) {
                    m.who.clone()
                } else {
                    // A sender the wiki has no name for is a number or a handle.
                    "In a message".to_string()
                };
                return Some(quote(t, who, format!("data_communication_message:{}", m.id)));
            }
        } else if let Some(c) =
            input.chunks.iter().find(|c| c.hm == *tag && (verbatim(&c.text).contains(&words) || said_cleanly(&words, &c.text)))
        {
            // The recordings never say which voice is the owner's.
            let source = if c.meeting.is_some() { "In a meeting" } else { "In a recording" };
            return Some(quote(&c.hm, source.into(), format!("data_communication_transcription:{}", c.id)));
        }
    }
    None
}

fn verify_exchange(tags: &[String], input: &DayInput) -> Option<Figure> {
    let times: Vec<&str> = tags.iter().filter_map(|t| t.strip_prefix("msg ")).collect();
    if !(EXCHANGE_MIN..=EXCHANGE_MAX).contains(&times.len()) {
        return None;
    }
    // The thread with a message at every cited time.
    let thread = input
        .messages
        .iter()
        .filter(|m| m.hm == times[0] && !m.thread.is_empty())
        .map(|m| m.thread.as_str())
        .find(|th| times.iter().all(|t| input.messages.iter().any(|m| m.thread == *th && m.hm == *t)))?;
    let in_thread: Vec<&Msg> = input.messages.iter().filter(|m| m.thread == thread).collect();
    let picked: Vec<usize> = (0..in_thread.len()).filter(|&i| times.contains(&in_thread[i].hm.as_str())).collect();
    let (first, last) = (*picked.first()?, *picked.last()?);
    // In a row: no message of the thread between them is left out.
    if !(EXCHANGE_MIN..=EXCHANGE_MAX).contains(&picked.len()) || last - first + 1 != picked.len() {
        return None;
    }
    let refs: Vec<String> = picked.iter().map(|&i| format!("data_communication_message:{}", in_thread[i].id)).collect();
    Some(Figure { at: in_thread[first].hm.clone(), fields: vec![("kind", "thread".into()), ("refs", refs.join(", "))] })
}

/// The section a moment belongs to: the one whose span holds it, else the
/// last to begin before it, else the first. `None` when there are none.
/// Sections are `(heading item, (first time, last time))`, times "HH:MM".
fn section_for(at: &str, sections: &[(usize, (String, String))]) -> Option<usize> {
    sections
        .iter()
        .find(|(_, (a, b))| a.as_str() <= at && at <= b.as_str())
        .or_else(|| sections.iter().filter(|(_, (a, _))| a.as_str() <= at).last())
        .or(sections.first())
        .map(|(k, _)| *k)
}

// ── The check ──────────────────────────────────────────────────────────────

const CHECK_PROMPT: &str = r#"You check one diary page, sentence by sentence, against the evidence each sentence cites. For each numbered item, answer whether its evidence supports it.

- "supported": everything the sentence claims is in its cited evidence or in the rest of that same conversation (paraphrase is fine when it adds no description the evidence lacks; the owner is "you"; people are listed below).
  The recordings come from the owner's own device, so the owner is one of the voices in each, though the transcript does not say which. A sentence whose subject is the people in the conversation together ("the two of you talked about the garden", "you talked about the garden", "the table ordered two pizzas") is supported when the evidence shows that thing talked about or done in the conversation, by any voice; a decision ("settled on", "agreed") needs the evidence to show it settled, not only mentioned. "You" doing something with the others in a recording ("you ordered the soup", "you fixed the bike") reads the same way. A sentence that adds a name ("you and Nick talked about the garden") also needs the evidence to show that person taking part, as below. A recording of something only listened to (a talk, a sermon, a show) does not support "you" doing what it describes.
  A sentence that puts a named person somewhere ("with Nick", "Nick came over") needs the evidence to show them taking part; a name only read aloud or mentioned in passing does not put them there. This applies to that claim alone, not to everything else the sentence says.
  Some items carry THE DAY THEN: where the owner was at the cited time and who they were with, worked out from the whole day (where the phone was, each conversation from start to end, the messages). It supports a sentence's claim about where they were, what part of the day it was, and being with a person it names, also when the cited transcript names nobody. It supports nothing about what was said or done there: that part of the sentence still needs the cited evidence. So "You and Nick spent the morning in the garden and chose where the beans go" is supported when THE DAY THEN has the garden and Nick that morning and the transcript shows the beans being placed.
- "unsupported": the sentence claims something its evidence does not contain (an invented detail, a descriptive word the evidence lacks, a relationship, a cause, or a place or a person being present that neither the evidence nor THE DAY THEN shows).
- "wrong_person": the sentence says who said or did something, and the evidence does not show it was them. Transcripts mark every change of voice as [Speaker] with no name, so a sentence may say who spoke only when the evidence names them or they answer someone by name. A sentence about the people in the conversation together ("you and Nick talked about", "the two of you decided", "you both", "the table") is not wrong_person. It is wrong_person when it pins words on one particular person ("Nick said", "you said", "you told Nick", "she asked you"), or an act on a named person other than the owner ("Nick paid"), and the evidence does not show it was them. A sentence that names the owner as someone else (they are always "you") is wrong_person.
- "untagged": the item cites no evidence.
Be strict about facts (invented details, relationships, causes, presence) and relaxed about wording ("your alarm was set for 6:30" supports "you set an alarm for 6:30").

For every verdict other than "supported", "why" names the one claim the evidence lacks, in a few of the sentence's own words. If you cannot name one, the verdict is "supported".

Return ONLY a JSON array: [{"i": 1, "verdict": "...", "why": "..."}]

ITEMS:
"#;

/// A tag as the record holds it. A bare time is a recording's, but a writer
/// on a day of messages drops the word ("[12:48]"), so a bare time that no
/// chunk holds and a message does is that message's.
fn resolved_tag(tag: &str, input: &DayInput) -> String {
    let bare = !tag.starts_with("msg ") && !tag.starts_with("chat ");
    if bare && !input.chunks.iter().any(|c| c.hm == tag) && input.messages.iter().any(|m| m.hm == tag) {
        return format!("msg {tag}");
    }
    tag.to_string()
}

fn evidence_for(tags: &[String], input: &DayInput) -> String {
    let mut ev = Vec::new();
    for tag in tags {
        let tag = &resolved_tag(tag, input);
        if let Some(t) = tag.strip_prefix("msg ") {
            let hits: Vec<usize> = (0..input.messages.len()).filter(|&i| input.messages[i].hm == t).collect();
            // Each line says whose thread it is in, since "you told Nick" and
            // "you told the family" are claims about who was written to.
            let line = |m: &Msg| match input.thread_with.get(&m.thread) {
                Some(with) => format!("{} {} (in the thread with {with}): {}", m.hm, m.who, m.body),
                None => format!("{} {}: {}", m.hm, m.who, m.body),
            };
            let cited: Vec<String> = hits.iter().map(|&i| line(&input.messages[i])).collect();
            ev.push(format!("MESSAGES AT {t}:\n{}", if cited.is_empty() { "(none)".into() } else { cited.join("\n") }));
            // A thread's messages sit together in time order, so its
            // neighbours are the indexes on each side.
            let mut around: Vec<usize> = Vec::new();
            for &i in &hits {
                let lo = i.saturating_sub(MESSAGE_CONTEXT);
                let hi = (i + MESSAGE_CONTEXT).min(input.messages.len() - 1);
                for j in lo..=hi {
                    if !hits.contains(&j) && !around.contains(&j) && input.messages[j].thread == input.messages[i].thread {
                        around.push(j);
                    }
                }
            }
            around.sort_unstable();
            if !around.is_empty() {
                let ctx: Vec<String> = around.iter().map(|&j| line(&input.messages[j])).collect();
                ev.push(format!("THE REST OF THAT CONVERSATION (context only):\n{}", ctx.join("\n")));
            }
        } else if tag.starts_with("chat ") {
            // Chats are in the prompt only as titles and the owner's questions;
            // a sentence about them is checked against that same text.
            ev.push(format!("CHAT {tag}: (the owner's own question to Virtues, as given to the writer)"));
        } else if let Some(i) = input.chunks.iter().position(|c| c.hm == *tag) {
            ev.push(format!("CITED TRANSCRIPT {tag}:\n{}", input.chunks[i].text));
            let lo = i.saturating_sub(2);
            let hi = (i + 2).min(input.chunks.len() - 1);
            let ctx: Vec<String> = (lo..=hi)
                .filter(|&j| j != i && same_conversation(&input.chunks[i], &input.chunks[j]))
                .map(|j| format!("[{}] {}", input.chunks[j].hm, cut(&input.chunks[j].text, 1500)))
                .collect();
            if !ctx.is_empty() {
                ev.push(format!("THE REST OF THAT CONVERSATION (context only):\n{}", ctx.join("\n")));
            }
        } else {
            ev.push(format!("TRANSCRIPT {tag}: (no chunk at this time)"));
        }
    }
    ev.join("\n\n")
}

/// The stretches of the scout's shape that hold a time the sentence cites,
/// for the check: where the owner was then and with whom. A transcript marks
/// voices and names nobody, so without this a sentence that sets its scene
/// ("you and Nick spent the morning in the garden") has nothing to rest on
/// and the check deletes it, leaving the detail that followed with no scene.
/// Empty when no stretch holds a cited time.
fn day_then(tags: &[String], shape: &[Stretch]) -> String {
    let times: Vec<&str> = tags
        .iter()
        .map(|t| t.strip_prefix("msg ").or_else(|| t.strip_prefix("chat ")).unwrap_or(t))
        .filter(|t| t.len() == 5 && t.as_bytes()[2] == b':')
        .collect();
    let lines: Vec<String> = shape
        .iter()
        .filter(|s| times.iter().any(|t| s.from.as_str() <= *t && *t <= s.to.as_str()))
        .map(|s| {
            let with = if s.with.trim().is_empty() { String::new() } else { format!(", with {}", s.with.trim()) };
            format!("{}–{}: {}{with} ({})", s.from, s.to, s.place.trim(), s.what.trim())
        })
        .collect();
    if lines.is_empty() { String::new() } else { format!("\n\nTHE DAY THEN:\n{}", lines.join("\n")) }
}

/// A short page's verdicts, with no model call: a sentence is kept when a
/// time it cites is one the record holds, so every sentence on the page opens
/// a source. A sentence citing nothing, or only times the day does not have,
/// goes.
fn sourced(items: &[Item], input: &DayInput) -> HashMap<usize, bool> {
    items
        .iter()
        .enumerate()
        .filter_map(|(k, item)| match item {
            Item::Sentence { tags, .. } => Some((k, tags.iter().any(|t| evidence_label(t, input).is_some()))),
            _ => None,
        })
        .collect()
}

/// On a full page a matter settled by messages gets one sentence, whatever
/// the writer made of it: in each section, of the kept sentences that rest on
/// messages alone, the first stays and the rest go. A page never retells
/// texts one by one, and the writer's prompt alone did not hold it to that.
/// A short page is exempt: its few sentences are each a different matter.
fn one_message_sentence_a_section(items: &[Item], keep: &mut HashMap<usize, bool>, input: &DayInput) {
    let mut seen = false;
    for (k, item) in items.iter().enumerate() {
        match item {
            Item::Heading(_) => seen = false,
            Item::Sentence { tags, .. } if keep.get(&k).copied().unwrap_or(false) => {
                let messages = !tags.is_empty() && tags.iter().all(|t| resolved_tag(t, input).starts_with("msg "));
                if messages && seen {
                    keep.insert(k, false);
                    tracing::debug!(item = k, "day article: a second sentence from messages left its section");
                }
                seen |= messages;
            }
            _ => {}
        }
    }
}

/// Verdicts keyed by item index: `true` keeps the item.
async fn check(pool: &PgPool, items: &[Item], input: &DayInput, shape: &[Stretch]) -> Result<HashMap<usize, bool>> {
    // Each body sentence against exactly what it cites. The Abstract is not
    // sent: a summary fails its few cited chunks on any day worth summing up,
    // and a model judging summaries deleted true ones run to run. What keeps
    // the Abstract honest is the writer's own rule about who was there, and
    // render's invented-name check, sentence by sentence.
    let body: Vec<usize> = (0..items.len()).filter(|&k| matches!(items[k], Item::Sentence { .. })).collect();
    let evidence = |k: usize| match &items[k] {
        Item::Sentence { tags, .. } if !tags.is_empty() => format!("{}{}", evidence_for(tags, input), day_then(tags, shape)),
        _ => "(none)".into(),
    };
    let Some(mut verdicts) = check_batch(pool, items, &body, input, ModelSlot::Lite, &evidence).await? else {
        // A check that answered nothing checked nothing: keep the draft rather
        // than delete every sentence over a malformed reply, and say so.
        tracing::warn!("day article check returned no verdicts - keeping the draft unchecked");
        return Ok(body.iter().map(|&k| (k, true)).collect());
    };
    // A sentence is deleted only when two readings agree. The first reading
    // is the background model's, and on real days it called details
    // unsupported that its evidence held word for word, on about four
    // sentences in ten. The sentences it rejects go to the standard model
    // with the same evidence, and one that reading supports stays. A
    // sentence citing nothing is not read again.
    let rejected: Vec<usize> = body
        .iter()
        .copied()
        .filter(|k| !verdicts.get(k).copied().unwrap_or(false))
        .filter(|&k| matches!(&items[k], Item::Sentence { tags, .. } if !tags.is_empty()))
        .collect();
    if let Some(second) = check_batch(pool, items, &rejected, input, ModelSlot::Standard, &evidence).await? {
        let restored = second.values().filter(|ok| **ok).count();
        tracing::debug!(rejected = rejected.len(), restored, "day article check: second reading");
        verdicts.extend(second.into_iter().filter(|(_, ok)| *ok));
    }
    Ok(verdicts)
}

/// One check call over some of the page's items, by the model in `slot`.
/// `evidence` gives each item's evidence by its index. `None` when there was
/// nothing to ask or the reply held no verdicts.
async fn check_batch(
    pool: &PgPool,
    items: &[Item],
    idxs: &[usize],
    input: &DayInput,
    slot: ModelSlot,
    evidence: impl Fn(usize) -> String,
) -> Result<Option<HashMap<usize, bool>>> {
    let mut verdicts: HashMap<usize, bool> = HashMap::new();
    if idxs.is_empty() {
        return Ok(None);
    }
    let text_of = |k: usize| match &items[k] {
        Item::Sentence { text, .. } | Item::Abstract(text) => text.as_str(),
        _ => "",
    };
    let mut numbered = String::new();
    for (n, &k) in idxs.iter().enumerate() {
        numbered.push_str(&format!("#{}\nSENTENCE: {}\nEVIDENCE:\n{}\n\n", n + 1, text_of(k), evidence(k)));
    }
    let people: String = input.people.iter().map(|p| format!("- {}\n", p.name)).collect();
    let owner = if input.owner.is_empty() {
        String::new()
    } else {
        format!("\nTHE OWNER, always \"you\" on the page: {}\n", input.owner.join(", "))
    };
    let raw = crate::virtues_api::completion::system_completion(
        pool,
        slot,
        CHECK_FEATURE,
        "",
        &format!("{CHECK_PROMPT}{numbered}\nPEOPLE:\n{people}{owner}"),
        Thinking::Low,
        0.0,
    )
    .await?;
    let parsed: Vec<serde_json::Value> = raw
        .find('[')
        .and_then(|s| raw.rfind(']').map(|e| &raw[s..=e]))
        .and_then(|j| serde_json::from_str(j).ok())
        .unwrap_or_default();
    if parsed.is_empty() {
        return Ok(None);
    }
    for v in parsed {
        let n = v.get("i").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
        let verdict = v.get("verdict").and_then(|s| s.as_str()).unwrap_or("");
        if n >= 1 && n <= idxs.len() {
            let k = idxs[n - 1];
            let ok = verdict == "supported";
            if !ok {
                // The deleted sentence stays on the box, in its own log; it is
                // how a page that came back thin gets explained.
                let why = v.get("why").and_then(|s| s.as_str()).unwrap_or("");
                tracing::debug!(verdict, why, slot = ?slot, sentence = text_of(k), "day article check rejected a sentence");
            }
            verdicts.insert(k, ok);
        }
    }
    Ok(Some(verdicts))
}

// ── Names ──────────────────────────────────────────────────────────────────

/// Every word a person's name on the page may use, lowercased: the day's
/// people, and every word in the day's own record.
fn known_names(input: &DayInput) -> BTreeSet<String> {
    // Every word, lowercased: a writer capitalizing what a message wrote in
    // lowercase ("the flea market") has not invented anyone.
    let word = regex::Regex::new(r"[\w'’\-]+").expect("static regex");
    let mut known = BTreeSet::new();
    let texts = input.people.iter().map(|p| p.name.as_str())
        .chain(input.chunks.iter().map(|c| c.text.as_str()))
        .chain(input.messages.iter().flat_map(|m| [m.body.as_str(), m.who.as_str()]));
    for t in texts {
        known.extend(word.find_iter(t).map(|m| m.as_str().to_lowercase()));
    }
    known
}

/// A person's name the record never contains: the writer made it up.
///
/// Only linked names and capitalized pairs ("Firstname Lastname") are
/// examined — a single capitalized word is usually a place, a product or the
/// start of a clause, and the model checker already judges those.
fn invented_name(sentence: &str, input: &DayInput, known: &BTreeSet<String>) -> Option<String> {
    let link = regex::Regex::new(r"\[([^\]]+)\]\(/person/([^)]+)\)").expect("static regex");
    for c in link.captures_iter(sentence) {
        if !input.people.iter().any(|p| p.id == c[2]) {
            return Some(c[1].to_string());
        }
    }
    let pair = regex::Regex::new(r"\b([A-Z][a-z]+) ([A-Z][a-z]+)\b").expect("static regex");
    let plain = link.replace_all(sentence, "$1");
    for c in pair.captures_iter(&plain) {
        if !known.contains(&c[1].to_lowercase()) || !known.contains(&c[2].to_lowercase()) {
            return Some(format!("{} {}", &c[1], &c[2]));
        }
    }
    None
}

// ── Sections after the check ───────────────────────────────────────────────

/// Whether a body sentence reaches the page: the check kept it, it names
/// nobody the record lacks, and it does not name the owner as someone else.
fn stays(k: usize, item: &Item, keep: &HashMap<usize, bool>, input: &DayInput, known: &BTreeSet<String>) -> bool {
    match item {
        Item::Sentence { text, .. } => {
            keep.get(&k).copied().unwrap_or(false) && invented_name(text, input, known).is_none() && names_owner(text, input).is_none()
        }
        _ => true,
    }
}

/// A section left with one sentence joins a neighbor that began within this
/// many minutes. Further apart, the two are different parts of the day.
const FOLD_MINUTES: i64 = 45;

/// The earliest time an item cites, as "HH:MM", messages included.
fn first_time(item: &Item) -> Option<&str> {
    let (Item::Sentence { tags, .. } | Item::Table { tags, .. }) = item else { return None };
    tags.iter().map(|t| t.strip_prefix("msg ").or_else(|| t.strip_prefix("chat ")).unwrap_or(t)).filter(|t| t.len() == 5 && t.as_bytes()[2] == b':').min()
}

/// The page's sections as they stand once the check has deleted sentences.
///
/// The writer titles and orders its sections before the check runs, so a
/// draft can leave a heading over sentences that no longer say what it
/// names, a section of one sentence, or sections out of the order their
/// moments happened. This drops the deleted sentences, puts the sections in
/// the order of the earliest time each cites, and folds a section left with
/// one sentence into the section before it (the one after, for the first)
/// when the two began within [`FOLD_MINUTES`] of each other. One further
/// away is another part of the day and keeps its own heading. A page left
/// with a single one-sentence section loses the heading.
///
/// Returns the items to render, every sentence kept, and the positions of
/// the headings whose sections changed and need a title from what is left.
pub(crate) fn arrange(
    items: &[Item],
    keep: &HashMap<usize, bool>,
    input: &DayInput,
    known: &BTreeSet<String>,
) -> (Vec<Item>, HashMap<usize, bool>, Vec<usize>) {
    struct Section {
        heading: String,
        body: Vec<Item>,
        changed: bool,
    }
    let mut lead: Vec<Item> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    for (k, item) in items.iter().enumerate() {
        match item {
            Item::Heading(h) => sections.push(Section { heading: h.clone(), body: Vec::new(), changed: false }),
            _ => {
                let kept = stays(k, item, keep, input, known);
                match sections.last_mut() {
                    Some(s) if kept => s.body.push(item.clone()),
                    Some(s) => s.changed = true,
                    None if kept => lead.push(item.clone()),
                    None => {}
                }
            }
        }
    }
    sections.retain(|s| !s.body.is_empty());
    // A section citing no time stays after the one it followed.
    let mut last = String::new();
    let mut keyed: Vec<(String, Section)> = sections
        .into_iter()
        .map(|s| {
            if let Some(t) = s.body.iter().filter_map(first_time).min() {
                last = t.to_string();
            }
            (last.clone(), s)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    let minutes = |s: &Section| s.body.iter().filter_map(first_time).min().and_then(|t| Some(t[..2].parse::<i64>().ok()? * 60 + t[3..].parse::<i64>().ok()?));
    let near = |a: &Section, b: &Section| matches!((minutes(a), minutes(b)), (Some(x), Some(y)) if (x - y).abs() <= FOLD_MINUTES);
    let mut sections: Vec<Section> = keyed.into_iter().map(|(_, s)| s).collect();

    let thin = |s: &Section| s.body.iter().filter(|i| matches!(i, Item::Sentence { .. })).count() == 1 && s.body.len() == 1;
    let mut k = 0;
    while k < sections.len() {
        if !thin(&sections[k]) {
            k += 1;
        } else if sections.len() == 1 {
            lead.append(&mut sections.remove(0).body);
        } else if !near(&sections[k], &sections[if k > 0 { k - 1 } else { 1 }]) {
            k += 1;
        } else if k > 0 {
            let mut gone = sections.remove(k);
            sections[k - 1].body.append(&mut gone.body);
            sections[k - 1].changed = true;
        } else {
            let mut gone = sections.remove(0);
            gone.body.append(&mut sections[0].body);
            sections[0].body = gone.body;
            sections[0].changed = true;
        }
    }

    let mut out = lead;
    let mut retitle = Vec::new();
    for s in sections {
        if s.changed {
            retitle.push(out.len());
        }
        out.push(Item::Heading(s.heading));
        out.extend(s.body);
    }
    let kept = (0..out.len()).map(|k| (k, true)).collect();
    (out, kept, retitle)
}

const TITLE_PROMPT: &str = r#"Each numbered item is one section of a diary page: its current title, then the sentences now under it. Some sentences were removed after the title was written, so a title may name something its sentences no longer say.

For each item, give a literal title of three to six words, in sentence case, that names only what its sentences say: the place, or what happened. Keep the current title when every thing it names is still in the sentences. A name of a person or place inside ⟦ ⟧ in the sentences keeps its ⟦ ⟧ in the title. Name nobody and nothing the sentences do not.

Return ONLY a JSON array: [{"i": 1, "title": "..."}]

ITEMS:
"#;

/// New titles for the sections at `headings`, from the sentences each still
/// has. A title the reply leaves out, or one naming someone the record does
/// not, leaves that section's title as the writer had it.
async fn retitle(pool: &PgPool, items: &mut [Item], headings: &[usize], input: &DayInput, known: &BTreeSet<String>) -> Result<()> {
    if headings.is_empty() {
        return Ok(());
    }
    let mut numbered = String::new();
    for (n, &h) in headings.iter().enumerate() {
        let Item::Heading(title) = &items[h] else { continue };
        let body: Vec<String> = items[h + 1..]
            .iter()
            .take_while(|i| !matches!(i, Item::Heading(_)))
            .filter_map(|i| match i {
                Item::Sentence { text, .. } => Some(untagged(text)),
                Item::Table { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        numbered.push_str(&format!("#{}\nTITLE: {title}\nSENTENCES: {}\n\n", n + 1, body.join(" ")));
    }
    let raw = crate::virtues_api::completion::system_completion(pool, ModelSlot::Lite, TITLE_FEATURE, "", &format!("{TITLE_PROMPT}{numbered}"), Thinking::Low, 0.0).await?;
    for (n, title) in parse_titles(&raw) {
        let Some(&h) = n.checked_sub(1).and_then(|n| headings.get(n)) else { continue };
        if invented_name(&title, input, known).is_none() && names_owner(&title, input).is_none() {
            items[h] = Item::Heading(title);
        }
    }
    Ok(())
}

/// The titles in the model's reply, by item number. A title is one line of
/// text with no heading marks; anything else is left out.
fn parse_titles(raw: &str) -> Vec<(usize, String)> {
    let parsed: Vec<serde_json::Value> = raw
        .find('[')
        .and_then(|s| raw.rfind(']').map(|e| &raw[s..=e]))
        .and_then(|j| serde_json::from_str(j).ok())
        .unwrap_or_default();
    parsed
        .iter()
        .filter_map(|v| {
            let n = v.get("i")?.as_u64()? as usize;
            let title = v.get("title")?.as_str()?.trim().trim_start_matches('#').trim().trim_end_matches('.').to_string();
            (!title.is_empty() && !title.contains('\n') && title.split_whitespace().count() <= 8).then_some((n, title))
        })
        .collect()
}

// ── Markdown ───────────────────────────────────────────────────────────────

fn evidence_label(tag: &str, input: &DayInput) -> Option<(String, String)> {
    let tag = resolved_tag(tag, input);
    let tag = tag.as_str();
    if let Some(t) = tag.strip_prefix("msg ") {
        let m = input.messages.iter().find(|m| m.hm == t)?;
        Some((format!("Message · {}", twelve_hour(t)), format!("data_communication_message:{}", m.id)))
    } else if let Some(t) = tag.strip_prefix("chat ") {
        Some((format!("Chat · {}", twelve_hour(t)), String::new()))
    } else {
        let c = input.chunks.iter().find(|c| c.hm == tag)?;
        let kind = if c.meeting.is_some() { "Meeting" } else { "Recording" };
        Some((format!("{kind} · {}", twelve_hour(tag)), format!("data_communication_transcription:{}", c.id)))
    }
}

fn twelve_hour(hm: &str) -> String {
    let mut parts = hm.split(':');
    let h: u32 = parts.next().and_then(|h| h.parse().ok()).unwrap_or(0);
    let m = parts.next().unwrap_or("00");
    let (h12, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{h12}:{m} {ap}")
}

/// The finished page: Abstract, sections, tables, figures, and their
/// footnotes. Evidence footnotes (`ev-N`) close the sentence they support;
/// the section time spans (`cx-N`) are drawn in the margin; each figure closes
/// the section that holds its time.
pub(crate) fn render(
    items: &[Item],
    keep: &HashMap<usize, bool>,
    input: &DayInput,
    known: &BTreeSet<String>,
    figures: &[Figure],
) -> String {
    let mut out = String::new();
    let mut notes: Vec<String> = Vec::new();
    let mut ev_n = 0usize;
    let mut cx_n = 0usize;
    let mut para: Option<usize> = None;
    let mut current = String::new();

    // Section time spans from the kept sentences' transcript tags, and the
    // wider bounds, messages included, that place a figure.
    let mut heading_spans: HashMap<usize, (String, String)> = HashMap::new();
    let mut bounds: Vec<(usize, (String, String))> = Vec::new();
    let mut open: Option<usize> = None;
    let widen = |span: &mut (String, String), t: &str| {
        if t < span.0.as_str() { span.0 = t.to_string(); }
        if t > span.1.as_str() { span.1 = t.to_string(); }
    };
    for (k, item) in items.iter().enumerate() {
        match item {
            Item::Heading(_) => open = Some(k),
            Item::Sentence { tags, .. } | Item::Table { tags, .. } if keep.get(&k).copied().unwrap_or(matches!(item, Item::Table { .. })) => {
                if let Some(h) = open {
                    for t in tags.iter().filter(|t| t.len() == 5 && t.as_bytes()[2] == b':') {
                        widen(heading_spans.entry(h).or_insert((t.clone(), t.clone())), t);
                    }
                    for t in tags.iter().map(|t| t.strip_prefix("msg ").unwrap_or(t)).filter(|t| t.len() == 5 && t.as_bytes()[2] == b':') {
                        match bounds.last_mut() {
                            Some((at, span)) if *at == h => widen(span, t),
                            _ => bounds.push((h, (t.to_string(), t.to_string()))),
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut placed: HashMap<Option<usize>, Vec<&Figure>> = HashMap::new();
    for f in figures {
        placed.entry(section_for(&f.at, &bounds)).or_default().push(f);
    }
    for v in placed.values_mut() {
        v.sort_by(|a, b| a.at.cmp(&b.at));
    }
    let close_section = |out: &mut String, section: Option<usize>| {
        for f in placed.get(&section).into_iter().flatten() {
            out.push_str(&f.markdown());
            out.push_str("\n\n");
        }
    };

    let flush = |out: &mut String, current: &mut String| {
        if !current.trim().is_empty() {
            out.push_str(current.trim());
            out.push_str("\n\n");
        }
        current.clear();
    };

    let mut section: Option<usize> = None;
    for (k, item) in items.iter().enumerate() {
        match item {
            // The Abstract's kept sentences make one paragraph, without
            // footnotes: it is the line read most and stays plain.
            Item::Abstract(a) => {
                if invented_name(a, input, known).is_some() || names_owner(a, input).is_some() {
                    continue;
                }
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(&untagged(a));
                if !matches!(items.get(k + 1), Some(Item::Abstract(_))) {
                    flush(&mut out, &mut current);
                }
            }
            Item::Heading(h) => {
                flush(&mut out, &mut current);
                if section.is_some() {
                    close_section(&mut out, section);
                }
                section = Some(k);
                para = None;
                match heading_spans.get(&k) {
                    Some((a, b)) => {
                        cx_n += 1;
                        let span = if a == b { twelve_hour(a) } else { format!("{}–{}", twelve_hour(a), twelve_hour(b)) };
                        out.push_str(&format!("## {h}[^cx-{cx_n}]\n\n"));
                        notes.push(format!("[^cx-{cx_n}]: {span}"));
                    }
                    None => out.push_str(&format!("## {h}\n\n")),
                }
            }
            Item::Table { text, tags } => {
                flush(&mut out, &mut current);
                para = None;
                out.push_str(text);
                out.push('\n');
                if let Some((label, r)) = tags.iter().find_map(|t| evidence_label(t, input)) {
                    ev_n += 1;
                    out.push_str(&format!("\n[^ev-{ev_n}]\n"));
                    notes.push(format!("[^ev-{ev_n}]: {label} · {r}"));
                }
                out.push('\n');
            }
            Item::Sentence { para: p, text, tags } => {
                if !stays(k, item, keep, input, known) {
                    continue;
                }
                if para != Some(*p) {
                    flush(&mut out, &mut current);
                    para = Some(*p);
                }
                let mut s = untagged(text);
                if let Some((label, r)) = tags.iter().find_map(|t| evidence_label(t, input)) {
                    ev_n += 1;
                    s.push_str(&format!("[^ev-{ev_n}]"));
                    notes.push(format!("[^ev-{ev_n}]: {label}{}", if r.is_empty() { String::new() } else { format!(" · {r}") }));
                }
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(&s);
            }
        }
    }
    flush(&mut out, &mut current);
    close_section(&mut out, section);
    if section.is_some() {
        // Sections whose sentences cite no time leave their figures unplaced.
        close_section(&mut out, None);
    }
    // A heading whose every sentence was deleted is a heading over nothing.
    let lines: Vec<&str> = out.lines().collect();
    let mut cleaned = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with("## ") && lines[i + 1..].iter().find(|x| !x.trim().is_empty()).map_or(true, |n| n.starts_with("## ")) {
            continue;
        }
        cleaned.push(*l);
    }
    let mut md = cleaned.join("\n").trim().to_string();
    if !notes.is_empty() {
        md.push_str("\n\n");
        md.push_str(&notes.join("\n"));
    }
    md.push('\n');
    md
}

// ── The dateline's facts ───────────────────────────────────────────────────

/// The day's facts for the dateline above its title. Deterministic only: an
/// absent fact is `None` or empty, and the page omits it rather than guessing.
#[derive(Debug, serde::Serialize)]
pub struct DayFacts {
    pub temperature_high_c: Option<f64>,
    pub temperature_low_c: Option<f64>,
    /// Minutes the microphone was recording, silence included.
    pub recorded_minutes: i64,
    /// Recorded stretches, merged, as `[start, end]` instants.
    pub coverage: Vec<[DateTime<Utc>; 2]>,
    /// How long the day was: 1440 minutes, or 1380/1500 on a daylight-saving change.
    pub day_minutes: i64,
    /// The kinds of record this server was collecting around the day, and
    /// whether each has anything on the day. The page's completeness is the
    /// share that do.
    pub sources: Vec<DaySourceKind>,
}

/// One kind of record (a registry record type's day source) on a day.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct DaySourceKind {
    /// The registry's source type, which the page names ("message").
    pub source_type: String,
    /// The day has at least one record of this kind.
    pub present: bool,
}

/// How far back a kind of record counts as one this server collects.
const COLLECTING_DAYS: i32 = 30;

/// Every kind of record with a row on the day or in the [`COLLECTING_DAYS`]
/// before it, in registry order, and whether the day has one. A kind nothing
/// has reported for a month is not expected of the day, so it is left out.
async fn day_source_kinds(pool: &PgPool, start: &str, end: &str) -> Result<Vec<DaySourceKind>> {
    let mut out: Vec<DaySourceKind> = Vec::new();
    for ont in virtues_registry::record_types::registered_record_types() {
        let Some(cfg) = &ont.day_source else { continue };
        if out.iter().any(|k| k.source_type == cfg.source_type) {
            continue;
        }
        let query = format!(
            "SELECT EXISTS (SELECT 1 FROM {table} t WHERE t.{ts} >= $1::timestamptz AND t.{ts} < $2::timestamptz {extra}), \
                    EXISTS (SELECT 1 FROM {table} t WHERE t.{ts} >= $1::timestamptz - make_interval(days => $3) \
                            AND t.{ts} < $1::timestamptz {extra})",
            table = ont.table_name,
            ts = ont.timestamp_column,
            extra = cfg.extra_where.unwrap_or(""),
        );
        let (present, lately): (bool, bool) =
            sqlx::query_as(&query).bind(start).bind(end).bind(COLLECTING_DAYS).fetch_one(pool).await?;
        if present || lately {
            out.push(DaySourceKind { source_type: cfg.source_type.to_string(), present });
        }
    }
    Ok(out)
}

/// Recorded spans closer than this are one stretch on the strip.
const COVERAGE_MERGE_MIN: i64 = 10;

pub async fn day_facts(pool: &PgPool, date: NaiveDate) -> Result<DayFacts> {
    let day_tz = crate::timezone::day_timezone(pool, date).await?;
    let (start, end) = super::day_summary::day_boundaries_utc(date, Some(&day_tz));
    let (day_start, day_end) = super::day_summary::day_bounds(date, Some(&day_tz));
    let day_minutes = (day_end - day_start).num_minutes();

    let (high, low): (Option<f64>, Option<f64>) = sqlx::query_as(
        "SELECT max(temperature_c)::float8, min(temperature_c)::float8 FROM data_environment_weather \
         WHERE occurred_at >= $1::timestamptz AND occurred_at < $2::timestamptz AND NOT is_forecast",
    )
    .bind(&start)
    .bind(&end)
    .fetch_one(pool)
    .await?;

    // Recorded minutes measure this server's own audio, so a meeting tool's
    // transcript (`transcript::MEETING_TABLE`) is not counted.
    let spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT started_at, COALESCE(ended_at, started_at + interval '5 minutes') \
         FROM data_communication_transcription \
         WHERE started_at >= $1::timestamptz AND started_at < $2::timestamptz \
           AND source_table <> 'meeting' \
         ORDER BY started_at",
    )
    .bind(&start)
    .bind(&end)
    .fetch_all(pool)
    .await?;
    let mut coverage: Vec<[DateTime<Utc>; 2]> = Vec::new();
    for (s, e) in spans {
        match coverage.last_mut() {
            Some(last) if (s - last[1]).num_minutes() <= COVERAGE_MERGE_MIN => last[1] = last[1].max(e),
            _ => coverage.push([s, e]),
        }
    }
    let recorded_minutes = coverage.iter().map(|[s, e]| (*e - *s).num_minutes()).sum();

    let sources = day_source_kinds(pool, &start, &end).await?;
    Ok(DayFacts { temperature_high_c: high, temperature_low_c: low, recorded_minutes, coverage, day_minutes, sources })
}

// ── Similar days ───────────────────────────────────────────────────────────

/// A day whose page reads like this one's.
#[derive(Debug, serde::Serialize)]
pub struct SimilarDay {
    pub date: NaiveDate,
    /// The page's first paragraph (its Abstract), markdown.
    pub abstract_md: String,
    pub similarity: f64,
}

/// Days whose pages sit nearest this one's, by the embedding of each page's
/// opening chunk — the Abstract and the start of the first section, which is
/// where a page says what its day was. The days on either side are left out:
/// the page already links them.
pub async fn similar_days(pool: &PgPool, date: NaiveDate, limit: i64) -> Result<Vec<SimilarDay>> {
    let rows: Vec<(NaiveDate, String, f64)> = sqlx::query_as(
        "WITH me AS ( \
             SELECT v.embedding FROM wiki_days d \
             JOIN wiki_articles a ON a.subject_type = 'day' AND a.subject_id = d.id \
             JOIN search_embeddings e ON e.source_table = 'app_pages' AND e.record_id = a.page_id AND e.chunk_index = 0 \
             JOIN search_vectors v ON v.embedding_id = e.id \
             WHERE d.date = $1 LIMIT 1) \
         SELECT d.date, pg.content, (1 - (v.embedding <=> me.embedding))::float8 \
         FROM me, search_embeddings e \
         JOIN search_vectors v ON v.embedding_id = e.id \
         JOIN wiki_articles a ON a.page_id = e.record_id AND a.subject_type = 'day' \
         JOIN wiki_days d ON d.id = a.subject_id \
         JOIN app_pages pg ON pg.id = a.page_id \
         WHERE e.source_table = 'app_pages' AND e.chunk_index = 0 AND pg.deleted_at IS NULL \
           AND d.date NOT BETWEEN $1 - 1 AND $1 + 1 \
         ORDER BY v.embedding <=> me.embedding \
         LIMIT $2",
    )
    .bind(date)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(date, content, similarity)| SimilarDay {
            date,
            abstract_md: crate::api::day_memory::abstract_of(&content).to_string(),
            similarity,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn input() -> DayInput {
        let t = |h, m| Utc.with_ymd_and_hms(2026, 1, 7, h, m, 0).unwrap();
        DayInput {
            user_prompt: String::new(),
            chunks: vec![
                Chunk { id: "tr_a".into(), start: t(17, 14), end: t(17, 19), hm: "17:14".into(), text: "[Speaker 1]: cross Fifth and Main, Nick".into(), meeting: None, session: None },
                Chunk { id: "tr_b".into(), start: t(17, 39), end: t(17, 44), hm: "17:39".into(), text: "[Speaker 2]: which way is the station?".into(), meeting: None, session: None },
            ],
            messages: vec![
                msg("msg_1", "th_dad", "19:40", "you", "home, walked the dog", true),
                msg("msg_2", "th_nick", "21:44", "Nick", "Did you get home safe?", false),
                msg("msg_3", "th_nick", "21:45", "you", "Yes, thank you", true),
                msg("msg_4", "th_nick", "21:47", "Nick", "Good. Sleep well", false),
                msg("msg_5", "th_group", "21:45", "Ana Ruiz", "who has the keys", false),
            ],
            people: vec![Person { id: "person_n".into(), name: "Nick".into() }],
            writer_context: String::new(),
            owner: vec!["David Okafor".into(), "David".into()],
            thread_with: HashMap::from([("th_nick".to_string(), "Nick".to_string())]),
        }
    }

    #[test]
    fn splits_the_draft_into_its_parts() {
        let draft = "Abstract: The day was [Nick](/person/person_n) and a long walk. [17:14]\n\n## The walk home\n\nYou crossed Fifth and Main [17:14]. You got home. [msg 19:40]\n\n| Question | Answer |\n|---|---|\n| Station? | Left |\n\n[17:39]";
        let items = split_items(draft);
        assert!(matches!(&items[0], Item::Abstract(a) if a.contains("long walk")));
        assert_eq!(items[1], Item::Heading("The walk home".into()));
        assert!(matches!(&items[2], Item::Sentence { tags, .. } if tags == &vec!["17:14".to_string()]));
        assert!(matches!(&items[3], Item::Sentence { tags, .. } if tags == &vec!["msg 19:40".to_string()]));
        assert!(matches!(&items[4], Item::Table { tags, .. } if tags == &vec!["17:39".to_string()]));
    }

    #[test]
    fn a_tag_inside_a_sentence_does_not_split_it() {
        let items = split_items("Abstract: A day. [msg 19:40]\n\n## Dinner\n\nYou had a gift for Nick [msg 21:44], and he was free after five. [msg 21:45] He said yes. [msg 21:47]");
        let sentences: Vec<&Item> = items.iter().filter(|i| matches!(i, Item::Sentence { .. })).collect();
        assert_eq!(sentences.len(), 2, "{items:?}");
        assert!(
            matches!(sentences[0], Item::Sentence { text, tags, .. } if text.ends_with("after five. [msg 21:45]") && tags == &vec!["msg 21:44".to_string(), "msg 21:45".to_string()]),
            "{items:?}"
        );
        // Deleted, the sentence goes whole: no ", and he was free" is left behind.
        let mut keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let k = items.iter().position(|i| matches!(i, Item::Sentence { text, .. } if text.contains("gift"))).unwrap();
        keep.insert(k, false);
        let inp = input();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[]);
        assert!(!md.contains("free after five") && !md.contains(", and"), "{md}");
        assert!(md.contains("He said yes."), "{md}");
    }

    #[test]
    fn a_tag_before_a_new_sentence_still_ends_the_first() {
        let items = split_items("## Walk\n\nYou crossed Fifth and Main [17:14] You got home. [msg 19:40]");
        let texts: Vec<String> = items.iter().filter_map(|i| match i { Item::Sentence { text, .. } => Some(text.clone()), _ => None }).collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].starts_with("You crossed") && texts[1].starts_with("You got home"), "{texts:?}");
    }

    #[test]
    fn a_bare_time_after_a_message_tag_is_a_message() {
        assert_eq!(parse_tags("msg 21:44, 21:45"), vec!["msg 21:44".to_string(), "msg 21:45".to_string()]);
        assert_eq!(parse_tags("17:14, msg 19:40"), vec!["17:14".to_string(), "msg 19:40".to_string()]);
    }

    #[test]
    fn the_check_reads_a_cited_message_with_its_thread_around_it() {
        let ev = evidence_for(&["msg 21:45".to_string()], &input());
        // 21:45 holds a message in Nick's thread and one in the group's.
        assert!(ev.contains("MESSAGES AT 21:45:\n21:45 you (in the thread with Nick): Yes, thank you\n21:45 Ana Ruiz: who has the keys"), "{ev}");
        assert!(ev.contains("context only):\n21:44 Nick (in the thread with Nick): Did you get home safe?\n21:47 Nick (in the thread with Nick): Good. Sleep well"), "{ev}");
        assert!(!ev.contains("walked the dog"), "another thread's messages are not context: {ev}");
    }

    #[test]
    fn a_day_with_no_moments_is_told_to_the_writer_as_the_abstract_alone() {
        let brief = parse_brief(r#"{"size": "short", "lede": "A quiet day at home.", "moments": []}"#).expect("parses");
        let p = writer_prompt(&brief, &input());
        assert!(p.contains("<lede>\nA quiet day at home.") && p.contains("None. Nothing from this day needs more than the Abstract."), "{p}");
        assert!(moment_passages(&brief, &input()).is_empty());
    }

    #[test]
    fn a_bare_time_no_recording_holds_is_read_as_its_message() {
        let inp = input();
        assert_eq!(resolved_tag("19:40", &inp), "msg 19:40");
        assert_eq!(resolved_tag("17:14", &inp), "17:14", "a recording at that time keeps the tag");
        assert!(evidence_for(&["19:40".to_string()], &inp).contains("walked the dog"));
        assert!(evidence_label("19:40", &inp).is_some_and(|(label, _)| label.starts_with("Message")));
    }

    #[test]
    fn a_paragraph_on_the_line_after_its_heading_is_still_checked_sentences() {
        let items = split_items("Abstract: A walk. [17:14]\n\n## The walk home\nYou crossed Fifth and Main. [17:14] You got home. [msg 19:40]");
        assert_eq!(items[1], Item::Heading("The walk home".into()));
        assert!(matches!(&items[2], Item::Sentence { text, tags, .. } if text.starts_with("You crossed") && tags == &vec!["17:14".to_string()]), "{items:?}");
        assert!(matches!(&items[3], Item::Sentence { tags, .. } if tags == &vec!["msg 19:40".to_string()]), "{items:?}");
    }

    #[test]
    fn a_full_pages_section_keeps_one_sentence_from_messages() {
        let items = split_items(
            "Abstract: A walk and a quiet night. [17:14]\n\n## The walk home\n\nYou crossed Fifth and Main. [17:14] Nick checked you got home. [msg 21:44] You said yes. [msg 21:45] He said good night. [21:47]\n\n## The evening\n\nYou walked the dog. [msg 19:40] You asked the way to the station. [17:39]",
        );
        let inp = input();
        let mut keep = sourced(&items, &inp);
        one_message_sentence_a_section(&items, &mut keep, &inp);
        let kept: Vec<&str> = items
            .iter()
            .enumerate()
            .filter_map(|(k, item)| match item {
                Item::Sentence { text, .. } if keep.get(&k).copied().unwrap_or(false) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        // The first sentence from messages stays in each section; a bare time
        // that is a message's counts as one; a recording's sentence is untouched.
        assert_eq!(
            kept,
            vec![
                "You crossed Fifth and Main. [17:14]",
                "Nick checked you got home. [msg 21:44]",
                "You walked the dog. [msg 19:40]",
                "You asked the way to the station. [17:39]",
            ],
            "{items:?}"
        );
    }

    #[test]
    fn a_short_page_keeps_each_sentence_that_cites_the_record() {
        let items = split_items("Abstract: A quiet day. [msg 19:40]\n\nYou walked the dog. [msg 19:40] Nick checked you got home. [21:44] You flew to Denver. [msg 03:00] You slept.");
        let keep = sourced(&items, &input());
        let kept: Vec<bool> = (0..items.len()).filter_map(|k| keep.get(&k).copied()).collect();
        // The message at 19:40; a bare time that is a message's; a time the day lacks; no tag.
        assert_eq!(kept, vec![true, true, false, false], "{items:?}");
        let inp = input();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[]);
        assert!(md.contains("You walked the dog.[^ev-1] Nick checked you got home.[^ev-2]"), "{md}");
        assert!(!md.contains("Denver") && !md.contains("slept"), "{md}");
    }

    #[test]
    fn a_span_copied_from_the_shape_never_prints() {
        assert_eq!(untagged("You were at Nick's place [09:40–10:00, 10:10–10:15]. You left."), "You were at Nick's place. You left.");
        assert_eq!(untagged("You left [msg 10:12]."), "You left.");
    }

    #[test]
    fn a_day_of_texts_gets_a_short_page_whatever_the_scout_says() {
        let mut inp = input();
        let brief = |size: &str| Brief { asked_size: size.into(), lede: "Dinner plans.".into(), moments: (0..6).map(|n| Moment { title: format!("m{n}"), why: "w".into(), at: vec!["msg 21:44".into()] }).collect(), ..Default::default() };
        // The fixture's recordings are a few words each: no conversation to write scenes from.
        assert_eq!(brief("full").size(&inp), Size::Short);
        let p = writer_prompt(&brief("full"), &inp);
        assert!(p.contains("<size>\nshort"), "{p}");
        assert_eq!(p.matches("### ").count(), 6, "a short page keeps every moment, so the writer chooses: {p}");

        inp.chunks[0].text = "[Speaker 1]: ".to_string() + &"we walked the long way round the park and talked about the move ".repeat(8);
        assert_eq!(brief("full").size(&inp), Size::Full);
        assert_eq!(brief("short").size(&inp), Size::Short);
        assert_eq!(brief("").size(&inp), Size::Short, "a brief that names no size is short");
    }

    #[test]
    fn renders_evidence_and_section_spans_as_footnotes() {
        let items = split_items("Abstract: A walk. [17:14]\n\n## The walk home\n\nYou crossed Fifth and Main. [17:14] You got home. [msg 19:40]");
        let keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let inp = input();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[]);
        assert!(md.starts_with("A walk.\n\n## The walk home[^cx-1]"), "{md}");
        assert!(md.contains("You crossed Fifth and Main.[^ev-1] You got home.[^ev-2]"), "{md}");
        assert!(md.contains("[^ev-1]: Recording · 5:14 PM · data_communication_transcription:tr_a"), "{md}");
        assert!(md.contains("[^ev-2]: Message · 7:40 PM · data_communication_message:msg_1"), "{md}");
        assert!(md.contains("[^cx-1]: 5:14 PM"), "{md}");
    }

    #[test]
    fn deleted_sentences_and_empty_sections_leave_no_trace() {
        let items = split_items("Abstract: A day. [17:14]\n\n## The shop\n\nYou bought a hat. [17:39]\n\n## The walk\n\nYou crossed Fifth and Main. [17:14]");
        let mut keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        keep.insert(2, false); // "You bought a hat." failed its check
        let inp = input();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[]);
        assert!(!md.contains("The shop"), "{md}");
        assert!(!md.contains("hat"), "{md}");
        assert!(md.contains("## The walk"), "{md}");
    }

    #[test]
    fn an_invented_full_name_removes_its_sentence() {
        let inp = input();
        let known = known_names(&inp);
        assert_eq!(invented_name("You met Nick at Fifth.", &inp, &known), None);
        assert_eq!(invented_name("You met Margaret Thornbury.", &inp, &known).as_deref(), Some("Margaret Thornbury"));
        // The record wrote it in lowercase ("home, walked the dog"); capitals are not a new person.
        assert_eq!(invented_name("You walked the Dog Home.", &inp, &known), None);
        assert!(invented_name("You texted [Dave](/person/person_x).", &inp, &known).is_some());
    }

    #[test]
    fn an_invented_name_in_the_abstract_loses_only_its_sentence() {
        let items = split_items("Abstract: You walked home with [Nick](/person/person_n). [17:14] You met Margaret Thornbury. [17:39] It rained. [17:14]\n\n## The walk\n\nYou crossed Fifth and Main. [17:14]");
        assert!(matches!(&items[1], Item::Abstract(a) if a.contains("Margaret")));
        let keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let inp = input();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[]);
        assert!(md.starts_with("You walked home with [Nick](/person/person_n). It rained.\n\n## The walk"), "{md}");
    }

    #[test]
    fn a_brief_survives_fences_and_prose_around_it() {
        let raw = "Here it is:\n```json\n{\"lede\": \"A walk.\", \"moments\": [{\"title\": \"Home\", \"why\": \"w\", \"at\": [\"17:14\"]}]}\n```";
        let b = parse_brief(raw).expect("parses");
        assert_eq!(b.lede, "A walk.");
        assert_eq!(b.moments[0].at, vec!["17:14".to_string()]);
        assert!(parse_brief("no json at all").is_none());
    }

    #[test]
    fn the_writer_gets_each_moment_word_for_word_and_nothing_invented() {
        let mut inp = input();
        inp.writer_context = "# Wednesday\n\n".into();
        let brief = Brief {
            lede: "A walk.".into(),
            moments: vec![
                Moment { title: "The corner".into(), why: "w".into(), at: vec!["17:14".into(), "17:14".into(), "msg 19:40".into(), "03:00".into()] },
                Moment { title: "Nothing there".into(), why: "w".into(), at: vec!["04:00".into()] },
            ],
            ..Default::default()
        };
        let p = writer_prompt(&brief, &inp);
        assert!(p.starts_with("# Wednesday"), "{p}");
        assert!(p.contains("[17:14] [Speaker 1]: cross Fifth and Main, Nick"), "{p}");
        assert!(p.contains("[msg 19:40] you: home, walked the dog"), "{p}");
        assert_eq!(p.matches("[17:14]").count(), 1, "a repeated time is one passage: {p}");
        assert!(!p.contains("03:00") && !p.contains("Nothing there"), "times the record lacks, and a moment left empty, are dropped: {p}");
    }

    #[test]
    fn gaps_name_the_silences() {
        let t = |h, m| Utc.with_ymd_and_hms(2026, 1, 7, h, m, 0).unwrap();
        let g = gaps(&[(t(7, 46), t(8, 41)), (t(16, 59), t(17, 4))], None);
        assert!(g.contains("between 08:41 and 16:59"));
        assert!(g.starts_with("- Nothing was recorded before 07:46."));
    }

    fn msg(id: &str, thread: &str, hm: &str, who: &str, body: &str, from_me: bool) -> Msg {
        Msg { id: id.into(), thread: thread.into(), hm: hm.into(), who: who.into(), body: body.into(), from_me }
    }

    fn field<'a>(f: &'a Figure, key: &str) -> &'a str {
        f.fields.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str()).unwrap_or("")
    }

    fn quote(text: &str, tag: &str) -> FigureDraft {
        FigureDraft::Quote { text: text.into(), tags: vec![tag.into()] }
    }

    fn exchange(tags: &[&str]) -> FigureDraft {
        FigureDraft::Exchange { tags: tags.iter().map(|t| t.to_string()).collect() }
    }

    /// The input with one recorded conversation at the table.
    fn with_table_talk() -> DayInput {
        let t = |h, m| Utc.with_ymd_and_hms(2026, 1, 7, h, m, 0).unwrap();
        let mut inp = input();
        inp.chunks.push(Chunk {
            id: "tr_c".into(),
            start: t(15, 42),
            end: t(15, 47),
            hm: "15:42".into(),
            text: "[Speaker]: There's no rye left at Mossy Godwit.  Wasn't it delivered\nthis morning? [Speaker]: Not today.".into(),
            meeting: None,
            session: None,
        });
        inp
    }

    #[test]
    fn a_conversation_is_the_audio_session_that_holds_its_chunks() {
        let t = |h, m| Utc.with_ymd_and_hms(2026, 1, 7, h, m, 0).unwrap();
        let chunk = |id: &str, h, m, session: Option<&str>| Chunk {
            id: id.into(),
            start: t(h, m),
            end: t(h, m + 5),
            hm: format!("{h:02}:{m:02}"),
            text: "[Speaker]: an invented line about the garden".into(),
            meeting: None,
            session: session.map(Into::into),
        };
        // Twenty minutes apart in one session is one conversation; five minutes
        // apart across two sessions is two; a chunk no session holds stands alone.
        let chunks = vec![
            chunk("a", 9, 0, Some("aud_1")),
            chunk("b", 9, 25, Some("aud_1")),
            chunk("c", 9, 35, Some("aud_2")),
            chunk("d", 9, 45, None),
        ];
        let block = conversations_block(&chunks);
        assert!(block.contains("## Conversation 09:00–09:25"), "{block}");
        assert!(block.contains("## Conversation 09:35–09:35"), "{block}");
        assert_eq!(block.matches("## Conversation").count(), 3, "{block}");
    }

    #[test]
    fn a_meeting_stands_alone_and_is_labeled_as_one() {
        let t = |h, m| Utc.with_ymd_and_hms(2026, 1, 7, h, m, 0).unwrap();
        let audio = |id: &str, h, m| Chunk {
            id: id.into(),
            start: t(h, m),
            end: t(h, m + 5),
            hm: format!("{h:02}:{m:02}"),
            text: "[Speaker]: the train was late again".into(),
            meeting: None,
            // One audio session around the meeting: still not merged across it.
            session: Some("aud_1".into()),
        };
        let meeting = Chunk {
            id: "tr_m".into(),
            start: t(10, 6),
            end: t(10, 40),
            hm: "10:06".into(),
            text: "[David Okafor]: Let's move the launch to Thursday. [Nick]: Fine by me.".into(),
            meeting: Some(meeting_name(Some("Launch review".into()), "fathom")),
            session: None,
        };
        let chunks = vec![audio("tr_a", 10, 0), meeting, audio("tr_b", 10, 41)];
        let block = conversations_block(&chunks);
        assert!(block.contains("## Meeting 10:06: Launch review, from Fathom\n### [10:06]"), "{block}");
        assert_eq!(block.matches("## Conversation").count(), 2, "the audio on either side is not merged across it: {block}");

        let mut inp = input();
        inp.chunks = chunks;
        assert_eq!(evidence_label("10:06", &inp).unwrap().0, "Meeting · 10:06 AM");
        assert_eq!(evidence_label("10:00", &inp).unwrap().0, "Recording · 10:00 AM");
        assert_eq!(meeting_name(None, "granola"), "a meeting, from Granola");
    }

    #[test]
    fn the_figure_line_leaves_the_prose() {
        let (prose, fig) = take_figure("Abstract: A walk. [17:14]\n\n## The walk\n\nYou crossed. [17:14]\n\nQuote: “There’s no rye left at Mossy Godwit.” [15:42]");
        assert!(!prose.contains("Quote") && prose.ends_with("You crossed. [17:14]\n"), "{prose}");
        assert_eq!(fig, Some(quote("There’s no rye left at Mossy Godwit.", "15:42")));
        let (_, ex) = take_figure("Abstract: A walk. [17:14]\n\n**Exchange:** [msg 21:44] [msg 21:45, msg 21:44]");
        assert_eq!(ex, Some(exchange(&["msg 21:44", "msg 21:45"])), "each time once, in order");
        // A figure line that doesn't read still leaves the prose, and is no figure.
        let (prose, none) = take_figure("Abstract: A walk. [17:14]\n\nExchange: [17:14] [msg 19:40]");
        assert_eq!(none, None);
        assert!(!prose.contains("Exchange"), "{prose}");
    }

    #[test]
    fn a_quote_is_kept_only_word_for_word() {
        let inp = with_table_talk();
        // Curly quotes, the writer's veil marks and the record's line break are not words.
        let f = verify_figure(&quote("There’s no rye left at ⟦Mossy Godwit⟧. Wasn’t it delivered this morning?", "15:42"), &inp).expect("verbatim");
        assert_eq!(f.at, "15:42");
        assert_eq!(field(&f, "text"), "There’s no rye left at ⟦Mossy Godwit⟧. Wasn’t it delivered this morning?");
        assert_eq!(field(&f, "who"), "In a recording");
        assert_eq!(field(&f, "ref"), "data_communication_transcription:tr_c");
        assert_eq!(field(&f, "time"), "3:42 PM");
        // One word changed.
        assert!(verify_figure(&quote("There's no rye left at Mossy Heron. Wasn't it delivered this morning?", "15:42"), &inp).is_none());
        // The right words, cited to the wrong passage.
        assert!(verify_figure(&quote("There's no rye left at Mossy Godwit.", "17:14"), &inp).is_none());
        // Across a change of voice: the record never said it in one breath.
        assert!(verify_figure(&quote("Wasn't it delivered this morning? Not today.", "15:42"), &inp).is_none());
        // Too short to be a voice.
        assert!(verify_figure(&quote("Not today.", "15:42"), &inp).is_none());
    }

    #[test]
    fn a_quoted_message_says_who_sent_it() {
        let inp = input();
        let you = verify_figure(&quote("Yes, thank you", "msg 21:45"), &inp).expect("your message");
        assert_eq!((field(&you, "who"), field(&you, "ref")), ("You", "data_communication_message:msg_3"));
        let nick = verify_figure(&quote("Did you get home safe?", "msg 21:44"), &inp).expect("Nick's message");
        assert_eq!(field(&nick, "who"), "Nick");
        // A sender the day's people don't name is not named.
        let other = verify_figure(&quote("who has the keys", "msg 21:45"), &inp).expect("the group's message");
        assert_eq!((field(&other, "who"), field(&other, "ref")), ("In a message", "data_communication_message:msg_5"));
    }

    #[test]
    fn an_exchange_is_messages_in_a_row_from_one_thread() {
        let inp = input();
        let f = verify_figure(&exchange(&["msg 21:44", "msg 21:45"]), &inp).expect("one thread, in a row");
        assert_eq!(f.at, "21:44");
        assert_eq!(field(&f, "kind"), "thread");
        assert_eq!(field(&f, "refs"), "data_communication_message:msg_2, data_communication_message:msg_3");
        // 21:45 has a message in the group too; only Nick's thread holds both times.
        let f = verify_figure(&exchange(&["msg 21:45", "msg 21:44"]), &inp).expect("the thread with both");
        assert_eq!(field(&f, "refs"), "data_communication_message:msg_2, data_communication_message:msg_3");
        // No one thread holds 19:40 and 21:45.
        assert!(verify_figure(&exchange(&["msg 19:40", "msg 21:45"]), &inp).is_none(), "cross-thread");
        // 21:44 and 21:47 leave out the reply between them.
        assert!(verify_figure(&exchange(&["msg 21:44", "msg 21:47"]), &inp).is_none(), "not in a row");
        assert!(verify_figure(&exchange(&["msg 21:44"]), &inp).is_none(), "one message is no exchange");
    }

    /// A figure at a time of its own, to check where a figure is placed.
    fn placed(at: &str) -> Figure {
        Figure { at: at.into(), fields: vec![("kind", "thread".into()), ("refs", "data_communication_message:msg_1".into())] }
    }

    #[test]
    fn figures_close_the_section_that_holds_their_time() {
        let draft = "Abstract: A day. [17:14]\n\n## The corner\n\nYou crossed Fifth and Main. [17:14]\n\n## Home\n\nYou got home. [msg 19:40] Nick asked how it went. [msg 21:44]\n\nQuote: \"Did you get home safe?\" [msg 21:44]";
        let (prose, chosen) = take_figure(draft);
        let items = split_items(&prose);
        let keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let inp = input();
        let quote = verify_figure(&chosen.expect("a figure"), &inp).expect("verbatim");
        let md = render(&items, &keep, &inp, &known_names(&inp), &[quote, placed("17:30")]);
        let at = |s: &str| md.find(s).unwrap_or_else(|| panic!("{s} missing: {md}"));
        // 17:30 is after the corner's last time and before home began: the corner holds it.
        assert!(at("## The corner") < at("kind: thread") && at("kind: thread") < at("## Home"), "{md}");
        assert!(at("## Home") < at("kind: quote") && at("kind: quote") < at("[^ev-1]:"), "{md}");
        assert!(
            md.contains("Nick asked how it went.[^ev-3]\n\n```figure\nkind: quote\ntext: Did you get home safe?\nwho: Nick\nref: data_communication_message:msg_2\ntime: 9:44 PM\n```\n\n[^cx-1]: 5:14 PM\n[^ev-1]:"),
            "{md}"
        );
        assert!(md.contains("You crossed Fifth and Main.[^ev-1]\n\n```figure\nkind: thread\nrefs: data_communication_message:msg_1\n```\n\n## Home"), "{md}");
    }

    #[test]
    fn a_page_without_sections_ends_its_body_with_the_figure() {
        let items = split_items("Abstract: A walk. [17:14]\n\nYou walked the dog. [msg 19:40]");
        let keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let inp = input();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[placed("12:00")]);
        assert!(md.contains("You walked the dog.[^ev-1]\n\n```figure\nkind: thread\nrefs: data_communication_message:msg_1\n```\n\n[^ev-1]: Message"), "{md}");
    }

    #[test]
    fn earlier_pages_reach_the_writer_without_their_figures() {
        let page = "A day.\n\n## Home\n\nYou got home.[^ev-1]\n\n```figure\nkind: quote\ntext: Did you get home safe?\n```\n\nMore.\n\n[^ev-1]: Message · 9:44 PM";
        let s = strip_footnotes(page);
        assert!(!s.contains("figure") && !s.contains("safe") && !s.contains("[^"), "{s}");
        assert!(s.contains("You got home.") && s.contains("More."), "{s}");
    }

    /// A day page that has become a block page holds its export, which
    /// escapes what would read as markup and writes a hard line break as a
    /// `\` ending its line. The writer reads the page's words, as it read
    /// them before the page moved, and its source markers stay gone.
    #[test]
    fn an_earlier_page_reaches_the_writer_as_its_words_once_it_is_blocks() {
        let written = "You met Nick at the R&B night.[^ev-1] Your user_name was [Dad] on the list.\n\nA list:  \nmilk and eggs.\n\n[^ev-1]: Message · 9:44 PM";
        let export = "You met Nick at the R\\&B night.[^ev-1] Your user\\_name was \\[Dad\\] on the list.\n\n&#32;A list:\\\nmilk and eggs.\n\n[^ev-1]: Message · 9:44 PM\n";
        let words = |md: &str| earlier_page(md).split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(words(export), words(written));
        assert_eq!(words(export), "You met Nick at the R&B night. Your user_name was [Dad] on the list. A list: milk and eggs.");
    }

    #[test]
    fn folds_photos_and_skips_reactions() {
        assert_eq!(fold_photos("[Photo][Photo][Photo]"), "[3 photos]");
        assert!(is_reaction("Loved an image"));
        assert_eq!(clean_name("Nick 🌷"), "Nick");
    }

    /// The writer can only say "you" for the right voice if it knows the
    /// owner's name: someone who says it is someone else.
    #[test]
    fn the_owner_is_named_for_the_writer() {
        let b = you_block(&["David Okafor".into(), "David".into()]);
        assert!(b.contains("This is David Okafor's day (also David)"), "{b}");
        assert!(b.contains("A speaker who says \"David\" is someone else"), "{b}");
        assert_eq!(you_block(&[]), "", "no owner on record: nothing to say");
    }

    #[test]
    fn a_spoken_quote_may_drop_fillers_and_false_starts_but_nothing_else() {
        let said = "[Speaker]: It's, I want it back because it's a, it's like a calmer version of like the old night market.";
        assert!(said_cleanly("I want it back because it's a calmer version of the old night market.", said));
        // A word nobody said, or the words out of order, is not a quote.
        assert!(!said_cleanly("I need it back because it's a calmer version of the old night market.", said));
        assert!(!said_cleanly("A calmer version of the market, I want it back.", said));
        // Leaving out a word that carried meaning is rewording.
        assert!(!said_cleanly("I want it because it's a calmer version of the old night market.", said));
    }

    #[test]
    fn a_person_row_under_the_owners_name_is_the_owner() {
        let owner = vec!["David Okafor".to_string(), "David".to_string()];
        assert!(is_owner_name("david okafor", &owner));
        assert!(!is_owner_name("David", &owner), "a first name alone may be someone else");
        assert!(!is_owner_name("David Okafor", &[]), "no owner on record: nobody is left out");
    }

    #[test]
    fn a_sentence_naming_the_owner_as_someone_else_is_found() {
        let inp = input();
        assert_eq!(names_owner("You and ⟦David⟧ spent the day at the office.", &inp).as_deref(), Some("David"));
        assert_eq!(names_owner("You read David's notes.", &inp).as_deref(), Some("David"));
        assert_eq!(names_owner("You and [⟦David Okafor⟧](/person/person_x) had lunch.", &inp).as_deref(), Some("David Okafor"));
        assert_eq!(names_owner("You and Nick walked to Davidson Street.", &inp), None);
        // Another David in the day keeps his name on the page.
        let mut two = input();
        two.people.push(Person { id: "person_d".into(), name: "David Ruiz".into() });
        assert_eq!(names_owner("You and David had lunch.", &two), None);
    }

    #[test]
    fn a_sentence_naming_the_owner_leaves_the_page() {
        let items = split_items("Abstract: You and David spent the day out. [17:14]\n\n## The walk\n\nYou and David crossed Fifth and Main. [17:14] The two of you asked the way to the station. [17:39]");
        let inp = input();
        let keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let md = render(&items, &keep, &inp, &known_names(&inp), &[]);
        assert!(!md.contains("David"), "{md}");
        assert!(md.contains("asked the way to the station"), "{md}");
    }

    fn headings(items: &[Item]) -> Vec<&str> {
        items.iter().filter_map(|i| match i { Item::Heading(h) => Some(h.as_str()), _ => None }).collect()
    }

    #[test]
    fn sections_run_in_the_order_of_the_times_they_cite() {
        let items = split_items("Abstract: A day. [17:14]\n\n## Evening\n\nYou got home. [17:39] You sat down. [17:39]\n\n## Afternoon\n\nYou crossed Fifth and Main. [17:14] You waited at the light. [17:14]");
        let inp = input();
        let keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let (out, kept, changed) = arrange(&items, &keep, &inp, &known_names(&inp));
        assert_eq!(headings(&out), vec!["Afternoon", "Evening"]);
        assert!(changed.is_empty(), "nothing was deleted, so no title is asked for");
        assert!(matches!(&out[0], Item::Abstract(_)), "{out:?}");
        assert_eq!(kept.len(), out.len());
    }

    #[test]
    fn a_section_that_lost_a_sentence_asks_for_a_title_and_one_left_with_one_sentence_joins_its_neighbor() {
        let items = split_items("## A keyboard and a walk\n\nYou bought a keyboard. [17:14] You crossed Fifth and Main. [17:14] You waited at the light. [17:14]\n\n## The station\n\nYou asked the way. [17:39] You found the platform. [17:39]");
        let inp = input();
        let mut keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        let gone = |needle: &str| items.iter().position(|i| matches!(i, Item::Sentence { text, .. } if text.contains(needle))).unwrap();
        keep.insert(gone("keyboard"), false);
        let (out, _, changed) = arrange(&items, &keep, &inp, &known_names(&inp));
        assert_eq!(changed, vec![0], "the first section lost a sentence: {out:?}");
        assert!(!out.iter().any(|i| matches!(i, Item::Sentence { text, .. } if text.contains("keyboard"))));

        // The station keeps one sentence, so it joins the section before it.
        keep.insert(gone("platform"), false);
        let (out, _, changed) = arrange(&items, &keep, &inp, &known_names(&inp));
        assert_eq!(headings(&out), vec!["A keyboard and a walk"]);
        assert_eq!(changed, vec![0]);
        assert!(out.iter().any(|i| matches!(i, Item::Sentence { text, .. } if text.contains("asked the way"))), "{out:?}");
    }

    #[test]
    fn a_page_left_with_one_sentence_under_one_heading_loses_the_heading() {
        let items = split_items("Abstract: A day. [17:14]\n\n## The walk\n\nYou crossed Fifth and Main. [17:14] You flew to the moon. [17:14]");
        let inp = input();
        let mut keep: HashMap<usize, bool> = (0..items.len()).map(|k| (k, true)).collect();
        keep.insert(items.len() - 1, false);
        let (out, kept, changed) = arrange(&items, &keep, &inp, &known_names(&inp));
        assert!(headings(&out).is_empty() && changed.is_empty(), "{out:?}");
        let md = render(&out, &kept, &inp, &known_names(&inp), &[]);
        assert!(md.contains("You crossed Fifth and Main.[^ev-1]") && !md.contains("## "), "{md}");
    }

    #[test]
    fn a_title_reply_is_read_by_item_number() {
        let got = parse_titles("Here:\n[{\"i\": 2, \"title\": \"## The station.\"}, {\"i\": 1, \"title\": \"\"}, {\"i\": 3, \"title\": \"one two three four five six seven eight nine\"}]");
        assert_eq!(got, vec![(2, "The station".to_string())]);
        assert!(parse_titles("no json").is_empty());
    }

    #[test]
    fn the_check_reads_where_the_day_was_at_a_cited_time() {
        let brief = parse_brief(r#"{"size": "full", "shape": [
            {"from": "09:00", "to": "12:00", "where": "the garden", "with": "Nick", "what": "planting"},
            {"from": "17:00", "to": "18:00", "where": "a walk downtown", "with": "", "what": "walking home"}
        ], "lede": "x", "moments": []}"#).expect("parses");
        assert_eq!(day_then(&["17:14".to_string()], &brief.shape), "\n\nTHE DAY THEN:\n17:00–18:00: a walk downtown (walking home)");
        assert_eq!(day_then(&["msg 09:30".to_string(), "17:39".to_string()], &brief.shape).lines().count(), 5, "a message's time counts, and both stretches are given");
        assert!(day_then(&["09:30".to_string()], &brief.shape).contains("the garden, with Nick (planting)"));
        assert_eq!(day_then(&["13:00".to_string()], &brief.shape), "", "no stretch holds the time");
    }

}
