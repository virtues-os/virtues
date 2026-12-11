-- 0151_add_about_refs
--
-- A ref with role 'about' links a conversation to a person, place,
-- organization or object it is about. The Lite slot writes it when it reads
-- the conversation (`sessionize::about`), choosing only among subjects code
-- found named in it, and says why in `reason`
-- (agents/plan/resolution-pipeline-plan.md, step 4). Every other ref is
-- written by code from the record itself and has no reason.

ALTER TABLE wiki_refs ADD COLUMN reason text;
-- The exchange of the conversation it is about, when it is one.
ALTER TABLE wiki_refs ADD COLUMN exchange_id text;

-- An object can be cited now, by an about link.
ALTER TABLE wiki_refs DROP CONSTRAINT wiki_refs_entity_type_check;
ALTER TABLE wiki_refs
    ADD CONSTRAINT wiki_refs_entity_type_check
        CHECK (entity_type IN ('person', 'place', 'organization', 'object'));

-- An about link you removed. The pass checks it before linking, so reading
-- the conversation again does not put the link back. A re-cut that removes
-- the conversation removes these with it.
CREATE TABLE wiki_ref_removals (
    entity_id    text NOT NULL,
    source_table text NOT NULL,
    source_id    text NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (entity_id, source_table, source_id)
);
