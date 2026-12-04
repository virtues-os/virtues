-- 0166_add_project_story_pass
--
-- What the editor last saw of a project when it looked at its story
-- (agents/plan/project-story-plan.md, the pass each night).
--
-- `story_fingerprint` is the project's records and goal as one hash, and
-- `story_checked_at` is when the editor last looked. A project whose
-- fingerprint has not moved is not handed to a model again, including one
-- the editor looked at and found nothing to write about. Without these it
-- would pay for the same answer every night.
--
-- Both are null for every project until the editor first looks.

ALTER TABLE app_projects
    ADD COLUMN story_fingerprint text,
    ADD COLUMN story_checked_at timestamptz;
