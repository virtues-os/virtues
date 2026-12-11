-- 0137_add_browsing_sessions
--
-- Browsing: a run of page visits, cut where you stopped browsing for 30
-- minutes or another app held your attention for a while
-- (`sessionize::browsing`). See agents/plan/sessions-plan.md, slice 8. People
-- see it as "Browsing" (the project owner, 2026-11-30).
--
-- No model reads it (the project owner, 2026-11-30: "No model"), so it has
-- no summary columns. It is named by its time ("Browsing, Tuesday evening")
-- and its most visited sites (`domains`), unless you rename it. `content` is
-- its page titles and sites in order, for search on the server.
--
-- Members are the visits in its span. Ids are minted once and carried by
-- overlap, like every session kind.

CREATE TABLE public.data_browsing_session (
    id              text PRIMARY KEY,
    started_at      timestamptz NOT NULL,
    ended_at        timestamptz NOT NULL,
    member_count    integer NOT NULL,
    domains         text[] NOT NULL DEFAULT '{}',
    content         text NOT NULL DEFAULT '',
    title           text,
    is_title_yours  boolean NOT NULL DEFAULT false,
    opened_at       timestamptz,
    is_open         boolean NOT NULL DEFAULT true,
    closed_by       text,
    source_table    text NOT NULL DEFAULT 'data_browsing_session',
    source_provider text NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT data_browsing_session_span_check CHECK (ended_at >= started_at),
    -- Why it ended: a long gap with no page, or another app holding focus.
    CONSTRAINT data_browsing_session_closed_by_check
        CHECK (closed_by IS NULL OR closed_by IN ('gap', 'app'))
);

CREATE INDEX data_browsing_session_started_at_idx ON public.data_browsing_session (started_at);
