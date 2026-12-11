-- 0140_message_session_is_conversation
--
-- Every message belongs to a message session, but a session is only called a
-- conversation when two or more people spoke in it (the project owner,
-- 2026-11-30: "Yes, build that"). A code from a short number, an alert, or a
-- text you did not answer that day is one voice: it keeps its row, so "Part
-- of", deletion and membership work the same for every message, but it gets
-- no title, is not listed on a person's page, and is not indexed as a
-- conversation. Its messages are still found as messages.
--
-- `is_conversation` is written by the cut (`sessionize::messages`): the
-- distinct speakers among the session's turns, reactions left out, where you
-- are one speaker and each other sender is one. A group chat you only read
-- is a conversation, since the others spoke to each other. See
-- agents/plan/sessions-plan.md.
--
-- The backfill counts the same way for sessions already cut, since a closed
-- session is not cut again until its messages change.

ALTER TABLE public.data_message_session
    ADD COLUMN is_conversation boolean NOT NULL DEFAULT true;

UPDATE public.data_message_session s
SET is_conversation = (
    SELECT count(DISTINCT CASE
               WHEN (m.metadata->>'is_from_me') = 'true' THEN ' you'
               ELSE COALESCE(m.from_identifier, m.from_name, '')
           END) >= 2
    FROM public.data_communication_message m
    WHERE m.conversation_id = s.conversation_id
      AND m.occurred_at >= s.started_at AND m.occurred_at <= s.ended_at
      AND m.deleted_at_source IS NULL
      AND COALESCE(m.metadata->>'reaction_type', '0') IN ('0', '')
);
