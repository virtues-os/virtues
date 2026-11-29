-- 0119_add_thread_main_subject
--
-- A thread can name what it is mainly about: one person, place,
-- organization or thing, as its ref url (`/person/<id>`). The others it
-- links stay as they are. Null is no main subject.

ALTER TABLE app_threads
    ADD COLUMN main_subject_url text
        CHECK (main_subject_url ~ '^/(person|place|org|thing)/[^/?#]+$');
