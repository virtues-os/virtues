//! Links from a conversation to the people, places, organizations and
//! objects it is about.
//!
//! Code finds the candidates before the read in [`super::summaries`]: people,
//! places and organizations whose name or an alias appears in the
//! conversation as a word, people whose first name appears capitalized when
//! no other person has that first name, and every object, because objects are few, named
//! by you, and mentioned by other words ("the car"). An object goes with the
//! sentence you wrote about it, so "the car" can be matched to "Blue Volvo:
//! our car". The people in the
//! conversation are left out; who sent and received each message is linked
//! already. The Lite read may choose only among the candidates, so it cannot
//! make up a subject or link to one that is not in the list.
//!
//! Each link it makes is a `wiki_refs` row on the session's table with role
//! `about` and the model's one-line reason. You can remove one from the
//! subject's page; the removal is kept in `wiki_ref_removals`, and a later
//! read of the same conversation does not link it again. A re-cut that drops
//! the conversation, or the words a link was written from, drops its links
//! (`carry::settle`).
//!
//! Rankings and counts of contact read only the roles code writes, never
//! `about` (agents/plan/resolution-pipeline-plan.md, decision 9).

use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::{PgConnection, PgPool, Row};

use crate::error::Result;

/// The role an about link has in `wiki_refs`.
pub const ROLE: &str = "about";

/// The most people, places and organizations one read is shown.
const NAMED_MAX: usize = 20;

/// The most objects one read is shown, most recently changed first.
const OBJECTS_MAX: usize = 20;

/// A name shorter than this is too likely to match an ordinary word.
const NAME_MIN_CHARS: usize = 3;

/// An alias you typed or answered may be this short ("tm"); you chose it.
/// The loader holds aliases from anywhere else to [`NAME_MIN_CHARS`].
const ALIAS_MIN_CHARS: usize = 2;

/// The longest reason kept, in characters.
const REASON_MAX: usize = 140;

/// The most of an object's own sentence the read is shown, in characters.
const SENTENCE_MAX: usize = 120;

/// A subject a conversation may be about, as the read is shown it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The schema's word: person, place, organization or object.
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    /// The sentence you wrote about an object, which says what it is when
    /// its name does not.
    pub sentence: Option<String>,
}

/// Every subject a conversation could be about, loaded once for a pass.
#[derive(Debug, Default)]
pub struct Subjects {
    named: Vec<Named>,
    objects: Vec<Candidate>,
    scoped: Vec<Scoped>,
    /// Capitalized first names two or more people have, and who has them.
    shared: std::collections::HashMap<String, Vec<String>>,
    /// `(name, person id)`: a name you said means you in conversations with
    /// that person, so it is never asked about there.
    yours_with: Vec<(String, String)>,
}

/// A capitalized first name in a conversation that several people have, and
/// who has it (agents/plan/name-resolution-plan.md, step 2).
#[derive(Debug, Clone, PartialEq)]
pub struct SharedName {
    pub word: String,
    pub people: Vec<String>,
}

/// An alias that holds only in conversations with one person
/// (agents/plan/name-resolution-plan.md, step 3).
#[derive(Debug)]
struct Scoped {
    entity_id: String,
    /// Lowercased.
    alias: String,
    with_person_id: String,
}

/// A person, place or organization and the words that offer it.
#[derive(Debug)]
struct Named {
    candidate: Candidate,
    /// Its name and aliases, lowercased.
    names: Vec<String>,
    /// A person's first name, capitalized, when no other person has it
    /// (agents/plan/name-resolution-plan.md, step 1).
    first: Option<String>,
}

/// A person's first name, capitalized, when their name has two or more words
/// and the first is a word of at least [`NAME_MIN_CHARS`] letters.
fn first_name(c: &Candidate) -> Option<String> {
    if c.kind != "person" {
        return None;
    }
    let mut words = c.name.split_whitespace();
    let first = words.next()?;
    words.next()?;
    capitalized(first)
}

/// A word as a first name is written: a capital, then lowercase. None for a
/// word under [`NAME_MIN_CHARS`] letters or with anything but letters in it.
fn capitalized(word: &str) -> Option<String> {
    if word.chars().count() < NAME_MIN_CHARS || !word.chars().all(char::is_alphabetic) {
        return None;
    }
    let mut letters = word.chars();
    let head = letters.next()?;
    Some(head.to_uppercase().chain(letters.flat_map(char::to_lowercase)).collect())
}

impl Subjects {
    /// Subjects from their names: each person, place or organization with
    /// its name and the aliases that hold everywhere, then the objects. A name
    /// shorter than [`NAME_MIN_CHARS`] or an alias shorter than
    /// [`ALIAS_MIN_CHARS`] is dropped, and a subject left with none is too. A
    /// person also goes by a first name no other person has.
    pub fn new(named: Vec<(Candidate, Vec<String>)>, objects: Vec<Candidate>) -> Self {
        let mut sharing: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (c, _) in &named {
            if let Some(first) = first_name(c) {
                *sharing.entry(first).or_default() += 1;
            }
        }
        let named = named
            .into_iter()
            .filter_map(|(c, aliases)| {
                let name = Some(c.name.trim().to_lowercase()).filter(|n| n.chars().count() >= NAME_MIN_CHARS);
                let mut names: Vec<String> = name
                    .into_iter()
                    .chain(aliases.iter().map(|a| a.trim().to_lowercase()).filter(|a| a.chars().count() >= ALIAS_MIN_CHARS))
                    .collect();
                names.sort();
                names.dedup();
                let first = first_name(&c).filter(|f| sharing.get(f) == Some(&1));
                (!names.is_empty()).then_some(Named { candidate: c, names, first })
            })
            .collect::<Vec<Named>>();
        let mut shared: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        for n in &named {
            if let Some(first) = first_name(&n.candidate).filter(|f| sharing.get(f).is_some_and(|k| *k > 1)) {
                shared.entry(first).or_default().push(n.candidate.id.clone());
            }
        }
        Self { named, objects, scoped: Vec::new(), shared, yours_with: Vec::new() }
    }

