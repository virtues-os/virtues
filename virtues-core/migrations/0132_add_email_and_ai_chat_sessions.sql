-- 0132_add_email_and_ai_chat_sessions
--
-- Email conversations and AI chat conversations: the two kinds whose source
-- already says what belongs together. See agents/plan/sessions-plan.md,
-- slice 6.
--
-- data_email_session is one email thread (conversation_id is the Gmail
-- threadId or the Outlook conversationId). For now a thread is always one
-- conversation; whether a thread revived after a long gap becomes a new one
-- waits for measurements (the project owner, 2026-11-30: "Measure first").
-- `is_automated` marks a thread only automated senders wrote to, which gets a
-- row and no title or summary from the Lite slot.
--
-- data_ai_chat_session is one chat imported from another assistant
-- (data_content_conversation, grouped by conversation_id). Each question and
-- the answers to it are one exchange, so data_session_exchange now also takes
-- 'ai_chat_session'.
--
-- Both have the columns every session kind shares, and like the others no
-- source_stream_id: they are rebuilt from their members, and a deletion of a
-- member re-cuts them.

CREATE TABLE public.data_email_session (
    id               text PRIMARY KEY,
    conversation_id  text NOT NULL,
    subject          text,
    is_automated     boolean NOT NULL DEFAULT false,
    started_at       timestamptz NOT NULL,
    ended_at         timestamptz NOT NULL,
    member_count     integer NOT NULL,
    participant_ids  text[] NOT NULL DEFAULT '{}',
    content          text NOT NULL DEFAULT '',
    title            text,
    summary          text,
    summary_model    text,
    summarized_at    timestamptz,
    summary_tried_at timestamptz,
    is_open          boolean NOT NULL DEFAULT true,
    closed_by        text,
    is_title_yours   boolean NOT NULL DEFAULT false,
    opened_at        timestamptz,
    source_table     text NOT NULL DEFAULT 'data_email_session',
    source_provider  text NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT data_email_session_span_check CHECK (ended_at >= started_at)
);

CREATE INDEX data_email_session_conversation_idx ON public.data_email_session (conversation_id, started_at);
CREATE INDEX data_email_session_started_at_idx ON public.data_email_session (started_at);

CREATE TABLE public.data_ai_chat_session (
    id               text PRIMARY KEY,
    conversation_id  text NOT NULL,
    started_at       timestamptz NOT NULL,
    ended_at         timestamptz NOT NULL,
    member_count     integer NOT NULL,
    participant_ids  text[] NOT NULL DEFAULT '{}',
    content          text NOT NULL DEFAULT '',
    title            text,
    summary          text,
    summary_model    text,
    summarized_at    timestamptz,
    summary_tried_at timestamptz,
    is_open          boolean NOT NULL DEFAULT true,
    closed_by        text,
    is_title_yours   boolean NOT NULL DEFAULT false,
    opened_at        timestamptz,
    source_table     text NOT NULL DEFAULT 'data_ai_chat_session',
    source_provider  text NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT data_ai_chat_session_span_check CHECK (ended_at >= started_at)
);

CREATE INDEX data_ai_chat_session_conversation_idx ON public.data_ai_chat_session (conversation_id, started_at);
CREATE INDEX data_ai_chat_session_started_at_idx ON public.data_ai_chat_session (started_at);

ALTER TABLE public.data_session_exchange DROP CONSTRAINT data_session_exchange_ontology_check;
ALTER TABLE public.data_session_exchange ADD CONSTRAINT data_session_exchange_ontology_check
    CHECK (session_ontology IN ('message_session', 'ai_chat_session'));
