-- The assistant is called Ada until the owner names it
-- (`assistant_profile::DEFAULT_ASSISTANT_NAME`).
--
-- Earlier migrations leave a new server's one profile row holding 'Virtues'.
-- A server with no chats yet has never talked to its assistant, so it takes
-- the new name. A server whose owner already talks to Virtues keeps that
-- name, since renaming someone you already talk to would be a surprise.

ALTER TABLE app_assistant_profile ALTER COLUMN assistant_name SET DEFAULT 'Ada';

UPDATE app_assistant_profile
SET assistant_name = 'Ada'
WHERE assistant_name = 'Virtues'
  AND NOT EXISTS (SELECT 1 FROM app_chats);
