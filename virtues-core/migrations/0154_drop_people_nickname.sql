-- 0154_drop_people_nickname
--
-- A person's other names are rows in wiki_aliases (0152). `nickname` was a
-- second place for one of them, and nothing writes it: a contact card's
-- nickname becomes an alias, and the person page has no field for it. A
-- value still stored becomes an alias that holds everywhere, and then the
-- column goes.

-- A person stored with a nickname and no name keeps something to show.
UPDATE wiki_people
   SET name = btrim(nickname)
 WHERE btrim(coalesce(name, '')) = '' AND btrim(coalesce(nickname, '')) <> '';

INSERT INTO wiki_aliases (id, entity_type, entity_id, alias, made_by)
SELECT 'alias_' || md5(p.id || ':' || lower(btrim(p.nickname))), 'person', p.id, btrim(p.nickname), 'earlier'
  FROM wiki_people p
 WHERE btrim(coalesce(p.nickname, '')) <> ''
   AND lower(btrim(p.nickname)) <> lower(btrim(coalesce(p.name, '')))
ON CONFLICT DO NOTHING;

ALTER TABLE wiki_people DROP COLUMN nickname;
