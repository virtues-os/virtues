-- 0148_project_main_link
--
-- One column says what a project is mainly about (agents/plan/threads-plan.md,
-- "The model from 2026-12-01"). Until now two did: `thing_id`, the object a
-- project sat under, and `main_subject_url`, a person, place, organization or
-- object the person picked.
--
-- `thing_id` folds into the links. The object a project sat under becomes a
-- link of the project (`app_thread_items`), and the project's chosen main
-- link where it had none. `main_subject_url` stays as the main link the
-- person chose; where it is null the server reads the first subject linked,
-- and a project with no links is mainly about the person.

-- A main link chosen before this migration was never made a link.
INSERT INTO app_thread_items (thread_id, url)
SELECT id, main_subject_url FROM app_threads WHERE main_subject_url IS NOT NULL
ON CONFLICT (thread_id, url) DO NOTHING;

INSERT INTO app_thread_items (thread_id, url)
SELECT id, '/thing/' || thing_id FROM app_threads WHERE thing_id IS NOT NULL
ON CONFLICT (thread_id, url) DO NOTHING;

UPDATE app_threads SET main_subject_url = '/thing/' || thing_id
 WHERE thing_id IS NOT NULL AND main_subject_url IS NULL;

DROP INDEX IF EXISTS idx_app_projects_thing;
DROP INDEX IF EXISTS idx_app_threads_thing;

ALTER TABLE app_threads DROP COLUMN thing_id;
