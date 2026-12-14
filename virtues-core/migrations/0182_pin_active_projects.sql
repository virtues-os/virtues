-- The sidebar no longer has a Projects group. A project is in the sidebar
-- when it is pinned, and a new project is pinned as it is made
-- (`api::pins::pin_new_project`).
--
-- This pins, once, the projects the Projects group was showing: the first
-- seven active projects in the owner's order, after any pins already there
-- and in that same order. A project that is already pinned keeps its place.
-- The owner unpins any of them like any other pin.
--
-- The id is the one `ids::generate_id(PIN_PREFIX, &[url])` would give the
-- pin: the first eight bytes of sha256(url || '|').

INSERT INTO app_pins (id, url, sort_order)
SELECT 'pin_' || substr(encode(sha256(convert_to('/project/' || p.id || '|', 'UTF8')), 'hex'), 1, 16),
       '/project/' || p.id,
       (SELECT COALESCE(MAX(sort_order), -1) FROM app_pins) + p.place
FROM (
    SELECT id, row_number() OVER (ORDER BY sort_order ASC, updated_at DESC, id ASC) AS place
    FROM app_projects
    WHERE archived_at IS NULL AND deleted_at IS NULL
    ORDER BY sort_order ASC, updated_at DESC, id ASC
    LIMIT 7
) p
ON CONFLICT DO NOTHING;
