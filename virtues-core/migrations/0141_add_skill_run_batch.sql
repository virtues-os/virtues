-- Two things a run keeps on its row (agents/plan/semantic-resolution-plan.md,
-- "What the audit of 2026-11-30 found").
--
-- `batch`: the rows a data trigger handed to the run, while it goes. A run
-- that ends gives its rows back itself when it fails. A run cut off by a
-- restart never ends, and its rows had already been passed by the skill's
-- watermark, so they were lost. On boot the server gives back the rows of
-- every run still marked running, then marks it interrupted.
--
-- `said_source`: for a run started by something said aloud, the recording it
-- was heard in. A run that hears a request and fails is tried again, and the
-- second try must not start the same skill a second time for the same words.
ALTER TABLE app_skill_runs ADD COLUMN batch jsonb;
ALTER TABLE app_skill_runs ADD COLUMN said_source text;
CREATE INDEX idx_app_skill_runs_said_source ON app_skill_runs (skill_id, said_source) WHERE said_source IS NOT NULL;