    /// Leave out your own first name. Someone writing to you uses it, so in
    /// one of your conversations it means you, whoever else has it: it offers
    /// no one and is never asked about.
    pub fn without_your_name(mut self, your_name: Option<&str>) -> Self {
        let Some(first) = your_name.and_then(|n| n.split_whitespace().next()).and_then(capitalized) else { return self };
        for n in &mut self.named {
            if n.first.as_deref() == Some(first.as_str()) {
                n.first = None;
            }
        }
        self.shared.remove(&first);
        self
    }

    /// The first names in `text`, written with a capital, that several people
    /// have. A name one of them has when they are in the conversation is
    /// theirs: their own name heads their messages, and someone writing to
    /// them uses it.
    pub fn shared_first_names(&self, text: &str, people_in_it: &[String]) -> Vec<SharedName> {
        let mut out: Vec<SharedName> = self
            .shared
            .iter()
            .filter(|(word, ids)| first_word_match(text, word).is_some() && !ids.iter().any(|id| people_in_it.contains(id)))
            .filter(|(word, _)| {
                let word = word.to_lowercase();
                !self.yours_with.iter().any(|(name, with)| *name == word && people_in_it.contains(with))
            })
            .map(|(word, ids)| SharedName { word: word.clone(), people: ids.clone() })
            .collect();
        out.sort_by(|a, b| a.word.cmp(&b.word));
        out
    }

    /// Add aliases that hold only with one person, as `(subject id, alias,
    /// person id)`. One whose subject is not among these subjects is ignored.
    pub fn with_scoped(mut self, scoped: Vec<(String, String, String)>) -> Self {
        self.with_scoped_and_you(scoped, None)
    }

    /// As [`Self::with_scoped`], and an alias that holds for you (`you`, the
    /// person id that is you) means the name is yours with that person.
    pub fn with_scoped_and_you(mut self, scoped: Vec<(String, String, String)>, you: Option<&str>) -> Self {
        self.yours_with = scoped
            .iter()
            .filter(|(id, _, _)| Some(id.as_str()) == you)
            .map(|(_, alias, with)| (alias.trim().to_lowercase(), with.clone()))
            .collect();
        self.scoped = scoped
            .into_iter()
            .filter(|(id, alias, _)| alias.trim().chars().count() >= ALIAS_MIN_CHARS && self.named.iter().any(|n| &n.candidate.id == id))
            .map(|(entity_id, alias, with_person_id)| Scoped { entity_id, alias: alias.trim().to_lowercase(), with_person_id })
            .collect();
        self
    }

    pub async fn load(pool: &PgPool) -> Result<Self> {
        let mut named = Vec::new();
        for (kind, sql) in [
            (
                // You are never what a conversation is offered as being about.
                "person",
                "SELECT t.id, t.name, ARRAY(SELECT a.alias FROM wiki_aliases a \
                                            WHERE a.entity_id = t.id AND a.with_person_id IS NULL \
                                              AND (length(a.alias) >= 3 OR a.made_by IN ('you', 'answer'))) AS aliases \
                 FROM wiki_people t \
                 WHERE t.id IS DISTINCT FROM (SELECT self_person_id FROM app_user_profile LIMIT 1)",
            ),
            (
                "place",
                "SELECT t.id, t.name, ARRAY(SELECT a.alias FROM wiki_aliases a \
                                            WHERE a.entity_id = t.id AND a.with_person_id IS NULL \
                                              AND (length(a.alias) >= 3 OR a.made_by IN ('you', 'answer'))) AS aliases \
                 FROM wiki_places t WHERE t.is_named",
            ),
            (
                "organization",
                "SELECT t.id, t.name, ARRAY(SELECT a.alias FROM wiki_aliases a \
                                            WHERE a.entity_id = t.id AND a.with_person_id IS NULL \
                                              AND (length(a.alias) >= 3 OR a.made_by IN ('you', 'answer'))) AS aliases \
                 FROM wiki_orgs t",
            ),
        ] {
            for r in sqlx::query(sql).fetch_all(pool).await? {
                let name: Option<String> = r.try_get("name")?;
                let Some(name) = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) else { continue };
                let aliases: Vec<String> = r.try_get("aliases")?;
                named.push((Candidate { kind, id: r.try_get("id")?, name, sentence: None }, aliases));
            }
        }
        let objects = sqlx::query(
            "SELECT id, title, summary FROM wiki_objects WHERE btrim(COALESCE(title, '')) <> '' \
             ORDER BY updated_at DESC LIMIT $1",
        )
        .bind(OBJECTS_MAX as i64)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|r| -> Result<Candidate> {
            let title: String = r.try_get("title")?;
            let summary: Option<String> = r.try_get("summary")?;
            Ok(Candidate { kind: "object", id: r.try_get("id")?, name: title.trim().to_string(), sentence: summary })
        })
        .collect::<Result<Vec<_>>>()?;
        let scoped: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT entity_id, alias, with_person_id FROM wiki_aliases WHERE with_person_id IS NOT NULL",
        )
        .fetch_all(pool)
        .await?;
        // Your name is your person page's, or, before you have one, the name
        // on your profile. Without either there is no name of yours to leave
        // out.
        let (you, your_name): (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT u.self_person_id, COALESCE(p.name, u.preferred_name, u.full_name) \
               FROM app_user_profile u LEFT JOIN wiki_people p ON p.id = u.self_person_id LIMIT 1",
        )
        .fetch_optional(pool)
        .await?
        // absent-ok: no profile row is a box nobody has set up yet, with no name of yours.
        .unwrap_or_default();
        Ok(Self::new(named, objects).with_scoped_and_you(scoped, you.as_deref()).without_your_name(your_name.as_deref()))
    }

    /// The candidates for a conversation whose words are `text` and whose
    /// people are `exclude`: the named subjects in the order they first
    /// appear, then every object. The people in the conversation are left
    /// out, and so is any other person with the same full name as one of
    /// them: that is one person on two cards, and the sender lines name them
    /// in every message. An alias scoped to one of the people in it applies.
    /// A first name counts
    /// only as written with a capital, so "Will" can offer a person and
    /// "will" cannot.
    pub fn candidates(&self, text: &str, exclude: &[String]) -> Vec<Candidate> {
        self.candidates_with(text, exclude, &[])
    }

    /// [`Subjects::candidates`], with the people code chose for first names
    /// several people share ([`choose`]), each as `(word, person id)`.
    pub fn candidates_with(&self, text: &str, exclude: &[String], chosen: &[(String, String)]) -> Vec<Candidate> {
        let lower = text.to_lowercase();
        let chosen_at = |id: &str| {
            chosen.iter().filter(|(_, c)| c == id).filter_map(|(word, _)| first_word_match(text, word)).min()
        };
        let scoped_at = |id: &str| {
            self.scoped
                .iter()
                .filter(|s| s.entity_id == id && exclude.contains(&s.with_person_id))
                .filter_map(|s| first_word_match(&lower, &s.alias))
                .min()
        };
        let names_in_it: Vec<String> = self
            .named
            .iter()
            .filter(|n| n.candidate.kind == "person" && exclude.contains(&n.candidate.id))
            .map(|n| n.candidate.name.to_lowercase())
            .collect();
        let same_name_as_one_in_it =
            |n: &Named| n.candidate.kind == "person" && names_in_it.contains(&n.candidate.name.to_lowercase());
        let mut found: Vec<(usize, &Candidate)> = self
            .named
            .iter()
            .filter(|n| !exclude.contains(&n.candidate.id) && !same_name_as_one_in_it(n))
            .filter_map(|n| {
                n.names
                    .iter()
                    .filter_map(|name| first_word_match(&lower, name))
                    .chain(n.first.as_deref().and_then(|f| first_word_match(text, f)))
                    .chain(scoped_at(&n.candidate.id))
                    .chain(chosen_at(&n.candidate.id))
                    .min()
                    .map(|at| (at, &n.candidate))
            })
            .collect();
        found.sort_by_key(|(at, _)| *at);
        found
            .into_iter()
            .take(NAMED_MAX)
            .map(|(_, c)| c.clone())
            .chain(self.objects.iter().filter(|c| !exclude.contains(&c.id)).cloned())
            .collect()
    }
}

