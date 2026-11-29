-- 0120_rename_task_due_at_to_planned_at
--
-- A task's deadline and the time it is planned for are two things. Due is a
-- day (`due_on`); the time on the calendar is `planned_at`, which with
-- `duration_minutes` is the block a task fills. Placing a task on the
-- calendar used to write its due time, which overwrote the deadline.
--
-- The times already stored were set by placing a task or typing a time with
-- it, so they are planned times and move as they are. Each keeps its due day.
-- A planned task no longer needs a due day, so the check that a time has one
-- goes.

ALTER TABLE app_tasks DROP CONSTRAINT IF EXISTS app_tasks_check;
ALTER TABLE app_tasks RENAME COLUMN due_at TO planned_at;
