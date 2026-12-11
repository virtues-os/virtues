-- 0133_add_skill_taken
--
-- Rows a skill's data trigger took outside its ordinary order
-- (agents/plan/spoken-capture-plan.md, "Step 1 in detail").
--
-- A data trigger (`trigger: new <table>`) hands rows to a run by moving
-- `app_skills.watched_through` forward, and it only takes rows written at
-- least a minute ago, because a row's `created_at` is when its transaction
-- began and it may commit later. Two things need a record of single rows:
--
--   - A row taken early. When a run ends having written something, the
--     scheduler lets waiting skills take the new rows at once. Each is
--     remembered here, so the ordinary poll leaves it out when
--     `watched_through` reaches it, and no row goes to a skill twice.
--   - A row given back. A run that fails, or stops on its spending limit,
--     gives its rows back (`is_waiting`), and the next run takes them again.
--     `attempts` counts the runs that took the row; after three it is left.
--
-- A row here is removed once `watched_through` has passed it and it is not
-- waiting, so the table stays as small as what is in flight.
--
-- A run can also be started by another skill's run ending
-- (`trigger: after <skill>`), so `after` joins the triggers a run row may
-- name.
--
-- Rolling back to an older release: that release ignores the table, and
-- rows waiting for another try are not retried by it. It never starts a run
-- on `after`, and it reads the run rows that say so.

CREATE TABLE app_skill_taken (
    skill_id text NOT NULL REFERENCES app_skills(id) ON DELETE CASCADE,
    row_id text NOT NULL,
    row_created_at timestamptz NOT NULL,
    attempts integer NOT NULL DEFAULT 1 CHECK (attempts >= 1),
    is_waiting boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (skill_id, row_id)
);

CREATE INDEX idx_app_skill_taken_waiting ON app_skill_taken (skill_id) WHERE is_waiting;

ALTER TABLE app_skill_runs DROP CONSTRAINT app_skill_runs_trigger_check;
ALTER TABLE app_skill_runs
    ADD CONSTRAINT app_skill_runs_trigger_check
    CHECK (trigger IN ('cron', 'manual', 'tool', 'api', 'webhook', 'message', 'data', 'after'));
