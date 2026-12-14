-- 0185_add_skill_view_writes
--
-- What each skill's view wrote with `virtues.write`: the command, the table
-- it named, how many rows it changed and when. The statement itself is not
-- kept, because its values are often your own words. The server keeps 90
-- days (`server::skill_views`).

CREATE TABLE app_skill_view_writes (
    id            bigserial PRIMARY KEY,
    skill_id      text NOT NULL REFERENCES app_skills(id) ON UPDATE CASCADE ON DELETE CASCADE,
    command       text NOT NULL,
    table_name    text,
    rows_affected bigint NOT NULL,
    occurred_at   timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX app_skill_view_writes_skill_idx ON app_skill_view_writes (skill_id, occurred_at DESC);
