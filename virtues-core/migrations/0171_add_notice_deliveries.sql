-- 0171_add_notice_deliveries
--
-- Your server's notices (api::notices) reach a phone in one of two ways: your
-- server sends them through Apple push (api::notice_push), or the phone posts
-- them itself after an upload (NoticePoster.swift). This table records, per
-- phone and notice, which way each one went, so neither sends a notice twice
-- and the two never both send the same one.
CREATE TABLE app_notice_deliveries (
    device_id text NOT NULL REFERENCES app_device(id) ON DELETE CASCADE,
    -- `api::notices::Notice::key`, or `seeded` on the one row that says
    -- this phone's notices are sent by push from here on.
    notice_key text NOT NULL,
    -- `push`: sent through Apple, with Apple's answer below.
    -- `phone`: the list handed it to the phone to post itself.
    -- `seed`: it was already waiting when push started for this phone.
    via text NOT NULL CHECK (via IN ('push', 'phone', 'seed')),
    apns_status integer,
    apns_reason text,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, notice_key)
);
