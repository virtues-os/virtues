# Name resolution: who a name in a conversation means

**Status:** Decided 2026-12-02. All four slices are built on wave and have
not run on a server. The five decisions are the project owner's; the slices are
proposed.

When a conversation names someone who is not in it, the per-conversation
read ([resolution-pipeline-plan.md](resolution-pipeline-plan.md), step 4)
can link the conversation to that person only if code offers them as a
candidate. This plan is how code works out which person a name means: by a
first name only one person has, by the people in the conversation when
several share it, by aliases that remember who set them and when they
apply, and by asking you when it cannot tell.

## Decisions

The project owner's answers on 2026-12-02 to five proposed steps.

1. **Offer a person by a first name only one person has.** "yes"
2. **Score a shared first name by the people in the conversation.** "yes"
3. **Move aliases to rows with a scope and a source, and allow short aliases
   you typed.** "yes"
4. **Ask in the Inbox when code cannot tell.** "yes". This answers, for
   questions about names, the open question in
   [narrative-resolution-plan.md](narrative-resolution-plan.md) about where
   its questions are asked.
5. **A decision model (Jev) for scores and an agreement gate.** "eh no not
   right now"

## What the app has today

- **Candidates come from full names and aliases only**
  (`sessionize/about.rs`). Conversations name people by first name far more
  often than in full: a text says "Priya", not "Priya Nair". Measured on the
  owner's conversations on 2026-12-02, read-only, people named only by a
  first name nobody else has were missed in many more conversations than
  people named in full were offered.
- **A first name that several people share is noise on its own.** Message
  text begins each line with the sender's full name, so every other contact
  with the same first name matches every line.
- **Aliases were a list on each row** (`wiki_people.aliases`, `wiki_places`,
  `wiki_orgs`, jsonb) beside a contact's nickname. The alias editor wrote
  them, and so did the iPhone contacts ingest (a nickname, a maiden name, a
  former name) and a merge of two people, all into one list with no record of
  which. Few people have one, nothing learns one, and an alias could not say
  when it applies.
- **A short alias is dropped.** The candidate finder ignores names under
  three characters, so "tm" for Theo Marsh does nothing even when you typed
  it.
- **Entity resolution never reads names.** It matches people by phone number
  and email address (`entity_resolution/people.rs`).

## Why one name can mean two people

People choose how to name someone by what they share with the listener.
The psychologist Herbert Clark calls the shared part common ground and the
choice audience design; Susan Brennan and Clark showed the names two people
settle on are particular to the pair. "Theo" in your messages with your
partner is the Theo you two share, and "Theo" with another friend may be
someone else. So the people in a conversation are evidence for who a name
means.

## Step 1: a first name only one person has

A person whose name has two or more words is offered when their first name
appears capitalized as a whole word and no other person has that first
name. People in the conversation, and you, are never offered. Your own first
name offers no one and is not treated as shared, whoever else has it: in
your conversations it means you (`Subjects::without_your_name`).

## Step 2: a shared first name, scored by the people in the conversation

When several people share a first name, code scores each by how they are
tied to the conversation's participants, from what the server already holds:

- conversations in which both took part (`participant_ids`);
- calendar events both attended (`wiki_refs`, role attendee);
- earlier conversations with that participant that named the person in full;
- a relation from your contacts, such as partner;
- an alias with that participant as its scope (step 3).

The one with the highest score is offered when it leads clearly; otherwise
the name becomes a question (step 4). The scoring is code, so it gives the
same answer every time, and a model never decides who a name means.

## Step 3: aliases with a scope and a source

A table of aliases replaces the jsonb lists:

- `alias`, the words as written;
- the subject it names;
- `with_person_id`, the person it applies with, or none for everywhere;
- `made_by`: you typed it, or you answered a question;
- when it was written.

"tm" means Theo Marsh everywhere, typed by you. "Theo" means Theo Marsh in
conversations with your partner, from your answer. An alias you made may be
as short as two characters. Every reader of the old lists moves to the table
in the same change: search, the send-iMessage tool, the day writer, the
candidate finder, the wiki API and the alias editor. `wiki_people.nickname`
was a second place for one of a person's other names. Migration 0154 turns
any value in it into an alias and drops the column.

## Step 4: the question in the Inbox

When a shared first name has no clear leader in a conversation, the Inbox
asks once, with the evidence. It asks only about a conversation you take
part in (a message conversation with one person, or an email thread you
wrote in), and only when at least one person who has the name is tied to
the person you were talking with. In mail you only received, a first name is
most often a signature or a mailing's wording. The question reads:

