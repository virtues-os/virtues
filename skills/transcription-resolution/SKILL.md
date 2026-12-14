---
name: transcription-resolution
description: Turns the audio you record into readable text.
metadata:
  invoke: none
  trigger: after ios-ingest, cron 0 */2 * * * *
  gate: >-
    SELECT 1
      FROM data_audio_recording r
      LEFT JOIN data_communication_transcription t ON t.source_stream_id = r.source_stream_id
     WHERE t.id IS NULL
       AND (COALESCE((r.metadata->>'transcribe_attempts')::int, 0) < 4
            OR r.metadata->>'moov_checked' IS NULL)
     LIMIT 1
  run: transcription_resolution
  models: omni
---

