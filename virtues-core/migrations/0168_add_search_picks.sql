-- 0168_add_search_picks
--
-- What the owner typed in ⌘K when they chose a row: one row per choice, with
-- the text (trimmed, lowercased, at most 64 characters) and what the row
-- opens, under the same kinds as `app_visits`. ⌘K uses it to put first the
-- row you have chosen before for the same letters. Frecency in `app_visits`
-- knows what you open often; this knows what you meant by "ma".
--
-- Nothing on a screen shows it, and no tool reads it: the SQL catalog does
-- not list it. The sweeper prunes rows older than the visits' retention.

CREATE TABLE app_search_picks (
    id          BIGSERIAL PRIMARY KEY,
    query       TEXT        NOT NULL,
    kind        TEXT        NOT NULL,
    record_id   TEXT        NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_app_search_picks_occurred_at ON app_search_picks (occurred_at);
