-- 0109_add_task_duration
--
-- How long a task takes, which the person sees as its Time.
--
-- `duration_minutes` is null until someone says. The person sets it, or
-- their server fills it in for a task made without one. A number the server
-- filled in has `is_duration_estimated` true, so the page can say it is an
-- estimate. Setting the time by hand clears the flag.
--
-- `app_assistant_profile.is_estimating_task_time` turns the server's
-- estimate on or off. It is on to begin with.

ALTER TABLE app_tasks
    ADD COLUMN duration_minutes integer CHECK (duration_minutes > 0),
    ADD COLUMN is_duration_estimated boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT app_tasks_estimate_has_duration_check
        CHECK (NOT is_duration_estimated OR duration_minutes IS NOT NULL);

ALTER TABLE app_assistant_profile
    ADD COLUMN is_estimating_task_time boolean NOT NULL DEFAULT true;
