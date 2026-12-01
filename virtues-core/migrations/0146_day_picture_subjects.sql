-- What the day's card can be painted from, and what it was painted as.
--
-- `picture_subjects` is the list the day's scout hands over when it reads the
-- whole day for the page: a few things that were in the day and can be
-- painted, each `{subject, kind, look}`. The card's picker chooses among
-- them, so a card can show something the page itself never names.
--
-- `picture` is the card as it was last painted, `{subject, kind, caption}`.
-- The picker reads the last month of these so it does not paint the same
-- subject again, or the same general kind of subject several days running.
-- A day painted before this column existed has NULL here, and its caption on
-- the page stands in.
ALTER TABLE wiki_days
    ADD COLUMN picture_subjects jsonb,
    ADD COLUMN picture jsonb;
