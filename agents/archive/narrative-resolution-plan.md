# Narrative Resolution

**Status:** Archived 2026-12-02 (the project owner: "rm that plan then
right?"). It planned a standing queue of what your server does not know,
with its own table, scoring and page. None of that was built. Questions are
asked as Inbox suggestions instead, through `api::suggestions::propose`: who
a name means ([name-resolution-plan.md](../plan/name-resolution-plan.md)) and
which place this is ([place-questions-plan.md](../plan/place-questions-plan.md)).
A backlog that orders them is not designed. Built from this plan: active
`wiki_rules` reach the chat system prompt (`build_rules` in `api/chat.rs`).

Goal: your server keeps a list of what it does not know about your life,
ordered by how useful each answer would be, and asks one question at a time
where the answer visibly improves something.

It fixes two problems with one queue. A question asked before the server knows
anything is an essay question; the same question grounded in data six weeks
later is easy, because people recognize more easily than they recall. And the
note rules in [`wiki-editor.md`](../build/wiki-maintainer.md) let only a person or
an editor pass promote a link into `wiki_refs`, which stands after two failed
attempts at semantic entity resolution, so something has to ask the person.
The per-conversation read now also files `about` links, each with a reason
and removable ([resolution-pipeline-plan.md](../plan/resolution-pipeline-plan.md),
decision 4); who sent a message, or where a visit was, is still never
guessed.

## What a question is

Something the server does not know, that a person could answer, and that is
worth answering. There are two kinds.

| | **identity** | **meaning** |
|---|---|---|
| asks | who is this handle? are these the same person? what is this address? | who matters? what are you up against? what should I never raise? |
| answer shape | a link, a merge, a label | prose, a choice, a rule |
| lands in | the graph: `wiki_refs`, `wiki_people`, `wiki_places` | your "In your own words" document, or `wiki_rules` |
| right answer | yes, and it can be wrong | no; it is authored |
| supply | unlimited, generated from your data | about 15, fixed |

They share the queue, the scoring, the lifecycle and the asking surface. They
do not share answer shapes: each question declares what resolves it.

## Where questions come from

**Deterministic generators** are cheap, exact and model-free. Each is a query:

- a correspondent above N messages with no `wiki_people` row
- two subjects sharing an identifier (a merge candidate)
- a place visited above N times with no label
- a proper noun appearing above N times that resolves to nothing
- a stretch of days with far less recorded than the trailing median
- a subject with many refs and no article
- a person with no stated relation to you

**Model generators** run sparingly and never on an hourly paid schedule:
reading the document for what is thin or stale, noticing that your data and
your stated identity disagree, following up on an answer.

> **A model may propose a question. A model may never supply the answer.**

A model never writes the edge, picks the merge or decides the label. Relaxing
this makes the design a third attempt at semantic entity resolution.

## Priority

Value ≈ how much of your data the unknown touches × how much it blocks. The
first term is a `COUNT` over `wiki_refs`. The second is a small fixed weight
per generator: a missing rule blocks more than a missing label.

**Do not order by score alone.** Identity questions are easy to generate and
would push out the meaning questions. The surface enforces a mix: no more than
N identity questions between meaning questions. This needs one queue, one
lifecycle and one scoring function.

## Lifecycle

    generated → open → asked → answered
                            ↘ dismissed (this time)
                            ↘ never (permanent)
                      ↘ retired (your data answered it)

- **`never` is data you authored**, the same kind of fact as a rule. It must
  survive regeneration, a re-sync and a generator deriving the question again.
- **`retired`:** if you label a place in the wiki, the question about it
  disappears unasked.

## Where questions get asked

The design: on the day page, one at a time, beside the write-up of yesterday.
You have just read the paragraph the question is about, the answer takes one
line, and it improves tomorrow's page. Always dismissible. No "Questions"
section, no badge and no count: a count makes it a chore list, and someone in
recovery sees every page.

**Open for the owner:** place questions were built since
([place-questions-plan.md](../plan/place-questions-plan.md), `api/place_review.rs`)
and are listed in the Inbox's Triage, a few at a time. Questions about who a
name means go to the Inbox too ([name-resolution-plan.md](../plan/name-resolution-plan.md),
decided 2026-12-02). Whether this queue's other questions go there or on the
day page is undecided.

## Onboarding

The proposal was to ask little up front and seed the rest into the queue. The
interview has since been rebuilt as one chat with six parts (chapters, what
makes you unlike others, who you admire, the strongest pull, what you believe,
the shape of a day), so the table of where each of fourteen questions goes is
gone. What still applies:

- "Who are the people in your life" becomes one generated identity question
  per real person, once sources have synced.
- Questions about loss, a low point or a feared future come late, after the
  server has been useful for a while. The interview asks none of them today.
- In week one nothing has synced, so nothing grounded can be asked. The
  interview covers that period.

## Schema sketch

Not final. Before adding it, check whether `app_suggestions`, which the Inbox
already answers with one tap, can carry these questions.

```sql
wiki_open_question (
  id            text primary key,   -- deterministic for generated ones
  kind          text not null,      -- 'identity' | 'meaning'
  answer_shape  text not null,      -- 'prose' | 'link' | 'merge' | 'choice' | 'rule'
  prompt        text not null,
  why           text,               -- shown behind a disclosure
  subject_type  text,
  subject_id    text,
  source        text not null,      -- 'seed' | generator name
  score         double precision,   -- recomputed
  state         text not null default 'open',
  asked_at      timestamptz,
  settled_at    timestamptz,
  answer        text                -- prose and rule answers; links land in the graph
)
```

**`id` must be deterministic for generated questions.** A generator that makes
a new id each run asks again what you said `never` to.

## What the code has

- **The interview** is one chat, `chat_narrative_interview`
  (`INTERVIEW_PROMPT` in `agent/prompt.rs`), closed by `write_it_up`.
- **Your document**, "In your own words", is an article page written by
  `api/narrative_draft.rs`. Chat reads it whole (`build_narrative_identity`).
  There is no shorter copy for the model: the abridged one drifted and
  invented standing instructions. `wiki_narrative_interview`,
  `wiki_narrative_identity` and `drafted_at` no longer exist.
- **Rules:** `wiki_rules`. Settings lists, adds, edits and removes them
  (`RulesSettings.svelte`). The interview's proposed rules stay inactive until
  you confirm them. Rules are enforced in chat only, so any new surface that
  asks or writes must read them before it ships. A failed read degrades to "no
  rules this turn" and is logged.
- **Entity resolution** (`entity_resolution/{people,places}.rs`) is
  deterministic and already finds these questions: an ambiguous handle owns
  nobody, which is right under its rules, and the case is recomputed every
  pass and dropped. `wiki_refs` has no column that says a person was asked;
  its `resolved_by` was dropped as unused in migration 0011.
- **Built outside this queue:** place questions (`api/place_review.rs`) and
  the people merge ("Same as…?" on the person page,
  `api::entities::merge_people`).

## The page: `/wiki/resolution`

1. **Open questions**, identity and meaning mixed.
2. **What you have answered**, editable. Someone who wants to answer twenty in
   a row does it here.
3. **Every rule.** Settings lists them today; link there or show them.
4. **The `never` list:** what the server has stopped asking.

## Build order

1. **Entity resolution emits** the cases it cannot resolve as question rows.
   It keeps its name and code. This is worth doing whatever happens to the
   rest.
2. **`/wiki/resolution`:** the page and answering.
3. **Scoring from `wiki_refs`**, then the mix rule.
4. **The asking surface**, one question at a time.
5. **When the document is redrafted** from new answers.

## Open questions

- What retires a meaning question? Can one ever be answered enough?
- Does the document redraft on every answer or on a threshold? The first is
  expensive; with the second, answers appear not to matter.