/// Where `name` first appears in `text` as a whole word or phrase, matched
/// exactly: lowercase both to match in any case.
fn first_word_match(text: &str, name: &str) -> Option<usize> {
    let is_word = |c: char| c.is_alphanumeric();
    let mut from = 0;
    while let Some(i) = text[from..].find(name) {
        let at = from + i;
        let end = at + name.len();
        let before = text[..at].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(is_word) && !after.is_some_and(is_word) {
            return Some(at);
        }
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// How much more a leader must score than the next person to be offered.
const LEAD_RATIO: i64 = 3;

/// The least a leader must score to be offered.
const LEAD_MIN: i64 = 2;

/// The most people a question offers: the ones with the strongest ties.
/// "Someone else" on the card covers the rest.
const WHO_OPTIONS_MAX: usize = 3;

/// The person a shared first name means in this conversation, when one
/// clearly leads: they score at least [`LEAD_MIN`] and [`LEAD_RATIO`] times
/// the next. None when two are close, which is what a question is for.
pub fn leader(scores: &[(String, i64)]) -> Option<String> {
    let mut sorted: Vec<&(String, i64)> = scores.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let (top, score) = sorted.first().map(|(id, n)| (id.clone(), *n))?;
    let next = sorted.get(1).map_or(0, |(_, n)| *n);
    (score >= LEAD_MIN && score >= LEAD_RATIO * next).then_some(top)
}

/// What [`choose`] settled and what it could not.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Choice {
    /// `(word, person id)` for each shared first name one person clearly
    /// leads.
    pub chosen: Vec<(String, String)>,
    /// The ones it could not settle in a conversation with one person: what
    /// the Inbox asks (`api::suggestions`, kind `who`).
    pub unsure: Vec<Unsure>,
}

/// A shared first name code could not settle, in a conversation with one
/// person.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsure {
    pub word: String,
    pub with_person_id: String,
    pub options: Vec<crate::api::suggestions::WhoOption>,
}

/// One person's ties to the people in a conversation.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Ties {
    conversations: i64,
    events: i64,
    named_in_full: i64,
    related: i64,
}

impl Ties {
    fn score(self) -> i64 {
        self.conversations + self.events + 2 * self.named_in_full + 5 * self.related
    }

    /// The strongest tie, as a line for the question.
    fn why(self, with: &str) -> String {
        if self.related > 0 {
            format!("A contact card lists them as related to {with}")
        } else if self.named_in_full > 0 {
            format!("Named in full in your conversations with {with}")
        } else if self.conversations > 0 {
            format!("In conversations with {with}")
        } else if self.events > 0 {
            format!("At a calendar event with {with}")
        } else {
            format!("Not seen with {with}")
        }
    }
}

