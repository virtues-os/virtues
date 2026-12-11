-- What you told your Inbox from an item's ⋯ menu (`api::inbox`, and
-- agents/plan/inbox-tasks-threads-plan.md, slice 6): "Don't bring messages
-- from Maya", "Don't bring mail for Moving", "Don't bring invites".
--
-- A rule names a kind of item (`message`, `email`, `invite`) and narrows it
-- by any of: the person (`person_id`), the sender as the message carries it
-- when your server does not know the person (`sender`), and the thread the
-- item sits in (`thread_id`). With none of the three it covers the whole
-- kind. An item that matches a rule does not come to the Inbox. Settings
-- lists the rules, newest first, and removing one is the Undo.
CREATE TABLE app_inbox_rules (
    id text PRIMARY KEY,
    kind text NOT NULL CHECK (kind IN ('message', 'email', 'invite')),
    person_id text,
    sender text,
    thread_id text REFERENCES app_threads(id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now()
);
