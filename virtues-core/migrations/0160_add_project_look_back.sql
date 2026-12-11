-- 0160_add_project_look_back
--
-- Smart folder's look back over earlier records
-- (agents/plan/project-page-plan.md, "Smart folder is set up in a short
-- exchange").
--
-- The first time Smart folder is set up for a project, the person says how
-- far back your server looks, and it adds the earlier records that fit.
-- `look_back` is that choice, `look_back_asked_at` is when they made it,
-- and `looked_back_at` is when the look back finished. A project with
-- `look_back` empty has never been set up, so its page offers to.
-- `look_back_tried_at` is when a run last started, so two runs do not work
-- on one project at once and a run the server lost is started again.
--
-- A project that already has Smart folder on keeps it. Its page offers the
-- look back once, and nothing earlier is added until the person starts it.

ALTER TABLE app_projects
    ADD COLUMN look_back text,
    ADD COLUMN look_back_asked_at timestamptz,
    ADD COLUMN look_back_tried_at timestamptz,
    ADD COLUMN looked_back_at timestamptz,
    ADD CONSTRAINT app_projects_look_back_check
        CHECK (look_back IN ('today', 'months_3', 'year', 'all')),
    ADD CONSTRAINT app_projects_look_back_asked_check
        CHECK ((look_back IS NULL) = (look_back_asked_at IS NULL)),
    ADD CONSTRAINT app_projects_looked_back_check
        CHECK (looked_back_at IS NULL OR look_back IS NOT NULL);
