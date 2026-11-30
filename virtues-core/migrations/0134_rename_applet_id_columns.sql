-- The columns that name a skill or its run say so
-- (agents/plan/applet-removal-plan.md, slice 7, piece 5, part 2).

ALTER TABLE app_skill_runs RENAME COLUMN applet_id TO skill_id;
ALTER TABLE app_skill_schema_migrations RENAME COLUMN applet_id TO skill_id;
ALTER TABLE app_ai_calls RENAME COLUMN applet_run_id TO skill_run_id;

-- Constraint and index names that carry the old column name.
DO $$
DECLARE
    r record;
BEGIN
    FOR r IN
        SELECT c.conname, c.conrelid::regclass AS tbl
        FROM pg_constraint c
        WHERE c.conrelid::regclass::text IN ('app_skill_runs', 'app_skill_schema_migrations', 'app_ai_calls')
          AND (c.conname LIKE '%applet\_id%' OR c.conname LIKE '%applet\_run\_id%')
    LOOP
        EXECUTE format('ALTER TABLE %s RENAME CONSTRAINT %I TO %I', r.tbl, r.conname,
            replace(replace(r.conname, 'applet_run_id', 'skill_run_id'), 'applet_id', 'skill_id'));
    END LOOP;

    FOR r IN
        SELECT indexname
        FROM pg_indexes
        WHERE schemaname = 'public'
          AND tablename IN ('app_skill_runs', 'app_skill_schema_migrations', 'app_ai_calls')
          AND indexname LIKE '%applet%'
    LOOP
        EXECUTE format('ALTER INDEX %I RENAME TO %I', r.indexname,
            replace(replace(replace(r.indexname, 'applet_run_id', 'skill_run_id'), 'applet_id', 'skill_id'), 'applet', 'skill'));
    END LOOP;
END $$;

-- SQL kept as text that names the columns: a skill's memory and the queries
-- published pages run, as migration 0128 did for the tables.
UPDATE app_skills
SET memory = regexp_replace(regexp_replace(memory, '\mapplet_run_id\M', 'skill_run_id', 'g'), '\mapplet_id\M', 'skill_id', 'g')
WHERE memory ~ '\mapplet_(run_)?id\M';

UPDATE app_publication_queries
SET sql = regexp_replace(regexp_replace(sql, '\mapplet_run_id\M', 'skill_run_id', 'g'), '\mapplet_id\M', 'skill_id', 'g')
WHERE sql ~ '\mapplet_(run_)?id\M';
