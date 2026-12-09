-- 0172_project_story_marks
--
-- A project's story is written by the wiki maintainer's agent phase
-- (agents/plan/wiki-maintainer-plan.md, section 2). The skill's subprocess
-- hands the agent the project's records, each with a mark (`r1`, `r2`, in
-- the order handed over), and the agent ends each sentence with the marks
-- of the records it rests on. `revise_article` turns each mark into a link
-- to its record, so it needs the list the subprocess handed over.
--
-- `story_marks` is that list, a JSON array in mark order of
-- `{"url": …, "kind": …}`: the record's page, and its kind as the brief
-- names it, which `check_story` reads to refuse a sentence that rests on a
-- recording alone. The subprocess writes it at each hand-over and the
-- story's write clears it. NULL means no hand-over is waiting.

ALTER TABLE app_projects ADD COLUMN story_marks jsonb;
