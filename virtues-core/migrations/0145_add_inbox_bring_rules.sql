-- "Bring mail from David" (`api::inbox`, and
-- agents/plan/inbox-tasks-threads-plan.md, "Two places to change what
-- comes"). A rule in `app_inbox_rules` either keeps items out, as before, or
-- with `is_bring` brings in mail your server would otherwise leave out:
-- mail from someone you have never written to in that conversation.
--
-- A bring rule names mail and a person or a sender, never a thread or the
-- whole kind, since "bring all mail" would bring every newsletter. Mail a
-- bring rule names comes in even when a rule for the whole kind or a thread
-- keeps the rest out. Adding a rule for one person removes the opposite rule
-- for that person, so the two never stand together.
ALTER TABLE app_inbox_rules
    ADD COLUMN is_bring boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT app_inbox_rules_bring_names_mail_from_someone CHECK (
        NOT is_bring
        OR (kind = 'email' AND thread_id IS NULL AND (person_id IS NOT NULL OR sender IS NOT NULL))
    );
