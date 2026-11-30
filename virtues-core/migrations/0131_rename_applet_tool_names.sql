-- The tools `applet`, `use_applet` and `update_applet_memory` are now
-- `skill`, `use_skill` and `update_skill_memory`
-- (agents/plan/applet-removal-plan.md, slice 7, piece 5, part 1). What the
-- owner turned on or off is kept by tool name, and so is its history in
-- Settings, so both follow. Chats keep the old names in their history, which
-- the app still draws.

CREATE FUNCTION pg_temp.renamed_tools(o jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE
        WHEN jsonb_typeof(o) <> 'object' OR NOT (o ?| ARRAY['applet', 'use_applet', 'update_applet_memory']) THEN o
        ELSE (
            SELECT jsonb_object_agg(
                CASE key
                    WHEN 'applet' THEN 'skill'
                    WHEN 'use_applet' THEN 'use_skill'
                    WHEN 'update_applet_memory' THEN 'update_skill_memory'
                    ELSE key
                END,
                value)
            FROM jsonb_each(o)
        )
    END
$$;

UPDATE app_assistant_profile
SET enabled_tools = pg_temp.renamed_tools(enabled_tools)
WHERE enabled_tools ?| ARRAY['applet', 'use_applet', 'update_applet_memory'];

UPDATE app_settings_changes
SET old_value = pg_temp.renamed_tools(old_value),
    new_value = pg_temp.renamed_tools(new_value)
WHERE field = 'enabled_tools';
