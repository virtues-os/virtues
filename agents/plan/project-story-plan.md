# A project's story and its record timeline

**Status:** decided by the owner on 2026-12-03 and drawn the same day.
Nothing is built. The design is the board "Project page: the abstract in
the heading, Story and Records as pills" on the Claude Design canvas
"Project page with tracking", private to the owner:
<https://claude.ai/artifact/L12JYbCM2YWuwNzUkvwXPq>. Every name on it is
invented. The board is behind in one place: it shows "What this project is
about" in the More menu, and the owner has since removed the description.

This plan says what the owner decided, what the designer chose and he has
not confirmed, how a record reaches a project, how a section of the story
gets written, what the timeline is, what the code has, and the order to
build in. His decisions, in his
words, are in the
[ontology](../build/ontology.md#decided-on-2026-12-03-and-not-built). The
page this changes is in [project-page-plan.md](project-page-plan.md), and
what Virtues Tracking counts is in
[project-shaping-plan.md](project-shaping-plan.md). Delete this plan when
the story ships.

## Why the page changes

The project page listed every record your server gathered, each with a
star. The owner asked whether that gathering was "a useless recreation of
'chat / agent lookup JIT at runtime'". A chat already finds records when
asked. A list of gathered records leaves the reading to the person.

What a chat cannot give is an account of the project that is there when
the page opens, with nothing asked. The owner chose that: "a long prose
about the project similar to a Wikipedia article", with "a record timeline
on that article" as the day page has its event timeline. The gathered
records become the story's sources.

## What each persona gets

- **Narrative seeker:** the project opens with a few sentences on where it
  stands, and its history reads as prose with a source behind each
  sentence.
- **Quantified self:** the Virtues Tracking rail stays beside the page, and
  the Records pill lists every record in order of time.
- **Tech prosumer:** a page that writes itself from their own data, with
  sentences they can open.
- **Recovery:** the story says what happened and never narrates a gap, a
  lapse or a count of days. One item in More turns it off.
- **Data sovereign:** Records shows every record the story was written
  from, and each row can be taken out.

## What the person sees

### Decided by the owner, 2026-12-03

- **The abstract is in the heading, always.** It is a few sentences on
  where the project stands, in the slot under the properties.
- **The properties are Goal and Links, and there is no description.** "I
  think we should remove the description entirely. Keep the goal." A
  project shows its goal, the abstract and the story, because more than
  that is "way too much text". It is not in the heading and not in the
  More menu. He had first agreed to move it to More, and this replaces
  that.
- **The pills are All, Tasks, Pages, Chats, Records and Story.** All lists
  only what the person made or added. Records is the timeline. Story is
  the dated sections. A long story no longer pushes the tasks down.
- **There is no switch on the page.** The story is on for every project,
  appears only once there is enough to write about, and one item in More
  turns it off.

### The designer's choices, not confirmed

- The abstract carries its date under it, as "As of Feb 18".
- A section has its dates above its heading, as a day page's sections have
  their times.
- A sentence with a source opens the record's own words in a card in the
  margin, with "Open in Records". The story ends with "Written from 11
  records. Last added to on Feb 18."
- Records runs down one line, newest first, grouped as This week, Last
  week and earlier months. Each row has its date, its name and a line of
  its own words. A record the story uses says "In the story".
- Records has no second row of kind filters. Search narrows it.
- The item in More is "Write its story", checked.
- The Virtues Tracking rail is unchanged. Its insights repeat sentences
  of the story, which is open below.

## How a record reaches a project

The owner, 2026-12-03, asked whether a new record still comes into a
project by itself: "But they do, and this is my frustration with this is,
do the records get added at the points of ELT on their own, being at the
semantic resolution or other process? We could have a micro project
resolution process with or skill within semantic resolution or entity
resolution, or similar, I think, to the entity pages themselves." And:
"There should be no more quasi weirdness of a smart folder."

So a record reaches a project in three ways:

- **Your server files it** as it reads the record, for every project. This
  is the rest of this section.
- **A chat adds it.** "Through chat, maybe there's a tool to add things to
  it as needed, or update the story or edit the story."
- **The person adds it.**

**A project is resolved like any other subject (owner, 2026-12-03).**
"The semantic resolution process / the project resolution process / the
wiki article resolution process on the pipeline's ingestion of the ELT
data is all the same if the project's wiki articles is considered the same
as the people, places, orgs, objects. But perhaps in that list, we
prioritize with projects at the top."

What that is in the code today, and what it changes:

- **It is already one read.** The read of a finished conversation is one
  Lite call that is shown two lists: your projects, each with what belongs
  in it (`summaries::projects_block`, marks `P1`, `P2`), and the people,
  places, organizations and objects the conversation may be about
  (`sessionize::about`, marks `S1`, `S2`). Projects are printed first.
- **The answers go to one place** (migration 0164). A project match and
  a subject match are both an `about` link with a reason in `wiki_refs`,
  with removals in `wiki_ref_removals`. A project's link has the type
  `project` and says who made it (`made_by`: `model` or `you`), and is
  written by `project_records::link_by_model`. `app_project_items` keeps
  what the person places: pages, files, web links, chats and linked
  subjects.
- **One list, projects first.** A project joins the subjects as a kind of
  its own. Like an object it is always offered, because projects are few,
  named by you, and spoken of in other words.
- **The two stores become one (owner, 2026-12-03).** Asked whether a
  record your server files in a project should be kept the same way as a
  link to a person's page, he answered "Yes, one way". What your server
  links is kept as an `about` link, and what you place stays the
  project's own items. Not built:
  - What it gives: the editor's check for "has anything changed"
    (`evidence_fingerprint`) counts a subject's links already, so it works
    for a project's story with no second check. One writer and one way to
    take a record out. The code that moves links when a conversation is
    cut again (`sessionize::carry`) handles one kind in place of two. The
    page already splits this way: All is what you made or added, Records
    is what your server gathered.
  - What stays the project's own: pages, files, links, chats and linked
    subjects you add, with their order. Some have no record behind them (a
    web link, a file), so they cannot be links of this kind.
  - What it costs: a migration that moves the rows your server filed, and
    their removals, into the other tables. It has to move them, because
    released prereleases have filed such rows. Then every reader moves:
    the project's records and their previews, the sidebar's unseen dot, a
    project chat's search scope, the look back, the filing of single
    records and the removals question. `wiki_refs` needs `project` added
    to the narrower of its two checks.
  - A record you add to a project by hand is kept the same way, marked
    as added by you, and shows under Records with the ones your server
    filed (owner, 2026-12-03: "Under Records"). Records then holds every
    record in the project, whoever put it there.
- **Single records are only filed into projects today**
  (`project_records::file_new_records`). Under one list a calendar event or a
  transaction could also be about an object or a person.
- **"At the top" read two ways.** In the list the read is shown, which is
  so today. And in the editor's queue, which no longer arises: a
  project's story has a pass and a limit of its own, so it does not wait
  behind a person's or a place's article.

Virtues Tracking keeps notes of its own and shows only a headline: "if the
gather is needed for the virtues tracking, it should be a part of virtues
tracking and not really centered in the main UI view."

The Records pill is a view. What fills it is the resolution step each kind
of record already goes through. The owner: "in the resolution
processes for all the records in the app, such as semantic resolution,
which I would take here to be the most critical for the story, but also
the aggregation of the sessionized heart rates, for example, that wouldn't
have semantic content. The idea is that that has a list of all of the
projects in the app and can flag them as needing to be added to the
records of that project."

### Records with words

This exists. The `semantic-resolution` skill reads each finished
conversation (`sessionize::summaries`) and each batch of new calendar
events, transactions, saved links, documents and photo favorites
(`project_records::file_new_records`). It shows the Lite slot the list of
projects and files each record into the ones it is clearly about, with a
reason (`project_records::link_by_model`). The list is only the projects with
Smart folder on before API 21, and every project that is not archived
from API 21 (`summaries::open_projects`). Fit is judged against the
project's name, its goal and a note the page does not show, which is
today's description text (`app_projects.instructions`).

### Records without words (the designer's proposal, not confirmed)

Workouts, sleep, heart rate, steps and location visits are filed nowhere
today. A model reading a description cannot tell whether a night's heart
rate belongs to a project, so these are filed by a rule:

- A project carries a rule that names a kind of session, such as "workouts
  that are runs" for a project about a half marathon.
- Each new session that fits the rule is filed by a query, with no model
  call. Only sessions are filed (a workout, a night of sleep, a visit),
  never the samples under them.
- It is the rule Virtues Tracking counts by
  ([project-shaping-plan.md](project-shaping-plan.md)), so one rule files
  the records and draws the chart. A project with no rule gets no records
  of these kinds.

### Filing and significance are two steps

Filing answers one question for one record: does it belong to this
project. Whether there is enough to write is asked later, for the project,
over everything filed since its last section. A change point or a
connection between two records cannot be seen in one record alone, so the
filing step does not judge it.

For records without words, your server works out the notable facts by
query before the editor reads anything, and hands them over as facts: a
first, a longest, a fastest, the week a count passes the goal's line. An
invented example, for a project about a half marathon:

- A 6 km run is filed by the rule and adds nothing to the story.
- The first 15 km run is the longest yet. With the calendar event for the
  race registration that week, the editor has enough for a section.

The facts are firsts and bests. A gap, a missed week or a run of days is
never worked out and never handed to the editor.

## How a section gets written

The owner: "we follow a similar paradigm to that of the user's wiki and
the articles and resolution processes that happen therein, where notes come
in, and only if enough new information that is change pointy or relevant,
significant, serendipitous, then does the agent create a section for it in
the timeline's story."

### What the wiki's editor already does

One editor writes every article of the wiki (the `wiki-maintainer` skill and
`virtues-core/src/api/wiki_maintainer.rs`; the rules for changing it are in
[wiki-maintainer.md](../build/wiki-maintainer.md)):

- Each kind of subject has a brief, added to one shared constitution
  (`virtues-core/prompts/wiki/`, `brief_for`).
- A first draft is one model call. A revision is an agent that reads the
  article, finds what is new and returns the whole article; the server
  applies only what changed (`revise_article`).
- The person's own sentences are kept word for word, and a sentence they
  removed does not come back (`check_edit`).
- Three checks run before any model call: the article may be edited (not
  turned off, and no edit by the person in the last six hours), it is due,
  and what it rests on has changed since the last edition
  (`evidence_fingerprint`).
- Articles are in the second person and the past tense, and the editor
  edits. It does not rewrite a page.

### How a project's story uses it

- **A project becomes a kind the editor writes,** with a brief of its own
  beside `thing.md` and `entity.md`. Its story is kept as a wiki article
  (owner, 2026-12-03), so it has an article's history, the person's
  sentences kept word for word, and the same page editor.
- **What comes in is the project's own items:** what the person added, and
  what your server filed (see "How a record reaches a project"), with the
  notable facts worked out from the sessions. The fingerprint is taken
  over those items.
- **The same three checks run first.** A project with nothing new costs no
  model call.
- **Then the editor decides whether there is enough to say.** It reads the
  story as it stands and the records that came in since, and adds a
  section only when they pass the owner's test. When they do not, it
  writes nothing and records that it looked, so the same records are not
  weighed again the next day.
- **Earlier sections stand.** A new section is added at the end. A
  sentence in an older section changes only when a later record shows it
  was wrong.
- **The abstract is rewritten only when a section is added or the goal
  changes,** and its date changes with it.

### The owner's test, with invented examples

| His word | What it means here | Passes | Does not |
|---|---|---|---|
| A change point | Something about the project is different from before. | The organizers move the talk from the morning to the afternoon. | A second email confirming the same time. |
| Relevant | It bears on the goal or on what the project was set up to gather. | A dry run that ran four minutes long, for a talk with a time limit. | A message from the same person about dinner. |
| Significant | A first, a last, a decision or a commitment. | The slides are finished. The train is booked. | The fifth small edit to the outline in a week. |
| Serendipitous | Two records connect in a way the person may not have seen. | The venue's parking closes the day of the talk, and the task still says "drive". | Two records that share only a date. |

A section needs enough of these together to be worth reading. One email
that passes one test is a sentence in the next section, when there is one.

### Rules for the brief

- Every sentence rests on a record, and opens it. A sentence with no
  record is not written.
- Say what happened. Do not infer a feeling, a reason or a plan nobody
  voiced.
- Never narrate what did not happen: no gaps, no lapses, no "it has been
  three weeks since". Someone in recovery reads these pages.
- A recording cannot tell voices apart, so the day page's rule holds: no
  "you said" from a transcript.
- Second person, past tense for what happened. The abstract may use the
  present for where things stand.

### What writing three stories by hand added (2026-12-03)

Build step 3 was done on 2026-12-03: three stories written by hand from a
read-only copy of real records. The worked pages are outside the repo and
stay there. What follows is the kinds of mistake that work found, each
with an invented example. The brief's own examples are invented the same
way, one for each kind.

- **Enough is a record that states a step, a decision or a commitment.**
  A count of records is the wrong measure: a project can have many records
  that only mention it exists and still have nothing to write. "I'm
  rehearsing the talk this month" is a mention. "The slides are finished"
  is a step.
- **A story can be an abstract and nothing else.** A project with one or
  two such records gets a sentence or two and no sections.
- **Another person's version of the same thing stays out.** A colleague's
  talk at a different conference uses the same words and is not this
  project. This was the largest group of wrong matches.
- **A plan, a wish and an event are three different sentences.** A room
  booked for March 2 is "a room was booked for March 2". It is not "you
  stayed there". The editor writes the one the record shows.
- **A story is never finished for the person.** When the records lead up
  to an event and none says it happened, the section stops at the last
  record. It does not say the event happened, and it does not say that no
  record shows it.
- **A confirmation counts once.** A booking or a registration is a
  commitment with a date. Its reminders, a receipt that repeats, a request
  for a review and a newsletter count for nothing.
- **Many records of one fact are one sentence.** Several calendar
  acceptances for one event are "you accepted the schedule".
- **A recording can support a sentence a message already makes. It cannot
  be a sentence's only source,** since it cannot say who spoke.
- **A record gives the story only its sentence about the project.** A
  message that settles a booking and also talks about a private matter
  gives the booking and nothing else.
- **A section is a phase:** a run of records close in time with a change
  in it, such as invited, booked, planned, happened. One later record is a
  sentence added to the latest section, or it waits.
- **A project with an end date stops growing after it.** Follow-up mail
  arrives for weeks and opens no section.
- **A look back finds an earlier chapter.** An earlier attempt at the same
  thing, from before the project was made, is a proper first section.

## The record timeline

Records is a list the project page already has, shown by time:

- Every record your server gathered for the project, newest first, grouped
  by week and then by month.
- Each row shows a line of the record's own words. The page already asks
  for these (`GET /api/projects/:id/previews`, used by `ProjectList.svelte`
  for search and the peek).
- "In the story" comes from the story's sentences: a record a sentence
  rests on is marked.
- A row can be taken out, and it stays out (`wiki_ref_removals`).

The day page's own timeline is `EventTimeline.svelte`, with times in the
left margin and one line down the column. Records should look like it.
Whether it can be the same component is a question for the build: it draws
a day's events, and Records draws many kinds of record across weeks.

## What the code has today

- Under All the project page keeps the three newest gathered records as
  rows with a star (`ProjectList.svelte`). Under Records they are a
  timeline (`timeGroups` in `lib/projects/timeline.ts`), which is build
  step 1.
- The web has no Smart folder switch, no setup panel, and no description
  on the project page, in the New project dialog or on the Projects list.
  A project's heading is Goal and Links.
- After a few similar removals the Inbox asks whether to stop adding
  records like them. It shows no description; saying yes rewrites the note
  on the server.
- While your server reads earlier records for a project, the page says so
  and asks again every two seconds for up to three minutes
  (`ProjectPage.svelte`, from `look_back` and `looked_back_at`).
- From API 21 your server files records into every project that is not
  archived or deleted, and reads no switch (`summaries::open_projects`,
  `api/project_records.rs`). A project is judged
  by its name, its goal and its note (`app_projects.instructions`), and by
  the name and the goal alone when it has no note.
- A new project looks back over the last year by itself. Making the
  project sets `look_back` to `year` in the same statement
  (`projects::create_project`), so the first read already has it. Then
  your server drafts the note when there is none and runs the look back
  (`project_records::start_for_new`). While search is not ready the look back
  stays unfinished, with `looked_back_at` null, and is tried again until
  it runs.
- A project that existed before API 21 has no look back unless one was
  started in the old setup, and the web no longer offers one. New records
  are still filed into it. The owner decided on 2026-12-03 that it stays
  so: asked whether existing projects get one look back on upgrade, he
  answered "No, new ones only".
- From API 22 the setup's three routes are gone, the
  `is_adding_automatic` column is dropped (migration 0162), and Virtues
  Tracking needs only a goal (`projects::tracking`).
- A chat in a project is still given the note with the goal.
- No workout, night of sleep, heart rate session, step count or location
  visit is filed into a project. The look back and the filing of new
  records cover conversations, calendar events, transactions, saved links,
  documents and photo favorites (`RECORD_GROUPS`).
- The editor has a brief for a project's story
  (`virtues-core/prompts/wiki/project.md`), and
  `api::wiki_maintainer::project_story` holds what needs no storage: the
  prompt, what one run is handed, reading the reply, and the checks a
  story passes. Each record a run hands over has a mark (`r1`, `r2`), and
  every sentence ends with the marks of the records it rests on. Code
  refuses a sentence with no mark, a mark that was not handed over, and a
  sentence that rests on recordings alone.
- Six invented runs are the brief's acceptance test
  (`virtues-core/tests/fixtures/project_story_eval.json`): a first write
  with enough to say, a project with only mentions, the same project with
  one step, a revision with a change of plan, a revision with only noise,
  and records after the end date. The model run is ignored by default.
- `project` is a kind of subject (migration 0163, `api/subjects.rs`), so a
  project can have a wiki article and a link to `/project/{id}` in an
  article is checked like any other. It has no brief in the registry, so
  the hourly editor cannot take it up: its story has its own writer.
- A first write exists (`project_story::first_write`): it reads the
  project's `about` links (`gather`, from the view
  `wiki_project_records`), hands them to the Standard slot under the
  brief, checks the reply, sends it back once when it fails, and keeps
  the story as the project's article. In the kept article each mark is a
  link labelled `source` to its record, at the end of its sentence
  (`with_sources`). A recording, a conversation, an email, a calendar
  event, a transaction, a saved link, a document and a photo each have a
  reader that gives the run the record's title, day and own words.
