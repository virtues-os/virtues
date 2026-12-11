-- 0139_suggestions_without_a_thread
--
-- A suggestion may belong to no thread (agents/plan/spoken-capture-plan.md,
-- slice 6).
--
-- Until now every suggestion came from a pass over one thread, so
-- `app_suggestions.thread_id` was required. A skill that listens to what you
-- say can be unsure whether something was a request, and what it heard is
-- about no thread you have. It offers the task as a suggestion with the
-- recording it rests on, and the Inbox lists it beside the others.
--
-- The key stays unique across every status. A suggestion with no thread has
-- an empty thread in its key (`task::call the vet`), so the same task is
-- never offered twice.
--
-- Rolling back to an older release: that release reads `thread_id` as
-- required and joins each suggestion to its thread, so it does not list a
-- suggestion with none. Nothing is lost; the rows show again after the
-- upgrade.

ALTER TABLE app_suggestions ALTER COLUMN thread_id DROP NOT NULL;

CREATE INDEX idx_app_suggestions_no_thread
    ON app_suggestions (created_at)
    WHERE thread_id IS NULL;
