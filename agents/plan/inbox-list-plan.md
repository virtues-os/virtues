# Inbox: the List

**Status:** open. Slices 1 to 10 are built on `wave` and not committed.
Suggested tasks, the second half of slice 9, are left for their own plan.
Written 2026-11-25 against the code on `wave`.

**Removal planned 2026-11-29:** agent tasks are removed, and a prompt that starts itself becomes a skill with a trigger. The "With the assistant" section and shelf go with them; what goes is listed in [applet-removal-plan.md](applet-removal-plan.md#removing-agent-tasks).
This plan started with the List view only. On 2026-11-25 the owner asked for
Calendar, Map, Graph and Letter to be built in the app from the canvas boards;
what was built is under "The other views" at the end. Delete this plan when the List ships;
what survives is a record and a manual page.

The design is on a Claude Design canvas:
[Inbox views](https://claude.ai/artifact/22HZqnB3pFhkpFWLoSsoP1). Board "1.
List" is the copy to build from, and the page "New user" has the empty state.
Every name and task on the canvas is invented.

## What the Inbox is for

A person opens the Inbox with one unspoken question: **"What does my life
need from me right now, and am I okay?"** The first second on the screen
has to answer it, before any reading. The owner asked for this question to
be written here on 2026-11-25. Every design choice in this plan is checked
against it, and it moves to the Inbox's manual page and its record when
this plan is deleted.

People come to the Inbox at different times of day, in three moods, and the
same screen has to serve each (owner, same day: "the circadian effect of an
inbox throughout a person's day"):

- **Morning, planning.** "What's today?" They want the day laid out and
  to feel it is doable.
- **Midday, passing through.** "Anything new? Let me get this out of my
  head." They want what changed since they last looked, and a capture that
  takes two seconds.
- **Evening, closing.** "What did I get done? What can wait?" They want to
  finish things, push the rest to a better day, and leave with a clear head.

The owner answered the first round of questions on 2026-11-25. His answers
are under Decided, and the few that are left are at the end.

## Decided

Each item is the owner's call, with the date and his words where they matter.
Everything dated 2026-11-25 without a quote is a plain yes to the question as
asked.

- **The Inbox keeps five views** (2026-11-25): List, Calendar, Map, Graph and
  Letter. "Rm radar cards and the signal slider." And: "Remove the week view.
  That is the calendar view that we'll get to later."
- **One list component in every view** (2026-11-24, confirmed 2026-11-25).
  "In every single one of these views, it is very similar, but just
  categorically arranged differently." Then: "We'll use the same component
  for the items for all."
- **The arrangement is a menu behind one icon** (2026-11-24): "not them layed
  out but a dropdown icon to choose for these." The four arrangements are
  Time, Threads, People and Places. All four ship: "Keep people in places."
  Each view remembers its own arrangement, saved on your server.
- **Everything your server raises sits in one section at the top**
  (2026-11-25). "Let's put questions and insights into some sort of agent,
  system, or virtues header as such, maybe even above today, in order to have
  the systems inbox here as well for the things like insights, questions,
  occasion resolution, other resolution processes, and then even info about
  the server running low on RAM or storage or a source broke." Suggestions go
  there too: "Suggested tasks should be a part of that top level system or
  virtues folder in the inbox list, along with the insights and system
  messages and everything."
- **A row is one line and names its thread by color only** (2026-11-25):
  "Everything should be one line, not 2. So rows should only show the colored
  dot, which is okay for now."
- **A section shows eight rows until "Show all"** (2026-11-25). A day when
  your server has many problems is handled the same way: "we show 8 max
  anyway, but the user can also close the accordion of them". A folded
  section stays folded (`ui_preferences.inbox_folded`), and the page then
  opens on the first row that is drawn.
- **"With the assistant" goes** (2026-11-25): "Just remove it for now."
- **Significance belongs to threads** (2026-11-24). He did not want "two
  arbiters over the significance of a thing". Tasks "auto inherit the thread's
  significance and can show it", and there is no separate Significance
  arrangement: "why not just arrange in the threads filter the threads by
  significance". There is one order of threads everywhere.
- **A thread's header opens the thread, in every view** (2026-11-24 and
  2026-11-25). A thread wears its icon and its tasks wear a dot in its color:
  "threads get the large icon and the tasks/nodes get the color of the thread
  as a dot".
- **Order is set by dragging** (2026-11-25). For threads: "rm the grip, its
  just naturally draggable, the entire thing, or clickable". Tasks can be
  dragged into an order inside a thread as well.
- **Listed and unlisted go** (2026-11-25): "I don't know what listed and
  unlisted are. Just remove." This is the second tier of threads added on
  2026-11-20, the ones kept out of the sidebar. The owner's order of threads
  now says which matter less.
- **A task's length is called Time** (2026-11-25): "let's use time, not
  takes." You set it, and your server can fill it in: "The human does, but
  the server can estimate, and you can turn auto estimate on or off".
- **Reminders, more than one per thing** (2026-11-25). First: "remind me in
  an hour, remind me later, remind me tomorrow, and essentially just take it
  off of your plate so the user strives for a zero inbox methodology". Then:
  "remind me should be more of a reminders array. And it can be multiple
  things, not just one reminder". A task due before its reminder comes back
  when it is due.
- **The List opens on its first row** (2026-11-25), as it does now.
- **An empty state** (2026-11-25): "we should mockup an empty state".
- **Other sessions' uncommitted work in these files** (2026-11-25): "Just
  build over if needed."

## What the app has today

Read from the code on 2026-11-25.

**The page.** `InboxView.svelte` (about 1,000 lines) draws seven views: List,
Calendar, Radar, Cards, Graph, Map and Week. The view is in the route
(`?view=`). The page is always split: the list on the left, and a task, an
insight, a question or a thread on the right. The List opens on its first
row. J and K walk the rows, Enter opens the chosen one on its own page, and
Escape lets go. The list's width is kept in the browser.

**The List.** `InboxList.svelte` draws sections that `listSections` in
`inbox/items.ts` builds: Today, Questions, Insights, This week, Later, Your
server, and last a folded "With the assistant". A section shows eight rows
until "Show all". A row is a mark or a check, the title, the thread's icon
and name, and when it is for.

**Signal and noise.** `items.ts` gives each thing one of six levels from two
facts, the thread's tier (listed or unlisted) and how near its day is, and a
`noise` number from the level. `SignalSlider.svelte` cuts the list by that
number. A second control filters by kind: All, Tasks, Insights.

**Tasks on the server** (`app_tasks`, `api/tasks.rs`):

- `sort_order` exists and `PATCH /api/tasks/:id` writes it, one row at a time.
- There is no column for how long a task takes. `api/thread_week.rs` counts a
  task as 15 minutes for that reason.
- There is no column for hiding a task until a time.
- There is no suggested or proposed state. `origin` says who made the task
  and `source_url` says where from.
- A task has one home at most (thread, thing, person, place or organization)
  and any number of "also about" links.

**Threads on the server** (`app_threads`, `api/threads.rs`):

- `sort_order` and `is_listed` exist. `PUT /api/threads/:id` writes them one
  row at a time. There is no endpoint that takes a whole order.
- The thread page already has a Listed or Unlisted setting. Its Unlisted
  description mentions "Noise", which goes with the slider.

**What your server raises:**

- Notes (insights) are worked out on each read. "Not now" is kept for good
  per note, and "Fewer like this" mutes a kind.
- What your server needs (attention) is worked out on each read and cannot be
  dismissed. It leaves when its cause clears.
- Place questions are worked out on each read. "Later" asks again in seven
  days.
- Suggested threads have a table, `app_thread_suggestions`, with accept and
  dismiss routes. It is another session's uncommitted work as of 2026-11-25,
  and it only holds suggestions from Setup.

**Preferences.** `app_assistant_profile.ui_preferences` is one JSON value.
The web app merges a key into it with `updateUiPreferences`.
`bookmarks_view` is an example. There is no Inbox key.

**Helpers the build can reuse:** `parseDue` reads a typed date such as
"Friday at 9". The `contextMenu` store draws a right-click menu.
`PUT /api/pins/reorder` and `pinsStore.reorder` are the pattern for saving a
whole order at once. Toasts come from `svelte-sonner` (`toast.error`), which
can carry an Undo action.

**Other sessions' uncommitted work** in files this plan rewrites, as of
2026-11-25: `InboxList.svelte`, `InboxView.svelte`, `inbox/items.ts`,
`inbox/inbox.test.ts`, `TaskDetail.svelte` and `api/tasks.rs`. The owner said
to build over it.

## What a person does in the List

These are the stories the build is checked against.

1. **See what is mine.** I open the Inbox and the first thing I read is what
   needs me today, with the results the assistant left for me.
2. **Finish from the list.** I check a task off where it sits, and I can take
   that back.
3. **Read one thing.** I choose a row and its page opens beside the list. J
   and K move me through the rows.
4. **Look by thread.** I arrange by threads, in the order I gave them, and
   open a thread from its header.
5. **Say which threads matter most.** I drag a thread above another. Its
   tasks rise with it everywhere the list is ordered by significance.
6. **Put something off.** I ask to be reminded of a thing later. It leaves
   the list and comes back at that time.
7. **Answer my server.** I answer a question, set an insight aside, or say
   yes or no to a suggestion, each from its row's page.
8. **Start from nothing.** On a new server I see what the Inbox is for and
   the two ways to begin.

## The design in brief

**A row** is one line: a dot in its thread's color (a plain ring when it has
no thread), the title, and when it is for at the end. Hovering a task turns
the dot into the check. A row that is not a task wears its mark: an insight,
a question, a suggestion, or something your server needs. A result that waits
for you ends with a blue dot.

**"Virtues" is the first section in every arrangement.** It holds what your
server asks, noticed, suggests and needs: questions, insights, suggested
tasks and threads, and problems such as a source that stopped or a disk
filling up. The owner chose the name on 2026-11-25, after "I dont like
'your server'".

**A header** is a label (Virtues, Today, This week, Later, a person, a
place) or a thread. A label folds on a click. A thread's header shows its
icon and name, opens the thread on the right, and folds from a chevron that
shows on hover.

**The arrange icon** sits at the top right of the list and opens a menu:
Time, Threads, People, Places. Under Threads, threads come in the owner's
order and then "No thread". Outside the Time arrangement each row says when
it matters.

**Display** holds "Show reminded". The kinds filter goes with the slider,
since folding "Virtues" does the same job (question 4).

**The right side** is unchanged: the task page, the insight page, the
question page or the thread preview. A task's page gains Time, Reminders and
Significance.

## Slices

Each slice can ship on its own. Migration numbers are claimed with
`make migration NAME=…` when a slice starts.

1. **Removals.** Web only. Take Radar, Cards, Week, the signal slider and
   "With the assistant" out of `InboxView.svelte`. Delete
   `InboxRadar.svelte`, `InboxCards.svelte`, `SignalSlider.svelte` and
   whatever only they used. Graph draws in the radar's frame, so the frame
   stays until Graph is rebuilt. Built 2026-11-25, with the placement
   helpers only the radar used and their tests. `WeekChart.svelte` has no
   caller now; it stays until the Calendar plan says whether it is reused.
2. **The list component, the "Virtues" section and the Time arrangement.** Rewrite
   `InboxList.svelte` as the shared component: the one-line row, label
   headers that fold, the eight-row cap, the arrange icon and Display.
   Sections under Time are Virtues, Today, This week and Later.
   `listSections` builds them, and the six levels and the `noise` number in
   `items.ts` go. Rewrite `inbox.test.ts` for the new order. The arrangement
   is saved under one `ui_preferences` key, per view. Built 2026-11-25. All
   four arrangements group already, and a thread's heading opens the thread
   and folds, so slices 4 and 7 have less left: the two drags and the reorder
   endpoint, and a check of People and Places against real links. The Show
   filter and the faded marks it drove on Graph and Map are gone. Saving the
   arrangement was not checked against a real server.
3. **Listed and unlisted go.** Remove the setting from the thread page, the
   Passive filter and the unlisted shelf, the tier in `items.ts` and the
   filter in the sidebar's recents. Every thread that was unlisted shows in
   the sidebar's recents again. Built 2026-11-25. The Threads page now has
   two tabs, Active and Archived. The `is_listed` column stays and nothing
   reads it: a released prerelease build selects it, and a server that
   rolls back to that build needs it there. Migration number 0108 was
   claimed for a drop and then given up, so its placeholder is deleted.
4. **The Threads arrangement.** Thread headers with icon and name, opening
   the thread on the right. Order by `sort_order`. Drag a thread's header to
   reorder, saved by a new `PUT /api/threads/reorder` that takes the thread
   ids in order, on the pins pattern. Drag a task inside its thread to
   reorder, saved through the task's `sort_order`. A press that does not move
   is a click. The canvas found one trap worth carrying over: find the target
   by the pointer's position on every move and swap past the target's middle,
   since enter events are not reliable while rows re-render. Built
   2026-11-25. Under the Threads arrangement a thread's tasks are in
   `sort_order`, and tasks that share a number stay nearest first. A moved
   task saves one number when its neighbors leave room, and the section is
   numbered again when they do not (`reorderValues`). Alt with an arrow key
   moves the focused heading or task one place. The drag is for a mouse;
   touch is left for the mobile plan. Nothing slides: rows change places at
   once.
5. **Time.** Built 2026-11-25 as `0109_add_task_duration.sql`:
   `app_tasks.duration_minutes` and `is_duration_estimated`, and
   `app_assistant_profile.is_estimating_task_time`, on by default. The task
   API takes and returns the time, and setting it by hand clears the
   estimate flag. The task page shows "Time" in its details line with a menu
   of six lengths, and the New task dialog has a Time chip.
   `thread_week.rs` counts a task's time in place of 15 minutes when it has
   one. A task of yours made without a time gets an estimate from one
   Lite-slot call (`tasks::estimate_duration`), started in the background
   by the create handler and by the assistant's task tool, and the page
   says "about" and "your server's estimate". Settings, Assistant, "Task
   times" turns it off. `privacy-boundary.md` lists the call. Not done: a
   typed length, the estimate reaching a page that is already open, and a
   run against a real model.
6. **Reminders.** Built 2026-11-25 as `0110_add_task_reminders.sql`:
   `app_task_reminders` holds any number of times per task, added with
   `POST /api/tasks/:id/reminders` and removed with `DELETE
   /api/tasks/:id/reminders/:reminder_id`, and every task read carries
   them. The rule for when a task is out and when it is back is
   `reminderState` in `tasks/reminders.ts`: a reminder still to come keeps
   the task out when you asked for it after the last one that passed, so
   two asked for together bring it back twice. A task a reminder brought
   back is first under Today. A task that was not yet due when you asked
   comes back when it is due. In the List: a button at the end of a task's
   row on hover, H on the chosen row, and "Remind me" in the right-click
   menu, all opening one bar (`RemindChoices.svelte`) with In an hour, This
   evening, Tomorrow and Next week and a field read like the due date
   field. The toast offers Undo, and so does checking a task off from the
   list. "Show reminded" is in the arrange menu and draws those tasks
   faint with the time they return. The task page lists the reminders
   still to come, removes one, and adds one from its plus menu. Nothing
   sends a notification; this table is what
   [reminders-plan.md](reminders-plan.md) would send from. Not done:
   reminders on insights, questions and suggestions.
7. **People and Places arrangements.** Built 2026-11-25. A task goes under
   the first person or place it is tied to, its home before what else it is
   about, and things with neither go under "No person" and "No place", after the named sections. What your server noticed goes with the person or place it names, or the one a task it names is tied to. A
   person's or a place's heading wears that kind's icon and opens its page.
   The bar over the right side names the heading the chosen thing sits
   under, in every arrangement. Not checked against real people and places:
   the dev server had none, so the names read "Loading…", which is also
   what a person or place the server can no longer name would read.
8. **The empty state.** Built 2026-11-25. With nothing in the list, the left
   side says "Nothing is waiting for you." and the right side says "Your
   inbox is empty.", one sentence on what will show up, and New task, New
   thread and Add a source. A narrow page shows that block alone. When
   tasks are out on reminders it says so and offers to show them.
9. **Suggestions in "Virtues".** Suggested threads built 2026-11-25. The
   open rows of `app_thread_suggestions` list in "Virtues" after what your
   server noticed, each on one line with the thread icon and "Suggested
   thread". The page beside the list (under the row in a narrow pane) shows
   the name, the brief and the lines it rests on, with Setup's two answers,
   "Start this thread" and "Not now". The right-click menu has the same two.
   `GET /api/thread-suggestions` returns only the suggestions Setup shows
   openly. The ones marked sensitive stay in Setup, closed until opened, so
   the Inbox never shows one by name. This rests on the thread-suggestions
   work, which is on `wave` and not committed; the two must land together.
   Only the setup pass writes suggestions today, so a server past Setup gets
   no new ones until something else writes them. Checked with invented rows
   in the browser and every write swallowed, so starting and setting aside
   have not run against a real server.

   Suggested tasks are not built. Nothing finds one yet, and a table with no
   writer would be unused schema. They need their own plan: what finds a
   suggested task (a promise in a message, a line in a meeting), then a
   table and routes on the shape thread suggestions have (a title, the
   thread it would join, the evidence it rests on, open, accepted or
   dismissed). The row and page built here take a second kind of
   suggestion without a new section.

10. **The task page, to the mockup.** Built 2026-11-25 after the owner's
    first look ("the whole look of it doesn't really match", "the
    description text area needs to be our pages container", "history might
    not be the best thing to show underneath because there'll be a lot of
    changes"). `TaskDetail` is the title, then a row a property (Status,
    Due, Repeats, Time, Reminder, Thread, Links), each always shown with a
    muted value when it is unset, then under a rule the description and
    the result. The page has no buttons and no Add row (owner, same day:
    "rm the inner buttons", "the +add button for links is weird being
    underneath"). Status opens the moves: Mark done and Put away, Reopen
    for a closed task, and Accept, Send back and Take it back for a result
    from the assistant. Reminder opens the reminder choices. The check
    beside the title is gone; the list row keeps its check.
    - Later the same day, from a review the owner agreed to: the check is
      back beside the title, Repeats is part of the Due row, Time is named
      Duration. The page is one column at every width, with the properties
      under the title and above the description. A side column for the
      properties was built and removed the same day (owner: "Don't have 3
      columns in total or 2 specifically for the task").
    - The List, same review: by time the order is Today, Virtues (questions,
      what your server noticed, suggested threads), This week, Later. The
      other arrangements start with Virtues. "Your server" is last in every
      arrangement and holds what your server needs, one row until Show all.
      A row has one dot, its thread's color; a result says "Result ready"
      where the time goes. Under Today a day gone by shows no date.
    - Triage, the owner's word, replaces the "Virtues" section and is first
      in every arrangement. It holds your server's questions, suggested
      threads, results to accept, and tasks with no place: no home, no day,
      no reminder, and `app_tasks.is_triaged` false (`needsTriage`). A task
      leaves when it gets any of those, or by "Keep as is" in the row menu,
      which sets the flag. Migration 0112 adds the flag and marks every
      existing task triaged, so an upgrade moves nothing into Triage. What
      your server noticed is no longer in a section of its own: it is listed
      on the day it matters, or with its thread.
    - Table is a view beside List (`InboxTable`, `inbox/table.ts`): every
      task whose move is yours, with Thread, Due, Duration and Repeats in
      columns, sorted from a column's heading. A row opens its task on the
      right. A board is not built.
    - Checked on a dev server built with 0112: existing tasks were marked
      triaged, a new task with no place was listed under Triage, and "Keep
      as is" moved it to Later. The web side treats a server without the
      flag as having no unsorted tasks.
    - From the owner's review of the Inbox from a person's point of view
      (2026-11-25): a capture line at the top of the List reads one typed
      line ("i need to do laundry next week" becomes "Do laundry", due next
      Monday; `tasks/capture.ts`). Keys on the List: D sets the day and T
      the thread of the task on the right, E keeps a Triage task as it is,
      X marks done, H reminds, "/" searches. Search is an icon in the List
      bar that opens into a field and narrows every section by title or
      description. The task page's properties are plain text at reading
      size with nothing boxed until pointed at, after the owner liked a
      plain metadata view. Requests held by the assistant are left out of
      the Inbox, and the task page no longer shows a result.
    - When nothing needs you today (Triage empty, nothing of yours for
      today or before), the List opens on nothing and the right side shows
      your own background with one line on glass, "Nothing needs you
      today." The owner picked this over other rewards on 2026-11-25. It
      counts nothing and has no streak, so missing it costs nothing.
      When the List is empty altogether (nothing of yours, today or later),
      the whole Inbox shows the background under its bar, with the capture
      line on glass above it (owner: "at zero inbox the left tasks list side
      will be at 0 too"). What your server needs does not count; a quiet
      button on the picture opens it. Seen rendering in the page; the
      screenshot of the whole-Inbox version was not captured.
    - A person can no longer give a task to the assistant from the task
      page or the new task dialog (owner: "keep it the user ... perfect
      that paradigm later"). Tasks the assistant already has still show
      their state and result. `TaskActions` still offers "Ask the
      assistant", and nothing draws that branch now.
    - The description is the pages editor (`TaskDescription` mounts
      `DocumentEditor` on a document that lives only in the view). The task
      still stores markdown in `app_tasks.notes`, which the assistant reads,
      so the editor opens on that markdown and saves markdown back: on
      leaving the field, two seconds after the last key, and on close. Ask
      AI is not offered there, and files and applets in a description are
      not tested.
    - History is last and closed until opened. A run of description saves by
      one writer inside ten minutes extends one `edited` event
      (`extend_description_edit`) so it stays one line.
    - A due day that has passed shows as its date in the list and on the
      page (`dueDay`). The list used to say "6 days ago", which
      `tasks/standing.ts` already ruled out as an alarm.
    - A task with no thread starts its row with a gray dot, like the rest.

Not in this plan: reminders on insights, questions and suggestions; the
other four views.

## How to test

- `pnpm check` and the Inbox unit tests in `apps/web`.
- `cargo test -p virtues --lib` for the reorder endpoint and the two new task
  fields.
- By hand on a dev server with invented threads and tasks: each story above,
  once in a wide pane and once in a narrow one. The server must be built
  from the same code as the web app: an older server answers `not_found`
  for the routes this plan adds (reminders, thread order, suggestions), and
  the app then says it couldn't save.
- Reorder threads and tasks, reload, and confirm the order held. Set two
  reminders a minute apart and confirm the task returns at each without a
  reload being needed.

## What each persona gets

- **Narrative seeker:** a short list that opens on what is theirs today, and
  a page beside it that says why each thing is there.
- **Quantified self:** the first number on a task, its time, which the week
  chart can then count. The List itself still shows no chart.
- **Tech prosumer:** keys for everything (J, K, H, Enter, Escape), drag to
  order, and a right-click menu.
- **Recovery:** no counts, no streaks and nothing marked late. A past day
  stays under Today, as it does now. Remind me must not turn an empty list
  into a score.
- **Data sovereign:** one thing new can leave the server, a task's title
  for the time estimate, and a setting turns it off. Every other slice works
  without a model.

## Open questions

Each has the pick this plan assumes until the owner answers.

1. Settled 2026-11-25: the top section is named "Virtues".
2. Is your server's time estimate on or off to begin with? Pick: on.
3. How several reminders behave. He confirmed a task can carry a list of
   different reminding times (2026-11-25), which is what is built: the task
   leaves the list until the next one and comes back at each. A reminder
   that repeats on a schedule, the way a task can recur, is not built.
4. Does the kinds filter (All, Tasks, Insights) go? Pick: yes.

## Related

- [threads-plan.md](threads-plan.md): task homes, the thread page, notes and
  home proposals.
- [tasks-plan.md](tasks-plan.md): requests to the assistant and the task
  page.
- [reminders-plan.md](reminders-plan.md): reminders that reach a phone.

## The other views

Built 2026-11-25 on `wave` from the canvas boards 2 to 5, not committed. Each
view takes the same props (`items`, `picked`, `onPick`, `threadOf`, `threads`,
`now`) and has its own Day / Week / Month control where the board has one.

- **Calendar** (`InboxCalendar.svelte`, `inbox/calendar.ts`): the List on the
  left, the week grid on the right; Day, Week and Month. Timed tasks are blocks
  at their time, dated tasks sit in the all-day strip, and calendar events come
  from `getCalendarWeek` (`GET /api/calendar/week/:date`, `api/calendar.rs`):
  every entry still on, all-day ones in the strip beside dated tasks, each
  with the thread it or a person on it is filed in. The Plan button proposes
  in the browser (`inbox/plan.ts`). Not built: "Make room for a thread", the
  free-text plan, and place lines.
- **Map** (`InboxMap.svelte`, `inbox/map-range.ts`, `inbox/map-places.ts`): the
  List on the left, arranged by places, and the map on the right. Day keeps the
  recorded route; Week and Month draw a circle per place sized by hours, from
  `getSkyWeek`, because no call returns a path for a range. Place coordinates
  are read one place at a time; a client wrapper for the places list would save
  those calls.
- **Graph** (`InboxGraph.svelte`, `inbox/graph.ts`, `inbox/graph-render.ts`):
  rebuilt 2026-11-27 to the mockup ("we need it exactly like the claude design
  mockup"): a dark canvas field turning in 3D, the last 26 sky weeks of
  moments as points (shared week cache with the Calendar) plus the Inbox as
  rings, four lenses that morph (thread clouds, a time spiral, people,
  place columns), a glass thread legend, card, lens control, Replay and key,
  a light/dark switch and New on the field. The Inbox bar is hidden in this
  view. Differs from the mockup: "Near this" ranks by shared thread, person,
  place and time, since the app has no embeddings; messages, photos and
  voice notes are not moments yet, so the field is thinner than the
  mockup's; spacing and type are on the app's grid and scale.
- **Letter** (`InboxLetter.svelte`, `inbox/letter.ts`): full width, one column,
  the Inbox written as a letter from the items, with no model call. Questions
  can be answered in place. Several server problems are one sentence. Not
  built: a letter written overnight by your server (no such call), "written
  at", and the actions under a chosen paragraph.

### Audit, 2026-11-25

Five reviews (the Inbox shell, the task page, Calendar and Map, Graph Letter
and Table, and the server's task code) found about sixty issues; all but the
ones below were fixed the same day. The type check is clean, the web tests
pass, the server task tests pass, and the design ratchet holds with fewer
violations than its baseline.

Left open:
- The sky week returns at most three upcoming events a day and no all-day
  events, so the Calendar under-shows a busy day and the Map undercounts
  planned hours. Needs a calendar-events call on the server.
- Reopening a closed request the assistant held may queue a new run, with no
  word to the person. Not traced; the Inbox no longer lists such tasks.
- Migration 0109's comment calls the duration "Time". It is applied on dev
  databases, and changing its text would change its checksum, so it stays.
- The Letter reads "you meant to dentist appointment" for a title that is not
  a verb phrase; telling the two apart needs a word list.

### Second audit, 2026-11-26

Three code reviews of the committed frontend and a browser walkthrough at
phone and desktop widths found about fifty more issues; all are fixed except
the 24-hour day assumed on a clock-change day (Map clock, Calendar now line).
Added the same day at the owner's request: a default view. The view menu marks
the default "(default)" and offers "Make X the default"; a link that names no
view opens on it. Your server keeps it (`ui_preferences.inbox_default_view`).
The view picker moved into the page bar's breadcrumb, as the mockups have it
("Inbox / Calendar", with a chevron); its menu is the view menu. On a phone,
where the page bar has no breadcrumb, it stays in the List's bar. A breadcrumb
segment can now carry its own choices (`CrumbMenu` kind `choices`).