/// For each shared first name, the person it means with the people in this
/// conversation, when one clearly leads ([`leader`]). Each is scored by
/// their ties to those people: a conversation both were in counts one, a
/// calendar event both attended counts one, an earlier conversation with one
/// of them that named the person in full counts two, and a related name on
/// either one's contact card counts five. Code decides; a model never does.
/// A name no one leads, in a conversation with exactly one person, becomes a
/// question when at least one of its holders has a tie; in a group, with no
/// one in it, or with no tie at all, it is left alone.
pub async fn choose(pool: &PgPool, shared: &[SharedName], people_in_it: &[String]) -> Result<Choice> {
    let mut out = Choice::default();
    if people_in_it.is_empty() {
        return Ok(out);
    }
    for name in shared {
        let rows: Vec<(String, String, i64, i64, i64, i64)> = sqlx::query_as(
            "SELECT c.id, p.name, \
                    (SELECT count(*) FROM data_message_session s \
                      WHERE c.id = ANY(s.participant_ids) AND s.participant_ids && $2) \
                  + (SELECT count(*) FROM data_email_session s \
                      WHERE c.id = ANY(s.participant_ids) AND s.participant_ids && $2), \
                    (SELECT count(*) FROM wiki_refs a JOIN wiki_refs b \
                       ON b.source_table = a.source_table AND b.source_id = a.source_id \
                      WHERE a.source_table = 'data_calendar_event' AND a.role = 'attendee' AND b.role = 'attendee' \
                        AND a.entity_id = c.id AND b.entity_id = ANY($2)), \
                    (SELECT count(*) FROM data_message_session s \
                      WHERE s.participant_ids && $2 AND NOT (c.id = ANY(s.participant_ids)) \
                        AND strpos(lower(s.content), lower(p.name)) > 0), \
                    (SELECT count(*) FROM wiki_people o, \
                          jsonb_array_elements(COALESCE(o.metadata->'ios_relations', '[]'::jsonb)) r \
                      WHERE (o.id = ANY($2) AND lower(r->>'name') = lower(p.name)) \
                         OR (o.id = c.id AND lower(r->>'name') IN (SELECT lower(name) FROM wiki_people WHERE id = ANY($2)))) \
               FROM unnest($1::text[]) AS c(id) JOIN wiki_people p ON p.id = c.id",
        )
        .bind(&name.people)
        .bind(people_in_it)
        .fetch_all(pool)
        .await?;
        let ties: Vec<(String, String, Ties)> = rows
            .into_iter()
            .map(|(id, person, conversations, events, named_in_full, related)| {
                (id, person, Ties { conversations, events, named_in_full, related })
            })
            .collect();
        let scores: Vec<(String, i64)> = ties.iter().map(|(id, _, t)| (id.clone(), t.score())).collect();
        if let Some(id) = leader(&scores) {
            out.chosen.push((name.word.clone(), id));
            continue;
        }
        // A question needs one person to ask about, and at least one holder
        // of the name tied to them: with no tie, nothing says the name means
        // any of them.
        let [with_id] = people_in_it else { continue };
        if !scores.iter().any(|(_, score)| *score > 0) {
            continue;
        }
        let with: Option<String> = sqlx::query_scalar("SELECT name FROM wiki_people WHERE id = $1")
            .bind(with_id)
            .fetch_optional(pool)
            .await?;
        // absent-ok: a person in the conversation with no row has no name to
        // ask about, so no question is made.
        let Some(with) = with else { continue };
        let mut options: Vec<(i64, crate::api::suggestions::WhoOption)> = ties
            .iter()
            .map(|(id, person, t)| {
                (t.score(), crate::api::suggestions::WhoOption { person_id: id.clone(), name: person.clone(), why: t.why(&with) })
            })
            .collect();
        options.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
        let options = one_each(options);
        out.unsure.push(Unsure {
            word: name.word.clone(),
            with_person_id: with_id.clone(),
            options: options.into_iter().take(WHO_OPTIONS_MAX).map(|(_, o)| o).collect(),
        });
    }
    Ok(out)
}

/// Keep one option per person: two pages whose names are the same before a
/// note ("Sam Reyes" and "Sam Reyes (work)") are one person written twice, and
/// picking between them would be a guess. The higher scored stays; `options`
/// comes sorted best first. Merging the pages is left to the wiki's own
/// cleanup.
fn one_each(options: Vec<(i64, crate::api::suggestions::WhoOption)>) -> Vec<(i64, crate::api::suggestions::WhoOption)> {
    let mut seen = std::collections::HashSet::new();
    options.into_iter().filter(|(_, o)| seen.insert(crate::entity_resolution::place_merge::name_key(&o.name))).collect()
}

/// Read again the recent conversations with `with_person_id` that named
/// `word`, now that the name means `person_id` with them: each is due on the
/// next pass. A conversation `person_id` takes part in is left alone: the
/// name there heads their own lines, and nothing about it has changed.
/// Returns how many.
pub async fn read_again(pool: &PgPool, with_person_id: &str, word: &str, person_id: &str) -> Result<u64> {
    let mut marked = 0;
    for table in ["data_message_session", "data_email_session"] {
        marked += sqlx::query(&format!(
            "UPDATE {table} SET summarized_at = NULL \
             WHERE $1 = ANY(participant_ids) AND NOT ($4 = ANY(participant_ids)) AND summarized_at IS NOT NULL \
               AND ended_at >= now() - $3::interval AND strpos(content, $2) > 0"
        ))
        .bind(with_person_id)
        .bind(word)
        .bind(format!("{} seconds", super::summaries::RECENT.num_seconds()))
        .bind(person_id)
        .execute(pool)
        .await?
        .rows_affected();
    }
    Ok(marked)
}

/// The prompt's part that lists the candidates, each with its handle.
pub fn block(candidates: &[Candidate]) -> String {
    if candidates.is_empty() {
        return "\nSubjects it may be about: none. Answer about as [].\n".into();
    }
    let mut out = String::from("\nSubjects it may be about (a name, then what it is):\n");
    for (n, c) in candidates.iter().enumerate() {
        let what = match c.kind {
            "person" => "a person",
            "place" => "a place",
            "organization" => "an organization",
            _ => "an object",
        };
        // One line each: an object's sentence is cut to its first line and
        // to [`SENTENCE_MAX`].
        let sentence = c
            .sentence
            .as_deref()
            .and_then(|s| s.lines().map(str::trim).find(|l| !l.is_empty()))
            .map(|s| s.chars().take(SENTENCE_MAX).collect::<String>())
            .map(|s| format!(": {s}"))
            .unwrap_or_default();
        out.push_str(&format!("S{}. {}, {what}{sentence}\n", n + 1, c.name));
    }
    out
}

/// A subject the model says the conversation is about.
#[derive(Debug, Deserialize, PartialEq)]
pub struct AboutMatch {
    /// The handle the prompt gave it: "S1".
    pub subject: String,
    /// The exchange it is about, numbered from 1, or None for all of it.
    #[serde(default)]
    pub exchange: Option<usize>,
    pub reason: String,
}

/// Tidy the model's matches: one line per reason, no closing period, and an
/// empty or overlong reason dropped with its match.
pub fn clean(matches: &mut Vec<AboutMatch>) {
    matches.retain_mut(|m| {
        m.reason = m.reason.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_string();
        !m.reason.is_empty() && m.reason.chars().count() <= REASON_MAX
    });
}

