-- 0159_add_seen_marks
--
-- What you have seen, for the sidebar's two dots
-- (agents/plan/sidebar-new-chat-plan.md, step 7).
--
-- `app_project_seen` is when you last opened each project's page. A
-- project with Virtues Tracking on shows a dot while your server has filed
-- something into it after that. Its own table, as `app_chat_seen` is, so
-- opening a project does not touch the project's `updated_at`. Existing
-- projects are marked seen now, so an upgrade lights no dot.
--
-- `app_inbox_seen` is one row: the keys of the Inbox items your server
-- raised that were showing when you last opened the Inbox, and when. The
-- Inbox shows a dot while an item of your server's is showing whose key is
-- not among them. The app builds the Inbox's list, so it sends the keys.
-- With no row you have never opened the Inbox since this change, and the
-- app takes what is showing as seen.

CREATE TABLE app_project_seen (
    project_id text PRIMARY KEY REFERENCES app_projects(id) ON DELETE CASCADE,
    seen_at timestamptz NOT NULL DEFAULT now()
);

INSERT INTO app_project_seen (project_id, seen_at)
SELECT id, now() FROM app_projects
ON CONFLICT (project_id) DO NOTHING;

CREATE TABLE app_inbox_seen (
    id boolean PRIMARY KEY DEFAULT true CHECK (id),
    keys text[] NOT NULL DEFAULT '{}',
    seen_at timestamptz NOT NULL DEFAULT now()
);
