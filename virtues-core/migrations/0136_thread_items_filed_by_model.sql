-- 0136_thread_items_filed_by_model
--
-- Conversations filed into threads, and story arcs suggested as threads. See
-- agents/plan/sessions-plan.md, slice 7, and decision 8 (the project owner,
-- 2026-11-30: "Automatic threads only", "and also suggest though").
--
-- When the Lite slot titles a conversation it also names the active threads
-- the conversation is about. Into a thread set to Adding: Automatic your
-- server files it as an item with `added_by = 'model'` and the model's
-- one-line `reason`, which the thread shows beside it ("Filed: about the
-- lease"). Every other match is a `file` suggestion through the usual gate.
--
-- A chain of three or more conversations linked by `continues`, none of them
-- in a thread, becomes a thread suggestion with `source = 'arc'`.

ALTER TABLE public.app_thread_items ADD COLUMN reason text;
ALTER TABLE public.app_thread_items DROP CONSTRAINT app_thread_items_added_by_check;
ALTER TABLE public.app_thread_items ADD CONSTRAINT app_thread_items_added_by_check
    CHECK (added_by IN ('user', 'magnet', 'model'));

ALTER TABLE public.app_thread_suggestions DROP CONSTRAINT app_thread_suggestions_source_check;
ALTER TABLE public.app_thread_suggestions ADD CONSTRAINT app_thread_suggestions_source_check
    CHECK (source IN ('setup', 'arc'));
