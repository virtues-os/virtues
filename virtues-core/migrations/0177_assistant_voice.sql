-- The voice the assistant speaks in, for live voice sessions and the spoken
-- greetings: one of the names `api::voice::VOICES` lists. NULL means the
-- first of them.
ALTER TABLE app_assistant_profile ADD COLUMN voice TEXT;
