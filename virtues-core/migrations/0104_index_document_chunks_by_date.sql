-- Index document chunks by date, for the search indexer's newest-first walk.
--
-- The indexer works its backlog newest first, by each ontology's timestamp
-- (`search::indexer::fetch_backlog`). Every other large searchable table
-- already has a btree on that column. This one had none, so each batch of
-- 500 sorted every chunk still waiting: on 300,000 synthetic chunks that was
-- 244 ms a batch with about 220 MB spilled to disk, against 5 ms with this
-- index.
CREATE INDEX idx_extracted_document_chunks_occurred_at
    ON extracted_document_chunks (occurred_at DESC);
