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
(`smart_folder::file_new_records`). It shows the Lite slot the list of
projects and files each record into the ones it is clearly about, with a
reason (`projects::file_by_model`). The list is only the projects with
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

One editor writes every article of the wiki (the `wiki-editor` skill and
`virtues-core/src/api/wiki_editor.rs`; the rules for changing it are in
[wiki-editor.md](../build/wiki-editor.md)):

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
  beside `thing.md` and `entity.md`.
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

## The record timeline

Records is a list the project page already has, shown by time:

- Every record your server gathered for the project, newest first, grouped
  by week and then by month.
- Each row shows a line of the record's own words. The page already asks
  for these (`GET /api/projects/:id/previews`, used by `ProjectList.svelte`
  for search and the peek).
- "In the story" comes from the story's sentences: a record a sentence
  rests on is marked.
- A row can be taken out, and it stays out (`app_project_removals`).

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
- `TODO(2026-12-03)`: `client.ts` still has `draftProjectDescription`,
  `previewSmartFolder` and `startSmartFolder`, which nothing calls.
  Another session had the file open when the callers were removed. They
  go with the server's routes.
- The Inbox still shows a `description` suggestion with the description it
  proposes (`ChangeDetail.svelte`). It goes when the server stops raising
  that suggestion.
- While your server reads earlier records for a project, the page says so
  and asks again every two seconds for up to three minutes
  (`ProjectPage.svelte`, from `look_back` and `looked_back_at`).
- From API 21 your server files records into every project that is not
  archived or deleted, and reads no switch (`summaries::open_projects`,
  `projects::file_by_model`, `api/smart_folder.rs`). A project is judged
  by its name, its goal and its note (`app_projects.instructions`), and by
  the name and the goal alone when it has no note.
- A project made through `POST /api/projects` looks back over the last
  year by itself (`smart_folder::start_for_new`): your server drafts the
  note when there is none, sets `look_back` to `year`, and runs the look
  back. This starts just after the request answers, so the first read of
  a new project has `look_back` null. A look back that fails is tried
  again every five minutes for a day.
- A project that existed before API 21 has no look back unless one was
  started in the old setup, and the web no longer offers one. New records
  are still filed into it. The owner decided on 2026-12-03 that it stays
  so: asked whether existing projects get one look back on upgrade, he
  answered "No, new ones only".
- The `is_adding_automatic` column, its rules with tracking, and the
  preview, start and draft routes still answer. They are to be removed
  now that the web calls none of them.
- A chat in a project is still given the note with the goal.
- No workout, night of sleep, heart rate session, step count or location
  visit is filed into a project. The look back and the filing of new
  records cover conversations, calendar events, transactions, saved links,
  documents and photo favorites (`RECORD_GROUPS`).
- The wiki editor has no brief for a project, and a project has no
  article.
- Nothing writes a story, and nothing decides whether there is enough to
  write.

## Build order

1. **Records as a timeline.** Web only. This is the view, and it shows
   the records your server already files, through the previews route.
2. **The heading and the switches.** On the server (API 21), resolution
   files records into every project that is not archived and reads no
   switch, and a new project looks back over the last year by itself. The
   web
   half is done: the Smart folder switch, its setup panel, the dialog's
   switch and the description are removed, and the web calls neither the
   preview nor the start route. The server can now remove those routes and
   the switch's column.
3. **Show the test works, by hand, before any prompt.** The wiki's notes
   plan set the same condition ([wiki-notes-plan.md](wiki-notes-plan.md)).
   On a copy of real data, take three projects and write by hand the
   sections that should exist and the records that should produce none.
   Those become the brief's examples and its acceptance test. Only totals
   come back to the repo.
4. **The brief and the first draft:** the abstract and the first sections
   for a project with enough records.
5. **Revision with the test,** the Story pill, and sources on sentences.
6. **The rule.** Virtues Tracking counts by it, counts first, and it files
   the sessions that have no words. Then the notable facts from those
   sessions reach the editor. Its plan is
   [project-shaping-plan.md](project-shaping-plan.md).

## Open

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
- **What "enough to start" is.** The designer's pick: at least five
  records across at least two days. Not confirmed.
- **How often a project is due.** The editor takes up a year or an object
  page every seven days and any other page every thirty (`due_articles`).
  A project someone is working on changes faster. The owner asked: "Do we
  run a light agent every night to see if the record needs to be updated,
  and if there's enough dirty material or new material in the marginalia
  or notes, then it is updated?" That is the pick: checked each night,
  written only when the test passes. He has not confirmed it as a
  decision.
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
