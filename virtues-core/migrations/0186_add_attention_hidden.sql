-- 0186_add_attention_hidden
--
-- Server items in the Inbox that you chose to hide (`api::attention`). An
-- item's key names its condition ("backup:none"), so a row hides only that
-- condition: when it changes, the item comes back under a new key. `until`
-- is when a Later ends. NULL means you turned the item off, and the row goes
-- once its condition no longer holds.

CREATE TABLE app_attention_hidden (
    key       text PRIMARY KEY,
    until     timestamptz,
    hidden_at timestamptz NOT NULL DEFAULT now()
);
