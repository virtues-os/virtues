-- 0180_add_text_refs
--
-- The refs written in the text of a page or a chat message, one row per
-- (page or message, ref URL), so a question like "which chats name this
-- person" or "which pages link here" is an index lookup instead of a scan of
-- every page and every message.
--
-- A ref is a markdown link to an app route: `[label](/kind/id)`, the editor's
-- `![@label](/kind/id)`, or `[label](/kind/id "title")`. Only the kinds a
-- reader asks about are kept: page, chat, project, and the subjects with a
-- route (person, place, org, object, day, year). A reply cites a page as
-- `/record/app_pages/<id>`, which is kept as `/page/<id>`. The id stops at
-- `?` or `#`, which carry a viewer's state and never belong to an id.
--
-- The rows are derived. Triggers keep them in step with `app_pages.content`
-- and `app_chat_messages.content` on every write path, and the foreign keys
-- drop them with their page or message. `from_url` repeats the page's or the
-- chat's route so both directions are one index scan.

CREATE FUNCTION app_text_refs_in(body text) RETURNS SETOF text
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT DISTINCT regexp_replace(m[1], '^/record/app_pages?/', '/page/')
    FROM regexp_matches(
        coalesce(body, ''),
        '\]\((/(?:page|chat|project|person|place|org|object|day|year|record/app_pages?)/[^/?#)\s"]+)(?=[?#)\s])',
        'g'
    ) AS m
$$;

CREATE TABLE app_text_refs (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    from_url   text NOT NULL,
    to_url     text NOT NULL,
    page_id    text REFERENCES app_pages (id) ON DELETE CASCADE,
    message_id text REFERENCES app_chat_messages (id) ON DELETE CASCADE,
    CONSTRAINT app_text_refs_one_source_check CHECK (num_nonnulls(page_id, message_id) = 1)
);

CREATE UNIQUE INDEX idx_app_text_refs_page ON app_text_refs (page_id, to_url) WHERE page_id IS NOT NULL;
CREATE UNIQUE INDEX idx_app_text_refs_message ON app_text_refs (message_id, to_url) WHERE message_id IS NOT NULL;
CREATE INDEX idx_app_text_refs_from ON app_text_refs (from_url, to_url);
CREATE INDEX idx_app_text_refs_to ON app_text_refs (to_url, from_url);

CREATE FUNCTION app_text_refs_of_page() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.content IS NOT DISTINCT FROM OLD.content THEN
        RETURN NULL;
    END IF;
    DELETE FROM app_text_refs WHERE page_id = NEW.id;
    INSERT INTO app_text_refs (from_url, to_url, page_id)
    SELECT '/page/' || NEW.id, r, NEW.id
    FROM app_text_refs_in(NEW.content) AS r
    WHERE r <> '/page/' || NEW.id;
    RETURN NULL;
END
$$;

CREATE TRIGGER app_text_refs_of_page
    AFTER INSERT OR UPDATE OF content ON app_pages
    FOR EACH ROW EXECUTE FUNCTION app_text_refs_of_page();

CREATE FUNCTION app_text_refs_of_message() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE'
       AND NEW.content IS NOT DISTINCT FROM OLD.content
       AND NEW.chat_id IS NOT DISTINCT FROM OLD.chat_id THEN
        RETURN NULL;
    END IF;
    DELETE FROM app_text_refs WHERE message_id = NEW.id;
    INSERT INTO app_text_refs (from_url, to_url, message_id)
    SELECT '/chat/' || NEW.chat_id, r, NEW.id
    FROM app_text_refs_in(NEW.content) AS r
    WHERE r <> '/chat/' || NEW.chat_id;
    RETURN NULL;
END
$$;

CREATE TRIGGER app_text_refs_of_message
    AFTER INSERT OR UPDATE OF content, chat_id ON app_chat_messages
    FOR EACH ROW EXECUTE FUNCTION app_text_refs_of_message();

-- What is already written.
INSERT INTO app_text_refs (from_url, to_url, page_id)
SELECT '/page/' || p.id, r, p.id
FROM app_pages p, app_text_refs_in(p.content) AS r
WHERE r <> '/page/' || p.id;

INSERT INTO app_text_refs (from_url, to_url, message_id)
SELECT '/chat/' || m.chat_id, r, m.id
FROM app_chat_messages m, app_text_refs_in(m.content) AS r
WHERE r <> '/chat/' || m.chat_id;
