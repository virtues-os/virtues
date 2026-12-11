-- 0162_drop_project_adding_switch
--
-- Records reach every project, so the switch that decided it goes
-- (agents/plan/project-story-plan.md, build order step 2).
--
-- `app_projects.is_adding_automatic` was the Smart folder switch: your
-- server filed records only into a project that had it on. Now your server
-- files the records that are clearly about a project into every project
-- that is not archived, and nothing reads the column.
--
-- Virtues Tracking needed the switch on. It now needs only a goal, so the
-- check on the table is replaced before the column is dropped.

ALTER TABLE app_projects DROP CONSTRAINT app_projects_tracking_check;
ALTER TABLE app_projects ADD CONSTRAINT app_projects_tracking_check
    CHECK (NOT is_tracking OR goal IS NOT NULL);
ALTER TABLE app_projects DROP COLUMN is_adding_automatic;
