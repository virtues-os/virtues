# Person pages

**Status:** Slice 1 (identity repairs) is built. Slices 2 to 6 are not.
Proposed 2026-10-10.

How a person's page says who they are to you at low cost, and how that stays
accurate over years. Slice 1 is [identity-plan.md](identity-plan.md)'s ground:
a ledger built over the wrong handles produces a wrong page that looks
confident.

## What is wrong today

Checked against the code on 2026-12-01.

- **Nothing records who someone is to you.** `relationship_category` and
  `bond` are written only when you edit the person, so the badge reads
  "Contact" for almost everyone. The iOS collector captures a contact card's
  related names, and nothing fills the relationship from them.
- **Articles are not kept current.** Upkeep is the wiki editor skill, which
  ships off. It hands a revision one line ("New records reference this
  subject. Search for them.") and an agent capped at $0.60 a run, while the
  page says the editor "keeps it current".
- **A guessed word in an article spreads.** The day writer reads 900
  characters of the machine-written article as "From their wiki page".
- **Per-person stats come from several queries with different filters**
  (tapbacks in or out, roles, UTC or local dates).

## Design

A person page is four layers, and each has exactly one kind of author.

| Layer | Says | Author | Tokens |
|---|---|---|---|
| Identity | which handles are this person | deterministic, or you | 0 |
| The ledger | the shape in time: first, last, rhythm, who starts, silences | SQL | 0 |
| Meaning | who they are to you, and when | you, or your contact card | 0 |
| The account | what happened, in order, in words | the model, when you ask | paid once per closed month |

**Time-dependent facts render at read time.** Generated prose never describes
the present: "Last message <date>, <how long ago>" is drawn on the page from
the ledger. The account covers only closed months, so an article cannot go
stale as time passes. The prompt has no slot for the present, which works
better than an instruction that forbids it.

**Each message is read by a model once.** Each closed month of a person's
messages is read once and leaves a short dated note. The article, its
revisions and chat read those notes.

## Slices

1. **Identity repairs. Built** in `entity_resolution/people.rs` and
   `api/entities.rs`: two-way contact makes a person; automated addresses
   never do; `handles` is derived for everyone and the contact card matches on
   it exactly; `merge_people` with "Same as…?" on the person page, and old ids
   open the survivor. Left:
   - removing the people the old rule made, those with no messages, no
     meeting, nothing you wrote to them and no page edits (not found in the
     code);
   - two merged cards both sync their photo, so the picture follows whichever
     synced last.
2. **The ledger.** One table with one writer, a row per person per month:
   messages and characters each way, 1:1 and group separately; conversations
   started by each side (first message after a 6-hour gap); reactions by kind;
   attachments; messages between 22:00 and 04:00 local time; first and last
   message time; calendar co-attendance for past events only, since
   recurrences run decades ahead. Plus one row per month for the whole server
   that says whether anything was recorded.
   - Build it on the resolver tick for months whose refs moved. A full rebuild
     takes seconds.
   - Move the ad hoc queries onto it in the same change (gloss, firsts,
     `wiki_first`, circumstances, day memory, list, novelty). It is the
     `<ledger>` every prose consumer is handed.
   - Count your group messages per member through `thread_id`. As refs they
     would put every group message you sent on every member's page.
   - **Trap:** every history has a long stretch with no messages from anyone,
     from an import gap or a lost device. Count silence only in days when the
     server recorded other activity.
   - The page shows facts and no scores: the span, the last message, a quiet
     rhythm of months. A state such as "quiet for eight times its usual gap"
     only triggers work and is never shown.
3. **Meaning.** A relationship-with-range table (claim a migration), which
   replaces `relationship_category` and the "Contact" default. A relationship
   that changes gets a second range; the first is closed, never overwritten.
   - The contact card's related names fill it deterministically.
   - The page asks a question built from the ledger, in place of the badge:
     "You and Nick wrote to each other most days for two years, until last
     spring. Who is Nick to you?" Then plain choices (family, partner, former
     partner, friend, work, someone else), a line for the bond, and for
     partner and work an optional from and to. A model may phrase the
     question. It never supplies the answer, and no choice is preselected.
   - It asks only on the page you opened. No queue and no digest: the asks
     system was rejected.
   - `authored_fields: true` for people in `subjects.rs`, so editing meaning
     revises the article. Every prose consumer reads "who someone is" from
     this layer only.
4. **Month notes** on Lite, backfilled when an article is requested, stored
   with a per-month fingerprint and embedded for search. One call per month
   with contact reads that month's messages in order, both directions,
   including your group messages in conversations they are in. It writes what
   you talked about, plans made, things that happened, and your own words
   where you said how you felt. It cites its dates, and a month that was only
   logistics says so in a line. A month closes on the 1st of the next and its
   note is final unless late records move its fingerprint. Only a peak month
   is trimmed, by keeping openers and the longest messages. No types, scores
   or extraction: the moments pass that had them was rejected for day pages.
5. **Article and revision** as one call over the notes, the ledger and
   meaning. The article runs in order: how it began, what it was at its
   height, how it changed or ended, what you said about it. A reason it worked
   or didn't goes in only in words one of you said, with the date. It ends at
   the last closed month.
   - Revision is the same call with the current article, your own sentences
     (`theirs`, enforced by `check_edit`), and the notes since the last
     edition. It runs at most once a month, when a month with contact closed,
     the relationship went quiet or resumed, or you edited the meaning.
   - Remove the handover's agent and `web_search` path. Revision moves to Lite
     as it leaves the editor skill, whose Standard slot stays for years,
     chapters and objects. Fix the colophon so it claims only what runs.
6. **Chat**: questions that name a person read meaning, the ledger line, the
   article and the relevant month notes first.

## Cost and scope

Estimates; measure on an invented corpus before quoting anything. Reading
everything a heavy correspondent ever sent, once, on Lite costs about a cent.
Upkeep is at most 2 Lite calls a month for an active person and nothing for
one gone quiet. Today's design, if enabled, is up to $0.60 a person a month.

Out of scope: inferring a relationship (romance, family from a shared surname,
an ending from a silence); a score or rank for a person, or ordering people by
volume where they can see it; a cast list or relationship graph; linking
transcript mentions to people by first name; an article nobody asked for.

## Decided

- **First article on Standard, upkeep on Lite** (owner, 2026-10-10). First
  drafts are on Standard.
- **The existing person articles are regenerated** under the new first draft
  so the change can be read side by side (owner, 2026-10-10).
- **Resurfacing is out of scope.** What a page about a relationship that ended
  should do on day pages and "on this day" is its own design, later.

## Open for the owner

1. **Quoting the other person.** Day pages paraphrase others and never quote
   them in hard conversations. A person page about a relationship that ended
   is that kind of hard conversation. Proposal: quote your own words freely;
   paraphrase theirs unless one of their lines was the key moment.
