-- Drop `preorders`.
--
-- Pre-orders closed with the hardware, and the deposit checkout, its
-- webhook handling and its thank-you email are gone from atlas. The table
-- was empty when this ran. The image a rollback would start only writes it
-- on a completed deposit checkout, which can no longer be created.
DROP TABLE IF EXISTS preorders;
