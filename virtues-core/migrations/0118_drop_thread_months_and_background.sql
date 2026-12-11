-- 0118_drop_thread_months_and_background
--
-- Two things a thread no longer has.
--
-- `months` was to hold a paragraph the server wrote for each closed month.
-- Nothing ever wrote one and no page showed one, so the column goes.
--
-- Background threads are out of the app for now: no page offers the state
-- and the server reads a request for it as active. A thread that was in the
-- background becomes active, so it is listed with the rest and nothing is
-- hidden. The check on `state` still allows `background`, so the state can
-- come back without a migration.

ALTER TABLE app_threads DROP COLUMN months;

UPDATE app_threads SET state = 'active' WHERE state = 'background';
