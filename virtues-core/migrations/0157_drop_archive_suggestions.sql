-- 0157_drop_archive_suggestions
--
-- Your server never suggests archiving a project (owner, 2026-12-02).
-- Archiving is an action only the person takes, so the `archive` kind of
-- suggestion goes. Nothing has made one since the morning pass was removed.
--
-- Its rows go too, open or decided. A decided one only kept the same
-- suggestion from being made twice, and none will be made again.

DELETE FROM app_suggestions WHERE kind = 'archive';

ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_kind_check;

ALTER TABLE app_suggestions
    ADD CONSTRAINT app_suggestions_kind_check CHECK (kind IN ('task', 'file', 'who'));