- The page reads and asks for a story (API 23):
  `GET /api/projects/:id/story` answers the story or null, and
  `POST /api/projects/:id/story` writes it now. More has "Write its
  story" for a project with records and no story. While your server
  writes, a line under the properties says so.
- A project with a story shows its abstract under the properties, with
  "As of" and the day it was written, and a Story pill
  (`ProjectHeader.svelte`, `ProjectList.svelte`, `lib/projects/story.ts`).
  Story lists the sections, each under its heading and the dates of the
  records it rests on. A sentence that rests on records is pressed to
  show them under its paragraph, and each one opens.
- A story is revised (`project_story::revise`): the editor is shown the
  story with its links as marks and only the records filed since it last
  looked that no sentence rests on yet. With none, no model is called.
  What comes back goes through the editor's door (`revise_article`), so
  the person's own sentences are kept word for word and the page keeps
  its history. A revision that door refuses leaves the story as it was.
- A pass runs in the small hours (`project_story::pass`, started by the
  scheduler through `spawn`): between 2 and 5 in the person's time zone
  it takes up each project that is not archived, has a record, was not
  looked at in the last twenty hours, and whose records or goal have
  moved since. It writes a first story or revises the one there, for ten
  projects a run at most. What the editor last saw is on the project
  (`story_fingerprint`, `story_checked_at`, migration 0166), and a look
  that wrote nothing is recorded too.
