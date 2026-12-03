-- 0155_rename_ontology_to_record_type
--
-- The code calls one kind of record a record type (agents/build/ontology.md,
-- decided 2026-12-02). Six columns that hold one take the name. A renamed
-- column keeps its values, indexes, constraints, grants and the trigger's
-- column list, so nothing is reindexed. The id trigger's function names the
-- column in its body, so it is replaced. Constraint and index names that say
-- ontology are left as they are; nothing refers to them by name.

ALTER TABLE public.search_embeddings RENAME COLUMN ontology TO record_type;
ALTER TABLE public.wiki_events RENAME COLUMN source_ontologies TO source_record_types;
ALTER TABLE public.data_session_exchange RENAME COLUMN session_ontology TO session_record_type;
ALTER TABLE public.wiki_session_links RENAME COLUMN from_ontology TO from_record_type;
ALTER TABLE public.wiki_session_links RENAME COLUMN to_ontology TO to_record_type;
ALTER TABLE public.wiki_session_redirects RENAME COLUMN from_ontology TO from_record_type;

CREATE OR REPLACE FUNCTION public.search_embeddings_derive_id() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    NEW.id := NEW.record_type || ':' || NEW.record_id || ':' || NEW.chunk_index;
    RETURN NEW;
END;
$$;
