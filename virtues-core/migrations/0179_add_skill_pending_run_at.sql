-- 0179_add_skill_pending_run_at
--
-- When a scheduled run that waits inside a window will start. A schedule like
-- "every day between 07:00 and 10:00" claims its slot at 07:00 and picks a
-- random start inside the window. The scheduler writes that start here, so a
-- restart during the wait can start the run at the same moment instead of
-- losing it. Null when no run is waiting.

ALTER TABLE app_skills ADD COLUMN pending_run_at timestamp with time zone;
