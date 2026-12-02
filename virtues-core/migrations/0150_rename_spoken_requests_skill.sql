-- 0150_rename_spoken_requests_skill
--
-- The skill that acts on requests said out loud was `semantic-resolution`.
-- It is now `spoken-requests`, and `semantic-resolution` names the pass that
-- reads each conversation once it goes quiet
-- (agents/plan/resolution-pipeline-plan.md, decision 7).
--
-- The row moves to the new id with its runs, state, settings and watch
-- position. A new row under the new name would lose them, and its first poll
-- would skip any request said before it, still waiting for a run.
--
-- `former_id` stays empty. `scheduler::skills::current_id` looks a former
-- id up before a current one, so `semantic-resolution` as a former id would
-- send every request for the new pass to this skill. Nothing outside the
-- database holds this skill's id: it has no webhook, page or pin.

-- A claimed row's skill did not follow a renamed id, which would make the
-- update below fail while a run holds rows.
ALTER TABLE app_skill_taken DROP CONSTRAINT app_skill_taken_skill_id_fkey;
ALTER TABLE app_skill_taken
    ADD CONSTRAINT app_skill_taken_skill_id_fkey
        FOREIGN KEY (skill_id) REFERENCES app_skills(id) ON UPDATE CASCADE ON DELETE CASCADE;

UPDATE app_skills SET id = 'spoken-requests', updated_at = now()
 WHERE id = 'semantic-resolution'
   AND NOT EXISTS (SELECT 1 FROM app_skills WHERE id = 'spoken-requests');

-- Stores that keep the id by value: a failed run's notice and its
-- dismissal, and a file the skill keeps in the lake.
UPDATE app_note_events SET key = 'skill:spoken-requests' WHERE key = 'skill:semantic-resolution';
UPDATE app_note_dismissals SET key = 'skill:spoken-requests'
 WHERE key = 'skill:semantic-resolution'
   AND NOT EXISTS (SELECT 1 FROM app_note_dismissals WHERE key = 'skill:spoken-requests');
UPDATE lake_objects SET stream_name = 'spoken-requests' WHERE stream_name = 'semantic-resolution';
