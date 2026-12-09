-- 0170_wiki_maintainer_on_and_requests
--
-- The wiki maintainer is on for every server, and the Write button on a
-- person, place or organization page asks it for the first article
-- (agents/plan/wiki-maintainer-plan.md, decisions 1 and 6).
--
-- `enabled` turns on for every server. No server can tell a skill left off
-- as shipped from one switched off by choice, and the button needs the skill
-- to run. `SKILL.md` no longer says `enabled: "false"`, so a new server's row
-- starts on as well.
--
-- `app_article_requests` holds a first article someone asked for. The
-- subject has no article row yet, and none is made ahead of the write, so
-- the request needs a place of its own. A run takes the oldest request it
-- has not handed over, marks it handed over, and the article's creation
-- removes it. Pressing Write again clears `handed_over_at`, so a run that
-- wrote nothing can be asked again; a request is never retried on its own.

UPDATE app_skills SET enabled = true, updated_at = now() WHERE id = 'wiki-maintainer';

CREATE TABLE app_article_requests (
    subject_type   text        NOT NULL,
    subject_id     text        NOT NULL,
    requested_at   timestamptz NOT NULL DEFAULT now(),
    handed_over_at timestamptz,
    PRIMARY KEY (subject_type, subject_id)
);
