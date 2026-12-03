# A project's story and its record timeline

**Status:** decided by the owner on 2026-12-03 and drawn the same day.
Nothing is built. The design is the board "Project page: the abstract in
the heading, Story and Records as pills" on the Claude Design canvas
"Project page with tracking", private to the owner:
<https://claude.ai/artifact/L12JYbCM2YWuwNzUkvwXPq>. Every name on it is
invented.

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
  where the project stands, in the slot under the properties. Before the
  project has a story, the slot shows the description the person wrote.
- **The properties are Goal and Links.** The Description row is gone from
  the heading. The description is in the More menu as "What this project
  is about", where the person reads and changes it.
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

The Records pill is a view. What fills it is the resolution step each kind
of record already goes through. The owner, 2026-12-03: "in the resolution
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
Smart folder on (`summaries::smart_folders`). With the story on for every
project, the list becomes every project that has a description.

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
| Relevant | It bears on the goal or on what the description says the project is. | A dry run that ran four minutes long, for a talk with a time limit. | A message from the same person about dinner. |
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

- The project page lists gathered records as rows with a star, under a
  Records pill, and keeps the three newest under All (`ProjectList.svelte`).
- The Smart folder switch is in the page bar, its setup by example is
  `ProjectSmartFolder.svelte`, and the New project dialog has a Smart
  folder switch. These are to be removed.
- The Description row is in the heading (`ProjectHeader.svelte`).
- Your server gathers only for a project whose Smart folder is on
  (`app_projects.is_adding_automatic`). A goal turns it on; a project with
  only a name is set up by example. The condition is read where a finished
  conversation is filed (`sessionize/summaries.rs`, `api/projects.rs`) and
  in `api/smart_folder.rs`, where the look back claims a project and the
  removals question is asked.
- The look back over earlier records runs only after the setup's start
  (`smart_folder::start`), which also records how far back. A project
  that never goes through the setup has no look back.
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
2. **The heading and the switches.** Remove the Smart folder switch, its
   panel and the dialog's switch. Move the description to More. Your
   server gathers for every project that has a description. This needs
   the server to stop depending on the switch.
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
  A project someone is working on changes faster. The pick: checked each
  night, written only when the test passes.
- **What "Write its story" turns off.** The writing only, or the gathering
  as well. With only the writing off, Records still fills.
- **What becomes of the setup by example and the look back.** With
  gathering on for every project, correcting what fits may shrink to
  editing "What this project is about", or stay as a way to check it.
- **Whether a chat in the project is given the abstract** with the goal
  and the description.
- **What it costs.** A story costs more than filing a record. It has to
  be measured on real projects before it ships, against the budget the
  owner set for insights.
- **Not drawn:** a phone, a narrow window, a project with hundreds of
  records, and the person editing a sentence of the story.
