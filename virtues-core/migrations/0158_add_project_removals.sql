-- 0158_add_project_removals
--
-- Your server never suggests adding a record to a project (owner,
-- 2026-12-02): Smart folder adds it, or nothing does. So the `file` kind of
-- suggestion goes, and its rows with it.
--
-- One job the kind did stays. When you take something your server filed out
-- of a project, your server remembers it so it does not file it there again.
-- That was stored as a set-aside `file` suggestion. It is now a row in
-- `app_project_removals`: the project and the page you took out, where a page
-- is a conversation or browsing session without the exchange part
-- (`/conversation/<id>`).
--
-- The rows carried over are the ones you set aside: what you took out, and a
-- suggestion to file something that you answered with "Not now". Open
-- suggestions to file leave the Inbox.

CREATE TABLE app_project_removals (
    project_id text NOT NULL REFERENCES app_projects(id) ON DELETE CASCADE,
    url text NOT NULL CHECK (btrim(url) <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (project_id, url)
);

INSERT INTO app_project_removals (project_id, url, created_at)
SELECT project_id, split_part(payload->>'route', '?', 1), coalesce(decided_at, created_at)
  FROM app_suggestions
 WHERE kind = 'file' AND status = 'dismissed'
   AND project_id IS NOT NULL
   AND btrim(split_part(coalesce(payload->>'route', ''), '?', 1)) <> ''
ON CONFLICT DO NOTHING;

DELETE FROM app_suggestions WHERE kind = 'file';

ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_kind_check;

ALTER TABLE app_suggestions
    ADD CONSTRAINT app_suggestions_kind_check CHECK (kind IN ('task', 'who'));
