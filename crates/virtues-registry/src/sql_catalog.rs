//! The SQL catalog: which tables the model may query, and what it is told
//! about each of them BEFORE it writes a line of SQL.
//!
//! This lived in `virtues-core::tools::sql_query`, where it served
//! `list_tables`, `get_schema` and the error explainer — every one of which
//! runs AFTER the model has already decided what to write. The paragraph the
//! model reads first, the `sql_query` tool description in `tools.rs`, was a
//! separate hand-written list of table NAMES with a prose gloss each, and no
//! columns at all. The columns were one `get_schema` call away, and the
//! description said to make that call "when uncertain".
//!
//! Measured on a live box over fourteen days (2026-09-20): 418 `sql_query`
//! calls, 4 of them `get_schema`, none `list_tables`. The model is never
//! uncertain. Of the 11 failures, 9 were an invented column — `day` for a
//! view whose column is `date`, `attendees` for `attendee_identifiers`,
//! `title` for `page_title`, `notes`, `is_from_me` — and the other two were
//! a bare `occurred_at`/`date` in a join. Every one recovered on the next
//! call, because the error hands back the real column list; every one also
//! cost a round trip of the whole context and a red block in the chat.
//!
//! The text-to-SQL literature settled this years ago: the schema goes in the
//! prompt, and the compact `table(col, col, …)` form scores within a point of
//! full DDL at a third of the tokens. So the description is now GENERATED
//! from this catalog by [`prompt_block`], the way `get_schema` always was —
//! one source, and the drift that put `entity_references` (a table that does
//! not exist) in the hand-written list cannot recur for columns.
//!
//! It lives in the registry rather than core because the tool description is
//! built here, and the registry may not depend on core.

use serde::Serialize;
use std::collections::HashMap;

/// Table metadata for `get_schema`, `list_tables` and the prompt block.
#[derive(Debug, Clone, Serialize)]
pub struct TableMetadata {
    /// One line on what the table holds. Also the visibility fence: a table
    /// with no entry here is not advertised to the model at all.
    pub description: &'static str,
    /// Groups the prompt block. Every value used here must appear in
    /// [`CATEGORY_ORDER`], or the table silently vanishes from the prompt —
    /// a test enforces it.
    pub category: &'static str,
    /// The columns worth querying. Not exhaustive (every table also has
    /// `id`, `created_at`, `updated_at`, and data tables their `source_*`
    /// and `metadata`) — `get_schema` gives the full set with types.
    pub key_columns: &'static [&'static str],
    /// How to reach the row's related entities. Returned by `get_schema`.
    pub join_hint: Option<&'static str>,
    /// One clause the model needs BEFORE it writes the query and that the
    /// column list cannot say: a sign convention, a jsonb shape, a view that
    /// looks like a table. Rendered in the prompt block after the columns.
    /// Kept to a clause on purpose — the whole block sits in every turn.
    pub note: Option<&'static str>,
}

/// The order the prompt block renders categories in. Table names carry their
/// group as a prefix, so the block separates groups with a blank line and no
/// heading.
///
/// A category present in the catalog and absent here would drop its tables
/// from the prompt without any error, which is the same failure class as the
/// undescribed-table fence below (`get_table_metadata` docs) — so a test
/// checks the two against each other.
pub const CATEGORY_ORDER: &[&str] = &[
    "health",
    "location",
    "communication",
    "calendar",
    "financial",
    "activity",
    "content",
    "environment",
    "wiki_entity",
    "wiki_temporal",
    "wiki_reference",
    "wiki",
    "tasks",
    "projects",
    "chats",
];

