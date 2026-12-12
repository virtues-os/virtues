# Narrative Identity

*The canonical definition of the document and of how the chat prompt carries
it. "NI", "the document" and "In your own words" all mean the document defined
here.*

## What it is

**Narrative identity is the part of a person's context that cannot be derived
from their data: who they are, why they are that way, and what they want
their life to be for. The person writes it in their own words, it is stored on
their own server, and their assistant reads it before every conversation.**

Their data shows what happened. Without the document, a model fills the rest
with population averages: agreeable, agnostic, slightly therapeutic. Every
conversation and every suggestion depends on it.

## One document, and rules are separate

- **There is one document and no abridged copy.** Two versions of one identity
  drift apart, and a machine abridger invents standing directives ("be direct,
  don't go easy") that steer every chat. `chat.rs::build_narrative_identity`
  reads the article prose (`wiki_articles`, subject `narrative_identity`) and
  sends it whole, cut at a paragraph boundary past about 2k tokens
  (`NI_BUDGET_CHARS`).
- **The document is a wiki article page**, with the editor and history. The
  next message carries an edit, because there is no derived copy.
- **The interview also writes `wiki_chapters`**: the person's own division of
  their life into chapters, with a page per chapter.
- **Rules are not part of the document.** The document describes who the
  person is, and the model weighs it as context. A rule (`wiki_rules`) is a
  standing instruction the model follows without exception. "I left my old job
  last year" belongs in the document. "Never raise my old job unless I do" is
  a rule. Mixing them makes the document read as a policy file.

## What belongs in it

Everything below, when the person offered it:

- **History**: the chapters and what ended each; formative events; losses.
  Trauma belongs here when they put it here, named plainly in their words and
  never dug for.
- **Present**: worldview and religion; what they care about; the principles
  they live by; temperament, virtues and vices; the strongest pull (money,
  power, pleasure or fame); addictions and what they are up against.
- **Future**: goals; the three-year and ten-year wants; the feared future the
  assistant should help them notice they are drifting toward.
- **Bonds**: who matters and in what way, one line per person, written by the
  person (`bond` on the person's row). The recent-people list in
  circumstances shows who has been around lately, which is a different thing.
- **Self-frameworks**: MBTI, Big Five, Enneagram, attachment styles, any
  vocabulary the person uses about themselves. **Self-reported only.** The
  machine never administers, infers or assigns a type.
- **Voice**: the drafter keeps their wording, so their diction and the names
  they call things carry into the document.

## Provenance

1. **User-authored, never inferred.** Values, wounds, purpose and type cannot
   be derived from behavior. There is no generator that drafts the document
   from observed data.
2. **The machine writes it only while it is empty.** The drafter arranges the
   person's interview words into the first document. After that the person
   edits it and the machine never overwrites it.
3. **The machine may propose; only the person approves.** It may offer a
   chapter draft, a wording or a question. Nothing enters an identity page
   until the person accepts it, and the person's edit is the acceptance. The
   machine never sets the person's goals or values. If someone else writes a
   person's identity, it is no longer their own account.
4. **A chapter never enters the life story unedited.** The person edits it
   first.
5. **Machine drafts describe events neutrally.** A draft titled "The Decline"
   passes judgment. Drafts use words the person has already used, and
   evaluative names are offered only as questions.
6. **The document is in the first person.** A second-person draft reads as the
   machine describing them back to themselves. The assistant's prompt says
   that "I" in the document is the person and never the model.

## How the assistant uses it

The document is background knowledge. It shapes tone, what to suggest and what
never to suggest, and the assistant almost never mentions it.

- Never recite it back ("as an ISTJ, you…", "given your old job…").
- Never use it to explain them to themselves ("you do this because…").
- It sets defaults without comment: what a good suggestion means for this
  person, and which vices not to feed.
- **Do not side with the document by default.** An assistant that reads a
  self-written identity before every conversation can end up confirming the
  person's view of themselves, and sycophantic agreement reduces people's
  willingness to repair conflicts (Cheng et al., *Science* 2025). Attribute
  ("you've written that…") and treat the document as the person's own account
  as of a date.

## How it comes to exist, and how it grows

- **Created in the interview.** The interviewer chat
  (`chat_narrative_interview`) asks one question at a time, with the prompt in
  `agent/prompt.rs` ("The territory"). Six territories, in order: the
  chapters, what makes them unlike others, who they admire, the strongest
  pull, what they believe, the shape of a day.
- **`write_it_up` closes the interview.** It is the interviewer's one tool. A
  separate drafter writes the document and the chapters, and the person cannot
  reply in that chat afterwards. The interview closes only on the person's
  say-so.
- **Never finished.** An account of a life cannot be complete, and saying so
  keeps perfectionism from stopping the first draft.
- **Corrected by editing.** The person rewrites the page whenever they like.
- **Not built: the resolution queue.** It would ask one question at a time,
  later, with evidence attached ("you have written to this person for years.
  Who are they to you?"). A question with evidence is easy to answer, and the
  queue only asks; it never writes to the document.

## Its place in the system prompt

The chat prompt is an ordered registry of named blocks
(`api/chat.rs::build_system_prompt_blocks`, rendered by
`agent/prompt_blocks.rs::assemble`). Stable blocks come first for prompt
caching, and `rules` comes last so it is the most recent text.

| # | tag | carries | author | cadence |
|---|---|---|---|---|
| 1 | `base` | one string (`agent/prompt.rs::build_personalized_prompt`): the identity, `<why_virtues>`, `<capabilities>`, `<purpose>` (the ranking), the character and the owner's style notes, `<replies>` (ending with the owner's units), `<voice_example>`, `<narrative_identity>` (the document, whole), `<tools>`, and page guidance | us and the person | slow |
| 2 | `circumstances` | the computed present | SQL only, no model | fixed per chat |
| 3 | `coverage` | which data exists, per table, as a date range, so "there is no data for this" differs from "nothing happened" | SQL only | fixed per chat |
| 4 | `active_project` | the project the chat is in | the UI | session |
| 5 | `skill` | the running skill's file body, if any | us | per turn |
| 6 | `active_context` | the open page's content | the UI | per turn |
| 7 | `rules` | the subjects the person said never to raise | the person | every turn |

- **The ranking is stated once**, in `<purpose>` near the head of `base`
  (`agent/prompt.rs`): rules come first, then what the person says about
  themselves, then their record, what they asked, and their time and money.
  Of everything drawn from the record, only rules are instructions; the
  narrative identity and circumstances are information. The registry's
  `rung` values carry the same ranking and must stay in sync with it.
- **One error policy.** A block that fails is logged and left out. It is never
  filled with a default. An empty block renders nothing, because an empty
  `<rules>` would teach the model the section is noise.
- **Bytes must be stable.** Every query ends in a total `ORDER BY` and the
  clock is computed once per assembly. One changed byte in the system message
  costs the cached prompt and the whole history behind it.
- **The cache split is fixed.** The first per-turn block (`skill`) starts the
  uncached tail, so `skill`, `active_context` and `rules` are re-sent each
  turn whether or not a block rendered. A page opening must not move the
  boundary.
- **The current time is not in the prompt.** Each of the person's messages
  opens with when it was sent (`compaction::build_context_for_llm`).
- **Words.** Say "your life story", never "portrait": someone else paints a
  portrait, and this document is written by the person. The person's page is
  named "In your own words".

Not built:

- `<current_chapter>`, a machine-drafted, person-edited narration of the
  period between the life story and today. The recently written days in
  `<circumstances>` stand in for it.
- Splitting `base` into separate character, narrative identity and tools
  blocks, and per-block budgets.

### Memory

Not built into the prompt. The registry has no memory block, and no code
reads `app_assistant_memories`, the table of per-note rows in three lanes
(facts, manner, practices) that migration 0013 created; only `virtues export`
lists it. The rules for any future machine-written memory stand:

- The person can read and edit every note, and the machine never revises or
  retires a note the person edited.
- Never build a machine-written channel about the person that the person
  cannot see.
- Machine-written blocks carry who wrote them, from what evidence and when,
  because ingested content can poison memory.
- To decide between memory and the document: if a stranger who spent 200
  hours beside you could learn it, it is memory. If getting it wrong would
  offend the person and not just inconvenience them, it may only come from
  the person.

### Circumstances

The computed present: who, what, where and when, from SQL with no model. The
sections are one registry (`api/circumstances.rs::SECTIONS`), in order: the
as-of time, identity, the chapters as the person named them (names and years
only), place, today's events, the calendar, tasks, recent people, active
projects (`projects`), last night's sleep, recently written days, connected
sources, keys and connections.

- The as-of time is floored to the quarter-hour and computed once, so every
  line derives from the same instant.
- The block is fixed per chat (`prompt_blocks::held_per_chat`), because it
  moves with every ingest and a changed system message loses the cache.
- Each section has a fixed line cap and a deterministic query. A section with
  no data renders nothing, and one whose query fails is logged and omitted.
- Every free-text field is clipped and its angle brackets escaped, because
  titles and names come from ingested data and land in the system message.
- **Recent people** carry ids and are labelled as recency, not significance.
- **Not built: observances**, the recurring dates the person keeps (fasts,
  sabbaths, anniversaries). When built, they come from user-authored sources
  only.

### Rules

Built: the `rules` block lists the active `avoid` rows of `wiki_rules` under
"Never raise these unless they do". `defend` rows ("help me keep to this")
are retired and never read. Nothing in code caps the number of rules.

- **Keep rules few, 3 to 10.** A rule works by removing options. With many
  rules some conflict, the model weighs them, and a weighed rule behaves like
  a preference.
- **Only imperatives.** One aspiration ("I'm trying to read more") makes the
  model treat every rule as advice. Aspirations go in the document.
- **Changing a rule takes an explicit step** by the person, with no settings
  toggle, so it still applies when their mood changes.
- **Rules go last in the prompt**, outside the cached prefix.
- Not built: a short digest of the rules re-sent near the live turn in long
  conversations, where the end of the system prompt sits far from the latest
  message.

## What it is not

- It is not a psychological evaluation, and the machine never records its own
  opinions of the person in it.
- It is not a memory store or a fact database.
- It is not a summary of the person's data.
- It is not the system's private notes about the person. The person can read
  every word, because every word is theirs.
