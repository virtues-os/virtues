-- 0163_add_project_subject_kind
--
-- A project's story is kept as a wiki article, so `project` becomes a kind
-- of subject beside a person, a place, an organization and an object
-- (agents/plan/project-story-plan.md; owner, 2026-12-03).
--
-- The three checks below list the kinds an article, a note and a standing
-- rule may be about, and each gains `project`. The registry in
-- `api/subjects.rs` lists the same kinds, and a test reads the article
-- check to keep the two the same. No row changes: nothing has a project as
-- its subject yet.

ALTER TABLE wiki_articles DROP CONSTRAINT wiki_articles_subject_type_check;
ALTER TABLE wiki_articles
    ADD CONSTRAINT wiki_articles_subject_type_check
        CHECK (subject_type IN
               ('person', 'place', 'organization', 'day', 'object', 'narrative_identity', 'chapter', 'year',
                'project'));

ALTER TABLE wiki_notes DROP CONSTRAINT wiki_notes_subject_type_check;
ALTER TABLE wiki_notes
    ADD CONSTRAINT wiki_notes_subject_type_check
        CHECK (subject_type IN
               ('event', 'day', 'object', 'person', 'place', 'organization', 'chat', 'page',
                'narrative_identity', 'chapter', 'year', 'project'));

ALTER TABLE wiki_rules DROP CONSTRAINT wiki_rules_subject_type_check;
ALTER TABLE wiki_rules
    ADD CONSTRAINT wiki_rules_subject_type_check
        CHECK (subject_type IS NULL OR subject_type IN
               ('person', 'place', 'organization', 'day', 'object', 'narrative_identity', 'chapter', 'year',
                'project'));