/// The block the model reads: every queryable table, its columns, and the
/// one-clause trap where there is one.
///
/// ```text
/// data_health_heart_rate(bpm, occurred_at)
/// data_health_sleep(started_at, ended_at, duration_minutes, …)
/// ```
///
/// One line per table, so a model scanning for a name finds its columns on
/// the same line. Descriptions are NOT rendered — they are for `list_tables`,
/// and forty sentences would double the block for prose the model does not
/// need once it can see the columns. Only `note` makes it in.
pub fn prompt_block() -> String {
    let catalog = get_table_metadata();
    let mut out = String::new();
    for category in CATEGORY_ORDER {
        let mut tables: Vec<(&&str, &TableMetadata)> = catalog
            .iter()
            .filter(|(_, m)| m.category == *category)
            .collect();
        if tables.is_empty() {
            continue;
        }
        tables.sort_by_key(|(name, _)| **name);
        if !out.is_empty() {
            out.push('\n');
        }
        for (name, meta) in tables {
            out.push_str(name);
            out.push('(');
            out.push_str(&meta.key_columns.join(", "));
            out.push(')');
            if let Some(note) = meta.note {
                out.push_str(" — ");
                out.push_str(note);
            }
            out.push('\n');
        }
    }
    out
}

/// Static table metadata — descriptions, key queryable columns, and the fence
/// that decides which tables the model can see at all.
///
/// The health tables carry no note. The `deleted_at_source` filter they all
/// need is a single rule in the `sql_query` description in `tools.rs`.
pub fn get_table_metadata() -> HashMap<&'static str, TableMetadata> {
    let mut m = HashMap::new();

    // ============================================================================
    // DATA TABLES - Health
    // ============================================================================
    m.insert("data_health_heart_rate", TableMetadata {
        description: "Heart rate BPM measurements from wearables",
        category: "health",
        key_columns: &["bpm", "occurred_at"],
        join_hint: None,
        note: None,
    });
    m.insert("data_health_hrv", TableMetadata {
        description: "Heart rate variability measurements in milliseconds",
        category: "health",
        key_columns: &["hrv_ms", "occurred_at"],
        join_hint: None,
        note: None,
    });
    m.insert("data_health_steps", TableMetadata {
        description: "Step count records (may have multiple per day)",
        category: "health",
        key_columns: &["step_count", "occurred_at"],
        join_hint: None,
        note: None,
    });
    m.insert("data_health_sleep", TableMetadata {
        description: "Sleep sessions with duration and quality metrics",
        category: "health",
        key_columns: &["started_at", "ended_at", "duration_minutes", "sleep_quality_score", "sleep_stages"],
        join_hint: None,
        note: None,
    });
    m.insert("data_health_workout", TableMetadata {
        description: "Exercise and workout sessions",
        category: "health",
        key_columns: &["workout_type", "started_at", "ended_at", "duration_minutes", "calories_burned", "distance_km", "avg_heart_rate", "max_heart_rate"],
        join_hint: None,
        note: None,
    });
    m.insert("data_health_active_energy", TableMetadata {
        description: "Active energy burned, in kilocalories",
        category: "health",
        key_columns: &["kcal", "occurred_at"],
        join_hint: None,
        note: None,
    });
    m.insert("data_health_distance", TableMetadata {
        description: "Distance moved, in meters",
        category: "health",
        key_columns: &["meters", "occurred_at"],
        join_hint: None,
        note: None,
    });

    // ============================================================================
    // DATA TABLES - Location
    // ============================================================================
    m.insert("data_location_point", TableMetadata {
        description: "Raw GPS coordinates (high volume, use sparingly)",
        category: "location",
        key_columns: &["latitude", "longitude", "occurred_at"],
        join_hint: None,
        note: Some("high volume; prefer data_location_visit"),
    });
    m.insert("data_location_visit", TableMetadata {
        description: "Place visits with arrival/departure times; the place's name is on wiki_places, through the join",
        category: "location",
        key_columns: &["latitude", "longitude", "started_at", "ended_at", "duration_minutes"],
        join_hint: Some("JOIN wiki_refs er ON er.source_table = 'data_location_visit' AND er.source_id = data_location_visit.id JOIN wiki_places ON er.entity_id = wiki_places.id AND er.entity_type = 'place'"),
        note: None,
    });

    // ============================================================================
    // DATA TABLES - Communication
    // ============================================================================
    m.insert("data_communication_email", TableMetadata {
        description: "Email messages from Gmail, etc.",
        category: "communication",
        key_columns: &["subject", "body", "from_email", "from_name", "to_emails", "direction", "is_read", "labels", "conversation_id", "occurred_at"],
        join_hint: Some("JOIN wiki_refs er ON er.source_table = 'data_communication_email' AND er.source_id = data_communication_email.id JOIN wiki_people ON er.entity_id = wiki_people.id AND er.entity_type = 'person'"),
        // The model reads `labels` as text[] and writes `labels && ARRAY[...]`,
        // which Postgres rejects for jsonb.
        note: Some("labels and to_emails are jsonb arrays of strings: filter with labels ? 'IMPORTANT' or labels ?| ARRAY['A','B'], never ANY(labels) or &&"),
    });
    m.insert("data_communication_message", TableMetadata {
        description: "Chat messages (iMessage, SMS, etc.)",
        category: "communication",
        key_columns: &["body", "channel", "from_identifier", "from_name", "to_identifiers", "is_read", "is_group_message", "conversation_id", "occurred_at"],
        // A message links to the person on the other end via wiki_refs:
        // role='sender' for messages you received, role='recipient' for messages you
        // sent. Filter both to get a full thread with someone; the message's own
        // direction is in metadata->>'is_from_me'.
        join_hint: Some("JOIN wiki_refs er ON er.source_table = 'data_communication_message' AND er.source_id = data_communication_message.id AND er.entity_type = 'person' AND er.role IN ('sender','recipient') JOIN wiki_people ON er.entity_id = wiki_people.id"),
        // `is_from_me` was a guessed column on a live box. It is a metadata
        // key, and the person on the other end is only reachable via wiki_refs.
        note: Some("direction is metadata->>'is_from_me'; the other person is via wiki_refs role sender/recipient"),
    });
    m.insert("data_communication_transcription", TableMetadata {
        description: "Transcripts of audio recordings and meetings",
        category: "communication",
        key_columns: &["text", "title", "summary", "duration_seconds", "started_at", "ended_at", "speaker_count"],
        join_hint: None,
        note: Some("source_table 'meeting' = a whole meeting"),
    });
    // Tables that hold real data and were never described, so the agent could
    // see them only because the old catalog listed everything matching
    // `data_%`/`wiki_%`. Now that an undescribed table is a hidden table, the
    // omission would have silently taken the owner's own recordings, weather and
    // notes out of reach — so they are described here deliberately.
    m.insert("data_audio_recording", TableMetadata {
        description: "Microphone recordings captured by the phone — one row per chunk. Join to transcriptions on source_stream_id for the words.",
        category: "communication",
        key_columns: &["started_at", "ended_at", "duration_seconds", "is_silent"],
        join_hint: Some("JOIN data_communication_transcription t ON t.source_stream_id = data_audio_recording.source_stream_id"),
        note: Some("no words; text is in data_communication_transcription via source_stream_id"),
    });
    m.insert("data_audio_session", TableMetadata {
        description: "Conversations, derived by grouping adjacent transcription chunks into one sitting",
        category: "communication",
        key_columns: &["started_at", "ended_at", "speaker_mode", "member_count", "content"],
        join_hint: None,
        note: None,
    });
    m.insert("data_message_session", TableMetadata {
        description: "Message sessions: one row per chat per day, cut at each night; a conversation when two or more people spoke; content holds the turns in order",
        category: "communication",
        key_columns: &["conversation_id", "started_at", "content", "title"],
        join_hint: Some("JOIN data_communication_message m ON m.conversation_id = data_message_session.conversation_id AND m.occurred_at BETWEEN data_message_session.started_at AND data_message_session.ended_at"),
        note: Some("members: its conversation's messages within the span"),
    });
    m.insert("data_email_session", TableMetadata {
        description: "Email conversations: one row per thread, each email's own words",
        category: "communication",
        key_columns: &["subject", "content"],
        join_hint: None,
        note: None,
    });
    m.insert("data_ai_chat_session", TableMetadata {
        description: "Imported AI chats: one row per chat",
        category: "content",
        key_columns: &["content"],
        join_hint: None,
        note: None,
    });
    m.insert("data_session_exchange", TableMetadata {
        description: "Exchanges: stretches of back and forth inside a message conversation, in order",
        category: "communication",
        key_columns: &["session_id", "started_at", "heading"],
        join_hint: Some("JOIN data_message_session s ON s.id = data_session_exchange.session_id AND data_session_exchange.session_record_type = 'message_session'"),
        note: None,
    });

    // ============================================================================
    // DATA TABLES - Calendar
    // ============================================================================
    m.insert("data_calendar_event", TableMetadata {
        // "with attendees" is how a model comes to write `attendees` — the
        // description is the only prose it sees, and a word that is not a
        // column reads as one. Name the column instead: on a live box the
        // query `attendees::text ILIKE '%name%'` failed exactly this way.
        description: "Calendar events; attendees are in attendee_identifiers (an array of handles), location in location_name",
        category: "calendar",
        key_columns: &["title", "description", "calendar_name", "status", "response_status", "organizer_identifier", "attendee_identifiers", "location_name", "started_at", "ended_at", "is_all_day"],
        join_hint: Some("JOIN wiki_refs er ON er.source_table = 'data_calendar_event' AND er.source_id = data_calendar_event.id"),
        note: Some("attendee_identifiers are raw handles; people via wiki_refs role attendee; repeating events are stored 60 days ahead"),
    });

    // ============================================================================
    // DATA TABLES - Financial (amounts in cents)
    // ============================================================================
    m.insert("data_financial_account", TableMetadata {
        description: "Bank, credit, and investment accounts",
        category: "financial",
        key_columns: &["account_name", "account_type", "institution_name", "currency", "current_balance", "available_balance"],
        join_hint: None,
        note: None,
    });
    m.insert("data_financial_transaction", TableMetadata {
        // positive=expense, negative=credit — Plaid's convention, which is what
        // the collector writes. This said the opposite, so a model looking for
        // spending wrote `WHERE amount < 0` and saw under one percent of the
        // record.
        description: "Transactions (amounts in cents, positive=money out, negative=refund or credit)",
        category: "financial",
        key_columns: &["account_id", "amount", "currency", "merchant_name", "merchant_category", "description", "category", "is_pending", "transaction_type", "payment_channel", "occurred_at"],
        join_hint: Some("JOIN data_financial_account ON account_id = data_financial_account.id"),
        // FinanceKit rows written before the phone sent a direction are all
        // positive, deposits and card payments included; the lifeline's spend
        // and income skip them, and a model's query has to as well.
        note: Some("cents; positive = money out; group by merchant_category (Plaid, or apple_finance with a merchant code) or transaction_type (apple_finance); NULL transaction_type (apple_finance) = no direction: not spend or income"),
    });
    m.insert("data_financial_asset", TableMetadata {
        description: "Investment holdings (stocks, crypto, etc.)",
        category: "financial",
        key_columns: &["account_id", "asset_type", "symbol", "name", "quantity", "cost_basis", "current_value", "currency", "occurred_at"],
        join_hint: Some("JOIN data_financial_account ON account_id = data_financial_account.id"),
        note: None,
    });
    m.insert("data_financial_liability", TableMetadata {
        description: "Loans, mortgages, and debt",
        category: "financial",
        key_columns: &["account_id", "liability_type", "principal", "interest_rate", "minimum_payment", "next_payment_due_date", "currency", "occurred_at"],
        join_hint: Some("JOIN data_financial_account ON account_id = data_financial_account.id"),
        note: None,
    });

    // ============================================================================
    // DATA TABLES - Activity
    // ============================================================================
    m.insert("data_activity_app_session", TableMetadata {
        description: "Desktop/mobile app usage sessions",
        category: "activity",
        key_columns: &["app_name", "started_at", "ended_at", "window_title"],
        join_hint: None,
        note: None,
    });
    // What the owner opens inside Virtues (migration 0031), so the assistant
    // and a skill can see what the owner comes to Virtues for, and when.
    m.insert("app_visits", TableMetadata {
        description: "Each time the owner opened something in the Virtues app by their own click, tap or ⌘K choice: kind is chat, page, project, skill, person, place, org, object, day, bookmark, photo, record, setting or command, and record_id names it. Tabs restored on reload and things the assistant opened are not logged. A repeat within a minute is one row; rows are kept 90 days",
        category: "activity",
        key_columns: &["kind", "record_id", "occurred_at"],
        join_hint: Some("a chat: app_chats.id = record_id; a page: app_pages.id = record_id; a project: app_projects.id = record_id"),
        note: None,
    });
    m.insert("data_activity_web_browsing", TableMetadata {
        description: "Web browsing history",
        category: "activity",
        // `title` was a guessed column on a live box; it is `page_title`.
        key_columns: &["url", "domain", "page_title", "occurred_at"],
        join_hint: None,
        note: None,
    });

    // ============================================================================
    // DATA TABLES - Content
    // ============================================================================
    m.insert("data_content_document", TableMetadata {
        description: "Saved documents and notes",
        category: "content",
        key_columns: &["title", "content", "document_type", "tags", "is_authored", "occurred_at", "last_modified_time"],
        join_hint: None,
        note: None,
    });
    m.insert("data_content_conversation", TableMetadata {
        description: "Past AI chat conversation history",
        category: "content",
        key_columns: &["conversation_id", "message_id", "role", "content", "provider", "occurred_at"],
        join_hint: None,
        note: None,
    });
    m.insert("data_activity_listening", TableMetadata {
        description: "Spotify plays",
        category: "activity",
        key_columns: &["started_at", "played_ms", "kind", "title", "artist_name", "album_name", "is_skipped"],
        join_hint: None,
        note: None,
    });
    m.insert("data_financial_purchase", TableMetadata {
        description: "Amazon order items",
        category: "financial",
        key_columns: &["occurred_at", "order_id", "item_name", "quantity", "total_cents", "currency", "status"],
        join_hint: None,
        note: None,
    });
    m.insert("data_content_photo", TableMetadata {
        description: "Every photo and video in the iPhone's library: when and where it was taken. Only favorites (is_favorite) have a picture (asset_id) and a description (extraction_text)",
        category: "content",
        key_columns: &["occurred_at", "kind", "is_favorite", "latitude", "longitude", "note", "extraction_text", "deleted_at_source"],
        join_hint: Some("JOIN app_drive_files f ON f.id = data_content_photo.asset_id"),
        note: None,
    });
    m.insert("data_content_bookmark", TableMetadata {
        description: "Saved/starred content (GitHub stars, browser bookmarks, etc.)",
        category: "content",
        key_columns: &["url", "title", "description", "source_platform", "bookmark_type", "author", "tags", "occurred_at"],
        join_hint: None,
        note: None,
    });

    // ============================================================================
    // DATA TABLES - Environment
    // ============================================================================
    m.insert("data_environment_weather", TableMetadata {
        description: "Weather where the owner was. Holds BOTH observations and forecasts — filter is_forecast = false for what actually happened.",
        category: "environment",
        key_columns: &["occurred_at", "is_forecast", "temperature_c", "apparent_c", "latitude", "longitude"],
        join_hint: None,
        note: Some("is_forecast = false for what happened"),
    });

    // ============================================================================
    // WIKI TABLES - Narrative
    // ============================================================================
    m.insert("wiki_articles", TableMetadata {
        description: "Links a wiki subject (person/place/organization/day) to the page holding its written article",
        category: "wiki",
        key_columns: &["subject_type", "subject_id", "page_id"],
        join_hint: Some("JOIN app_pages p ON p.id = wiki_articles.page_id"),
        note: Some("the text is app_pages at page_id"),
    });
    // The one non-`data_`/`wiki_` relation the model is sent to: the join
    // hint above points here, the reader role is granted it at boot, and
    // yet `get_schema` refused to describe it ("Can only get schema for
    // data_* or wiki_* tables") — a destination it was given directions to
    // and then refused directions at. Cataloged, so every fence agrees.
    m.insert("app_pages", TableMetadata {
        description: "Pages: the written text of a wiki article (via wiki_articles.page_id) and the owner's own pages, as markdown",
        category: "wiki",
        key_columns: &["title", "content", "kind", "icon", "tags"],
        join_hint: Some("JOIN wiki_articles a ON a.page_id = app_pages.id"),
        note: Some("filter deleted_at IS NULL"),
    });
    // The task list, read here; written only through create_task and
    // update_task so every change reaches the task's history.
    m.insert("app_tasks", TableMetadata {
        description: "The owner's to-do list. status open, active (being worked), done or dismissed; due_on is the deadline day, planned_at the planned start. Its home, one at most: project_id (app_projects), else person_id, place_id, org_id or object_id; app_task_links lists what else it is about. One that recurs comes back recur_every recur_unit after the owner finishes it. priority is low, medium, high or null",
        category: "tasks",
        key_columns: &["title", "notes", "status", "due_on", "planned_at", "project_id", "person_id", "place_id", "org_id", "object_id", "recur_every", "recur_unit", "priority", "closed_at"],
        join_hint: None,
        note: Some("not closed: status IN ('open','active')"),
    });
    m.insert("app_task_links", TableMetadata {
        description: "What else a task is about: one target per row",
        category: "tasks",
        key_columns: &["task_id", "project_id", "person_id", "place_id", "org_id", "object_id"],
        join_hint: None,
        note: None,
    });
    // Projects and chats with Virtues. The reader login can see only some of
    // a chat's columns (`server/skill_views.rs`), so key_columns stays inside
    // that grant, and a test checks every key column against it.
    m.insert("app_projects", TableMetadata {
        description: "The owner's projects: a folder for something in their life, such as a remodel, a race, a class or an interest. A project holds tasks, chats and pages (app_project_items) and the records linked to it (wiki_project_records). instructions is its brief, the sentence that says what belongs in it; goal is what it aims for, optional, with an optional target date (target_on). A project has no state: archived_at is when the owner archived it, and an archived project is out of the working lists. The server adds the records clearly about a project to every project that is not archived. is_tracking is Virtues Tracking, on only with a goal. app_project_time holds spans of time spent in the app on the project",
        category: "projects",
        key_columns: &["name", "instructions", "goal", "archived_at"],
        join_hint: Some("its items: app_project_items WHERE project_id = app_projects.id; its tasks: app_tasks.project_id; its chats: app_chats.project_id"),
        note: Some("open: archived_at IS NULL AND deleted_at IS NULL"),
    });
    m.insert("app_project_items", TableMetadata {
        description: "What the owner placed in a project, one row per item, addressed by url (/chat/<id>, /page/<id>, /person/<id>, a web link). role library grounds the project's chats, manuscript is the owner's own draft, pin is a link only. A project's records are in wiki_project_records",
        category: "projects",
        key_columns: &["project_id", "url", "role", "added_at"],
        join_hint: None,
        note: Some("url names the item, e.g. /page/<id>"),
    });
    m.insert("wiki_project_records", TableMetadata {
        description: "The records linked to each project, one row per record: conversations, calendar events, transactions, saved links, documents and photos. made_by is model when the server filed it, with its reason, and you when the owner added it",
        category: "projects",
        key_columns: &["project_id", "url", "source_table", "source_id", "made_by", "reason"],
        join_hint: Some("the record itself: the table named in source_table WHERE id = source_id; url is the page it opens on"),
        note: None,
    });
    m.insert("app_chats", TableMetadata {
        description: "The owner's chats with the Virtues assistant, one row each. Chats in other AI apps are data_content_conversation",
        category: "chats",
        key_columns: &["title", "project_id"],
        join_hint: Some("JOIN app_chat_messages m ON m.chat_id = app_chats.id"),
        note: Some("filter deleted_at IS NULL"),
    });
    m.insert("app_chat_messages", TableMetadata {
        description: "The messages of a chat with Virtues: who wrote each (role user or assistant) and its text. Tool calls and reasoning are not readable",
        category: "chats",
        key_columns: &["chat_id", "role", "content", "sequence_num"],
        join_hint: Some("JOIN app_chats c ON c.id = app_chat_messages.chat_id"),
        note: Some("order by sequence_num; skip chats whose app_chats.deleted_at is set"),
    });
    m.insert("wiki_notes", TableMetadata {
        description: "Notes and open questions attached to a wiki subject, written by the owner or by the assistant",
        category: "wiki",
        key_columns: &["subject_type", "subject_id", "kind", "body", "author", "resolved_at"],
        join_hint: None,
        note: None,
    });
    m.insert("wiki_chapters", TableMetadata {
        description: "The chapters of the owner's life — their own gapless partition of it into named eras, authored in the narrative interview and never inferred. A day's chapter is a range lookup on started_at/ended_at; each chapter also has a wiki article (subject_type 'chapter')",
        category: "wiki",
        key_columns: &["title", "kind", "started_at", "ended_at", "is_current", "changepoint", "summary"],
        join_hint: None,
        note: Some("owner-authored eras; a day's chapter is the row spanning it"),
    });
    m.insert("wiki_rules", TableMetadata {
        description: "Standing instructions the owner has given about how their record is written — 'avoid' subjects to leave alone, 'defend' ones to state carefully",
        category: "wiki",
        key_columns: &["rule", "kind", "active"],
        join_hint: None,
        note: None,
    });
    // Advertised because they are real subjects now. The fence keys on having
    // a description, so a table stays invisible to the agent until someone
    // writes one — which is why these two were dark while they were empty, and
    // why they belong here the moment they are not.
    m.insert("wiki_years", TableMetadata {
        description: "A year of the owner's life as a subject: their own title and summary for it",
        category: "wiki",
        key_columns: &["year", "title", "summary"],
        join_hint: Some("id is 'year_YYYY'; the days of a year are wiki_days filtered by EXTRACT(YEAR FROM date)"),
        note: Some("id is 'year_YYYY'"),
    });
    m.insert("wiki_objects", TableMetadata {
        description: "Things: nouns in the owner's life that are not a person, place or organization, named by the owner (a pet, the car, the house). Tasks can sit under one",
        category: "wiki",
        key_columns: &["title", "summary", "started_at", "ended_at"],
        join_hint: Some("a thing's tasks: app_tasks WHERE object_id = wiki_objects.id; dates are optional and often absent"),
        note: Some("named by the owner; app_tasks.object_id joins here"),
    });

    // ============================================================================
    // WIKI TABLES - Entities (resolved nouns)
    // ============================================================================
    m.insert("wiki_people", TableMetadata {
        description: "The people in the owner's life, resolved to one row each",
        category: "wiki_entity",
        key_columns: &["name", "emails", "phones", "relationship_category", "bond", "birthday", "died_on"],
        join_hint: None,
        note: None,
    });
    m.insert("wiki_places", TableMetadata {
        description: "The places of the owner's life, resolved to one row each",
        category: "wiki_entity",
        key_columns: &["name", "category", "address", "latitude", "longitude", "radius_m"],
        join_hint: None,
        note: None,
    });
    m.insert("wiki_orgs", TableMetadata {
        description: "The organizations in the owner's life, resolved to one row each",
        category: "wiki_entity",
        key_columns: &["name", "organization_type", "relationship_type", "role_title", "started_at", "ended_at"],
        join_hint: None,
        note: None,
    });
    m.insert("wiki_aliases", TableMetadata {
        description: "Other words a person, place or organization answers to, such as a nickname or initials. A row with with_person_id holds only in conversations with that person, and one without it holds everywhere. made_by is you, contacts, answer or earlier",
        category: "wiki_entity",
        key_columns: &["entity_type", "entity_id", "alias", "with_person_id"],
        join_hint: Some("JOIN wiki_people ON wiki_aliases.entity_id = wiki_people.id"),
        note: Some("lower(alias) = lower('…'); with_person_id set: only in conversations with that person"),
    });

    // ============================================================================
    // WIKI TABLES - Temporal
    // ============================================================================
    m.insert("wiki_days", TableMetadata {
        // Both relations carry `date`, and the join hint below sends the
        // model straight from one to the other — so a bare `SELECT date`
        // across that join is ambiguous, and a live box answered exactly
        // that. wiki_day_prose already has the date; the join is only
        // needed for wiki_days' own columns.
        description: "Day records; a day's prose lives in the wiki_day_prose view (day_id, date, prose), which already carries date — query it alone for prose, and qualify `date` if you join the two",
        category: "wiki_temporal",
        // `last_edited_by` was here until 0025 dropped it, and this catalog is
        // serialized straight to the model — so the agent was being handed a
        // column whose every mention it wrote came back as an error. `narrated_at`
        // is the live column that answers what the model actually wants to know
        // about a day.
        key_columns: &["date", "start_timezone"],
        join_hint: Some("JOIN wiki_day_prose ON wiki_day_prose.day_id = wiki_days.id"),
        note: Some("prose is in wiki_day_prose, not here"),
    });
    // A VIEW, not a table — and cataloged on purpose. The wiki_days entry
    // above instructs a JOIN on it, and the fence in get_schema refuses
    // anything outside this catalog, so omitting it meant the model was told
    // to join a relation it was then refused a schema for. list_tables
    // includes views for the same reason.
    //
    // `day` was the single most-guessed column on a live box — three of nine
    // invented names in two weeks. The column is `date`.
    m.insert("wiki_day_prose", TableMetadata {
        description: "VIEW: each day's narrated prose (day_id, date, prose). The text of a day page.",
        category: "wiki_temporal",
        key_columns: &["day_id", "date", "prose"],
        join_hint: Some("JOIN wiki_days ON wiki_days.id = wiki_day_prose.day_id"),
        note: Some("a VIEW; the column is date, not day"),
    });
    m.insert("wiki_events", TableMetadata {
        description: "Timeline events within a day",
        category: "wiki_temporal",
        key_columns: &["day_id", "started_at", "ended_at", "auto_label", "auto_location", "user_label", "user_location", "user_notes", "is_unknown", "is_transit"],
        join_hint: Some("JOIN wiki_days ON day_id = wiki_days.id"),
        note: None,
    });

    // ============================================================================
    // WIKI TABLES - References
    // ============================================================================
    m.insert("wiki_refs", TableMetadata {
        description: "Junction table linking entities (people, places, orgs, objects, projects) to records. Use for 'everything about entity X' queries.",
        category: "wiki_reference",
        key_columns: &["entity_type", "entity_id", "source_table", "source_id", "role", "occurred_at", "reason"],
        join_hint: None,
        note: Some("the ONLY path from a data_* row to a person/place/org; role: sender, recipient, attendee, location, merchant, about. about: what a data_*_session conversation is about, with a reason; not contact, so leave it out of contact counts"),
    });

    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A category the renderer does not know is a table the model never
    /// sees, with no error anywhere — the undescribed-table fence, one level
    /// up. Both directions: an entry in the order with no tables is dead
    /// text that will mislead the next reader.
    #[test]
    fn every_category_is_rendered_and_every_rendered_category_exists() {
        let catalog = get_table_metadata();
        let ordered: Vec<&str> = CATEGORY_ORDER.to_vec();
        for (name, meta) in &catalog {
            assert!(
                ordered.contains(&meta.category),
                "{name} has category {:?}, which CATEGORY_ORDER does not render — \
                 the table would be missing from the prompt",
                meta.category
            );
        }
        for c in ordered {
            assert!(
                catalog.values().any(|m| m.category == c),
                "CATEGORY_ORDER lists {c:?} but no table has it"
            );
        }
    }

    /// The point of generating the block: every table, every key column,
    /// on the table's own line.
    #[test]
    fn prompt_block_names_every_table_with_its_columns() {
        let block = prompt_block();
        for (name, meta) in get_table_metadata() {
            let line = block
                .lines()
                .find(|l| l.trim_start().starts_with(&format!("{name}(")))
                .unwrap_or_else(|| panic!("{name} has no line in the prompt block"));
            for col in meta.key_columns {
                assert!(
                    line.contains(col),
                    "{name}'s line lacks its key column {col}: {line}"
                );
            }
            if let Some(note) = meta.note {
                assert!(line.contains(note), "{name}'s note is not on its line");
            }
        }
    }

    /// The block sits in every turn. The budget is the size of the prose
    /// list it replaced plus the columns, a line for each table added since
    /// (photos, listening, purchases, projects, chats, aliases, a project's
    /// records), the `about` role on `wiki_refs` and `is_favorite` on photos,
    /// once every photo had a row — if it grows past this,
    /// something is being rendered that belongs in `get_schema`.
    #[test]
    fn prompt_block_stays_within_budget() {
        let block = prompt_block();
        assert!(
            block.len() < 6_100,
            "prompt block is {} bytes; descriptions or join hints leaking in?",
            block.len()
        );
    }
}
