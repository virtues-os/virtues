# Ontology: the kinds of thing in Virtues, how they connect, and their names

This page defines the kinds of thing Virtues holds, how they connect, and the
one word for each, across the app, its data, its prompts and these docs. Each
thing has exactly one name, so schemas, prompts, UI copy and docs use these
words and no synonyms. It covers the whole app: the
primitives, the principles the data rests on, time, subjects, resolution,
and objects, projects and tasks. The sections on time began as the
vocabulary of the timeline drawing ("The Lifeline"). Its reasoning is in that
artifact, and this page lists only the decisions.

In code, one kind of record is a record type, declared in the registry
(`crates/virtues-registry/src/record_types.rs`, `RecordType`). The registry's
grouping of record types into domains, such as health or communication, is a
taxonomy. The code said `ontology` for a record type until 2026-12-02 (migration
0155), and wire names that apps and stored chats read still do.

## The primitives in one screen

Read this first. Each word has one meaning, and the sections below give the
detail. "Not built" marks what the owner decided on 2026-12-01 and
2026-12-02 and
[threads-plan.md](../plan/threads-plan.md#the-model-from-2026-12-01) still
has to build. The decisions of 2026-12-02 about projects, tasks and the
Inbox replace everything earlier that disagrees with them, including what
this page said earlier that day.

| Word | What it means | In code today |
|---|---|---|
| **You** | The person whose server this is. Every main link ends at you. | Your page is `narrative_identity`. As the end of a main link you have no row yet. |
| **Subject** | A person, a place, an organization or an object in your life. It has a wiki page and no state. Only these four are subjects. | the four tables below. `subject_type` and `subjects.rs` also cover the day, year, chapter and life pages, which are not subjects. |
| **Person** | Someone in your life. A pet is a person's row. | `wiki_people` |
| **Place** | Somewhere you go. | `wiki_places` |
| **Organization** | A company, a school or a team. | `wiki_orgs` |
| **Object** | A particular physical thing, such as a car or a boat. | `wiki_objects`. Rust and web identifiers still say thing. |
| **Project** | A folder you make for something in your life: a remodel, a race, a class or an interest. It needs only a name. It keeps your chats, pages, tasks, files and records about that thing together. A goal is optional. A project has no state and no status, and you archive one you are done with (owner, 2026-12-02). A project cannot hold a project. | `app_projects`. The request field `threadId` and the response field `threads` still say thread. Archiving is `archived_at`, set and cleared by `POST /api/projects/:id/archive` and `/unarchive`. There is no state or status column (migration 0156). |
| **Priority** | The order of your projects, which you set by dragging. A project higher in the list matters more to you than the ones below it. It is a loose signal kept for later: your server may use it when two projects pull against each other, and nothing reads it yet (owner, 2026-12-02). The sidebar shows the first seven in this order. | `app_projects.sort_order`, which orders the list today. Nothing on the server reads it as priority. The sidebar shows seven (`SIDEBAR_PROJECTS`). |
| **Goal** | What a project aims for, in your own sentence. A project needs one only for Virtues Tracking. An end date is optional (owner, 2026-12-02). A goal can be judged once, or each day, week or month. | `app_projects.goal`. The date is `target_on`, and `target_span` widens it to the week, month or season it falls in. A period that repeats is not built. |
| **Description** | A few lines on what a project is about. Your server drafts it from the project's name, main link and goal when the project is made or Smart folder is turned on. After that it is yours: your server never rewrites it, and suggests an update when the goal or the main link changes. It shows on the project's page, where you can edit it. Smart folder works from it, and a chat in the project is given it with the goal (owner, 2026-12-02). Nobody has to write one. The owner decided on 2026-12-03 that the description goes entirely: a project shows its goal, the story's abstract and the story, and what your server keeps to judge which records fit is a note nobody reads on the page. The web stopped showing and editing it on 2026-12-03. The rest of this row is what your server still does with the text it has. | `app_projects.instructions`, which every chat in the project is given. A project made in the app without one gets a draft shortly after, written once from the name, the goal and the main link, and kept only if the field is still empty (`api::smart_folder::draft_for`). Smart folder's setup drafts one too when there is none, and that draft is also shown the titles of records a search matched. Nothing rewrites it later without you: a `description` suggestion offers a new one after a few similar removals, and you accept it or not. The suggestion to update it when the goal or the main link changes is not built. |
| **Shape** | The three choices that make a goal trackable: what is counted (a total that adds up, or a reading such as a weight or a time of day), the line (at least, at most, or between two values), and the end. The end is optional: a date, a day, week or month the goal is judged in, both, or neither. Your server reads the shape from the goal, and the person can change any part (owner, 2026-12-02). | Not built. A goal is free text with one date. The design is in [project-shaping-plan.md](../plan/project-shaping-plan.md). |
| **Virtues Tracking** | A switch on a project that has a goal. On, your server shows progress and insights toward the goal. It measures and does not gather: adding records to a project is Smart folder, which is a different switch. It is off for a new project and turns on by itself when the project is given a goal. Turning it on turns Smart folder on, because tracking cannot run while Smart folder is off (owner, 2026-12-02). | `app_projects.is_tracking`. The server and a check on the table keep it on only with a goal and with Smart folder on: turning it on turns Smart folder on, turning Smart folder off turns it off, and it turns on by itself when a project is given a goal (`api::projects::switches`). Nothing reads the switch yet, and progress and insights are not built. |
| **Smart folder** | The owner decided on 2026-12-03 that this switch and its name leave the page, and that gathering is no longer a feature of its own: your server files records into every project as it reads them, and a chat or you can add more (see the decisions of 2026-12-03 below). The web has no switch and no setup since 2026-12-03, and the rest of this row is what your server does until its half changes. A switch on a project, called Magnet until 2026-12-02. On, your server adds the records and conversations that fit the project's description, and the first time it is turned on it looks back over earlier records. Off, your server adds nothing and suggests nothing. There is no setting between the two. It is off for a new project and turns on by itself when the project is given a goal. Turned on for a project with only a name, it first shows the description your server drafted and a sample of what fits, and adds nothing until you accept the description or fix it (owner, 2026-12-02). The setup is a short exchange (owner, 2026-12-03): your server shows a few records it would add and a few it is not sure of, you move a record or type a correction and it rewrites the description, one question asks how far back to look, and nothing earlier is added until you start it. | `app_projects.is_adding_automatic`. The read of a finished conversation is shown only the projects that have it on, so with it off nothing is added or suggested. It turns on by itself when a project is given a goal. The setup is `api::smart_folder`: `preview` answers the description, a few records that would be added and a few your server is not sure of, a rough count and how far back it proposes, and adds nothing; `start` saves the description, turns the switch on and looks back (`look_back`, `look_back_asked_at`, `looked_back_at`, migration 0160). The look back covers conversations, calendar events, transactions, saved links, documents and photo favorites. Search on your server finds the candidates, the Lite slot judges them, and only a close match is added, with its reason. The server refuses the switch alone for a project with no goal that was never set up. After setup the `semantic-resolution` skill keeps it filled: its read of a finished conversation files the conversation, and a second step shows the Lite slot the projects with Smart folder on and the single records indexed since its last run, and adds each record to the projects it is clearly about (`api::smart_folder::file_new_records`). When you have taken three or more of the records it added out of a project, it asks the Lite slot whether they have something in common, and if they do it asks once in the Inbox whether to stop adding records like them (`ask_about_removals`); accepting writes the description it proposed. |
| **Story** | The written account of a project, which your server writes from the records gathered for it, as it writes the wiki's articles. It has an abstract of a few sentences and dated sections, each sentence opens the record it rests on, and the records behind it are listed as a timeline. Your server adds a section only when enough that is new has come in to matter (owner, 2026-12-03). | Not built. The plan is [project-story-plan.md](../plan/project-story-plan.md). |
| **Progress** | What Virtues Tracking shows. For a goal with a date, it is what is done and what is left. For a goal judged each period, it is how many recent periods met the line. It never shows a run of days. | Not built. |
| **Link** | A task, a project or a record points at a subject or a project. It can have none or several. | `app_project_items`, `app_task_links`, `wiki_refs`, and `object_id` on a task |
| **Main link** | The one link where something belongs and counts once. For a project the app picks it: you, the only link, or the first one added. For a task it is the project or subject it sits under. | `main_subject_url` for a project: the server reads back the one you chose, or else the first subject linked. The home columns on `app_tasks` for a task. |
| **Task** | One step. Its main link is a project or a subject, or you when it has neither. Tasks are in the Inbox, and there is no Tasks page. Your server checks a task off only when a record plainly shows it was done; the row then says Checked off by Virtues, links to the record and offers Undo. A task Virtues suggested stays marked as suggested by Virtues for as long as it exists (owner, 2026-12-02). | `app_tasks`. `origin` says who made it: `owner`, `chat` or `assistant`. The `/tasks` page still exists, nothing checks a task off for you, and no row shows the mark. |
| **Record** | One row from a source: something that happened, or something planned such as a calendar entry. A record or a session belongs in a project when one fits. Signal never does. | `data_*` |
| **Suggestion** | A change your server proposes, which you answer with one tap. A task is the usual one. Your server never suggests adding a record to a project: Smart folder adds it, or nothing does. It never suggests archiving a project either: only you archive one (owner, 2026-12-02). | `app_suggestions`, with the kinds `task`, `who` and `description` (migration 0161): a new description for a project, offered after you took a few similar records out of it, which accepting writes. The `archive` kind is gone (migration 0157), and so is `file` (migration 0158). A filing you took out of a project is a row in `app_project_removals`, so Smart folder does not put it back. |
| **Insight** | A sentence your server tells you, with its evidence. | Two SQL rules in `api/notes.rs`. The rest is planned in [thread-agent-plan.md](../plan/thread-agent-plan.md). |
| **Page** | A document. Your own pages are in Pages, and a subject's or a day's page is in the Wiki. | `app_pages` for your own, `wiki_articles` for the Wiki's |
| **Chat** | An exchange of messages between you and your assistant. | `app_chats` |
| **File** | Something you uploaded or saved. | `app_drive_files` |
| **Source** | A connection that brings records in, such as your calendar or your phone. | the sync and import skills that `skills/sources.toml` lists |
| **Conversation** | A session where people talk: messages, an email thread, a recording, or a chat from another assistant. It is the word people see for a session. | `data_message_session`, `data_email_session`, `data_ai_chat_session` and `data_audio_session`. `data_browsing_session` is a session and not a conversation. |
| **Inbox** | Where everything that waits on you is, your tasks included. Pills at the top filter it by kind, and one pill, Virtues, holds what your server raises: questions, suggestions, insights and problems only you can fix (owner, 2026-12-02). A thing leaves when you answer it, set it for later, or life answers for you. A filter on the left shows everything, including what you set for later, so your tasks can still be reached when nothing is waiting (owner, 2026-12-02). | open `app_suggestions` and `app_tasks`, with `app_inbox_marks` and `app_inbox_rules`. The Inbox draws the List, Table, Calendar and Map. The pills and the filter on the left are not built. |
| **Pin** | A shortcut you keep. Pins are the first rows of Recents in the sidebar, each with a filled pin mark, and there is no Pinned section (owner, 2026-12-02). | `app_pins`; the sidebar draws them at the top of Recents. |

Words we do not use: thread and thing (replaced on 2026-12-01); Magnet and
Adding (the word is Smart folder since 2026-12-02); Backlog, Active,
Finished or any other state shown on a project, and a project's status
(removed on 2026-12-02; a project can be archived, and nothing shows that
as a state); a folder in Pinned (a general interest is a
project); aim and end as words beside goal; telos for a project's end;
entity for a subject; subject for a day, year, chapter or life page; topic;
and home, also about, parent and child, and involves for a connection.

## Principles the data and the app rest on

These hold for the schema and for what a person sees.

1. **Everything has one main link and can have many links.** The main link is
   where a thing lives and where it counts once in a total. A link is any
   other place it shows. Main links form one tree that ends at you (owner,
   2026-11-24 and 2026-11-25). A main link is never missing: when your server
   cannot place something, the main link is a default, and your server
   proposes a better one for the person to confirm. The default is you, for a
   project, a task, a session or a record alike (owner, 2026-12-02). The aim
   is that a record or a session has a project as its main link whenever one
   fits (owner, 2026-12-02). Projects and tasks have main links today. A chat
   has at most one project, and pages, files and records have no main link
   yet.
2. **Signal is not a node.** Signal is the raw readings a source sends: a
   heart-rate reading, a GPS point or a five-minute audio slice. It gets no
   links. Sessionizing rolls signal up into sessions, such as a conversation,
   a stay at a place or a run of browsing, and a session is the first thing
   that gets a main link. A reading belongs to its session by its time, so
   no link is stored for it, and signal is never put in a project: its
   session is. The sessionizers are in
   `virtues-core/src/sessionize/` and call no model. The read of a
   finished conversation is in the same folder (`summaries.rs`, `about.rs`)
   and does call one (see [Resolution](#resolution)).
3. **Time is free.** Every record has a time, so it falls in a day, a year and
   a chapter without a stored link. Links are only for meaning.
4. **Only a project has a goal, and neither a subject nor a project has a
   state.** A subject has a page, so a person's page never shows Active or
   Finished. A project is a folder (owner, 2026-12-02): it is not Backlog,
   Active or Finished, and the order of the list says which projects matter
   most. A goal is optional, and only a project with a goal can be tracked.
5. **What your server writes cites records.** A day page, a summary or an
   insight points back to the records it rests on, and text a model wrote
   carries the provenance *generated* (see [Provenance](#provenance)).
6. **Your server acts on its own only where a switch is on, and what it
   does stays marked as its work.** A project's switches are off until the
   person turns one on or gives the project a goal. Only the person makes a project or names
   an object, and your server can suggest one. Your server adds a record to
   a project only when that project's Smart folder is on, and then it does
   not ask. It suggests tasks and checks a task off when it can see the task
   was done, and a task it suggested stays marked as suggested by Virtues
   (owner, 2026-12-02). It never names a value for the person.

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
  one primitive, the **commitment**: a body, a horizon, and the two ways it
  closes, done or dropped. An **aspiration** is not a
  future-tense item at all. It never starts or finishes; it is part of the
  life page, as a direction.
- Two rules. First, the **task** list (in the Inbox, `app_tasks`) is where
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
a folder the person makes for something in their life. A task is one step. A
record is something that happened.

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

A **project** is a folder the person makes for something in their life
(owner, 2026-12-02): a kitchen remodel, training for a race, a class, or an
interest such as model trains. There is one kind, and it needs only a name.
It keeps together the tasks, records, pages, chats and files about that
thing. The person makes a project, or says yes when the server suggests one.
It is not a subject and has no place on the timeline. It gets a story of
its own (owner, 2026-12-03), which is not built.

These nine statements replace what this page said before the second round of
decisions on 2026-12-02, and each is the owner's.

1. **A project is a folder.** It does not have to be something to finish. A
   general interest is a project with no goal. The wiki has no topics, and
   Pinned has no folders.
2. **A goal is optional, and so is its end date.** A project needs a goal for
   one thing, which is Virtues Tracking. "An Active project needs a goal
   with an end date" no longer holds.
3. **A project has no state and no status.** Backlog, Active, Finished and
   Archived are gone as states, and so is the status line. The person
   archives a project they are done with: it leaves the sidebar, Smart
   folder stops adding to it, nothing shows a state, and it can be brought
   back from the Projects page.
4. **Virtues Tracking and Smart folder are two switches.** They were merged
   into one earlier on 2026-12-02 and are apart again. Smart folder
   gathers: on, your server adds the records and conversations that fit.
   Virtues Tracking measures: on, your server shows progress toward the
   goal, so it needs one. Tracking cannot run while Smart folder is off, so
   turning tracking on turns Smart folder on. A project has neither, Smart
   folder alone, or both.
5. **Smart folder is on or off.** Off, your server adds nothing to the
   project and does not suggest adding anything. The setting that asked
   before adding is gone.
6. **Both switches are off for a new project, and both turn on by
   themselves when the project is given a goal.** The person can turn
   either off, or turn Smart folder on with no goal.
7. **Smart folder works from the project's description, which your server
   drafts once and the person then owns.** Your server writes a few lines
   from the name, the main link and the goal when the project is made or
   Smart folder is turned on, and never rewrites them. When the goal or
   the main link changes, it suggests an update. The description shows on
   the page under the word Description, where the person can edit it, and
   a chat in the project is given it with the goal. Before Smart folder's
   first sync, your server shows the description, a sample of what would
   come in and roughly how many records, and asks how far back (from
   today, the last 3 months, the last year or all time), with an answer
   proposed from when matching records start. The sample is in two
   groups, the records it would add and the ones it is not sure of. The
   person moves a record or types a correction, and your server rewrites
   the description and shows the sample again (owner, 2026-12-03, which
   replaced a choice between close matches and anything related). Nothing is added before the
   person agrees, so a project named after a broad interest does not fill
   with every record that mentions it.
8. **Projects have a priority, which is their order.** The person drags
   projects into order, and a project higher in the list matters more than
   the ones below it. No number or label says so. It is a loose signal
   kept for later, for when two projects pull against each other, and
   nothing reads it yet.
9. **In the sidebar a project opens in place and lists its chats and
   pages.** Its tasks, records and files are on its page. The sidebar
   shows the first seven projects in the person's order, and the Projects
   section row opens the Projects page with the rest. There is no All
   projects row (owner, 2026-12-02), and no limit on how many projects a
   person has.

What is not a project, and where it goes:

| It is | It goes |
|---|---|
| a particular person, place, organization or object | a subject, with its page in the Wiki. A project can link to it. |
| one step | a task |
| something to keep handy | a pin |

Your assistant is meant to use this table when someone makes a project, and
to help when they give one a goal: it asks for the part that is missing for
tracking and says what it can count from the person's records. It never
advises against tracking. That help is not built.

A project can link to any number of subjects, or to none. One link is the
**main link**: the person when there are no links, the only link when there
is one, and the first one added when there are several, until the person
changes it. The main link is where the project counts once in a total. The
goal, tracking and the main link are built (migrations 0147, 0148 and 0156),
and progress is not.

In code a project is `app_projects`, its contents are `app_project_items`, and
a chat or task is bound to one by `project_id`. Ids keep the `nb_` prefix. A
project cannot contain a project. The HTTP API is `/api/projects`, and the
routes are `/projects` and `/project/{id}`. A project's links are the subjects
among its `app_project_items`, and `main_subject_url` stores the main link the
person chose; the server reads back that one, or else the first subject
linked. The goal is `goal`,
`instructions` is the description, and the target is `target_on`
with `target_span`. The order is `sort_order`, Smart folder is
`is_adding_automatic` and Virtues Tracking is `is_tracking`. Archiving is
`archived_at`, and there is no state or status column. Your server drafts the
description once for a project made without one (`api::smart_folder`). A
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

### Decided on 2026-12-03, and not built

The owner questioned Smart folder as a feature of its own ("is this just a
useless recreation of 'chat / agent lookup JIT at runtime?'") and chose a
different use for the gathered records. These statements are his. They
replace statements 4 to 7 above once they are built, and until then the
app works as those say. The plan is
[project-story-plan.md](../plan/project-story-plan.md).

1. **A project has a story.** His words: "take the aesthetic of the wiki
   articles and pages and instead have a long prose about the project
   similar to a Wikipedia article instead of the plethora of disparate
   records", so that "the user's focus is on the story of the project and
   not the random array of records".
2. **The records behind the story are a timeline.** "Similar to the event
   timeline is to the day page, we could have a record timeline on that
   article record as well."
3. **Your server writes a section only when there is enough to say.** "We
   follow a similar paradigm to that of the user's wiki and the articles
   and resolution processes that happen therein, where notes come in, and
   only if enough new information that is change pointy or relevant,
   significant, serendipitous, then does the agent create a section for it
   in the timeline's story."
4. **The story is on for every project, with no switch on the page.** It
   shows only once the project has enough to write about, and one item in
   the project's More menu turns it off. He answered "yes" to this on
   2026-12-03.
5. **The abstract is always in the heading, and Story and Records are
   pills.** The pills are All, Tasks, Pages, Chats, Records and Story. All
   lists only what the person made, Records is the timeline, and Story is
   the dated sections. He answered "yes".
6. **The description goes entirely.** "The idea is that a user doesn't
   want to read the description anymore now that we have the long prose
   story content. And they already have the goal. So goal, story, the
   abstract, and the gather step, and the story. That's just way too much
   text for them. I think we should remove the description entirely. Keep
   the goal." It is not in the heading and not in More. He had first
   answered "yes" to moving it to More as "What this project is about",
   and this replaces that answer.
7. **Virtues Tracking counts by a rule.** "Virtues tracking needs a more
   specific and refined set of records that largely even could be
   deterministic through SQL queries. So maybe we start there, then work on
   the timeline." The first version counts things the person does
   (sessions, events, tasks); readings and money come later ("Counts
   first").
8. **Every resolution step files records to projects.** "In the resolution
   processes for all the records in the app, such as semantic resolution,
   which I would take here to be the most critical for the story, but also
   the aggregation of the sessionized heart rates, for example, that
   wouldn't have semantic content. The idea is that that has a list of all
   of the projects in the app and can flag them as needing to be added to
   the records of that project." Records with words are filed this way
   today, for projects with Smart folder on. How a record without words is
   matched to a project is not decided.
9. **There is no Smart folder, and records still come in on their own.**
   Asked whether a new record reaches a project by itself after setup:
   "But they do, and this is my frustration with this is, do the records
   get added at the points of ELT on their own, being at the semantic
   resolution or other process? We could have a micro project resolution
   process with or skill within semantic resolution or entity resolution,
   or similar, I think, to the entity pages themselves." And: "There
   should be no more quasi weirdness of a smart folder." What your server
   keeps to judge fit is not a description: "something specific to a
   gathering note". Earlier that day he said gathering happens "on init
   when the user first sets up the project, and they can refine the gather
   a little bit more like our mockups show". Whether that step at setup
   stays is open.
10. **After setup, a chat can add to a project and change its story.**
    "Through chat, maybe there's a tool to add things to it as needed, or
    update the story or edit the story."
11. **Virtues Tracking keeps its own notes, and shows only a headline.**
    "For the progress of virtues tracking itself with a defined goal, that
    should have its own back and memory.md type of description/file, and
    not something visible to the user except for the headline about it. So
    if the gather is needed for the virtues tracking, it should be a part
    of virtues tracking and not really centered in the main UI view."

Three decisions of 2026-12-02 change where a task is and who touches it.

1. **Tasks are in the Inbox, and there is no Tasks page.** Pills at the top
   of the Inbox filter it by kind of item. A filter on the left shows every
   task, including the ones set for later, so they can be reached when the
   Inbox is empty. The `/tasks` page still exists in code.
2. **Your server checks a task off when a record plainly shows it was
   done.** The row then says Checked off by Virtues, links to the record,
   and offers Undo. When the record is not plain, the task stays open.
   Nothing does this today.
3. **A task Virtues suggested keeps its mark.** It arrives as a suggestion,
   and after the person accepts it, and after it is done, it still says it
   was suggested by Virtues. `origin` records who made a task, and no row
   shows it yet.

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
