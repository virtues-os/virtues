-- 0125_add_applet_former_id
--
-- The id a skill had before ids became skill names
-- (agents/plan/applet-removal-plan.md, "The ids"). Paired phones and Macs
-- post to the id they were given at pairing, and pages hold a site's id in
-- their content, which SQL cannot rewrite, so the server still answers to
-- the old one. Null for a skill whose id never changed.
ALTER TABLE app_applets ADD COLUMN former_id text UNIQUE;

-- A skill's table versions follow its id when the id changes, as its runs
-- already do.
ALTER TABLE app_applet_schema_migrations DROP CONSTRAINT app_applet_schema_migrations_applet_id_fkey;
ALTER TABLE app_applet_schema_migrations
    ADD CONSTRAINT app_applet_schema_migrations_applet_id_fkey
        FOREIGN KEY (applet_id) REFERENCES app_applets(id) ON UPDATE CASCADE ON DELETE CASCADE;
