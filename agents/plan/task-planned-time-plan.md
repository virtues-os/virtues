# Planned time plan

A task's deadline and the time you mean to do it are two different things,
and today they are one field. Placing a task on the Inbox's calendar, by
dragging it or by keeping a plan, writes its due date and time, so a task due
Friday that you plan for Tuesday at 3 loses Friday. This plan splits them: Due
is a day, the deadline; Planned is a time on the calendar, with the Duration
the task already has.

Who it serves, primaries first:

- **Quantified self:** the calendar shows when you will do things and the
  deadlines stay true, so planning a week does not quietly move what is due.
- **Narrative seeker:** a task's page says it in a sentence ("Planned Tuesday
  at 3:00 PM, for an hour. Due Friday.") instead of one date that might be
  either.
- **Recovery:** a task planned after its deadline is allowed and said
  plainly, with no red mark or warning badge.
- **Tech prosumer:** the Motion-style split between a deadline and a slot,
  with dragging that never edits the deadline.
- **Data sovereign:** nothing changes in what leaves the server.

## What the code does today

- `app_tasks` (migration 0057) has `due_on date` and `due_at timestamptz`, with
  `CHECK (due_at IS NULL OR due_on IS NOT NULL)`: a time needs a day.
- `api/tasks.rs` reads and writes both, orders the list by `due_on, due_at`,
  and keeps `due_on` in step with `due_at` (`due_day`). A task for the
  assistant runs at `due_at` (`queue_time`, `next_run_at`); `task_runner.rs`
  tells the model the request is "Wanted by" `due_at` or `due_on`.
- `tools/tasks.rs` takes one `due` phrase from the model; the time-phrase
  route (`server/api/tasks/time_phrase.rs`) reads one into `due_on, due_at`.
  `sql_catalog.rs` describes both columns to the model.
- The web reads both everywhere a task's time shows: `tasks/due.ts`
  (`parseDue`, `readDue`, `dueLabel`, `dueGroup`), the List's sections
  (`inbox/items.ts`), the task page and `DuePicker`, `NewTaskDialog`, the
  Table, the Letter, the Map's route, the Graph, chat's `TaskCard`, and
  a repeating skill's standing task. The calendar (`inbox/calendar.ts` `placeTasks`) draws a
  task with `due_at` as a block and one with only `due_on` in the all-day row.
  Dropping a task (`InboxCalendar.svelte` `place`) and keeping a plan
  (`inbox/plan.ts` `movePatch`) write `due_on` and `due_at`.
- Reminders (`app_task_reminders`) are separate and stay so.

## Decided

The owner's answers, 2026-11-28, to four questions:

1. What a task's time means: **"Due is a day; planned is separate"**. Due is
   the deadline, a day. A time on the calendar is Planned, with its Duration.
   Dragging or keeping a plan changes Planned, never Due. A time typed with a
   task ("dentist tomorrow at 3") becomes its planned time. Existing due
   times move to Planned.
2. Which day the List files a planned task under: **"The planned day"**. The
   row shows "Due Fri" only when that is a different day from the plan.
3. Whether the calendar marks a planned task's due day: **"No, the popover
   says it"**. The block sits at its planned time; its popover says "Due
   Friday".
4. A task planned after it is due: **"Allowed, said plainly"**. The popover
   says "Planned after it's due Friday" in plain text, with no red or warning
   badge.

## The design

- **Two things on a task.** `due_on`, the deadline day (as today, without a
  time). `planned_at`, the instant the planned time starts, which with
  `duration_minutes` is the block on the calendar. Either, both or neither may
  be set; a planned task needs no due day.
- **Typing.** A day alone ("laundry friday") is Due. A day with a time, or a
  time alone ("call the dentist tomorrow at 3", "at 3"), is Planned. The task
  page has separate Due and Planned rows.
- **The List** files a task under its planned day when it has one, else its
  due day, as `dueGroup` does today. A row shows the planned time, and "Due
  Fri" after it only when the two days differ. Past due still reads as a date,
  never a count of days.
- **The calendar** draws a planned task at its planned time. A task with a due
  day and no plan sits in that day's all-day row, as today. Dropping a task on
  the grid sets Planned. A plan from the Plan button sets Planned. The popover
  says "Planned Tuesday at 3:00 PM, for an hour." and then "Due Friday.", or
  "Planned after it's due Friday." when the plan falls after the deadline.
- **Requests to the assistant** run at their planned time (`queue_time`
  reads `planned_at`), and the model is told "Wanted by" the due day and, when
  set, "Planned for" the time.
- **Reminders** do not change.

## Slices

1. **Server.** A migration renames `due_at` to `planned_at` (the values were
   times on the calendar, so they move as they are; their `due_on` stays) and
   drops the check that a time needs a day. `api/tasks.rs`: the column, the
   patch field, ordering by `coalesce(planned_at::date, due_on)`, `due_day`
   no longer forced from a time, `queue_time(planned_at)`. `tools/tasks.rs`
   takes `due` (a day) and `planned` (a time) and reads them as the web does;
   the time-phrase route answers `{ due_on, planned_at }`. `task_runner.rs`
   says both. `sql_catalog.rs` describes `planned_at`. `API_VERSION` rises,
   with its table row. Tests for each.
2. **Web model and older servers.** `Task.planned_at`; a server below the new
   version still sends `due_at`, read as `planned_at`, and a patch to it sends
   `due_at` (`version-compat-plan.md` has the floor). `parseDue` and `readDue`
   return `{ due_on, planned_at }` by the typing rule; `dueLabel` becomes a
   label for each; `dueGroup` files by the planned day first.
3. **List and task page.** Sections and row text by the rules above; the task
   page's Due row is a day picker, and a Planned row takes a day and a time;
   `NewTaskDialog` and the capture line read the split.
4. **Calendar.** `placeTasks`, `place`, `stretch`, `movePatch` and the
   popover on `planned_at`; the plan's free-slot search reads planned blocks.
5. **The rest.** Table, Letter, Map route, Graph, chat's `TaskCard`, a
   repeating skill's standing task, and the task history wording, each reading the field it means.

Slice 1 lands with slice 2 in one release, so a new app never meets a server
that drops a field it sends.

## Open questions, built as picked

1. Dropping a task on the calendar's all-day row: it has no time, so it
   cannot be a Planned time. Pick: it sets Due to that day and clears
   Planned, because the all-day row is the row of due days, and the toast
   says so ("Due Thursday now.").
2. Does a planned time with no due day ever need a "day only" plan ("this
   week, any time")? Pick: no; that is what Due is for.
3. Should `planned_at` keep the name, or `planned_start_at` beside an end?
   Pick: `planned_at`, with the end from `duration_minutes`, so a length is
   stored once.

## Status

All five slices are built on `wave` (migration 0120, API version 12) and
checked in a browser against a dev database: typing, the task page's Due
and Planned rows, the List row, dragging, the all-day drop, and the popover
sentence. The model's `due` field takes either a day or a time, as typing
does, so `tools/tasks.rs` has no separate `planned` field. Delete this plan
when a release carries it.

## Related

- [inbox-list-plan.md](inbox-list-plan.md): the List and its sections.
- [version-compat-plan.md](version-compat-plan.md): apps newer than servers.
- [reminders-plan.md](reminders-plan.md): reminders, which this leaves alone.
