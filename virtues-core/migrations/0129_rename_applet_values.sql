-- Values that say "applet" become "skill" (agents/plan/applet-removal-plan.md,
-- slice 7, piece 2). The lake's files under `applets/` move to `skills/` at
-- startup, with their `storage_key`s, because the folder and the rows have
-- to move together (`storage::lake::move_skill_folder`).

-- What a model call was for, which the Usage page groups by.
UPDATE app_ai_calls SET feature = 'skill' WHERE feature = 'applet';

-- What a shared link shares.
ALTER TABLE app_publications DROP CONSTRAINT IF EXISTS app_publications_producer_kind_check;
UPDATE app_publications SET producer_kind = 'skill' WHERE producer_kind = 'applet';
ALTER TABLE app_publications
    ADD CONSTRAINT app_publications_producer_kind_check CHECK (producer_kind IN ('skill', 'page', 'chat'));

-- What was visited, which Recent and search ranking read.
UPDATE app_visits SET kind = 'skill' WHERE kind = 'applet';

-- A skill's notices in the Inbox, and their dismissals (`api::attention`).
UPDATE app_note_dismissals SET key = 'skill:' || substr(key, length('applet:') + 1)
WHERE starts_with(key, 'applet:');
UPDATE app_note_dismissals SET key = 'skill_new:' || substr(key, length('applet_new:') + 1)
WHERE starts_with(key, 'applet_new:');
UPDATE app_note_events SET key = 'skill:' || substr(key, length('applet:') + 1)
WHERE starts_with(key, 'applet:');
UPDATE app_note_events SET key = 'skill_new:' || substr(key, length('applet_new:') + 1)
WHERE starts_with(key, 'applet_new:');

-- Files a skill keeps in the lake, whose provider was also 'applet'
-- (migration 0067).
ALTER TABLE lake_objects DROP CONSTRAINT IF EXISTS lake_objects_kind_check;
UPDATE lake_objects SET kind = 'skill' WHERE kind = 'applet';
UPDATE lake_objects SET provider = 'skill' WHERE provider = 'applet';
ALTER TABLE lake_objects ADD CONSTRAINT lake_objects_kind_check
    CHECK (kind IN ('raw_stream', 'media', 'skill'));
