-- 0152_add_wiki_aliases
--
-- Aliases become rows (agents/plan/name-resolution-plan.md, step 3). An
-- alias is another word a person, place or organization answers to. A row
-- says who made it and, for one that holds only in conversations with a
-- certain person, that person: "Theo" can mean one Theo with your partner
-- and another with a friend.
--
-- `made_by`: 'you' typed it in the alias editor; 'contacts' came from your
-- phone's contact card (a nickname, a maiden name, a former name); 'answer'
-- is what you answered when your server asked who a name meant; 'earlier'
-- was already stored before aliases kept their source.

CREATE TABLE wiki_aliases (
    id             text PRIMARY KEY,
    entity_type    text NOT NULL CHECK (entity_type IN ('person', 'place', 'organization')),
    entity_id      text NOT NULL,
    alias          text NOT NULL CHECK (btrim(alias) <> ''),
    with_person_id text,
    made_by        text NOT NULL CHECK (made_by IN ('you', 'contacts', 'answer', 'earlier')),
    created_at     timestamptz NOT NULL DEFAULT now()
);

-- One alias per subject and scope, in any case.
CREATE UNIQUE INDEX wiki_aliases_unique ON wiki_aliases (entity_id, lower(alias), with_person_id) NULLS NOT DISTINCT;
-- Finding who a word names.
CREATE INDEX wiki_aliases_by_word ON wiki_aliases (lower(alias));

INSERT INTO wiki_aliases (id, entity_type, entity_id, alias, made_by)
SELECT 'alias_' || md5(t.id || ':' || lower(btrim(a.v))), t.kind, t.id, btrim(a.v), 'earlier'
  FROM (SELECT 'person' AS kind, id, aliases FROM wiki_people
        UNION ALL SELECT 'place', id, aliases FROM wiki_places
        UNION ALL SELECT 'organization', id, aliases FROM wiki_orgs) t,
       jsonb_array_elements_text(CASE WHEN jsonb_typeof(t.aliases) = 'array' THEN t.aliases ELSE '[]'::jsonb END) AS a(v)
 WHERE btrim(a.v) <> ''
ON CONFLICT DO NOTHING;

-- The lists are gone; their GIN indexes go with them.
ALTER TABLE wiki_people DROP COLUMN aliases;
ALTER TABLE wiki_places DROP COLUMN aliases;
ALTER TABLE wiki_orgs DROP COLUMN aliases;
