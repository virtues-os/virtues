-- 0114_add_thread_cover
--
-- A thread can have a cover picture, as a page can: the url of an image in
-- the owner's Drive or one they picked. Null is no cover.

ALTER TABLE app_threads ADD COLUMN cover_url text;
