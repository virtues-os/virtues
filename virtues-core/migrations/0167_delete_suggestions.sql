-- Deleting a suggestion. You can delete a suggested task, a question or a
-- suggested project from the Inbox. The row stays with status `deleted` so
-- your server does not suggest the same thing again, but its words go: the
-- sentence, name and brief are emptied, each evidence line keeps only the
-- route of the record it rests on, and a suggested task's key becomes a
-- hash of itself (`api::suggestions::delete`).
--
-- A deleted row holds no sentence and evidence lines with no text, so the
-- checks that refuse those apply to every other status.
--
-- An older release reads only open suggestions, so a deleted row is
-- invisible to it after a rollback.
ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_status_check;
ALTER TABLE app_suggestions ADD CONSTRAINT app_suggestions_status_check
    CHECK (status IN ('open', 'accepted', 'dismissed', 'withdrawn', 'deleted'));

ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_sentence_check;
ALTER TABLE app_suggestions ADD CONSTRAINT app_suggestions_sentence_check
    CHECK (status = 'deleted' OR btrim(sentence) <> '');

ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_evidence_check;
ALTER TABLE app_suggestions ADD CONSTRAINT app_suggestions_evidence_check
    CHECK (jsonb_typeof(evidence) = 'array' AND (status = 'deleted' OR jsonb_array_length(evidence) > 0));

-- The table was created as app_thread_suggestions. Its status check carries
-- the old name or the new one, depending on how the database was built.
ALTER TABLE app_project_suggestions DROP CONSTRAINT IF EXISTS app_thread_suggestions_status_check;
ALTER TABLE app_project_suggestions DROP CONSTRAINT IF EXISTS app_project_suggestions_status_check;
ALTER TABLE app_project_suggestions ADD CONSTRAINT app_project_suggestions_status_check
    CHECK (status IN ('open', 'accepted', 'dismissed', 'deleted'));
