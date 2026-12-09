-- 0174_subject_looks
--
-- What the wiki maintainer's night remembers about subjects with no article
-- (agents/plan/wiki-maintainer-plan.md, section 4). A person, place,
-- organization or year that clears its bar is shown to the night's judge.
-- A subject it leaves is shown again only when its count doubles, or when a
-- burst of conversations or a trip brings it back, so a person messaged
-- every day is not judged every night. `measure` is the bar's count when it
-- was last looked at: distinct days for a person, place or year, distinct
-- months for a merchant.
--
-- `removed_at` is set when you delete a subject's article. A removed
-- subject is never nominated again; pressing Write on its page asks again
-- and clears it.
--
-- The night's queue keeps the measure of each nominee it holds, so the look
-- is recorded when the nominee is handed to the writer, not when it is
-- picked: a pick the night's cap had no room for is judged again.

CREATE TABLE app_subject_looks (
    subject_type text        NOT NULL,
    subject_id   text        NOT NULL,
    measure      integer     NOT NULL DEFAULT 0,
    looked_at    timestamptz NOT NULL DEFAULT now(),
    removed_at   timestamptz,
    PRIMARY KEY (subject_type, subject_id)
);

ALTER TABLE app_wiki_queue ADD COLUMN look_measure integer;
