-- A suggestion your server made withdraws itself once life settles it
-- (agents/plan/inbox-tasks-threads-plan.md, slice 5): you added the task
-- yourself, you filed the record yourself, the thread ended, or its moment
-- passed. `withdrawn` is a fourth way a suggestion ends, beside accepted and
-- dismissed, and `withdrawn_reason` says which in one sentence, for the
-- thread's page.
--
-- An older release reads only open suggestions, so a withdrawn row is
-- invisible to it after a rollback.
ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_status_check;
ALTER TABLE app_suggestions ADD CONSTRAINT app_suggestions_status_check
    CHECK (status IN ('open', 'accepted', 'dismissed', 'withdrawn'));
ALTER TABLE app_suggestions ADD COLUMN withdrawn_reason text;
