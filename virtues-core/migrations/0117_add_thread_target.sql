-- 0117_add_thread_target
--
-- A thread can aim for a day, a week, a month or a season. `target_on` is the
-- first day of that span (the day itself, the week's Monday, the first of the
-- month, or the first of March, June, September or December) and
-- `target_span` says which span it is. Both are null when the thread has no
-- target, and neither is set without the other.

ALTER TABLE app_threads
    ADD COLUMN target_on date,
    ADD COLUMN target_span text
        CHECK (target_span IN ('day', 'week', 'month', 'season')),
    ADD CONSTRAINT app_threads_target_whole
        CHECK ((target_on IS NULL) = (target_span IS NULL));
