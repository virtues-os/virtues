-- 0183_mark_bulk_mail_automated
--
-- An email thread is automated when you never wrote in it and every email in
-- it came from an automated address or is bulk mail. Bulk mail sits in one of
-- Gmail's bulk tabs (Promotions, Updates, Forums, Social) without Gmail also
-- calling it Personal, and is neither a forward nor from someone you have
-- written to. `sessionize::threads::is_automated` applies that rule to a
-- thread each time it is cut. This marks the threads already stored, which
-- were judged by sender address alone, so the conversation read stops
-- titling them, offering tasks from them and filing them in projects.
--
-- A thread that mixes bulk mail with mail from an automated address keeps its
-- mark until it is cut again, when new mail joins it: the address list lives
-- in code, not here.
--
-- `updated_at` is left alone. A cut with no saved cursor resumes from the
-- newest `updated_at` (`threads::resume_from`), so moving it to now would skip
-- mail that arrived just before the upgrade.

WITH written_to AS (
    SELECT DISTINCT lower(t.addr) AS addr
      FROM data_communication_email x
     CROSS JOIN LATERAL jsonb_array_elements_text(
             CASE WHEN jsonb_typeof(x.to_emails || x.cc_emails || x.bcc_emails) = 'array'
                  THEN x.to_emails || x.cc_emails || x.bcc_emails ELSE '[]'::jsonb END) t(addr)
     WHERE x.direction = 'sent'
)
UPDATE data_email_session s
   SET is_automated = true
 WHERE NOT s.is_automated
   AND EXISTS (
         SELECT 1 FROM data_communication_email e
          WHERE e.conversation_id = s.conversation_id
            AND e.deleted_at_source IS NULL)
   AND NOT EXISTS (
         SELECT 1 FROM data_communication_email e
          WHERE e.conversation_id = s.conversation_id
            AND e.deleted_at_source IS NULL
            AND (e.direction = 'sent'
                 OR NOT COALESCE(
                      e.labels ?| ARRAY['CATEGORY_PROMOTIONS', 'CATEGORY_UPDATES', 'CATEGORY_FORUMS', 'CATEGORY_SOCIAL']
                      AND NOT e.labels ? 'CATEGORY_PERSONAL',
                      false)
                 OR COALESCE(e.subject, '') ~* '^\s*(re\s*:\s*)*\[?\s*fwd?\s*:'
                 OR lower(e.from_email) IN (SELECT addr FROM written_to)));
