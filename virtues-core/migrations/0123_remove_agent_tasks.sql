-- 0123_remove_agent_tasks
--
-- Tasks are the owner's to-do list only. A task assigned to the assistant
-- (a request, worked in the background) and the row that stood for a skill
-- with a schedule (a task that repeats) are gone; work the server does on a
-- schedule is a skill (agents/plan/applet-removal-plan.md, "Removing agent
-- tasks").
--
-- Every such task is deleted with its history, links and reminders, which
-- cascade. The work chats requests ran in are marked deleted, so they do not
-- appear in the chat list once nothing hides them there.
UPDATE app_chats SET deleted_at = now()
 WHERE deleted_at IS NULL
   AND id IN (SELECT chat_id FROM app_tasks WHERE chat_id IS NOT NULL AND assignee = 'assistant');
DELETE FROM app_tasks WHERE assignee = 'assistant' OR applet_id IS NOT NULL;

ALTER TABLE app_tasks
    DROP COLUMN assignee,
    DROP COLUMN result,
    DROP COLUMN result_url,
    DROP COLUMN chat_id,
    DROP COLUMN next_run_at,
    DROP COLUMN attempts,
    DROP COLUMN applet_id;

ALTER TABLE app_tasks DROP CONSTRAINT app_tasks_status_check;
ALTER TABLE app_tasks ADD CONSTRAINT app_tasks_status_check
    CHECK (status IN ('open', 'active', 'done', 'dismissed'));

ALTER TABLE app_assistant_profile
    DROP COLUMN request_run_limit_micros,
    DROP COLUMN request_day_limit_micros;