/// The conversation's text and the people in it, as the candidate search
/// reads them.
pub async fn words_and_people(pool: &PgPool, table: &str, session_id: &str) -> Result<(String, Vec<String>)> {
    let row = sqlx::query(&format!("SELECT content, participant_ids FROM {table} WHERE id = $1"))
        .bind(session_id)
        .fetch_optional(pool)
        .await?;
    // absent-ok: a re-cut removed the conversation since it was chosen; the
    // write that follows finds it gone too and writes nothing.
    let Some(row) = row else { return Ok((String::new(), Vec::new())) };
    Ok((row.try_get("content")?, row.try_get("participant_ids")?))
}

/// Write the model's links from one conversation, inside the transaction
/// that writes its title. The links it gives now replace the ones it gave
/// before; a link you removed is not made again. `exchange_ids` are the
/// conversation's exchanges in order. Returns how many links it holds.
pub async fn apply(
    tx: &mut PgConnection,
    table: &str,
    session_id: &str,
    started_at: DateTime<Utc>,
    matches: &[AboutMatch],
    candidates: &[Candidate],
    exchange_ids: &[String],
) -> Result<usize> {
    let removed: Vec<String> =
        sqlx::query_scalar("SELECT entity_id FROM wiki_ref_removals WHERE source_table = $1 AND source_id = $2")
            .bind(table)
            .bind(session_id)
            .fetch_all(&mut *tx)
            .await?;
    let mut links: Vec<(&Candidate, Option<&String>, &str)> = Vec::new();
    for m in matches {
        // absent-ok: a handle the model made up, such as "S99", names no
        // candidate, so that match is skipped. Nothing here is a query.
        let Some(c) = m.subject.trim().strip_prefix('S').and_then(|n| n.parse::<usize>().ok()).and_then(|n| candidates.get(n.wrapping_sub(1)))
        else {
            continue;
        };
        if removed.contains(&c.id) || links.iter().any(|(l, _, _)| l.id == c.id) {
            continue;
        }
        links.push((c, m.exchange.and_then(|n| exchange_ids.get(n.wrapping_sub(1))), m.reason.as_str()));
    }
    let keep: Vec<String> = links.iter().map(|(c, _, _)| c.id.clone()).collect();
    // A project's links to the conversation have the same role and are not
    // this read's to replace (`api::project_records`).
    sqlx::query(
        "DELETE FROM wiki_refs WHERE source_table = $1 AND source_id = $2 AND role = $3 \
           AND entity_type <> 'project' AND NOT (entity_id = ANY($4))",
    )
        .bind(table)
        .bind(session_id)
        .bind(ROLE)
        .bind(&keep)
        .execute(&mut *tx)
        .await?;
    for (c, exchange, reason) in &links {
        sqlx::query(
            "INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at, reason, exchange_id, made_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'model') \
             ON CONFLICT (entity_id, source_table, source_id, role) DO UPDATE \
               SET reason = EXCLUDED.reason, exchange_id = EXCLUDED.exchange_id",
        )
        .bind(crate::ids::generate_id("eref", &[session_id, &c.id, ROLE]))
        .bind(c.kind)
        .bind(&c.id)
        .bind(table)
        .bind(session_id)
        .bind(ROLE)
        .bind(started_at)
        .bind(*reason)
        .bind(*exchange)
        .execute(&mut *tx)
        .await?;
    }
    Ok(links.len())
}

