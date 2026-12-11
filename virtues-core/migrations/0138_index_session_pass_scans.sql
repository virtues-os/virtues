-- 0138_index_session_pass_scans
--
-- Indexes for what the session passes ask every 15 minutes
-- (`sessionize::spawn`). Without them each question read the whole table.
--
-- updated_at: "which rows changed since the last pass". Every one of these
-- tables sets updated_at to now() on insert, so it alone answers for new rows
-- and edited ones, tombstones included.
--
-- (source_provider, occurred_at): "the newest message each source has
-- delivered", which decides whether a message conversation has closed.

CREATE INDEX IF NOT EXISTS data_communication_message_updated_at_idx ON public.data_communication_message (updated_at);
CREATE INDEX IF NOT EXISTS data_communication_message_provider_time_idx ON public.data_communication_message (source_provider, occurred_at);
CREATE INDEX IF NOT EXISTS data_communication_email_updated_at_idx ON public.data_communication_email (updated_at);
CREATE INDEX IF NOT EXISTS data_content_conversation_updated_at_idx ON public.data_content_conversation (updated_at);
CREATE INDEX IF NOT EXISTS data_activity_web_browsing_updated_at_idx ON public.data_activity_web_browsing (updated_at);
CREATE INDEX IF NOT EXISTS data_activity_app_session_updated_at_idx ON public.data_activity_app_session (updated_at);
