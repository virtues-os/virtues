# The project page, the New project dialog, and tasks in the Inbox

**Status:** designed on 2026-12-02. Step 1 of the build order, part of the
server model, is built (221cdf73c). Step 2, the project page, is built on
2026-12-03 (ac035e11f), with Smart folder's setup panel added the same
day; the panel has not run against a server whose search is ready. Step 4,
the Inbox, is
built on 2026-12-03 except "Checked off by Virtues". Step 3, the New
project dialog, is built on 2026-12-03.
The design is the Claude
Design canvas "Project page with tracking", private to the owner:
<https://claude.ai/artifact/L12JYbCM2YWuwNzUkvwXPq>. Its boards are the
project page, five states of it (no goal and tracking off, a goal with no
end date, Smart folder turned on for a project with only a name, a narrow
window, searching), the New project dialog in three states, and three Inbox
boards (what waits on you, nothing waiting and all tasks, a question from
Virtues). Every name on the canvas is invented.

**The page's direction changed on 2026-12-03.** The owner chose a written
story for each project, with a record timeline behind it, over the list of
gathered records. The Smart folder switch is to be removed, the description
goes entirely, your server files records into every project with no switch,
and the pills gain Records as a timeline and Story. That work is planned in
[project-story-plan.md](project-story-plan.md). This page still describes
what is built.