/// Remove your server's link from a conversation to a subject, and keep the
/// removal so the next read does not link it again. Ok(false) when there was
/// no such link.
pub async fn remove(pool: &PgPool, subject_id: &str, table: &str, session_id: &str) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let gone = sqlx::query("DELETE FROM wiki_refs WHERE entity_id = $1 AND source_table = $2 AND source_id = $3 AND role = $4")
        .bind(subject_id)
        .bind(table)
        .bind(session_id)
        .bind(ROLE)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if gone == 0 {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO wiki_ref_removals (entity_id, source_table, source_id) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(subject_id)
    .bind(table)
    .bind(session_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subjects() -> Subjects {
        let c = |kind, id: &str, name: &str| Candidate { kind, id: id.into(), name: name.into(), sentence: None };
        Subjects::new(
            vec![
                (c("person", "person_david", "David Okafor"), vec!["Dave".into()]),
                (c("organization", "org_shop", "Eastside Auto"), vec![]),
                (c("place", "place_park", "Elm Park"), vec![]),
                (c("person", "person_nick", "Nick"), vec![]),
                (c("person", "person_al", "Al"), vec![]),
            ],
            vec![Candidate { sentence: Some("Our car\nBought in the spring".into()), ..c("object", "obj_car", "Blue Volvo") }],
        )
    }

    /// Names are found as whole words in the order they appear; a person in
    /// the conversation is left out; every object is offered. Every name is
    /// invented.
    #[test]
    fn candidates_are_named_subjects_then_objects() {
        let text = "Nick: Eastside Auto says the car is ready Thursday, can you get it?\nYou: Dave can drive me.";
        let found = subjects().candidates(text, &["person_nick".to_string()]);
        let ids: Vec<&str> = found.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["org_shop", "person_david", "obj_car"]);
    }

    /// A second card with the same full name as someone in the conversation
    /// is that person twice, so it is not offered; a different person named
    /// in the same text still is. Every name is invented.
    #[test]
    fn a_second_card_for_someone_in_it_is_not_offered() {
        let c = |id: &str, name: &str| (Candidate { kind: "person", id: id.into(), name: name.into(), sentence: None }, vec![]);
        let subjects =
            Subjects::new(vec![c("person_mira", "Mira Chen"), c("person_mira_2", "mira chen"), c("person_priya", "Priya Nair")], vec![]);
        let text = "Mira Chen: Priya Nair got the job\nYou: Great news";
        let offered: Vec<String> = subjects.candidates(text, &["person_mira".into()]).into_iter().map(|c| c.id).collect();
        assert_eq!(offered, ["person_priya"]);
    }

    /// Once you answered that a name means you with someone, it is not asked
    /// about in conversations with them, and still is with anyone else.
    /// Every name is invented.
    #[test]
    fn a_name_you_said_is_you_is_not_asked_about_with_that_person() {
        let c = |id: &str, name: &str| (Candidate { kind: "person", id: id.into(), name: name.into(), sentence: None }, vec![]);
        let people = || vec![c("person_sam_a", "Sam Reyes"), c("person_sam_b", "Sam Ortiz")];
        let scoped = vec![("person_me".to_string(), "Sam".to_string(), "person_lena".to_string())];
        let subjects = Subjects::new(people(), vec![]).with_scoped_and_you(scoped, Some("person_me"));
        let text = "Lena Park: Hi Sam, are you free?";
        assert!(subjects.shared_first_names(text, &["person_lena".into()]).is_empty());
        assert_eq!(subjects.shared_first_names(text, &["person_theo".into()]).len(), 1);
    }

    /// Two pages for one person, one with a note after the name, are offered
    /// once: the better tied one. Every name is invented.
    #[test]
    fn a_person_with_two_pages_is_offered_once() {
        use crate::api::suggestions::WhoOption;
        let o = |id: &str, name: &str| WhoOption { person_id: id.into(), name: name.into(), why: String::new() };
        let options = vec![(4, o("person_a", "Sam Reyes")), (2, o("person_b", "Sam Reyes (work)")), (1, o("person_c", "Sam Ortiz"))];
        let kept: Vec<String> = one_each(options).into_iter().map(|(_, o)| o.person_id).collect();
        assert_eq!(kept, ["person_a", "person_c"]);
    }

    /// Your own first name offers no one and is not asked about, whoever else
    /// has it; a full name still offers its person. Every name is invented.
    #[test]
    fn your_own_first_name_means_you() {
        let c = |id: &str, name: &str| (Candidate { kind: "person", id: id.into(), name: name.into(), sentence: None }, vec![]);
        let people = || vec![c("person_sam_a", "Sam Reyes"), c("person_sam_b", "Sam Ortiz"), c("person_priya", "Priya Nair")];
        let text = "Lena Park: Hi Sam, did Priya call you?";
        assert_eq!(Subjects::new(people(), vec![]).shared_first_names(text, &[]).len(), 1, "two other people are called Sam");
        let yours = Subjects::new(people(), vec![]).without_your_name(Some("sam Okafor"));
        assert!(yours.shared_first_names(text, &[]).is_empty());
        assert_eq!(yours.candidates(text, &[]).into_iter().map(|c| c.id).collect::<Vec<_>>(), ["person_priya"]);

        let one = Subjects::new(vec![c("person_sam_a", "Sam Reyes")], vec![]).without_your_name(Some("Sam Okafor"));
        assert!(one.candidates("Hi Sam, are you free?", &[]).is_empty(), "the one other Sam is not offered for your name");
        assert_eq!(one.candidates("Sam Reyes called", &[]).len(), 1, "their full name still offers them");
        assert_eq!(Subjects::new(people(), vec![]).without_your_name(None).shared_first_names(text, &[]).len(), 1);
    }

    /// A first name offers a person only when no other person has it, only
    /// written with a capital, and never for a one-word name. Every name is
    /// invented.
    #[test]
    fn a_first_name_offers_a_person_only_when_it_is_theirs_alone() {
        let c = |id: &str, name: &str| (Candidate { kind: "person", id: id.into(), name: name.into(), sentence: None }, vec![]);
        let subjects = Subjects::new(
            vec![
                c("person_priya", "Priya Nair"),
                c("person_sam_a", "Sam Reyes"),
                c("person_sam_b", "Sam Ortiz"),
                c("person_will", "Will Fraser"),
                c("person_jo", "Jo Lee"),
                c("person_nick", "Nick"),
            ],
            vec![],
        );
        let offered = |text: &str| subjects.candidates(text, &[]).into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(offered("Priya got the job"), ["person_priya"]);
        assert!(offered("Sam is moving to Denver").is_empty(), "two people are called Sam");
        assert!(offered("I will call you").is_empty(), "a first name counts only with a capital");
        assert_eq!(offered("Will called"), ["person_will"]);
        assert!(offered("Jo said hi").is_empty(), "a first name under three letters is too short");
        assert_eq!(offered("Nick said hi"), ["person_nick"], "a one-word name is matched as a name");
    }

    /// A short alias you typed offers its person; an alias scoped to one
    /// person offers its subject only when that person is in the
    /// conversation. Every name is invented.
    #[test]
    fn short_and_scoped_aliases_offer_their_subject() {
        let c = |id: &str, name: &str| Candidate { kind: "person", id: id.into(), name: name.into(), sentence: None };
        let subjects = Subjects::new(
            vec![(c("person_theo_m", "Theo Marsh"), vec!["tm".into()]), (c("person_theo_a", "Theo Alvarez"), vec![])],
            vec![],
        )
        .with_scoped(vec![("person_theo_m".into(), "Theo".into(), "person_lena".into())]);
        let offered = |text: &str, people: &[&str]| {
            subjects
                .candidates(text, &people.iter().map(|p| p.to_string()).collect::<Vec<_>>())
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(offered("saw tm at lunch", &[]), ["person_theo_m"]);
        assert_eq!(offered("Lena: Theo is coming Friday", &["person_lena"]), ["person_theo_m"]);
        assert!(offered("Nick: Theo is coming Friday", &["person_nick"]).is_empty(), "two people are called Theo");
    }

    /// A leader must score at least two and three times the next.
    #[test]
    fn a_leader_must_lead_clearly() {
        let s = |v: &[(&str, i64)]| v.iter().map(|(id, n)| (id.to_string(), *n)).collect::<Vec<_>>();
        assert_eq!(leader(&s(&[("a", 6), ("b", 2)])), Some("a".into()));
        assert_eq!(leader(&s(&[("a", 5), ("b", 2)])), None, "not three times the next");
        assert_eq!(leader(&s(&[("a", 1), ("b", 0)])), None, "too little to go on");
        assert_eq!(leader(&s(&[("a", 2), ("b", 0)])), Some("a".into()));
        assert_eq!(leader(&s(&[("a", 0), ("b", 0)])), None);
    }

    /// A shared first name is found only written with a capital, and is left
    /// to a person in the conversation who has it. Every name is invented.
    #[test]
    fn a_shared_first_name_is_found_unless_its_holder_is_in_it() {
        let c = |id: &str, name: &str| (Candidate { kind: "person", id: id.into(), name: name.into(), sentence: None }, vec![]);
        let subjects = Subjects::new(vec![c("person_theo_m", "Theo Marsh"), c("person_theo_a", "Theo Alvarez")], vec![]);
        let found = subjects.shared_first_names("Lena Park: Theo lands at six", &["person_lena".into()]);
        assert_eq!(found, vec![SharedName { word: "Theo".into(), people: vec!["person_theo_m".into(), "person_theo_a".into()] }]);
        assert!(subjects.shared_first_names("theo lands at six", &[]).is_empty());
        assert!(subjects.shared_first_names("Theo Marsh: lands at six", &["person_theo_m".into()]).is_empty());
        let chosen = vec![("Theo".to_string(), "person_theo_m".to_string())];
        let ids: Vec<String> =
            subjects.candidates_with("Lena Park: Theo lands at six", &["person_lena".into()], &chosen).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["person_theo_m"]);
    }

    #[test]
    fn a_name_inside_another_word_is_not_a_match() {
        assert_eq!(first_word_match("the parkway was closed", "park"), None);
        assert_eq!(first_word_match("we met at elm park.", "elm park"), Some(10));
        assert_eq!(first_word_match("nickel and nick", "nick"), Some(11));
    }

    #[test]
    fn the_block_gives_each_candidate_a_handle() {
        let block = block(&subjects().candidates("eastside auto", &[]));
        assert!(block.contains("S1. Eastside Auto, an organization\nS2. Blue Volvo, an object: Our car\n"), "{block}");
        assert!(super::block(&[]).contains("none"));
    }

    #[test]
    fn reasons_are_cleaned_and_empty_ones_dropped() {
        let mut m = vec![
            AboutMatch { subject: "S1".into(), exchange: None, reason: "  the shop   holding the car. ".into() },
            AboutMatch { subject: "S2".into(), exchange: Some(1), reason: "".into() },
        ];
        clean(&mut m);
        assert_eq!(m, vec![AboutMatch { subject: "S1".into(), exchange: None, reason: "the shop holding the car".into() }]);
    }
}

