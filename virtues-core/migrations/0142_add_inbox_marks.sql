-- What you did with something waiting on you in the Inbox that has no row of
-- its own: a message, an email or an invite (`api::inbox`, and
-- agents/plan/inbox-tasks-threads-plan.md, slice 2).
--
-- `key` names the item and its last message, so a new message from the same
-- person is a new key and comes back in. `is_done` is Done: you answered it
-- somewhere your server cannot see. `remind_at` is Later: the item is out of
-- the Inbox until then.
CREATE TABLE app_inbox_marks (
    key text PRIMARY KEY,
    is_done boolean NOT NULL DEFAULT false,
    remind_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
