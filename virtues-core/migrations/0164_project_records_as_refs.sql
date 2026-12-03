-- 0164_project_records_as_refs
--
-- A record in a project is kept the way a link to a person's page is
-- (agents/plan/project-story-plan.md, "How a record reaches a project";
-- owner, 2026-12-03: "Yes, one way").
--
-- Until now a record your server filed in a project, or one you added, was
-- a row in `app_project_items` named by its page (`/conversation/<id>`,
-- `/record/<type>/<id>`, `/browsing/<id>`), and a filing you took out was a
-- row in `app_project_removals`. A link from a conversation to a person was
-- a row in `wiki_refs` with the role `about`. Both are the same thing: a
-- record is about a subject, with a reason, and you can take it out.
--
-- From here a project's records are `wiki_refs` rows with the type
-- `project`, the role `about`, and the project's id. `made_by` says who made
-- the link: `model` when your server filed it, `you` when you added it.
-- What you took out is in `wiki_ref_removals`, where `asked_at` is when your
-- server last considered it for the question about similar removals.
-- `app_project_items` keeps what has no record behind it or is yours to
-- place: pages, files, web links, chats and linked subjects.
--
-- `wiki_project_records` shows a project's records with the page each one
-- opens on, for the readers that match a record by its page.

ALTER TABLE wiki_refs ADD COLUMN made_by text;
ALTER TABLE wiki_refs ADD CONSTRAINT wiki_refs_made_by_check CHECK (made_by IN ('you', 'model'));
UPDATE wiki_refs SET made_by = 'model' WHERE role = 'about';

ALTER TABLE wiki_refs DROP CONSTRAINT wiki_refs_entity_type_check;
ALTER TABLE wiki_refs
    ADD CONSTRAINT wiki_refs_entity_type_check
        CHECK (entity_type IN ('person', 'place', 'organization', 'object', 'project'));

ALTER TABLE wiki_ref_removals ADD COLUMN asked_at timestamptz;

-- Each record item becomes a link. Where an item points is its table and
-- id: a conversation is in one of four session tables, found by its id, and
-- an item that names a session no table holds is left out, as a link to a
-- deleted record would be. One link per project and record: where a
-- conversation was filed more than once, by exchange, the one you added
-- wins, then the earliest.
WITH named AS (
    SELECT i.project_id, i.added_by, i.reason, i.added_at,
           split_part(i.url, '?', 1) AS page,
           substring(i.url FROM 'exchange=([^&]+)') AS exchange_id
    FROM app_project_items i
    WHERE i.url LIKE '/conversation/%' OR i.url LIKE '/record/%' OR i.url LIKE '/browsing/%'
), sessions AS (
    SELECT 'data_message_session' AS source_table, id, started_at, '/conversation/' || id AS page FROM data_message_session
    UNION ALL SELECT 'data_email_session', id, started_at, '/conversation/' || id FROM data_email_session
    UNION ALL SELECT 'data_ai_chat_session', id, started_at, '/conversation/' || id FROM data_ai_chat_session
    UNION ALL SELECT 'data_audio_session', id, started_at, '/conversation/' || id FROM data_audio_session
    UNION ALL SELECT 'data_browsing_session', id, started_at, '/browsing/' || id FROM data_browsing_session
), moves AS (
    SELECT n.project_id, n.added_by, n.reason, n.added_at, n.exchange_id,
           s.source_table, s.id AS source_id, s.started_at AS occurred_at
    FROM named n JOIN sessions s ON s.page = n.page
    UNION ALL
    SELECT n.project_id, n.added_by, n.reason, n.added_at, NULL,
           'data_' || split_part(n.page, '/', 3), split_part(n.page, '/', 4), NULL
    FROM named n
    WHERE n.page LIKE '/record/%' AND split_part(n.page, '/', 3) ~ '^[a-z0-9_]+$' AND split_part(n.page, '/', 4) <> ''
)
INSERT INTO wiki_refs (id, entity_type, entity_id, source_table, source_id, role, occurred_at, reason, exchange_id, made_by, created_at)
SELECT DISTINCT ON (m.project_id, m.source_table, m.source_id)
       'eref_' || md5(m.project_id || '|' || m.source_table || '|' || m.source_id),
       'project', m.project_id, m.source_table, m.source_id, 'about', m.occurred_at, m.reason, m.exchange_id,
       CASE WHEN m.added_by = 'user' THEN 'you' ELSE 'model' END, m.added_at
FROM moves m
ORDER BY m.project_id, m.source_table, m.source_id, (m.added_by = 'user') DESC, m.added_at
ON CONFLICT (entity_id, source_table, source_id, role) DO NOTHING;

DELETE FROM app_project_items
WHERE url LIKE '/conversation/%' OR url LIKE '/record/%' OR url LIKE '/browsing/%';

-- What you took out of a project, the same way.
INSERT INTO wiki_ref_removals (entity_id, source_table, source_id, created_at, asked_at)
SELECT x.project_id, x.source_table, x.source_id, x.created_at, x.asked_at
FROM (
    SELECT r.project_id, r.created_at, r.asked_at,
           CASE WHEN r.url LIKE '/record/%' THEN 'data_' || split_part(r.url, '/', 3)
                WHEN r.url LIKE '/browsing/%' THEN 'data_browsing_session'
                ELSE (SELECT s.source_table FROM (
                          SELECT 'data_message_session' AS source_table, id FROM data_message_session
                          UNION ALL SELECT 'data_email_session', id FROM data_email_session
                          UNION ALL SELECT 'data_ai_chat_session', id FROM data_ai_chat_session
                          UNION ALL SELECT 'data_audio_session', id FROM data_audio_session
                      ) s WHERE '/conversation/' || s.id = r.url LIMIT 1) END AS source_table,
           CASE WHEN r.url LIKE '/record/%' THEN split_part(r.url, '/', 4)
                ELSE split_part(r.url, '/', 3) END AS source_id
    FROM app_project_removals r
) x
WHERE x.source_table IS NOT NULL AND x.source_id <> ''
ON CONFLICT DO NOTHING;

DROP TABLE app_project_removals;

CREATE VIEW wiki_project_records AS
SELECT r.entity_id AS project_id,
       CASE WHEN r.source_table = 'data_browsing_session' THEN '/browsing/' || r.source_id
            WHEN r.source_table IN ('data_message_session', 'data_email_session',
                                    'data_ai_chat_session', 'data_audio_session')
                 THEN '/conversation/' || r.source_id
            ELSE '/record/' || substr(r.source_table, 6) || '/' || r.source_id
       END AS url,
       r.source_table, r.source_id, r.exchange_id, r.made_by, r.reason, r.occurred_at,
       r.created_at AS added_at
FROM wiki_refs r
WHERE r.entity_type = 'project' AND r.role = 'about';
