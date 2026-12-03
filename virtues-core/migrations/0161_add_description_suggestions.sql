-- 0161_add_description_suggestions
--
-- A suggestion to update a project's description
-- (agents/plan/project-page-plan.md, "Settled on 2026-12-03").
--
-- Your server drafts a description once and never rewrites it. When you
-- take several records your server added out of a project and they have
-- something in common, it asks once in the Inbox whether to stop adding
-- records like them. Accepting writes the description it proposed. That is
-- a new kind of suggestion, `description`.
--
-- `app_project_removals.asked_at` is when your server last considered a
-- removal for that question, so one removal is considered once. Removals
-- from before this migration are marked considered: the question is about
-- what you take out from now on.

ALTER TABLE app_project_removals ADD COLUMN asked_at timestamptz;
UPDATE app_project_removals SET asked_at = now();

ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_kind_check;
ALTER TABLE app_suggestions ADD CONSTRAINT app_suggestions_kind_check
    CHECK (kind IN ('task', 'who', 'description'));
