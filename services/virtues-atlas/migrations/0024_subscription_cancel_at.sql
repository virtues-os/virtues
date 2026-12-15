-- When a subscription is set to end, from Stripe's `cancel_at`. A cancelled
-- subscription keeps its status (active or trialing) until that moment, so
-- without this column Billing would show a renewal date for a plan that ends.
ALTER TABLE subscriptions ADD COLUMN IF NOT EXISTS cancel_at timestamptz;