Build from the boards. This page says what the owner decided, what is the
designer's choice and not yet confirmed, what the code has today, and the
order to build in. The model these screens draw is in the
[ontology](../build/ontology.md) and in
[threads-plan.md](threads-plan.md#the-model-from-2026-12-01). The help that
reads a goal is in [project-shaping-plan.md](project-shaping-plan.md).
Delete this page when the work ships.

## What each persona gets

- **Narrative seeker:** a project opens with its goal and description in
  words, insights are sentences, and every suggestion shows the line it
  came from.
- **Quantified self:** the chart, what is counted and where they stand sit
  beside the list on every visit, and a goal with no end date gets a
  weekly chart.
- **Tech prosumer:** a property table, kind pills, search inside the
  project and a list that fits one screen, close to the tools they know.
- **Recovery:** a project with no goal shows no chart and no counts. The
  weekly chart counts weeks that met the line and never a run of days. Past
  dates are plain dates, and an empty Inbox says so with no count.
- **Data sovereign:** Smart folder shows the records it would add before it
  adds any, and every row it added carries a mark and a Remove.

## The project page

### Decided by the owner, 2026-12-02

- **The top of the page is a property table** with Goal, Description and
  Links, labels on the left in muted text and no icons. The owner: "I love
  how Claude does their, or another Markdown editor like Obsidian, their
  metadata look", then "rm icons from goal/description/links".
- **Tasks and what the project holds come high on the page.** He called
  that part "incredibly important" and asked to "get this more above the
  fold".
- **The list sits beside a rail.** Four layouts were drawn. He answered
  "ohh I like v3 a bit", the list beside a rail, and had the others
  cleared.
- **The rail is titled Virtues Tracking and holds only tracking:** what
  your server looks for, the chart, where you stand, and insights. The
  owner: "I love the idea of virtues tracking being on the right side for
  itself, should we title it as such". Goal, Description and Links stay in
  the main column.
- **The Virtues Tracking switch sits beside the rail's title, and the Smart
  folder switch is in the page bar.** He first moved both switches to the
  page bar ("I'm bringing the 2 toggles for virtues tracking and smart
  folder to the top next to ask and add"), then answered "Yes, into the
  rail" for tracking.
- **Search inside the project sits at the end of the kind pills,** and the
  page bar has no search. His suggestion: "maybe rm the search bar from the
  top toolbard and add it above or below the all/tasks/pages filter".
- **The ask box leaves the page.** "Asking about the conference talk is
  cool, but maybe it's not needed."
- **One Links row.** The main link comes first in darker text, and its
  hover says Main link. A filled primary-color main link was drawn at his
  suggestion and removed: "its too distracting".
- **The list has no section headers, rules or group labels, and the
  description has no "Written by Virtues".** He removed each of these on
  the board by hand.
- **"All" shows the tasks and what the person made, then the latest few
  records Smart folder gathered.** The rest are under the Records pill. He
  chose "Latest few in All".

### The designer's choices, not confirmed

- An Ask button in the page bar takes the place of the ask box.
- Insights are a sentence in EB Garamond with a small source line, two at
  most in the rail.
- Each row Smart folder added is marked with a star. A suggested task is a
  row with Add and Not now. There is no "Show all": the list is the main
  column and scrolls.
- A kind pill hides when there is nothing of that kind.
- A task Virtues checked off shows the star and Undo, and its source is in
  the hover.
- The description shows on one line and opens in full on click.
- The chart is a burn-up for a goal with a date. For a goal judged each
  week with no end date, it is a bar for each recent week against the line,
  every week one color and the current week lighter, with a caption such as
  "3 or more in 5 of the last 7 weeks".
- States:
  - **No goal:** no rail, and one column centered at 860px.
  - **A goal with tracking off:** the rail keeps only its title, the switch
    and "Turn it on to see your progress toward the goal." The switch stays
    in one place and the list does not change width.
  - **Smart folder turned on for a project with only a name:** the
    description becomes an editable draft in place, and a panel under the
    properties shows the first few records that would come in, with Cancel
    and Start adding. Nothing is added before Start adding.
  - **A narrow window:** the rail folds into one row with a small chart
    that opens it, search becomes an icon, and "Suggested by Virtues"
    shrinks to the star.
  - **Searching:** matches are highlighted in titles, and a record that
    matched in its body shows a one-line snippet.

## The New project dialog

### Decided by the owner, 2026-12-02

- **A full dialog builds the project.** He ruled out a short one ("not a
  short dialog for sure") and chose "Full modal instead" over making
  "Untitled project" at once.

### The designer's choices, not confirmed

- Two panes. The left holds the name, then Goal, Description and Links,
  the same three fields as the page's property table. The right shows what
  your server will do under the same two titles the page uses, each with
  its switch beside it.
- With a goal, Virtues Tracking shows the goal read back as a sentence with
  parts you can tap, "Example of your chart" and what is counted. With
  Smart folder on, it shows the first records that would come in and
  "Nothing is added until you create the project."
- A switch that is off gets one quiet line: "Needs a goal. It turns on when
  you add one." or "Off. Your server adds nothing to this project."
- No shape pills and no underlines in the goal field. The sentence read
  back does that job.

## Tasks in the Inbox

### Decided by the owner, 2026-12-02

- Tasks live in the Inbox, pills at the top filter it by kind, and a filter
  on the left shows everything, including what is set for later. The
  ontology's Inbox row has his words.
- **The pill for what your server raises is named Virtues.** It holds
  questions, suggestions, insights and problems only you can fix. He
  answered "Yes, keep it".

### The designer's choices, not confirmed

- The Inbox stays a split page: the list on the left, the item's own page
  on the right.
- The filter is a button at the top of the list with four choices:
  Waiting, Later, All tasks and Done. Waiting holds what waits on you, with
  tasks due today or before.
- The pills are All, Tasks, Messages, Email, Invites and Virtues.
- One flat list. Rows are quiet at rest, and the hovered and selected rows
  show their two answers. A past date is a plain date.
- A task Virtues checked off stays grayed with Undo until the end of the
  day.
- A suggestion's page says "Suggested by Virtues", where it came from, its
  project, due date and links, and the line it came from, with Add task and
  Not now.
- A question's page shows the conversation it came from, the line that
  mentions the name, up to two people with one reason each and "Someone
  new", then Not now.
- With nothing waiting, the list says "Nothing is waiting on you." and
  "What you set for later is under Later." with no count.
- All tasks lists every task with its project and date. It replaces the
  Tasks view.

## Drawn and not chosen

- The chart beside the insights between the properties and the list (v1),
  progress as a property row with insights as list rows (v2), and the
  annotated chart as the header (v4). Earlier versions of the canvas keep
  them.
- Do not bring back: a filled primary-color main link, icons beside the
  property labels, or headers, rules and group labels in the list.

## What the code has today

- **Virtues Tracking is hidden in the web app.** `TRACKING_SHOWN` in
  `apps/web/src/lib/projects/tracking.ts` is `false`, so the project page
  draws no rail and the New project dialog has no tracking pane. A goal no
  longer turns tracking on (`api::projects::tracking`); only a request
  does. A project that already had tracking on keeps the value and shows
  no rail. Everything below about the rail and the pane describes the code
  behind that flag. It comes back with the setup in
  [project-shaping-plan.md](project-shaping-plan.md).
- **The project page is built** (`ProjectPage.svelte`, `ProjectHeader.svelte`,
  `ProjectList.svelte`, `ProjectTracking.svelte`). It has the property
  table, the page bar with the Smart folder switch, Ask, Add and More, the
  kind pills with search, the rail with its switch, chart, where you stand
  and two insights, the rail folded into one row below 900px and in the
  Inbox's preview, the star and Remove on rows Smart folder added, the
  suggested task row with Add and Not now, and "Suggested by Virtues" on a
  task your server suggested that you added (`origin` `assistant`).
- **Built differently from the boards, until the owner says otherwise:**
  - The end date follows the goal's words in the Goal row, as "By Dec 21"
    or a quiet "End date". The goal field asks "What do you want done?",
    since the date is its own control.
  - Until your server reads a goal into what it counts
    ([project-shaping-plan.md](project-shaping-plan.md)), the rail counts
    the project's tasks: a burn-up against an even pace to the end date,
    or with no end date a bar for each of the last eight weeks. The
    sentence says "Your server looks for 6 tasks done by Dec 21." Its
    parts cannot be tapped yet.
  - An insight's source line is when it matters and its one action, since
    a note does not name the record it came from.
  - How the list is shown (as lines or icons, your order or newest first,
    finished tasks) is an options button after search, on the owner's word
    (2026-12-03). "By kind" is gone: the pills do that.
  - Search is the app's shared search field. "Answers from" is one check
    in More, "Answer only from this project", and no longer a slider
    (owner, 2026-12-03).
- **Smart folder's setup panel is built** (`ProjectSmartFolder.svelte`,
  from API 19). Turning the switch on for a project with only a name
  opens it under the properties. It shows the description your server
  judges against, the records it would add with why, the ones it is not
  sure of, a field to type a correction, how far back to look with
  roughly how many records that adds, then Cancel and Start adding. A
  project whose goal turned Smart folder on gets one line offering the
  look back, and the page says so while a look back runs. On a server
  below API 19 the switch still needs a goal.
- **Not built yet:**
  - "Checked off by Virtues" with Undo: no task records who closed it.
  - A line saying what a look back added once it finishes.
- **The New project dialog is built** (`NewProjectDialog.svelte`), in two
  panes on a 960px modal. The left has the glyph and name, a line offering
  to link a subject that has the name (Link to it, Not now), then Goal,
  Description and Links in boxes, with Cancel and Create project. The
  right has Virtues Tracking with its switch and one line, behind
  `TRACKING_SHOWN`. Smart folder is no longer in the dialog. The owner had the Projects crumb, the ⌘Return hint and
  the link chip removed (2026-12-03); ⌘Return still creates.
- **The dialog, built differently from the board until the owner says
  otherwise:**
  - With tracking on, the right pane says your server counts the tasks you
    finish and shows "Example of your chart" with made-up bars. It does not
    read the goal back as a sentence, which waits on
    [project-shaping-plan.md](project-shaping-plan.md).
  - With Smart folder on and a goal, it says each conversation that fits
    is added as it finishes, and that the look back is offered on the
    project's page.
  - Smart folder can be turned on with only a name (from API 19). The
    project is made, and its page opens Smart folder's setup. The examples
    are not in the dialog, because your server needs a project to search
    for.
  - "Draft one" beside Description has your server draft it from the name,
    the goal and the main link, into the field for you to edit. It does
    not draft as you type, so each draft is one you asked for.
- **The Inbox is built** (`InboxView.svelte`, `InboxList.svelte`,
  `ChangeDetail.svelte`, `lib/inbox/items.ts`). Its List has the filter
  (Waiting, Later, All tasks, Done) at its top, kept in the route
  (`/inbox?filter=tasks`). Waiting has the kind pills (All, Tasks, Messages,
  Email, Invites, Virtues). All tasks and Done name each task's project
  before its day. A task your server suggested keeps the star. A suggested
  task's page and a question's page follow the boards. `TasksView` is gone:
  `/tasks` opens All tasks, and its views open the Inbox's.
- **The Inbox, built differently from the boards until the owner says
  otherwise:**
  - An empty Waiting keeps the background painting, with "Nothing is
    waiting on you." and "What you set for later is under Later."
  - Rows keep the marks they had (a plus for a suggested task, a question
    mark for a question) instead of the dashed ring and the star.
  - A row shows one answer beside Later, such as Add for a suggested task;
    Not now is on its page.
  - The pills show over Waiting once it holds two kinds, and a pill with
    nothing in it hides.
  - Later lists the tasks you set for later. A message or an email set for
    later leaves the list until it comes back.
- **Not built in the Inbox:** "Checked off by Virtues" with Undo, for the
  same reason as on the project page.

## Build order

1. **The server model,** from
   [threads-plan.md](threads-plan.md#the-model-from-2026-12-01). Built in
   221cdf73c: no state or status but an Archive action, both switches off
   until a goal and on with one, tracking turning Smart folder on, and no
   "add this record?" or "archive this project?" suggestion (the removals
   Smart folder must respect have their own table). The description your
   server drafts once and Smart folder's setup are built on the server
   too (`api::smart_folder`, migration 0160, API 19): a draft, a preview
   that adds nothing, and a start that looks back in the background. Single records
   that arrive after setup are added by the `semantic-resolution` skill.
   After the person takes a few similar records out, the Inbox asks once
   whether to stop adding records like them, and accepting rewrites the
   description. Not built: the suggestion to update a description when
   the goal or main link changes. The screens
   below read all of it. On 2026-12-03 the Smart folder switch, its setup
   and the description were removed again, on the web and on the server
   (`api::project_records`, migration 0162, API 22): your server files
   records into every project, and
   [project-story-plan.md](project-story-plan.md) says what they are for.
2. **The project page:** the property table, the list with its pills and
   search, the rail and its states, and the Smart folder panel. Built on
   2026-12-03.
3. **The New project dialog,** which reuses the page's fields and the
   rail's two sections. Built on 2026-12-03.
4. **The Inbox:** the filter, the pills, the two marks, the suggestion and
   question pages, then removing `TasksView`. Built on 2026-12-03 except
   the "Checked off by Virtues" mark.

## Open

- The copy marked as the designer's choice above.

Settled on 2026-12-02, in the owner's answers:

- Your server never suggests archiving a project ("Drop it").
- "All" keeps only the latest few gathered records ("Latest few in All").
- **The description is written once, then it is the person's.** He was
  unsure about a nightly rewrite ("im not 100% sure on the model writing
  the projects desc overnight tbh") and asked whether it was a status, a
  description, a memory like memory.md, or only Smart folder's input. He
  chose "Written once, then yours": your server drafts it when the project
  is made or Smart folder turns on, never rewrites it after that, and
  suggests an update in the Inbox when the goal or the main link changes.
  Smart folder and chats in the project read it. A memory of the project
  is a separate idea and not decided.
- **Smart folder's first sync asks how far back and how close.** He asked
  for a sync people can shape ("maybe a user wants a ton of records, maybe
  only a few, maybe just in last x months, maybe throughout all time") and
  chose "How far back and how close": from today, the last 3 months, the
  last year or all time, and only close matches or anything related. Your
  server proposes both from the goal and from when matching records start,
  and the sample changes as either does.
- **The check says roughly how many records would come in,** in one line
  such as "About 140 records, from October on". He chose "Yes, roughly".
  The number appears only in that check.

Settled on 2026-12-03:

- **Smart folder is set up in a short exchange.** The owner asked what the
  experience is, whether people understand a filter, and whether your
  server should work out with them what belongs. He set the slider aside
  ("that was just an idea") and answered "Yes, examples" to a setup by
  example. Your server says what it thinks the project is about and shows
  a few real records in two groups, the ones it would add and the ones it
  is not sure of. The person moves a record between the groups or types a
  correction such as "also the appliance orders", and your server rewrites
  the draft description and shows the records again. One question asks how
  far back, with a proposed answer. Nothing is added before Start adding.
  This replaces "how close", and there is no slider.
- **Only close matches are added.** A record your server is not sure of is
  added only when the person moves it. A record they move out is never
  added.
- **The look back covers every kind of record search finds** ("def not
  just conversations"): conversations, calendar events, transactions,
  saved links, documents and photo favorites.
- **A goal given to an existing project does not look back by itself.**
  New records that fit come in from then on. The page offers the look
  back once, and nothing earlier is added until the person starts it
  ("Ask first").
- **The Lite slot judges which records fit, many to a call.** He found 5
  cents for a first sync too much. A test on 603 pairs the same day put a
  300-record look back near 1 cent.
- **New single records are filed by the resolution skill, with nothing
  for the person to do.** The owner asked for a resolution process that
  "has all of the active projects and their descriptions" and links
  "innately without the user needing to". The `semantic-resolution` skill
  does it in a second step after its conversation reads.

## Not drawn

Dark, the phone, a project with hundreds of records, the full rail opened
from the narrow strip, an insight's own page, and archiving a project.
The Smart folder board and the dialog show the first sync with two
choices and a size line. The two groups of examples and the field for a
correction, which replaced how close on 2026-12-03, are not drawn.
