-- 0184_remove_project_suggestions
--
-- Your server no longer suggests projects. It asked for up to five once, at
-- the end of Setup, and later named one for every chain of message
-- conversations that continued each other. Too many were wrong to be worth
-- their place in the Inbox. Projects already made from a suggestion are not
-- touched.
--
-- The suggestions and the first tasks Meet yourself proposed for them are
-- deleted: nothing reads them now, and their evidence quoted your messages.
-- The tables stay, empty, so an older release still finds them after a
-- rollback.

DELETE FROM app_setup_task_proposals;
DELETE FROM app_project_suggestions;