> In your messages with Lena Park, who is "Theo"? Theo Marsh: you two have a
> group chat with him. Theo Alvarez: you were at his birthday dinner.

The card names at most three people, the ones most tied to that participant.
The answer writes an alias scoped to that participant, so the same name in
their next conversations needs no question, and the conversations already
read that named them are read again. "Someone else" and "Not sure" close the
question without an alias. The card carries no count or badge. Suggestions
outside a project have no daily limit since 2026-12-02 (the project owner:
"Rm the limit for now?", then "Yes, both"): a suggestion refused for the
limit was lost, because the conversation it came from had already been
read. Holding suggestions in a backlog and showing a set number each day is
not designed yet.

## Not in this plan

- A decision model for scores (decision 5).
- Who spoke in a recording: speaker attribution is parked.
- Nicknames for places and organizations beyond the aliases you type.
- Merging people, and who is on the other end of an address
  ([identity-plan.md](identity-plan.md)).

## Slices

1. **Unique first names.** Built. Step 1 in `sessionize/about.rs`, you left
   out of the candidates, and first-name cases in the evaluation
   (`tests/fixtures/about_eval.json`, now twenty-two conversations: a person
   named by a first name only they have, and a first name two people share
   that must not be offered). The model run on 2026-12-02 made 21 links: 20
   expected, 1 that should not have been (c12, the car as only how someone
   got to the clinic, which the run before had left alone), and 1 missed
   (c05).
2. **Scoped aliases.** Built. Migration 0152 creates `wiki_aliases`, moves
   every jsonb list into it with `made_by = 'earlier'`, and drops the three
   columns. `api::aliases` holds adding, the editor's list, moving on a merge,
   and the SQL every reader shares. The readers moved: the wiki API, page
   subject search, wiki-first search, the editor's names, the day writer and
   day picture, project name matching, the send-iMessage tool, merges, the
   person-to-organization change, and the candidate finder, which also
   offers a subject by an alias scoped to someone in the conversation. The
   contacts ingest writes `made_by = 'contacts'`. An alias you typed may be
   two characters; one from anywhere else needs three to offer a candidate.
   The alias editor keeps the case you type, and the model's SQL catalog
   lists the table.
3. **Shared first names.** Built. `about::shared_first_names` finds a
   capitalized first name several people have, leaving it to a person in
   the conversation who has it. `about::choose` scores each holder by ties
   to the people in the conversation: one for each conversation both were
   in and each calendar event both attended, two for each earlier
   conversation with them that named the person in full, five for a
   related name on either one's contact card. `about::leader` offers the top
   one only at two or more and three times the next. A recording, with no
   one in it to go on, chooses no one. The evaluation has twenty-three
   conversations; c23 is a shared name code chose. Its model run on
   2026-12-02 made 20 links, all expected, and missed 2 (c01, which the run
   before had linked, and c05).
4. **The question card.** Built. A suggestion of kind `who` (migration 0153)
   asks "Who is “Theo” in your messages with Lena Park?" when `about::choose`
   finds no clear leader in a conversation with one person; a group or a
   recording is not asked about. The card offers up to three people, the
   strongest ties first, each with their strongest tie, then "Someone else"
   and "Not now"
   (`ChangeDetail.svelte`). `api::suggestions::answer` writes an alias scoped
   to that person (`made_by = 'answer'`) and marks the recent conversations
   with them that named the word to be read again
   (`about::read_again`), apart from one the person chosen takes part in,
   where the name heads their own lines. The gate asks once per name and person and
   withdraws a question once the name already means someone with that
   person. A plain accept is refused. A read of two weeks of real
   conversations on a copy of the data, 2026-12-02, asked mostly about first
   names in mail the owner had only received, offering people with no tie to
   the sender. So a question now needs a conversation you take part in
   (`summaries::you_take_part`) and at least one tie (`about::choose`).
   The card, the answer and the reading again that follows were checked in
   a browser on invented data the same day. A question's row in the Inbox
   offers no Accept, because its answer is a choice.

## What each persona gets

- **Narrative seeker:** conversations about the people you talk about land
  on their pages, because "Priya" now means Priya.
- **Quantified self:** counts stay on what was observed; a name only adds a
  link with its reason.
- **Tech prosumer:** the right Theo, chosen from who you were talking with.
- **Recovery:** a question is rare, one at a time, with no count or badge.
- **Data sovereign:** only names go to the read, as today, and every alias
  says who made it.