- A story the person edited in the last six hours, or whose upkeep is
  switched off on its article (`wiki_articles.maintenance`), is left
  alone. The project page has no control for that switch yet.
- More has "Update its story" for a project that has one, which asks for
  a revision now.

## Build order

1. **Records as a timeline.** Web only. This is the view, and it shows
   the records your server already files, through the previews route.
2. **The heading and the switches.** On the server (API 21), resolution
   files records into every project that is not archived and reads no
   switch, and a new project looks back over the last year by itself. The
   web
   half is done: the Smart folder switch, its setup panel, the dialog's
   switch and the description are removed. The server then removed the
   setup's routes and the switch's column (API 22).
3. **Show the test works, by hand, before any prompt.** The wiki's notes
   plan set the same condition ([wiki-notes-plan.md](wiki-notes-plan.md)).
   On a copy of real data, take three projects and write by hand the
   sections that should exist and the records that should produce none.
   Done on 2026-12-03. Nothing from those pages comes back to the repo,
   and no count from them either. The kinds of mistake they showed are
   under "Rules for the brief", and the brief's examples and acceptance
   test are invented to cover each kind.
4. **The brief and the first draft.** Done on the server: the brief, the
   run's material, the checks, the acceptance test and the first write,
   which was run end to end on invented records with a real model call.
   Left: something that calls it, and a first draft from real records.
