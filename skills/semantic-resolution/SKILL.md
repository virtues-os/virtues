---
name: semantic-resolution
description: "Reads each conversation in your messages, email and AI chats after an hour of quiet, and each recorded conversation after its day ends. Gives it a title and summary, links it to what it is about, and offers any task in your Inbox. Adds new calendar events, transactions, saved links, documents and photos to your projects that have Smart folder on."
metadata:
  invoke: none
  trigger: cron 0 */15 * * * *
  gate: >-
    SELECT 1
     WHERE EXISTS (
             SELECT 1 FROM data_message_session
              WHERE is_conversation AND cardinality(string_to_array(content, E'\n')) >= 3
                AND ended_at < now() - interval '1 hour'
                AND (ended_at >= now() - interval '14 days' OR summary_tried_at IS NOT NULL)
                AND (summarized_at IS NULL OR (summarized_at < ended_at AND summarized_at < now() - interval '3 hours'))
                AND (summary_tried_at IS NULL OR summary_tried_at < now() - interval '1 day'))
        OR EXISTS (
             SELECT 1 FROM data_email_session
              WHERE member_count >= 1 AND NOT is_automated AND content <> ''
                AND ended_at < now() - interval '1 hour'
                AND (ended_at >= now() - interval '14 days' OR summary_tried_at IS NOT NULL)
                AND (summarized_at IS NULL OR (summarized_at < ended_at AND summarized_at < now() - interval '3 hours'))
                AND (summary_tried_at IS NULL OR summary_tried_at < now() - interval '1 day'))
        OR EXISTS (
             SELECT 1 FROM data_ai_chat_session
              WHERE member_count >= 2 AND content <> ''
                AND ended_at < now() - interval '1 hour'
                AND (ended_at >= now() - interval '14 days' OR summary_tried_at IS NOT NULL)
                AND (summarized_at IS NULL OR (summarized_at < ended_at AND summarized_at < now() - interval '3 hours'))
                AND (summary_tried_at IS NULL OR summary_tried_at < now() - interval '1 day'))
        OR EXISTS (
             SELECT 1 FROM data_audio_session
              WHERE speaker_mode >= 2 AND content <> ''
                AND ended_at < now() - interval '1 hour'
                AND (ended_at >= now() - interval '14 days' OR summary_tried_at IS NOT NULL)
                AND (summarized_at IS NULL OR (summarized_at < ended_at AND summarized_at < now() - interval '3 hours'))
                AND (summary_tried_at IS NULL OR summary_tried_at < now() - interval '1 day'))
        OR (EXISTS (
              SELECT 1 FROM app_projects
               WHERE is_adding_automatic AND archived_at IS NULL AND deleted_at IS NULL)
            AND (EXISTS (SELECT 1 FROM data_calendar_event WHERE created_at > now() - interval '45 minutes')
              OR EXISTS (SELECT 1 FROM data_financial_transaction WHERE created_at > now() - interval '45 minutes')
              OR EXISTS (SELECT 1 FROM data_content_bookmark WHERE created_at > now() - interval '45 minutes')
              OR EXISTS (SELECT 1 FROM data_content_document WHERE created_at > now() - interval '45 minutes')
              OR EXISTS (SELECT 1 FROM data_content_photo WHERE created_at > now() - interval '45 minutes')))
  run: semantic_resolution
  models: lite
  limit: $0.10 per run, $0.50 per day
---
