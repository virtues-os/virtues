# Inbox: the List

**Status:** open. Slices 1 to 10 are built and committed on `wave`. The
prereleases from `v0.2.0-staging.15` carry them and no stable release does
(tags read 2026-12-01). Written 2026-11-25.

Since 2026-11-30,
[inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md) decides which page
shows what. The Inbox is one flat list of what waits on you. The sections,
arrangements, Table, Calendar and Map built here are the Tasks page
(`/tasks`), and the Graph is on Threads. All three pages draw
`InboxView.svelte` with a different `home`. That plan's open decision 7 is to
delete this file and move what is still true into it.

Agent tasks were removed on 2026-11-29
([record/skill-rename.md](../record/skill-rename.md)), so nothing here about
giving a task to the assistant applies.

Design: the Claude Design canvas
[Inbox views](https://claude.ai/artifact/22HZqnB3pFhkpFWLoSsoP1). Every name
and task on it is invented.

## What the Inbox is for

The owner asked on 2026-11-25 for this question to be written here. A person
opens the Inbox with one unspoken question: **"What does my life need from me
right now, and am I okay?"** The first second on the screen has to answer it.
It moves to the Inbox's manual page and its record when this plan is deleted.

The same screen serves three moods (owner, same day: "the circadian effect of
an inbox throughout a person's day"): morning planning ("What's today?"),
midday passing through ("Anything new? Let me get this out of my head."), and
evening closing ("What did I get done? What can wait?").

## Decided

Each item is the owner's call. Items dated 2026-11-25 without a quote were a
plain yes to the question as asked.

- **Views** (2026-11-25): "Rm radar cards and the signal slider." And:
  "Remove the week view. That is the calendar view that we'll get to later."
  The five views kept that day were split between Inbox, Tasks and Threads on
  2026-11-30. On 2026-12-01: "rm letter view from inbox completely."
- **One list component in every view** (2026-11-24, confirmed 2026-11-25).
  "In every single one of these views, it is very similar, but just
  categorically arranged differently." Then: "We'll use the same component
  for the items for all."
- **The arrangement is a menu behind one icon** (2026-11-24): "not them layed
  out but a dropdown icon to choose for these." The four are Time, Threads,
  People and Places: "Keep people in places." Each page remembers its own
  arrangement on your server.
- **What your server raises sits together** (2026-11-25). "Let's put
  questions and insights into some sort of agent, system, or virtues header
  as such, maybe even above today, in order to have the systems inbox here as
  well for the things like insights, questions, occasion resolution, other
  resolution processes, and then even info about the server running low on
  RAM or storage or a source broke." And: "Suggested tasks should be a part
  of that top level system or virtues folder in the inbox list, along with
  the insights and system messages and everything." The section was named
  "Virtues" after "I dont like 'your server'", and the same day Triage, his
  word, replaced it.
- **A row is one line and names its thread by color only** (2026-11-25):
  "Everything should be one line, not 2. So rows should only show the colored
  dot, which is okay for now."
- **A section shows eight rows until "Show all"** (2026-11-25). For a day
  with many server problems: "we show 8 max anyway, but the user can also
  close the accordion of them". A folded section stays folded.
- **"With the assistant" goes** (2026-11-25): "Just remove it for now."
- **Significance belongs to threads** (2026-11-24). He did not want "two
  arbiters over the significance of a thing". Tasks "auto inherit the thread's
  significance and can show it", and there is no Significance arrangement:
  "why not just arrange in the threads filter the threads by significance".
  There is one order of threads everywhere.
- **A thread's header opens the thread, in every view** (2026-11-24 and
  2026-11-25): "threads get the large icon and the tasks/nodes get the color
  of the thread as a dot".
- **Order is set by dragging** (2026-11-25). For threads: "rm the grip, its
  just naturally draggable, the entire thing, or clickable". Tasks drag into
  an order inside a thread as well.
- **Listed and unlisted go** (2026-11-25): "I don't know what listed and
  unlisted are. Just remove." The owner's order of threads says which matter
  less.
- **A task's length** (2026-11-25): "let's use time, not takes." A later
  review the owner agreed to named the row Duration. "The human does, but the
  server can estimate, and you can turn auto estimate on or off".
- **Reminders, more than one per task** (2026-11-25). "remind me in an hour,
  remind me later, remind me tomorrow, and essentially just take it off of
  your plate so the user strives for a zero inbox methodology". Then: "remind
  me should be more of a reminders array. And it can be multiple things, not
  just one reminder". A task due before its reminder comes back when it is
  due.
- **An empty state** (2026-11-25): "we should mockup an empty state". He
  picked your own background with one line, "Nothing needs you today.", over
  other rewards: it counts nothing and has no streak. "at zero inbox the left
  tasks list side will be at 0 too".
- **The task page** (2026-11-25): "the whole look of it doesn't really
  match", "the description text area needs to be our pages container",
  "history might not be the best thing to show underneath because there'll be
  a lot of changes", "rm the inner buttons", "the +add button for links is
  weird being underneath". One column at every width: "Don't have 3 columns
  in total or 2 specifically for the task".
- **Tasks stay the person's** (2026-11-25): "keep it the user ... perfect
  that paradigm later".
- **A default view** (2026-11-26, at his request): the view menu marks it and
  offers "Make X the default".
- **The Graph** (2026-11-27): "we need it exactly like the claude design
  mockup".
- **Building over other sessions' uncommitted work** (2026-11-25): "Just
  build over if needed." This answered one day's question and does not
  stand; the shared-checkout rules in `CLAUDE.md` apply.

## Picks the owner has not confirmed

Both are built as picked: your server's duration estimate is on to begin
with, and the kinds filter (All, Tasks, Insights) is gone.

## What is built

Web paths are under `apps/web/src/lib`, server paths under
`virtues-core/src`.

1. **Removals.** Radar, Cards, Week, the signal slider and "With the
   assistant" are deleted with their files.
2. **The list.** `components/inbox/InboxList.svelte` draws the sections that
   `listSections` in `inbox/items.ts` builds. The arrangement and the folds
   are saved per page in `ui_preferences` (`inbox_arrange`, `tasks_arrange`,
   `inbox_folded`, `tasks_folded`).
3. **Listed and unlisted are gone.** The `is_listed` column (0096) stays and
   nothing reads it: a released prerelease selects it, and a server that
   rolls back to that build needs it. Number 0108 was claimed for the drop
   and given up.
4. **Threads arrangement and both drags.** `PUT /api/threads/reorder` saves
   the thread order; a moved task saves one `sort_order` when its neighbors
   leave room, and the section is numbered again when they do not
   (`reorderValues`). Alt with an arrow moves the focused heading or task.
   The drag is for a mouse; touch is left for the mobile plan.
5. **Duration.** Migration 0109 (`duration_minutes`,
   `is_duration_estimated`, `is_estimating_task_time`). A task made without
   one gets an estimate from one Lite-slot call (`estimate_duration` in
   `api/tasks.rs`), which `privacy-boundary.md` lists; Settings, the
   assistant's page, "Estimating how long tasks take" turns it off.
   `thread_week.rs` counts a task's duration, or 15 minutes without one.
6. **Reminders.** Migration 0110 (`app_task_reminders`),
   `POST /api/tasks/:id/reminders` and `DELETE …/:reminder_id`. When a task
   is out and when it is back is `reminderState` in `tasks/reminders.ts`.
   `RemindChoices.svelte` is the one bar every entry opens (row button, H,
   the right-click menu). "Show tasks set for later" is in the arrange menu.
7. **People and Places arrangements.** A task goes under the first person or
   place it is tied to, its home before what else it is about.
8. **The empty state.** With nothing of yours waiting, the page shows your
   background, "Nothing needs you today." and the capture line (`atEmpty` in
   `InboxView.svelte`). What your server needs does not count; a quiet
   button opens it.
9. **Suggested threads.** Open rows of `app_thread_suggestions` list through
   `GET /api/thread-suggestions`, with accept and dismiss routes and
   `SuggestionDetail.svelte`. The setup pass and `sessionize/arcs.rs` write
   them. A suggested task comes from something you said or from a
   conversation (`app_suggestions`,
   [thread-agent-plan.md](thread-agent-plan.md)).
10. **The task page and what came with it.**
    - `components/tasks/TaskDetail.svelte`: the title with its check, then
      a row for each property (Status, Due with Repeats, Duration, Reminder,
      Thread, Links), then the description, then History, closed until
      opened.
    - The description is the pages editor (`TaskDescription.svelte` mounts
      `DocumentEditor`). It stores markdown in `app_tasks.notes` and saves
      on leaving the field, two seconds after the last key, and on close. A
      run of saves by one writer inside ten minutes is one history line
      (`extend_description_edit`).
    - Triage: a task with no home, no day and no reminder, and
      `is_triaged` false (`needsTriage`, migration 0112). "Keep as is" sets
      the flag. The migration marks every existing task triaged, so an
      upgrade moves nothing into Triage.
    - Table (`InboxTable.svelte`, `inbox/table.ts`). A board is not built.
    - The capture line reads one typed line (`tasks/capture.ts`). Keys: D
      day, T thread, E keep as is, X done, H remind, "/" search.
    - A due day that has passed shows as its date, never as a count of
      days.
    - The default view is `ui_preferences.inbox_default_view` (and
      `tasks_default_view`); the view menu is in the page bar's breadcrumb
      (`CrumbMenu` kind `choices`).

The other views, each with the List beside it:

- **Calendar** (`InboxCalendar.svelte`, `inbox/calendar.ts`): events come
  from `GET /api/calendar/week/:date`. The Plan button proposes in the
  browser (`inbox/plan.ts`).
- **Map** (`InboxMap.svelte`, `inbox/map-range.ts`, `inbox/map-places.ts`):
  Day keeps the recorded route; Week and Month draw a circle per place sized
  by hours from `getSkyWeek`, because no call returns a path for a range.
- **Graph** (`InboxGraph.svelte`, `inbox/graph.ts`, `inbox/graph-render.ts`):
  26 sky weeks of moments as points and the tasks as rings, with four lenses.
  "Near this" ranks by shared thread, person, place and time, since the app
  has no embeddings.

## Not built, and known gaps

- Reminders on insights, questions and suggestions, and a reminder that
  repeats on a schedule.
- A typed duration, and an estimate reaching a task page that is already
  open.
- Calendar: "Make room for a thread", the free-text plan, and place lines.
- Graph: messages, photos and voice notes are not moments yet.
- Map: the sky week returns at most three planned events a day and no
  all-day ones, so Week and Month undercount planned hours. Place
  coordinates are read one place at a time.
- Map clock and Calendar now line assume a 24-hour day on a clock-change
  day.
- Files and sites inside a task's description are not tested.
- The plan records no check on a real server for: saving the arrangement,
  People and Places against real links, starting or setting aside a
  suggested thread, and the estimate against a real model.

## Traps

- **Drag targets.** Find the target by the pointer's position on every move
  and swap past the target's middle. Enter events are not reliable while
  rows re-render.
- **Web and server from the same code.** An older server answers
  `not_found` for the routes this plan added (reminders, thread order,
  suggestions), and the app then says it couldn't save.
- **Migration 0109's comment** calls the duration "Time". The migration is
  applied, and changing its text would change its checksum, so it stays.

## How to test

`pnpm check` and the Inbox unit tests in `apps/web`; `cargo test -p virtues
--lib` for the reorder endpoint and the task fields. By hand on a dev server
with invented threads and tasks, once in a wide pane and once in a narrow
one: reorder threads and tasks and reload; set two reminders a minute apart
and confirm the task returns at each without a reload.

## What each persona gets

- **Narrative seeker:** a short list that opens on what is theirs today, and
  a page beside it for each thing.
- **Quantified self:** a task's duration, which the week chart counts.
- **Tech prosumer:** keys for everything, drag to order, a right-click menu.
- **Recovery:** no counts, no streaks and nothing marked late. Remind me
  must not turn an empty list into a score.
- **Data sovereign:** one new thing can leave the server, a task's title and
  notes for the duration estimate, and a setting turns it off.

## Related

- [inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md): what the
  Inbox, Tasks and Threads each show.
- [threads-plan.md](threads-plan.md): task homes and the thread page.
- [tasks-plan.md](tasks-plan.md): the task page.
- [reminders-plan.md](reminders-plan.md): reminders that reach a phone.