5. **Revision with the test,** the Story pill, and sources on sentences.
   The Story pill, the abstract in the heading and sources on sentences
   are built on the web, with a route to write or revise a story on
   request. Revision and the pass each night are built on the server.
   Left: a control on the page that turns a project's story off, and a
   run on real records.
6. **The rule.** Virtues Tracking counts by it, counts first, and it files
   the sessions that have no words. Then the notable facts from those
   sessions reach the editor. Its plan is
   [project-shaping-plan.md](project-shaping-plan.md).

## Open

- **How a sentence's records are kept in the article.** The owner decided
  on 2026-12-03 that a story is a wiki article ("Yes, a wiki article").
  A mark is only a position in one run's list, so each sentence's records
  have to be kept by their urls. The pick: when a story is kept, each mark
  becomes a link to its record at the end of the sentence, which is how
  an article cites anything, and the Story view opens it from the
  sentence. The first write keeps a story this way, with the label
  `source`. The owner has not confirmed it, and the Story view is not
  built.
- **Which slot writes it.** The acceptance test runs on the Standard slot.
- **How a record without words is matched to a project.** The rule above
  is the designer's proposal. The owner asked for these records to be
  filed and has not said how.
- **Where the rule comes in the order.** The owner said of the rule "maybe
  we start there, then work on the timeline". It is last above because
  the story can be written from records with words alone, and a rule that
  also files records is a reason to move it earlier.
