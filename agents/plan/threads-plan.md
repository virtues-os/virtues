# Threads and task homes

**Status:** open. The rules below were decided by the owner in November 2026.
Nothing on this page is built except where it says so. Delete this plan when
the Threads door, the thread page and the thread sidebar ship; what survives is
a record and a manual page.

The designs live on three Claude Design canvases:

- [Thread-first sidebar](https://claude.ai/artifact/SkF9BQFDsz1SHT7LucD7yw)
  (2026-11-26 to 11-28): the sidebar that lists threads and the thread page.
  The boards to build from are "The whole page, icons view" and the Folder
  boards (one list grouped by kind, icons, list with a preview, find); the
  earlier boards with Status and the Folder and Timeline tabs are kept on the
  canvas as history. See see [The thread page and sidebar](#the-thread-page-and-sidebar-2026-11-27).
- [Threads and home, final](https://claude.ai/artifact/NgapkHQNfjVP1fuzLNkvwn):
  the Threads door (Overview, Tasks, Threads, Insights) and home with its
  notes line. Its thread page is replaced by the canvas above.
- [Day tranches](https://claude.ai/artifact/U4SsKkv6nseE8D9iWDi4JU), rounds 5
  to 8: how the week-by-thread chart was reached, with the owner's comments.

All names in this plan and on both canvases are invented.

## Decided

Each item is the owner's call, with the date and his words where they matter.

- **The unit is a thread** (2026-11-17). "I actually like this as the mockup
  for the 'threads' (which is the new name for the old 'projects')." Migration
  0080 renames the tables and its header states the definition: something
  happening in the person's life that they are following, which holds tasks,
  records, pages, chats and files, and points to the subjects it involves.
- **The Threads door puts tasks above the chart of threads** (2026-11-17). "In
  threads at the top is tasks from the threads, and then this chart of the
  threads is underneath." His reason: "you can see how much work you've done or
  is coming up for a thread very visually with the amount of dots/nodes."
- **A thread is Active or Backlog while open** (2026-11-16), and ends finished
  or dropped (0078, built).
- **Two kinds of link** (2026-11-01): parent and child, and involves. No
  stored links between peers.
- **Every task gets a home; not every record does** (2026-11-17). In his
  words: "A task is something you mean to do, so it always belongs somewhere.
  Most records are ambient: a song played, a step count, a payment for lunch.
  Forcing each one into a thread would make filing noisy and often wrong.
  Records join a thread when they matter to it." He agreed the rule as written
  in [The rule for task homes](#the-rule-for-task-homes), including things that
  are abstract areas he names.
- **There is no values object** (2026-11-17). He asked "maybe just skip
  values?" because values lead back to domains of life, which were ruled out on
  2026-10-28. Something he cares about that goes on is a thing he names or a
  habit thread. A thread's why stays a sentence on that thread.
- **The new chat carries insights** (2026-11-17). Home shows the one or two
  notes that matter now; the Threads door keeps every note on what it is about.
- **Adding to a thread is manual or automatic** (2026-11-17). He asked for "a
  'magnet off' style of primitive to be and act more as a 'folder' to which you
  can group chats and pages manually", "less about auto thread resolution",
  answered "Yes, add it" to manual as the default, and then put it in one line:
  "its more 'manual or auto' for adding nodes, thats really what the 'folder vs
  auto thread' is". Each thread has one setting, Adding:
  - **Manual** (the default): only what the owner adds becomes a node: chats,
    pages, files, records and tasks. Your server neither adds to the thread nor
    asks about it.
  - **Automatic**: your server also adds records and tasks it is sure belong,
    and asks about the ones it is not sure of as filing questions.
- **Task homes, proposals and notes** (2026-11-17). He took my three picks
  ("Yes, use your picks"):
  - A task names its home with one column per kind of parent (`thread_id`,
    `person_id`, `place_id`, `org_id`, `thing_id`), so a foreign key keeps a
    deleted subject from leaving a broken home.
  - Home and thread proposals are attention items, so a proposal leaves on
    its own when the owner files the task.
  - Notes on tasks and threads are attention items with a subject, so home
    already reads them.
- **Build and break: the old project names go** (2026-11-17). "rm old
  cruft/buildnbreak. dont wory about migrating projects", "rm old api projects
  routes and things. feel free to rename schema. rename messages conversation
  from thread." So nothing keeps the project names alive for older clients: the
  `/api/projects` routes, the `project_id` and `projectId` JSON fields, the
  `project` trash kind and the `/project/` urls all become thread names, and a
  message or email conversation is a conversation (`thread_id` on
  `data_communication_message` and `data_communication_email` becomes
  `conversation_id`).

Decided on 2026-11-26 and 11-27 for the thread page and the sidebar (more in [Decisions for the thread page and sidebar](#decisions-for-the-thread-page-and-sidebar)). The
quotes are the owner's; where he answered a question by picking an option,
the question is given.

- **The sidebar is thread first.** "I think the sidebar needs to be 'more
  thread first' for this to work, so you can use the sidebar to drag n drop
  things in and out of ... Otherwise it's hard to 'move files and folders
  around' and deterministically organize materials."
- **It lists every active thread.** Asked whether the sidebar shows the
  threads you add or every thread, he picked "Every thread", then narrowed it:
  "yes every active thread". Background threads stay out, as the thread-agent
  plan says.
- **A finished thread leaves the sidebar** ("Yes, it leaves").
- **Pinned goes away** ("Pinned goes away"). Something you want one click away
  goes in a thread.
- **No nesting** ("No nesting"). An item can still sit in several threads.
- **Chat is only a split.** "the right side chat ... should only really exist
  as a split screen page." The thread page holds no chat column, and there is
  no "Answers from" control ("We can remove the answers from dropdown").
- **The materials list is called Folder.** "call 'sources' folder maybe? and
  no notes." A note is a page in the Folder.
- **Asking is a chat button.** "ask about ai consciousness should be a chat
  icon button for 'open side chat to talk about this'."
- **The page is a folder (2026-11-28).** The page first had a Status block, a
  state pill and two tabs, Folder and Timeline, and was built that way. He then
  took it apart: "rm the bar chart for this week it doesnt look right. then
  status just remove it completely. sits under doesnt mean anythign to me,
  link instead? ... rm started-- just noise." and "rm this week, move answers
  from and suggestions into ⋯". After boards that treated the thread as a page
  you build from blocks, he said "hm maybe actually a page is more of a
  folder. lets rm the page is a notion builder". So the page has no Status
  block, no tabs, no Timeline, no week bars, no start date and no "Sits
  under". The state is a word on the line under the description.
- **A thread can have a cover.** "similar to pages, this should have a cover
  image maybe?", then "try full e2e cover at top that doesnt have padding".
- **The page is "The whole page, icons view" with the property rows.** Shown
  the built page, he pointed at the board with labeled rows ("this one"),
  then: "exactly like this one but w the property headers: The whole page,
  icons view". So Description, State and Links are labeled rows, the bar sits
  above Tasks, and Tasks and Folder are two groups.
- **Icons look like a desktop's.** "instead for the folder as it being a4
  pages, make them file type views just like a normal desktop of an inner
  folder or a file or a doc or a page etc". The sheets of first words went.
- **Drag to reorder everywhere.** "drag n drop to reorder for the
  files/folders in the thread".
- **Archived, never Dropped.** "instead of 'dropped' can we have 'archived'
  for thread status". The state value is `archived` (migration 0115).
- **Answers from sits lower and shows its number.** "'ansewrs from' needs to
  be lower in the settings in the ... and then be more technical, maybe with
  0 - 100 slider w number?", and "rm 'rename' from the optinos".
- **The Folder has three views and find, with no lines between rows.** Of the
  five Folder boards: "love 3, 4, 5, rm the hr lines between items though".
  Board 3 is icons, 4 is the list with the item beside it, 5 is find. Board 1,
  one list grouped by kind, is the default view.
- **The page is one table, tasks first (2026-11-28).** This replaces the
  labeled rows, the bar and the two groups above. After a pass that asked
  what the page was for: "it's really just one global table, that can be
  filtered/arranged/searched/viewed as icons or lines or desktop-like icons
  or other views as needed. tasks auto align to top of the materials." Then:
  "Love the UX pass, space to peak, paste anything cmd v anywhere on the
  page. the arrang eand show view options. compact one table tasks first ...
  this is the default now lets perfect it." Chat moved beside Add: "just next
  to plus add in the top right have a chat about this thread that opens a new
  chat side by side". The server line's actions are pills: "use this, pills
  as buttons, not the other ones. this is the action". The page then felt "a
  little busy. Maybe the circles for the tasks are a little bit big. And then
  should the insights go underneath the tasks?", and he confirmed the calmer
  board: "Yes, V1b". So the task ring is small, the server's line sits under
  the tasks with one quiet pill, rows carry no dates in your order, and the
  description is one line.
- **Every open task shows above the Folder, under Tasks.** "instead of 'next'
  call it 'tasks' and then yes all in tasks."
- **No new tables for status or months.** "app_threads should have status and
  months in it? ... just simplify the schema." Time in the app later added one
  small table (decision 11).
- **There is no goal object.** He asked "a theme might just be the same as a
  milestone/goal? something qualitative though", then: "yes, no 'goal' --
  that is just a thread". A race on a date and playing the piano for fun are
  both threads, with no kind field; the description says what done looks
  like.

## What the app has today

Checked against the working tree on 2026-11-17, after migration 0082
(`threads_cleanup_and_conversations`).

- `app_threads` (0080, from `app_projects`): `name`, `icon`, `accent_color`,
  `current_status` with `current_status_at`, `instructions`, `archived_at`,
  `outcome` (`finished` or `dropped`), `thing_id` (0078) and `is_backlog`
  (0083), false for Active. Threads are not listed or unlisted any more:
  the owner's order of threads says which matter less
  ([inbox-list-plan.md](inbox-list-plan.md)). The `is_listed` column (0096)
  is still in the table and no code reads it. `dirty_at` and `centroid` are
  in the table and unused.
- `app_thread_items`: an item is a `url` with a `role` (`library`, `pin`,
  `manuscript`) and `added_by` (`user` or `magnet`). Items arrive only by hand
  today: `add_thread_item` in `api/threads.rs` inserts them with role
  `library`. `app_threads.is_adding_automatic` (default false, so Manual) is in
  the schema, and no code reads it yet.
- Adding to a thread by hand already works under the old name. Dropping a
  recent row or a tab on a pinned project's row in the sidebar files it there
  (`HomePanel.svelte`, `fileIntoProject`); a tab's menu offers the projects
  (`projectMenuItems` in `utils/projectActions.ts`); a page has "Add to
  project…" (`PageToolbar.svelte`), and a chat has "Move to project".
- `app_tasks` (0083): one home at most among `thread_id`, `person_id`,
  `place_id`, `org_id` and `thing_id` (`app_tasks_one_home_check`), each a
  foreign key that clears when its subject is deleted. `app_task_links` holds
  what else a task is about, one target column per row, deleted with its
  target. `api/tasks.rs` takes and returns both (`also_about`), the task tools
  take them, and a thread's detail returns `tasks` and `tasks_also_about`. The
  web client's types do not have these fields yet. One
  `source_url`, `due_on`/`due_at`, recurrence (0078), `assignee`, and `status`
  (`open`, `active`, `done`, `dismissed`).
- Subjects: `wiki_people`, `wiki_places`, `wiki_orgs`, `wiki_things`.
- Server: `virtues-core/src/api/threads.rs` holds the thread functions, served
  at `/api/threads…` (`server/api/library.rs`) with `thread_id` and `threadId`
  JSON fields, the `thread` ref, trash and visit kinds, and `/thread/{id}`
  urls. Nothing answers at `/api/projects`. Tasks are `server/api/tasks.rs`.
- Messages and emails carry `conversation_id`, not `thread_id`, so "thread"
  means only the thing you follow.
- Web: the Threads page is `ThreadsView.svelte` at `/threads` (Active and
  Archived tabs, rows that take a drop; tasks and insights moved to the Inbox)
  and a thread's page is `ThreadView.svelte` at `/thread/{id}`
  (where it stands, server notes, the "Ask about…" field, tasks and tasks also
  about it, the thread as a line with filters, and a side column with status,
  Adding, the thing it sits under, who it is with, the week bars and what is
  up next).
- Sidebar: `HomePanel.svelte` shows the doors, then Pinned, then Recent. A
  thread appears only if pinned, and a pinned thread takes dropped rows. The
  sidebar does not scroll; Recent gets the room left (`HomePanel.svelte:294`).
  Pins are `pinsStore` (`stores/pins.svelte.ts`, about 18 importers), and
  drags go through `stores/dndManager.svelte.ts`. The phone drawer shows the
  three threads used last and "All threads" (`MobileDrawer.svelte:133`).
- Chat scope: every chat is `'open'` (`ChatView.svelte:1202`), the whole
  record with the thread's items up-weighted. Grounding in the thread's items
  only (`ScopeMode::Exclusive`, `search/query.rs`) exists in the retriever and
  nothing turns it on. `resolve_project_scope` (`search/query.rs:611`) reads
  only `role = 'library'` items and skips external links, so a link in a
  thread is never searched. A chat reply cannot be saved into a thread. `/tasks`
  opens the door's Tasks view. `projectStore`, `projectActions`,
  `ProjectGlyph` and the `Project*` types keep their names until the files
  that import them are free of other sessions' work (a dated TODO in
  `tabs/registry.ts`). The owner said on 2026-11-16
  that this page "needs a HUGE overhaul", so this plan replaces it.
- Home: `HomeNotes.svelte` shows one note at a time, with its action, "Not
  now" and "Next". Notes come from `GET /api/attention` (conditions the server
  observes, which leave when the condition clears), unread chats, and the
  suggested question.
- Not built, and needed by parts of the design: a model that files records
  into threads, a voicemail collector, calendar write access
  ([google-write-access-plan.md](google-write-access-plan.md)), notifications
  that send ([reminders-plan.md](reminders-plan.md)), and reminders by place.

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
  by one closed question, which thread or none (decided 2026-10-28). The rest
  stay "Not in a thread", and the week chart shows that time as such.
- **New threads come from evidence.** When several homeless or subject-homed
  tasks gather, your server may propose a thread, built only from tasks and
  records the owner made or received, never from conversation topics alone.
  A suggestion once named a goal the owner did not have, built from topics in
  model-written day pages; this guard is for that failure class.
- **No virtues or vices.** Your server never names a value for the owner and
  never pins one on a single task.

## The design

From the final canvas. Sizes, grays, timings and corners come from
[design.md](../build/design.md)'s scale. All text uses the theme's two darkest
inks, which reach 7:1; marks that carry meaning reach 4.5:1 on the page and on
the desk tone.

### The Threads door

- **Views.** Overview, Tasks, Threads and Insights across the top. Filter and
  Display are icon buttons on the right. No view shows a count.
- **Overview.** "Tasks" with its next five and an "All tasks" link, then
  "Active threads" with the week. "New task" and "New thread" sit at the right
  of their headings.
- **Tasks.** Grouped as Today, Tomorrow, Later this week and No date. A row has
  a ring to finish it, the title, a navy dot when your server noticed
  something, a reminder (by time, or "When you get home"), the icons of what it
  is also about, the home's icon and name, and the due day.
- **Threads.** Active, Backlog and Finished as filters inside the view. Active
  shows the week; the others are rows with the thread's line and when it was
  last touched.
- **Insights.** Every note on a task, a thread, or records that are in no
  thread yet. One sentence, what it is about, when it matters, one action and
  "Not now". A note leaves once its moment has passed.
- **Preview column.** A full-height column on the right, in the desk tone,
  that follows hover and stays when the page scrolls. A row click pins it,
  arrow keys and J/K move it, Escape clears it, and a pager steps through
  items.
  - A thread shows its icon and name, where it stands (drafted by your server
    and corrected by the owner), any note, the thread as a line of records
    from the day it began to its last planned step, its properties (status,
    this week's time, started, next task, what is ahead, who it is with) and
    "Tasks here", which includes tasks that live elsewhere and are also about
    it.
  - A task shows why it exists, any note, the reminder choice, its home and
    what it is also about, the due day, the record it came from, and "Mark
    done", "Change date" and "Move".

### The week of threads

- One row per active thread, then habits, then "Not in a thread", each with
  the thread's chosen icon in its color (`icon` and `accent_color` exist).
- One dot is fifteen minutes. A solid dot is time spent. A ring is time ahead,
  from the calendar or a dated task. A gray dot is recorded time in no thread.
- Today has a dotted outline of round dots. Week arrows sit in the chart's
  top-left corner.
- No totals in the rows, because the dots show the amount.
- A quiet day stays blank. Habits show time, never days in a row.

### Adding to a thread

What exists today stays, renamed: drop a chat, page, tab or recent row on a
thread in the sidebar (every active thread is there once Pinned goes), or
choose "Add to thread…" from a tab's, chat's or page's menu and pick the
thread. The thread page adds a third way: anything dropped on the page joins
its Folder, as does a drop on the row of a thread on the Threads page.
Each follows design.md's drag rules: only a place that takes the drop lights,
and a drop that worked stays where it landed.

### The detail pages

Each opens from a row and has the same frame: the path ("Threads / Chapter
four"), the main column, and a side column of properties.

- **A thread's page.** Replaced on 2026-11-27; see
  [The thread page and sidebar](#the-thread-page-and-sidebar-2026-11-27).
- **A task's page.** Its ring and title, why it exists in one sentence, any
  note, "Where it came from" (the source record, with a voicemail's player and
  transcript), the owner's notes, and its history from `app_task_events`, each
  line signed by who did it. The side column holds the home with Move, what it
  is also about with Add, due, repeats, who it is for, and the reminder.
- **An insight's page.** What it is about, the sentence as its title, when it
  leaves, and its actions. "Why your server raised it" states the rule in one
  line and draws the evidence, such as the two overlapping calendar entries on
  an afternoon's timeline. Then what acting changes, its history, and in the
  side column how it was found ("a rule that compares your calendar entries; a
  model wrote the sentence") and "Fewer like this".

### Home

The notes line keeps today's behaviour (one note at a time, its action, "Not
now", "Next") and gains two things: a row of its own under the message box,
since an insight sentence is too long for the tiles' header line, and a link
back to what the note is about, with that thread's or subject's icon.

## The thread page and sidebar (2026-11-27)

A thread works like a folder you can ask questions of: it holds materials and
chats, and a chat beside it answers from them. The same page serves a research
folder, a race on a date, and playing the piano again for fun. What differs is what each thread holds, never a kind you
pick.

### The thread page

Built on wave. The owner confirmed the design on 2026-11-28 ("Yes, V1b",
then "Build it"): a compact page that is one table with tasks first. One
column, top to bottom:

1. **Page bar.** The path ("Threads › AI consciousness"), and the width
   button. A thread's page is at the medium width unless you change it
   ("threads medium width default", 2026-11-28).
2. **Cover.** Optional, from the same picker a page uses (`cover_url`). It
   runs edge to edge and stays short (96 to 120px), so the list starts high
   on the page. With a cover the tile overlaps its bottom edge; without one
   the tile stands beside the name.
3. **Header** (`ThreadHeader`). The tile is paper with its glyph in the
   thread's color (a click opens the icon and color picker). Then the name,
   edited in place, with four controls beside it:
   - **View**: Show as (Lines, Icons), Arrange (Your order, Most recent
     first, By kind), Show (Everything, Tasks, Pages, Files, Links, Chats),
     Finished tasks, and Find in this thread. Show as, Arrange and Finished
     tasks are remembered in the browser for every thread
     (`threadViewPrefs`); Show starts at Everything each time.
   - **Add**: Task, Page, Chat, Upload files, and "A link, or something you
     already have".
   - **Chat** opens a new chat in this thread in the other pane
     (`newChatInProject(detail, { beside: true })`).
   - **Settings** (⋯), in order: Add cover or Change cover and Remove cover,
     Icon and color, Answers from (a slider from 0 to 100 with its number and
     a line that says what search does there, decision 4), Suggestions and
     insights, then Finish, Archive and Delete thread. There is no Rename. The menu leaves out what the server
     is too old to keep (a cover needs API 7, the two settings API 6).

   Under the name: the description on one line, which opens to edit when
   pressed. It is also what every chat in the thread follows
   (`instructions`). Then one quiet line: the thread's target when it has
   one, and the people, places and organizations its items link (decision
   3); a name opens that page beside the thread. The line is there before
   either is set ("the links & due date should be underneath description
   even in null", 2026-11-28): it then reads "Set a target" and "Link a
   person or place", each a quiet button. The first opens "Aim for" and
   needs API 8; the second opens the picker for a person, place or
   organization. Once the thread links someone, a small plus after the
   names opens the same picker to link another. An ended thread shows none
   of these.

   The **target** is a day, a week, a month or a season: "By Apr 18, 2027",
   "Week of Apr 12", "April 2027", "Spring 2027". Pressing it opens "Aim
   for": a date, the four spans that date sits in, and No target. The server
   stores the span's first day (`target_on`) and which span it is
   (`target_span`); the app names it, and names a season by the hemisphere
   of the browser's time zone. A target is shown as written whether or not
   it has passed: no countdown, no red, no late state. The page shows no state row: state is changed in
   Settings. An ended thread shows "You finished this thread on {date}.
   Reopen it to add more." with Reopen, and the page is read-only until then.
4. **The table** (`ThreadList`), with no headings and no lines between rows:
   - **Tasks first.** Every open task in the thread, homed here or linked
     from another thread, with a small ring and its date at the right. A
     passed date is a muted date, never red. Finished tasks are left out
     until View asks for them.
   - **A line from your server**, when `api/notes.rs` has a note about the
     thread: a mark, the sentence, and its actions as pills (the note's own
     action, "Why?", and "Not now" when pointed at). It sits under the tasks.
   - **What your server suggests** for the thread, from the morning pass
     (`api::suggestions`), sits where it would land. A task it would add is
     a row under the tasks with the task's name, its day and "Add task".
     Filing a record or archiving the thread is a line with the other lines
     from your server, with "Add to thread" or "Archive". Each has "Why?",
     which opens its sentence and the records it rests on, and "Not now",
     which sets it aside for good. Nothing changes until you accept.
   - **Everything else**: pages, files, links, chats, events and messages.
     The people, places and organizations a thread links are not rows
     ("Yes, line only", 2026-11-28): the line under the description names
     them. A name opens its page, and its menu removes the link when the
     thread holds it directly. Past eight names the line ends "and N more".
     Chats come from `app_chats.thread_id` and the rest from
     `app_thread_items`. A row is the kind's icon, the title in the serif and
     a quiet word when there is one ("Your draft", "Reading…"). Dates show
     only under Most recent first.

How the table behaves:

- **Icons**: tasks stay lines, and everything else becomes what it would be
  in a folder on a desktop. A page or a file is a sheet with a folded corner;
  a file carries its type (PDF, DOCX); a picture shows itself; a link, chat,
  event, message, person or place is a tile with its kind's glyph.
- **Moving a row**, by drag or by Alt and an arrow, shows the new order at
  once, before the server answers, and the row and the ones it passes glide
  to their places (160 to 320ms by distance), in lines and in icons. Focus
  stays on the moved row. If the save fails, the old order comes back.
- **While you drag**, the rows part to show where the row would land: a row
  gives way once the pointer is past its middle. Nothing is saved until you
  let go. Taking the row out of the list, or cancelling, puts the list back.
  There is no drop line.
- **Your order** is `app_thread_items.sort_order`: a new item arrives at the
  top, and a thing you drag, or move with Alt and an arrow key, stays where
  you put it. By kind groups rows under small labels and the order holds
  inside each kind. Most recent first has no order to keep.
- **Space** peeks at the row you point at or have focused: its first words
  on a sheet over the page, from `GET /api/threads/:id/previews`. Up and
  Down move, Return opens, Space or Esc closes.
- **Find** (`/`, or View): narrows the tasks and the rows as you type, by
  name and by first words, marks the match, and ends with "Search everything
  for …", which opens the app's search. Esc clears it.
- **Paste** anywhere on the page while not typing: files are uploaded, a web
  address becomes a link, and other text becomes a page named by its first
  line.
- A drop anywhere on the page adds what was dropped, files included ("Drop
  to add it to {thread}").
- Right-click a row: Open, Peek, Mark as your draft or Use as a source, Also
  add to, Move to, and Remove from thread. Remove, Move and state changes
  each get an Undo toast.

Drawn on the canvas and not built:

- A suggestion about a task you already have, as a pill on its row ("Move
  to Saturday"). The pass suggests adding a task, filing a record or
  archiving a thread; it has no kind about an existing task.
- Selecting several rows, with "Chat about these".
- A sheet that lists the keys.
- A switch for which fields the header shows, and the tile taking its color
  from the cover.
- Tasks placed among the other rows in Your order. Tasks and items keep
  separate orders today.

Share waits for a preview of exactly what would leave the server
([publishing-plan.md](publishing-plan.md)).

`current_status`, its author and refs stay on `app_threads` and the page
does not show them. Whether the morning pass still writes a status, and where
it would show, is open (slice 14).

Two things were removed on 2026-11-28, both the owner's calls:

- **The monthly paragraphs** ("rm monthly paragraphs? not sure why/when we
  added that"). They came from his own line of 2026-11-26, "app_threads
  should have status and months in it?", and nothing ever wrote or showed
  one. Migration 0118 drops `months`.
- **Background threads, for now** ("rm background threads for now"). No page
  offers the state, the server reads a request for it as active
  (`open_state`), and migration 0118 makes every background thread active so
  none is hidden. The check on `state` still allows `background`, so it can
  come back without a migration. A thread is active, finished or archived.

### The sidebar

- **Recent starts folded** ("recents should be closed default on sidebar",
  2026-11-28), so the sidebar opens on your threads. Opening it is
  remembered, as every group's fold is.
- **A thread's rows fold open and shut** on the same timing as the groups
  (`.fold`), one thread at a time.
- **Doors, then Threads, then Recent.** Pinned goes. The Threads section lists
  every active thread in your order (`sort_order`): drag to reorder, or
  Alt+Up and Alt+Down. + makes a new thread.
- **A thread opens into its contents.** The chevron is its own button with
  `aria-expanded`; one thread is open at a time. Under it, the thread's Folder
  rows, newest first, with "Show all" past a handful.
- **Drag in and out.** Dropping a chat, page, tab or recent row on a thread
  moves it there; with Option it is added and stays where it was ("Also add
  to {thread}"). A chat is the exception: it lives in one thread
  (`app_chats.thread_id`, and `fileIntoProject` moves it), so a chat always
  moves (decision 9). A drop between rows shows the line; a thread row
  that takes the drop is tinted. Files from Finder are uploaded into the thread. The
  menus' "Also add to" and "Move to" do the same without a drag.
- **Leaving.** A finished, archived or background thread leaves the section.
  The Threads page lists all of them (Active, Background and Archived, per the
  thread-agent plan).
- The Threads section scrolls on its own, so Recent keeps its room.

### Chat beside the thread

- A chat opened from a thread carries its `thread_id`, so the description
  steers it and the thread's items are up-weighted, as today.
- **Save to folder** under a reply makes a page from it in the thread
  (`role = 'library'`).
- **Links in the Folder are searched.** `resolve_project_scope` skips external
  links today. Adding a link saves it as a bookmark, which the indexer
  already reads, so "answer from the papers" includes the ones saved as links.
- **Answers from** (⋯) sets how far a thread's chat reaches, from only this
  thread to everything, with everything-weighted as the default (decision 4).

### The schema

One new table, `app_thread_time` (decision 11). `app_threads` changes:

| Column | Change |
|---|---|
| `state` | new: `active`, `background`, `finished`, `archived` (Backlog folds into Background; `dropped` until migration 0115). Replaces `is_backlog`, `outcome` and the open-or-ended meaning of `archived_at`. |
| `archived_at` | kept: when an ended thread ended, in step with `state` by a check |
| `current_status`, `current_status_at` | kept |
| `current_status_by` | new: `you` or `server` |
| `current_status_refs` | new: what the status cites |
| `months` | added in migration 0113 and dropped in 0118: nothing wrote or showed a month's paragraph |
| `is_suggesting` | new: Suggestions and insights On / Off, default on |
| `answers_from` | new: 0 (only this thread) to 1 (everything, no boost), default 0.5 (everything, thread weighted) |
| `last_looked_at` | new: when the morning pass last read the thread |
| `is_listed` | dropped; nothing reads it |

`current_status_by`, `is_suggesting` and `last_looked_at` are the columns the
thread-agent plan's slice 1 asks for; slice 8 added them, so that slice uses
them. That plan's `is_background` column is the `background` value of `state`
instead. `target_on` and `target_span` came with the target (migration
0117, API 8). Renames were dropped while slice 8 was built: renaming `archived_at` and
`current_status` meant editing files other sessions had open, and the names
do no harm. Status keeps no history: a new status overwrites the old one, and
months carry the past. `cover_url` came with the folder page (migration 0114).

`app_thread_time`: `thread_id`, `device_id`, `started_at`, `ended_at`, one row
per span the app sends. `api/thread_week.rs` merges overlapping spans per
thread and adds them to the day's minutes done.

## Slices

Migration numbers are claimed with `make migration NAME=…` when a slice
starts. Read `.claude/rules/migrations.md` first.

1. **Homes in the schema.** Built in 0083: the three new home columns, the
   one-home check, `app_task_links` with one foreign key per kind of target,
   and `app_threads.is_backlog`. 0082 renamed `auto_add_materials` to
   `is_adding_automatic` and the message and email `thread_id` to
   `conversation_id`.
2. **Homes in the API.** Built on the server: tasks take and return their
   home and `also_about`, a new home replaces the old one, the list filters by
   each kind of home, and a thread's detail returns its own open tasks and the
   ones also about it. Threads return and take `is_backlog` and
   `is_adding_automatic`. The `/api/threads` rename is done, with no alias.
   Left for slice 3: the web client's types and a person, place, org or
   thing page showing its tasks.
3. **The Threads door.** Parts 1 and 2 are built: the door with its Tasks
   and Threads views, the preview column, the thread page, and the task page
   at `/task/{id}`. A task row names its home and shows the icons of what it
   is also about, grouped Today, Tomorrow, Later this week, Later and No
   date; a past day stays under Today and is never marked late. Its home
   moves to a thread, thing, person, place or organization, and "Also about"
   takes threads and subjects. New task is a dialog (title, notes, home,
   due, who it is for, also about) from every place that adds one, and the
   door's Tasks view previews a task in the preview column; the inline add
   row and the row that opened in place are gone. Left: person, place and organization pages
   listing their tasks (those pages held other sessions' uncommitted work on
   2026-11-17), the Overview with the week once slice 4 exists, and Insights
   after slice 6.
   The menus already say "Add to thread…" and "Move to thread", and
   Materials and thread rows take a drop.
4. **The week.** Built: `GET /api/threads/week` (`api/thread_week.rs`) and
   the door's Overview (the next five tasks, then the active threads as dots)
   and the Threads view's Active filter. A task is one dot; spans of twelve
   hours or more are left out. Habits are not in it yet.
   One endpoint returns, per thread and per day, minutes done and
   minutes ahead, plus the day's time in no thread. The first version counts
   only what can be counted without a model: calendar events and dated tasks
   placed in a thread by the owner, and records with a duration added to a
   thread by hand. Filed records join when filing exists.
5. **Home proposals.** For a task with no home, your server proposes one. For a
   cluster of tasks under one subject, it proposes a thread with "Make it a
   thread". Both follow the evidence rule above.
6. **Notes on tasks and threads.** Built (`api/notes.rs`, migration 0084):
   two rules, a clash between calendar events filed in different threads in
   the coming week, and a task in a thread due within three days with no
   calendar time set aside for that thread before then. Notes are worked out
   on each read, so they leave once their condition clears; "Not now" is
   kept per condition. They show in the door's Insights view, in a thread's
   or task's preview, as a mark on their rows, and on home's notes line. The
   sentence is fixed wording; a model writing it is still to do.
   An insight's page is built (`InsightView.svelte`, `GET /api/notes/:key`):
   what it is about, the sentence, when it leaves, its action and "Not now",
   then "Why your server raised it" with the rule in one line and the
   evidence (the overlapping entries on a timeline, or the days up to a due
   date with nothing set aside), and how it was found in the side column.
   "Why this?" in the door's previews opens it. It also says what would
   clear the note (the calendar is read-only, so a clash names the change
   for the owner to make), its history from `app_note_events`, and "Fewer
   like this", which mutes that kind of note for its threads
   (`app_note_mutes`, migration 0086).
   The first rule needs no model to find: a
   clash between two calendar entries in different threads, or a dated task
   with no time set aside before its date. A model writes the sentence only.
   Notes reach the Insights view, the item's preview and the home notes line,
   and leave when their condition clears.
7. **Later, each behind its own plan.** Reminders by time and by arriving home
   (reminders-plan, and iOS region monitoring); moving one occurrence of a
   recurring event (google-write-access-plan); the voicemail collector; filing
   records into threads by the closed question.

The thread page and sidebar of 2026-11-27, in build order (slices 8 to 16). Each slice ends
with `cargo check --workspace`, `cargo test -p virtues --lib` where the server
changed, and `cd apps/web && pnpm check`.

8. **The columns.** Built on wave in migration 0113: `state` (filled from the
   old columns), the status, months, `answers_from`, `is_suggesting` and
   `last_looked_at` columns, `app_thread_time`, and the old columns dropped.
   `api/threads.rs` reads and writes `state`; the state pill's PUT ends and
   reopens a thread. The server still sends `outcome` and `is_backlog`, worked
   out from `state`, and still takes `is_backlog`, so an older app keeps
   working (the API only grows); `API_VERSION` is 6. The web reads state
   through `threadState`, which falls back for a box below 6, so
   `MIN_BOX_API` stays. Not yet moved: `InboxView.svelte`, which another
   session had open. The original slice text follows. One migration: `state` with its check, filled from
   `is_backlog`, `outcome` and `archived_at`; `ended_at`; `status` and
   `status_at`; `status_by` (existing statuses are `you`); `status_refs`;
   `months` (empty); `is_suggesting` (true); `last_looked_at`; drop
   `is_backlog`, `outcome` and `is_listed`. Sweep every query and the JSON
   fields in `api/threads.rs`, `api/thread_week.rs` (its `archived_at IS NULL
   AND NOT is_backlog` becomes `state = 'active'`), `api/notes.rs`, the tools,
   the web types and stores. Raise `API_VERSION` (`crate::api_version`) and
   the app's `MIN_BOX_API` (`boxApi.ts`) together, because an app that reads
   `state` cannot read a server that only has `is_backlog` and `outcome`. Do
   the sweep in one commit while those files have no other session's edits.
9. **The thread page.** Built on wave with slices 10 and 11 (bbc991ce1), then
   replaced by the folder page in slice 17. As first built: rebuild `ThreadView.svelte` and `ThreadHeader.svelte`
   to the page above: the side column goes; the state pill; the link pills; Status with who
   wrote it and chips; notes; Tasks with every open task; the two tabs with
   their semantics; the ⋯ menu; the Chat button; the ended state. The line
   and its filters go, and the page stops using `ThreadUpNext` (its planned
   items move to Coming up; `ThreadPreview.svelte` still uses it).
10. **The Folder.** Built (bbc991ce1); slice 17 added its views and find. The merged list of chats and items in your order (drag to
    reorder, new items on top), row kinds and dates, the reading notes, the row menu with Also add to and Move to, the
    add picker with Upload files, and Undo on Remove, Move and state changes.
11. **The Timeline.** Built (bbc991ce1) and removed in slice 17. The week bars moved in, with their legend and day
    descriptions; Coming up; months of moments from existing dates; the
    paragraph read from `months` when there is one.
12. **The sidebar.** Built (76df0f415, and 881ef35eb removed pins from the
    web app; the server's pin routes wait in `api/pins.rs` with a dated TODO,
    because the routes file was open in another session). The Threads section in `HomePanel.svelte`: active threads
    in order, reorder by drag and Alt+arrows, one open at a time, Folder rows
    under it, drops that move and Option-drops that add, Finder files, and a
    section that scrolls. Recent keeps only chats in no thread. Remove Pinned: `pinsStore`, the pin actions, the
    Pin items in `getKeepMenuItems` and the tab menu, and the Pinned group.
    Pins are shortcuts, so they go with no migration (decision 5).
13. **Chat beside.** Built (d13a0cb12). Save to folder on replies, which makes a page that keeps
    the reply's citations as refs. Links in a thread made searchable by the
    path bookmarks already take: adding a link saves it as a bookmark
    (`data_content_bookmark`, which the indexer already reads), and
    `resolve_project_scope` maps the link item to that record, so there is no
    second fetcher. Then "Answers from": the slider in ⋯, `answers_from` read
    where a chat builds its `SearchOptions`, the left end as
    `ScopeMode::Exclusive`, the middle as today's boost, the right end as no
    boost.
14. **Writing.** Open since slice 17: the page does not show a thread's
    status, so the owner has to say whether the morning pass still writes
    one and where it would show. The pass can write `current_status` with
    `current_status_by = 'server'` and its refs, and only the Threads door's
    list shows it. The monthly paragraphs that were also planned here were
    removed on 2026-11-28 (migration 0118).
15. **Time in the app.** Built (d13a0cb12). The route is with the task
    routes for now (dated TODO) because the thread routes file was open in
    another session. The tab shell reports which thread the focused tab
    belongs to; a small tracker in the web app opens a span on focus with
    recent input, closes it after two minutes without input, on blur or on
    hiding, and posts spans in batches (and on close with `sendBeacon`). The
    server stores them in `app_thread_time` and `thread_week.rs` adds them.
16. **The phone.** Built (507804bd1). The thread page at phone width (the canvas's phone board):
    44px targets, the Chat button in the top bar, Tasks, then the tabs. The
    drawer lists the same active threads as the sidebar (decision 7).
17. **The folder page.** Built (e067a5c42), from the owner's decisions of
    2026-11-28 under "Decided". `cover_url` (migration 0114) and the previews
    route on the server, API version 7; `ThreadHeader` and `ThreadFolder`
    rewritten; `ThreadStatus` and `ThreadTimeline` deleted. Checked on a
    scratch server with invented data at desktop and phone widths.
18. **The owner's picks on the built page.** Built (2a9f8e0b1 and the commit
    after it): the labeled rows, the bar above two groups, desktop icons,
    reorder by drag in every view, `archived` in place of `dropped`
    (migration 0115; `outcome` and the archive route keep `dropped` for
    older apps), and the ⋯ menu reordered with Answers from as 0 to 100.
19. **One table, tasks first.** Built, from the design the owner confirmed
    on 2026-11-28. `ThreadHeader` rewritten (the four controls beside the
    name, one-line description, no state or link rows), `ThreadList` in place
    of `ThreadFolder` (one table, the server's line with pills, lines or
    icons, three arrangements, Space to peek, find), paste anywhere, a
    shorter cover, and `TaskList` takes `finished`. No server change. Checked
    on a scratch server with invented data at desktop and phone widths.
20. **The target.** Built. `target_on` and `target_span` on `app_threads`
    (migration 0117), `PUT /api/threads/:id` takes both, API version 8;
    `$lib/threads/target` names and offers the spans; the header shows the
    target and opens "Aim for". The morning pass reads it: the pack carries
    "Target, set by the owner: …" in the words `target_words` gives, and the
    pass's prompt says to use it to judge what matters now and never to
    count down to it or call it missed. A chat in the thread reads it too:
    `build_project_context` in `api/chat.rs` writes `<target>` in the
    thread's block, and the block's preamble gives the same rule.
21. **The Inbox shows the thread's page.** Built ("thread view in inbox
    should be this new view", 2026-11-28). `ThreadPage` holds the page's
    body; `ThreadView` is the tab around it and `ThreadPreview` puts it
    beside the Inbox's list, with previous, next and Open in its header
    after View, Add and settings. There it takes no keys and no paste, and leaves out Chat, since the Inbox has
    its own field for asking about the thread. The old preview's parts
    (its head, one-line note, Up next, week bars) are deleted.
22. **Suggestions on the thread page.** Built ("fix so that a suggestion
    reaching a task row", 2026-11-28). `ThreadPage` reads the suggestions
    store the Inbox uses and `ThreadList` draws each one for this thread.
    Accepting a task reloads the tasks; filing reloads the thread.
23. **The morning pass and suggestions run in committed code.** The pass
    (`thread_pass`) and the suggestions API were committed as files with
    nothing connecting them. The connections are now committed too: the two
    module declarations, the start at boot, the suggestions routes, the
    pass's tool list and its two write tools (`set_thread_status`,
    `make_suggestion`) in the executor, the tool registry, the tool id list
    and the app's tool names. No pass has been run against a model on a
    real server.

Then a run on a copy of a real server's snapshot before the pull request.

## Decisions for the thread page and sidebar

The owner answered the open list on 2026-11-27. His words are quoted.

1. **Backlog folds into Background** ("fold it in"). Background itself is
   out of the app since 2026-11-28 (see "The thread page"). `state` has four values,
   `active`, `background`, `finished`, `archived` (named `dropped` until
   2026-11-28), and the State row four choices.
   This also settles the thread-agent plan's decision 15.
2. **The sidebar lists every active thread** ("yes every active thread").
3. **Who and what the thread links to shows as pills** ("we have links as such
   right? maybe just as links as a pill thing? add it to the design"). A row of
   pills under the description, one per person, place or organization the
   thread's items link, from the thread's graph as today. A pill opens that
   page beside the thread.
4. **A thread's chat answers from everything, with the thread weighted, and
   each thread can change that** ("everything with them up weigthed default,
   and the in settings for each thread you can have a slider with it from only
   tread items to everything (weight basically in the middle etc)"). In ⋯,
   "Answers from" opens a slider: Only this thread at the left, Everything at
   the right, and the middle (the default) is everything with the thread's
   items weighted, which is today's `ScopeMode::Weighted` with
   `PROJECT_BOOST = 1.0` (`search/query.rs:93`). The left end is
   `ScopeMode::Exclusive`; the right end is no boost; between, the boost
   scales. Stored as `answers_from` on the thread.
5. **Pinned goes, with no migration** ("no more pinned, no migration").
6. **There is no goal object** ("yes, no 'goal' -- that is just a thread"). A
   race on a date and playing the piano for fun are both threads; the
   description says what done looks like.
7. **The phone drawer lists the same threads as the sidebar** ("yes").
8. **Recent shows only chats in no thread** ("recents only shows chats in no
   thread").
9. **A chat lives in one thread** ("keep one"). Option-drag adds pages, files,
   links and records; a chat always moves.
10. **A chat is dated by the day it started** ("the day it started"). The
    Folder dates a chat row that way.

11. **Time in the app counts toward a thread's week** (he asked "i think it
    should right? make 'active tab time' but man that coudl be hard to really
    get?", then answered "Yes, count it" to "Count active tab time toward a
    thread's week, with one small table?"). The app counts a span while a tab
    that belongs to the thread (its page, or a chat or page in it) is the
    focused tab, the window has focus, and there was a key, click or scroll in
    the last two minutes. Two panes count once. Each device sends its spans to
    `app_thread_time`, and the week adds them as time spent. Known gaps:
    reading with no input stops the clock after two minutes, two devices at
    once can overlap (the server merges overlapping spans per thread), and a
    phone in the background sends nothing.

12. **The Folder keeps your order, without saying so** (he asked "your order
    is and should be kept but not explicit right?"). There is no sort control
    and no "Your order" label. A new item arrives at the top; a row you drag
    stays where you put it. `app_thread_items.sort_order` holds it: inserts
    already append (`add_thread_item` in `api/threads.rs`), the Folder shows
    the highest first, and a drag rewrites the order. Filing a chat already
    writes its `/chat/` row beside `app_chats.thread_id`; a chat started inside
    a thread must write one too, so every chat has a place in the order.

13. **Description and instructions stay one field** ("Yes, one field", to
    "Keep description and instructions as one field?"). `instructions` is what
    the thread is for, shown under the title, and every chat in the thread
    follows it. Claude and ChatGPT projects split the two; this app does not.

All thirteen are settled.

## How to test

The owner's evals, in invented versions, each expressed with the design:

| Eval | How the design holds it |
|---|---|
| A voicemail asking for a call back | A task whose source is the voicemail, at home on the organization's page, also about a money thread when it mentions a balance. A note before the office closes. Needs the voicemail collector. |
| Shut the dog away before a repair visit | A task under the repair thread, also about the dog (a thing), with a reminder by time or on getting home. |
| Move one occurrence of a weekly evening | A task under the habit thread that holds the series. Its action moves this week only. Needs calendar write. |
| Call someone after a good call with a candidate | A task from the call, at home in a hiring thread, also about the person. |
| A clash between two calendar entries | A note on the thread with one action that moves one of them. |
| Loose records that agree | "Make it a thread" in Insights and in the preview of "Not in a thread". |

The six evals of 2026-11-13 still apply; the notes rules in slice 6 cover the
calendar clash and the dated task with no time, and the rest need the
collectors and filing listed in slice 7.

## What each persona gets

- **Narrative seeker:** a thread page that reads like a short list of their
  own writing in the serif, Space to read a thing's first words without
  leaving, pasted text kept as a page, and a chat beside the thread that
  answers from what the thread holds.
- **Quantified self:** the week in dots, and every task traced to the record
  it came from. The thread page carries no chart since 2026-11-28, and since
  the Inbox shows that page beside its list, the week bars that the old
  preview drew are gone with it.
- **Tech prosumer:** a sidebar to drag things into and out of, a thread page
  with view options, desktop icons, Space to peek, `/` to find and paste
  anywhere, chosen icons, and threads that form from the owner's own records.
- **Recovery:** no counts, no red, nothing overdue, time spent never set
  against time planned, gaps never narrated as failures, habits shown as time
  and never as days in a row, and no value pinned on anything by the server.
- **Data sovereign:** the table is exactly what the thread holds, each task names the
  record it came from, and each note is about something the owner can open.
  Nothing is marked as on or off the server, per CLAUDE.md.
