# Projects and task homes

**Status:** open. On 2026-12-01 the owner replaced threads with projects. Read
[The model from 2026-12-01](#the-model-from-2026-12-01) first: where anything
later on this page disagrees with it, that section is right. The rest of the
page was written while the unit was called a thread, so read "thread" as
"project" in it, and a table, path or field it names with `thread` or
`thing` now has `project` or `object` in its place (slice 29). The file keeps
the name `threads-plan.md` until the identifiers in code are renamed too.

The other rules were decided by the owner in November 2026. Nothing on this
page is built except where it says so. Delete this plan when the Projects
door, the project page and the sidebar ship; what survives is a record and a
manual page.

The designs live on three Claude Design canvases:

- [Thread-first sidebar](https://claude.ai/artifact/SkF9BQFDsz1SHT7LucD7yw)
  (2026-11-26 to 11-28): the sidebar that lists threads and the thread page.
  The boards to build from are "The whole page, icons view" and the Folder
  boards (one list grouped by kind, icons, list with a preview, find); the
  earlier boards with Status and the Folder and Timeline tabs are kept on the
  canvas as history. See [The thread page and sidebar](#the-thread-page-and-sidebar-2026-11-27).
- [Threads and home, final](https://claude.ai/artifact/NgapkHQNfjVP1fuzLNkvwn):
  the Threads door (Overview, Tasks, Threads, Insights) and home with its
  notes line. Its thread page is replaced by the canvas above.
- [Day tranches](https://claude.ai/artifact/U4SsKkv6nseE8D9iWDi4JU), rounds 5
  to 8: how the week-by-thread chart was reached, with the owner's comments.

All names in this plan and on both canvases are invented.

## The model from 2026-12-01

The owner decided everything under "What was decided" on 2026-12-01, apart
from the items dated 2026-12-02. That day had two rounds. In the first the
owner required a goal with an end date, merged the two switches into one and
put a general interest in a folder in Pinned. In the second he reversed all
three and removed states. The items below give the second round's decisions, and
[the ontology](../build/ontology.md#object-project-task) lists them as nine
statements. The screens are designed in
[project-page-plan.md](project-page-plan.md). Slices
24 to 29 are built on `wave` and have not
run on a real server. Step 1 of that page's build order, the server's
project model of the second round, is built on `wave` too (migration 0156)
and has not run on a real server. The rest is not built. On the same day the owner chose
a new goal field over reusing the description, and said breaking changes are
fine while there are no users, with every schema change still a migration.

On 2026-12-03 the owner changed what the gathered records are for: a
project gets a written story with a record timeline behind it, Smart folder
stops being a switch the person sees, and Virtues Tracking counts by a
rule. His words are in the [ontology](../build/ontology.md#decided-on-2026-12-03-and-not-built)
and the plan is [project-story-plan.md](project-story-plan.md). None of it
is built, so what follows still describes the app.

### What was decided

- **Threads are gone, and projects take their place.** A project is what a
  thread was meant to be. The word "thread" leaves the app.
- **A project is a folder, and there is one kind (2026-12-02, second round).**
  The owner: "projects are folders that need goal for tracking". A project
  needs only a name. It keeps things together whether or not there is
  anything to finish, so a general interest is a project. This returns to
  the 2026-12-01 answer ("Yes, one kind") and replaces the first round's "yes,
  require a goal". There is no separate folder object and no goal object.
- **A goal is optional, and so is its end date (2026-12-02, second round).** The
  owner: "end dates for projects is not a strict requirement". A goal is
  needed for one thing, which is Virtues Tracking. A goal is judged once, or
  each day, week or month, with or without an end date. Not built: a
  period that repeats has no column.
- **Virtues Tracking and Smart folder are two switches (2026-12-02,
  second round).** They were merged in the first round and are apart again. Virtues
  Tracking shows progress and insights toward the goal, and needs a goal.
  Smart folder is the new word for Magnet (2026-12-02) and Adding
  (2026-11-17): on, your server adds the records and conversations that fit
  the project; off, it adds nothing and suggests nothing. The owner: "magnet
  options are either on or off. There is no suggested for adding records."
  The first time Smart folder is turned on, your server looks back over
  earlier records. What the dialog and the help say is in
  [project-shaping-plan.md](project-shaping-plan.md).
- **Smart folder works from a description your server writes (2026-12-02,
  second round).** In the first round the owner removed the description
  ("rm it entirely imo, even from the projects page later on"). With a goal
  now optional he asked what Smart folder reads, and chose a note your
  server writes, to be called Description. Later that day he was unsure
  about a nightly rewrite ("im not 100% sure on the model writing the
  projects desc overnight tbh") and chose "Written once, then yours": your
  server drafts a few lines from the name, the main link and the goal when
  the project is made or Smart folder is turned on, never rewrites them,
  and suggests an update when the goal or the main link changes. The
  description shows on the page, where the person can edit it. A chat in
  the project is given the description and the goal. Built on
  2026-12-03 for a project made in the app and for Smart folder's setup
  (`api::smart_folder`). The suggestion to update it is not built.
- **Smart folder needs direction before it adds anything (2026-12-02,
  second round).** The owner, about a project that has only a name, such
  as "Model trains": "There needs to be some direction correct?" Without
  it, such a project would fill with every record that mentions its name.
  A goal is enough direction, so with a goal Smart
  folder starts by itself. Turned on for a project with only a name, your
  server first shows the description it drafted and a sample of what fits,
  and adds nothing until the person accepts the description or fixes it.
  The first sync asks how far back, with an answer proposed by your server,
  and says roughly how many records would come in. On 2026-12-03 the owner
  replaced the choice of how close with examples the person corrects
  ([project-page-plan.md](project-page-plan.md#open) has both rounds).
- **Both switches are off for a new project and turn on by themselves when
  it is given a goal (2026-12-02, second round).** The owner: "smart folder
  and tracking off, but auto on if has goal". The person can turn either
  off, or turn Smart folder on with no goal.
- **Turning tracking on turns Smart folder on (2026-12-02, second round).**
  Tracking cannot run while Smart folder is off. Smart folder can be on
  with tracking off. So a project has neither, Smart folder alone, or both.
- **Projects have a priority, which is their order (2026-12-02, second round).**
  The person drags projects into order, and a project higher in the list
  matters more than the ones below it. `sort_order` already stores the
  order. Asked what it changes, the owner answered: "just a loose value of
  order/significance for later I suppose, whenever there is a dialectic
  this coudl help". So nothing reads it yet, and it is there for when two
  projects pull against each other.
- **In the sidebar a project opens in place and lists its chats and pages
  (2026-12-02, second round).** Its tasks, records and files are on its page.
  The sidebar shows the first seven projects in the person's order, and the
  Projects section row opens the Projects page with the rest. The owner, to
  the sidebar session: "yes but no all projects row, user can hit projects
  to get there". There is no limit on how many projects a person has. This confirms a choice that
  [sidebar-new-chat-plan.md](sidebar-new-chat-plan.md) lists as the
  designer's, and it removes that page's "Only active projects are listed".
- **Two words name every connection: main link and link.** The main link is
  the one place a task, a project or a record belongs. A link is any other
  place it shows. Where older sections of this page say a task's "home" or
  "also about", read main link and link.
- **The one word is goal.** A project's goal covers what it aims for and
  when that is judged. "Aim" (2026-11-25) and "end" are not separate words
  on screen or in the ontology.
- **Your server never advises against tracking (2026-12-02).**
- **A project cannot hold a project.** Decided again on 2026-12-01; "No
  nesting" (2026-11-26) stands.
- **A pet is a person's row.** A pet goes in People, which already has a
  picture, a birthday, a bond and a date of death. There is no pets class.
- **A project has no state and no status (2026-12-02, second round).** The owner:
  "there is no backlog or status". Backlog, Active, Finished and Archived
  are gone, and so is the status line. This replaces the four states of
  2026-12-01. The person archives a project they are done with: it leaves
  the sidebar, Smart folder stops adding to it, nothing shows a state, and
  it can be brought back from the Projects page. Built on 2026-12-02:
  migration 0156 drops `state` and `current_status`, and `archived_at`
  stores the archiving.
- **Tracking only gates what your server says about that project.** Your
  server still raises things that belong to no tracked project, for example
  the tasks and notes semantic resolution makes from something said aloud.
  When it raises something, it prefers what relates to a project: a
  new task or note that relates to one ranks higher, and your server proposes
  that project as its main link for the person to confirm. It adds a record
  without asking only in a project whose Smart folder is on, and it never
  suggests adding one.
- **Records and sessions belong in projects, and signal does not
  (2026-12-02, second round).** The aim is that a record or a session has a
  project as its main link whenever one fits. A raw reading reaches a
  project only through its session.
- **Tasks are in the Inbox, and there is no Tasks page (2026-12-02,
  second round).** Pills at the top of the Inbox filter it by kind of item. A
  filter on the left shows every task, including the ones set for later, so
  they can be reached when the Inbox is empty. This replaces "A task lives
  in Tasks" in [inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md).
- **Your server checks a task off when it can see the task was done
  (2026-12-02, second round).** The owner: "tasks clear on their own through
  agents somehow". It does so only when a record plainly shows the task was
  done. The row then says Checked off by Virtues, links to the record and
  offers Undo.
- **A task Virtues suggested keeps its mark (2026-12-02, second round).** It
  arrives as a suggestion, and after the person accepts it, and after it is
  done, the row still says it was suggested by Virtues, so the person can
  see which good tasks came from their server. `app_tasks.origin` already
  records who made a task.
- **Links to subjects are optional.** A project can link to no subject, to
  one, or to several.
- **Every project has one main link, and the app never asks for it.** With no
  links, the main link is the person. With one link, it is that subject. With
  several, it is the first one added, until the person changes it. The main
  link is where a project counts once in any total, and the first place your
  server looks when it answers about the project. The other links only show
  the project on those subjects' pages.
- **The word is subject.** A person, a place, an organization or an object is
  a subject. "Entity" stays only in the code that resolves records to
  subjects; the [ontology](../build/ontology.md#subjects-and-attachments)
  says where.
- **The fourth class of subject is Objects.** An object is a particular
  physical thing in the person's life, such as a car or a bicycle. The word
  replaces "thing" on screen and in new code.
- **The wiki has no topics.** The wiki keeps particular people, places,
  organizations and objects. A general interest, for example "Model
  trains", is a project with no goal (2026-12-02, second round). The folder in
  Pinned that the owner chose for it in the first round is no longer needed and is
  not built.
- **The app hints when a new project is really a subject.** When the name of
  a new project matches a subject the person already has, the app offers to
  link the project to that subject. It matches against names the wiki already
  has. No model guesses about a name that matches nothing.

### What this replaces on this page

- "The unit is a thread" (2026-11-17), under Decided.
- "things that are abstract areas he names" in the task-homes item, and "a
  thing he names or a habit thread" in the values item. An abstract area is
  now a project without a goal.
- `is_suggesting` as its own "Suggestions and insights" switch, in
  [The schema](#the-schema). Tracking is the one switch for both.

These still stand: one kind with no kind field, "No nesting" and task homes.
Adding is Smart folder, on or off. The page and sidebar designs in the
older sections below are from before 2026-12-02 and show states, a status
line and a Tasks door, all of which are gone.

### What the code has on 2026-12-02

- The table is `app_projects`, the API is `/api/projects`, the routes are
  `/projects` and `/project/{id}`, and the screen says Project and Projects.
  Function, type, file and component names still say thread.
- A project has a goal (`goal`, migration 0147), a description
  (`instructions`) and an optional target (`target_on`, `target_span`). The
  page shows the goal under the description, and the New project dialog asks
  for a name and an optional goal.
- A project has no state and no status (migration 0156): `state`,
  `current_status` and the columns that said who wrote it are gone.
  `archived_at` says a project is archived. `POST /api/projects/:id/archive`
  and `/unarchive` set and clear it, and the project's settings menu, its
  row menu and the banner on an archived project offer Archive project and
  Unarchive. Every list that showed active projects shows the ones that are
  not archived.
- One column says what a project is mainly about (migration 0148).
  `main_subject_url` stores the main link the person chose. The server reads
  back the chosen one, or else the first subject linked, and nothing for a
  project with no links. `thing_id` is gone from projects: the object a
  project sat under is one of its links. The list carries every link
  (`link_urls`), and an object's page lists the projects that link it.
  Nothing on the server reads the main link to count or to scope an answer,
  and the pages of people, places and organizations list no projects.
- `app_projects.is_tracking` is Virtues Tracking and `is_adding_automatic`
  is Smart folder. Both are off for a new project, and both turn on when a
  project is given a goal, at creation or later, unless the request sets
  them (`api::projects::switches`). Tracking needs a goal and no date:
  asking for it without a goal is refused, and taking the goal away turns
  it off. Turning tracking on turns Smart folder on, turning Smart folder
  off turns tracking off, and Smart folder can be on with no goal. A check
  on the table refuses tracking without a goal or with Smart folder off.
  The project's settings menu has both switches, and it offers to turn
  Smart folder on only for a project with a goal. The server refuses the
  switch alone for a project with no goal that was never set up. Nothing reads tracking:
  the morning pass, whose gate did, was removed on 2026-12-02
  ([thread-agent-plan.md](thread-agent-plan.md)). Progress is not built.
- The read of a finished conversation is shown only the projects with Smart
  folder on that are not archived, and it adds the conversation to the ones
  it fits. With Smart folder off nothing is added and nothing is suggested.
  `api::suggestions::propose` reads no per-project switch, so a task
  suggestion from semantic resolution can name any project that is not
  archived. The `file` and `archive` kinds of suggestion are gone
  (migrations 0158 and 0157). A filing the person took out of a project is
  a row in `app_project_removals`, which follows its session through a
  merge, so Smart folder does not put it back.
- Smart folder's setup is on the server (`api::smart_folder`, 2026-12-03,
  migration 0160) and no screen runs it yet.
  `POST /api/projects/:id/smart-folder/preview` drafts a description when
  the project has none, rewrites it from the person's corrections when
  asked, and answers a few records that would be added, a few your server
  is not sure of, a rough count and how far back it proposes. It adds
  nothing. `POST /api/projects/:id/smart-folder/start` saves the
  description, turns Smart folder on and looks back in the background over
  conversations, calendar events, transactions, saved links, documents and
  photo favorites. Search on your server finds up to 300 candidates and the
  Lite slot judges them 25 to a call. Only a close match is added, with its
  reason. A look back the server lost is started again by a loop. A
  project made in the app without a description gets one drafted shortly
  after. After setup, the `semantic-resolution` skill's second step adds the
  single records that arrive (`file_new_records`): it shows the Lite slot
  the projects with Smart folder on and the records indexed since its last
  run, 25 to a call, and adds each to the projects it is clearly about.
  When the person has taken three or more of the records it added out of a
  project, `ask_about_removals` asks the Lite slot whether they have
  something in common, and if they do, puts one `description` suggestion
  in the Inbox (migration 0161, API 20): "You took a few records out of
  Kitchen remodel. Stop adding transactions from Elm Street Hardware?"
  Accepting writes the description the model proposed.
- Objects are `wiki_objects`, `/api/wiki/objects` and `/object/{id}`. "Things"
  is on screen in six places, and the new-thread dialog says "Not under a
  thing".
- The New project dialog asks for a name, an optional goal, an icon and a
  color, and has a chip for the subject the project starts linked to. When
  the name is the whole name of a subject the person has
  (`GET /api/subjects/match`, names and aliases, no model), a second chip
  offers to link to it.

### Slices 24 to 30

Proposed order.

24. **The words on screen.** Threads becomes Projects and Things becomes
    Objects in every label, tooltip and empty state. No schema or API change.
25. **The goal. Built 2026-12-01.** A project can carry a goal, and the
    create dialog gains one optional goal line. A project with a goal can be
    finished. A project without one can only be archived.
26. **Virtues Tracking. Built 2026-12-01, without progress.** One switch per
    project. It starts off, turns on by itself when the end is defined, and
    can be turned off. It replaces `is_suggesting`. The morning pass ran only
    for a project with tracking on and was removed on 2026-12-02, so the
    switch gates nothing yet. Progress is not built and waits on open
    item 2. The end is the existing target, a day or a week, month or season;
    the owner has not said whether those are the shapes he wants.
27. **The main link. Built 2026-12-01, without the readers.** One column says what a project is mainly about, so
    `thing_id` folds into `main_subject_url`. The server works out the main
    link by the rule above. Totals per subject and the default scope of an
    answer read it.
28. **The hint at creation. Built 2026-12-01.** A match of the new project's name against the
    names and aliases of existing subjects, and one line offering the link.
29. **The rename in the schema and the API. Built 2026-12-02, names that cross a boundary only.**
    Migration 0149 and API version 15. Tables, id columns, API paths, app
    routes, stored URLs and the kind word beside an id are renamed.
    TODO(2026-12-02): migrate the names inside the code: Rust modules,
    functions and types (`api::threads`, `Thread`, `update_thread`), web
    files, components and identifiers (`ThreadPage`, `threadId`), the tool
    names the model reads (`set_chat_thread`), the `threadId` key in four
    request bodies, response
    fields named `threads` or `thread`, the app route `/wiki/things`, and
    the saved values `threads` (sidebar door, Inbox arrangement,
    `start_with`). Ids keep `thing_` and `nb_`. The plan as written:
    `app_threads`, `thread_id`,
    `/api/threads` and `/thread/` take the project names, and `wiki_things`,
    `thing_id` and `/thing/` take the object names, in one change with a new
    API version. Stored URLs in `app_thread_items.url` and `main_subject_url`
    are rewritten in the same migration, and `state` takes `backlog` in
    place of the unused `background`. `.claude/rules/columns.md` covers
    the sweep a rename needs, and `.claude/rules/migrations.md` covers
    claiming the number. Servers on a prerelease already have `app_threads`,
    so this is a forward migration.
30. **A proposed main link for what your server raises.** A new task or note that
    relates to an active project ranks higher in the Inbox and carries a
    proposed main link the person confirms with one tap. Today
    `skills/spoken-requests/SKILL.md` gives a task or a note a home in a
    project only when the person names the project. Needs open item 6.

### Open after 2026-12-01

1. **The shape of the goal. Settled 2026-12-01:** a new text field
   (owner: "new goal field").
2. **The shapes of an end, and what progress shows.** Which shapes exist is
   open; a shape has to say
   what is counted, where the line is, and when it is judged. A written
   shape with no number was accepted and then dropped on 2026-12-01 to keep
   the scope small. Nothing is designed for progress, and whatever it shows has to pass the rule in
   CLAUDE.md against streaks, counts and overdue alarms. Slice 20 also told
   the morning pass never to count down to a target or call it missed.
   Whatever replaces the pass keeps that rule, and tracking toward a date has
   to be squared with it.
3. **Existing things that are not objects.** An abstract area someone named
   as a thing has no place among Objects. Converting it to a project without
   a goal is the obvious move and is not decided.
4. **The copy** for the goal line and the hint.
5. **Whether "the person" is stored as a main link** or is what an empty
   main link means.
6. **How your server judges that a thing relates to a project.** A match on
   the project's name, a subject both link to, or a model's reading are the
   candidates.

Opened by the second round of decisions on 2026-12-02:

7. **What Smart folder reads. Settled 2026-12-02:** a description your
   server writes, shown first when a project has only a name.
8. **How a done project leaves the list. Settled 2026-12-02:** Archive,
   with no state shown.
9. **What priority changes. Settled 2026-12-02:** nothing yet. It is a
   loose signal kept for later.
10. **How your server checks a task off. Settled 2026-12-02:** only on a
    plain record, marked Checked off by Virtues, with the record and Undo.
    Which records count as plain for which tasks is not designed.
11. **Whether each switch starts on. Settled 2026-12-02:** both off, and
    both on by themselves once the project has a goal.
12. **Tracking with Smart folder off. Settled 2026-12-02:** not possible.
    Turning tracking on turns Smart folder on.
13. **The sidebar's limit. Settled 2026-12-02:** the first seven, then All
    projects.

Still open after those answers:

14. **How a project is created. Settled 2026-12-02:** a full dialog that
    builds the project. The owner ruled out a short dialog ("not a short
    dialog for sure") and chose the full one over making "Untitled project"
    at once. The dialog is where Smart folder gets its direction: it shows
    the description your server drafted and a sample of what fits, and
    pressing Create accepts them. Its layout is not settled and is on the
    design canvas named in
    [project-shaping-plan.md](project-shaping-plan.md).
15. **Whose words win in a description. Settled 2026-12-02:** the
    person's. Your server drafts the description once and never rewrites
    it.
16. **What the `archive` kind of suggestion becomes. Settled 2026-12-02:**
    it goes. The owner: "Drop it". Your server never suggests archiving a
    project, and archiving is only an action the person takes. Migration
    0157 removes the kind and its rows.

### What each persona gets from this model

- **Narrative seeker:** a project can keep things together with no goal
  asked, and a subject's page lists the projects that link to it.
- **Quantified self:** progress on the projects they choose to track, and
  totals per subject that count each project once.
- **Tech prosumer:** one kind of project and four classes of subject to
  learn, and a hint that links a new project to a subject they already have.
- **Recovery:** progress and insights appear only on a project the person
  turned tracking on for. Open item 2 has to hold to the rule against
  streaks and counts before progress is drawn.
- **Data sovereign:** nothing here changes where data goes.

## Decided

Each item is the owner's call, with the date and his words. His thirteen
numbered answers of 2026-11-27 are in
[Decisions for the thread page and sidebar](#decisions-for-the-thread-page-and-sidebar).

Decided between 2026-11-01 and 2026-11-17:

- **The unit was a thread from 2026-11-17 to 2026-12-01**, and is a project
  again since ([The model from 2026-12-01](#the-model-from-2026-12-01)). "I
  actually like this as the mockup for the 'threads' (which is the new name
  for the old 'projects')." Migration 0080 renamed the tables.
- **Two kinds of link** (2026-11-01): parent and child, and involves. No
  stored links between peers.
- **A thread is Active or Backlog while open** (2026-11-16).
- **The Threads door puts tasks above the chart of threads** (2026-11-17). "In
  threads at the top is tasks from the threads, and then this chart of the
  threads is underneath." His reason: "you can see how much work you've done or
  is coming up for a thread very visually with the amount of dots/nodes."
- **Every task gets a home; not every record does** (2026-11-17). In his
  words: "A task is something you mean to do, so it always belongs somewhere.
  Most records are ambient: a song played, a step count, a payment for lunch.
  Forcing each one into a thread would make filing noisy and often wrong.
  Records join a thread when they matter to it." He agreed
  [The rule for task homes](#the-rule-for-task-homes), including things that
  are abstract areas he names. Since 2026-12-01 an abstract area is a project
  without a goal, and a thing is an object.
- **There is no values object** (2026-11-17). He asked "maybe just skip
  values?" because values lead back to domains of life, which were ruled out on
  2026-10-28. Something he cares about that goes on is a thing he names or a
  habit thread; since 2026-12-01 it is a project without a goal. A thread's
  why stays a sentence on that thread.
- **The new chat carries insights** (2026-11-17). Home shows the one or two
  notes that matter now, and every note stays on what it is about.
- **Adding to a thread is manual or automatic** (2026-11-17). He asked for "a
  'magnet off' style of primitive to be and act more as a 'folder' to which you
  can group chats and pages manually", "less about auto thread resolution",
  answered "Yes, add it" to manual as the default, and then put it in one line:
  "its more 'manual or auto' for adding nodes, thats really what the 'folder vs
  auto thread' is". Each thread has one setting, Adding. With Manual, the
  default, only what the owner adds joins the thread, and your server neither
  adds nor asks. With Automatic your server also adds records and tasks it is
  sure belong, and asks about the rest.
- **Task homes, proposals and notes** (2026-11-17, "Yes, use your picks"). A
  task names its home with one column per kind of parent, each a foreign key,
  so a deleted subject cannot leave a broken home. Home and thread proposals
  are attention items, so one leaves when the owner files the task. Notes on
  tasks and threads are attention items with a subject, so home reads them.
  As built, notes are `api/notes.rs` and suggestions are `app_suggestions`.
- **Build and break: the old project names go** (2026-11-17). "rm old
  cruft/buildnbreak. dont wory about migrating projects", "rm old api projects
  routes and things. feel free to rename schema. rename messages conversation
  from thread." Nothing answers at `/api/projects`, and a message or email
  conversation is `conversation_id`.

Decided between 2026-11-26 and 2026-11-28 for the thread page and sidebar:

- **The sidebar is thread first.** "I think the sidebar needs to be 'more
  thread first' for this to work, so you can use the sidebar to drag n drop
  things in and out of ... Otherwise it's hard to 'move files and folders
  around' and deterministically organize materials."
- **A finished thread leaves the sidebar** ("Yes, it leaves").
- **No nesting** ("No nesting"). An item can still sit in several threads.
- **Chat is only a split.** "the right side chat ... should only really exist
  as a split screen page." The page has no chat column and no "Answers from"
  dropdown ("We can remove the answers from dropdown").
- **The materials list is called Folder.** "call 'sources' folder maybe? and
  no notes." A note is a page in the Folder.
- **Asking opens a chat beside the page.** "ask about ai consciousness should
  be a chat icon button for 'open side chat to talk about this'", then "just
  next to plus add in the top right have a chat about this thread that opens a
  new chat side by side".
- **The page is a folder (2026-11-28).** The first build had a Status block,
  a state pill and Folder and Timeline tabs. He took it apart: "rm the bar
  chart for this week it doesnt look right. then status just remove it
  completely. sits under doesnt mean anythign to me, link instead? ... rm
  started-- just noise." and "rm this week, move answers from and suggestions
  into ⋯". After boards that built the page from blocks: "hm maybe actually a
  page is more of a folder. lets rm the page is a notion builder". The page
  has no Status block, tabs, Timeline, week bars, start date or "Sits under".
- **A thread can have a cover.** "similar to pages, this should have a cover
  image maybe?", then "try full e2e cover at top that doesnt have padding".
- **Labeled rows, for one day.** He pointed at the board with labeled rows
  ("this one"), then: "exactly like this one but w the property headers: The
  whole page, icons view". The one table below replaced it.
- **Icons look like a desktop's.** "instead for the folder as it being a4
  pages, make them file type views just like a normal desktop of an inner
  folder or a file or a doc or a page etc".
- **Drag to reorder everywhere.** "drag n drop to reorder for the
  files/folders in the thread".
- **Archived, never Dropped.** "instead of 'dropped' can we have 'archived'
  for thread status" (migration 0115).
- **Answers from sits lower and shows its number.** "'ansewrs from' needs to
  be lower in the settings in the ... and then be more technical, maybe with
  0 - 100 slider w number?", and "rm 'rename' from the optinos".
- **The Folder's views.** Of five boards: "love 3, 4, 5, rm the hr lines
  between items though". Board 3 is icons, 4 is the list with the item
  beside it, 5 is find.
- **The page is one table, tasks first (2026-11-28).** "it's really just one
  global table, that can be filtered/arranged/searched/viewed as icons or
  lines or desktop-like icons or other views as needed. tasks auto align to
  top of the materials." Then: "Love the UX pass, space to peak, paste
  anything cmd v anywhere on the page. the arrang eand show view options.
  compact one table tasks first ... this is the default now lets perfect it."
  The server line's actions are pills: "use this, pills as buttons, not the
  other ones. this is the action". The page then felt "a little busy. Maybe
  the circles for the tasks are a little bit big. And then should the
  insights go underneath the tasks?", and he confirmed the calmer board:
  "Yes, V1b", then "Build it".
- **Every open task shows above the Folder, under Tasks.** "instead of 'next'
  call it 'tasks' and then yes all in tasks."
- **No new tables for status or months.** "app_threads should have status and
  months in it? ... just simplify the schema." Decision 11 later added one
  small table.
- **There is no goal object.** He asked "a theme might just be the same as a
  milestone/goal? something qualitative though", then: "yes, no 'goal' --
  that is just a thread". A race on a date and playing the piano for fun are
  both threads, with no kind field.
- **Smaller calls of 2026-11-28.** "threads medium width default". People,
  places and organizations are named on the header's line and are not rows
  ("Yes, line only"). "recents should be closed default on sidebar". "rm
  monthly paragraphs? not sure why/when we added that" (migration 0118 drops
  `months`). "rm background threads for now": no page offers the state,
  `open_state` reads it as active, and the check on `state` still allows the
  value. "thread view in inbox should be this new view". "fix so that a
  suggestion reaching a task row".

## The rule for task homes

- **One home.** A task ends up with one home: the thread it moves forward, or,
  when no thread fits, the person, place, organization or thing it concerns.
  A thing can be an abstract area the owner names, such as Health. There is no
  preset list of areas.
- **Also about.** A task can also be about any number of other threads and
  subjects. It shows on each of them, and its time counts once, in its home.
- **Capture never waits.** A task can be saved with no home. Your server then
  proposes one, the most specific active thread first, then a subject, and the
  owner can move it.
- **Records join a thread only when they belong.** A model files each record
  by one closed question, which thread or none (decided 2026-10-28).
- **New threads come from evidence.** When several homeless or subject-homed
  tasks gather, your server may propose a thread, built only from tasks and
  records the owner made or received, never from conversation topics alone.
  A suggestion once named a goal the owner did not have, built from topics in
  model-written day pages; this guard is for that failure class.
- **No virtues or vices.** Your server never names a value for the owner and
  never pins one on a single task.

## What became of the Threads door

The door designed on 2026-11-17 (Overview, Tasks, Threads and Insights views
with a preview column) was replaced by the Inbox
([inbox-list-plan.md](inbox-list-plan.md)) and then by the split of
2026-11-30 ([inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md)). The
doors are Create, Inbox, Tasks, Pages, Wiki and Bookmarks.

- **Threads page.** `/threads` is `ThreadsView`: Active and Archived tabs, a
  Graph, and rows that take a drop.
- **The week of threads is not drawn.** `GET /api/threads/week`
  (`api/thread_week.rs`) answers, and nothing in the web app calls it. Its
  rules, if the chart returns: one dot is fifteen minutes; a solid dot is
  time spent, a ring is time ahead, a gray dot is recorded time in no thread;
  no totals; a quiet day stays blank; habits show time and never days in a
  row.
- **Home's notes line** is `HomeNotes.svelte` on the new chat. A link from a
  note back to what it is about is not built.

## The thread page and sidebar (2026-11-27)

A thread works like a folder you can ask questions of: it holds materials and
chats, and a chat beside it answers from them. The same page serves a research
folder, a race on a date, and playing the piano again for fun.

### The thread page

Built: `ThreadPage`, `ThreadHeader` and `ThreadList` in `components/threads/`.
`ThreadView` is its tab, at the medium width. One column, top to bottom:

1. **Cover.** Optional, edge to edge and short (`cover_url`).
2. **Header.** The tile and name, the description on one line, then badges:
   the state (a menu), the target date, and who and what the thread is about.
   One subject can be the main one (`main_subject_url`). View, Arrange,
   Filter, Find, Add and settings sit in the page bar. Settings holds the
   cover, icon and color, Answers from (a slider with its number),
   Suggestions and Delete thread.
3. **The ask box.** What you type starts a chat in the thread beside the
   page. There is no Chat button. On a phone the box is pinned under the list.
4. **One table.** The thread's insights under their own heading (above the
   tasks since the Inbox split), then every open task, then pages, files,
   links, chats, events and messages. A passed date is muted and never red.
   A change your server suggests sits where it would land, with "Why?"
   and "Not now".

The table shows as lines or icons, in your order
(`app_thread_items.sort_order`, new items on top), newest first or by kind.
Drag or Alt and an arrow reorders. Space peeks
(`GET /api/threads/:id/previews`), `/` finds, and a paste or drop anywhere
adds. Removing a row and ending a thread each carry an Undo.

Drawn on the canvas and not built:

- A suggestion about a task you already have, as a pill on its row ("Move
  to Saturday"). The pass has no kind about an existing task.
- Selecting several rows, with "Chat about these".
- A sheet that lists the keys.
- A switch for which fields the header shows, and the tile taking its color
  from the cover.
- Tasks placed among the other rows in your order. Tasks and items keep
  separate orders.
- Share, which waits for a preview of exactly what would leave the server
  ([publishing-plan.md](publishing-plan.md)).

Open (slice 14): the morning pass wrote `current_status` until it was removed
on 2026-12-02, and only the Projects page's list shows one. The owner has not
said whether a status stays or where it should show.

### The sidebar

`HomePanel.svelte` draws the doors, then Pinned, Threads and Recent.

- **Threads** lists every active thread in your order (`sort_order`). Drag,
  or Alt and an arrow, reorders. + makes a thread, and ⌘1 to ⌘9 open them.
- **A thread opens into its contents**, one thread at a time.
- **Drag in and out.** A chat, page, tab or recent row dropped on a thread
  moves there; with Option it is added and stays where it was. A chat always
  moves (decision 9).
- **Leaving.** A finished or archived thread leaves the section. The Threads
  page lists them.
- **Recent starts folded.**
- **Pinned is back.** Commit 77255bb62 (2026-12-01) restored Pinned above
  Threads and put pages back in Recent, which undoes decisions 5 and 8
  below. This page does not have the owner's words for it.

### Chat beside the thread

- A chat opened from a thread carries its `thread_id`. The description and
  target steer it (`build_project_context` in `api/chat.rs`).
- **Answers from** (`answers_from`, 0 to 1) sets how far the chat reaches
  (`reach` in `search/query.rs`): near 0 only the thread's items, 0.5 (the
  default) everything with the thread's items weighted, near 1 no weighting.
- **Links are searched.** Adding a link saves it as a bookmark, which the
  indexer reads, and `resolve_project_scope` maps the link to that record.
- **"Save to folder" under a reply is gone.** It was built (d13a0cb12) and
  removed the same day from the owner's notes (81273ec63). Do not add it
  back.

### The schema

One table came with the page, `app_thread_time` (`thread_id`, `device_id`,
`started_at`, `ended_at`, one row per span the app sends). `app_threads`:

| Column | State |
|---|---|
| `state` | `active`, `background`, `finished`, `archived` (`dropped` until migration 0115). Nothing sets `background`. |
| `archived_at` | when an ended thread ended, kept in step with `state` by a check |
| `current_status`, `current_status_at`, `current_status_by`, `current_status_refs` | the status, who wrote it (`you` or `server`) and what it cites. A new status overwrites the old one. |
| `is_suggesting` | Suggestions On or Off, default on. Slice 26 replaces it with Virtues Tracking. |
| `answers_from` | 0 (only this thread) to 1 (everything, no boost), default 0.5 |
| `last_looked_at` | when the morning pass last read the thread. The pass was removed on 2026-12-02 and nothing writes it. |
| `target_on`, `target_span`, `cover_url`, `main_subject_url` | migrations 0117, 0114 and 0119 |
| `is_adding_automatic` | Adding, default Manual. Only the filing of conversations reads it, and the web app has no control for it. |
| `thing_id` | the object a thread sits under |
| `dirty_at`, `centroid` | unused |
| `months`, `is_listed`, `is_backlog`, `outcome` | dropped (0113 and 0118). The API still sends `outcome` and `is_backlog`, worked out from `state`, for older apps. |

`app_thread_items` rows have a `role` (`library`, `manuscript`, `pin`), an
`added_by` (`user`, `magnet`, `model`) and a `sort_order`. The web app still
uses `projectStore`, `projectActions` and `ProjectGlyph` (a dated TODO in
`tabs/registry.ts`).

## Slices

Slices 24 to 30 are in the model section above. Migration numbers are
claimed with `make migration NAME=…` when a slice starts.

1. **Homes in the schema.** Built: migration 0083 (the home columns, the
   one-home check, `app_task_links`).
2. **Homes in the API.** Built: `api/tasks.rs` takes and returns a home and
   `also_about`, and a thread's detail returns both sets of tasks.
3. **The Threads door.** Built, then replaced (see above). The task page at
   `/task/{id}` and the New task dialog remain, and an object's page lists
   its tasks (`ThingPage`). Not built: person, place and organization pages
   listing theirs (`open_tasks_about` in `api/tasks.rs` answers for any
   kind).
4. **The week.** Built on the server and no longer drawn (see above). It
   counts only what needs no model, leaves out spans of twelve hours or
   more, and never had habits.
5. **Home proposals.** Not built. For a task with no home your server
   proposes one, and for a cluster of tasks under one subject it proposes a
   thread ("Make it a thread"), both under the evidence rule. Slice 30
   restates the first half.
6. **Notes on tasks and threads.** Built: `api/notes.rs` with two rules, a
   clash between calendar events filed in different threads in the coming
   week, and a task in a thread due within three days with no calendar time
   set aside for that thread. Notes are worked out on each read, and an
   insight has a page (`InsightView.svelte`). Not built: a model writing the
   sentence, which is fixed wording.
7. **Later, each behind its own plan.** Reminders by time and on arriving
   home ([reminders-plan.md](reminders-plan.md)); moving one occurrence of a
   recurring event
   ([google-write-access-plan.md](google-write-access-plan.md)); a voicemail
   collector; filing records into threads by the closed question. Only
   conversations are filed by a model today
   ([sessions-plan.md](sessions-plan.md)).
8. **The columns.** Built: migration 0113. The web reads state through
   `threadState` (`api/client.ts`).
9. **The first thread page.** Built (bbc991ce1), and replaced with slices
   10 and 11 by slices 17 to 19.
10. **The Folder.** Built, then replaced.
11. **The Timeline.** Built, then removed in slice 17.
12. **The sidebar.** Built (76df0f415).
13. **Chat beside.** Built (d13a0cb12): searched links and Answers from.
14. **Writing.** Open; see "The thread page".
15. **Time in the app.** Built (d13a0cb12): `timeTracker.svelte.ts` posts
    spans to `POST /api/threads/time`. That route and the previews route sit
    in `server/api/tasks.rs` under a dated TODO to move them.
16. **The phone.** Built (507804bd1): the page at phone width, and
    `MobileDrawer.svelte` lists the sidebar's threads.
17. **The folder page.** Built (e067a5c42).
18. **The owner's picks on the built page.** Built (2a9f8e0b1).
19. **One table, tasks first.** Built: the page described above.
20. **The target.** Built: `$lib/threads/target` names the spans. The pass's
    pack and the chat's `<target>` block both carry it with the rule never
    to count down to it or call it missed.
21. **The Inbox shows the thread's page.** Built: `ThreadPreview`. There the
    page takes no keys and no paste.
22. **Suggestions on the thread page.** Built, in `ThreadList`.
23. **The morning pass and suggestions connected.** Built (5d272a758), and
    the pass was removed on 2026-12-02
    ([thread-agent-plan.md](thread-agent-plan.md)). Suggestions stay.

The plan called for a run on a copy of a real server before the pull
request. The slices have merged to `staging`, and this page records no such
run.

## Decisions for the thread page and sidebar

The owner answered the open list on 2026-11-27. His words are quoted.

1. **Backlog folds into Background** ("fold it in"). Background left the app
   on 2026-11-28, and the 2026-12-01 model brings Backlog back as a state.
2. **The sidebar lists every active thread.** Asked whether it shows the
   threads you add or every thread, he picked "Every thread", then "yes
   every active thread".
3. **Who and what the thread links to shows as pills** ("we have links as such
   right? maybe just as links as a pill thing? add it to the design"): one
   per person, place or organization the thread's items link.
4. **A thread's chat answers from everything, with the thread weighted, and
   each thread can change that** ("everything with them up weigthed default,
   and the in settings for each thread you can have a slider with it from only
   tread items to everything (weight basically in the middle etc)").
5. **Pinned goes, with no migration** ("Pinned goes away", "no more pinned,
   no migration"). Something you want one click away goes in a thread. The
   code reversed this on 2026-12-01; see "The sidebar".
6. **There is no goal object** ("yes, no 'goal' -- that is just a thread").
7. **The phone drawer lists the same threads as the sidebar** ("yes").
8. **Recent shows only chats in no thread** ("recents only shows chats in no
   thread"). Recent lists pages again since 2026-12-01.
9. **A chat lives in one thread** ("keep one"). Option-drag adds pages, files,
   links and records; a chat always moves.
10. **A chat is dated by the day it started** ("the day it started").
11. **Time in the app counts toward a thread's week.** He asked "i think it
    should right? make 'active tab time' but man that coudl be hard to really
    get?", then answered "Yes, count it" to "Count active tab time toward a
    thread's week, with one small table?". `timeTracker.svelte.ts` states
    the rule. Known gaps: reading with no input stops the clock after two
    minutes, two devices can overlap (the server merges spans per thread),
    and a phone in the background sends nothing.
12. **The Folder keeps your order, without saying so** (he asked "your order
    is and should be kept but not explicit right?"). A new item arrives at
    the top, and a row you drag stays where you put it. A chat with no row
    of its own in `app_thread_items` sits at the end.
13. **Description and instructions stay one field** ("Yes, one field", to
    "Keep description and instructions as one field?"). `instructions` is
    what the thread is for, shown under the title, and every chat in the
    thread follows it.

## How to test

The design has to express each of these kinds of case:

- **A task that comes from a recording someone left:** its source is the
  recording, its main link is the organization that left it, and it links to
  a project when the recording names something that project covers. Needs a
  voicemail collector.
- **A task tied to a project and a subject at once:** it sits under the
  project and links to the subject, with a reminder by time or on arriving
  somewhere.
- **A task that changes one occurrence of a recurring calendar event:** it
  sits under the project that holds the series, and its action moves that one
  occurrence only. Needs calendar write.
- **A task that comes from a call:** it sits under a project and links to the
  person on the call.
- **A clash between two calendar entries:** a note on the thread. The rule
  is built; an action that moves one entry is not.
- **Loose records that agree:** "Make it a thread". Not built (slice 5).

## What each persona gets

- **Narrative seeker:** a thread page that reads like a short list of their
  own writing, Space to read a thing's first words, pasted text kept as a
  page, and a chat beside the thread that answers from what it holds.
- **Quantified self:** every task traced to the record it came from. The
  thread page carries no chart since 2026-11-28 and the week in dots is not
  drawn, so nothing on the page charts their time.
- **Tech prosumer:** a sidebar to drag things into and out of, view options,
  desktop icons, Space to peek, `/` to find and paste anywhere.
- **Recovery:** no counts, no red, nothing overdue, time spent never set
  against time planned, habits shown as time and never as days in a row, and
  no value pinned on anything by the server.
- **Data sovereign:** the table is exactly what the thread holds, and each
  note is about something the owner can open.
