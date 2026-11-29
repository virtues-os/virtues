-- 0103_add_thread_suggestions
--
-- Threads your server suggests after Setup, and when the setup pass began.
--
-- A suggestion is a thread the person has not made yet: a name, a brief, and
-- the records it rests on. `evidence` is a list of {text, route, date}, one
-- per record, where `route` is the record's `/record/...` or `/page/...`
-- route and `date` is the person's local day it fell on. The person says yes
-- (`accepted`, and `thread_id` is the thread that made) or no (`dismissed`).
-- Nothing here makes a thread on its own.
--
-- `is_sensitive` marks one that touches health, intimacy, grief, family
-- conflict, money trouble or a habit the person may be trying to change. The
-- setup page keeps those closed until the person opens them.
--
-- `sort_order` is the order the model gave them in, so the page lists them
-- the same way every time it loads.
--
-- `app_user_profile.setup_pass_started_at` is when the one-time setup pass
-- began. NULL means it has not, so a restart does not run it twice.

CREATE TABLE app_thread_suggestions (
    id text PRIMARY KEY,
    name text NOT NULL,
    brief text NOT NULL DEFAULT '',
    evidence jsonb NOT NULL DEFAULT '[]'::jsonb,
    is_sensitive boolean NOT NULL DEFAULT false,
    status text NOT NULL DEFAULT 'open'
        CHECK (status IN ('open', 'accepted', 'dismissed')),
    thread_id text REFERENCES app_threads(id) ON DELETE SET NULL,
    source text NOT NULL DEFAULT 'setup' CHECK (source IN ('setup')),
    sort_order integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    decided_at timestamptz
);

CREATE INDEX idx_app_thread_suggestions_open
    ON app_thread_suggestions (sort_order)
    WHERE status = 'open';

ALTER TABLE app_user_profile ADD COLUMN setup_pass_started_at timestamptz;
