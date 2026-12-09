-- 0175_add_task_priority
--
-- A task's priority: low, medium or high, which you set, or null when you
-- have not said. It is apart from a project's priority, which is the order
-- you drag projects into (app_projects.sort_order).

ALTER TABLE app_tasks ADD COLUMN priority text
    CHECK (priority IN ('low', 'medium', 'high'));
