-- The answer servers send is now Setup's Welcome question, "What brings you
-- here?", with five new ids: insights, days, threads, numbers, ownership.
--
-- Old answers map the way the server's own migration maps them: 'days'
-- stays, 'patterns' is 'numbers', and 'memory' and 'habit', which have no
-- answer that means the same, go back to NULL (not said).
ALTER TABLE accounts DROP CONSTRAINT IF EXISTS accounts_start_with_check;

UPDATE accounts
SET start_with = CASE start_with
    WHEN 'patterns' THEN 'numbers'
    WHEN 'memory' THEN NULL
    WHEN 'habit' THEN NULL
    ELSE start_with
END
WHERE start_with IN ('patterns', 'memory', 'habit');

ALTER TABLE accounts
    ADD CONSTRAINT accounts_start_with_check
        CHECK (start_with IN ('insights', 'days', 'threads', 'numbers', 'ownership'));
