# Glossary: the words Virtues uses

This page defines the words Virtues uses, in the app, its data, its prompts
and these docs. Each thing has exactly one name, so schemas, prompts, UI copy
and docs use these words and no synonyms. It covers the whole app: the
primitives, the principles the data rests on, time, subjects, resolution,
and objects, projects and tasks. The sections on time began as the
vocabulary of the timeline drawing ("The Lifeline"). Its reasoning is in that
artifact, and this page lists only the decisions.

## The primitives in one screen

Read this first. Each word has one meaning, and the sections below give the
detail. "Not built" marks what the owner decided on 2026-12-01 and
[threads-plan.md](../plan/threads-plan.md#the-model-from-2026-12-01) still
has to build.

| Word | What it means | In code today |
|---|---|---|
| **You** | The person whose server this is. Every main link ends at you. | Your page is `narrative_identity`. As the end of a main link you have no row yet. |
| **Subject** | A person, a place, an organization or an object in your life. It has a wiki page and no state. Only these four are subjects. | the four tables below. `subject_type` and `subjects.rs` also cover the day, year, chapter and life pages, which are not subjects. |
| **Person** | Someone in your life. A pet is a person's row. | `wiki_people` |
| **Place** | Somewhere you go. | `wiki_places` |
| **Organization** | A company, a school or a team. | `wiki_orgs` |
| **Object** | A particular physical thing, such as a car or a boat. | `wiki_objects`. Rust and web identifiers still say thing. |
| **Project** | Something you mean to get done or keep to. An Active project has a goal and the date it ends, so no project runs forever. One with no goal yet waits in Backlog. A project cannot hold a project. | `app_projects`. The request field `threadId` and the response field `threads` still say thread. The server does not require a goal yet. |
| **Goal** | What a project aims for, with the date it ends. An Active project must have one (owner, 2026-12-02). A goal can be judged once at its date, or each day, week or month until that date. | `app_projects.goal`. `instructions` held a description, which the owner removed on 2026-12-02; the column is not dropped yet. The date is `target_on`, and `target_span` widens it to the week, month or season it falls in. A period that repeats is not built. |
| **Shape** | The three choices that make a goal trackable: what is counted (a total that adds up, or a reading such as a weight or a time of day), the line (at least, at most, or between two values), and the end (always a date, with or without a day, week or month the goal is judged in until then). Your server reads it from the goal, and the person can change any part (owner, 2026-12-02). | Not built. A goal is free text with one date. The design is in [project-shaping-plan.md](../plan/project-shaping-plan.md). |
| **Virtues Tracking** | The one switch on a project. On, your server links the records, chats, messages and transcripts that fit the goal, and shows progress and insights for it. When it turns on, your server looks back once over the records since the project started. It is on when a project starts Active, and it can be turned off (owner, 2026-12-02). | `app_projects.is_tracking`, which needs `goal` and `target_on` and which nothing reads yet. Adding is still its own column, `is_adding_automatic`, which only the filing of conversations reads. Progress, insights and the look-back are not built. |
| **Progress** | What Virtues Tracking shows. For a goal with a date, it is what is done and what is left. For a goal judged each period, it is how many recent periods met the line. It never shows a run of days. | Not built. |
| **State** | Backlog, Active, Finished or Archived. Only a project has one. Backlog is a project not defined yet: later, not now. It is not a place to keep things. | `state` |
| **Status** | One to three sentences on where a project stands. It is separate from the state. | `current_status`, with who wrote it. Nothing on the server writes one. The Projects list shows it. |
| **Link** | A task, a project or a record points at a subject or a project. It can have none or several. | `app_project_items`, `app_task_links`, `wiki_refs`, and `object_id` on a task |
| **Main link** | The one link where something belongs and counts once. For a project the app picks it: you, the only link, or the first one added. For a task it is the project or subject it sits under. | `main_subject_url` for a project: the server reads back the one you chose, or else the first subject linked. The home columns on `app_tasks` for a task. |
| **Task** | One step. Its main link is a project or a subject, or you when it has neither. | `app_tasks` |
| **Record** | One row from a source: something that happened, or something planned such as a calendar entry. | `data_*` |
| **Suggestion** | A change your server proposes, which you answer with one tap. | `app_suggestions` |
| **Insight** | A sentence your server tells you, with its evidence. | Two SQL rules in `api/notes.rs`. The rest is planned in [thread-agent-plan.md](../plan/thread-agent-plan.md). |
| **Page** | A document. Your own pages are in Pages, and a subject's or a day's page is in the Wiki. | `app_pages` for your own, `wiki_articles` for the Wiki's |
| **Chat** | An exchange of messages between you and your assistant. | `app_chats` |
| **File** | Something you uploaded or saved. | `app_drive_files` |
| **Source** | A connection that brings records in, such as your calendar or your phone. | the sync and import skills that `skills/sources.toml` lists |
| **Conversation** | A session where people talk: messages, an email thread, a recording, or a chat from another assistant. It is the word people see for a session. | `data_message_session`, `data_email_session`, `data_ai_chat_session` and `data_audio_session`. `data_browsing_session` is a session and not a conversation. |
| **Inbox** | The list of what is waiting on you. A thing leaves when you answer it, or when life answers for you. | open `app_suggestions`, with `app_inbox_marks` and `app_inbox_rules` |
| **Pin** | A shortcut you keep in the sidebar. A folder in Pinned holds pins for a general interest: one level deep, with no goal, state or tracking. | `app_pins`. Folders are not built. |

Words we do not use: thread and thing (replaced on 2026-12-01), Magnet, Adding
and a project's description (merged or removed on 2026-12-02), aim and end
as words beside goal, telos for a project's end, entity for a subject,
subject for a day, year, chapter or life page, topic, folder as a kind of
project, cancelled as a state, and home, also about, parent and child, and
involves for a connection.

## Principles the data and the app rest on

These hold for the schema and for what a person sees.

1. **Everything has one main link and can have many links.** The main link is
   where a thing lives and where it counts once in a total. A link is any
   other place it shows. Main links form one tree that ends at you (owner,
   2026-11-24 and 2026-11-25). A main link is never missing: when your server
   cannot place something, the main link is a default, and your server
   proposes a better one for the person to confirm. The default is you, for a
   project, a task, a session or a record alike (owner, 2026-12-02). Projects
   and tasks have main links today. A chat has at most one project, and
   pages, files and records have no main link yet.
2. **Signal is not a node.** Signal is the raw readings a source sends: a
   heart-rate reading, a GPS point or a five-minute audio slice. It gets no
   links. Sessionizing rolls signal up into sessions, such as a conversation,
   a stay at a place or a run of browsing, and a session is the first thing
   that gets a main link. A reading belongs to its session by its time, so
   no link is stored for it. The sessionizers are in
   `virtues-core/src/sessionize/` and call no model. The read of a
   finished conversation is in the same folder (`summaries.rs`, `about.rs`)
   and does call one (see [Resolution](#resolution)).
3. **Time is free.** Every record has a time, so it falls in a day, a year and
   a chapter without a stored link. Links are only for meaning.
4. **Only a project has a state and a goal.** A subject has a page and no
   state, so a person's page never shows Active or Finished. A project is
   Backlog, Active, Finished or Archived, and only a project with a goal can
   be tracked or finished.
5. **What your server writes cites records.** A day page, a summary, an
   insight or a project's status points back to the records it rests on, and
   text a model wrote carries the provenance *generated* (see
   [Provenance](#provenance)).
6. **Your server proposes and the person decides.** Only the person makes a
   project or names an object. Your server can suggest one, and the person
   answers with one tap. Your server files something into a project without
   asking only when the project's Virtues Tracking is on. It never names a value
   for the person.

## The three axes

Every item in the timeline can be placed on three axes.

| Axis | Question it answers |
|---|---|
| **Time** (granularity) | how long a span is — from a single timestamp to a whole life and beyond |
| **Tense** | what we do with it — record it, use it as context, or check it later |
| **Page vs. attachment** | whether it has a place on the timeline at all |

## Temporal primitives

A **temporal primitive** is one value on the time axis: a kind of span that can
have a page of its own. The table lists them from shortest to longest
and says whether each gets its own page. The rule: **a primitive gets a page
only if it says something the primitive below it cannot.**

| Primitive | What it is | Gets a page? |
|---|---|---|
| infinitesimal | a record's timestamp | no — it is a raw data point |
| session | one continuous observation (a visit, a recording) | no — sessions are evidence used to build events |
| event | a bounded stretch of a day | no — an event is one line on a day page |
| **day** | the smallest span people tell stories about | **yes** — the basic unit of the day pages |
| week | a recurring routine; people rarely describe a week as a story | no |
| month · quarter | a calendar range used for filtering | no |
| **year** | the other span people commonly tell stories about | **yes** |
| **chapter** | a partition of the life — 5–10 in view at any age | **yes** — named by the person |
| **life** | who this person is | **yes** — exactly one |
| ∞ (telos) | the person's long-term purpose | no — it is a direction, so it has no page |

- **Chapter** is a *partition*: contiguous, exclusive, tiles the life. It
  answers "where am I right now." The system can detect likely boundaries
  from changes in the data; the person names the chapters. The partition is
  **normalized**: a life is shown as 5–10 chapters at any age. New chapters
  open at the front and older ones merge behind (university and the first job
  become "the twenties"), so older periods get coarser and the count stays
  small enough to read. The system offers a merge to the person; it never
  merges chapters silently.
- **What is over stays what it was.** A stretch of the life is a chapter, an
  afternoon is an event on its day, a finished or dropped project is still a
  project, and a write-up of any of them is a page. No primitive exists for
  "something that is over". **Story** is not a word here: it named a subject
  the person declared until 2026-11-16, when `wiki_stories` became
  `wiki_things`, renamed `wiki_objects` on 2026-12-01 (see
  [Object, project, task](#object-project-task)), so an older commit message
  or record that says story means an object.
- A day's page is written once on its own, when the day closes, and again
  only when the person asks (Rewrite this page). Years and chapters are
  revised by the wiki editor, when it is on, as the days beneath them are
  written, a rewritten day included. The live maintenance load is four
  time-articles at any moment, whether the person is twenty or eighty.

## Tense

Time says how long a thing is. **Tense** says what the system does with it.

| | Past | Present | Future |
|---|---|---|---|
| What it is for | fidelity | context | commitment |
| The work | resolve what happened | ground what to say now | declare what should |
| Artifact | the record — events, days, chapters | the **brief** — assembled, never stored | plans and **commitments** |
| Can it be wrong? | yes — so it must cite | no — only stale | not yet — graded when now arrives |
| Fails by | confident wrong facts | a stale core | a promise never revisited |

- **Only claims about the past can be wrong.** A claim about what happened
  can be checked, so it must cite the evidence it rests on. Citations are how
  the past tense is built.
- **The present is assembled on demand and never stored.** A person can write
  about the past and declare plans for the future, but nobody writes the
  present. The **brief** is the one present-tense page: where the current
  chapter stands, what is open, what has stood out recently, and what is
  worth asking. It is derived from settled data, read during the day, and
  never revised.
- **Future items are grouped by what closes them, not by how long they
  last.** Their purpose is to allow a comparison later: when a planned date
  arrives, the system can check whether it happened. All four kinds reduce to
  one primitive, the **commitment**: a body, a horizon, and the two ways a
  project closes, *finished* and *archived*. An **aspiration** is not a
  future-tense item at all. It never starts or finishes; it is part of the
  life page, as a direction.
- Two rules. First, the **task** list (the Tasks page, `app_tasks`) is where
  commitments become visible, and it never nags: no badges, no counts, no
  reminder the person did not ask for. A commitment that slips is just data
  about the person. Second, the system never offers a grade unprompted (it
  makes the comparison available and does not comment on it).

## Subjects and attachments

A wiki page is about one of eight kinds: a subject (a person, a place, an
organization or an object) or a span of time (a day, a year, a chapter or the
life). Some things with a page have no place on the timeline.

| Kind | What it is | Its tense |
|---|---|---|
| Page · time-shaped | a day, a year, a chapter or the life: an interval that can hold a story | computed from the interval |
| Page · subject | a person, a place or an organization found in the record, or an object the person names | none — a subject is not past or future |
| Attachment · claim | an unsettled observation, pending a person | whatever it cites |
| Attachment · citation | record R mentions subject S at time T | the referring record's own |
| Attachment · rule | a standing constraint that outranks context | none — rules do not expire |

- The time-shaped pages are the temporal primitives that get a page, listed
  in order. Subjects are not on the time axis at all. A day and a person are
  the same *kind* of thing: something that can have a page.
- **A page counts only if other things can cite it.** Storing it is not
  enough. A year that could not link to the days it is built from would be
  only a caption; it would make no checkable claim.

**Only the four are subjects** (owner, 2026-12-01). On screen, in docs and in
new code, a subject is a person, a place, an organization or an object, and
those four are the subjects a project can link to. A day, a year, a chapter
and the life are pages and never subjects. The schema is older than this rule
and uses both words differently:

| column | what it holds | why |
|---|---|---|
| `wiki_articles.subject_type` | all eight kinds of page | anything with a page |
| `wiki_refs.entity_type` | person, place, organization, object | a record can only point at a subject |

A record cannot reference a year. A year is a partition we impose; it is not
something an email mentions. So the two lists are different on purpose, and
aligning them — which looks like obvious tidying — would be wrong.

"Entity" is never a synonym for "subject". It appears only in schema
columns (`wiki_refs.entity_type`, `entity_type` and `entity_id` on
`wiki_aliases`, and `entity_id` on `wiki_ref_removals`) and in the code that
resolves records to subjects (`entity_resolution/` and `api/entities.rs`).

The registry in
[`virtues-core/src/api/subjects.rs`](../../virtues-core/src/api/subjects.rs) is
this section in code: one row for each of the eight kinds of page, and
everything that varies by kind hangs off it. Its name is older than the rule
above.

## Resolution

**Resolution** is how a record gets its links: to the subjects in it or about
it, and to the project it belongs in. It runs after a source brings records
in. Code makes every link it can prove from the record itself. A model reads
only whole conversations, and code checks what it answers. What neither can
settle is asked of the person. Resolve and resolution mean only this on this
page, except in [Prudential context](#prudential-context), where resolution
is how fine a view is.

| Word | What it means | In code today |
|---|---|---|
| **Entity resolution** | Code matches a record to the people, places and organizations in it: who sent or received a message or an email, who attends a calendar event, where a visit was, which business a payment went to. The same record always gives the same link, and no model is asked. | the `entity-resolution` skill and `virtues-core/src/entity_resolution/`. It writes `wiki_refs` rows with the role sender, recipient, attendee, location or merchant. |
| **Sessionizing** | Grouping records into sessions (principle 2): messages, email and chats from other assistants into conversations, browsing into runs, and a day's recordings into conversations. | the `session-cut` skill and `virtues-core/src/sessionize/`. The day pass cuts recordings. |
| **Semantic resolution** | One read of a finished conversation by a model. It returns a title, a summary, the project the conversation belongs in, what it is about, and any task it leaves for you. The model has no tools; code applies its answer. | the `semantic-resolution` skill on the Lite slot, and `sessionize/summaries.rs` |
| **About link** | A link from a conversation to a subject it is about, made by that read. It carries a reason, the person can remove it, and one removed is not made again. Code picks the candidates, so the model cannot create a subject. It is not contact: a count of how often you saw or heard from someone leaves it out. The words "also about" stay out of use. | `wiki_refs` with `role = 'about'` and a `reason`, written by `sessionize/about.rs`. Removals are in `wiki_ref_removals`. |
| **Alias** | Another word a person, a place or an organization answers to. It applies everywhere, or only in conversations with one person. | `wiki_aliases`, with `with_person_id` for the one person and `made_by` for where it came from |
| **Name resolution** | Deciding who a first name in a conversation means. A name only one person has means that person. A name several people share is scored by their ties to the people in the conversation, and a tie becomes a question. No model decides. | `sessionize/about.rs` for the scoring, `ask_who` in `sessionize/summaries.rs` for the question |
| **Question** | A suggestion that asks the person something only they know: who a name means, or what a place is. | `app_suggestions` with the kind `who`. Place questions are in `api/place_review.rs` and are not suggestions yet. |
| **Suggestion gate** | The one function every suggestion passes through. It refuses a repeat, a task you already have, and a task worded again from the same conversation, among other checks. | `api::suggestions::propose` |
| **Spoken request** | Words you say to your server by name, or with "remind me". They are the only words that act without a tap: a task, a note or an answered question. | the `spoken-requests` and `answer-resolution` skills. `transcription-resolution` makes the text they read. |

The order is fixed: a source's sync, then entity resolution, then
sessionizing, then semantic resolution an hour after a conversation goes
quiet. The design is in
[resolution-pipeline-plan.md](../plan/resolution-pipeline-plan.md),
[name-resolution-plan.md](../plan/name-resolution-plan.md) and
[semantic-resolution-plan.md](../plan/semantic-resolution-plan.md).

**What is linked today.** Messages, email and calendar events are linked to
people, visits to places, and payments to organizations, all by code. A
conversation is linked to any subject by an about link. Photos, browsing,
documents, bookmarks, listening and health records have no links, and an
object is linked only by an about link.

## Object, project, task

Subjects are nouns: people, places, organizations and objects. A project is
something the person does or keeps. A task is one step. A record is something
that happened.

The words changed on 2026-12-01: "thing" became **object** and "thread"
became **project**. The tables, columns, HTTP paths and routes below use the
new names (migration 0149).
Rust and web names say project since 2026-12-02. These keep the old word
on purpose: the request field `threadId` and the response field `threads`,
which older apps send and read; the stored values `start_with = 'threads'`,
the sidebar door id `threads`, the Inbox arrangement `threads`, three
browser storage keys and the AI call name `setup_thread_suggestions`; and
the chat sky's `Thread`, a strand that is a
project, a page or a chat.
TODO(2026-12-02): migrate what still says thing, and the note tool's
`thread` argument, which the model sees. Slice 29 of
[threads-plan.md](../plan/threads-plan.md#the-model-from-2026-12-01) lists
them.

An **object** is a particular physical thing in the person's life that is not
a person, a place or an organization: the car, the boat, the bicycle. The
person names it, and it gets a page in the wiki. It is a subject:
`wiki_objects`, subject type `object`, the API is `/api/wiki/objects`, and the
route is `/object/{id}`, listed in the wiki's Objects room at `/wiki/things`.
Ids keep the `thing_` prefix. Only the person
names one; the server never does. Its page lists the projects and tasks under
it. A conversation can point at an object: the
per-conversation read files an about link to it (migration 0151, see
[Resolution](#resolution)). No other record is linked to an object, which is
the uncitable gap below. A
general interest or an area of life is not an object and gets no wiki page.
A pet is not an object either: it is a row in `wiki_people`.

A **project** is something the person means to get done or keep to:
finishing a kitchen remodel, training for a race, or studying three mornings
a week until spring. There is one kind. An Active project has a goal and the
date it ends (owner, 2026-12-02), so no project runs forever. The goal is
judged once at that date, or each day, week or month until it. A habit is a
project of the second sort: when its date comes the project finishes, and
the routine can go on without it. A project with no goal yet waits in
Backlog, which means later and not now. Virtues Tracking gives a project
progress and insights. The person makes a project, or says yes when the
server suggests one. It ends when the person finishes or archives it: `state`
becomes `finished` or `archived`, and `archived_at` says when. It holds
tasks, records, and the pages, chats and files the person made or kept. It is
not a subject: it has no place on the timeline and gets no article of its
own yet.

What is not a project, and where it goes:

| It is | It goes |
|---|---|
| a particular person, place, organization or object | a subject, with its page in the Wiki. A project can link to it. |
| one step | a task |
| something to keep handy | a pin |
| something with no goal yet | a project in Backlog, whose first task is to define the goal |
| a general interest, such as model trains | a folder in Pinned (owner, 2026-12-02). The wiki has no topics. Not built. |

Your assistant is meant to use this table when it helps someone shape a
project: it asks for the part of the goal that is missing, says what it can
count from the person's records. It never advises against tracking. That
help is not built.

A project can link to any number of subjects, or to none. One link is the
**main link**: the person when there are no links, the only link when there
is one, and the first one added when there are several, until the person
changes it. The main link is where the project counts once in a total. The
goal, tracking and the main link are built (migrations 0147 and 0148), and
progress is not.

In code a project is `app_projects`, its contents are `app_project_items`, and
a chat or task is bound to one by `project_id`. Ids keep the `nb_` prefix. A
project cannot contain a project. The HTTP API is `/api/projects`, and the
routes are `/projects` and `/project/{id}`. A project's links are the subjects
among its `app_project_items`, and `main_subject_url` stores the main link the
person chose; the server reads back that one, or else the first subject
linked. The goal is `goal`,
`instructions` is the removed description, and the target is `target_on`
with `target_span`. The server does not yet refuse an Active project that
has no goal. A
message or email conversation is `conversation_id`, which is unrelated. The
unit was called **notebook**, then **project** from 2026-09-21, then
**thread** from 2026-11-17 to 2026-12-01, so an older commit message or
record that says notebook or thread means this. The request field
`threadId` and the response field `threads` keep the old word for older apps.

A **task** is one step (`app_tasks`). Its main link is a project, a person,
a place, an organization or an object (`project_id`, `person_id`, `place_id`,
`org_id`, `object_id`). When all five are empty, its main link is you. A
task can recur: it comes back `recur_every` `recur_unit`s after the day the
person finishes it, so one occurrence is open at a time and a missed one
never piles up. What recurs on fixed dates is a recurring calendar event.
Tasks are the person's own list; work the server does on a schedule is a
skill.

Two words name every connection (owner, 2026-12-01). The **main link** is the
one place something belongs: the project or subject a task sits under, and
the subject a project is mainly about. A **link** is any other place it
shows. A project's page already says "the main one" for its main link. In
code a task's main link is still called its home (`TaskHome`, `HomeMenu`),
and its other links are `app_task_links`. A main link for every record was
decided on 2026-11-24 and is not built.

## Provenance

Every span of text or drawing carries exactly one provenance.

| Provenance | Meaning |
|---|---|
| **observed** | sensors recorded it; corroboration is countable |
| **authored** | a person named or wrote it |
| **generated** | a model wrote it — the system's own output, never sole warrant for a claim |
| **intended** | it has not happened yet — calendar, plan, commitment |

## Gaps

**Never write "gap" without a qualifier.** There are four kinds, they mean
different things, and different actors close them.

| Gap | What is missing | Closed by |
|---|---|---|
| **unobserved** | the record itself | a source — or acceptance |
| **unnamed** | a chapter over real record | the person — the drag-and-name gesture |
| **uncitable** | the join from an object to the records about it | the system — an about link joins a conversation to an object; nothing links other records to one |
| **unplanned** | anything past the horizon | a commitment, or nobody if the person chooses; an unplanned gap is information and not a failure |

The timeline always draws gaps and never hides them. Each gap prompts the next
step: observation creates unnamed gaps, naming them creates chapters, chapters
provide context, and that context makes the brief useful.

## Prudential context

These terms describe what a person actually remembers, and they set the
budget for what the box keeps in a model's context.

| Term | Meaning |
|---|---|
| **base context** | who I am — loaded always, at no distance |
| **cached context** | the last hours and days — full resolution, no act of recall |
| **salience** | what stays visible as the view gets coarser with distance: surprising or costly events; computed from data |
| **significance** | what stays visible longest: weight the person assigns; declared by the person, never inferred |

The timeline has two named projections. **The mind** is logarithmic: space is
allocated by distance from now, the way memory treats a life. **The record**
is linear: every year gets the same width, the way an archive stores it. Both
are valid, and switching between them is a visible toggle on the timeline, not
a setting in preferences. The linear projection needs a **window**, a
resolution control that steps through life, decade, year, month, week, and
day. The logarithmic projection has no window, because it already shows a
whole life and a single afternoon in one frame; a linear scale cannot.

The same curve is used twice. Rendered, it gives the mind projection its
geometry (horizontal space shows attention, each band shows a resolution).
Written out as prose, it becomes the brief. Salience needs its own visual
encoding: we tried mapping it to height on the spine and it looked like noise,
so the spine is drawn at a uniform height and the encoding is still undecided.
The wording of a sentence must match its distance from now — "yesterday
you…", "last week you…", "in 2015 you…". A sentence at the wrong granularity
sounds wrong even when the facts are right.
