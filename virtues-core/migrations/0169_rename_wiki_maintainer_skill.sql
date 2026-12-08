-- 0169_rename_wiki_maintainer_skill
--
-- The skill that keeps the wiki's articles current was `wiki-editor`. It is
-- now `wiki-maintainer`, because it will keep every kind of article current,
-- project stories included (agents/plan/wiki-maintainer-plan.md, section 1).
--
-- The row moves to the new id with its runs, state, settings and table
-- versions, which follow through their foreign keys (ON UPDATE CASCADE;
-- 0150 moved `app_skill_taken` onto cascade). This runs before
-- `skill_templates::reconcile_templates`, which would otherwise delete the
-- `wiki-editor` row the catalog no longer produces and insert a fresh
-- `wiki-maintainer` row with none of that. `enabled` is left as each server
-- has it.
--
-- `former_id` stays empty. Nothing outside the database holds this skill's
-- id: it has no webhook, no site placed in a page, no pin, and chat does not
-- list it. A stored former id would also keep `wiki-editor` from ever being
-- a skill's name again, and `scheduler::skills::current_id` would send any
-- request for such a skill here.

UPDATE app_skills SET id = 'wiki-maintainer', updated_at = now()
 WHERE id = 'wiki-editor'
   AND NOT EXISTS (SELECT 1 FROM app_skills WHERE id = 'wiki-maintainer');

-- Stores that keep the id by value: a failed run's notice and its
-- dismissal, the Inbox items you last saw, a file the skill keeps in the
-- lake, and the skill page's visits and ⌘K choices.
UPDATE app_note_events SET key = 'skill:wiki-maintainer' WHERE key = 'skill:wiki-editor';
UPDATE app_note_dismissals SET key = 'skill:wiki-maintainer'
 WHERE key = 'skill:wiki-editor'
   AND NOT EXISTS (SELECT 1 FROM app_note_dismissals WHERE key = 'skill:wiki-maintainer');
UPDATE app_inbox_seen SET keys = array_replace(keys, 'skill:wiki-editor', 'skill:wiki-maintainer')
 WHERE 'skill:wiki-editor' = ANY (keys);
UPDATE lake_objects SET stream_name = 'wiki-maintainer'
 WHERE kind = 'skill' AND stream_name = 'wiki-editor';
UPDATE app_visits SET record_id = 'wiki-maintainer'
 WHERE kind = 'skill' AND record_id = 'wiki-editor';
UPDATE app_search_picks SET record_id = 'wiki-maintainer'
 WHERE kind = 'skill' AND record_id = 'wiki-editor';
