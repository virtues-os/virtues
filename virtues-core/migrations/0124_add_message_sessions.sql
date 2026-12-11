-- 0124_add_message_sessions
--
-- Message conversations and the exchanges inside them, derived from
-- data_communication_message by `sessionize::messages`. See
-- agents/plan/sessions-plan.md, slice 1.
--
-- A message session is one conversation-day: the messages of one conversation
-- between two nights. It splits at a recorded sleep start between two
-- messages, or at 4am in your time zone on a night with no sleep recorded.
-- Membership is a rule, not a stored list: a message belongs to the session
-- with its conversation_id whose span holds its time. Sessions of one
-- conversation never overlap.
--
-- Ids are minted once and carried across every re-cut by the members two
-- sessions share, so a link to a session survives backfill and deletions.
-- They are never derived from times or from the first member.
--
-- title, summary, summary_model and summarized_at stay NULL until the Lite
-- slot writes them (slice 2). member_count is for the model and is never shown
-- on a page.
--
-- Neither table has source_stream_id: both are rebuilt from messages, so a
-- deletion removes the messages and these rows follow (api/deletions.rs).

CREATE TABLE public.data_message_session (
    id               text PRIMARY KEY,
    conversation_id  text NOT NULL,
    is_group_message boolean NOT NULL DEFAULT false,
    started_at       timestamptz NOT NULL,
    ended_at         timestamptz NOT NULL,
    member_count     integer NOT NULL,
    participant_ids  text[] NOT NULL DEFAULT '{}',
    content          text NOT NULL DEFAULT '',
    title            text,
    summary          text,
    summary_model    text,
    summarized_at    timestamptz,
    is_open          boolean NOT NULL DEFAULT true,
    closed_by        text,
    source_table     text NOT NULL DEFAULT 'data_message_session',
    source_provider  text NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT data_message_session_span_check CHECK (ended_at >= started_at),
    -- Why a closed session closed: a recorded sleep start, or the 4am fallback.
    CONSTRAINT data_message_session_closed_by_check
        CHECK (closed_by IS NULL OR closed_by IN ('sleep', 'night'))
);

CREATE INDEX data_message_session_conversation_idx
    ON public.data_message_session (conversation_id, started_at);
CREATE INDEX data_message_session_started_at_idx
    ON public.data_message_session (started_at);

-- An exchange is a stretch of back and forth inside a session, cut where a gap
-- between two messages (reactions left out) passes the exchange gap. One table
-- serves every conversation kind; `session_ontology` names the parent's kind.
-- Membership is the parent's members inside the exchange's span.
CREATE TABLE public.data_session_exchange (
    id               text PRIMARY KEY,
    session_ontology text NOT NULL,
    session_id       text NOT NULL,
    ordinal          integer NOT NULL,
    started_at       timestamptz NOT NULL,
    ended_at         timestamptz NOT NULL,
    member_count     integer NOT NULL,
    heading          text,
    source_table     text NOT NULL DEFAULT 'data_session_exchange',
    source_provider  text NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT data_session_exchange_span_check CHECK (ended_at >= started_at),
    CONSTRAINT data_session_exchange_ontology_check
        CHECK (session_ontology IN ('message_session')),
    CONSTRAINT data_session_exchange_order_key UNIQUE (session_ontology, session_id, ordinal)
);

CREATE INDEX data_session_exchange_session_idx
    ON public.data_session_exchange (session_id);