- **Who writes the rule.** Your server could propose it from the goal for
  the person to confirm, or the person could pick it.

- **The rail's insights repeat the story.** Either insights move into the
  story, or the rail keeps only the chart and where you stand.
- **What "enough to start" is.** The first pick, at least five records
  across at least two days, failed the hand test: a project passed it with
  nothing to write. The replacement is one record that states a step, a
  decision or a commitment. Not confirmed.
- **How a project that is an event with dates gets its records.** Words
  find the planning of a trip and miss the trip: while it happens, most
  recordings, calendar events and visits never name it. Those records
  belong to the project because of when and where they are. This is a
  second kind of rule beside the one for records without words, and
  without it the "happened" section reads like a schedule.
- **How often a project is due.** The editor takes up a year or an object
  page every seven days and any other page every thirty (`due_articles`).
  A project someone is working on changes faster. The owner asked: "Do we
  run a light agent every night to see if the record needs to be updated,
  and if there's enough dirty material or new material in the marginalia
  or notes, then it is updated?" The pass is built that way: each night,
  a project whose records have moved is looked at once, and the story
  changes only when the new records show a step. He has not confirmed the
  hours (2 to 5 in the morning) or the limit of ten projects a run.
- **Whether a step at setup stays where the person corrects what fits.**
  The owner said earlier that they "can refine the gather a little bit
  more like our mockups show", and later that there should be no Smart
  folder. With the look back running by itself, the person can still take
  a record out on the Records timeline.
- **What the heading shows before there is a story.** Today a new project
  has its goal and its links and nothing under them.
- **Where text typed into the description goes.** Some of it is standing
  directions for chats in the project. The server session proposes moving
  it into the hidden note, so nothing a person wrote is lost.
- **What a chat in the project is given.** Today it gets the description
  with the goal. It would get the goal and the abstract.
- **What "Write its story" turns off.** The writing only, or the filing
  as well. With only the writing off, Records still fills.
- **The chat tool.** What it can add, and how the person sees that a chat
  changed the story.
- **What it costs.** A story costs more than filing a record. It has to
  be measured on real projects before it ships, against the budget the
  owner set for insights.
- **Not drawn:** a phone, a narrow window, a project with hundreds of
  records, and the person editing a sentence of the story.
