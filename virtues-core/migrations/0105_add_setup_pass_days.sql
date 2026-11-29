-- 0105_add_setup_pass_days
--
-- Where the one-time setup pass (`api::setup_pass`) is with the days it
-- writes, and whether it has asked for thread suggestions yet.
--
-- The pass writes a page for each of the last 14 finished days. It makes one
-- row per day when it starts, so a pass that resumes after a restart or after
-- midnight writes the same days it started with. `state` is:
--   waiting  the pass has not reached the day yet
--   writing  the pass is writing the day now
--   written  the day has its page
--   skipped  the pass left the day without a page: too little to write from,
--            or the writer did not write it. The Meet yourself page leaves
--            the day out.
-- `outcome` is the writer's word for what happened (`NarrateOutcome::label`,
-- or `error`), for whoever looks into why a day has no page.
--
-- `app_user_profile.setup_pass_suggested_at` is when the pass finished asking
-- for thread suggestions, whether or not any came back. A restart does not
-- ask again.

CREATE TABLE app_setup_pass_days (
    date date PRIMARY KEY,
    state text NOT NULL DEFAULT 'waiting'
        CHECK (state IN ('waiting', 'writing', 'written', 'skipped')),
    outcome text,
    updated_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE app_user_profile ADD COLUMN setup_pass_suggested_at timestamptz;
