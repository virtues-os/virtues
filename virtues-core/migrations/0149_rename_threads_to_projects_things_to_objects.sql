-- 0149_rename_threads_to_projects_things_to_objects
--
-- The schema takes the product's words (agents/build/glossary.md): a thread
-- is a project and a wiki thing is an object. Tables, the id columns that
-- point at them, the kind words stored beside an id, and the URLs stored in
-- rows all change here, so no reader has to translate between two names.

ALTER TABLE app_threads            RENAME TO app_projects;
ALTER TABLE app_thread_items       RENAME TO app_project_items;
ALTER TABLE app_thread_suggestions RENAME TO app_project_suggestions;
ALTER TABLE app_thread_time        RENAME TO app_project_time;
ALTER TABLE wiki_things            RENAME TO wiki_objects;

ALTER TABLE app_project_items       RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_project_suggestions RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_project_time        RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_chats               RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_chats               RENAME COLUMN suggested_thread_id TO suggested_project_id;
ALTER TABLE app_chats               RENAME COLUMN declined_thread_ids TO declined_project_ids;
ALTER TABLE app_inbox_rules         RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_suggestions         RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_tasks               RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_tasks               RENAME COLUMN thing_id  TO object_id;
ALTER TABLE app_task_links          RENAME COLUMN thread_id TO project_id;
ALTER TABLE app_task_links          RENAME COLUMN thing_id  TO object_id;

-- Constraints and indexes keep their old names through a table rename.
-- Rename each one that carries the old word, so an error message or a
-- `\d` names the table it is on. A constraint's own index follows it.
DO $$
DECLARE r record;
BEGIN
    FOR r IN
        SELECT c.conrelid::regclass AS tbl, c.conname AS old,
               replace(replace(replace(c.conname, 'wiki_things', 'wiki_objects'),
                               'thread', 'project'), 'thing', 'object') AS new
          FROM pg_constraint c
          JOIN pg_class t ON t.oid = c.conrelid
          JOIN pg_namespace n ON n.oid = t.relnamespace
         WHERE n.nspname = 'public' AND c.conname ~ 'thread|thing'
           AND c.conislocal
    LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = r.new AND conrelid = r.tbl) THEN
            EXECUTE format('ALTER TABLE %s RENAME CONSTRAINT %I TO %I', r.tbl, r.old, r.new);
        END IF;
    END LOOP;
    FOR r IN
        SELECT indexname AS old,
               replace(replace(indexname, 'thread', 'project'), 'thing', 'object') AS new
          FROM pg_indexes
         WHERE schemaname = 'public' AND indexname ~ 'thread|thing'
    LOOP
        IF to_regclass('public.' || quote_ident(r.new)) IS NULL THEN
            EXECUTE format('ALTER INDEX %I RENAME TO %I', r.old, r.new);
        END IF;
    END LOOP;
END $$;

-- URLs stored in rows.
ALTER TABLE app_projects DROP CONSTRAINT app_projects_main_subject_url_check;

UPDATE app_projects
   SET main_subject_url = '/object/' || substr(main_subject_url, 8)
 WHERE main_subject_url LIKE '/thing/%';
ALTER TABLE app_projects
    ADD CONSTRAINT app_projects_main_subject_url_check
        CHECK (main_subject_url ~ '^/(person|place|org|object)/[^/?#]+$');

UPDATE app_project_items SET url = '/object/'  || substr(url, 8) WHERE url LIKE '/thing/%';
UPDATE app_project_items SET url = '/project/' || substr(url, 9) WHERE url LIKE '/thread/%';
UPDATE app_pins          SET url = '/object/'  || substr(url, 8) WHERE url LIKE '/thing/%';
UPDATE app_pins          SET url = '/project/' || substr(url, 9) WHERE url LIKE '/thread/%';
UPDATE app_pins          SET url = '/projects' WHERE url = '/threads';
UPDATE app_tasks SET source_url = '/object/'  || substr(source_url, 8) WHERE source_url LIKE '/thing/%';
UPDATE app_tasks SET source_url = '/project/' || substr(source_url, 9) WHERE source_url LIKE '/thread/%';

UPDATE app_pages
   SET masthead = replace(replace(masthead::text, '"/thread/', '"/project/'), '"/thing/', '"/object/')::jsonb
 WHERE masthead::text ~ '"/(thread|thing)/';

-- A task's history names the fields that changed, and a link in it carries
-- its kind word.
UPDATE app_task_events
   SET body = replace(replace(replace(replace(body::text,
                  '"thread_id"', '"project_id"'), '"thing_id"', '"object_id"'),
                  '"kind": "thread"', '"kind": "project"'), '"kind": "thing"', '"kind": "object"')::jsonb
 WHERE body::text ~ '"(thread|thing)_id"|"kind": "(thread|thing)"';

-- The kind word stored beside an id.
UPDATE app_visits SET kind = 'project' WHERE kind = 'thread';

-- `wiki_refs_entity_type_check` already limits a ref to a person, a place
-- or an organization, so no row changes here. The older, wider check is
-- kept in step so it never names a kind word the code no longer has.
ALTER TABLE wiki_refs DROP CONSTRAINT wiki_refs_subject_type_check;
UPDATE wiki_refs SET entity_type = 'object'  WHERE entity_type = 'thing';
UPDATE wiki_refs SET entity_type = 'project' WHERE entity_type = 'thread';
ALTER TABLE wiki_refs
    ADD CONSTRAINT wiki_refs_subject_type_check
        CHECK (entity_type IN ('person', 'place', 'organization', 'object', 'event', 'day', 'project'));

ALTER TABLE wiki_rules DROP CONSTRAINT wiki_rules_subject_type_check;
UPDATE wiki_rules SET subject_type = 'object' WHERE subject_type = 'thing';
ALTER TABLE wiki_rules
    ADD CONSTRAINT wiki_rules_subject_type_check
        CHECK (subject_type IS NULL OR subject_type IN
               ('person', 'place', 'organization', 'day', 'object', 'narrative_identity', 'chapter', 'year'));

ALTER TABLE wiki_articles DROP CONSTRAINT wiki_articles_subject_type_check;
UPDATE wiki_articles SET subject_type = 'object' WHERE subject_type = 'thing';
ALTER TABLE wiki_articles
    ADD CONSTRAINT wiki_articles_subject_type_check
        CHECK (subject_type IN
               ('person', 'place', 'organization', 'day', 'object', 'narrative_identity', 'chapter', 'year'));

ALTER TABLE wiki_notes DROP CONSTRAINT wiki_notes_subject_type_check;
UPDATE wiki_notes SET subject_type = 'object' WHERE subject_type = 'thing';
ALTER TABLE wiki_notes
    ADD CONSTRAINT wiki_notes_subject_type_check
        CHECK (subject_type IN
               ('event', 'day', 'object', 'person', 'place', 'organization', 'chat', 'page',
                'narrative_identity', 'chapter', 'year'));
