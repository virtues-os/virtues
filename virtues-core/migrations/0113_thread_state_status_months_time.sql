-- 0113_thread_state_status_months_time
--
-- The thread page and sidebar of agents/plan/threads-plan.md (2026-11-27).
--
-- A thread's lifecycle becomes one column. Until now it was three that had to
-- agree: `archived_at` (open or ended), `outcome` (finished or dropped) and
-- `is_backlog` (active or parked). `state` is one of active, background,
-- finished or dropped. Backlog folds into background (owner, 2026-11-27).
-- `archived_at` stays as the time a thread ended, and the check below keeps it
-- in step with `state`.
--
-- The written status keeps its name (`current_status`, `current_status_at`)
-- and gains who wrote it and what it cites. `months` holds the paragraph your
-- server writes for each closed month. `answers_from` is how far a thread's
-- chat reaches: 0 is only the thread's items, 1 is everything with no boost,
-- and 0.5, the default, is everything with the thread's items ranked first.
-- `is_suggesting` and `last_looked_at` are for the morning pass
-- (agents/plan/thread-agent-plan.md).
--
-- `is_listed` is dropped: nothing has read it since listed and unlisted
-- threads were removed.
--
-- `app_thread_time` holds spans of time spent in the app on a thread's tabs,
-- which the week adds as time spent.
--
-- A release from before this one reads `is_backlog` and `outcome`. After
-- `virtues rollback` to one of those releases, the thread list and thread
-- pages fail to load until the box upgrades again. Chats, pages and tasks are
-- unaffected.

ALTER TABLE app_threads
    ADD COLUMN state text NOT NULL DEFAULT 'active';

UPDATE app_threads SET state = CASE
    WHEN archived_at IS NOT NULL AND outcome = 'dropped' THEN 'dropped'
    WHEN archived_at IS NOT NULL THEN 'finished'
    WHEN is_backlog THEN 'background'
    ELSE 'active'
END;

ALTER TABLE app_threads
    ADD CONSTRAINT app_threads_state_check
        CHECK (state IN ('active', 'background', 'finished', 'dropped')),
    ADD CONSTRAINT app_threads_state_ended_check
        CHECK ((archived_at IS NOT NULL) = (state IN ('finished', 'dropped')));

ALTER TABLE app_threads
    DROP COLUMN outcome,
    DROP COLUMN is_backlog,
    DROP COLUMN is_listed;

ALTER TABLE app_threads
    ADD COLUMN current_status_by text
        CONSTRAINT app_threads_status_by_check CHECK (current_status_by IN ('you', 'server')),
    ADD COLUMN current_status_refs jsonb NOT NULL DEFAULT '[]'::jsonb,
    ADD COLUMN months jsonb NOT NULL DEFAULT '{}'::jsonb,
    ADD COLUMN answers_from real NOT NULL DEFAULT 0.5
        CONSTRAINT app_threads_answers_from_check CHECK (answers_from >= 0 AND answers_from <= 1),
    ADD COLUMN is_suggesting boolean NOT NULL DEFAULT true,
    ADD COLUMN last_looked_at timestamptz;

-- Every status written before this migration was written by the owner.
UPDATE app_threads SET current_status_by = 'you'
    WHERE current_status IS NOT NULL AND current_status <> '';

CREATE INDEX idx_app_threads_state ON app_threads (state) WHERE deleted_at IS NULL;

CREATE TABLE app_thread_time (
    id bigserial PRIMARY KEY,
    thread_id text NOT NULL REFERENCES app_threads(id) ON DELETE CASCADE,
    device_id text NOT NULL,
    started_at timestamptz NOT NULL,
    ended_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT app_thread_time_span_check CHECK (ended_at > started_at),
    CONSTRAINT app_thread_time_key UNIQUE (thread_id, device_id, started_at)
);

CREATE INDEX idx_app_thread_time_thread_started ON app_thread_time (thread_id, started_at);
