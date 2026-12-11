# Schema audit — every table, every field (2026-08-28)

Four parallel audits read all 82 tables of the post-squash schema and checked
each column against the reads and writes in the code. This page keeps the
recurring causes, which apply to every later schema change. The per-column
findings are in git history.

## What the cleanup did

- Migration `0009_document_chunk_occurred_at` gave document chunks an
  `occurred_at` (the owning file's upload time). Date-scoped document search
  had filtered on the time the parser ran.
- Migration `0010_drop_dead_tables` dropped five of the six dead tables:
  `app_mcp_servers` with `app_mcp_tools`, `wiki_narrative_interview`,
  `data_activity_listening`, `app_applet_package` and
  `app_auth_event_archive`. It also dropped the quota tables that enforced
  nothing (`app_api_usage`, `app_usage_limits`) and the reserved
  `app_erasure`.
- The sixth, `wiki_years`, stayed and now has a writer (`api/years.rs`).
  `data_activity_listening` returned in migration 0100 together with the
  Spotify import that fills it.
- Migration `0011_drop_dead_columns` dropped the never-written columns and
  the unread indexes, and narrowed CHECK constraints to the values the code
  produces.

## E. Recurring causes, and the fix for each class

1. **Schema built for features that never arrived.** Columns, CHECK values
   and whole subsystems existed with no writer: a quota subsystem, an erasure
   table, a drive-warning ladder, run-chaining columns. Rule: the migration
   that adds a column lands in the same change as its writer and its reader.
   One audit claim was wrong: it listed `credentials.status =
   'reauth_required'` as never produced, and a provider-rejected refresh
   does produce it, so 0011 kept the value.
2. **Two hand-maintained catalogs.** `registered_ontologies()` and the
   model-facing `get_table_metadata()`
   (`crates/virtues-registry/src/sql_catalog.rs`) are separate lists, and the
   model was told about columns that nothing wrote. Fix, built:
   `tools/check-dynamic-inserts.py` fails CI when an advertised column does
   not exist or no writer names it. `sql_query` also lists only the tables
   the catalog describes.
3. **`try_get(...).ok().flatten()` turns schema drift into a null.** A
   renamed column then reads as absent, with no error. The one renamed
   column that failed loudly was read with `fetch_one` and `?`. Fix, built
   as a ratchet: `tools/check-swallowed-queries.sh` fails on any new
   swallowed query error, and `.claude/rules/query-errors.md` states the
   rule. The uses that existed are frozen in the baseline and still need
   converting.
4. **The 2026-08-17 rename was not finished.** Still in the schema: bare
   boolean names (`enabled`, `active`), instants named `_time` or
   `timestamp` (`authorized_timestamp`, `last_modified_time`,
   `min_timestamp`), floating-point money
   (`app_chat_usage.estimated_cost_usd`), and cents columns without the
   `_cents` suffix (`data_financial_transaction.amount`). A model that reads
   an unsuffixed cents column can report an amount 100 times too large. Fix
   naming on a table that is already being changed, never as a migration of
   its own.
5. **Several singleton patterns.** A fixed UUID with a CHECK, a `singleton
   boolean` primary key, a boolean column named `id` (`0004_display`) and a
   partial unique index all exist. The named `singleton boolean` is the
   clearest. Convert a table when it is next changed.
6. **The same fact stored twice.** Examples are a hand-maintained
   `message_count` and two inventories of one lake directory (`lake_objects`
   and `backup_archived_file`) that nothing reconciles. A reconciliation
   check in `virtues doctor` was proposed and is not built.
7. **A table outside the prefix fence.** `extracted_document_chunks` stores
   the owner's document text and is a searchable ontology. It has no `data_`
   prefix and no catalog entry, so `sql_query` cannot reach it. Renaming it
   to `data_document_chunk` is still open. `credentials` stays unprefixed so
   that `sql_query` cannot read it.

## Decisions that are still open

- `wiki_stories` is still in the schema, and no code reads or writes it.
- A first Gmail sync reads the last 30 days. Whether to backfill further
  was never decided.
