-- 0135_add_setup_meet_receipts
--
-- Meet yourself shows each sentence beside the records it rests on. The
-- compose step resolves the "Right now you're …" sentence's citations to
-- records (a day page, or a suggested thread's evidence) and keeps them
-- here as [{"label", "route"}], in the order cited.
ALTER TABLE app_setup_meet
    ADD COLUMN now_receipts jsonb NOT NULL DEFAULT '[]'::jsonb;
