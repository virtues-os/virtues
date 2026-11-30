-- 0122_add_run_output_change
--
-- Whether a run made the thing an output row names, or changed something
-- that was already there. A skill that starts itself may change records you
-- made (agents/plan/applet-removal-plan.md, rule 3), so its run history says
-- which ones: a page it edited, a task it updated. Every row before this one
-- was written when a run created a page, added a task or wrote rows, or
-- edited a page; the edits cannot be told apart now, so they read as made.
ALTER TABLE app_applet_run_outputs
    ADD COLUMN change text NOT NULL DEFAULT 'made'
        CHECK (change IN ('made', 'changed'));
