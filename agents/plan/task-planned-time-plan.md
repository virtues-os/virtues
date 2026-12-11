# Planned time plan

**Status:** all five slices are built and committed on `wave` (migration
0120, API version 12). The prereleases from `v0.2.0-staging.17` carry them
and no stable release does (tags read 2026-12-01). Checked in a browser
against a dev database. Delete this plan when a stable release carries it.

A task's deadline and the time you mean to do it were one field, so placing a
task on the calendar overwrote its due date. They are now two: Due is a day,
the deadline; Planned is a time on the calendar, with the task's Duration.

## Decided

The owner's answers, 2026-11-28, to four questions:

1. What a task's time means: **"Due is a day; planned is separate"**.
   Dragging or keeping a plan changes Planned, never Due. A time typed with a
   task ("dentist tomorrow at 3") becomes its planned time. Existing due
   times moved to Planned.
2. Which day the List files a planned task under: **"The planned day"**. The
   row shows "Due Fri" only when that is a different day from the plan.
3. Whether the calendar marks a planned task's due day: **"No, the popover
   says it"**.
4. A task planned after it is due: **"Allowed, said plainly"**. The popover
   says "Planned after it's due Friday." in plain text, with no red or
   warning badge.

## What is built

- **Server.** Migration 0120 renames `due_at` to `planned_at` and drops the
  check that a time needs a day. `due_on` is the deadline day; `planned_at`
  with `duration_minutes` is the block on the calendar. Either, both or
  neither may be set.
- **Typing** (`apps/web/src/lib/tasks/due.ts`). A day alone ("laundry
  friday") is Due. A day with a time, or a time alone, is Planned. The
  model's `due` field in `tools/tasks.rs` follows the same rule, so it has no
  separate `planned` field.
- **Calendar** (`inbox/calendar.ts`, `InboxCalendar.svelte`). A planned task
  is a block at its time, and a task with only a due day sits in the all-day
  row. Dropping on the grid or keeping a plan sets Planned.
- **Older servers.** `api/client.ts` reads `due_at` as `planned_at` and sends
  `due_at` to a server below API version 12
  ([version-compat-plan.md](version-compat-plan.md)).
- Agent tasks were removed on 2026-11-29, so the planned parts about running
  a request to the assistant at its planned time no longer apply.

## Picks the owner has not confirmed

All three are built as picked.

1. Dropping a task on the all-day row sets Due to that day and clears
   Planned, and the toast says so ("Due Thursday now.").
2. A planned time never means "this week, any time". Due is for that.
3. The column is `planned_at`, with the end from `duration_minutes`, so a
   length is stored once.

## Who it serves

- **Quantified self:** planning a week does not move what is due.
- **Narrative seeker:** a task's page says it in a sentence ("Planned Tuesday
  at 3:00 PM, for an hour. Due Friday.").
- **Recovery:** a task planned after its deadline is said plainly, with no
  red mark.
- **Tech prosumer:** dragging never edits the deadline.
- **Data sovereign:** nothing changes in what leaves the server.

## Related

- [inbox-list-plan.md](inbox-list-plan.md): the List and its sections.
- [reminders-plan.md](reminders-plan.md): reminders, which this leaves alone.
