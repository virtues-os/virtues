# Tasks: your to-dos and requests to the assistant

**Status:** Open. A task is the owner's own to-do, and that is all the code
has: the list, the two task tools, main links, history, recurrence, time and
reminder rows are built. Requests to the assistant were built in October 2026
and removed on 2026-11-29 (migration 0123). What is left is under Later.

**Removed 2026-11-29:** agent tasks are gone, and a prompt that starts itself is a skill with a trigger. Requests to the assistant and Hand to assistant went with them, as [record/skill-rename.md](../record/skill-rename.md) records.

The pages tasks are drawn on belong to two other plans:
[inbox-tasks-threads-plan.md](inbox-tasks-threads-plan.md) (the Tasks door
and what enters the Inbox) and [inbox-list-plan.md](inbox-list-plan.md) (the
List, the task page and the Table, Calendar and Map views). A task's main
link is in [threads-plan.md](threads-plan.md#the-rule-for-task-homes).

## What the code has

- **The row.** `app_tasks`: title, notes, `status` (`open`, `active`, `done`,
  `dismissed`), `due_on` (the deadline, a day), `planned_at` (the time on the
  calendar, migration 0120), `origin` (`owner`, `chat`, `assistant`),
  `source_url` (the record it came from), `sort_order` and `closed_at`.
- **Main link.** At most one of `thread_id`, `person_id`, `place_id`,
  `org_id`, `thing_id` (`app_tasks_one_home_check`). Other links are rows in
  `app_task_links`. The code and the API still say "home" and `also_about`.
- **History.** Every write goes through `api::tasks`, which changes the row
  and appends to `app_task_events` in one transaction, signed `owner` or
  `assistant`. The history is append-only.
- **The assistant's tools.** `create_task` and `update_task`
  (`tools/tasks.rs`), signed `assistant` and tagged with the chat. Neither
  asks first.
- **Recurrence.** `recur_every` and `recur_unit`. Finishing a task opens the
  next occurrence, so one is open at a time and a missed one never piles up.
- **Time.** `duration_minutes`, which your server estimates for a task made
  without one (`is_duration_estimated`, migration 0109, with a switch in
  `app_assistant_profile.is_estimating_task_time`).
- **Reminder rows.** `app_task_reminders` (migration 0110). A task with a
  reminder to come leaves the Inbox until then. Nothing sends a notification
  from these rows.
- **Triage.** `is_triaged` (migration 0112) says the owner accepted a task
  with no place as it is.
- **Routes.** `GET` and `POST /api/tasks`, `GET` and `PATCH /api/tasks/:id`,
  and `/notes`, `/events` and `/reminders` under a task
  (`server/api/tasks.rs`).
- **The web app.** `/tasks` is `TasksView`, which draws `InboxView` with
  `home="tasks"`: List, Table, Calendar and Map over every open task.
  `/task/{id}` is `TaskView` around `TaskDetail`. New task is one dialog
  (`NewTaskDialog`), opened by ⌘⇧E. Notes use the chat composer's editor
  (`tasks/TaskComposer.svelte`), and dates take plain language
  (`tasks/due.ts`). In the list, j and k move, x finishes, c adds.
- **Order.** A task dragged within a section of the list keeps its place
  (`reorderValues` in `lib/inbox/items.ts`, `moveTask` in
  `InboxView.svelte`).
- **Tasks from what you say or write.** `skills/spoken-requests` adds a
  task when you ask aloud ("remind me to …") with the recording as its
  source, and offers one as a suggestion when it is unsure.
  `skills/semantic-resolution` offers a task from a message or email
  conversation when it reads it, and never adds one itself.
- **The chat prompt.** `tasks_line` in `api/circumstances.rs` tells the model
  how many tasks are open, past their day and due today. No person sees
  that line.

## What was removed with requests

A request was a task assigned to the assistant. A worker ran it in the
background in a chat of its own and left the answer on the task as Ready for
the owner to accept. Migration 0123 deleted every such task with its work
chat, dropped `assignee`, `result`, `result_url`, `chat_id`, `next_run_at`
and `attempts` from `app_tasks`, dropped the `ready` status, and dropped the
two request spending limits from `app_assistant_profile`. The worker
(`crate::task_runner`), Hand to assistant and the Ready, Working and To-dos
page went in the same change.

Do not rebuild it as a kind of task. Work your server does by itself is a
skill with a trigger and a `limit:` ([skill-shape.md](../build/skill-shape.md)).

## What stays out

The test for a feature is whether someone who uses Apple Reminders would
miss it.

- No priorities, labels, boards or subtasks.
- No assignees. A task is the owner's.
- No badges, counts or nagging. The sidebar's Tasks row never shows a
  number, and a task whose day has passed never turns red.
- No delete. A task leaves the list as done or dismissed. The one row the
  server deletes is the untouched next occurrence of a recurring task when
  the finished one is reopened.

### What each persona gets

| Persona | What tasks give them |
|---|---|
| Narrative seeker | a task names the record it came from, and its history reads as plain lines signed by who acted |
| Quantified self | each task carries its Time, and their tasks show as a Table, a Calendar and a Map |
| Tech prosumer | New task from anywhere with ⌘⇧E, keys in the list, and a task made by asking aloud |
| Recovery | no red, no overdue alarm, no counts, no streaks, and a missed recurring task never piles up |
| Data sovereign | every change to a task is in its history, signed by the owner or the assistant |

## Later

None of these is built.

- **Reminders that reach the phone.** The rows exist and nothing sends
  ([reminders-plan.md](reminders-plan.md)). iOS region monitoring allows 20
  regions, so a reminder by place can fire as a local notification without
  the APNs signer.
- **Synced sources.** Apple Reminders through EventKit, Google Tasks, and
  possibly checkboxes in pages. One-way, keyed by `(source, external_id)`:
  closed at the source means closed here, closed here stays closed, and the
  source owns the title and date until the owner edits them here. The phone
  already sends reminders in its EventKit payload, and
  `skills/ios-ingest/src/eventkit.rs` skips them.
- **Tentative tasks that lapse.** The first design had tasks read from the
  record arrive as tentative rows with a `confidence` column and a
  `lapses_on` date. Neither column exists. Suggestions do that job today: an
  unsure task waits in the Inbox as a suggestion and withdraws itself.

## Decided

2026-10-20, still in force:

- When the owner finishes a task the assistant created, the assistant is
  not told. The history records it.
- The mobile drawer keeps its search. Only the desktop sidebar lost Search
  as a row; it is the ⌘K palette there.
- New task is ⌘⇧E.
- A deleted project leaves its tasks with no project.
- There is no delete.

2026-10-21: the Mine, Assistant and All tabs go away. The two decisions of
that day about requests (runs in the background, ending at `ready`) were
undone on 2026-11-29.

2026-11-29, the owner: agent tasks are removed, and a prompt that starts
itself is a skill with a trigger.
