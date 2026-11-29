-- 0107_start_with_welcome_answers
--
-- `start_with` now holds the answer to Setup's Welcome question, "What
-- brings you here?", whose five answers replace the five the You step used
-- to ask. The new ids are the ones in `api::profile::StartWith`.
--
-- An old answer with the same meaning keeps it: 'days' stays, and 'patterns'
-- (charts of your own sleep, health and time) is 'numbers'. 'memory' and
-- 'habit' have no answer that means the same thing, so they go back to NULL,
-- which reads as not said. The account service's migration 0022 maps the
-- same way.

ALTER TABLE app_user_profile DROP CONSTRAINT IF EXISTS app_user_profile_start_with_check;

UPDATE app_user_profile
SET start_with = CASE start_with
    WHEN 'patterns' THEN 'numbers'
    WHEN 'memory' THEN NULL
    WHEN 'habit' THEN NULL
    ELSE start_with
END
WHERE start_with IN ('patterns', 'memory', 'habit');

ALTER TABLE app_user_profile
    ADD CONSTRAINT app_user_profile_start_with_check
        CHECK (start_with IN ('insights', 'days', 'threads', 'numbers', 'ownership'));
