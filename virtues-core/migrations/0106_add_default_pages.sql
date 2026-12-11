-- 0106_add_default_pages
--
-- The pages every server writes for its owner once, from text bundled with
-- the server (`api::default_pages`): one row per page the server has made.
--
-- `key` names the bundled page (`founders_letter`, `about_virtues`,
-- `how_to_use`), and `page_id` the page the server made from it. The row is
-- written once and
-- never removed, so the server makes each page once: a page its owner
-- edits, trashes or empties from the trash is never made again. A key a
-- later release adds has no row yet, so that start makes it.
--
-- `page_id` has no foreign key: a purged page must leave its row behind,
-- or the next start would make the page again. Whoever reads the row joins
-- `app_pages` for a page that still exists.

CREATE TABLE app_default_pages (
    key        text PRIMARY KEY,
    page_id    text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
