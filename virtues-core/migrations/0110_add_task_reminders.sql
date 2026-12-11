-- 0110_add_task_reminders
--
-- The times a person asked to be reminded of a task. A task can have any
-- number. A task with a reminder still to come leaves the Inbox until that
-- time, and comes back at each one.
--
-- `remind_at` is the instant to bring it back. `created_at` is when the
-- person asked, which says whether a later request put the task off again
-- after an earlier reminder had already brought it back.
--
-- Nothing sends a notification from these rows yet.

CREATE TABLE app_task_reminders (
    id text PRIMARY KEY,
    task_id text NOT NULL REFERENCES app_tasks(id) ON DELETE CASCADE,
    remind_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (task_id, remind_at)
);
