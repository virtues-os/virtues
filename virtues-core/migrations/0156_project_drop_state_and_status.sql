-- 0156_project_drop_state_and_status
--
-- The project model of 2026-12-02 (agents/build/ontology.md, "Object,
-- project, task"). A project is a folder: it has no state and no status.
--
-- `state` (backlog, active, finished, archived) goes. A project you are done
-- with is archived, and `archived_at` already says when. A finished project
-- has `archived_at` set, so it stays archived. A backlog project becomes an
-- ordinary one. Dropping the column also drops its two checks and its index.
--
-- `current_status` goes with `current_status_at`, `current_status_by` and
-- `current_status_refs`. `last_looked_at` goes too: nothing has written it
-- since the morning pass was removed.
--
-- Virtues Tracking no longer needs an end date. It needs a goal, and it needs
-- Smart folder (`is_adding_automatic`) on, because tracking cannot run while
-- Smart folder is off. A project tracked before this migration gets Smart
-- folder turned on, which is what turning tracking on does from now on.

-- Migration 0149 renamed this check from its `app_threads_` name. Both names
-- are dropped so a box where that rename found a clash still upgrades.
ALTER TABLE app_projects
    DROP CONSTRAINT IF EXISTS app_projects_tracking_needs_end_check,
    DROP CONSTRAINT IF EXISTS app_threads_tracking_needs_end_check;

ALTER TABLE app_projects
    DROP COLUMN state,
    DROP COLUMN current_status,
    DROP COLUMN current_status_at,
    DROP COLUMN current_status_by,
    DROP COLUMN current_status_refs,
    DROP COLUMN last_looked_at;

UPDATE app_projects SET is_adding_automatic = true WHERE is_tracking;

ALTER TABLE app_projects
    ADD CONSTRAINT app_projects_tracking_check
        CHECK (NOT is_tracking OR (goal IS NOT NULL AND is_adding_automatic));
