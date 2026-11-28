-- 0115_rename_thread_state_dropped_to_archived
--
-- The thread state `dropped` is named `archived`: a thread put away without
-- being finished. `archived_at` is unchanged and is still set for every
-- ended thread, finished or archived.
--
-- The two checks from 0113 name the old value, so they are dropped first and
-- put back with the new one.

ALTER TABLE app_threads
    DROP CONSTRAINT app_threads_state_check,
    DROP CONSTRAINT app_threads_state_ended_check;

UPDATE app_threads SET state = 'archived' WHERE state = 'dropped';

ALTER TABLE app_threads
    ADD CONSTRAINT app_threads_state_check
        CHECK (state IN ('active', 'background', 'finished', 'archived')),
    ADD CONSTRAINT app_threads_state_ended_check
        CHECK ((archived_at IS NOT NULL) = (state IN ('finished', 'archived')));
