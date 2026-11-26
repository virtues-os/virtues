-- 0112_add_task_triage
--
-- Whether a task has been sorted, which the Inbox's Triage section reads.
--
-- A task with no thread, no day and no reminder has not been given a place.
-- The Inbox lists it under Triage until the person gives it one, or says it
-- is fine as it is. `is_triaged` records that second choice. It stays true
-- afterwards, so the task does not return to Triage.
--
-- Every task that exists before this column is marked triaged. Otherwise
-- each plain to-do a person already has would move to Triage on upgrade.
-- A new task starts false.

ALTER TABLE app_tasks
    ADD COLUMN is_triaged boolean NOT NULL DEFAULT true;

ALTER TABLE app_tasks
    ALTER COLUMN is_triaged SET DEFAULT false;
