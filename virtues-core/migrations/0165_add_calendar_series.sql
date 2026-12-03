-- 0165_add_calendar_series
--
-- A repeating calendar event is one series, and each sync stores its
-- instances as rows. `series_id` names the series an instance belongs to and
-- is null for an event that happens once. With it the sync can keep only the
-- instances near today (`virtues_helpers::calendar`), and a project can take
-- a series once.
--
-- Google and Outlook name the series on every instance. The phone does not,
-- so an iOS event is in a series when another stored event has the same
-- EventKit identifier, which is the part of `external_id` before the start
-- time. `api::calendar::mark_ios_series` keeps doing that after each push.

ALTER TABLE data_calendar_event ADD COLUMN series_id text;

UPDATE data_calendar_event
SET series_id = calendar_name || ':' || (metadata->>'recurringEventId')
WHERE source_table = 'google_calendar'
  AND metadata->>'recurringEventId' IS NOT NULL;

UPDATE data_calendar_event
SET series_id = (metadata->>'calendar_id') || ':' || (metadata->>'series_master_id')
WHERE source_table = 'outlook_calendar'
  AND metadata->>'series_master_id' IS NOT NULL;

WITH repeating AS (
    SELECT regexp_replace(external_id, '_[^_]*$', '') AS base
    FROM data_calendar_event
    WHERE source_table = 'stream_ios_eventkit' AND external_id IS NOT NULL
    GROUP BY 1
    HAVING count(*) > 1
)
UPDATE data_calendar_event e
SET series_id = 'ios:' || r.base
FROM repeating r
WHERE e.source_table = 'stream_ios_eventkit'
  AND regexp_replace(e.external_id, '_[^_]*$', '') = r.base;

CREATE INDEX data_calendar_event_series_idx
    ON data_calendar_event (series_id, started_at)
    WHERE series_id IS NOT NULL;
