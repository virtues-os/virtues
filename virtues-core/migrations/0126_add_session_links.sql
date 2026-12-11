-- 0126_add_session_links
--
-- Links between sessions, and when a session's title was last asked for. See
-- agents/plan/sessions-plan.md, slice 2.
--
-- A link joins two sessions of any kind. `continues` says the later one picks
-- up the subject of the earlier one; chains of them are a conversation's arc.
-- `made_by` says who made it: you, a rule, or the model that titled the later
-- session. `reason` is one sentence written from both sessions' words, so a
-- re-cut that drops either session's title clears it, and removing either
-- session removes the link (sessionize::messages). There is no foreign key
-- because the two ends can live in different session tables.
--
-- It is `wiki_`, like wiki_refs: a link is derived from records, not observed.

CREATE TABLE public.wiki_session_links (
    id            text PRIMARY KEY,
    from_ontology text NOT NULL,
    from_id       text NOT NULL,
    to_ontology   text NOT NULL,
    to_id         text NOT NULL,
    kind          text NOT NULL,
    reason        text,
    made_by       text NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT wiki_session_links_kind_check CHECK (kind IN ('continues')),
    CONSTRAINT wiki_session_links_made_by_check CHECK (made_by IN ('you', 'rule', 'model')),
    CONSTRAINT wiki_session_links_not_self CHECK (from_ontology <> to_ontology OR from_id <> to_id),
    CONSTRAINT wiki_session_links_pair_key UNIQUE (from_ontology, from_id, to_ontology, to_id, kind)
);

CREATE INDEX wiki_session_links_to_idx ON public.wiki_session_links (to_ontology, to_id);

-- When the Lite slot was last asked to title this session and did not. A
-- session is asked again a day later, so one that always fails costs one call
-- a day, not one every pass. A re-cut writes the row fresh, which clears it.
ALTER TABLE public.data_message_session ADD COLUMN summary_tried_at timestamptz;
