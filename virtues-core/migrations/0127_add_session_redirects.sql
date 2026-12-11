-- 0127_add_session_redirects
--
-- What the conversation page needs from message sessions. See
-- agents/plan/sessions-plan.md, slice 3.
--
-- wiki_session_redirects: when a re-cut merges two sessions, the one with
-- more members keeps its id and the other id points here at it, so a link or
-- a thread item to the old id still opens the conversation. A redirect is
-- removed when the session it points at is gone, and moved when that session
-- merges again, so there are no chains.
--
-- is_title_yours: you renamed the conversation. Your title is kept through
-- every re-cut, and the Lite call never writes over it.
--
-- opened_at: when you first opened the conversation's page. A closed session
-- that grows (a backfill) is titled again only while it has not been opened,
-- so a title you have read does not change under you.

CREATE TABLE public.wiki_session_redirects (
    from_ontology text NOT NULL,
    from_id       text NOT NULL,
    to_id         text NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),

    PRIMARY KEY (from_ontology, from_id)
);

CREATE INDEX wiki_session_redirects_to_idx ON public.wiki_session_redirects (from_ontology, to_id);

ALTER TABLE public.data_message_session
    ADD COLUMN is_title_yours boolean NOT NULL DEFAULT false,
    ADD COLUMN opened_at timestamptz;
