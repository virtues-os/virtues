-- 0153_add_who_suggestions
--
-- A suggestion may be a question about a name: when a first name in a
-- conversation belongs to several people and code cannot tell which one is
-- meant, the Inbox asks who it is (agents/plan/name-resolution-plan.md,
-- step 4). The answer writes an alias that holds in conversations with that
-- person. Its payload holds the name, the person the conversation was with,
-- and the people who have that name.

ALTER TABLE app_suggestions DROP CONSTRAINT app_suggestions_kind_check;
ALTER TABLE app_suggestions
    ADD CONSTRAINT app_suggestions_kind_check CHECK (kind IN ('task', 'file', 'archive', 'who'));
