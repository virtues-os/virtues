-- 0121_add_setup_meet
--
-- What the setup pass composes for Meet yourself, once per server. The
-- wall's other cards (days, findings, threads, calendar, places, people,
-- photos) are read from their own tables when the page asks; these hold
-- only what a model wrote:
--
-- app_setup_meet: the one run of the compose step (its single model call
--   writes the first read, a pull quote, a sentence about your life now, one
--   about it over the years, and first tasks for each suggested thread) and
--   the meet-yourself skill's run after it. `years` keeps what the step
--   read from your longer history for the wall's "Over the years" side (the
--   people you have messaged for years, the places your calendar goes back
--   to), because those reads cover years of rows and the page asks every
--   few seconds. One row.
-- app_setup_task_proposals: first tasks for a suggested thread, each from a
--   record in that thread's evidence. Starting the thread makes the ones
--   the person kept into tasks; the rest go with the suggestion.
-- app_setup_discoveries: what the meet-yourself skill found, each card
--   citing the records it rests on.
--
-- It also drops app_thread_suggestions.is_sensitive: suggestions are one
-- list, with no separate group kept closed.

CREATE TABLE app_setup_meet (
    id text PRIMARY KEY DEFAULT 'meet' CHECK (id = 'meet'),
    -- 'waiting' from the moment the pass starts, so a pass is not done
    -- until this step has run.
    state text NOT NULL CHECK (state IN ('waiting', 'running', 'done', 'skipped')),
    -- Why the step ended without writing: 'setup_limit', 'thin', 'failed'.
    outcome text,
    first_read_page_id text REFERENCES app_pages(id) ON DELETE SET NULL,
    quote_text text,
    quote_day date,
    now_line text,
    always_line text,
    years jsonb NOT NULL DEFAULT '{}'::jsonb,
    started_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    discoveries_started_at timestamptz,
    discoveries_ended_at timestamptz
);

CREATE TABLE app_setup_task_proposals (
    id text PRIMARY KEY,
    suggestion_id text NOT NULL REFERENCES app_thread_suggestions(id) ON DELETE CASCADE,
    title text NOT NULL,
    from_route text NOT NULL,
    from_label text NOT NULL,
    position integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX app_setup_task_proposals_suggestion ON app_setup_task_proposals (suggestion_id, position);

CREATE TABLE app_setup_discoveries (
    id text PRIMARY KEY,
    title text NOT NULL,
    line text NOT NULL,
    routes text[] NOT NULL,
    position integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE app_thread_suggestions DROP COLUMN is_sensitive;
