-- 0130_audio_sessions_shared_shape
--
-- Audio sessions take the columns every session kind shares. See
-- agents/plan/sessions-plan.md, "Tables", and slice 5.
--
-- chunk_count becomes member_count, the shared name: a session's members are
-- its transcript chunks. The rest are what message conversations already
-- have: people, a title and summary with the model and time that wrote them,
-- whether the session is open and why it closed, your own title, and when you
-- first opened it. Audio sessions are cut from a finished day, so every
-- existing row is closed.
--
-- Ids from now on are minted once and carried by overlap
-- (`sessionize::carry`). Existing ids, which hash the old span, are kept as
-- they are and carried from here on.

ALTER TABLE public.data_audio_session RENAME COLUMN chunk_count TO member_count;

ALTER TABLE public.data_audio_session
    ADD COLUMN participant_ids  text[] NOT NULL DEFAULT '{}',
    ADD COLUMN title            text,
    ADD COLUMN summary          text,
    ADD COLUMN summary_model    text,
    ADD COLUMN summarized_at    timestamptz,
    ADD COLUMN summary_tried_at timestamptz,
    ADD COLUMN is_open          boolean NOT NULL DEFAULT false,
    ADD COLUMN closed_by        text,
    ADD COLUMN is_title_yours   boolean NOT NULL DEFAULT false,
    ADD COLUMN opened_at        timestamptz;
