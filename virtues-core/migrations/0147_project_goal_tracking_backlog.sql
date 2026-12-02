-- 0147_project_goal_tracking_backlog
--
-- The project model of 2026-12-01 (agents/plan/threads-plan.md, "The model
-- from 2026-12-01"). The table keeps the name `app_threads` until the rename
-- slice; what it holds is a project.
--
-- `goal` is what a project aims for, in the person's words. It is optional.
-- A project with a goal can be finished; one without can only be archived.
-- `instructions` stays the description.
--
-- `is_tracking` is Virtues Tracking. It replaces `is_suggesting`, which was
-- on for every project. Tracking starts off, and the server turns it on when
-- a project has both a goal and a target (`target_on`, `target_span`), which
-- is the end tracking works toward. The check keeps a tracked project from
-- losing either. The morning pass runs only where it is on.
--
-- The state `background`, which nothing has set since it left the app,
-- becomes `backlog`: a project not started.

ALTER TABLE app_threads
    ADD COLUMN goal text,
    ADD COLUMN is_tracking boolean NOT NULL DEFAULT false,
    DROP COLUMN is_suggesting;

ALTER TABLE app_threads
    ADD CONSTRAINT app_threads_tracking_needs_end_check
        CHECK (NOT is_tracking OR (goal IS NOT NULL AND target_on IS NOT NULL));

ALTER TABLE app_threads
    DROP CONSTRAINT app_threads_state_check;

UPDATE app_threads SET state = 'backlog' WHERE state = 'background';

ALTER TABLE app_threads
    ADD CONSTRAINT app_threads_state_check
        CHECK (state IN ('backlog', 'active', 'finished', 'archived'));
