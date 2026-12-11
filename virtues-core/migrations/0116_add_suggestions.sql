-- 0116_add_suggestions
--
-- Suggestions from the morning pass (agents/plan/thread-agent-plan.md,
-- slice 1). Each morning the pass reads a thread and may suggest one change
-- for you to accept with one tap: add a task, file a record into the thread,
-- or archive a thread that has gone quiet. Accepting does the change;
-- "Not now" sets the suggestion aside.
--
-- `key` is built by the server from the kind, the thread and what the
-- suggestion is about, never by the model. It is unique across every status,
-- so a suggestion you accepted or set aside is never made again, and the
-- pass cannot repeat itself from one morning to the next.
--
-- `evidence` is a list of {text, route}, one per record the suggestion rests
-- on, and may not be empty: every suggestion names its source.
-- `payload` is what accepting does: a task's title and day, or the route of
-- the record to file. `until` is when the suggestion stops mattering; past
-- it, the Inbox no longer lists it.
--
-- `app_assistant_profile.is_suggesting` is the switch in Settings that turns
-- the morning pass off for every thread. Each thread has its own
-- (`app_threads.is_suggesting`, migration 0113).

CREATE TABLE app_suggestions (
    id text PRIMARY KEY,
    key text NOT NULL,
    kind text NOT NULL CHECK (kind IN ('task', 'file', 'archive')),
    thread_id text NOT NULL REFERENCES app_threads(id) ON DELETE CASCADE,
    sentence text NOT NULL CHECK (btrim(sentence) <> ''),
    evidence jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'array' AND jsonb_array_length(evidence) > 0),
    payload jsonb NOT NULL DEFAULT '{}'::jsonb,
    status text NOT NULL DEFAULT 'open'
        CHECK (status IN ('open', 'accepted', 'dismissed')),
    until timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    decided_at timestamptz,
    CONSTRAINT app_suggestions_decided_check CHECK ((status = 'open') = (decided_at IS NULL))
);

CREATE UNIQUE INDEX idx_app_suggestions_key ON app_suggestions (key);

CREATE INDEX idx_app_suggestions_open
    ON app_suggestions (thread_id, created_at)
    WHERE status = 'open';

ALTER TABLE app_assistant_profile
    ADD COLUMN is_suggesting boolean NOT NULL DEFAULT true;