#[cfg(test)]
mod db_tests {
    use super::*;

    /// An invented conversation with David Okafor about the car, and the car.
    async fn conversation(pool: &PgPool) {
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider) \
             VALUES ('ms_car', 'conv_car', now() - interval '3 hours', now() - interval '2 hours', 3, \
                     E'David Okafor: The shop says the car is ready Thursday\\nYou: I can get it\\nDavid Okafor: Thanks', true, 'imessage')",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO wiki_objects (id, title) VALUES ('obj_car', 'Blue Volvo')").execute(pool).await.unwrap();
    }

    async fn link(pool: &PgPool) -> usize {
        let candidates = vec![Candidate { kind: "object", id: "obj_car".into(), name: "Blue Volvo".into(), sentence: None }];
        let matches = vec![AboutMatch { subject: "S1".into(), exchange: None, reason: "it is ready Thursday".into() }];
        let mut tx = pool.begin().await.unwrap();
        let n = apply(&mut tx, "data_message_session", "ms_car", Utc::now(), &matches, &candidates, &[]).await.unwrap();
        tx.commit().await.unwrap();
        n
    }

    /// A link lists the conversation on the object's page with its reason; a
    /// removal takes it off and a later read does not put it back; a link the
    /// model no longer gives goes.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_link_is_listed_removed_and_not_made_again(pool: PgPool) {
        conversation(&pool).await;
        let subjects = Subjects::load(&pool).await.unwrap();
        let words = "David Okafor: The shop says the car is ready Thursday";
        assert!(subjects.candidates(words, &[]).iter().any(|c| c.id == "obj_car"), "every object is a candidate");

        assert_eq!(link(&pool).await, 1);
        let rows = crate::api::conversations::for_subject(&pool, "obj_car", None, 10).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].id.as_str(), rows[0].reason.as_deref()), ("ms_car", Some("it is ready Thursday")));

        assert!(remove(&pool, "obj_car", "data_message_session", "ms_car").await.unwrap());
        assert!(crate::api::conversations::for_subject(&pool, "obj_car", None, 10).await.unwrap().is_empty());
        assert_eq!(link(&pool).await, 0, "a link you removed is not made again");
        assert!(!remove(&pool, "obj_car", "data_message_session", "ms_car").await.unwrap(), "nothing left to remove");

        sqlx::query("DELETE FROM wiki_ref_removals").execute(&pool).await.unwrap();
        assert_eq!(link(&pool).await, 1);
        let mut tx = pool.begin().await.unwrap();
        apply(&mut tx, "data_message_session", "ms_car", Utc::now(), &[], &[], &[]).await.unwrap();
        tx.commit().await.unwrap();
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM wiki_refs WHERE role = 'about'").fetch_one(&pool).await.unwrap();
        assert_eq!(left, 0, "a read that gives no link takes the old one away");
    }

    /// A link from a recorded conversation lists it on the subject's page, opening
    /// on its day, and Remove finds it by its own id.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_recorded_conversation_opens_on_its_day_and_can_be_removed(pool: PgPool) {
        sqlx::query(
            "INSERT INTO data_audio_session (id, started_at, ended_at, speaker_mode, member_count, content, source_table, source_provider) \
             VALUES ('aud_car', '2026-03-03T19:00:00Z', '2026-03-03T19:30:00Z', 2, 2, 'Talk about the car', 'stream_ios_microphone', 'ios')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO wiki_objects (id, title) VALUES ('obj_car', 'Blue Volvo')").execute(&pool).await.unwrap();
        let candidates = vec![Candidate { kind: "object", id: "obj_car".into(), name: "Blue Volvo".into(), sentence: None }];
        let matches = vec![AboutMatch { subject: "S1".into(), exchange: None, reason: "when it will be ready".into() }];
        let mut tx = pool.begin().await.unwrap();
        apply(&mut tx, "data_audio_session", "aud_car", Utc::now(), &matches, &candidates, &[]).await.unwrap();
        tx.commit().await.unwrap();

        let rows = crate::api::conversations::for_subject(&pool, "obj_car", None, 10).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].route.starts_with("/day/day_2026-03-0"), "{}", rows[0].route);
        crate::api::conversations::remove_about(&pool, "aud_car", "obj_car").await.unwrap();
        assert!(crate::api::conversations::for_subject(&pool, "obj_car", None, 10).await.unwrap().is_empty());
    }

    /// A shared first name means the person tied to the people in the
    /// conversation: shared group chats pick one Theo, a single shared chat is
    /// not enough, and a related name on a contact card settles it. Every
    /// name is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_shared_name_means_the_person_tied_to_the_conversation(pool: PgPool) {
        for (id, name) in [("person_theo_m", "Theo Marsh"), ("person_theo_a", "Theo Alvarez"), ("person_lena", "Lena Park"), ("person_nick", "Nick Abara")] {
            sqlx::query("INSERT INTO wiki_people (id, name) VALUES ($1, $2)").bind(id).bind(name).execute(&pool).await.unwrap();
        }
        let chat = |id: &'static str, people: &'static [&'static str]| {
            let pool = pool.clone();
            async move {
                sqlx::query(
                    "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider, participant_ids) \
                     VALUES ($1, $1, now() - interval '3 days', now() - interval '3 days', 3, 'Invented words', true, 'imessage', $2)",
                )
                .bind(id)
                .bind(people.iter().map(|p| p.to_string()).collect::<Vec<_>>())
                .execute(&pool)
                .await
                .unwrap();
            }
        };
        for id in ["ms_1", "ms_2", "ms_3"] {
            chat(id, &["person_lena", "person_theo_m"]).await;
        }
        chat("ms_4", &["person_nick", "person_theo_a"]).await;

        let theo = vec![SharedName { word: "Theo".into(), people: vec!["person_theo_m".into(), "person_theo_a".into()] }];
        assert_eq!(choose(&pool, &theo, &["person_lena".into()]).await.unwrap().chosen, [("Theo".to_string(), "person_theo_m".to_string())]);
        let unsure = choose(&pool, &theo, &["person_nick".into()]).await.unwrap();
        assert!(unsure.chosen.is_empty(), "one shared chat is not enough");
        assert_eq!(unsure.unsure.len(), 1, "so the Inbox asks");
        let options: Vec<(&str, &str)> =
            unsure.unsure[0].options.iter().map(|o| (o.person_id.as_str(), o.why.as_str())).collect();
        assert_eq!(
            options,
            [("person_theo_a", "In conversations with Nick Abara"), ("person_theo_m", "Not seen with Nick Abara")],
            "the one with a tie first, each with why"
        );
        let group = choose(&pool, &theo, &["person_nick".into(), "person_x".into()]).await.unwrap();
        assert!(group.chosen.is_empty() && group.unsure.is_empty(), "no one leads, and a group is not asked about");
        assert_eq!(choose(&pool, &theo, &[]).await.unwrap(), Choice::default(), "no one in the conversation to go on");

        sqlx::query("UPDATE wiki_people SET metadata = '{\"ios_relations\": [{\"label\": \"brother\", \"name\": \"Theo Alvarez\"}]}' WHERE id = 'person_nick'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(choose(&pool, &theo, &["person_nick".into()]).await.unwrap().chosen, [("Theo".to_string(), "person_theo_a".to_string())]);
    }

    /// With no tie between anyone who has the name and the person in the
    /// conversation, nothing says who it means, so no question is asked.
    /// Every name is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_name_no_one_is_tied_to_is_not_asked_about(pool: PgPool) {
        for (id, name) in [("person_theo_a", "Theo Alvarez"), ("person_theo_b", "Theo Brandt"), ("person_nick", "Nick Abara")] {
            sqlx::query("INSERT INTO wiki_people (id, name) VALUES ($1, $2)").bind(id).bind(name).execute(&pool).await.unwrap();
        }
        let theo = vec![SharedName { word: "Theo".into(), people: vec!["person_theo_a".into(), "person_theo_b".into()] }];
        assert_eq!(choose(&pool, &theo, &["person_nick".into()]).await.unwrap(), Choice::default());
    }

    /// A question offers at most three people: the one with a tie first, then
    /// by name. Every name is invented.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_question_offers_at_most_three_people(pool: PgPool) {
        for (id, name) in [
            ("person_theo_a", "Theo Alvarez"),
            ("person_theo_b", "Theo Brandt"),
            ("person_theo_c", "Theo Castell"),
            ("person_theo_d", "Theo Dunmore"),
            ("person_nick", "Nick Abara"),
        ] {
            sqlx::query("INSERT INTO wiki_people (id, name) VALUES ($1, $2)").bind(id).bind(name).execute(&pool).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO data_message_session (id, conversation_id, started_at, ended_at, member_count, content, is_conversation, source_provider, participant_ids) \
             VALUES ('ms_1', 'ms_1', now() - interval '3 days', now() - interval '3 days', 3, 'Invented words', true, 'imessage', \
                     ARRAY['person_nick', 'person_theo_d'])",
        )
        .execute(&pool)
        .await
        .unwrap();
        let theo = vec![SharedName {
            word: "Theo".into(),
            people: ["person_theo_a", "person_theo_b", "person_theo_c", "person_theo_d"].map(String::from).to_vec(),
        }];
        let unsure = choose(&pool, &theo, &["person_nick".into()]).await.unwrap().unsure;
        let offered: Vec<&str> = unsure[0].options.iter().map(|o| o.person_id.as_str()).collect();
        assert_eq!(offered, ["person_theo_d", "person_theo_a", "person_theo_b"]);
    }

    /// A re-cut that finds the conversation gone takes its links and your
    /// removals with it.
    #[sqlx::test(migrator = "crate::database::EMBEDDED_MIGRATIONS")]
    async fn a_gone_conversation_takes_its_links(pool: PgPool) {
        conversation(&pool).await;
        assert_eq!(link(&pool).await, 1);
        sqlx::query("INSERT INTO wiki_ref_removals (entity_id, source_table, source_id) VALUES ('person_x', 'data_message_session', 'ms_car')")
            .execute(&pool)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        crate::sessionize::carry::settle(&mut tx, "message_session", &["ms_car".to_string()], &[], &[], &[], &[]).await.unwrap();
        tx.commit().await.unwrap();
        let (refs, removals): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM wiki_refs WHERE role = 'about'), (SELECT count(*) FROM wiki_ref_removals)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((refs, removals), (0, 0));
    }
}
