-- 0173_wiki_queue
--
-- The wiki maintainer's night (agents/plan/wiki-maintainer-plan.md,
-- section 3). Once a night the skill gathers every article whose evidence
-- moved, and every project with records and no story yet, and asks the Lite
-- slot which are worth writing. Its picks wait here, in the judge's order,
-- and each run of the night takes the top one, until the night's cap is
-- written.
--
-- A table of its own rather than columns on `wiki_articles`: a project with
-- no story has no article row, and its first story is queued like any
-- revision.
--
-- `reason` is the judge's sentence on what a write would change. It goes
-- into the hand-over, so the writer knows why it was woken. `is_first` marks
-- a first article, which the night's cap gives a share of its slots.

CREATE TABLE app_wiki_queue (
    subject_type text        NOT NULL,
    subject_id   text        NOT NULL,
    is_first     boolean     NOT NULL,
    reason       text        NOT NULL,
    rank         integer     NOT NULL,
    judged_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (subject_type, subject_id)
);
