-- Skills' tables and schemas take the word people and the model read
-- (agents/plan/applet-removal-plan.md, slice 7, piece 1).
--
-- Renames keep every row, grant, default privilege and foreign key: Postgres
-- tracks them by object, not by name. No function or view in this schema
-- names these tables in its text.

-- The Daily Readings skill is removed. Its schema held only readings it
-- fetched from a public site; reconcile removes its row, since its folder no
-- longer ships. Dropped only when the server's login owns it, as below.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_namespace
               WHERE nspname = 'applet_daily_readings'
                 AND pg_get_userbyid(nspowner) = current_user) THEN
        DROP SCHEMA applet_daily_readings CASCADE;
    END IF;
END $$;

ALTER TABLE app_applets RENAME TO app_skills;
ALTER TABLE app_applet_runs RENAME TO app_skill_runs;
ALTER TABLE app_applet_run_outputs RENAME TO app_skill_run_outputs;
ALTER TABLE app_applet_run_requests RENAME TO app_skill_run_requests;
ALTER TABLE app_applet_schema_migrations RENAME TO app_skill_schema_migrations;
ALTER SEQUENCE app_applet_run_requests_id_seq RENAME TO app_skill_run_requests_id_seq;

DO $$
DECLARE
    r record;
BEGIN
    -- Constraints first: renaming a primary key or unique constraint renames
    -- its index with it.
    FOR r IN
        SELECT c.conname, c.conrelid::regclass AS tbl
        FROM pg_constraint c
        WHERE c.conrelid::regclass::text LIKE 'app\_skill%'
          AND c.conname LIKE 'app\_applet%'
    LOOP
        EXECUTE format('ALTER TABLE %s RENAME CONSTRAINT %I TO %I',
            r.tbl, r.conname, replace(r.conname, 'app_applet', 'app_skill'));
    END LOOP;

    FOR r IN
        SELECT indexname
        FROM pg_indexes
        WHERE schemaname = 'public'
          AND tablename LIKE 'app\_skill%'
          AND indexname LIKE '%app\_applet%'
    LOOP
        EXECUTE format('ALTER INDEX %I RENAME TO %I',
            r.indexname, replace(r.indexname, 'app_applet', 'app_skill'));
    END LOOP;

    -- Each skill's own schema, `applet_<name>` to `skill_<name>`. The server's
    -- login creates them, so it owns them. One it does not own is left with a
    -- warning rather than stop the server from starting; that skill's tables
    -- are then not found until the schema is renamed by hand.
    FOR r IN
        SELECT n.nspname, pg_get_userbyid(n.nspowner) AS owner
        FROM pg_namespace n
        WHERE n.nspname LIKE 'applet\_%'
    LOOP
        IF r.owner = current_user THEN
            EXECUTE format('ALTER SCHEMA %I RENAME TO %I',
                r.nspname, 'skill_' || substr(r.nspname, length('applet_') + 1));
        ELSE
            RAISE WARNING 'schema % belongs to %, not %; it keeps its name',
                r.nspname, r.owner, current_user;
        END IF;
    END LOOP;
END $$;

-- SQL kept as text names the old tables and schemas: a skill's memory, which
-- its runs read back, and the queries a published page runs. A schema is
-- matched where SQL qualifies a table with it (`applet_x.meals`), so an id
-- such as `applet_user__x` in prose is left alone.
UPDATE app_skills
SET memory = regexp_replace(
        regexp_replace(memory,
            '\mapp_applet(s|_runs|_run_outputs|_run_requests|_schema_migrations)\M', 'app_skill\1', 'g'),
        '\mapplet_([a-z0-9_]+)\.(?=[a-z_"])', 'skill_\1.', 'g')
WHERE memory ~ '\mapp_applet|\mapplet_[a-z0-9_]+\.';

UPDATE app_publication_queries
SET sql = regexp_replace(
        regexp_replace(sql,
            '\mapp_applet(s|_runs|_run_outputs|_run_requests|_schema_migrations)\M', 'app_skill\1', 'g'),
        '\mapplet_([a-z0-9_]+)\.(?=[a-z_"])', 'skill_\1.', 'g')
WHERE sql ~ '\mapp_applet|\mapplet_[a-z0-9_]+\.';
